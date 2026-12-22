//! 整合測試（任務單 016）：真的編出 stub.exe，組成安裝檔跑安裝，再跑解除安裝拆掉。
//! 每個測試自己的暫存資料夾和 `HKCU\Software\DewTest\<隨機>`，測完由 `TestEnv` 刪掉。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use stub::env::testing::{TestEnv, hkcu_key_exists, manifest_for, write_installer};
use stub::roots::uninstall_dir;

const STUB: &str = env!("CARGO_BIN_EXE_stub");
const DONE: &str = "暫存那份結束";
const WAIT: Duration = Duration::from_secs(30);

const APP_EXE: &[u8] = b"MZ fake app";
const README: &[u8] = b"hello";

struct Fixture {
    t: TestEnv,
    installer: PathBuf,
    install_dir: PathBuf,
    uninstall_dir: PathBuf,
    app_id: String,
}

fn log_of(t: &TestEnv, name: &str) -> PathBuf {
    t.root.join("Logs").join(name)
}

fn test_env_args(t: &TestEnv) -> Vec<String> {
    vec![
        "--test-env".into(),
        t.root.to_str().unwrap().into(),
        t.reg_root.clone(),
    ]
}

fn with_log(t: &TestEnv, mut a: Vec<String>, name: &str) -> Vec<String> {
    a.push("--log".into());
    a.push(log_of(t, name).to_str().unwrap().into());
    a
}

fn run(exe: &Path, args: &[String]) -> i32 {
    Command::new(exe)
        .args(args)
        .status()
        .expect("啟動失敗")
        .code()
        .expect("沒有結束碼")
}

fn read_log(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_default()
}

