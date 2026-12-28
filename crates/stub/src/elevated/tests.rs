use std::io::ErrorKind;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::core::HSTRING;

use super::*;
use crate::busy::{BusyApp, BusyKind};
use crate::item::Item;
use crate::product::PRODUCT_NAME;

fn pid() -> u32 {
    std::process::id()
}

fn all_to_ui() -> Vec<ToUi> {
    let finished = |result| ToUi::Finished { result };
    vec![
        ToUi::Foreground,
        ToUi::Progress { done: 3, total: 10 },
        finished(Finished::Installed {
            kept: vec![
                Item::Path("a.dll".to_string()),
                Item::Path("b\\c.txt".to_string()),
            ],
            left_behind: true,
            main_exe: PathBuf::from(r"C:\Program Files\Foo\foo.exe"),
            desktop_shortcut: true,
        }),
        ToUi::DesktopShortcut { present: false },
        finished(Finished::RolledBack {
            cause: WireCause::DiskFull,
        }),
        finished(Finished::RolledBack {
            cause: WireCause::Blocked,
        }),
        finished(Finished::RolledBack {
            cause: WireCause::Other,
        }),
        finished(Finished::Incomplete {
            left: vec![Item::StartMenuShortcut],
        }),
        finished(Finished::AlreadyInstalled),
        finished(Finished::Cancelled),
        finished(Finished::InUse {
            apps: vec![BusyApp {
                name: "Foo".to_string(),
                kind: BusyKind::Window,
            }],
        }),
        finished(Finished::Uninstalled {
            kept: vec![Item::Path("data\\readme.txt".to_string())],
            more: 2,
            can_recycle: true,
        }),
        ToUi::Recycled {
            moved: 2,
            files: vec![Item::Path("data\\readme.txt".to_string())],
            dirs: vec![Item::InstallDir],
            more: 1,
        },
        finished(Finished::UninstallIncomplete {
            left: vec![Item::Path("uninstall.exe".to_string())],
        }),
        finished(Finished::UninstallInUse {
            apps: vec![BusyApp {
                name: "Foo".to_string(),
                kind: BusyKind::Window,
            }],
        }),
        finished(Finished::UninstallFailed { removed: true }),
        finished(Finished::UninstallFailed { removed: false }),
    ]
}

fn push_all<T: serde::de::DeserializeOwned>(r: &mut LineReader, data: &[u8]) -> Vec<T> {
    r.push::<T>(data).expect("應該讀得出來")
}

#[test]
fn 種類可以來回轉換成json() {
    let apps = [
        BusyKind::Window,
        BusyKind::NoWindow,
        BusyKind::Explorer,
        BusyKind::Protected,
        BusyKind::System,
    ]
    .map(|kind| BusyApp {
        name: format!("{kind:?}"),
        kind,
    })
    .to_vec();
    let m = ToUi::Finished {
        result: Finished::InUse { apps },
    };
    let got: Vec<ToUi> = push_all(&mut LineReader::new(), &encode(&m).unwrap());
    assert_eq!(got, vec![m]);
}

#[test]
fn 每一種訊息都轉得出也讀得回() {
    for m in all_to_ui() {
        let line = encode(&m).unwrap();
        let got: Vec<ToUi> = push_all(&mut LineReader::new(), &line);
        assert_eq!(got, vec![m]);
    }
    for m in [ToWorker::Cancel, ToWorker::RecycleKept] {
        let line = encode(&m).unwrap();
        let got: Vec<ToWorker> = push_all(&mut LineReader::new(), &line);
        assert_eq!(got, vec![m]);
    }
}

#[test]
fn 移到資源回收筒的訊息只有_msg() {
    let line = encode(&ToWorker::RecycleKept).unwrap();
    assert_eq!(line, b"{\"msg\":\"recycle_kept\"}\n");
}

#[test]
fn 每一種項目都能來回轉換() {
    for item in [
        Item::Path(r"data\a.bin".to_string()),
        Item::InstallDir,
        Item::StartMenuShortcut,
        Item::Registry,
        Item::Unknown,
    ] {
        let line = encode(&item).unwrap();
        let got: Vec<Item> = push_all(&mut LineReader::new(), &line);
        assert_eq!(got, vec![item]);
    }
}

