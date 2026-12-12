//! 全部先用 009 的安裝流程裝進 TestEnv，再拆。不碰真的開始功能表、登錄表。

use std::fs;
use std::os::windows::fs::OpenOptionsExt;

use serde_json::Value;

use super::*;
use crate::install::InstallError;
use crate::install::tests::{Look, Setup, assert_installed, look};
use crate::ops::registry;

fn journal_of(s: &Setup) -> PathBuf {
    s.udir().join(journal::FILE_NAME)
}

fn go(s: &Setup) -> Result<UninstallReport, UninstallError> {
    uninstall(&s.t.env, &journal_of(s))
}

/// 裝好之前的樣子、裝好之後的 Setup。
fn installed() -> (Setup, Look) {
    let s = Setup::new();
    let before = look(&s);
    s.plain().unwrap();
    (s, before)
}

/// 拆乾淨：跟裝之前一樣，解除安裝資料夾、機碼都不在。
fn assert_gone(s: &Setup, before: &Look) {
    assert_eq!(&look(s), before);
    assert!(!s.dir.exists());
    assert!(!s.udir().exists());
    assert!(!registry::key_exists(&s.key()).unwrap());
    assert!(!s.marker());
}

#[test]
fn 正常拆_跟裝之前一樣() {
    let (s, before) = installed();
    let r = go(&s).unwrap();
    assert!(r.report.is_clean());
    assert!(r.kept_files.is_empty() && r.kept_dirs.is_empty(), "{r:?}");
    assert_gone(&s, &before);
    // `<data_dir>\Uninstall` 這層可以留著。
    assert!(s.udir().parent().unwrap().is_dir());
}

#[test]
fn 改過的檔案和安裝目錄留著_其他拆掉() {
    let (s, _) = installed();
    let changed = s.dir.join("a.txt");
    fs::write(&changed, "使用者改過").unwrap();
    let r = go(&s).unwrap();
    assert_eq!(r.kept_files, std::slice::from_ref(&changed));
    assert_eq!(r.kept_dirs, std::slice::from_ref(&s.dir));
    assert_eq!(fs::read_to_string(&changed).unwrap(), "使用者改過");
    let left: Vec<_> = fs::read_dir(&s.dir).unwrap().collect();
    assert_eq!(left.len(), 1, "只剩改過的那個檔案");
    assert!(!s.udir().exists());
    assert!(!registry::key_exists(&s.key()).unwrap());
    assert!(!s.t.env.start_menu_dir.join("Foo.lnk").exists());
}

#[test]
fn 使用者自己加的檔案留著() {
    let (s, _) = installed();
    let mine = s.dir.join("sub").join("mine.txt");
    fs::write(&mine, "我的").unwrap();
    let r = go(&s).unwrap();
    assert!(r.kept_files.is_empty());
    assert_eq!(r.kept_dirs, [s.dir.join("sub"), s.dir.clone()]);
    assert!(mine.exists());
    assert!(!s.dir.join("app.exe").exists());
    assert!(!s.dir.join("sub").join("b.txt").exists());
    assert!(!s.dir.join("sub").join("deep").exists());
    assert!(!s.udir().exists());
}

#[test]
fn 安裝資料夾被整個刪掉_照樣拆乾淨() {
    let (s, before) = installed();
    fs::remove_dir_all(&s.dir).unwrap();
    let r = go(&s).unwrap();
    assert!(r.report.is_clean());
    assert!(r.kept_files.is_empty() && r.kept_dirs.is_empty());
    assert_gone(&s, &before);
}

#[test]
fn 檔案被鎖住_日誌留著_放開後重跑成功() {
    let (s, before) = installed();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(s.dir.join("sub").join("b.txt"))
        .unwrap();
    let err = go(&s).unwrap_err();
    assert!(matches!(err, UninstallError::Incomplete(_)), "{err:?}");
    assert!(journal_of(&s).exists(), "日誌要留著");
    drop(locked);
    go(&s).unwrap();
    assert_gone(&s, &before);
}

#[test]
fn 跑兩次_第二次找不到日誌_什麼都不動() {
    let (s, before) = installed();
    go(&s).unwrap();
    let err = go(&s).unwrap_err();
    assert!(matches!(err, UninstallError::NoJournal(_)), "{err:?}");
    assert_gone(&s, &before);
}

/// 改日誌的每一行。
fn rewrite(path: &Path, f: impl Fn(&mut Vec<Value>)) {
    let text = fs::read_to_string(path).unwrap();
    let mut lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    f(&mut lines);
    let out: String = lines.iter().map(|v| format!("{v}\n")).collect();
    fs::write(path, out).unwrap();
}

