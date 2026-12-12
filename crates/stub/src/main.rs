#![windows_subsystem = "windows"]

//! 命令列入口（任務單 009、016，暫時的，給手動測試）。先用 `role::detect` 看自己是誰：
//!
//! ```text
//! 安裝檔：   stub.exe --install-to <資料夾> --test-env <暫存根目錄> <HKCU 底下的測試機碼> [--log <檔案>]
//! 解除安裝： uninstall.exe --test-env <暫存根目錄> <測試機碼> [--log <檔案>]
//! ```
//!
//! 解除安裝會把自己複製到暫存資料夾、從那裡啟動並結束（任務單 015），暫存那份收到
//! `--uninstall-from <日誌> --parent <handle>`（只有 stub 自己會傳）才真的動手拆。
//!
//! M1 這一段只給測試用：一定要 `--test-env`，測試機碼一定要在 `Software\DewTest\` 底下，
//! 安裝資料夾一定要在暫存根目錄底下。結果寫進 `--log`（視窗程式沒有主控台）。
//! 正式入口等畫面做好再接。

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};

use stub::env::Env;
use stub::install::{self, InstallError, TEST_REG_PREFIX};
use stub::role::{self, Role};
use stub::self_delete::{self, ARG_FROM, ARG_PARENT};
use stub::undo::Outcome;
use stub::uninstall::{self, UninstallError, UninstallReport};

/// 暫存那份的最後一行，整合測試靠這行知道它做完了。
const COPY_DONE: &str = "暫存那份結束";

#[derive(Debug, PartialEq, Eq)]
struct Args {
    install_to: Option<PathBuf>,
    test_root: PathBuf,
    reg_root: String,
    log: Option<PathBuf>,
    /// `--uninstall-from`：只有暫存那份會收到。
    from: Option<PathBuf>,
    /// `--parent`：只有暫存那份會收到。
    parent: Option<String>,
}

/// 這次是哪種身分（決定哪些參數可以出現）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Install,
    Uninstall,
    /// 交棒出去的暫存那份。
    Copy,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut install_to = None;
    let mut test_env = None;
    let mut log = None;
    let mut from = None;
    let mut parent = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--install-to" => {
                install_to = Some(PathBuf::from(
                    it.next().ok_or("--install-to 後面要接資料夾")?,
                ));
            }
            "--test-env" => {
                let root = it.next().ok_or("--test-env 後面要接暫存根目錄和測試機碼")?;
                let reg = it.next().ok_or("--test-env 後面要接暫存根目錄和測試機碼")?;
                test_env = Some((PathBuf::from(root), reg.clone()));
            }
            "--log" => log = Some(PathBuf::from(it.next().ok_or("--log 後面要接檔案")?)),
            ARG_FROM => {
                from = Some(PathBuf::from(
                    it.next().ok_or("--uninstall-from 後面要接日誌")?,
                ));
            }
            ARG_PARENT => parent = Some(it.next().ok_or("--parent 後面要接值")?.clone()),
            other => return Err(format!("不認得的參數：{other}")),
        }
    }
    let (test_root, reg_root) =
        test_env.ok_or("目前只給測試用：一定要加 --test-env <暫存根目錄> <測試機碼>")?;

    if !(reg_root.starts_with(TEST_REG_PREFIX)
        && reg_root.len() > TEST_REG_PREFIX.len()
        && !reg_root.contains(".."))
    {
        return Err(format!(
            "測試機碼一定要在 {TEST_REG_PREFIX} 底下：{reg_root}"
        ));
    }
    let plain =
        |p: &Path| p.is_absolute() && !p.components().any(|c| matches!(c, Component::ParentDir));
    if !plain(&test_root) {
        return Err("暫存根目錄要是絕對路徑，而且不能有 ..".into());
    }
    if let Some(install_to) = &install_to {
        if !plain(install_to) {
            return Err("暫存根目錄和安裝資料夾都要是絕對路徑，而且不能有 ..".into());
        }
        if !install_to.starts_with(&test_root) || *install_to == test_root {
            return Err("安裝資料夾一定要在暫存根目錄底下".into());
        }
    }
    if let Some(from) = &from
        && !plain(from)
    {
        return Err("--uninstall-from 的日誌要是絕對路徑，而且不能有 ..".into());
    }
    Ok(Args {
        install_to,
        test_root,
        reg_root,
        log,
        from,
        parent,
    })
}

