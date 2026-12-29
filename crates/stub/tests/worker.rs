//! 整合測試（任務單 095）：以一般權限啟動寫檔程式（`stub.exe --worker`），由 `drive` 驅動。
//! 全部使用 `TestEnv` 的暫存位置（整台電腦範圍的測試環境），不寫入 HKLM，也不提升權限。

use std::fs;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, TerminateProcess, WaitForSingleObject,
};

use stub::elevated::{
    Conn, DriveError, Event, Finished, PipeServer, RemoteDesktop, ToUi, ToWorker, WireCause,
    WorkerProcess, drive,
};
use stub::env::testing::{TestEnv, hkcu_key_exists, manifest_for, write_installer};
use stub::ops::desktop::shortcut_name;
use stub::roots::uninstall_dir;

const STUB: &str = env!("CARGO_BIN_EXE_stub");
const APP_EXE: &[u8] = b"MZ fake app";
const README: &[u8] = b"hello";

struct Fixture {
    t: TestEnv,
    installer: PathBuf,
    /// 安裝核心算出來的位置（整台電腦範圍的預設位置）。
    install_dir: PathBuf,
    app_id: String,
}

impl Fixture {
    fn new(big: Option<usize>, tweak: impl FnOnce(&mut payload::Manifest)) -> Fixture {
        let t = TestEnv::new();
        let zeros = vec![0u8; big.unwrap_or(0)];
        let mut files: Vec<(&str, &[u8])> = vec![("app.exe", APP_EXE), ("data/readme.txt", README)];
        if big.is_some() {
            files.push(("data/big.bin", &zeros));
        }
        let mut manifest = manifest_for(&files);
        tweak(&mut manifest);
        let pkg = t.root.join("Pkg");
        fs::create_dir_all(&pkg).unwrap();
        fs::create_dir_all(&t.env_all_users.programs_dir).unwrap();
        fs::create_dir_all(t.root.join("Logs")).unwrap();
        let installer = pkg.join("setup.exe");
        let contents: Vec<&[u8]> = files.iter().map(|f| f.1).collect();
        write_installer(
            &installer,
            &fs::read(STUB).unwrap(),
            &manifest,
            &contents,
            payload::Codec::None,
        );
        let install_dir = t.env_all_users.programs_dir.join(&manifest.folder_name);
        Fixture {
            installer,
            install_dir,
            app_id: manifest.app_id.clone(),
            t,
        }
    }

    fn uninstall_key(&self) -> String {
        format!(
            r"{}\{}",
            self.t.env_all_users.uninstall_key_parent, self.app_id
        )
    }

    fn shortcuts(&self) -> Vec<PathBuf> {
        let mut v = Vec::new();
        files_under(&self.t.env_all_users.start_menu_dir, &mut v);
        v
    }

    fn log(&self) -> PathBuf {
        self.t.root.join("Logs").join("worker.log")
    }

    fn log_text(&self) -> String {
        fs::read_to_string(self.log()).unwrap_or_default()
    }

    /// 寫檔程式的命令列（不含管道名稱和畫面 pid）。
    fn worker_args(&self, pipe: &str, ui_pid: u32, install_to: &Path) -> Command {
        let mut c = Command::new(&self.installer);
        c.args(["--worker", pipe, &ui_pid.to_string(), "--install-to"])
            .arg(install_to)
            .arg("--test-env")
            .arg(&self.t.root)
            .arg(&self.t.reg_root)
            .arg("--log")
            .arg(self.log());
        c
    }

    /// 安裝資料夾以外，暫存根目錄底下的所有檔案（不含 Logs），用來確認什麼都沒有寫入。
    fn snapshot(&self) -> Vec<PathBuf> {
        let mut v = Vec::new();
        files_under(&self.t.root, &mut v);
        v.retain(|p| !p.starts_with(self.t.root.join("Logs")));
        v.sort();
        v
    }

