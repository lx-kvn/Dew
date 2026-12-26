//! 整合測試（任務單 157）：以真的 stub.exe 加上負載執行 `/quiet` 安裝。
//! 一律帶 `--test-env`，每個測試使用自己的暫存資料夾和 `HKCU\Software\DewTest\<隨機>`。
//!
//! 一部分輔助程式和 `silent_uninstall.rs` 相同。每個整合測試檔案是獨立的程式，重複這些
//! 程式比建立共用模組簡單。

use std::fs::{self, File};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use payload::InstallScope;
use stub::env::Env;
use stub::env::testing::{TestEnv, hkcu_key_exists, manifest_for, write_installer};
use stub::product::LOGS_DIR_NAME;
use stub::roots::uninstall_dir;

const STUB: &str = env!("CARGO_BIN_EXE_stub");
const WAIT: Duration = Duration::from_secs(60);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const APP_ID: &str = "0123456789abcdef0123456789abcdef";
const APP_EXE: &[u8] = b"MZ fake app";
const README: &[u8] = b"hello";

/// 有這個環境變數時，這支測試程式是開著檔案的子行程。值是要開啟的檔案。
const HOLD: &str = "DEW_SILENT_HOLD";
/// 子行程開好檔案之後建立的檔案。
const HOLD_READY: &str = "DEW_SILENT_HOLD_READY";
/// 擔任子行程的測試。
const HOLD_TEST: &str = "擔任開著檔案的子行程";

/// 丟棄時結束並等待子行程，測試失敗時也一樣。
struct Holder(Child);

impl Holder {
    /// 開啟沒有視窗、開著 `file` 的子行程，等它開好檔案。`ready` 是通知用的檔案。
    fn start(file: &Path, ready: &Path) -> Holder {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([HOLD_TEST, "--exact", "--test-threads=1"])
            .env(HOLD, file)
            .env(HOLD_READY, ready)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .expect("無法開啟子行程");
        let mut child = Holder(child);
        let start = Instant::now();
        while !ready.exists() {
            assert!(child.running(), "子行程提早結束");
            assert!(start.elapsed() < WAIT, "子行程沒有準備好");
            sleep(Duration::from_millis(50));
        }
        child
    }

