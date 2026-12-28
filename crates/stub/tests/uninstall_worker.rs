//! 整合測試（任務單 097）：以一般權限啟動解除安裝的寫檔程式（`uninstall.exe --worker … --uninstall`）。
//! 任務單 106 另外加上從解除安裝原檔開始、不開畫面的解除安裝。
//! 全部使用 `TestEnv` 的暫存位置，不寫入 HKLM，也不提升權限。

use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::AtomicBool;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{
    CREATE_SUSPENDED, GetExitCodeProcess, WaitForSingleObject,
};

use stub::elevated::{
    DriveError, Event, Finished, PipeServer, RemoteRecycle, ToUi, WorkerProcess, drive,
};
use stub::env::testing::{TestEnv, hkcu_key_exists, manifest_for, write_installer};
use stub::item::Item;
use stub::product::TRASH_DIR_NAME;
use stub::roots::uninstall_dir;

const STUB: &str = env!("CARGO_BIN_EXE_stub");
const APP_EXE: &[u8] = b"MZ fake app";
const README: &[u8] = b"hello";
/// 暫存那份寫在記錄檔的最後一行。
const COPY_DONE: &str = "暫存那份結束";
const WAIT: Duration = Duration::from_secs(30);

struct Fixture {
    t: TestEnv,
    installer: PathBuf,
    /// 安裝核心算出來的位置（整台電腦範圍的預設位置）。
    install_dir: PathBuf,
    app_id: String,
}

