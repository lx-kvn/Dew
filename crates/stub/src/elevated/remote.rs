//! 安裝畫面端的驅動函式（任務單 095，ADR-0015 第 2 節）。
//!
//! `drive` 建立管道、呼叫呼叫者給的啟動函式、核對連線、轉送進度和取消，最後回傳寫檔程式的結果。
//! 安裝完成而且這一次建立了桌面捷徑時，另外傳回 [`RemoteDesktop`]（ADR-0020 第 8 節）。
//! 解除安裝完成而且寫檔程式可以移到資源回收筒時，另外傳回 [`RemoteRecycle`]（ADR-0024）。
//! 它不提升權限，也不讀寫任何檔案和登錄表。怎麼啟動寫檔程式由呼叫者決定。

use std::io;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{GetProcessId, WaitForSingleObject};

use super::msg::{Finished, ToUi, ToWorker};
use super::pipe::{Conn, PipeServer};
use crate::item::Item;

/// 連線的等待上限。
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);

/// 主迴圈等訊息的間隔，也是取消旗標的檢查間隔。
const TICK: Duration = Duration::from_millis(50);

/// 收到結果之後，最多等寫檔程式結束多久。
const EXIT_WAIT: Duration = Duration::from_secs(5);

/// [`RemoteDesktop::set_present`] 等待回覆的上限。
const DESKTOP_WAIT: Duration = Duration::from_secs(10);

/// 寫檔程式的結果。
pub struct Driven {
    pub finished: Finished,
    /// 寫檔程式仍在等待桌面捷徑的訊息時是 `Some`。丟棄它會關閉管道，寫檔程式隨之結束。
    pub desktop: Option<RemoteDesktop>,
    /// 寫檔程式仍在等待移到資源回收筒的訊息時是 `Some`。丟棄它會關閉管道，寫檔程式隨之結束。
    pub recycle: Option<RemoteRecycle>,
}

/// 寫檔程式移到資源回收筒的結果，欄位和 [`ToUi::Recycled`] 相同。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteRecycled {
    pub moved: usize,
    pub files: Vec<Item>,
    pub dirs: Vec<Item>,
    pub more: usize,
}

/// 解除安裝完成後仍在執行的寫檔程式，只接受一次移到資源回收筒的要求。
pub struct RemoteRecycle {
    conn: Conn,
}

impl RemoteRecycle {
    /// 要求移到資源回收筒，等待並傳回結果。會等待，不可以在畫面執行緒呼叫。沒有時間上限，
    /// 寫檔程式結束時管道會關閉並傳回錯誤。
    pub fn run(mut self) -> io::Result<RemoteRecycled> {
        self.conn.send(&ToWorker::RecycleKept)?;
        let mut messages = self.conn.recv::<ToUi>()?;
        match (messages.len(), messages.pop()) {
            (
                1,
                Some(ToUi::Recycled {
                    moved,
                    files,
                    dirs,
                    more,
                }),
            ) => Ok(RemoteRecycled {
                moved,
                files,
                dirs,
                more,
            }),
            (0, _) => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "寫檔程式在回覆之前就斷線了",
            )),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "寫檔程式回覆了其他訊息",
            )),
        }
    }
}

/// 交給接收執行緒的一次要求。
struct Request {
    present: bool,
    reply: mpsc::Sender<io::Result<bool>>,
}

/// 安裝完成後仍在執行的寫檔程式，只接受桌面捷徑的要求。
///
/// 管道由接收執行緒持有。執行緒在沒有要求時等待 `requests`，不讀取管道，所以丟棄這個物件
/// 會立即讓執行緒丟棄管道並結束。有一次要求還沒收到回覆時（[`Self::set_present`] 逾時），
/// 執行緒要等到回覆或斷線才會丟棄管道。
pub struct RemoteDesktop {
    /// 發生過錯誤之後是 `None`。
    requests: Option<mpsc::Sender<Request>>,
    /// 等待回覆的上限。只有測試會改變它。
    pub(super) wait: Duration,
}

impl RemoteDesktop {
    /// 要求移除或重新建立捷徑，等待並傳回實際的狀態。會等待，不可以在畫面執行緒呼叫。
    ///
    /// 逾時、斷線或收到其他訊息都是錯誤，之後再呼叫一律傳回錯誤，
    /// 避免把延遲的回覆當成下一次的結果。
    pub fn set_present(&mut self, present: bool) -> io::Result<bool> {
        let gone = || io::Error::new(io::ErrorKind::BrokenPipe, "和寫檔程式的連線已經結束");
        // 先拿走傳送端，只有成功時才放回去。
        let requests = self.requests.take().ok_or_else(gone)?;
        let (reply, answer) = mpsc::channel();
        requests
            .send(Request { present, reply })
            .map_err(|_| gone())?;
        let now = match answer.recv_timeout(self.wait) {
            Ok(result) => result?,
            Err(RecvTimeoutError::Timeout) => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "等待寫檔程式回覆逾時",
                ));
            }
            Err(RecvTimeoutError::Disconnected) => return Err(gone()),
        };
        self.requests = Some(requests);
        Ok(now)
    }
}

