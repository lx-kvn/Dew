use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};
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
        }),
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
        }),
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
    let line = encode(&ToWorker::Cancel).unwrap();
    let got: Vec<ToWorker> = push_all(&mut LineReader::new(), &line);
    assert_eq!(got, vec![ToWorker::Cancel]);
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