#[test]
fn 日誌不對_什麼都不動() {
    type Case = (&'static str, fn(&Setup) -> PathBuf);
    let cases: [Case; 5] = [
        ("兩個 run", |s| {
            rewrite(&journal_of(s), |lines| {
                let mut again = lines.clone();
                for v in &mut again {
                    v["run"] = "another-run".into();
                }
                lines.extend(again);
            });
            journal_of(s)
        }),
        ("沒 commit", |s| {
            rewrite(&journal_of(s), |lines| {
                lines.pop();
            });
            journal_of(s)
        }),
        ("搬到別的地方", |s| {
            let other = s.t.root.join("elsewhere");
            fs::create_dir_all(&other).unwrap();
            let p = other.join(journal::FILE_NAME);
            fs::copy(journal_of(s), &p).unwrap();
            p
        }),
        ("解除安裝資料夾裡、但名字不對", |s| {
            let p = s.udir().join("other.jsonl");
            fs::copy(journal_of(s), &p).unwrap();
            p
        }),
        ("安裝目錄改成 Windows", |s| {
            rewrite(&journal_of(s), |lines| {
                lines[0]["install_dir"] = r"C:\Windows".into();
            });
            journal_of(s)
        }),
    ];
    for (name, prep) in cases {
        let (s, _) = installed();
        let path = prep(&s);
        let snap = look(&s);
        let err = uninstall(&s.t.env, &path).unwrap_err();
        assert!(
            !matches!(
                err,
                UninstallError::Incomplete(_) | UninstallError::Cleanup(_)
            ),
            "{name}：{err:?}"
        );
        assert_eq!(look(&s), snap, "{name}：不該動任何東西");
        assert!(registry::key_exists(&s.key()).unwrap(), "{name}");
    }
}

fn op_count(s: &Setup) -> usize {
    journal::read(&journal_of(s)).unwrap()[0].ops.len()
}

#[test]
fn 拆到一半停下_重跑會拆完() {
    let n_ops = op_count(&installed().0);
    for n in 0..=n_ops {
        let (s, before) = installed();
        let hooks = Hooks {
            stop_after: Some(n),
        };
        uninstall_with(&s.t.env, &journal_of(&s), &hooks).unwrap_err();
        go(&s).unwrap_or_else(|e| panic!("第 {n} 項之後停：{e:?}"));
        assert_gone(&s, &before);
    }
}

#[test]
fn 拆到一半停下_直接跑安裝檔_先收完再裝() {
    // 全新安裝的樣子，拿來比。
    let fresh = {
        let (s, _) = installed();
        look(&s)
    };
    let n_ops = op_count(&installed().0);
    let mut resumed = 0;
    for n in 0..=n_ops {
        let (s, _) = installed();
        let hooks = Hooks {
            stop_after: Some(n),
        };
        uninstall_with(&s.t.env, &journal_of(&s), &hooks).unwrap_err();
        let listed = registry::read_value(&s.key(), "DisplayName")
            .unwrap()
            .is_some();
        match s.plain() {
            Ok(report) => {
                assert!(!listed, "第 {n} 項：設定裡還看得到，不該接著拆");
                assert_installed(&s, &report);
                assert_eq!(look(&s), fresh, "第 {n} 項之後停");
                resumed += 1;
            }
            Err(InstallError::AlreadyInstalled { .. }) => {
                assert!(listed, "第 {n} 項：設定裡已經看不到，應該接著拆");
            }
            Err(e) => panic!("第 {n} 項之後停：{e:?}"),
        }
    }
    assert!(resumed > 0);
}

#[test]
fn 接著拆沒拆乾淨_不裝() {
    let (s, _) = installed();
    // 拆到 DisplayName 拿掉為止（檔案都還在），再把一個檔案鎖住。
    let ops = &journal::read(&journal_of(&s)).unwrap()[0].ops;
    let i = ops
        .iter()
        .position(|o| matches!(o, Op::RegSetValue { name, .. } if name == "DisplayName"))
        .unwrap();
    uninstall_with(
        &s.t.env,
        &journal_of(&s),
        &Hooks {
            stop_after: Some(ops.len() - i),
        },
    )
    .unwrap_err();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(s.dir.join("app.exe"))
        .unwrap();
    let err = s.plain().unwrap_err();
    assert!(
        matches!(
            err,
            InstallError::PreviousUninstallIncomplete(UninstallError::Incomplete(_))
        ),
        "{err:?}"
    );
    drop(locked);
    // 日誌留著，下次再接著拆；這次什麼都沒裝。
    assert!(journal_of(&s).exists());
    assert!(!s.marker());
    s.plain().unwrap();
}
