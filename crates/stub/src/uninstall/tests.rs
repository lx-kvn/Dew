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

fn lock(p: &Path) -> fs::File {
    fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(p)
        .unwrap()
}

#[test]
fn 有程式開著檔案_什麼都不動_結束後再拆會拆乾淨() {
    let (s, before) = installed();
    let after_install = look(&s);
    let locked = lock(&s.dir.join("sub").join("b.txt"));
    let err = go(&s).unwrap_err();
    let UninstallError::InUse(names) = &err else {
        panic!("{err:?}");
    };
    assert!(!names.is_empty(), "要說是哪個程式");
    // 鎖著的檔案讀不了，先放開再比（放開不會改任何東西）。
    drop(locked);
    assert_eq!(look(&s), after_install, "檔案、捷徑、登錄表都不能動");
    assert!(journal_of(&s).exists());
    assert!(registry::key_exists(&s.key()).unwrap());
    go(&s).unwrap();
    assert_gone(&s, &before);
}

#[test]
fn 倒數前先查_只問不動_查得到開著的程式() {
    let (s, before) = installed();
    let after_install = look(&s);
    let journal = journal_of(&s);
    assert!(in_use_now(&journal).is_empty(), "沒人開著就是空的");
    let locked = lock(&s.dir.join("sub").join("b.txt"));
    assert!(!in_use_now(&journal).is_empty(), "要說是哪個程式");
    drop(locked);
    assert_eq!(look(&s), after_install, "只問，什麼都不能動");
    assert!(
        in_use_now(&s.dir.join("沒有這個日誌.jsonl")).is_empty(),
        "讀不到就當沒有"
    );
    go(&s).unwrap();
    assert_gone(&s, &before);
}

#[test]
fn 被改過的檔案開著_也算正在使用() {
    // 要比對內容才知道該不該留，別人獨佔開著連比對都打不開，所以一樣先擋。
    let (s, _) = installed();
    let f = s.dir.join("sub").join("b.txt");
    fs::write(&f, "使用者改過").unwrap();
    let locked = lock(&f);
    assert!(matches!(go(&s).unwrap_err(), UninstallError::InUse(_)));
    drop(locked);
    let r = go(&s).unwrap();
    assert_eq!(r.kept_files, vec![f]);
}

#[test]
fn 檢查完才被鎖住_入口還在_放開後再拆會拆乾淨() {
    let (s, before) = installed();
    let locked = lock(&s.dir.join("sub").join("b.txt"));
    let hooks = Hooks {
        skip_in_use_check: true,
        ..Hooks::default()
    };
    let err = uninstall_with(&s.t.env, &journal_of(&s), &hooks).unwrap_err();
    assert!(matches!(err, UninstallError::Incomplete(_)), "{err:?}");
    // 「設定 → 應用程式」的項目和 uninstall.exe 都還在：使用者還找得到地方再拆一次。
    assert!(
        registry::read_value(&s.key(), "DisplayName")
            .unwrap()
            .is_some()
    );
    assert!(
        registry::read_value(&s.key(), "UninstallString")
            .unwrap()
            .is_some()
    );
    assert!(s.udir().join(crate::install::UNINSTALL_EXE).exists());
    assert!(journal_of(&s).exists(), "日誌要留著");
    drop(locked);
    go(&s).unwrap();
    assert_gone(&s, &before);
}

#[test]
fn 入口在本體全部拆完之後才拆() {
    let (s, _) = installed();
    let r = go(&s).unwrap();
    let roots = AllowedRoots::for_run(&s.t.env, &s.dir, crate::install::tests::APP_ID).unwrap();
    let is_entry: Vec<bool> = r
        .report
        .items
        .iter()
        .map(|i| match &i.op {
            Op::CreateFile { path, .. }
            | Op::CreateDir { path }
            | Op::ReplaceFile { path, .. }
            | Op::RemoveFile { path, .. } => roots.check_in_uninstall_dir(path).is_ok(),
            Op::RegCreateKey { .. } | Op::RegSetValue { .. } => true,
            Op::CreateShortcut { .. } => false,
        })
        .collect();
    let first = is_entry.iter().position(|&e| e).expect("要有入口");
    assert!(
        is_entry[first..].iter().all(|&e| e),
        "入口之後不能再拆本體：{is_entry:?}"
    );
    assert!(
        r.report.items[first..]
            .iter()
            .any(|i| matches!(&i.op, Op::CreateFile { path, .. } if path.ends_with(crate::install::UNINSTALL_EXE))),
        "uninstall.exe 是入口"
    );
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
            ..Hooks::default()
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
            ..Hooks::default()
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
    // 拆到 DisplayName 拿掉為止（本體已經拆完，只剩入口的一部分），再把 uninstall.exe 鎖住。
    let run = &journal::read(&journal_of(&s)).unwrap()[0];
    let roots = AllowedRoots::for_run(&s.t.env, &s.dir, crate::install::tests::APP_ID).unwrap();
    let (body, entry) = split(run, &roots);
    let i = entry
        .ops
        .iter()
        .position(|o| matches!(o, Op::RegSetValue { name, .. } if name == "DisplayName"))
        .unwrap();
    uninstall_with(
        &s.t.env,
        &journal_of(&s),
        &Hooks {
            stop_after: Some(body.ops.len() + entry.ops.len() - i),
            ..Hooks::default()
        },
    )
    .unwrap_err();
    assert!(
        registry::read_value(&s.key(), "DisplayName")
            .unwrap()
            .is_none()
    );
    let locked = lock(&s.udir().join(crate::install::UNINSTALL_EXE));
    let err = s.plain().unwrap_err();
    assert!(
        matches!(
            err,
            InstallError::PreviousUninstallIncomplete(
                UninstallError::InUse(_) | UninstallError::Incomplete(_)
            )
        ),
        "{err:?}"
    );
    drop(locked);
    // 日誌留著，下次再接著拆；這次什麼都沒裝。
    assert!(journal_of(&s).exists());
    assert!(!s.marker());
    s.plain().unwrap();
}