    /// 什麼都沒有裝：沒有安裝資料夾、捷徑、機碼和解除安裝資料夾。
    fn assert_nothing_installed(&self) {
        assert!(!self.install_dir.exists(), "安裝資料夾還在");
        assert!(self.shortcuts().is_empty(), "捷徑還在");
        assert!(!hkcu_key_exists(&self.uninstall_key()), "機碼還在");
        assert!(
            !uninstall_dir(&self.t.env_all_users, &self.app_id).exists(),
            "解除安裝資料夾還在"
        );
    }
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                files_under(&p, out);
            } else {
                out.push(p);
            }
        }
    }
}

fn exit_code(h: &OwnedHandle) -> u32 {
    let raw = HANDLE(h.as_raw_handle());
    let mut code = 0u32;
    // SAFETY: h 是這個測試擁有的行程 handle；code 是區域變數。
    unsafe {
        WaitForSingleObject(raw, 30_000);
        GetExitCodeProcess(raw, &mut code).unwrap();
    }
    code
}

struct Run {
    result: Result<Finished, DriveError>,
    events: Vec<Event>,
    /// 寫檔程式仍在等待桌面捷徑的訊息時是 `Some`。宣告在 `proc` 前面，所以先被丟棄。
    desktop: Option<RemoteDesktop>,
    /// 寫檔程式的行程，用來讀結束碼。
    proc: Option<Reap>,
    elapsed: Duration,
}

/// 測試啟動的寫檔程式。丟棄時確認行程已經結束，逾時就結束這個行程。
struct Reap(OwnedHandle);

impl Reap {
    /// 最多等 `timeout`，傳回行程是否已經結束。
    fn exited(&self, timeout: Duration) -> bool {
        let ms = timeout.as_millis() as u32;
        // SAFETY: handle 是這個測試擁有的行程 handle。
        unsafe { WaitForSingleObject(HANDLE(self.0.as_raw_handle()), ms) == WAIT_OBJECT_0 }
    }
}

impl Drop for Reap {
    fn drop(&mut self) {
        if !self.exited(Duration::from_secs(10)) {
            // SAFETY: handle 指向這個測試自己啟動的行程。
            let _ = unsafe { TerminateProcess(HANDLE(self.0.as_raw_handle()), 99) };
            self.exited(Duration::from_secs(10));
        }
    }
}

/// 啟動寫檔程式並驅動它。`on_event` 在每個事件被記錄之後呼叫。
fn run_worker(
    f: &Fixture,
    pipe_override: Option<&str>,
    ui_pid: u32,
    install_to: &Path,
    cancel: &AtomicBool,
    mut on_event: impl FnMut(&Event),
) -> Run {
    let mut proc: Option<Reap> = None;
    let mut events = Vec::new();
    let start = Instant::now();
    let result = {
        let mut launch = |name: &str| {
            let child = f
                .worker_args(pipe_override.unwrap_or(name), ui_pid, install_to)
                .spawn()?;
            let h = OwnedHandle::from(child);
            proc = Some(Reap(h.try_clone()?));
            WorkerProcess::from_handle(h)
        };
        let mut record = |e: Event| {
            on_event(&e);
            events.push(e);
        };
        drive(&mut launch, &mut record, cancel)
    };
    let (result, desktop) = match result {
        Ok(d) => (Ok(d.finished), d.desktop),
        Err(e) => (Err(e), None),
    };
    Run {
        result,
        desktop,
        events,
        proc,
        elapsed: start.elapsed(),
    }
}

fn assert_nothing_written(f: &Fixture, before: &[PathBuf]) {
    f.assert_nothing_installed();
    assert_eq!(f.snapshot(), before, "暫存根目錄底下多了檔案");
}