    fn running(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// 執行程式並傳回結束代碼。超過時間代表程式停在某個視窗，這時結束它並讓測試失敗。
fn run(exe: &Path, args: &[String]) -> i32 {
    let mut child = Command::new(exe).args(args).spawn().expect("啟動失敗");
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code().expect("沒有結束碼");
        }
        if start.elapsed() > WAIT {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{} 沒有結束：{args:?}", exe.display());
        }
        sleep(Duration::from_millis(20));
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

/// 要打包的安裝檔內容。
#[derive(Clone, Copy)]
struct Package {
    version: &'static str,
    readme: &'static [u8],
    scope: InstallScope,
    locked: bool,
}

const V1: Package = Package {
    version: "1.2.3",
    readme: README,
    scope: InstallScope::User,
    locked: false,
};

/// 說明檔內容不同的新版。
const V2: Package = Package {
    version: "1.3.0",
    readme: b"hello again",
    ..V1
};

struct Fixture {
    t: TestEnv,
}

impl Fixture {
    fn new() -> Fixture {
        Fixture { t: TestEnv::new() }
    }

    /// 已經以 `/quiet` 安裝 `package` 的環境。
    fn installed(package: Package) -> Fixture {
        let f = Fixture::new();
        assert_eq!(f.install(package, &["/quiet"]), 0, "{}", f.log(&f.t.env));
        f
    }

    /// 打包 `package`，回傳安裝檔的位置。
    fn pack(&self, package: Package) -> PathBuf {
        let files: [(&str, &[u8]); 2] = [("app.exe", APP_EXE), ("data/readme.txt", package.readme)];
        let mut manifest = manifest_for(&files);
        manifest.app_version = package.version.into();
        manifest.scope_default = package.scope;
        manifest.scope_locked = package.locked;
        let pkg = self.t.root.join("Pkg");
        fs::create_dir_all(&pkg).unwrap();
        let installer = pkg.join(format!("setup-{}.exe", package.version));
        write_installer(
            &installer,
            &fs::read(STUB).unwrap(),
            &manifest,
            &[APP_EXE, package.readme],
            payload::Codec::None,
        );
        installer
    }

    fn test_env_args(&self) -> Vec<String> {
        vec![
            "--test-env".into(),
            self.t.root.to_str().unwrap().into(),
            self.t.reg_root.clone(),
        ]
    }

    /// 以 `args` 執行 `exe`，後面加上測試環境。
    fn run(&self, exe: &Path, args: &[&str]) -> i32 {
        let mut all: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        all.extend(self.test_env_args());
        run(exe, &all)
    }

    fn install(&self, package: Package, args: &[&str]) -> i32 {
        self.run(&self.pack(package), args)
    }

    fn log(&self, env: &Env) -> String {
        let path = env
            .data_dir
            .join(LOGS_DIR_NAME)
            .join(format!("{APP_ID}-install.log"));
        fs::read_to_string(path).unwrap_or_default()
    }

    fn assert_installed(&self, env: &Env, package: Package) {
        let dir = env.programs_dir.join("TestApp");
        assert_eq!(fs::read(dir.join("app.exe")).unwrap(), APP_EXE);
        assert_eq!(
            fs::read(dir.join("data").join("readme.txt")).unwrap(),
            package.readme
        );
        assert!(
            uninstall_dir(env, APP_ID).join("uninstall.exe").is_file(),
            "沒有解除安裝程式"
        );
        assert!(hkcu_key_exists(&uninstall_key(env)), "沒有機碼");
        assert!(!shortcuts(env).is_empty(), "沒有捷徑");
    }

    fn assert_not_installed(&self, env: &Env) {
        assert!(!env.programs_dir.join("TestApp").exists());
        assert!(!uninstall_dir(env, APP_ID).exists());
        assert!(!hkcu_key_exists(&uninstall_key(env)));
        assert!(shortcuts(env).is_empty());
    }

    /// 目前使用者範圍的安裝資料夾、解除安裝資料夾和捷徑裡每個檔案的內容。
    fn snapshot(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut paths = shortcuts(&self.t.env);
        files_under(&self.install_dir(), &mut paths);
        files_under(&uninstall_dir(&self.t.env, APP_ID), &mut paths);
        paths.sort();
        paths
            .into_iter()
            .map(|p| {
                let bytes = fs::read(&p).unwrap();
                (p, bytes)
            })
            .collect()
    }

    fn assert_unchanged(&self, before: &[(PathBuf, Vec<u8>)]) {
        assert_eq!(self.snapshot(), before);
        assert!(hkcu_key_exists(&uninstall_key(&self.t.env)));
    }

    fn install_dir(&self) -> PathBuf {
        self.t.env.programs_dir.join("TestApp")
    }

    fn readme(&self) -> PathBuf {
        self.install_dir().join("data").join("readme.txt")
    }
}

fn uninstall_key(env: &Env) -> String {
    format!(r"{}\{APP_ID}", env.uninstall_key_parent)
}

fn shortcuts(env: &Env) -> Vec<PathBuf> {
    let mut v = Vec::new();
    files_under(&env.start_menu_dir, &mut v);
    v
}

#[test]
fn 擔任開著檔案的子行程() {
    let (Some(path), Some(ready)) = (std::env::var_os(HOLD), std::env::var_os(HOLD_READY)) else {
        return;
    };
    let _file = File::open(path).unwrap();
    fs::write(ready, b"ready").unwrap();
    // 正常情況下會被安裝檔或測試結束。
    sleep(Duration::from_secs(120));
}

#[test]
fn 第一次安裝() {
    let f = Fixture::installed(V1);
    f.assert_installed(&f.t.env, V1);
    f.assert_not_installed(&f.t.env_all_users);
    let log = f.log(&f.t.env);
    for text in [
        " install ",
        "Scope: current user",
        &format!("Folder: {}", f.install_dir().display()),
        "New install of version 1.2.3.",
        "Installed.",
    ] {
        assert!(log.contains(text), "{text}：{log}");
    }
    assert!(log.trim_end().ends_with("Exit code: 0"), "{log}");
    assert!(f.log(&f.t.env_all_users).is_empty());
}

#[test]
fn 指定範圍() {
    let f = Fixture::new();
    assert_eq!(f.install(V1, &["/quiet", "/allusers"]), 0);
    f.assert_installed(&f.t.env_all_users, V1);
    f.assert_not_installed(&f.t.env);
    assert!(f.log(&f.t.env_all_users).contains("Scope: all users"));

    // 打包的預設範圍是所有使用者，參數改成目前使用者。
    let f = Fixture::new();
    let package = Package {
        scope: InstallScope::Machine,
        ..V1
    };
    assert_eq!(f.install(package, &["/quiet", "/currentuser"]), 0);
    f.assert_installed(&f.t.env, package);
    f.assert_not_installed(&f.t.env_all_users);
}

#[test]
fn 安裝之後解除安裝() {
    let f = Fixture::installed(V1);
    let exe = uninstall_dir(&f.t.env, APP_ID).join("uninstall.exe");
    assert_eq!(f.run(&exe, &["/quiet"]), 0);
    f.assert_not_installed(&f.t.env);
}

#[test]
fn 重新安裝和更新() {
    let f = Fixture::installed(V1);
    assert_eq!(f.install(V1, &["/quiet"]), 0, "{}", f.log(&f.t.env));
    assert!(f.log(&f.t.env).contains("Reinstalling version 1.2.3."));

    fs::write(f.readme(), b"user edited this").unwrap();
    assert_eq!(f.install(V2, &["/quiet"]), 0, "{}", f.log(&f.t.env));
    f.assert_installed(&f.t.env, V2);
    let log = f.log(&f.t.env);
    assert!(log.contains("Updating from 1.2.3 to 1.3.0."), "{log}");
    let kept = log
        .lines()
        .find_map(|l| l.split_once("Kept modified file: "))
        .map(|(_, path)| PathBuf::from(path))
        .unwrap_or_else(|| panic!("沒有記錄保留的檔案：{log}"));
    assert_eq!(fs::read(kept).unwrap(), b"user edited this");
}

#[test]
fn 較舊的版本() {
    let f = Fixture::installed(V2);
    let before = f.snapshot();
    assert_eq!(f.install(V1, &["/quiet"]), 12, "{}", f.log(&f.t.env));
    f.assert_unchanged(&before);
    let log = f.log(&f.t.env);
    assert!(
        log.contains("A newer version (1.3.0) is installed. Use /allowdowngrade to replace it."),
        "{log}"
    );

    assert_eq!(
        f.install(V1, &["/quiet", "/allowdowngrade"]),
        0,
        "{}",
        f.log(&f.t.env)
    );
    f.assert_installed(&f.t.env, V1);
    assert!(
        f.log(&f.t.env)
            .contains("Replacing newer version 1.3.0 with 1.2.3.")
    );
}

#[test]
fn 預設資料夾已經有其他檔案() {
    let f = Fixture::new();
    fs::create_dir_all(f.install_dir()).unwrap();
    let other = f.install_dir().join("other.txt");
    fs::write(&other, b"keep").unwrap();

    assert_eq!(f.install(V1, &["/quiet"]), 13, "{}", f.log(&f.t.env));

    let mut files = Vec::new();
    files_under(&f.t.env.programs_dir, &mut files);
    assert_eq!(files, std::slice::from_ref(&other));
    assert_eq!(fs::read(&other).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&f.t.env.programs_dir).unwrap().count(), 1);
    assert!(!uninstall_dir(&f.t.env, APP_ID).exists());
    assert!(!hkcu_key_exists(&uninstall_key(&f.t.env)));
    let log = f.log(&f.t.env);
    assert!(log.contains("The folder is already in use: "), "{log}");
}

/// `/dir=<資料夾>`。
fn dir_arg(dir: &Path) -> String {
    format!("/dir={}", dir.display())
}

/// 執行 `env` 的解除安裝程式。
fn uninstall(f: &Fixture, env: &Env) {
    let exe = uninstall_dir(env, APP_ID).join("uninstall.exe");
    assert_eq!(f.run(&exe, &["/quiet"]), 0);
}

fn assert_app_in(dir: &Path) {
    assert_eq!(fs::read(dir.join("app.exe")).unwrap(), APP_EXE);
}

#[test]
fn 指定安裝資料夾() {
    let f = Fixture::new();
    let parent = f.t.root.join("Elsewhere");
    fs::create_dir(&parent).unwrap();
    let dir = parent.join("App");

    assert_eq!(
        f.install(V1, &["/quiet", &dir_arg(&dir)]),
        0,
        "{}",
        f.log(&f.t.env)
    );
    assert_app_in(&dir);
    assert!(!f.install_dir().exists());
    let log = f.log(&f.t.env);
    assert!(log.contains(&format!("Folder: {}", dir.display())), "{log}");

    uninstall(&f, &f.t.env);
    assert!(!dir.exists());
    assert!(parent.is_dir());
    f.assert_not_installed(&f.t.env);
}

#[test]
fn 所有使用者指定兩層不存在的上層() {
    let f = Fixture::new();
    let top = f.t.root.join("Chosen");
    let dir = top.join("Apps").join("TestApp");

    assert_eq!(
        f.install(V1, &["/quiet", "/allusers", &dir_arg(&dir)]),
        0,
        "{}",
        f.log(&f.t.env_all_users)
    );
    assert_app_in(&dir);

    uninstall(&f, &f.t.env_all_users);
    assert!(!top.exists());
}

#[test]
fn 指定位置的上層不存在() {
    let f = Fixture::new();
    let parent = f.t.root.join("Missing");

    assert_eq!(
        f.install(V1, &["/quiet", &dir_arg(&parent.join("App"))]),
        14,
        "{}",
        f.log(&f.t.env)
    );
    assert!(!parent.exists());
    f.assert_not_installed(&f.t.env);
    let log = f.log(&f.t.env);
    assert!(log.contains("The parent folder does not exist: "), "{log}");
}

#[test]
fn 指定的資料夾含有檔案() {
    let f = Fixture::new();
    let dir = f.t.root.join("Used");
    fs::create_dir(&dir).unwrap();
    let other = dir.join("other.txt");
    fs::write(&other, b"keep").unwrap();

    assert_eq!(
        f.install(V1, &["/quiet", &dir_arg(&dir)]),
        13,
        "{}",
        f.log(&f.t.env)
    );
    assert_eq!(fs::read(&other).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    f.assert_not_installed(&f.t.env);
}

#[test]
fn 指定的位置經過_junction() {
    let f = Fixture::new();
    let target = f.t.root.join("Target");
    fs::create_dir(&target).unwrap();
    let link = f.t.root.join("Link");
    let made = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(made.success(), "建立 junction 失敗");

    assert_eq!(
        f.install(V1, &["/quiet", &dir_arg(&link.join("App"))]),
        14,
        "{}",
        f.log(&f.t.env)
    );
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    f.assert_not_installed(&f.t.env);
}

#[test]
fn 指定位置和預設位置相同() {
    let f = Fixture::new();
    assert_eq!(
        f.install(V1, &["/quiet", &dir_arg(&f.install_dir())]),
        0,
        "{}",
        f.log(&f.t.env)
    );
    f.assert_installed(&f.t.env, V1);
}

#[test]
fn 預設位置已被使用時指定其他位置() {
    let f = Fixture::new();
    fs::create_dir_all(f.install_dir()).unwrap();
    let other = f.install_dir().join("other.txt");
    fs::write(&other, b"keep").unwrap();
    let dir = f.t.root.join("Elsewhere");

    assert_eq!(
        f.install(V1, &["/quiet", &dir_arg(&dir)]),
        0,
        "{}",
        f.log(&f.t.env)
    );
    assert_app_in(&dir);
    assert_eq!(fs::read(&other).unwrap(), b"keep");
    assert_eq!(fs::read_dir(f.install_dir()).unwrap().count(), 1);
}

#[test]
fn 已經安裝在指定的位置() {
    let f = Fixture::new();
    let dir = f.t.root.join("Elsewhere");
    assert_eq!(f.install(V1, &["/quiet", &dir_arg(&dir)]), 0);

    assert_eq!(f.install(V2, &["/quiet"]), 0, "{}", f.log(&f.t.env));
    assert_eq!(
        fs::read(dir.join("data").join("readme.txt")).unwrap(),
        V2.readme
    );
    let upper = format!("/dir={}\\", dir.display().to_string().to_uppercase());
    assert_eq!(f.install(V2, &["/quiet", &upper]), 0, "{}", f.log(&f.t.env));

    for other in [f.t.root.join("Other"), f.install_dir()] {
        assert_eq!(f.install(V2, &["/quiet", &dir_arg(&other)]), 14);
        assert!(!other.exists());
    }
    assert_app_in(&dir);
}

#[test]
fn 範圍不符() {
    let f = Fixture::installed(V1);
    let before = f.snapshot();
    assert_eq!(f.install(V2, &["/quiet", "/allusers"]), 15);
    f.assert_unchanged(&before);
    f.assert_not_installed(&f.t.env_all_users);
    let log = f.log(&f.t.env);
    assert!(
        log.contains("The app is installed for the current user. Use /currentuser"),
        "{log}"
    );

    let f = Fixture::new();
    let locked = Package { locked: true, ..V1 };
    assert_eq!(f.install(locked, &["/quiet", "/allusers"]), 15);
    f.assert_not_installed(&f.t.env);
    f.assert_not_installed(&f.t.env_all_users);
}

#[test]
fn 日誌損壞() {
    let f = Fixture::installed(V1);
    let journal = uninstall_dir(&f.t.env, APP_ID).join(stub::journal::FILE_NAME);
    fs::write(journal, b"garbage\ngarbage\n").unwrap();
    let before = f.snapshot();
    assert_eq!(f.install(V2, &["/quiet", "/forcecloseapps"]), 16);
    f.assert_unchanged(&before);
}

#[test]
fn 檔案被子行程開啟() {
    let f = Fixture::installed(V1);
    let before = f.snapshot();
    let mut child = Holder::start(&f.readme(), &f.t.root.join("held"));

    assert_eq!(f.install(V2, &["/quiet"]), 11, "{}", f.log(&f.t.env));
    assert!(child.running(), "子行程被結束了");
    f.assert_unchanged(&before);
    let log = f.log(&f.t.env);
    assert!(log.contains("In use by: "), "{log}");
    assert!(log.contains("Use /closeapps or /forcecloseapps."), "{log}");

    assert_eq!(
        f.install(V2, &["/quiet", "/forcecloseapps"]),
        0,
        "{}",
        f.log(&f.t.env)
    );
    assert!(!child.running(), "子行程還在執行");
    f.assert_installed(&f.t.env, V2);
    let log = f.log(&f.t.env);
    assert!(log.contains("Apps using the files were closed."), "{log}");
}

/// 檢查完成之前不可以結束程式。
#[test]
fn 降版被擋下時不結束程式() {
    let f = Fixture::installed(V2);
    let before = f.snapshot();
    let mut child = Holder::start(&f.readme(), &f.t.root.join("held"));

    let code = f.install(V1, &["/quiet", "/forcecloseapps"]);

    assert!(child.running(), "子行程被結束了");
    assert_eq!(code, 12, "{}", f.log(&f.t.env));
    f.assert_unchanged(&before);
}

#[test]
fn 參數錯誤() {
    let f = Fixture::new();
    let installer = f.pack(V1);
    for args in [
        &["/quiet", "/unknown"][..],
        &["/allusers"],
        &["/quiet", "/allusers", "/currentuser"],
    ] {
        assert_eq!(f.run(&installer, args), 2, "{args:?}");
    }
    let mut files = Vec::new();
    files_under(&f.t.root, &mut files);
    assert_eq!(files, [installer]);
    assert!(!hkcu_key_exists(&uninstall_key(&f.t.env)));
}