/// 等暫存那份把最後一行 `暫存那份結束` 寫出來（上限 30 秒）。
fn wait_done(log: &Path) -> String {
    let start = Instant::now();
    loop {
        let s = read_log(log);
        if s.lines().last().is_some_and(|l| l.trim() == DONE) {
            return s;
        }
        assert!(start.elapsed() < WAIT, "等不到「{DONE}」，log：\n{s}");
        sleep(Duration::from_millis(50));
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

fn temp_entries(t: &TestEnv) -> Vec<String> {
    match fs::read_dir(&t.env.temp_dir) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => Vec::new(),
    }
}

impl Fixture {
    /// 組好安裝檔並裝好。
    fn installed() -> Fixture {
        let t = TestEnv::new();
        let files: [(&str, &[u8]); 2] = [("app.exe", APP_EXE), ("data/readme.txt", README)];
        let mut manifest = manifest_for(&files);
        // 打包時放了圖示：安裝會存成解除安裝資料夾的 icon.png，拆的時候要一起不見（任務單 026）。
        let mut png = payload::PNG_SIGNATURE.to_vec();
        png.extend_from_slice(b"roundtrip icon");
        manifest.icon_png = Some(png.clone());
        let pkg = t.root.join("Pkg");
        fs::create_dir_all(&pkg).unwrap();
        fs::create_dir_all(&t.env.programs_dir).unwrap();
        fs::create_dir_all(t.root.join("Logs")).unwrap();
        let installer = pkg.join("setup.exe");
        let stub = fs::read(STUB).unwrap();
        write_installer(
            &installer,
            &stub,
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
        let args = with_log(&t, args, "install.log");
        let code = run(&installer, &args);
        assert_eq!(
            code,
            0,
            "安裝失敗，log：\n{}",
            read_log(&log_of(&t, "install.log"))
        );
        let ud = uninstall_dir(&t.env, &manifest.app_id);
        assert!(ud.join("uninstall.exe").is_file());
        assert_eq!(fs::read(ud.join("icon.png")).unwrap(), png);
        assert!(install_dir.join("app.exe").is_file());
        let f = Fixture {
            installer,
            install_dir,
            uninstall_dir: ud,
            app_id: manifest.app_id.clone(),
            t,
        };
        assert!(hkcu_key_exists(&f.uninstall_key()), "裝完機碼應該在");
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

    fn shortcuts(&self) -> Vec<PathBuf> {
        let mut v = Vec::new();
        files_under(&self.t.env.start_menu_dir, &mut v);
        v
    }

    /// 跑解除安裝，回傳（原檔結束碼，等暫存那份做完之後的 log）。
    fn uninstall(&self, name: &str) -> (i32, String) {
        let mut args = with_log(&self.t, test_env_args(&self.t), name);
        args.push("--no-ui".into()); // 不開畫面，照 016 直接拆（任務單 021）
        let code = run(&self.uninstall_exe(), &args);
        let log = if code == 0 {
            wait_done(&log_of(&self.t, name))
        } else {
            read_log(&log_of(&self.t, name))
        };
        (code, log)
    }

    /// 什麼都沒動：日誌、安裝目錄、機碼、捷徑都還在。
    fn assert_untouched(&self) {
        assert!(self.journal().is_file());
        assert!(self.uninstall_exe().is_file());
        assert!(self.install_dir.join("app.exe").is_file());
        assert!(self.install_dir.join("data").join("readme.txt").is_file());
        assert!(hkcu_key_exists(&self.uninstall_key()));
        assert!(!self.shortcuts().is_empty());
    }
}

#[test]
fn 裝好再拆_全部不見_暫存資料夾可清() {
    let f = Fixture::installed();
    assert!(!f.shortcuts().is_empty(), "裝完應該有捷徑");

    let (code, log) = f.uninstall("uninstall.log");
    assert_eq!(code, 0, "log：\n{log}");
    assert!(log.contains("交給暫存那份"), "log：\n{log}");
    assert!(log.contains("完成：拆掉"), "log：\n{log}");
    assert!(!log.contains("留下這些"), "不該留東西，log：\n{log}");
    // 暫存那份清殘留時會跳過自己，不會有「沒刪」那行。
    assert!(!log.contains("沒刪"), "log：\n{log}");
    assert_eq!(log.lines().last().map(str::trim), Some(DONE));

    assert!(!f.install_dir.exists(), "安裝目錄還在");
    assert!(!f.uninstall_dir.exists(), "解除安裝資料夾還在");
    assert!(!hkcu_key_exists(&f.uninstall_key()), "機碼還在");
    assert!(f.shortcuts().is_empty(), "捷徑還在");

    // 暫存那份刪不掉自己：留下一個 Uninstall-… 資料夾。
    let left = temp_entries(&f.t);
    assert_eq!(left.len(), 1, "暫存資料夾：{left:?}");
    assert!(left[0].starts_with("Uninstall-"), "{left:?}");

    // 再跑一支 Dew 程式（空殼自己，會因為沒有身分結束碼 2，但啟動時會先清殘留）。
    // 暫存那份的行程可能還沒完全結束，重試幾次。
    let start = Instant::now();
    loop {
        let args = with_log(&f.t, test_env_args(&f.t), "sweep.log");
        assert_eq!(run(Path::new(STUB), &args), 2);
        if temp_entries(&f.t).is_empty() {
            break;
        }
        assert!(
            start.elapsed() < WAIT,
            "清不掉暫存資料夾：{:?}，log：\n{}",
            temp_entries(&f.t),
            read_log(&log_of(&f.t, "sweep.log"))
        );
        sleep(Duration::from_millis(100));
    }
}

#[test]
fn 使用者改過的檔案留著_log_有列出來() {
    let f = Fixture::installed();
    let edited = f.install_dir.join("data").join("readme.txt");
    fs::write(&edited, b"user edited this").unwrap();

    let (code, log) = f.uninstall("uninstall.log");
    assert_eq!(code, 0, "log：\n{log}");
    assert!(log.contains("完成：拆掉"), "log：\n{log}");
    assert!(log.contains("留下這些你改過的檔案："), "log：\n{log}");
    assert!(log.contains(&edited.display().to_string()), "log：\n{log}");
    assert!(log.contains("留下這些資料夾"), "log：\n{log}");
    assert!(
        log.contains(&f.install_dir.display().to_string()),
        "log：\n{log}"
    );

    assert!(edited.is_file());
    assert_eq!(fs::read(&edited).unwrap(), b"user edited this");
    assert!(f.install_dir.is_dir());
    assert!(!f.install_dir.join("app.exe").exists());
    assert!(!hkcu_key_exists(&f.uninstall_key()));
    assert!(f.shortcuts().is_empty());
}

#[test]
fn 安裝資料夾被刪光_照樣拆乾淨() {
    let f = Fixture::installed();
    fs::remove_dir_all(&f.install_dir).unwrap();

    let (code, log) = f.uninstall("uninstall.log");
    assert_eq!(code, 0, "log：\n{log}");
    assert!(log.contains("完成：拆掉"), "log：\n{log}");
    assert!(!hkcu_key_exists(&f.uninstall_key()), "機碼還在");
    assert!(f.shortcuts().is_empty(), "捷徑還在");
    assert!(!f.uninstall_dir.exists());
}

#[test]
fn 解除安裝沒給_test_env_結束碼_2_什麼都沒動() {
    let f = Fixture::installed();
    let log = log_of(&f.t, "bad.log");
    let args = vec!["--log".to_string(), log.to_str().unwrap().into()];
    assert_eq!(run(&f.uninstall_exe(), &args), 2);
    assert!(read_log(&log).contains("參數錯誤"), "{}", read_log(&log));
    f.assert_untouched();
    assert!(temp_entries(&f.t).is_empty(), "不該有暫存資料夾");
}

#[test]
fn 空殼旁邊沒日誌_結束碼_2() {
    let t = TestEnv::new();
    let dir = t.root.join("Pkg");
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(t.root.join("Logs")).unwrap();
    let exe = dir.join("stub-copy.exe");
    fs::copy(STUB, &exe).unwrap();
    let args = with_log(&t, test_env_args(&t), "x.log");
    assert_eq!(run(&exe, &args), 2);
    let log = read_log(&log_of(&t, "x.log"));
    assert!(log.contains("判斷不出身分"), "{log}");
}

#[test]
fn 不在暫存位置的程式收到_uninstall_from_結束碼_2_什麼都沒動() {
    let f = Fixture::installed();
    let mut args = test_env_args(&f.t);
    args.extend([
        "--uninstall-from".to_string(),
        f.journal().to_str().unwrap().into(),
        "--parent".into(),
        "4".into(),
        "--no-ui".into(),
    ]);
    let args = with_log(&f.t, args, "evil.log");
    assert_eq!(run(&f.uninstall_exe(), &args), 2);
    let log = read_log(&log_of(&f.t, "evil.log"));
    assert!(log.contains("身分不對"), "{log}");
    assert_eq!(log.lines().last().map(str::trim), Some(DONE));
    f.assert_untouched();

    // 安裝檔收到也一樣：只有暫存那份能用這兩個參數。
    let mut args = test_env_args(&f.t);
    args.extend([
        "--uninstall-from".to_string(),
        f.journal().to_str().unwrap().into(),
        "--parent".into(),
        "4".into(),
        "--no-ui".into(),
    ]);
    assert_eq!(run(&f.installer, &args), 2);
    f.assert_untouched();
}