/// 這個身分該有哪些參數、不該有哪些。
fn check_shape(args: &Args, kind: Kind) -> Result<(), String> {
    match kind {
        Kind::Install => {
            if args.install_to.is_none() {
                return Err("缺 --install-to <資料夾>".into());
            }
            if args.from.is_some() || args.parent.is_some() {
                return Err(format!(
                    "{ARG_FROM}、{ARG_PARENT} 只有暫存的解除安裝程式能用"
                ));
            }
        }
        Kind::Uninstall => {
            if args.install_to.is_some() {
                return Err("解除安裝不能加 --install-to".into());
            }
            if args.from.is_some() || args.parent.is_some() {
                return Err(format!(
                    "{ARG_FROM}、{ARG_PARENT} 只有暫存的解除安裝程式能用"
                ));
            }
        }
        Kind::Copy => {
            if args.install_to.is_some() {
                return Err("解除安裝不能加 --install-to".into());
            }
            if args.from.is_none() || args.parent.is_none() {
                return Err(format!("{ARG_FROM} 和 {ARG_PARENT} 要一起給"));
            }
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    // 第一件事：之後才載入的 DLL 一律只從 System32 找（匯入表裡的 DLL 由連結參數
    // /DEPENDENTLOADFLAG 負責，見 build.rs）。擋不住就不要繼續跑。
    // SAFETY: 沒有指標參數，只改這個行程之後載 DLL 的搜尋範圍。
    let lockdown = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };

    let argv: Vec<String> = std::env::args().skip(1).collect();
    // 參數錯的時候也要想辦法留下紀錄：先單獨找 --log。
    let early_log = argv
        .iter()
        .position(|a| a == "--log")
        .and_then(|i| argv.get(i + 1))
        .map(PathBuf::from);
    // 暫存那份：原檔已經寫過 log，要用附加的；它的最後一行固定是 COPY_DONE。
    let is_copy_run = argv.iter().any(|a| a == ARG_FROM);
    let mut out = early_log.as_ref().and_then(|p| {
        if is_copy_run {
            OpenOptions::new().create(true).append(true).open(p).ok()
        } else {
            File::create(p).ok()
        }
    });
    let mut say = |line: &str| {
        if let Some(f) = out.as_mut() {
            let _ = writeln!(f, "{line}");
            let _ = f.flush();
        }
    };
    let code = match lockdown {
        Err(e) => {
            say(&format!("無法鎖定 DLL 載入位置，不繼續執行：{e}"));
            2
        }
        Ok(()) => run(&argv, &mut say),
    };
    if is_copy_run {
        say(COPY_DONE);
    }
    ExitCode::from(code)
}

fn run(argv: &[String], say: &mut dyn FnMut(&str)) -> u8 {
    let args = match parse(argv) {
        Ok(a) => a,
        Err(e) => {
            say(&format!("參數錯誤：{e}"));
            return 2;
        }
    };
    let env = Env::for_test(&args.test_root, &args.reg_root);
    if let Err(e) = install::prepare_test_env(&env, &args.reg_root) {
        say(&format!("準備測試環境失敗：{e}"));
        return 2;
    }
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            say(&format!("找不到自己的位置：{e}"));
            return 2;
        }
    };

    // 清掉之前留下的暫存那份（失敗不影響後面）。自己是暫存那份的話會跳過自己。
    let swept = self_delete::sweep(&env, &exe);
    say(&format!("清殘留：刪掉 {} 個", swept.removed.len()));
    for (p, why) in &swept.skipped {
        say(&format!("  沒刪 {}：{why}", p.display()));
    }

    // 暫存那份是從暫存資料夾啟動的，旁邊沒有日誌，不能用 detect 判斷。
    if args.from.is_some() || args.parent.is_some() {
        if let Err(e) = check_shape(&args, Kind::Copy) {
            say(&format!("參數錯誤：{e}"));
            return 2;
        }
        return run_copy(&env, &args, &exe, say);
    }
    match role::detect(&exe) {
        Ok(Role::Install) => {
            if let Err(e) = check_shape(&args, Kind::Install) {
                say(&format!("參數錯誤：{e}"));
                return 2;
            }
            run_install(&env, &args, &exe, say)
        }
        Ok(Role::Uninstall { journal }) => {
            if let Err(e) = check_shape(&args, Kind::Uninstall) {
                say(&format!("參數錯誤：{e}"));
                return 2;
            }
            run_hand_off(&env, &args, &exe, &journal, say)
        }
        Err(e) => {
            say(&format!("判斷不出身分：{e}"));
            2
        }
    }
}

