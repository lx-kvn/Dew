//! 整合測試（任務單 156）：以真的 stub.exe 安裝，再以 `/quiet` 解除安裝。
//! 一律帶 `--test-env`，每個測試使用自己的暫存資料夾和 `HKCU\Software\DewTest\<隨機>`。

use std::fs::{self, File};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use stub::env::testing::{TestEnv, hkcu_key_exists, manifest_for, write_installer};
use stub::product::{LOGS_DIR_NAME, PRODUCT_NAME, TRASH_DIR_NAME};
use stub::roots::uninstall_dir;

const STUB: &str = env!("CARGO_BIN_EXE_stub");
const WAIT: Duration = Duration::from_secs(60);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const APP_EXE: &[u8] = b"MZ fake app";
const README: &[u8] = b"hello";

/// 有這個環境變數時，這支測試程式是開著檔案的子行程。值是要開啟的檔案。
const HOLD: &str = "DEW_SILENT_HOLD";
/// 子行程開好檔案之後建立的檔案。
const HOLD_READY: &str = "DEW_SILENT_HOLD_READY";
/// 擔任子行程的測試。
const HOLD_TEST: &str = "擔任開著檔案的子行程";

struct Fixture {
    t: TestEnv,
    installer: PathBuf,
    install_dir: PathBuf,
    uninstall_dir: PathBuf,
    app_id: String,
}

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