#[test]
fn 認不得的項目種類視為訊息錯誤() {
    for kind in [r#""other""#, r#"{"other":"x"}"#] {
        let line = format!("{kind}\n");
        let r = LineReader::new().push::<Item>(line.as_bytes());
        assert!(matches!(r, Err(MsgError::Bad(_))), "{kind}：{r:?}");
        let message = format!(
            "{{\"msg\":\"finished\",\"result\":{{\"kind\":\"incomplete\",\"left\":[{kind}]}}}}\n"
        );
        let r = LineReader::new().push::<ToUi>(message.as_bytes());
        assert!(matches!(r, Err(MsgError::Bad(_))), "{kind}：{r:?}");
    }
}

#[test]
fn encode_的結果只有一行() {
    let mut lines: Vec<Vec<u8>> = all_to_ui().iter().map(|m| encode(m).unwrap()).collect();
    lines.push(encode(&ToWorker::Cancel).unwrap());
    for line in lines {
        assert_eq!(line.last(), Some(&b'\n'));
        assert_eq!(line.iter().filter(|&&b| b == b'\n').count(), 1);
    }
}

#[test]
fn 半行等下一次() {
    let line = encode(&ToUi::Progress { done: 1, total: 2 }).unwrap();
    let (a, b) = line.split_at(line.len() / 2);
    let mut r = LineReader::new();
    assert!(push_all::<ToUi>(&mut r, a).is_empty());
    assert_eq!(
        push_all::<ToUi>(&mut r, b),
        vec![ToUi::Progress { done: 1, total: 2 }]
    );
}

#[test]
fn 一次收到多行() {
    let msgs = vec![
        ToUi::Foreground,
        ToUi::Progress { done: 1, total: 2 },
        ToUi::Progress { done: 2, total: 2 },
    ];
    let mut data = Vec::new();
    for m in &msgs {
        data.extend(encode(m).unwrap());
    }
    assert_eq!(push_all::<ToUi>(&mut LineReader::new(), &data), msgs);
}

#[test]
fn 壞掉的行是錯誤() {
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("空行", b"\n".to_vec()),
        ("crlf", b"{\"msg\":\"foreground\"}\r\n".to_vec()),
        ("不是 JSON", b"hello\n".to_vec()),
        ("不認得的 msg", b"{\"msg\":\"nope\"}\n".to_vec()),
        (
            "不認得的 kind",
            b"{\"msg\":\"finished\",\"result\":{\"kind\":\"nope\"}}\n".to_vec(),
        ),
        ("非 UTF-8", vec![0xff, 0xfe, b'\n']),
    ];
    for (name, data) in cases {
        let r = LineReader::new().push::<ToUi>(&data);
        assert!(matches!(r, Err(MsgError::Bad(_))), "{name}：{r:?}");
    }
}

#[test]
fn 多出不認得的欄位會忽略() {
    let got: Vec<ToUi> = push_all(
        &mut LineReader::new(),
        b"{\"msg\":\"foreground\",\"extra\":1}\n",
    );
    assert_eq!(got, vec![ToUi::Foreground]);
}

#[test]
fn 錯誤之後一直回傳同樣的錯誤() {
    let mut r = LineReader::new();
    assert!(matches!(r.push::<ToUi>(b"\n"), Err(MsgError::Bad(_))));
    let good = encode(&ToUi::Foreground).unwrap();
    assert!(matches!(r.push::<ToUi>(&good), Err(MsgError::Bad(_))));
    let mut r = LineReader::new();
    assert_eq!(
        r.push::<ToUi>(&vec![b'x'; MAX_LINE + 1]),
        Err(MsgError::TooLong)
    );
    assert_eq!(r.push::<ToUi>(&good), Err(MsgError::TooLong));
}

/// 組出 JSON 剛好是 `len` bytes 的 `Finished::Incomplete` 訊息。
fn message_of_len(len: usize) -> ToUi {
    let make = |n: usize| ToUi::Finished {
        result: Finished::Incomplete {
            left: vec![Item::Path("x".repeat(n))],
        },
    };
    let base = encode(&make(0)).unwrap().len() - 1;
    make(len - base)
}

