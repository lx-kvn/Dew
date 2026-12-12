#![windows_subsystem = "windows"]

//! 命令列入口（任務單 009，暫時的，給手動測試）：
//!
//! ```text
//! stub.exe --install-to <資料夾> --test-env <暫存根目錄> <HKCU 底下的測試機碼> [--log <檔案>]
//! ```
//!
//! M1 這一段只給測試用：一定要 `--test-env`，測試機碼一定要在 `Software\DewTest\` 底下，
//! 安裝資料夾一定要在暫存根目錄底下。結果寫進 `--log`（視窗程式沒有主控台）。
//! 正式入口等畫面做好再接。

use std::fs::File;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};

use stub::env::Env;
use stub::install::{self, InstallError, TEST_REG_PREFIX};

#[derive(Debug, PartialEq, Eq)]
struct Args {
    install_to: PathBuf,
    test_root: PathBuf,
    reg_root: String,
    log: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut install_to = None;
    let mut test_env = None;
    let mut log = None;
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
            other => return Err(format!("不認得的參數：{other}")),
        }
    }
    let install_to = install_to.ok_or("缺 --install-to <資料夾>")?;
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
    if !plain(&test_root) || !plain(&install_to) {
        return Err("暫存根目錄和安裝資料夾都要是絕對路徑，而且不能有 ..".into());
    }
    if !install_to.starts_with(&test_root) || install_to == test_root {
        return Err("安裝資料夾一定要在暫存根目錄底下".into());
    }
    Ok(Args {
        install_to,
        test_root,
        reg_root,
        log,
    })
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
    let mut out = early_log.as_ref().and_then(|p| File::create(p).ok());
    let mut say = |line: &str| {
        if let Some(f) = out.as_mut() {
            let _ = writeln!(f, "{line}");
            let _ = f.flush();
        }
    };
    if let Err(e) = lockdown {
        say(&format!("無法鎖定 DLL 載入位置，不繼續執行：{e}"));
        return ExitCode::from(2);
    }

    let args = match parse(&argv) {
        Ok(a) => a,
        Err(e) => {
            say(&format!("參數錯誤：{e}"));
            return ExitCode::from(2);
        }
    };
    let env = Env::for_test(&args.test_root, &args.reg_root);
    if let Err(e) = install::prepare_test_env(&env, &args.reg_root) {
        say(&format!("準備測試環境失敗：{e}"));
        return ExitCode::from(2);
    }
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            say(&format!("找不到自己的位置：{e}"));
            return ExitCode::from(2);
        }
    };

    say(&format!("安裝到：{}", args.install_to.display()));
    match install::install_logged(&env, &exe, &args.install_to, &mut say) {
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
            ExitCode::SUCCESS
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
            ExitCode::from(1)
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
}