/// 接收執行緒在安裝完成之後的工作。返回時丟棄 `conn`，管道隨之關閉。
fn serve_desktop(mut conn: Conn, requests: mpsc::Receiver<Request>) {
    for Request { present, reply } in requests {
        let result = ask_desktop(&mut conn, present);
        let failed = result.is_err();
        if reply.send(result).is_err() || failed {
            break;
        }
    }
}

/// 送出一次要求並讀取回覆。
fn ask_desktop(conn: &mut Conn, present: bool) -> io::Result<bool> {
    conn.send(&ToWorker::DesktopShortcut { present })?;
    match conn.recv::<ToUi>()?.as_slice() {
        [ToUi::DesktopShortcut { present }] => Ok(*present),
        [] => Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "寫檔程式在回覆之前就斷線了",
        )),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "寫檔程式回覆了其他訊息",
        )),
    }
}

/// 已經啟動的寫檔程式。
pub struct WorkerProcess {
    handle: OwnedHandle,
    pid: u32,
}

impl WorkerProcess {
    /// 從 `std::process::Child` 建立。取得 pid 之後接管它的行程 handle。
    pub fn from_child(child: std::process::Child) -> WorkerProcess {
        let pid = child.id();
        WorkerProcess {
            handle: OwnedHandle::from(child),
            pid,
        }
    }

    /// 從擁有的行程 handle 建立（096 的 runas 使用）。pid 用 `GetProcessId` 取得，失敗時回傳錯誤。
    pub fn from_handle(h: OwnedHandle) -> io::Result<WorkerProcess> {
        // SAFETY: h 由呼叫者擁有而且有效，這裡只查它指的行程編號。
        let pid = unsafe { GetProcessId(HANDLE(h.as_raw_handle())) };
        if pid == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(WorkerProcess { handle: h, pid })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// 行程是否已經結束。
    pub fn has_exited(&self) -> bool {
        self.wait(Duration::ZERO)
    }

    /// 最多等 `timeout`，回傳行程是否已經結束。
    pub fn wait(&self, timeout: Duration) -> bool {
        // 0xFFFFFFFF 代表無限等待，所以上限取小一點。
        let ms = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        // SAFETY: self.handle 是這個物件擁有的行程 handle，在呼叫期間有效。
        let w = unsafe { WaitForSingleObject(HANDLE(self.handle.as_raw_handle()), ms) };
        w == WAIT_OBJECT_0
    }
}

/// 驅動過程中發生的事件。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// 寫檔程式允許安裝畫面移到前景。
    Foreground,
    Progress {
        done: u64,
        total: u64,
    },
}

/// `drive` 的失敗。
#[derive(Debug)]
pub enum DriveError {
    /// 管道建立失敗，寫檔程式還沒啟動。
    Pipe(io::Error),
    /// 啟動函式回傳的錯誤，原樣保留，096 要從裡面讀出 1223。
    Launch(io::Error),
    /// 寫檔程式在連上之前就結束了、等太久，或 pid 不符。寫檔程式在連上之前不寫入任何東西，
    /// 所以這時什麼都沒有改變。連上之後、還沒收到任何訊息就斷線，也歸在這一類，
    /// 因為寫檔程式連上之後第一件事是送出 `Foreground`，那時還沒有動任何安裝相關的東西。
    NotConnected(io::Error),
    /// 連上之後，已經收到訊息，但沒有收到結果就斷線，或收到格式錯誤的訊息。這時可能已經寫入了一部分。
    Lost(io::Error),
}