#[test]
fn 太長是錯誤() {
    // 剛好 MAX_LINE bytes 的一行讀得出來。
    let exact = message_of_len(MAX_LINE);
    let line = encode(&exact).unwrap();
    assert_eq!(line.len(), MAX_LINE + 1);
    assert_eq!(push_all::<ToUi>(&mut LineReader::new(), &line), vec![exact]);

    // MAX_LINE + 1 bytes 的一行是 TooLong。
    let mut just_over = vec![b'x'; MAX_LINE + 1];
    just_over.push(b'\n');
    assert_eq!(
        LineReader::new().push::<ToUi>(&just_over),
        Err(MsgError::TooLong)
    );

    // 沒有 \n 的資料累積超過 MAX_LINE 也是 TooLong，分多次送入。
    let mut r = LineReader::new();
    for _ in 0..(MAX_LINE / 4096) {
        assert!(r.push::<ToUi>(&[b'x'; 4096]).unwrap().is_empty());
    }
    assert_eq!(r.push::<ToUi>(b"x"), Err(MsgError::TooLong));
}

#[test]
fn encode_太長是錯誤() {
    let too_long = message_of_len(MAX_LINE + 1);
    assert!(encode(&too_long).is_err());
}

/// 建立管道，另一條執行緒等連線。回傳名稱和等待連線的執行緒。
fn serve(
    expected_pid: u32,
    timeout: Duration,
) -> (String, thread::JoinHandle<std::io::Result<Conn>>) {
    let server = PipeServer::create().unwrap();
    let name = server.name().to_string();
    let t = thread::spawn(move || server.accept(expected_pid, timeout, &|| false));
    (name, t)
}

const WAIT: Duration = Duration::from_secs(5);

#[test]
fn 兩端互傳訊息() {
    let (name, t) = serve(pid(), WAIT);
    let worker = connect(&name, pid()).unwrap();
    let mut ui = t.join().unwrap().unwrap();

    let sent = vec![
        ToUi::Foreground,
        ToUi::Progress { done: 1, total: 3 },
        ToUi::Progress { done: 2, total: 3 },
        ToUi::Progress { done: 3, total: 3 },
        ToUi::Finished {
            result: Finished::Cancelled,
        },
    ];
    for m in &sent {
        worker.send(m).unwrap();
    }
    let mut got: Vec<ToUi> = Vec::new();
    while got.len() < sent.len() {
        got.extend(ui.recv::<ToUi>().unwrap());
    }
    assert_eq!(got, sent);

    ui.send(&ToWorker::Cancel).unwrap();
    let mut worker = worker;
    assert_eq!(worker.recv::<ToWorker>().unwrap(), vec![ToWorker::Cancel]);
}

#[test]
fn 一端在等的時候另一條執行緒可以送() {
    let (name, t) = serve(pid(), WAIT);
    let mut worker = connect(&name, pid()).unwrap();
    let mut ui = t.join().unwrap().unwrap();

    let sender = worker.sender().unwrap();
    let waiting = thread::spawn(move || {
        let got = worker.recv::<ToWorker>().unwrap();
        (worker, got)
    });
    // 讓接收的執行緒先進入等待。
    thread::sleep(Duration::from_millis(200));
    sender.send(&ToUi::Progress { done: 1, total: 2 }).unwrap();
    assert_eq!(
        ui.recv::<ToUi>().unwrap(),
        vec![ToUi::Progress { done: 1, total: 2 }]
    );
    ui.send(&ToWorker::Cancel).unwrap();
    let (worker, got) = waiting.join().unwrap();
    assert_eq!(got, vec![ToWorker::Cancel]);
    drop(sender);
    drop(worker);
}

#[test]
fn 對方關閉時_recv_回傳空的() {
    let (name, t) = serve(pid(), WAIT);
    let worker = connect(&name, pid()).unwrap();
    let mut ui = t.join().unwrap().unwrap();
    worker.send(&ToUi::Foreground).unwrap();
    drop(worker);
    assert_eq!(ui.recv::<ToUi>().unwrap(), vec![ToUi::Foreground]);
    assert!(ui.recv::<ToUi>().unwrap().is_empty());
}