impl Fixture {
    fn new() -> Fixture {
        let t = TestEnv::new();
        let files: [(&str, &[u8]); 2] = [("app.exe", APP_EXE), ("data/readme.txt", README)];
        let manifest = manifest_for(&files);
        let pkg = t.root.join("Pkg");
        fs::create_dir_all(&pkg).unwrap();
        fs::create_dir_all(&t.env_all_users.programs_dir).unwrap();
        fs::create_dir_all(t.root.join("Logs")).unwrap();
        let installer = pkg.join("setup.exe");
        write_installer(
            &installer,
            &fs::read(STUB).unwrap(),
            &manifest,
            &[APP_EXE, README],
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

    /// 由寫檔程式安裝到整台電腦範圍的測試環境。
    fn installed() -> Fixture {
        let f = Fixture::new();
        f.install();
        f
    }

    fn install(&self) {
        let run = run_drive(&self.installer, |c| {
            c.arg("--install-to").arg(&self.install_dir);
            self.test_args(c, "install.log");
        });
        assert!(
            matches!(run.result, Ok(Finished::Installed { .. })),
            "結果：{:?}，log：\n{}",
            run.result,
            self.log_text("install.log")
        );
        assert_eq!(exit_code(&run.proc), 0);
    }

    fn test_args(&self, c: &mut Command, log: &str) {
        c.arg("--test-env")
            .arg(&self.t.root)
            .arg(&self.t.reg_root)
            .arg("--log")
            .arg(self.t.root.join("Logs").join(log));
    }

    fn udir(&self) -> PathBuf {
        uninstall_dir(&self.t.env_all_users, &self.app_id)
    }

    fn uninstaller(&self) -> PathBuf {
        self.udir().join("uninstall.exe")
    }

    fn trash(&self) -> PathBuf {
        self.t.env_all_users.data_dir.join(TRASH_DIR_NAME)
    }

    /// 以解除安裝的寫檔程式執行 `exe`，並由 `drive` 驅動。
    fn uninstall_with(&self, exe: &Path) -> Run {
        run_drive(exe, |c| {
            c.arg("--uninstall");
            self.test_args(c, "uninstall.log");
        })
    }

    fn uninstall(&self) -> Run {
        self.uninstall_with(&self.uninstaller())
    }

    /// 安裝到目前使用者範圍的測試環境，回傳安裝資料夾。
    fn install_current_user(&self) -> PathBuf {
        fs::create_dir_all(&self.t.env.start_menu_dir).unwrap();
        fs::create_dir_all(&self.t.env.programs_dir).unwrap();
        let dir = self.t.env.programs_dir.join("Foo");
        stub::install::install(&self.t.env, &self.installer, &dir).unwrap();
        dir
    }

    /// 執行解除安裝的原檔（`--no-ui`），等暫存那份做完，回傳記錄。
    /// 之後清掉暫存那份，讓 `TestEnv` 能刪除暫存根目錄。
    fn uninstall_without_ui(&self, exe: &Path, log: &str) -> String {
        let mut c = Command::new(exe);
        self.test_args(&mut c, log);
        let mut child = c.arg("--no-ui").spawn().unwrap();
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if start.elapsed() >= WAIT {
                // 只結束這個測試自己啟動的行程。
                let _ = child.kill();
                panic!("解除安裝的原檔沒有結束，log：\n{}", self.log_text(log));
            }
            sleep(Duration::from_millis(50));
        };
        assert!(status.success(), "log：\n{}", self.log_text(log));
        while self.log_text(log).lines().last() != Some(COPY_DONE) {
            assert!(
                start.elapsed() < WAIT,
                "等不到「{COPY_DONE}」，log：\n{}",
                self.log_text(log)
            );
            sleep(Duration::from_millis(50));
        }
        // 暫存那份的行程可能還沒完全結束，所以重試。
        loop {
            let swept = stub::self_delete::sweep(&self.t.env, Path::new(STUB));
            if swept.skipped.is_empty() {
                break;
            }
            assert!(start.elapsed() < WAIT, "清不掉暫存那份：{swept:?}");
            sleep(Duration::from_millis(100));
        }
        self.log_text(log)
    }

    fn uninstall_key(&self) -> String {
        format!(
            r"{}\{}",
            self.t.env_all_users.uninstall_key_parent, self.app_id
        )
    }

    fn log_text(&self, name: &str) -> String {
        fs::read_to_string(self.t.root.join("Logs").join(name)).unwrap_or_default()
    }

    /// 暫存根目錄底下的所有檔案（不含 Logs）。
    fn snapshot(&self) -> Vec<PathBuf> {
        let mut v = Vec::new();
        files_under(&self.t.root, &mut v);
        v.retain(|p| !p.starts_with(self.t.root.join("Logs")));
        v.sort();
        v
    }

    fn assert_nothing_installed(&self) {
        let log = self.log_text("uninstall.log");
        assert!(
            !hkcu_key_exists(&self.uninstall_key()),
            "機碼還在，log：\n{log}"
        );
        assert!(!self.install_dir.exists(), "安裝資料夾還在，log：\n{log}");
        let mut shortcuts = Vec::new();
        files_under(&self.t.env_all_users.start_menu_dir, &mut shortcuts);
        assert!(shortcuts.is_empty(), "捷徑還在，log：\n{log}");
        assert!(!self.udir().exists(), "解除安裝資料夾還在，log：\n{log}");
    }

    /// 什麼都沒有動：檔案清單跟 `before` 一樣，機碼還在。
    fn assert_untouched(&self, before: &[PathBuf]) {
        assert_eq!(self.snapshot(), before);
        assert!(hkcu_key_exists(&self.uninstall_key()), "機碼不在");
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
    /// 寫檔程式的行程 handle 複本，用來讀結束碼。
    proc: OwnedHandle,
    /// 寫檔程式仍在等待移到資源回收筒的要求時是 `Some`。這個檔案的測試不可以呼叫它的
    /// `run`，因為寫檔程式使用真正的資源回收筒。
    recycle: Option<RemoteRecycle>,
}

/// 啟動 `exe --worker <管道> <pid> …` 並驅動它。`args` 加上後面的參數。
fn run_drive(exe: &Path, args: impl Fn(&mut Command)) -> Run {
    run_drive_named(exe, None, args)
}

fn run_drive_named(exe: &Path, pipe: Option<&str>, args: impl Fn(&mut Command)) -> Run {
    let mut proc: Option<OwnedHandle> = None;
    let mut events = Vec::new();
    let result = {
        let mut launch = |name: &str| {
            let mut c = Command::new(exe);
            c.args([
                "--worker",
                pipe.unwrap_or(name),
                &std::process::id().to_string(),
            ]);
            args(&mut c);
            let h = OwnedHandle::from(c.spawn()?);
            proc = Some(h.try_clone()?);
            WorkerProcess::from_handle(h)
        };
        let mut record = |e: Event| events.push(e);
        drive(&mut launch, &mut record, &AtomicBool::new(false))
    };
    let (result, recycle) = match result {
        Ok(d) => (Ok(d.finished), d.recycle),
        Err(e) => (Err(e), None),
    };
    Run {
        result,
        events,
        proc: proc.expect("沒有啟動寫檔程式"),
        recycle,
    }
}

/// 結果是 `expected`，結束碼是 `code`。
fn assert_run(f: &Fixture, run: &Run, expected: &Finished, code: u32) {
    let log = f.log_text("uninstall.log");
    match &run.result {
        Ok(got) => assert_eq!(got, expected, "log：\n{log}"),
        Err(e) => panic!("{e:?}，log：\n{log}"),
    }
    assert_eq!(exit_code(&run.proc), code, "log：\n{log}");
}

#[test]
fn 寫檔程式拆得乾淨() {
    let f = Fixture::installed();
    let run = f.uninstall();
    assert_run(
        &f,
        &run,
        &Finished::Uninstalled {
            kept: vec![],
            more: 0,
            can_recycle: false,
        },
        0,
    );
    assert_eq!(run.events.first(), Some(&Event::Foreground));
    // 沒有保留檔案時，寫檔程式不等待要求，上面的結束碼代表它自己結束了。
    assert!(run.recycle.is_none());
    f.assert_nothing_installed();
    let mut moved = Vec::new();
    files_under(&f.trash(), &mut moved);
    assert_eq!(moved.len(), 1, "{moved:?}");
    let swept = stub::self_delete::sweep_trash(&f.t.env_all_users);
    assert_eq!(swept.removed, moved, "{swept:?}");
    assert!(!f.trash().exists());
}

/// 暫停中的行程。丟棄時結束並等待它，測試失敗時也不會留下行程。
struct Suspended(Child);

impl Drop for Suspended {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// 解除安裝畫面由原檔直接開啟時，寫檔程式執行的期間原檔仍在執行中（任務單 109）。
#[test]
fn 解除安裝程式開著時_寫檔程式照樣拆得乾淨() {
    let f = Fixture::installed();
    let mut c = Command::new(f.uninstaller());
    // 暫停的行程不會執行任何程式碼。仍然給測試環境的參數，避免它意外以正式環境執行。
    f.test_args(&mut c, "suspended.log");
    c.arg("--no-ui")
        .current_dir(&f.t.env_all_users.data_dir)
        .creation_flags(CREATE_SUSPENDED.0);
    let ui = Suspended(c.spawn().unwrap());
    let run = f.uninstall();
    assert_run(
        &f,
        &run,
        &Finished::Uninstalled {
            kept: vec![],
            more: 0,
            can_recycle: false,
        },
        0,
    );
    f.assert_nothing_installed();
    let mut moved = Vec::new();
    files_under(&f.trash(), &mut moved);
    assert_eq!(moved.len(), 1, "{moved:?}");
    drop(ui);
    let swept = stub::self_delete::sweep_trash(&f.t.env_all_users);
    assert!(!f.trash().exists(), "{swept:?}");
}

#[test]
fn 使用者改過的檔案留著() {
    let f = Fixture::installed();
    let readme = f.install_dir.join("data").join("readme.txt");
    fs::write(&readme, "使用者改過").unwrap();
    let mut run = f.uninstall();
    // 寫檔程式和這個測試是同一個帳號，所以它等待移到資源回收筒的要求。丟棄之後管道關閉。
    assert!(
        run.recycle.take().is_some(),
        "log：\n{}",
        f.log_text("uninstall.log")
    );
    let expected = Finished::Uninstalled {
        kept: vec![Item::Path(r"data\readme.txt".to_string())],
        more: 0,
        can_recycle: true,
    };
    assert_run(&f, &run, &expected, 0);
    let mut left = Vec::new();
    files_under(&f.install_dir, &mut left);
    assert_eq!(left, vec![readme.clone()], "不能留下 `.dew-keep-` 連結");
    assert_eq!(fs::read_to_string(&readme).unwrap(), "使用者改過");
    assert!(!f.install_dir.join("app.exe").exists());
    assert!(!f.udir().exists());
}

#[test]
fn 程式開著時什麼都不動() {
    let f = Fixture::installed();
    let before = f.snapshot();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(f.install_dir.join("app.exe"))
        .unwrap();
    let run = f.uninstall();
    let log = f.log_text("uninstall.log");
    let Ok(Finished::UninstallInUse { apps }) = &run.result else {
        panic!("結果：{:?}，log：\n{log}", run.result);
    };
    assert!(!apps.is_empty());
    assert_eq!(exit_code(&run.proc), 1);
    drop(locked);
    f.assert_untouched(&before);
}

#[test]
fn 安裝檔收到_uninstall_不動手() {
    let f = Fixture::installed();
    let before = f.snapshot();
    let run = f.uninstall_with(&f.installer);
    assert_run(&f, &run, &Finished::UninstallFailed { removed: false }, 1);
    f.assert_untouched(&before);
}

#[test]
fn 目前使用者範圍的解除安裝程式不動手() {
    let f = Fixture::new();
    fs::create_dir_all(&f.t.env.start_menu_dir).unwrap();
    fs::create_dir_all(&f.t.env.programs_dir).unwrap();
    let dir = f.t.env.programs_dir.join("Foo");
    stub::install::install(&f.t.env, &f.installer, &dir).unwrap();
    let before = f.snapshot();
    let key = format!(r"{}\{}", f.t.env.uninstall_key_parent, f.app_id);
    let exe = uninstall_dir(&f.t.env, &f.app_id).join("uninstall.exe");
    let run = f.uninstall_with(&exe);
    assert_run(&f, &run, &Finished::UninstallFailed { removed: false }, 1);
    assert_eq!(f.snapshot(), before);
    assert!(hkcu_key_exists(&key));
}

#[test]
fn 沒連上管道時不動手() {
    let f = Fixture::installed();
    let before = f.snapshot();
    let run = run_drive_named(&f.uninstaller(), Some("not-a-pipe-name"), |c| {
        c.arg("--uninstall");
        f.test_args(c, "uninstall.log");
    });
    assert!(
        matches!(run.result, Err(DriveError::NotConnected(_))),
        "結果：{:?}",
        run.result
    );
    assert_eq!(exit_code(&run.proc), 3);
    f.assert_untouched(&before);
}

#[test]
fn 畫面中途關閉也會拆完() {
    let f = Fixture::installed();
    let server = PipeServer::create().unwrap();
    let mut c = Command::new(f.uninstaller());
    c.args([
        "--worker",
        server.name(),
        &std::process::id().to_string(),
        "--uninstall",
    ]);
    f.test_args(&mut c, "uninstall.log");
    let child = c.spawn().unwrap();
    let pid = child.id();
    let proc = OwnedHandle::from(child);
    let mut conn = server
        .accept(pid, Duration::from_secs(30), &|| false)
        .unwrap();
    let first: Vec<ToUi> = conn.recv().unwrap();
    assert_eq!(first.first(), Some(&ToUi::Foreground), "{first:?}");
    drop(conn);
    let code = exit_code(&proc);
    assert_eq!(code, 0, "log：\n{}", f.log_text("uninstall.log"));
    f.assert_nothing_installed();
}

#[test]
fn 整台電腦範圍_沒有畫面_從原檔開始拆得乾淨() {
    let f = Fixture::installed();
    let log = f.uninstall_without_ui(&f.uninstaller(), "uninstall.log");
    assert!(log.contains("完成：拆掉"), "log：\n{log}");
    f.assert_nothing_installed();
}

#[test]
fn 兩種範圍都安裝_只拆自己的範圍() {
    // 拆整台電腦範圍，目前使用者範圍要留著。
    let f = Fixture::installed();
    let user_dir = f.install_current_user();
    let user_udir = uninstall_dir(&f.t.env, &f.app_id);
    let user_key = format!(r"{}\{}", f.t.env.uninstall_key_parent, f.app_id);
    let log = f.uninstall_without_ui(&f.uninstaller(), "uninstall.log");
    assert!(log.contains("完成：拆掉"), "log：\n{log}");
    f.assert_nothing_installed();
    assert!(user_dir.join("app.exe").is_file(), "log：\n{log}");
    assert!(user_dir.join("data").join("readme.txt").is_file());
    assert!(user_udir.join(stub::journal::FILE_NAME).is_file());
    assert!(user_udir.join("uninstall.exe").is_file());
    assert!(hkcu_key_exists(&user_key));

    // 反過來拆目前使用者範圍，整台電腦範圍要留著。
    let f = Fixture::installed();
    let user_dir = f.install_current_user();
    let user_udir = uninstall_dir(&f.t.env, &f.app_id);
    let user_key = format!(r"{}\{}", f.t.env.uninstall_key_parent, f.app_id);
    let log = f.uninstall_without_ui(&user_udir.join("uninstall.exe"), "uninstall.log");
    assert!(log.contains("完成：拆掉"), "log：\n{log}");
    assert!(!user_dir.exists(), "log：\n{log}");
    assert!(!user_udir.exists(), "log：\n{log}");
    assert!(!hkcu_key_exists(&user_key));
    assert!(f.install_dir.join("app.exe").is_file(), "log：\n{log}");
    assert!(f.udir().join(stub::journal::FILE_NAME).is_file());
    assert!(f.uninstaller().is_file());
    assert!(hkcu_key_exists(&f.uninstall_key()));
}

#[test]
fn 解除安裝後可以再安裝() {
    let f = Fixture::installed();
    let run = f.uninstall();
    assert_run(
        &f,
        &run,
        &Finished::Uninstalled {
            kept: vec![],
            more: 0,
            can_recycle: false,
        },
        0,
    );
    assert!(f.trash().exists());
    f.install();
    assert!(f.uninstaller().is_file());
    assert!(!f.trash().exists(), "{}", f.log_text("install.log"));
}