fn run_install(env: &Env, args: &Args, exe: &Path, say: &mut dyn FnMut(&str)) -> u8 {
    let Some(install_to) = &args.install_to else {
        return 2;
    };
    say(&format!("安裝到：{}", install_to.display()));
    match install::install_logged(env, exe, install_to, &mut *say) {
        Ok(report) => {
            if let Some(prev) = &report.previous_cleanup {
                say(&format!("收拾了上次的安裝（{} 項）", prev.items.len()));
            }
            for w in &report.warnings {
                say(&format!("警告：{w}"));
            }
            say(&format!(
                "成功：{} 個檔案、{} bytes，主程式 {}",
                report.files,
                report.bytes,
                report.main_exe.display()
            ));
            0
        }
        Err(e) => {
            say(&format!("失敗：{e}"));
            let report = match &e {
                InstallError::RolledBack { report, .. }
                | InstallError::RollbackIncomplete { report, .. }
                | InstallError::PreviousCleanupIncomplete { report } => Some(report),
                _ => None,
            };
            if let Some(r) = report {
                for item in &r.items {
                    say(&format!("  還原 {}：{}", item.op.name(), item.outcome));
                }
            }
            1
        }
    }
}

/// 解除安裝的原檔：交給暫存那份就結束，自己不拆。
fn run_hand_off(
    env: &Env,
    args: &Args,
    exe: &Path,
    journal: &Path,
    say: &mut dyn FnMut(&str),
) -> u8 {
    // 原樣傳下去的參數：--test-env <根> <機碼> [--log <檔案>]
    let mut pass: Vec<OsString> = vec![
        "--test-env".into(),
        args.test_root.as_os_str().to_owned(),
        args.reg_root.clone().into(),
    ];
    if let Some(log) = &args.log {
        pass.push("--log".into());
        pass.push(log.as_os_str().to_owned());
    }
    match self_delete::hand_off(env, exe, journal, &pass) {
        Ok(h) => {
            say(&format!("交給暫存那份：{}", h.copy.display()));
            0
        }
        Err(e) => {
            say(&format!("交棒失敗：{e}"));
            2
        }
    }
}

/// 暫存那份：等原檔結束，然後照日誌拆。
fn run_copy(env: &Env, args: &Args, exe: &Path, say: &mut dyn FnMut(&str)) -> u8 {
    let (Some(journal), Some(parent)) = (&args.from, &args.parent) else {
        return 2;
    };
    // 自己不能有負載（有的話是安裝檔，不是解除安裝程式）。
    match payload::open(exe) {
        Ok(None) => {}
        Ok(Some(_)) => {
            say("身分不對：這支程式有安裝內容，不是解除安裝程式");
            return 2;
        }
        Err(e) => {
            say(&format!("讀不懂程式裡的安裝內容：{e}"));
            return 2;
        }
    }
    if !self_delete::is_handed_off_copy(env, exe) {
        say("身分不對：這支程式不在暫存資料夾的交棒位置，不動手");
        return 2;
    }
    if let Err(e) = self_delete::wait_for_parent(parent) {
        say(&format!("等原檔失敗：{e}"));
        return 2;
    }
    match uninstall::uninstall(env, journal) {
        Ok(r) => {
            say_done(&r, say);
            0
        }
        Err(e) => {
            say(&format!("失敗：{e}"));
            if let UninstallError::Incomplete(r) = &e {
                for item in &r.report.items {
                    say(&format!("  還原 {}：{}", item.op.name(), item.outcome));
                }
            }
            1
        }
    }
}