#[test]
fn 對方關閉時最後一行不完整是錯誤() {
    let (name, t) = serve(pid(), WAIT);
    let worker = connect(&name, pid()).unwrap();
    let mut ui = t.join().unwrap().unwrap();
    crate::elevated::pipe::write_raw_for_test(&worker, b"{\"msg\":");
    drop(worker);
    assert_eq!(
        ui.recv::<ToUi>().unwrap_err().kind(),
        ErrorKind::InvalidData
    );
}

#[test]
fn pid_不符_accept_拒絕() {
    let (name, t) = serve(pid() + 1, WAIT);
    // accept 可能在 connect 核對 pid 之前就中斷連線，這時 connect 也會被拒絕。
    let worker = connect(&name, pid());
    let err = t.join().unwrap().err().expect("應該被拒絕");
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);
    if let Err(e) = worker {
        assert_eq!(e.kind(), ErrorKind::PermissionDenied);
    }
}

#[test]
fn pid_不符_connect_拒絕() {
    let (name, t) = serve(pid(), WAIT);
    let err = connect(&name, pid() + 1).err().expect("應該被拒絕");
    assert_eq!(err.kind(), ErrorKind::PermissionDenied);
    let _ = t.join().unwrap();
}

#[test]
fn 名稱不對_connect_不開啟() {
    let prefix = format!(r"\\.\pipe\{PRODUCT_NAME}-");
    let hex = |n: usize| "a".repeat(n);
    let names = vec![
        r"\\.\pipe\other".to_string(),
        format!("{prefix}{}", hex(31)),
        format!("{prefix}{}", hex(33)),
        format!("{prefix}{}", "A".repeat(32)),
        format!("{prefix}{}", "g".repeat(32)),
        r"C:\x".to_string(),
        String::new(),
    ];
    for name in names {
        let err = connect(&name, pid()).err().expect("應該被拒絕");
        assert_eq!(err.kind(), ErrorKind::InvalidInput, "{name}");
    }
}

#[test]
fn 同名管道已經存在時_create_不會共用() {
    let server = PipeServer::create().unwrap();
    // SAFETY: 名稱是 HSTRING，呼叫期間有效。
    let h = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(server.name()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            1,
            4096,
            4096,
            0,
            None,
        )
    };
    assert!(h.is_invalid(), "同名管道不應該建立成功");
}

#[test]
fn 兩次建立的名稱不同() {
    let a = PipeServer::create().unwrap();
    let b = PipeServer::create().unwrap();
    assert_ne!(a.name(), b.name());
}

#[test]
fn 等太久_accept_逾時() {
    let server = PipeServer::create().unwrap();
    let start = Instant::now();
    let err = server
        .accept(pid(), Duration::from_millis(200), &|| false)
        .err()
        .expect("應該逾時");
    let spent = start.elapsed();
    assert_eq!(err.kind(), ErrorKind::TimedOut);
    assert!(spent >= Duration::from_millis(200), "{spent:?}");
    assert!(spent <= Duration::from_secs(2), "{spent:?}");
}

