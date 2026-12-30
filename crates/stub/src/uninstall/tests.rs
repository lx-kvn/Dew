//! 全部先用 009 的安裝流程裝進 TestEnv，再拆。不碰真的開始功能表、登錄表。

use std::fs;
use std::os::windows::fs::OpenOptionsExt;

use serde_json::Value;

use super::*;
use crate::install::InstallError;
use crate::install::tests::{Look, Setup, assert_installed, look, test_picture};
use crate::journal::{JournalWriter, RegRoot, RunBegin, RunScope};
use crate::ops::recorder::Recorder;
use crate::ops::{desktop, registry};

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
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
    assert!(!s.marker());
}

#[test]
fn 正常拆_跟裝之前一樣() {
    let (s, before) = installed();
    let r = go(&s).unwrap();
    assert!(r.report.is_clean());
    assert!(r.kept_files.is_empty() && r.kept_dirs.is_empty(), "{r:?}");
    assert_gone(&s, &before);
    // 本程式自己的資料夾（`data_dir`）可以留著。
    assert!(s.udir().parent().unwrap().is_dir());
}

#[test]
fn 解除安裝_有已完成安裝留下的標記_一起刪掉() {
    let (s, before) = installed();
    // 模擬安裝 commit 之後沒來得及刪標記。
    let marker = crate::pending::Marker {
        schema: crate::pending::SCHEMA,
        run: None,
        scope: s.env().run_scope(),
        install_dir: s.dir.clone(),
        journal: journal_of(&s),
    };
    crate::pending::write(s.env(), crate::install::tests::APP_ID, &marker).unwrap();
    assert!(s.marker());
    go(&s).unwrap();
    assert!(!s.udir().exists());
    assert_gone(&s, &before);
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
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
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
    assert!(registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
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
    let err = uninstall_with(&s.t.env, &journal_of(&s), &hooks, None).unwrap_err();
    assert!(matches!(err, UninstallError::Incomplete(_)), "{err:?}");
    // 「設定 → 應用程式」的項目和 uninstall.exe 都還在：使用者還找得到地方再拆一次。
    assert!(
        registry::read_value(RegRoot::Hkcu, &s.key(), "DisplayName")
            .unwrap()
            .is_some()
    );
    assert!(
        registry::read_value(RegRoot::Hkcu, &s.key(), "UninstallString")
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
            Op::CreateShortcut { .. }
            | Op::AddPathEntry { .. }
            | Op::RemovePathEntry { .. }
            | Op::CreateDesktopShortcut { .. }
            | Op::RemoveDesktopShortcut { .. }
            | Op::AddFileType { .. }
            | Op::RemoveFileType { .. }
            | Op::AddAppCommand { .. }
            | Op::RemoveAppCommand { .. }
            | Op::AddSupportedType { .. }
            | Op::RemoveSupportedType { .. } => false,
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
    let cases: [Case; 8] = [
        ("第二段沒 commit", |s| {
            let mut w = next_run(s);
            add_file(&mut w, &s.dir.join("new.txt"), b"2.0");
            drop(w);
            journal_of(s)
        }),
        ("第二段的安裝目錄不一樣", |s| {
            let other = s.t.env.programs_dir.join("Other");
            let w = JournalWriter::begin(
                &journal_of(s),
                RunBegin {
                    install_dir: other,
                    ..begin_info(s)
                },
            )
            .unwrap();
            w.commit().unwrap();
            journal_of(s)
        }),
        ("第一段的安裝目錄被改成別的", |s| {
            next_run(s).commit().unwrap();
            rewrite(&journal_of(s), |lines| {
                lines[0]["install_dir"] = s.t.env.programs_dir.join("Other").to_str().into();
            });
            journal_of(s)
        }),
        ("第二段的 App ID 不一樣", |s| {
            let w = JournalWriter::begin(
                &journal_of(s),
                RunBegin {
                    app_id: "fedcba9876543210fedcba9876543210".into(),
                    ..begin_info(s)
                },
            )
            .unwrap();
            w.commit().unwrap();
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
        assert!(
            registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap(),
            "{name}"
        );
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
        uninstall_with(&s.t.env, &journal_of(&s), &hooks, None).unwrap_err();
        go(&s).unwrap_or_else(|e| panic!("第 {n} 項之後停：{e:?}"));
        assert_gone(&s, &before);
    }
}

#[test]
fn 拆到一半停下_直接跑安裝檔_還看得到就修復_看不到就先收完再裝() {
    // 全新安裝的樣子，拿來比。
    let fresh = {
        let (s, _) = installed();
        look(&s)
    };
    let n_ops = op_count(&installed().0);
    let (mut resumed, mut repaired) = (0, 0);
    for n in 0..=n_ops {
        let (s, _) = installed();
        let hooks = Hooks {
            stop_after: Some(n),
            ..Hooks::default()
        };
        uninstall_with(&s.t.env, &journal_of(&s), &hooks, None).unwrap_err();
        let listed = registry::read_value(RegRoot::Hkcu, &s.key(), "DisplayName")
            .unwrap()
            .is_some();
        let report = s
            .plain()
            .unwrap_or_else(|e| panic!("第 {n} 項之後停：{e:?}"));
        if !listed {
            // 設定裡已經看不到：先接著把解除安裝收完，再全新安裝。
            assert_installed(&s, &report);
            assert_eq!(look(&s), fresh, "第 {n} 項之後停");
            resumed += 1;
            continue;
        }

        // 設定裡還看得到：日誌每段都 commit，當成重新安裝（修復），缺的檔案和捷徑補回來。
        for (p, d) in &s.files {
            let mut path = s.dir.clone();
            path.extend(p.split('/'));
            assert_eq!(&fs::read(&path).unwrap(), d, "第 {n} 項：{p}");
        }
        assert!(report.shortcut.is_file(), "第 {n} 項：捷徑");
        assert!(report.shortcut.starts_with(&s.t.env.start_menu_dir));
        let key = s.key();
        assert!(
            registry::read_value(RegRoot::Hkcu, &key, "DisplayName")
                .unwrap()
                .is_some(),
            "第 {n} 項：DisplayName"
        );
        let version = registry::read_value(RegRoot::Hkcu, &key, "DisplayVersion")
            .unwrap()
            .unwrap_or_else(|| panic!("第 {n} 項：沒有 DisplayVersion"));
        assert_eq!(version.kind, 1, "第 {n} 項");
        assert!(s.udir().join("uninstall.exe").is_file(), "第 {n} 項");
        assert!(!s.marker(), "第 {n} 項：標記還在");
        let runs = journal::read(&journal_of(&s)).unwrap();
        assert_eq!(runs.len(), 2, "第 {n} 項：日誌應該多一段");
        assert!(runs[0].committed && runs[1].committed, "第 {n} 項");

        // 再解除安裝一次：機碼、捷徑、解除安裝資料夾都拆掉。
        go(&s).unwrap_or_else(|e| panic!("第 {n} 項之後修復、再解除安裝：{e:?}"));
        assert!(
            !registry::key_exists(RegRoot::Hkcu, &key).unwrap(),
            "第 {n} 項：機碼"
        );
        assert!(!report.shortcut.exists(), "第 {n} 項：捷徑");
        assert!(!s.udir().exists(), "第 {n} 項：解除安裝資料夾");
        // 安裝資料夾裡除了備份暫存資料夾 `.dew-<run>` 之外不剩我們的檔案。
        // 修復時被取代的舊檔（uninstall.exe、icon.png 等）搬進了備份，
        // 備份資料夾要等任務單 059 的收尾才會刪，所以這裡還在。
        let left: Vec<String> = fs::read_dir(&s.dir)
            .map(|d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            left.iter().all(|n| n.starts_with(".dew-")),
            "第 {n} 項：安裝資料夾剩下 {left:?}"
        );
        repaired += 1;
    }
    assert!(resumed > 0 && repaired > 0);
}

#[test]
fn 接著拆沒拆乾淨_不裝() {
    let (s, _) = installed();
    // 拆到 DisplayName 拿掉為止（本體已經拆完，只剩入口的一部分），再把 uninstall.exe 鎖住。
    let runs = journal::read(&journal_of(&s)).unwrap();
    let roots = AllowedRoots::for_run(&s.t.env, &s.dir, crate::install::tests::APP_ID).unwrap();
    let (body, entry) = split(&runs, &roots);
    let (body, entry) = (&body[0], &entry[0]);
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
        None,
    )
    .unwrap_err();
    assert!(
        registry::read_value(RegRoot::Hkcu, &s.key(), "DisplayName")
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

// ---- 好幾段日誌（任務單 054）----
// 第一段用真的安裝流程裝；後面的段照 ADR-0013 第 3 點的順序手寫（先記再動手），模擬升級。

fn begin_info(s: &Setup) -> RunBegin {
    RunBegin {
        scope: RunScope::User,
        app_id: crate::install::tests::APP_ID.into(),
        app_version: "2.0".into(),
        install_dir: s.dir.clone(),
        install_dir_created: false,
        parents_created: 0,
    }
}

/// 在已經裝好的日誌後面接一段。
fn next_run(s: &Setup) -> JournalWriter {
    JournalWriter::begin(&journal_of(s), begin_info(s)).unwrap()
}

fn add_file(w: &mut JournalWriter, p: &Path, data: &[u8]) {
    w.record(&[Op::CreateFile {
        path: p.into(),
        size: data.len() as u64,
        crc32: crc32fast::hash(data),
    }])
    .unwrap();
    fs::write(p, data).unwrap();
}

fn backup_of(s: &Setup, w: &JournalWriter, n: u32) -> PathBuf {
    s.dir
        .join(crate::roots::backup_dir_name(w.run_id()))
        .join(n.to_string())
}

/// 這段的備份資料夾還沒建的話：先記 `create_dir` 再建（ADR-0013），回滾時才會一起收掉。
fn backup_dir(w: &mut JournalWriter, dir: &Path) {
    if !dir.exists() {
        w.record(&[Op::CreateDir { path: dir.into() }]).unwrap();
        fs::create_dir(dir).unwrap();
    }
}

/// 取代：記下來、原檔搬到備份、寫新的。
fn replace_file(s: &Setup, w: &mut JournalWriter, p: &Path, n: u32, data: &[u8]) {
    let backup = backup_of(s, w, n);
    backup_dir(w, backup.parent().unwrap());
    w.record(&[Op::ReplaceFile {
        path: p.into(),
        backup: backup.clone(),
        size: data.len() as u64,
        crc32: crc32fast::hash(data),
    }])
    .unwrap();
    fs::rename(p, &backup).unwrap();
    fs::write(p, data).unwrap();
}

/// 移除：記下來、原檔搬到備份。
fn remove_file(s: &Setup, w: &mut JournalWriter, p: &Path, n: u32) {
    let backup = backup_of(s, w, n);
    backup_dir(w, backup.parent().unwrap());
    w.record(&[Op::RemoveFile {
        path: p.into(),
        backup: backup.clone(),
    }])
    .unwrap();
    fs::rename(p, &backup).unwrap();
}

/// commit，再模擬升級的收尾把這段的備份刪掉（真的收尾是 058、059 的事）。
fn commit_and_drop_backups(s: &Setup, w: JournalWriter) {
    let backups = s.dir.join(crate::roots::backup_dir_name(w.run_id()));
    w.commit().unwrap();
    if backups.exists() {
        fs::remove_dir_all(backups).unwrap();
    }
}

/// 裝好 1.0 → 升級成 2.0（取代 app.exe、移除 d\e.txt、新增 new.txt）→ 再升級一次失敗、
/// 回滾完（abort）。回傳裝之前的樣子。
fn three_runs() -> (Setup, Look) {
    let (s, before) = installed();

    let mut w = next_run(&s);
    replace_file(&s, &mut w, &s.dir.join("app.exe"), 1, b"MZ-fake-main 2.0");
    remove_file(&s, &mut w, &s.dir.join(r"d\e.txt"), 2);
    add_file(&mut w, &s.dir.join("new.txt"), "2.0 才有".as_bytes());
    commit_and_drop_backups(&s, w);

    let mut w = next_run(&s);
    let a = s.dir.join("a.txt");
    replace_file(&s, &mut w, &a, 1, "3.0 沒裝成".as_bytes());
    add_file(&mut w, &s.dir.join("three.txt"), b"3.0");
    let runs = journal::read(&journal_of(&s)).unwrap();
    let roots = AllowedRoots::for_run(&s.t.env, &s.dir, crate::install::tests::APP_ID).unwrap();
    let rb = undo(&runs[2..], Mode::Rollback, &roots);
    assert!(rb.is_clean(), "{rb:?}");
    w.abort().unwrap();
    assert_eq!(fs::read_to_string(&a).unwrap(), "第一個檔案");

    let runs = journal::read(&journal_of(&s)).unwrap();
    assert_eq!(runs.len(), 3);
    assert!(runs[0].committed && runs[1].committed && runs[2].aborted);
    (s, before)
}

#[test]
fn 三段日誌_拆乾淨_跟裝之前一樣() {
    let (s, before) = three_runs();
    let r = go(&s).unwrap();
    assert!(r.report.is_clean(), "{r:?}");
    assert!(r.kept_files.is_empty() && r.kept_dirs.is_empty(), "{r:?}");
    assert_gone(&s, &before);
    // 回滾完的那段不算：它的項目一個都不該出現在報告裡。
    let aborted_ops = r
        .report
        .items
        .iter()
        .filter(|i| matches!(&i.op, Op::CreateFile { path, .. } if path.ends_with("three.txt")))
        .count();
    assert_eq!(aborted_ops, 0);
}

#[test]
fn 兩段日誌_改過的留_使用者自己的不碰_改過的只列一次() {
    let (s, _) = installed();
    let exe = s.dir.join("app.exe");
    let mut w = next_run(&s);
    replace_file(&s, &mut w, &exe, 1, b"MZ-fake-main 2.0");
    commit_and_drop_backups(&s, w);
    // 兩段都記了 app.exe；使用者又改過它，還自己放了一個檔案。
    fs::write(&exe, "使用者改過").unwrap();
    let mine = s.dir.join("mine.txt");
    fs::write(&mine, "我的").unwrap();

    let r = go(&s).unwrap();
    assert_eq!(r.kept_files, std::slice::from_ref(&exe));
    assert_eq!(r.kept_dirs, std::slice::from_ref(&s.dir));
    assert_eq!(fs::read_to_string(&exe).unwrap(), "使用者改過");
    assert_eq!(fs::read_to_string(&mine).unwrap(), "我的");
    let mut left: Vec<_> = fs::read_dir(&s.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    left.sort();
    assert_eq!(left, ["app.exe", "mine.txt"]);
    assert!(!s.udir().exists());
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
}

#[test]
fn 第二段才有的檔案開著_什麼都不動() {
    let (s, before) = installed();
    let mut w = next_run(&s);
    let new = s.dir.join("new.exe");
    add_file(&mut w, &new, b"MZ-new");
    commit_and_drop_backups(&s, w);
    let snap = look(&s);

    let locked = lock(&new);
    assert!(!in_use_now(&journal_of(&s)).is_empty(), "倒數前就該查到");
    let err = go(&s).unwrap_err();
    assert!(matches!(err, UninstallError::InUse(_)), "{err:?}");
    drop(locked);
    assert_eq!(look(&s), snap, "不該動任何東西");

    go(&s).unwrap();
    assert_gone(&s, &before);
}

#[test]
fn 三段日誌_拆到一半停下_重跑會拆完() {
    let n_ops: usize = {
        let (s, _) = three_runs();
        journal::read(&journal_of(&s))
            .unwrap()
            .iter()
            .filter(|r| !r.aborted)
            .map(|r| r.ops.len())
            .sum()
    };
    for n in 0..=n_ops {
        let (s, before) = three_runs();
        let hooks = Hooks {
            stop_after: Some(n),
            ..Hooks::default()
        };
        uninstall_with(&s.t.env, &journal_of(&s), &hooks, None).unwrap_err();
        go(&s).unwrap_or_else(|e| panic!("第 {n} 項之後停：{e:?}"));
        assert_gone(&s, &before);
    }
}

#[test]
fn 好幾段都裝好_安裝檔接著升級_日誌多一段() {
    // 任務單 058 之前這裡是擋下來；現在日誌認得、裝在同一個資料夾，就是重新安裝。
    let (s, _) = three_runs();
    let report = s.plain().unwrap();
    assert!(report.previous_cleanup.is_none());
    assert!(!s.marker());
    for (p, d) in &s.files {
        let mut path = s.dir.clone();
        path.extend(p.split('/'));
        assert_eq!(&fs::read(&path).unwrap(), d, "{p}");
    }
    let runs = journal::read(&journal_of(&s)).unwrap();
    assert_eq!(runs.len(), 4);
    assert!(runs[0].committed && runs[1].committed);
    assert!(runs[2].aborted);
    assert!(runs[3].committed);
    // 接著解除安裝，登錄表和解除安裝資料夾都拆掉。
    go(&s).unwrap();
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
    assert!(!s.udir().exists());
}

#[test]
fn 三段日誌_拆到只剩入口時停下_直接跑安裝檔_先收完再裝() {
    let fresh = {
        let (s, _) = installed();
        look(&s)
    };
    let (s, _) = three_runs();
    let total: usize = journal::read(&journal_of(&s))
        .unwrap()
        .iter()
        .filter(|r| !r.aborted)
        .map(|r| r.ops.len())
        .sum();
    // 只差最後一項：本體和機碼都拆了，設定裡已經看不到它。
    uninstall_with(
        &s.t.env,
        &journal_of(&s),
        &Hooks {
            stop_after: Some(total - 1),
            ..Hooks::default()
        },
        None,
    )
    .unwrap_err();
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
    assert!(journal_of(&s).exists());

    let report = s.plain().unwrap();
    assert_installed(&s, &report);
    assert_eq!(look(&s), fresh);
}

// 任務單 097：由解除安裝資料夾裡正在執行的解除安裝程式自己拆。
// 這裡的 uninstall.exe 沒有真的在執行，搬走正在執行的程式另由 `self_delete` 的測試驗證。

fn exe_of(s: &Setup) -> PathBuf {
    s.udir().join(crate::install::UNINSTALL_EXE)
}

fn trash_of(s: &Setup) -> PathBuf {
    s.t.env.data_dir.join(crate::product::TRASH_DIR_NAME)
}

fn go_running(s: &Setup, exe: &Path) -> Result<UninstallReport, UninstallError> {
    uninstall_running(&s.t.env, &journal_of(s), exe, &mut |_| {})
}

fn go_running_unchecked(s: &Setup) -> Result<UninstallReport, UninstallError> {
    let hooks = Hooks {
        skip_in_use_check: true,
        ..Hooks::default()
    };
    let exe = exe_of(s);
    let mut log = |_: &str| {};
    let running = Running {
        exe: &exe,
        log: &mut log,
    };
    uninstall_with(&s.t.env, &journal_of(s), &hooks, Some(running))
}

/// 暫存資料夾裡剛好一個搬走的檔案。確認後清掉，再比對其他東西跟裝之前一樣。
fn assert_gone_after_moving(s: &Setup, before: &Look) {
    let files: Vec<PathBuf> = fs::read_dir(trash_of(s))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    fs::remove_file(&files[0]).unwrap();
    fs::remove_dir(trash_of(s)).unwrap();
    assert_gone(s, before);
}

#[test]
fn 自己拆_全部拆乾淨_搬走的檔案留在暫存資料夾() {
    let (s, before) = installed();
    let r = go_running(&s, &exe_of(&s)).unwrap();
    assert!(r.report.is_clean(), "{r:?}");
    assert!(r.kept_files.is_empty() && r.kept_dirs.is_empty(), "{r:?}");
    assert_gone_after_moving(&s, &before);
}

/// `exe` 不對時回傳的錯誤，並確認前後的狀態相同。
fn refused(exe: impl FnOnce(&Setup) -> PathBuf) -> UninstallError {
    let (s, _) = installed();
    let exe = exe(&s);
    assert!(exe.is_file(), "{}", exe.display());
    let snap = look(&s);
    let err = go_running(&s, &exe).unwrap_err();
    assert_eq!(look(&s), snap, "不該動任何東西");
    assert!(exe_of(&s).is_file());
    assert!(!trash_of(&s).exists());
    err
}

#[test]
fn 自己拆_exe_不在解除安裝資料夾_什麼都不動() {
    let err = refused(|s| s.dir.join("app.exe"));
    assert!(matches!(err, UninstallError::Roots(_)), "{err:?}");
}

#[test]
fn 自己拆_exe_檔名不對_什麼都不動() {
    for name in [crate::install::ICON_PNG, journal::FILE_NAME] {
        let err = refused(|s| s.udir().join(name));
        assert!(matches!(err, UninstallError::Mismatch(_)), "{err:?}");
    }
}

#[test]
fn 自己拆_本體沒拆乾淨_不搬走() {
    let (s, before) = installed();
    let locked = lock(&s.dir.join("app.exe"));
    let err = go_running_unchecked(&s).unwrap_err();
    assert!(matches!(err, UninstallError::Incomplete(_)), "{err:?}");
    assert!(exe_of(&s).is_file());
    assert!(!trash_of(&s).exists());
    assert!(journal_of(&s).exists());
    drop(locked);
    go_running(&s, &exe_of(&s)).unwrap();
    assert_gone_after_moving(&s, &before);
}

#[test]
fn 自己拆_搬不走_入口和日誌都還在() {
    let (s, before) = installed();
    fs::write(trash_of(&s), b"not a directory").unwrap();
    let err = go_running(&s, &exe_of(&s)).unwrap_err();
    assert!(matches!(err, UninstallError::MoveAway(_)), "{err:?}");
    assert!(registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
    assert!(journal_of(&s).exists());
    assert!(exe_of(&s).is_file());
    assert_eq!(fs::read(trash_of(&s)).unwrap(), b"not a directory");
    fs::remove_file(trash_of(&s)).unwrap();
    go_running(&s, &exe_of(&s)).unwrap();
    assert_gone_after_moving(&s, &before);
}

#[test]
fn 自己拆_入口沒拆乾淨_放回原位() {
    let (s, before) = installed();
    let original = fs::read(exe_of(&s)).unwrap();
    let locked = lock(&s.udir().join(crate::install::ICON_PNG));
    let err = go_running_unchecked(&s).unwrap_err();
    assert!(matches!(err, UninstallError::Incomplete(_)), "{err:?}");
    assert_eq!(fs::read(exe_of(&s)).unwrap(), original);
    assert!(!trash_of(&s).exists());
    assert!(journal_of(&s).exists());
    drop(locked);
    go_running(&s, &exe_of(&s)).unwrap();
    assert_gone_after_moving(&s, &before);
}

#[test]
fn 自己拆_三段日誌_拆乾淨() {
    let (s, before) = three_runs();
    let r = go_running(&s, &exe_of(&s)).unwrap();
    assert!(r.report.is_clean(), "{r:?}");
    assert!(r.kept_files.is_empty() && r.kept_dirs.is_empty(), "{r:?}");
    assert_gone_after_moving(&s, &before);
}

#[test]
fn 解除安裝要檢查的檔案() {
    let s = Setup::new();
    assert_eq!(files_in_use_check(&journal_of(&s)), Vec::<PathBuf>::new());
    s.plain().unwrap();
    let files = files_in_use_check(&journal_of(&s));
    assert!(files.contains(&s.dir.join("app.exe")), "{files:?}");
}

/// 和 [`installed`] 相同，但是裝之前桌面資料夾已經存在。
fn installed_with_desktop() -> (Setup, Look) {
    let s = Setup::new();
    fs::create_dir_all(s.env().desktop_dir.as_ref().unwrap()).unwrap();
    let before = look(&s);
    s.plain().unwrap();
    (s, before)
}

/// 在裝好的日誌後面接一段，只建立桌面捷徑。
fn add_desktop_shortcut(s: &Setup) -> PathBuf {
    let desktop = s.env().desktop_dir.clone().unwrap();
    let runs = journal::read(&journal_of(s)).unwrap();
    let begin = runs.last().unwrap().begin.clone();
    let roots = AllowedRoots::for_run(s.env(), &s.dir, &begin.app_id).unwrap();
    let mut w = JournalWriter::begin(&journal_of(s), begin).unwrap();
    let mut rec = Recorder::new(&mut w, &roots);
    let made =
        desktop::create(&mut rec, &roots, "Foo.lnk", &s.dir.join("app.exe")).expect("寫日誌");
    assert!(matches!(made, desktop::Created::Created), "{made:?}");
    w.commit().unwrap();
    desktop.join("Foo.lnk")
}

#[test]
fn 桌面移動之後_解除安裝仍然刪掉捷徑() {
    let (s, _) = installed_with_desktop();
    let moved = s.t.root.join("MovedDesktop");
    fs::create_dir_all(&moved).unwrap();
    let link = add_desktop_shortcut(&s);
    fs::rename(&link, moved.join("Foo.lnk")).unwrap();
    let mut env = s.env().clone();
    env.desktop_dir = Some(moved.clone());

    let r = uninstall(&env, &journal_of(&s)).unwrap();
    assert!(r.report.is_clean());
    assert!(!moved.join("Foo.lnk").exists());
    assert!(!s.dir.exists() && !s.udir().exists());
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
}

#[test]
fn 沒有桌面時_含桌面捷徑的日誌仍然可以解除安裝() {
    let (s, before) = installed_with_desktop();
    let link = add_desktop_shortcut(&s);
    let mut env = s.env().clone();
    env.desktop_dir = None;

    let r = uninstall(&env, &journal_of(&s)).unwrap();
    assert!(r.report.is_clean());
    assert!(link.exists(), "找不到桌面時不更動任何檔案");
    fs::remove_file(&link).unwrap();
    assert_gone(&s, &before);
}

#[test]
fn 桌面捷徑刪不掉時回報未完成_重跑會接著拆() {
    let (s, before) = installed_with_desktop();
    let link = add_desktop_shortcut(&s);
    let locked = lock(&link);
    let err = go(&s).unwrap_err();
    assert!(matches!(err, UninstallError::Incomplete(_)), "{err:?}");
    assert!(journal_of(&s).exists() && s.udir().exists());
    drop(locked);
    go(&s).unwrap();
    assert!(!link.exists());
    assert_gone(&s, &before);
}

#[test]
fn 桌面捷徑算本體() {
    let (s, _) = installed_with_desktop();
    add_desktop_shortcut(&s);
    let runs = journal::read(&journal_of(&s)).unwrap();
    let roots = AllowedRoots::for_run(s.env(), &s.dir, crate::install::tests::APP_ID).unwrap();
    let (body, entry) = split(&runs, &roots);
    let count = |runs: &[Run]| {
        runs.iter()
            .flat_map(|r| &r.ops)
            .filter(|op| matches!(op, Op::CreateDesktopShortcut { .. }))
            .count()
    };
    assert_eq!((count(&body), count(&entry)), (1, 0));
}

/// 重寫安裝檔之後安裝，確認「開始」功能表的捷徑指向主程式。
#[track_caller]
fn put_desktop(s: &mut Setup, version: &str, enabled: bool) {
    s.version = version.into();
    s.desktop_shortcut = enabled;
    s.rebuild();
    let report = s.plain().unwrap();
    assert!(report.shortcut.starts_with(&s.env().start_menu_dir));
    assert_eq!(
        crate::ops::shortcut::link_target(&report.shortcut).unwrap(),
        s.dir.join("app.exe")
    );
}

/// 把安裝檔寫回 `Setup::new` 的內容，再確認環境和安裝前一樣。快照包含安裝檔本身。
#[track_caller]
fn assert_gone_restored(s: &mut Setup, before: &Look) {
    s.version = "1.2.3".into();
    s.desktop_shortcut = false;
    s.app_name = None;
    s.rebuild();
    assert_gone(s, before);
}

/// 還沒安裝的 `Setup`，桌面資料夾已經建立。
fn with_desktop() -> (Setup, PathBuf) {
    let s = Setup::new();
    let desktop = s.env().desktop_dir.clone().unwrap();
    fs::create_dir_all(&desktop).unwrap();
    (s, desktop)
}

#[test]
fn 安裝時建立的桌面捷徑_解除安裝後不在() {
    let (mut s, desktop) = with_desktop();
    let before = look(&s);
    put_desktop(&mut s, "1.0.0", true);
    assert!(desktop.join("測試程式.lnk").is_file());
    go(&s).unwrap();
    assert!(!desktop.join("測試程式.lnk").exists());
    assert_gone_restored(&mut s, &before);
}

#[test]
fn 安裝前就有的同名檔案_解除安裝後仍然在() {
    let (mut s, desktop) = with_desktop();
    fs::write(desktop.join("測試程式.lnk"), b"mine").unwrap();
    let before = look(&s);
    put_desktop(&mut s, "1.0.0", true);
    go(&s).unwrap();
    assert_eq!(fs::read(desktop.join("測試程式.lnk")).unwrap(), b"mine");
    assert_gone_restored(&mut s, &before);
}

#[test]
fn 沒有桌面時安裝的程式_解除安裝成功() {
    for none in [false, true] {
        let mut s = Setup::new();
        if none {
            s.t.env.desktop_dir = None;
        }
        let before = look(&s);
        put_desktop(&mut s, "1.0.0", true);
        go(&s).unwrap();
        assert_gone_restored(&mut s, &before);
    }
}

#[test]
fn 連續更新三次之後解除安裝_桌面沒有檔案() {
    let (mut s, desktop) = with_desktop();
    let before = look(&s);
    put_desktop(&mut s, "1.0.0", true);
    put_desktop(&mut s, "1.1.0", false);
    put_desktop(&mut s, "1.2.0", true);
    s.app_name = Some("Haze".into());
    put_desktop(&mut s, "1.3.0", true);
    assert!(desktop.join("Haze.lnk").is_file());
    go(&s).unwrap();
    assert_eq!(fs::read_dir(&desktop).unwrap().count(), 0);
    assert_gone_restored(&mut s, &before);
}

// ---------- 154：解除安裝資料夾裡的備份 ----------

#[test]
fn 解除安裝資料夾裡沒收掉的備份_一起刪掉() {
    let s = crate::install::tests::upgraded_with_side_backups_left();
    go(&s).unwrap();
    assert!(!s.udir().exists());
}

#[test]
fn 日誌沒有列出的_dew_檔案_不刪() {
    let s = crate::install::tests::upgraded_with_side_backups_left();
    let runs = journal::read(&journal_of(&s)).unwrap();
    let other = s
        .udir()
        .join(crate::roots::side_backup_name(&runs[1].id, 99));
    fs::write(&other, "日誌沒有列出").unwrap();
    // 資料夾因此不是空的，收尾回報失敗。
    assert!(matches!(go(&s), Err(UninstallError::Cleanup(_))));
    assert_eq!(fs::read_to_string(&other).unwrap(), "日誌沒有列出");
    assert_eq!(fs::read_dir(s.udir()).unwrap().count(), 1);
}

#[test]
fn checked_files_傳回安裝的檔案_不含解除安裝程式() {
    let (s, _before) = installed();
    let exe = exe_of(&s);
    let files = checked_files(&s.t.env, &journal_of(&s), &exe).unwrap();
    assert!(!files.is_empty());
    assert!(files.iter().all(|f| f.starts_with(&s.dir)), "{files:?}");
    assert!(!files.contains(&exe), "{files:?}");
}

#[test]
fn checked_files_日誌在別的資料夾時傳回錯誤() {
    let (s, _before) = installed();
    let other = s.t.root.join("elsewhere");
    fs::create_dir_all(&other).unwrap();
    let journal = other.join(journal::FILE_NAME);
    fs::copy(journal_of(&s), &journal).unwrap();
    let got = checked_files(&s.t.env, &journal, &exe_of(&s));
    assert!(matches!(got, Err(UninstallError::Roots(_))), "{got:?}");
}

#[test]
fn checked_files_不含允許的根以外的檔案() {
    let (s, _before) = installed();
    let outside = s.t.root.join("outside.bin");
    fs::write(&outside, b"outside").unwrap();
    let mut w = next_run(&s);
    add_file(&mut w, &outside, b"outside");
    w.commit().unwrap();
    // 沒有檢查的清單含有這個檔案。
    assert!(files_in_use_check(&journal_of(&s)).contains(&outside));
    let files = checked_files(&s.t.env, &journal_of(&s), &exe_of(&s)).unwrap();
    assert!(!files.is_empty());
    assert!(!files.contains(&outside), "{files:?}");
}

/// 任務單 200：`screen.json` 寫進日誌，解除安裝時和其他檔案一起刪除。
#[test]
fn 有畫面設定檔_解除安裝後全部刪除() {
    for upgrades in [0, 2] {
        let mut s = Setup::new();
        s.background = Some(test_picture(1));
        s.rebuild();
        s.plain().unwrap();
        for n in 0..upgrades {
            s.version = format!("2.{n}");
            s.background = Some(test_picture(2 + n));
            s.rebuild();
            s.plain().unwrap();
        }
        assert!(s.udir().join(crate::install::SCREEN_JSON).is_file());
        let r = go(&s).unwrap();
        assert!(r.report.is_clean(), "升級 {upgrades} 次");
        assert!(r.kept_files.is_empty() && r.kept_dirs.is_empty(), "{r:?}");
        // 升級會重寫安裝檔，所以不能用 `assert_gone` 比對安裝前的整個環境。
        assert!(!s.dir.exists());
        assert!(!s.udir().exists());
        assert!(!registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
        assert!(!s.marker());
    }
}