fn say_done(r: &UninstallReport, say: &mut dyn FnMut(&str)) {
    let done = r
        .report
        .items
        .iter()
        .filter(|i| matches!(i.outcome, Outcome::Done))
        .count();
    say(&format!("完成：拆掉 {done} 項"));
    if !r.kept_files.is_empty() {
        say("留下這些你改過的檔案：");
        for p in &r.kept_files {
            say(&format!("  {}", p.display()));
        }
    }
    if !r.kept_dirs.is_empty() {
        say("留下這些資料夾（裡面還有東西）：");
        for p in &r.kept_dirs {
            say(&format!("  {}", p.display()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn 正確的參數() {
        let a = parse(&v(&[
            "--install-to",
            r"C:\t\Programs\Foo",
            "--test-env",
            r"C:\t",
            r"Software\DewTest\abc",
            "--log",
            r"C:\t\log.txt",
        ]))
        .unwrap();
        assert_eq!(a.install_to, Some(PathBuf::from(r"C:\t\Programs\Foo")));
        assert_eq!(a.reg_root, r"Software\DewTest\abc");
        assert_eq!(a.log, Some(PathBuf::from(r"C:\t\log.txt")));
    }

    #[test]
    fn 危險的參數一律拒絕() {
        let ok = ["--install-to", r"C:\t\Foo", "--test-env", r"C:\t"];
        let with = |reg: &str| {
            let mut a = v(&ok);
            a.push(reg.to_string());
            parse(&a)
        };
        assert!(with(r"Software\DewTest\abc").is_ok());
        assert!(with(r"Software\Microsoft\Windows\CurrentVersion\Uninstall").is_err());
        assert!(with(r"Software\DewTest\").is_err());
        assert!(with(r"Software\DewTest\..\x").is_err());
        // 沒有 --test-env
        assert!(parse(&v(&["--install-to", r"C:\t\Foo"])).is_err());
        // 安裝資料夾不在暫存根目錄底下、相對路徑、有 ..
        for bad in [r"D:\other\Foo", r"C:\t", r"Foo", r"C:\t\..\x"] {
            let a = v(&[
                "--install-to",
                bad,
                "--test-env",
                r"C:\t",
                r"Software\DewTest\abc",
            ]);
            assert!(parse(&a).is_err(), "{bad}");
        }
        assert!(parse(&v(&["--bogus"])).is_err());
    }

    #[test]
    fn 解除安裝的參數() {
        let base = ["--test-env", r"C:\t", r"Software\DewTest\abc"];
        let a = parse(&v(&base)).unwrap();
        assert!(check_shape(&a, Kind::Uninstall).is_ok());
        assert!(check_shape(&a, Kind::Install).is_err()); // 缺 --install-to
        assert!(check_shape(&a, Kind::Copy).is_err()); // 缺交棒參數

        // 沒給 --test-env 一律拒絕
        assert!(parse(&v(&[])).is_err());
        assert!(parse(&v(&[ARG_FROM, r"C:\t\j", ARG_PARENT, "4"])).is_err());

        // 解除安裝不能有 --install-to，也不能有交棒用的參數
        let mut with_install = v(&base);
        with_install.extend(v(&["--install-to", r"C:\t\Foo"]));
        let a = parse(&with_install).unwrap();
        assert!(check_shape(&a, Kind::Uninstall).is_err());
        assert!(check_shape(&a, Kind::Copy).is_err());
        let mut with_from = v(&base);
        with_from.extend(v(&[ARG_FROM, r"C:\t\j", ARG_PARENT, "4"]));
        let a = parse(&with_from).unwrap();
        assert!(check_shape(&a, Kind::Uninstall).is_err());
        assert!(check_shape(&a, Kind::Install).is_err());
        assert!(check_shape(&a, Kind::Copy).is_ok());
        // 交棒參數要成對
        let mut only_from = v(&base);
        only_from.extend(v(&[ARG_FROM, r"C:\t\j"]));
        let a = parse(&only_from).unwrap();
        assert!(check_shape(&a, Kind::Copy).is_err());
    }

    #[test]
    fn 日誌和根目錄要是絕對路徑() {
        let ok = ["--test-env", r"C:\t", r"Software\DewTest\abc"];
        for bad in ["j", r"C:\t\..\j"] {
            let mut a = v(&ok);
            a.extend(v(&[ARG_FROM, bad, ARG_PARENT, "4"]));
            assert!(parse(&a).is_err(), "{bad}");
        }
        for root in ["t", r"C:\t\..\x"] {
            let a = v(&["--test-env", root, r"Software\DewTest\abc"]);
            assert!(parse(&a).is_err(), "{root}");
        }
    }
}