#[test]
fn give_up_讓_accept_停下來() {
    let server = PipeServer::create().unwrap();
    let calls = AtomicUsize::new(0);
    let err = server
        .accept(pid(), WAIT, &|| {
            calls.fetch_add(1, Ordering::SeqCst) + 1 >= 3
        })
        .err()
        .expect("應該被中斷");
    assert_eq!(err.kind(), ErrorKind::Interrupted);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[test]
fn 桌面捷徑的訊息只有_msg_和_present() {
    for present in [false, true] {
        let want = format!("{{\"msg\":\"desktop_shortcut\",\"present\":{present}}}\n");
        let to_worker = ToWorker::DesktopShortcut { present };
        assert_eq!(encode(&to_worker).unwrap(), want.as_bytes());
        let got: Vec<ToWorker> = push_all(&mut LineReader::new(), want.as_bytes());
        assert_eq!(got, vec![to_worker]);
        let to_ui = ToUi::DesktopShortcut { present };
        assert_eq!(encode(&to_ui).unwrap(), want.as_bytes());
        let got: Vec<ToUi> = push_all(&mut LineReader::new(), want.as_bytes());
        assert_eq!(got, vec![to_ui]);
    }
}

/// 目前行程的 handle，讓模擬的寫檔程式通過 pid 的核對。
fn this_process() -> WorkerProcess {
    let mut h = HANDLE::default();
    // SAFETY: 來源與目標都是目前行程，h 是區域變數。
    unsafe {
        let me = GetCurrentProcess();
        DuplicateHandle(me, me, me, &mut h, 0, false, DUPLICATE_SAME_ACCESS).unwrap();
    }
    // SAFETY: h 是剛複製出來的 handle，之後只由這個 OwnedHandle 擁有。
    WorkerProcess::from_handle(unsafe { OwnedHandle::from_raw_handle(h.0) }).unwrap()
}

/// 在同一個行程裡模擬寫檔程式：送出可以操作桌面捷徑的結果，之後執行 `script`。
fn mock_worker(
    script: impl FnOnce(Conn) + Send + 'static,
) -> (RemoteDesktop, thread::JoinHandle<()>) {
    let mut script = Some(script);
    let mut worker = None;
    let mut launch = |name: &str| {
        let name = name.to_string();
        let script = script.take().unwrap();
        worker = Some(thread::spawn(move || {
            let conn = connect(&name, pid()).unwrap();
            conn.send(&ToUi::Finished {
                result: Finished::Installed {
                    kept: Vec::new(),
                    left_behind: false,
                    main_exe: PathBuf::from(r"C:\x\app.exe"),
                    desktop_shortcut: true,
                },
            })
            .unwrap();
            script(conn);
        }));
        Ok(this_process())
    };
    let start = Instant::now();
    let driven = drive(&mut launch, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    // 模擬的寫檔程式不會結束，所以這裡確認沒有等待它。
    assert!(start.elapsed() < Duration::from_secs(4));
    (driven.desktop.unwrap(), worker.unwrap())
}

/// 讀一次要求。
fn request(conn: &mut Conn) -> Vec<ToWorker> {
    conn.recv::<ToWorker>().unwrap()
}

/// 模擬的寫檔程式必須在時限內結束，代表它看到安裝畫面關閉了管道。
#[track_caller]
fn joined(worker: thread::JoinHandle<()>) {
    let start = Instant::now();
    while !worker.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(2), "管道沒有關閉");
        thread::sleep(Duration::from_millis(10));
    }
    worker.join().unwrap();
}

#[test]
fn set_present_傳回實際的狀態_丟棄之後管道關閉() {
    let (mut desktop, worker) = mock_worker(|mut conn| {
        // 第二次回覆和要求相反的值，代表操作失敗。
        for (asked, reply) in [(false, false), (true, false)] {
            assert_eq!(
                request(&mut conn),
                vec![ToWorker::DesktopShortcut { present: asked }]
            );
            conn.send(&ToUi::DesktopShortcut { present: reply })
                .unwrap();
        }
        assert!(request(&mut conn).is_empty());
    });
    assert!(!desktop.set_present(false).unwrap());
    assert!(!desktop.set_present(true).unwrap());
    drop(desktop);
    joined(worker);
}

#[test]
fn set_present_逾時之後一直是錯誤() {
    let (late, wait) = mpsc::channel::<()>();
    let (mut desktop, worker) = mock_worker(move |mut conn| {
        assert_eq!(request(&mut conn).len(), 1);
        wait.recv().unwrap();
        // 延遲的回覆之後，安裝畫面要關閉管道，而且沒有第二次要求。
        conn.send(&ToUi::DesktopShortcut { present: false })
            .unwrap();
        assert!(request(&mut conn).is_empty());
    });
    desktop.wait = Duration::from_millis(200);
    let err = desktop.set_present(false).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::TimedOut);
    assert!(desktop.set_present(true).is_err());
    drop(desktop);
    late.send(()).unwrap();
    joined(worker);
}