#[test]
fn 寫檔程式裝得起來() {
    let f = Fixture::new(None, |_| {});
    let cancel = AtomicBool::new(false);
    let run = run_worker(
        &f,
        None,
        std::process::id(),
        &f.install_dir,
        &cancel,
        |_| {},
    );
    let log = f.log_text();
    let Ok(Finished::Installed { main_exe, .. }) = &run.result else {
        panic!("結果：{:?}，log：\n{log}", run.result);
    };
    assert!(main_exe.starts_with(&f.install_dir), "{main_exe:?}");
    let foreground = run.events.iter().position(|e| *e == Event::Foreground);
    assert!(
        foreground.is_some(),
        "沒有收到 Foreground：{:?}",
        run.events
    );
    let first_progress = run
        .events
        .iter()
        .position(|e| matches!(e, Event::Progress { .. }));
    if let Some(p) = first_progress {
        assert!(foreground < Some(p), "Foreground 要在 Progress 之前");
    }
    assert!(f.install_dir.join("app.exe").is_file());
    assert!(!f.shortcuts().is_empty(), "整台電腦範圍的捷徑不在");
    assert!(hkcu_key_exists(&f.uninstall_key()), "解除安裝資訊機碼不在");
    // 目前使用者範圍什麼都沒有。
    assert!(!f.t.env.programs_dir.exists());
    assert!(!f.t.env.data_dir.exists());
    assert_eq!(exit_code(&run.proc.as_ref().unwrap().0), 0, "log：\n{log}");

    // 拆掉，確認乾淨。
    let journal = uninstall_dir(&f.t.env_all_users, &f.app_id).join(stub::journal::FILE_NAME);
    stub::uninstall::uninstall(&f.t.env_all_users, &journal).unwrap();
    f.assert_nothing_installed();
}

/// 寫檔程式拒絕安裝到 `dir`，而且什麼都沒有寫入。
fn assert_refused(f: &Fixture, dir: &Path) {
    let before = f.snapshot();
    let cancel = AtomicBool::new(false);
    let run = run_worker(f, None, std::process::id(), dir, &cancel, |_| {});
    assert!(
        matches!(
            run.result,
            Ok(Finished::RolledBack {
                cause: WireCause::Other
            })
        ),
        "結果：{:?}，log：\n{}",
        run.result,
        f.log_text()
    );
    assert_eq!(f.snapshot(), before, "暫存根目錄底下的檔案改變了");
    assert_eq!(exit_code(&run.proc.as_ref().unwrap().0), 1);
}

#[test]
fn 第一次安裝時寫檔程式裝到通過檢查的其他位置() {
    let f = Fixture::new(None, |_| {});
    let other = f.t.env_all_users.programs_dir.join("Other");
    let cancel = AtomicBool::new(false);
    let run = run_worker(&f, None, std::process::id(), &other, &cancel, |_| {});
    assert!(
        matches!(run.result, Ok(Finished::Installed { .. })),
        "結果：{:?}，log：\n{}",
        run.result,
        f.log_text()
    );
    assert!(other.join("app.exe").is_file());
    assert!(!f.install_dir.exists());
    let journal = uninstall_dir(&f.t.env_all_users, &f.app_id).join(stub::journal::FILE_NAME);
    stub::uninstall::uninstall(&f.t.env_all_users, &journal).unwrap();
    assert!(!other.exists());
    f.assert_nothing_installed();
}

