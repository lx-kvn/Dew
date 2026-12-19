//! 安裝畫面端的驅動函式（任務單 095，ADR-0015 第 2 節）。
//!
//! `drive` 建立管道、呼叫呼叫者給的啟動函式、核對連線、轉送進度和取消，最後回傳寫檔程式的結果。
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
use super::pipe::PipeServer;

/// 連線的等待上限。
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);

/// 主迴圈等訊息的間隔，也是取消旗標的檢查間隔。
const TICK: Duration = Duration::from_millis(50);

/// 收到結果之後，最多等寫檔程式結束多久。
const EXIT_WAIT: Duration = Duration::from_secs(5);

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
/// `launch` 收到管道名稱，要把它和 `std::process::id()` 放進寫檔程式的命令列。
/// `cancel` 被設起來時，轉送給寫檔程式一次取消。等待連線期間不理會 `cancel`。
pub fn drive(
    launch: &mut dyn FnMut(&str) -> io::Result<WorkerProcess>,
    on_event: &mut dyn FnMut(Event),
    cancel: &AtomicBool,
) -> Result<Finished, DriveError> {
    let server = PipeServer::create().map_err(DriveError::Pipe)?;
    let name = server.name().to_string();
    let proc = launch(&name).map_err(DriveError::Launch)?;
    let mut conn = server
        .accept(proc.pid(), CONNECT_TIMEOUT, &|| proc.has_exited())
        .map_err(DriveError::NotConnected)?;
    let sender = conn.sender().map_err(DriveError::Lost)?;

    let (tx, rx) = mpsc::channel::<io::Result<Vec<ToUi>>>();
    thread::Builder::new()
        .name("drive-recv".into())
        .spawn(move || {
            loop {
                let r = conn.recv::<ToUi>();
                let end = r.as_ref().map_or(true, Vec::is_empty);
                if tx.send(r).is_err() || end {
                    break;
                }
            }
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
            }
        }
    }
    // 結果已經收到，不論寫檔程式有沒有在時限內結束都回傳結果。
    proc.wait(EXIT_WAIT);
    finished.ok_or_else(|| DriveError::Lost(io::Error::other("沒有收到結果")))
}

/// 連上之後斷線的分類：還沒收到任何訊息，代表寫檔程式還沒開始動手。
fn lost(got_any: bool, e: io::Error) -> DriveError {
    if got_any {
        DriveError::Lost(e)
    } else {
        DriveError::NotConnected(e)
    }
}