#[test]
fn set_present_斷線之後一直是錯誤() {
    let (mut desktop, worker) = mock_worker(drop);
    joined(worker);
    assert!(desktop.set_present(false).is_err());
    assert!(desktop.set_present(false).is_err());
}

#[test]
fn set_present_收到其他訊息是錯誤() {
    let (mut desktop, worker) = mock_worker(|mut conn| {
        assert_eq!(request(&mut conn).len(), 1);
        conn.send(&ToUi::Foreground).unwrap();
        // 不需要丟棄 `RemoteDesktop`，管道就已經關閉。
        assert!(request(&mut conn).is_empty());
    });
    let err = desktop.set_present(false).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    joined(worker);
    assert!(desktop.set_present(false).is_err());
}

/// 在同一個行程裡模擬寫檔程式：送出解除安裝完成的結果，之後執行 `script`。
fn mock_uninstall(
    can_recycle: bool,
    script: impl FnOnce(Conn) + Send + 'static,
) -> (Driven, thread::JoinHandle<()>) {
    let mut script = Some(script);
    let mut worker = None;
    let mut launch = |name: &str| {
        let name = name.to_string();
        let script = script.take().unwrap();
        worker = Some(thread::spawn(move || {
            let conn = connect(&name, pid()).unwrap();
            conn.send(&ToUi::Finished {
                result: Finished::Uninstalled {
                    kept: Vec::new(),
                    more: 0,
                    can_recycle,
                },
            })
            .unwrap();
            script(conn);
        }));
        Ok(this_process())
    };
    let start = Instant::now();
    let driven = drive(&mut launch, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    if can_recycle {
        // 寫檔程式仍在等待，所以 `drive` 不等待它結束。
        assert!(start.elapsed() < Duration::from_secs(4));
    }
    (driven, worker.unwrap())
}

#[test]
fn 不能移到資源回收筒時_drive_不傳回_remote_recycle() {
    // 行程的 handle 是目前行程，`drive` 會等到時間上限。模擬的寫檔程式稍後才關閉管道，
    // 避免在 `accept` 完成之前就關閉。
    let (driven, worker) = mock_uninstall(false, |_conn| {
        thread::sleep(Duration::from_millis(200));
    });
    assert!(driven.recycle.is_none());
    assert!(driven.desktop.is_none());
    joined(worker);
}

#[test]
fn remote_recycle_傳回寫檔程式的結果() {
    let (driven, worker) = mock_uninstall(true, |mut conn| {
        assert_eq!(request(&mut conn), vec![ToWorker::RecycleKept]);
        conn.send(&ToUi::Recycled {
            moved: 2,
            files: vec![Item::Path("a.txt".to_string())],
            dirs: vec![Item::InstallDir],
            more: 3,
        })
        .unwrap();
    });
    assert!(driven.desktop.is_none());
    let got = driven.recycle.unwrap().run().unwrap();
    assert_eq!(
        got,
        RemoteRecycled {
            moved: 2,
            files: vec![Item::Path("a.txt".to_string())],
            dirs: vec![Item::InstallDir],
            more: 3,
        }
    );
    joined(worker);
}

#[test]
fn remote_recycle_寫檔程式斷線是錯誤() {
    let (driven, worker) = mock_uninstall(true, |mut conn| {
        assert_eq!(request(&mut conn).len(), 1);
    });
    assert!(driven.recycle.unwrap().run().is_err());
    joined(worker);
}

#[test]
fn remote_recycle_收到其他訊息是錯誤() {
    let (driven, worker) = mock_uninstall(true, |mut conn| {
        assert_eq!(request(&mut conn).len(), 1);
        conn.send(&ToUi::Foreground).unwrap();
        assert!(request(&mut conn).is_empty());
    });
    let err = driven.recycle.unwrap().run().unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    joined(worker);
}

#[test]
fn 丟棄_remote_recycle_之後管道關閉() {
    let (driven, worker) = mock_uninstall(true, |mut conn| {
        assert!(request(&mut conn).is_empty());
    });
    drop(driven.recycle.unwrap());
    joined(worker);
}