/// 啟動寫檔程式，驅動到它送出結果為止。
///
/// 結果的 `desktop_shortcut` 是 `true` 時不等待寫檔程式結束，立即傳回。
/// 其他情況最多等寫檔程式結束 5 秒。
///
/// `launch` 收到管道名稱，要把它和 `std::process::id()` 放進寫檔程式的命令列。
/// `cancel` 被設起來時，轉送給寫檔程式一次取消。等待連線期間不理會 `cancel`。
pub fn drive(
    launch: &mut dyn FnMut(&str) -> io::Result<WorkerProcess>,
    on_event: &mut dyn FnMut(Event),
    cancel: &AtomicBool,
) -> Result<Driven, DriveError> {
    let server = PipeServer::create().map_err(DriveError::Pipe)?;
    let name = server.name().to_string();
    let proc = launch(&name).map_err(DriveError::Launch)?;
    let mut conn = server
        .accept(proc.pid(), CONNECT_TIMEOUT, &|| proc.has_exited())
        .map_err(DriveError::NotConnected)?;
    let sender = conn.sender().map_err(DriveError::Lost)?;

    let (tx, rx) = mpsc::channel::<io::Result<Vec<ToUi>>>();
    // 這個函式沒有傳回 `RemoteDesktop` 時，`requests` 隨函式結束丟棄。
    let (requests, incoming) = mpsc::channel::<Request>();
    // 傳回 `Some` 表示寫檔程式在等待移到資源回收筒的要求，管道交還給這個函式。
    let receiver = thread::Builder::new()
        .name("drive-recv".into())
        .spawn(move || {
            loop {
                let r = conn.recv::<ToUi>();
                let end = r.as_ref().map_or(true, Vec::is_empty);
                let waiting = r.as_ref().is_ok_and(|msgs| {
                    msgs.iter().any(|m| {
                        matches!(
                            m,
                            ToUi::Finished {
                                result: Finished::Installed {
                                    desktop_shortcut: true,
                                    ..
                                },
                            }
                        )
                    })
                });
                let recyclable = r.as_ref().is_ok_and(|msgs| {
                    msgs.iter().any(|m| {
                        matches!(
                            m,
                            ToUi::Finished {
                                result: Finished::Uninstalled {
                                    can_recycle: true,
                                    ..
                                },
                            }
                        )
                    })
                });
                if tx.send(r).is_err() || end {
                    break;
                }
                // 寫檔程式還在等待。之後由 `RemoteRecycle` 讀寫管道。
                if recyclable {
                    return Some(conn);
                }
                // 寫檔程式還在等待。之後只在有要求時讀取管道。
                if waiting {
                    serve_desktop(conn, incoming);
                    break;
                }
            }
            None
        })
        .map_err(DriveError::Lost)?;

    let mut cancel_sent = false;
    let mut got_any = false;
    let mut finished: Option<Finished> = None;
    while finished.is_none() {
        if !cancel_sent && cancel.load(Ordering::Acquire) {
            cancel_sent = true;
            // 送出失敗時忽略，接收那一邊會看到斷線。
            let _ = sender.send(&ToWorker::Cancel);
        }
        let batch = match rx.recv_timeout(TICK) {
            Ok(Ok(msgs)) if !msgs.is_empty() => msgs,
            Ok(Ok(_)) => {
                return Err(lost(
                    got_any,
                    io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "寫檔程式在送出結果之前就斷線了",
                    ),
                ));
            }
            Ok(Err(e)) => return Err(lost(got_any, e)),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(lost(
                    got_any,
                    io::Error::new(io::ErrorKind::BrokenPipe, "接收訊息的執行緒已經結束"),
                ));
            }
        };
        got_any = true;
        for msg in batch {
            match msg {
                ToUi::Foreground => on_event(Event::Foreground),
                ToUi::Progress { done, total } => on_event(Event::Progress { done, total }),
                ToUi::Finished { result } => {
                    finished = Some(result);
                    break;
                }
                // 還沒有要求過，寫檔程式不會送出這兩種訊息。
                ToUi::DesktopShortcut { .. } | ToUi::Recycled { .. } => {}
            }
        }
    }
    let finished = finished.ok_or_else(|| DriveError::Lost(io::Error::other("沒有收到結果")))?;
    let mut desktop = None;
    let mut recycle = None;
    match finished {
        Finished::Installed {
            desktop_shortcut: true,
            ..
        } => {
            desktop = Some(RemoteDesktop {
                requests: Some(requests),
                wait: DESKTOP_WAIT,
            });
        }
        // 接收執行緒送出結果之後就返回，所以這裡不會久等。
        Finished::Uninstalled {
            can_recycle: true, ..
        } => {
            recycle = receiver
                .join()
                .ok()
                .flatten()
                .map(|conn| RemoteRecycle { conn });
        }
        // 結果已經收到，不論寫檔程式有沒有在時限內結束都回傳結果。
        _ => {
            proc.wait(EXIT_WAIT);
        }
    }
    Ok(Driven {
        finished,
        desktop,
        recycle,
    })
}

/// 連上之後斷線的分類：還沒收到任何訊息，代表寫檔程式還沒開始動手。
fn lost(got_any: bool, e: io::Error) -> DriveError {
    if got_any {
        DriveError::Lost(e)
    } else {
        DriveError::NotConnected(e)
    }
}