fn test_env_args(t: &TestEnv) -> Vec<String> {
    vec![
        "--test-env".into(),
        t.root.to_str().unwrap().into(),
        t.reg_root.clone(),
    ]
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

impl Fixture {
    fn installed() -> Fixture {
        let t = TestEnv::new();
        let files: [(&str, &[u8]); 2] = [("app.exe", APP_EXE), ("data/readme.txt", README)];
        let manifest = manifest_for(&files);
        let pkg = t.root.join("Pkg");
        fs::create_dir_all(&pkg).unwrap();
        fs::create_dir_all(&t.env.programs_dir).unwrap();
        let installer = pkg.join("setup.exe");
        write_installer(
            &installer,
            &fs::read(STUB).unwrap(),
            &manifest,
            &[APP_EXE, README],
            payload::Codec::None,
        );
        let install_dir = t.root.join("Programs").join("TestApp");
        let mut args = vec![
            "--install-to".to_string(),
            install_dir.to_str().unwrap().into(),
        ];
        args.extend(test_env_args(&t));
        assert_eq!(run(&installer, &args), 0, "安裝失敗");
        let f = Fixture {
            installer,
            install_dir,
            uninstall_dir: uninstall_dir(&t.env, &manifest.app_id),
            app_id: manifest.app_id.clone(),
            t,
        };
        assert!(f.uninstall_exe().is_file());
        assert!(hkcu_key_exists(&f.uninstall_key()));
        assert!(!f.shortcuts().is_empty());
        f
    }

    fn uninstall_key(&self) -> String {
        format!(r"{}\{}", self.t.env.uninstall_key_parent, self.app_id)
    }

    fn uninstall_exe(&self) -> PathBuf {
        self.uninstall_dir.join("uninstall.exe")
    }

    fn journal(&self) -> PathBuf {
        self.uninstall_dir.join(stub::journal::FILE_NAME)
    }

    fn readme(&self) -> PathBuf {
        self.install_dir.join("data").join("readme.txt")
    }

    fn shortcuts(&self) -> Vec<PathBuf> {
        let mut v = Vec::new();
        files_under(&self.t.env.start_menu_dir, &mut v);
        v
    }

    fn trash(&self) -> Vec<PathBuf> {
        let mut v = Vec::new();
        files_under(&self.t.env.data_dir.join(TRASH_DIR_NAME), &mut v);
        v
    }

    fn log(&self) -> String {
        let path = self
            .t
            .env
            .data_dir
            .join(LOGS_DIR_NAME)
            .join(format!("{}-uninstall.log", self.app_id));
        fs::read_to_string(path).unwrap_or_default()
    }

    /// 以解除安裝程式執行 `args`，後面加上測試環境。
    fn uninstall(&self, args: &[&str]) -> i32 {
        let mut all: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        all.extend(test_env_args(&self.t));
        run(&self.uninstall_exe(), &all)
    }

    /// 安裝資料夾、解除安裝資料夾和安裝資料夾的每個檔案、捷徑的內容。
    fn snapshot(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut paths = self.shortcuts();
        files_under(&self.install_dir, &mut paths);
        files_under(&self.uninstall_dir, &mut paths);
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
        assert!(hkcu_key_exists(&self.uninstall_key()));
        assert!(self.trash().is_empty(), "{:?}", self.trash());
    }
}

#[test]
fn 擔任開著檔案的子行程() {
    let (Some(path), Some(ready)) = (std::env::var_os(HOLD), std::env::var_os(HOLD_READY)) else {
        return;
    };
    let _file = File::open(path).unwrap();
    fs::write(ready, b"ready").unwrap();
    // 正常情況下會被解除安裝程式或測試結束。
    sleep(Duration::from_secs(120));
}

#[test]
fn quiet_解除安裝_之後清除_trash() {
    let f = Fixture::installed();
    assert_eq!(f.uninstall(&["/quiet"]), 0, "{}", f.log());

    assert!(!f.install_dir.exists(), "安裝資料夾還在");
    assert!(!f.uninstall_dir.exists(), "解除安裝資料夾還在");
    assert!(!hkcu_key_exists(&f.uninstall_key()), "機碼還在");
    assert!(f.shortcuts().is_empty(), "捷徑還在");
    let mut temp = Vec::new();
    files_under(&f.t.env.temp_dir, &mut temp);
    assert!(temp.is_empty(), "不該有暫存複本：{temp:?}");
    assert_eq!(f.trash().len(), 1, "{:?}", f.trash());

    let log = f.log();
    let first = log.lines().next().unwrap();
    assert!(
        first.contains(&format!("{PRODUCT_NAME} ")) && first.ends_with(&f.app_id),
        "{log}"
    );
    assert!(first.contains(" uninstall "), "{log}");
    assert!(log.contains("Uninstalled."), "{log}");
    assert!(
        log.lines().last().unwrap().ends_with("Exit code: 0"),
        "{log}"
    );

    // 再執行一支 Dew 程式（沒有身分的空殼，以代碼 2 結束）。解除安裝程式的行程可能還沒
    // 完全結束，所以重試幾次。
    let start = Instant::now();
    while !f.trash().is_empty() {
        assert_eq!(run(Path::new(STUB), &test_env_args(&f.t)), 2);
        assert!(start.elapsed() < WAIT, "清不掉：{:?}", f.trash());
        sleep(Duration::from_millis(100));
    }
}

#[test]
fn quiet_保留使用者修改過的檔案() {
    let f = Fixture::installed();
    fs::write(f.readme(), b"user edited this").unwrap();
    assert_eq!(f.uninstall(&["/quiet"]), 0, "{}", f.log());
    assert_eq!(fs::read(f.readme()).unwrap(), b"user edited this");
    assert!(!f.install_dir.join("app.exe").exists());
    assert!(!hkcu_key_exists(&f.uninstall_key()));
    let log = f.log();
    assert!(
        log.contains(&format!("Kept modified file: {}", f.readme().display())),
        "{log}"
    );
    assert!(
        log.contains(&format!("Kept folder: {}", f.install_dir.display())),
        "{log}"
    );
}

#[test]
fn 檔案被開啟時傳回_11() {
    let f = Fixture::installed();
    let before = f.snapshot();
    // 這個檔案由測試行程自己開啟，所以不能加上會結束程式的參數。
    let held = File::open(f.readme()).unwrap();
    assert_eq!(f.uninstall(&["/quiet"]), 11, "{}", f.log());
    drop(held);
    f.assert_unchanged(&before);
    let log = f.log();
    assert!(log.contains("In use by: "), "{log}");
    assert!(
        log.lines().last().unwrap().ends_with("Exit code: 11"),
        "{log}"
    );
}

#[test]
fn forcecloseapps_結束沒有視窗的子行程() {
    let f = Fixture::installed();
    let mut child = Holder::start(&f.readme(), &f.t.root.join("held"));

    assert_eq!(
        f.uninstall(&["/quiet", "/forcecloseapps"]),
        0,
        "{}",
        f.log()
    );
    assert!(!child.running(), "子行程還在執行");
    assert!(!f.install_dir.exists());
    let log = f.log();
    assert!(log.contains("Apps using the files were closed."), "{log}");
}

#[test]
fn 參數錯誤時什麼都不改變() {
    let f = Fixture::installed();
    let before = f.snapshot();
    for args in [
        &["/quiet", r"/dir=C:\x\y"][..],
        &["/allusers", "/quiet"],
        &["/closeapps"],
    ] {
        assert_eq!(f.uninstall(args), 2, "{args:?}");
        f.assert_unchanged(&before);
    }
}

#[test]
fn 安裝檔的_quiet_傳回_2() {
    let f = Fixture::installed();
    let before = f.snapshot();
    let mut args = vec!["/quiet".to_string()];
    args.extend(test_env_args(&f.t));
    assert_eq!(run(&f.installer, &args), 2);
    f.assert_unchanged(&before);
}

#[test]
fn 紀錄損壞時傳回_16() {
    let f = Fixture::installed();
    fs::write(f.journal(), b"garbage\ngarbage\n").unwrap();
    let before = f.snapshot();
    assert_eq!(f.uninstall(&["/quiet"]), 16, "{}", f.log());
    f.assert_unchanged(&before);
    let log = f.log();
    assert!(
        log.contains("The installation record cannot be used: "),
        "{log}"
    );
}

/// 日誌不在這次安裝的解除安裝資料夾裡時，不能依照它結束程式。
#[test]
fn 日誌位置不對時不結束程式() {
    let f = Fixture::installed();
    let elsewhere = f.t.root.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let exe = elsewhere.join("uninstall.exe");
    fs::copy(f.uninstall_exe(), &exe).unwrap();
    fs::copy(f.journal(), elsewhere.join(stub::journal::FILE_NAME)).unwrap();
    let before = f.snapshot();
    // 這個檔案列在複製過去的日誌裡。
    let mut child = Holder::start(&f.readme(), &f.t.root.join("held"));

    let mut args = vec!["/quiet".to_string(), "/forcecloseapps".to_string()];
    args.extend(test_env_args(&f.t));
    let code = run(&exe, &args);

    assert!(child.running(), "子行程被結束了");
    assert_eq!(code, 16);
    f.assert_unchanged(&before);
}