#[test]
fn 寫檔程式不裝到有內容的其他位置() {
    let f = Fixture::new(None, |_| {});
    let other = f.t.env_all_users.programs_dir.join("Other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("keep.txt"), b"keep").unwrap();
    assert_refused(&f, &other);
    f.assert_nothing_installed();
    assert_eq!(fs::read(other.join("keep.txt")).unwrap(), b"keep");
}

#[test]
fn 已經安裝時寫檔程式不裝到其他位置() {
    let f = Fixture::new(None, |_| {});
    let cancel = AtomicBool::new(false);
    let installed = run_worker(
        &f,
        None,
        std::process::id(),
        &f.install_dir,
        &cancel,
        |_| {},
    );
    assert!(
        matches!(installed.result, Ok(Finished::Installed { .. })),
        "log：\n{}",
        f.log_text()
    );
    drop(installed);
    let other = f.t.env_all_users.programs_dir.join("Other");
    assert_refused(&f, &other);
    assert!(!other.exists());
    let journal = uninstall_dir(&f.t.env_all_users, &f.app_id).join(stub::journal::FILE_NAME);
    stub::uninstall::uninstall(&f.t.env_all_users, &journal).unwrap();
}

#[test]
fn 鎖定在目前使用者時寫檔程式不安裝() {
    let f = Fixture::new(None, |m| {
        m.scope_default = payload::InstallScope::User;
        m.scope_locked = true;
    });
    let before = f.snapshot();
    let cancel = AtomicBool::new(false);
    let run = run_worker(
        &f,
        None,
        std::process::id(),
        &f.install_dir,
        &cancel,
        |_| {},
    );
    assert!(
        matches!(
            run.result,
            Ok(Finished::RolledBack {
                cause: WireCause::Other
            })
        ),
        "結果：{:?}，log：\n{}",
        run.result,
        f.log_text()
    );
    assert_nothing_written(&f, &before);
    assert_eq!(exit_code(&run.proc.as_ref().unwrap().0), 1);
}

#[test]
fn 取消後全部還原() {
    let f = Fixture::new(Some(64 * 1024 * 1024), |_| {});
    let cancel = AtomicBool::new(false);
    let run = run_worker(&f, None, std::process::id(), &f.install_dir, &cancel, |e| {
        if matches!(e, Event::Progress { .. }) {
            cancel.store(true, Ordering::Release);
        }
    });
    let log = f.log_text();
    match &run.result {
        Ok(Finished::Cancelled) => {
            f.assert_nothing_installed();
            eprintln!("取消後全部還原：收到 Cancelled");
        }
        Ok(Finished::Installed { .. }) => eprintln!("取消後全部還原：來不及取消，收到 Installed"),
        other => panic!("結果：{other:?}，log：\n{log}"),
    }
}

#[test]
fn 寫檔程式沒連上就結束() {
    let f = Fixture::new(None, |_| {});
    let cancel = AtomicBool::new(false);
    let run = run_worker(
        &f,
        Some("not-a-pipe-name"),
        std::process::id(),
        &f.install_dir,
        &cancel,
        |_| {},
    );
    assert!(
        matches!(run.result, Err(DriveError::NotConnected(_))),
        "結果：{:?}",
        run.result
    );
    assert!(
        run.elapsed < Duration::from_secs(30),
        "等太久：{:?}",
        run.elapsed
    );
    assert_eq!(exit_code(&run.proc.as_ref().unwrap().0), 3);
    f.assert_nothing_installed();
}

#[test]
fn pid_不符時寫檔程式不動手() {
    let f = Fixture::new(None, |_| {});
    let before = f.snapshot();
    let cancel = AtomicBool::new(false);
    let run = run_worker(&f, None, u32::MAX, &f.install_dir, &cancel, |_| {});
    assert!(
        matches!(run.result, Err(DriveError::NotConnected(_))),
        "結果：{:?}，log：\n{}",
        run.result,
        f.log_text()
    );
    assert_eq!(exit_code(&run.proc.as_ref().unwrap().0), 3);
    assert!(run.events.is_empty(), "不該收到事件：{:?}", run.events);
    assert_nothing_written(&f, &before);
}

#[test]
fn 寫檔程式的參數錯誤() {
    let f = Fixture::new(None, |_| {});
    let pipe = r"\\.\pipe\Dew-00000000000000000000000000000000";
    let root = f.t.root.to_str().unwrap().to_string();
    let reg = f.t.reg_root.clone();
    let to = f.install_dir.to_str().unwrap().to_string();
    let outside = std::env::temp_dir().join("DewWorkerOutside");
    let outside = outside.to_str().unwrap().to_string();
    let test_env = ["--test-env".to_string(), root.clone(), reg.clone()];
    let with = |head: &[&str], tail: &[String]| -> Vec<String> {
        let mut a: Vec<String> = head.iter().map(|s| s.to_string()).collect();
        a.extend(tail.iter().cloned());
        a
    };
    let install = ["--install-to".to_string(), to.clone()];
    let cases: Vec<(&str, Vec<String>)> = vec![
        ("缺 pid", with(&["--worker", pipe], &[])),
        ("pid 是 0", with(&["--worker", pipe, "0"], &install)),
        ("缺 --install-to", with(&["--worker", pipe, "1"], &test_env)),
        (
            "--install-to 不在暫存根目錄底下",
            with(
                &["--worker", pipe, "1", "--install-to", &outside],
                &test_env,
            ),
        ),
        (
            "多一個 --no-ui",
            with(
                &["--worker", pipe, "1"],
                &[install.to_vec(), test_env.to_vec(), vec!["--no-ui".into()]].concat(),
            ),
        ),
        (
            "--log 出現兩次",
            with(
                &["--worker", pipe, "1"],
                &[
                    install.to_vec(),
                    test_env.to_vec(),
                    vec![
                        "--log".into(),
                        f.t.root.join("Logs").join("a.log").to_str().unwrap().into(),
                        "--log".into(),
                        f.t.root.join("Logs").join("b.log").to_str().unwrap().into(),
                    ],
                ]
                .concat(),
            ),
        ),
    ];
    let before = f.snapshot();
    for (name, args) in cases {
        let code = Command::new(&f.installer)
            .args(&args)
            .status()
            .unwrap()
            .code();
        assert_eq!(code, Some(2), "{name}");
    }
    assert_nothing_written(&f, &before);
}

/// 建立桌面捷徑的安裝檔。
fn with_shortcut() -> Fixture {
    Fixture::new(None, |m| m.desktop_shortcut = true)
}

fn desktop_link(f: &Fixture) -> PathBuf {
    let desktop = f.t.env_all_users.desktop_dir.clone().unwrap();
    let name = shortcut_name(
        &manifest_for(&[("app.exe", APP_EXE)]).app_name,
        &f.install_dir.join("app.exe"),
    );
    desktop.join(name)
}

/// 安裝完成，而且寫檔程式仍在等待。
fn installed_waiting(f: &Fixture) -> Run {
    let cancel = AtomicBool::new(false);
    let run = run_worker(f, None, std::process::id(), &f.install_dir, &cancel, |_| {});
    assert!(
        matches!(
            run.result,
            Ok(Finished::Installed {
                desktop_shortcut: true,
                ..
            })
        ),
        "結果：{:?}，log：\n{}",
        run.result,
        f.log_text()
    );
    assert!(run.desktop.is_some());
    assert!(desktop_link(f).is_file());
    run
}

/// 不經過 `drive`，由測試自己持有管道。讀到安裝結果為止。
/// 傳回值的順序讓管道在行程之前被丟棄。
fn raw_installed(f: &Fixture) -> (Conn, Reap) {
    let server = PipeServer::create().unwrap();
    let child = f
        .worker_args(server.name(), std::process::id(), &f.install_dir)
        .spawn()
        .unwrap();
    let pid = child.id();
    let proc = Reap(OwnedHandle::from(child));
    let mut conn = server
        .accept(pid, Duration::from_secs(60), &|| false)
        .unwrap();
    loop {
        let msgs = conn.recv::<ToUi>().unwrap();
        assert!(!msgs.is_empty(), "斷線，log：\n{}", f.log_text());
        let done = msgs.iter().any(|m| {
            matches!(
                m,
                ToUi::Finished {
                    result: Finished::Installed {
                        desktop_shortcut: true,
                        ..
                    }
                }
            )
        });
        if done {
            return (conn, proc);
        }
    }
}

#[test]
fn 完成後移除和建立桌面捷徑_丟棄之後寫檔程式結束() {
    let f = with_shortcut();
    let mut run = installed_waiting(&f);
    let desktop = run.desktop.as_mut().unwrap();
    assert!(!desktop.set_present(false).unwrap());
    assert!(!desktop_link(&f).exists());
    assert!(desktop.set_present(true).unwrap());
    assert!(desktop_link(&f).is_file());
    let proc = run.proc.as_ref().unwrap();
    assert!(!proc.exited(Duration::ZERO), "寫檔程式太早結束");
    run.desktop = None;
    assert!(proc.exited(Duration::from_secs(2)), "寫檔程式沒有結束");
    assert_eq!(exit_code(&proc.0), 0, "log：\n{}", f.log_text());
}

#[test]
fn 送出要求後立即關閉管道_仍然會移除() {
    let f = with_shortcut();
    let (conn, proc) = raw_installed(&f);
    conn.send(&ToWorker::DesktopShortcut { present: false })
        .unwrap();
    drop(conn);
    assert!(proc.exited(Duration::from_secs(10)), "寫檔程式沒有結束");
    assert!(!desktop_link(&f).exists(), "log：\n{}", f.log_text());
    assert_eq!(exit_code(&proc.0), 0);
}

#[test]
fn 沒有桌面捷徑時寫檔程式自行結束() {
    let f = Fixture::new(None, |_| {});
    let cancel = AtomicBool::new(false);
    let run = run_worker(
        &f,
        None,
        std::process::id(),
        &f.install_dir,
        &cancel,
        |_| {},
    );
    assert!(
        matches!(
            run.result,
            Ok(Finished::Installed {
                desktop_shortcut: false,
                ..
            })
        ),
        "結果：{:?}",
        run.result
    );
    assert!(run.desktop.is_none());
    let proc = run.proc.as_ref().unwrap();
    assert!(proc.exited(Duration::from_secs(10)), "寫檔程式沒有結束");
    assert_eq!(exit_code(&proc.0), 0);
}

#[test]
fn 完成後收到取消_安裝結果不變() {
    let f = with_shortcut();
    let (mut conn, proc) = raw_installed(&f);
    conn.send(&ToWorker::Cancel).unwrap();
    conn.send(&ToWorker::DesktopShortcut { present: false })
        .unwrap();
    assert_eq!(
        conn.recv::<ToUi>().unwrap(),
        vec![ToUi::DesktopShortcut { present: false }]
    );
    assert!(!proc.exited(Duration::ZERO), "寫檔程式太早結束");
    drop(conn);
    assert!(proc.exited(Duration::from_secs(2)), "寫檔程式沒有結束");
    assert_eq!(exit_code(&proc.0), 0);
    assert!(f.install_dir.join("app.exe").is_file());
    assert!(hkcu_key_exists(&f.uninstall_key()));
}

#[test]
fn 寫檔程式等待期間可以解除安裝() {
    let f = with_shortcut();
    let mut run = installed_waiting(&f);
    let journal = uninstall_dir(&f.t.env_all_users, &f.app_id).join(stub::journal::FILE_NAME);
    let done = stub::uninstall::uninstall(&f.t.env_all_users, &journal).unwrap();
    assert!(done.report.is_clean(), "{done:?}");
    assert!(!run.proc.as_ref().unwrap().exited(Duration::ZERO));
    f.assert_nothing_installed();
    assert!(!desktop_link(&f).exists());
    // 程式已經移除，不可以建立指向它的捷徑。
    assert!(!run.desktop.as_mut().unwrap().set_present(true).unwrap());
    assert!(!desktop_link(&f).exists(), "log：\n{}", f.log_text());
    run.desktop = None;
    let proc = run.proc.as_ref().unwrap();
    assert!(proc.exited(Duration::from_secs(2)), "寫檔程式沒有結束");
    assert_eq!(exit_code(&proc.0), 0, "log：\n{}", f.log_text());
}
