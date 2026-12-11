//! 全部在 TestEnv 的暫存資料夾和測試機碼底下。這裡還沒有 006～008，
//! 所以用測試自己的小工具照「先記再做」的順序建東西。

use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegSetValueExW,
};
use windows::core::HSTRING;

use super::*;
use crate::env::testing::TestEnv;
use crate::journal::{self, JournalWriter, RegRoot, RegValue, RunScope};

const APP: &str = "com.example.undo";

struct Setup {
    t: TestEnv,
    dir: PathBuf,
    journal: PathBuf,
    roots: AllowedRoots,
}

impl Setup {
    fn new() -> Setup {
        let t = TestEnv::new();
        let dir = t.env.programs_dir.join("Foo");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&t.env.start_menu_dir).unwrap();
        let roots = AllowedRoots::for_run(&t.env, &dir, APP).unwrap();
        Setup {
            journal: dir.join(journal::FILE_NAME),
            dir,
            roots,
            t,
        }
    }

    fn app_key(&self) -> String {
        self.roots.uninstall_key()
    }

    fn begin(&self) -> JournalWriter {
        JournalWriter::begin(
            &self.journal,
            RunBegin {
                scope: RunScope::User,
                app_id: APP.into(),
                app_version: "1.0".into(),
                install_dir: self.dir.clone(),
                install_dir_created: true,
            },
        )
        .unwrap()
    }

    fn runs(&self) -> Vec<Run> {
        journal::read(&self.journal).unwrap()
    }

    fn lnk(&self, name: &str) -> PathBuf {
        self.t.env.start_menu_dir.join(name)
    }
}

// ---- 測試用的「先記再做」 ----

fn mkdir(w: &mut JournalWriter, p: &Path) {
    w.record(&[Op::CreateDir { path: p.into() }]).unwrap();
    fs::create_dir(p).unwrap();
}

fn file(w: &mut JournalWriter, p: &Path, data: &[u8]) {
    w.record(&[Op::CreateFile {
        path: p.into(),
        size: data.len() as u64,
        crc32: crc32fast::hash(data),
    }])
    .unwrap();
    fs::write(p, data).unwrap();
}

fn shortcut(w: &mut JournalWriter, p: &Path) {
    w.record(&[Op::CreateShortcut { path: p.into() }]).unwrap();
    fs::write(p, b"not really a lnk").unwrap();
}

fn create_key_raw(key: &str) {
    let sub = HSTRING::from(key);
    let mut h = HKEY::default();
    // SAFETY: 測試機碼底下；h 是自己的輸出變數。
    unsafe {
        let err = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &sub,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut h,
            None,
        );
        assert!(err.is_ok(), "{err:?}");
        let _ = RegCloseKey(h);
    }
}

fn set_raw(key: &str, name: &str, kind: u32, data: &[u8]) {
    let sub = HSTRING::from(key);
    let mut h = HKEY::default();
    // SAFETY: 同上。
    unsafe {
        let err = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &sub,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut h,
            None,
        );
        assert!(err.is_ok());
        let err = RegSetValueExW(
            h,
            &HSTRING::from(name),
            None,
            windows::Win32::System::Registry::REG_VALUE_TYPE(kind),
            Some(data),
        );
        assert!(err.is_ok());
        let _ = RegCloseKey(h);
    }
}

fn sz(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn reg_key(w: &mut JournalWriter, key: &str) {
    w.record(&[Op::RegCreateKey {
        root: RegRoot::Hkcu,
        key: key.into(),
    }])
    .unwrap();
    create_key_raw(key);
}

fn reg_set(w: &mut JournalWriter, key: &str, name: &str, value: &str) {
    let prev = registry::read_value(key, name).unwrap();
    w.record(&[Op::RegSetValue {
        root: RegRoot::Hkcu,
        key: key.into(),
        name: name.into(),
        prev,
    }])
    .unwrap();
    set_raw(key, name, REG_SZ.0, &sz(value));
}

/// 一個典型的 run：兩層資料夾、三個檔案、一個捷徑、解除安裝機碼和兩個值。
fn typical_run(s: &Setup) {
    let mut w = s.begin();
    mkdir(&mut w, &s.dir.join("bin"));
    mkdir(&mut w, &s.dir.join(r"bin\data"));
    file(&mut w, &s.dir.join(r"bin\app.exe"), b"exe");
    file(&mut w, &s.dir.join(r"bin\data\a.dat"), b"aaaa");
    file(&mut w, &s.dir.join("readme.txt"), b"hello");
    shortcut(&mut w, &s.lnk("Foo.lnk"));
    reg_key(&mut w, &s.app_key());
    reg_set(&mut w, &s.app_key(), "DisplayName", "Foo");
    reg_set(&mut w, &s.app_key(), "DisplayVersion", "1.0");
    w.commit().unwrap();
}

fn outcomes(r: &Report) -> Vec<String> {
    r.items
        .iter()
        .map(|i| format!("{} {}", i.op.name(), i.outcome))
        .collect()
}

/// 安裝目錄底下除了日誌之外的東西。
fn leftovers(s: &Setup) -> Vec<PathBuf> {
    fn walk(p: &Path, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(p).unwrap() {
            let e = e.unwrap();
            out.push(e.path());
            if e.file_type().unwrap().is_dir() {
                walk(&e.path(), out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&s.dir, &mut out);
    out.retain(|p| p != &s.journal);
    out.sort();
    out
}

#[test]
fn 回滾_全部消失_安裝目錄本身留給呼叫的人() {
    let s = Setup::new();
    typical_run(&s);
    let report = undo(&s.runs(), Mode::Rollback, &s.roots);
    assert!(report.is_clean(), "{:#?}", outcomes(&report));
    assert!(
        report
            .items
            .iter()
            .all(|i| matches!(i.outcome, Outcome::Done)),
        "{:#?}",
        outcomes(&report)
    );
    assert_eq!(leftovers(&s), Vec::<PathBuf>::new());
    assert!(!s.lnk("Foo.lnk").exists());
    assert!(!registry::key_exists(&s.app_key()).unwrap());
    assert!(registry::key_exists(&s.t.env.uninstall_key_parent).unwrap());

    // 倒著做：最後一項（DisplayVersion）最先還原
    assert_eq!(report.items[0].op.name(), "reg_set_value");
    assert_eq!(report.items.last().unwrap().op.name(), "create_dir");

    // 呼叫的人：刪日誌，再刪安裝目錄
    let begin = s.runs()[0].begin.clone();
    fs::remove_file(&s.journal).unwrap();
    assert!(matches!(
        remove_install_dir_if_ours(&begin, &s.roots),
        Outcome::Done
    ));
    assert!(!s.dir.exists());
}

#[test]
fn 解除安裝_改過的檔案和使用者的檔案留下() {
    let s = Setup::new();
    typical_run(&s);
    fs::write(s.dir.join(r"bin\data\a.dat"), b"user edited").unwrap();
    fs::write(s.dir.join(r"bin\app.exe"), b"EXE").unwrap(); // 一樣長、內容不同
    fs::write(s.dir.join("notes.txt"), b"mine").unwrap();

    let report = undo(&s.runs(), Mode::Uninstall, &s.roots);
    assert!(report.is_clean(), "{:#?}", outcomes(&report));
    let kept: Vec<String> = report
        .items
        .iter()
        .filter(|i| matches!(i.outcome, Outcome::Kept(_)))
        .map(|i| format!("{:?} {}", i.op, i.outcome))
        .collect();
    assert_eq!(kept.len(), 4, "{kept:#?}"); // 兩個檔案、兩層資料夾

    assert!(s.dir.join(r"bin\data\a.dat").exists());
    assert!(s.dir.join(r"bin\app.exe").exists());
    assert!(s.dir.join("notes.txt").exists());
    assert!(!s.dir.join("readme.txt").exists());
    assert!(!s.lnk("Foo.lnk").exists());
    assert!(!registry::key_exists(&s.app_key()).unwrap());

    // 安裝目錄不空 → 留下
    let begin = s.runs()[0].begin.clone();
    fs::remove_file(&s.journal).unwrap();
    assert!(matches!(
        remove_install_dir_if_ours(&begin, &s.roots),
        Outcome::Kept(Why::NotEmpty)
    ));
    assert!(s.dir.join("notes.txt").exists());
}

#[test]
fn 回滾不看內容_改過也刪() {
    let s = Setup::new();
    typical_run(&s);
    fs::write(s.dir.join("readme.txt"), b"changed").unwrap();
    let report = undo(&s.runs(), Mode::Rollback, &s.roots);
    assert!(report.is_clean());
    assert!(!s.dir.join("readme.txt").exists());
}

#[test]
fn 登錄表_舊值寫回_沒有舊值就刪() {
    let s = Setup::new();
    let key = s.app_key();
    // 安裝前就有的機碼和值（例如上一個版本留下的，或使用者自己的）
    create_key_raw(&key);
    let old = sz(r"%LOCALAPPDATA%\old");
    set_raw(&key, "Path", REG_EXPAND_SZ.0, &old);
    set_raw(&key, "Keep", REG_SZ.0, &sz("untouched"));

    let mut w = s.begin();
    reg_set(&mut w, &key, "Path", "new");
    reg_set(&mut w, &key, "Fresh", "x");
    reg_set(&mut w, &key, "", "default value");
    w.commit().unwrap();

    let report = undo(&s.runs(), Mode::Uninstall, &s.roots);
    assert!(report.is_clean(), "{:#?}", outcomes(&report));
    assert_eq!(
        registry::read_value(&key, "Path").unwrap(),
        Some(RegValue {
            kind: REG_EXPAND_SZ.0,
            data: old
        })
    );
    assert_eq!(registry::read_value(&key, "Fresh").unwrap(), None);
    assert_eq!(registry::read_value(&key, "").unwrap(), None);
    assert_eq!(
        registry::read_value(&key, "Keep").unwrap().unwrap().data,
        sz("untouched")
    );
}

#[test]
fn 登錄表_機碼裡有使用者的值就留下() {
    let s = Setup::new();
    typical_run(&s);
    set_raw(&s.app_key(), "UserAdded", REG_SZ.0, &sz("x"));
    let report = undo(&s.runs(), Mode::Uninstall, &s.roots);
    assert!(report.is_clean());
    assert!(registry::key_exists(&s.app_key()).unwrap());
    let last_key = report
        .items
        .iter()
        .find(|i| i.op.name() == "reg_create_key")
        .unwrap();
    assert!(matches!(last_key.outcome, Outcome::Kept(Why::NotEmpty)));
}

#[test]
fn 指到根外面_拒絕_東西還在() {
    let s = Setup::new();
    let outside = s.t.root.join("Outside");
    fs::create_dir_all(&outside).unwrap();
    let victim = outside.join("victim.txt");
    fs::write(&victim, b"x").unwrap();

    let mut w = s.begin();
    // 改過的日誌：指到安裝目錄外面
    w.record(&[
        Op::CreateFile {
            path: victim.clone(),
            size: 1,
            crc32: crc32fast::hash(b"x"),
        },
        Op::CreateDir {
            path: outside.clone(),
        },
        Op::CreateShortcut {
            path: s.dir.join("evil.lnk"),
        },
        Op::RegCreateKey {
            root: RegRoot::Hkcu,
            key: s.t.reg_root.clone(),
        },
    ])
    .unwrap();
    file(&mut w, &s.dir.join("ok.txt"), b"ok");
    drop(w);

    let report = undo(&s.runs(), Mode::Rollback, &s.roots);
    assert!(!report.is_clean());
    assert_eq!(report.problems().count(), 4, "{:#?}", outcomes(&report));
    assert!(
        report
            .problems()
            .all(|i| matches!(i.outcome, Outcome::Refused(_)))
    );
    assert!(victim.exists());
    assert!(outside.exists());
    assert!(registry::key_exists(&s.t.reg_root).unwrap());
    assert!(!s.dir.join("ok.txt").exists()); // 被拒絕的不影響其他項目
}

#[test]
fn 兩個_run_只還原第二個() {
    let s = Setup::new();
    let mut w = s.begin();
    file(&mut w, &s.dir.join("first.txt"), b"1");
    w.commit().unwrap();
    let mut w = s.begin();
    file(&mut w, &s.dir.join("second.txt"), b"2");
    drop(w); // 沒 commit

    let runs = s.runs();
    assert_eq!(runs.len(), 2);
    let pending: Vec<Run> = runs.into_iter().filter(|r| !r.committed).collect();
    let report = undo(&pending, Mode::Rollback, &s.roots);
    assert!(report.is_clean());
    assert!(s.dir.join("first.txt").exists());
    assert!(!s.dir.join("second.txt").exists());
}

#[test]
fn 被佔用的檔案_失敗_其他照樣拆() {
    let s = Setup::new();
    typical_run(&s);
    // 別人開著、不讓人刪
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(s.dir.join("readme.txt"))
        .unwrap();

    let report = undo(&s.runs(), Mode::Rollback, &s.roots);
    let problems: Vec<&Item> = report.problems().collect();
    assert_eq!(problems.len(), 1, "{:#?}", outcomes(&report));
    assert!(matches!(problems[0].outcome, Outcome::Failed(_)));
    assert!(!s.dir.join(r"bin\app.exe").exists());
    assert!(!s.dir.join("bin").exists());
    assert!(!s.lnk("Foo.lnk").exists());
    assert!(!registry::key_exists(&s.app_key()).unwrap());

    // 放開之後再跑一次就拆乾淨了
    drop(held);
    let again = undo(&s.runs(), Mode::Rollback, &s.roots);
    assert!(again.is_clean());
    assert_eq!(leftovers(&s), Vec::<PathBuf>::new());
}

#[test]
fn 跑兩次結果一樣_第二次全部跳過() {
    let s = Setup::new();
    typical_run(&s);
    let first = undo(&s.runs(), Mode::Uninstall, &s.roots);
    assert!(first.is_clean());
    let second = undo(&s.runs(), Mode::Uninstall, &s.roots);
    assert!(
        second
            .items
            .iter()
            .all(|i| matches!(i.outcome, Outcome::Skipped(Why::NotFound))),
        "{:#?}",
        outcomes(&second)
    );
}

#[test]
fn 唯讀檔案也刪得掉() {
    let s = Setup::new();
    let mut w = s.begin();
    let p = s.dir.join("ro.txt");
    file(&mut w, &p, b"ro");
    w.commit().unwrap();
    let mut perm = fs::metadata(&p).unwrap().permissions();
    perm.set_readonly(true);
    fs::set_permissions(&p, perm).unwrap();

    let report = undo(&s.runs(), Mode::Uninstall, &s.roots);
    assert!(report.is_clean(), "{:#?}", outcomes(&report));
    assert!(!p.exists());
}

#[test]
fn 種類不對就留下() {
    let s = Setup::new();
    let mut w = s.begin();
    file(&mut w, &s.dir.join("thing"), b"x");
    mkdir(&mut w, &s.dir.join("folder"));
    w.commit().unwrap();
    // 使用者把檔案換成資料夾、資料夾換成檔案
    fs::remove_file(s.dir.join("thing")).unwrap();
    fs::create_dir(s.dir.join("thing")).unwrap();
    fs::remove_dir(s.dir.join("folder")).unwrap();
    fs::write(s.dir.join("folder"), b"y").unwrap();

    let report = undo(&s.runs(), Mode::Rollback, &s.roots);
    assert!(report.is_clean());
    assert!(
        report
            .items
            .iter()
            .all(|i| matches!(i.outcome, Outcome::Kept(Why::WrongKind)))
    );
    assert!(s.dir.join("thing").is_dir());
    assert!(s.dir.join("folder").is_file());
}

fn junction(link: &Path, target: &Path) {
    let out = Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn 資料夾被換成_junction_拒絕_外面的東西還在() {
    let s = Setup::new();
    let mut w = s.begin();
    mkdir(&mut w, &s.dir.join("sub"));
    file(&mut w, &s.dir.join(r"sub\a.txt"), b"a");
    w.commit().unwrap();

    // 把 sub 換成指向外面的 junction，外面剛好有同名檔案
    let outside = s.t.root.join("Outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("a.txt"), b"a").unwrap();
    fs::remove_file(s.dir.join(r"sub\a.txt")).unwrap();
    fs::remove_dir(s.dir.join("sub")).unwrap();
    junction(&s.dir.join("sub"), &outside);

    let report = undo(&s.runs(), Mode::Rollback, &s.roots);
    assert_eq!(report.problems().count(), 2, "{:#?}", outcomes(&report));
    assert!(outside.join("a.txt").exists());
    assert!(outside.exists());
}

#[test]
fn 檢查之後才被換成_junction_也刪不到外面() {
    // 直接呼叫刪除那一步，模擬「004 檢查完、還沒刪之前」被換掉。
    let s = Setup::new();
    let outside = s.t.root.join("Outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("a.txt"), b"a").unwrap();
    junction(&s.dir.join("sub"), &outside);

    let o = remove(&s.dir.join(r"sub\a.txt"), Kind::File(None));
    assert!(
        matches!(&o, Outcome::Refused(r) if r.rule == Rule::PathChanged),
        "{o}"
    );
    assert!(outside.join("a.txt").exists());

    // junction 本身：不跟隨，看到的是重新導向點
    let o = remove(&s.dir.join("sub"), Kind::Dir);
    assert!(
        matches!(&o, Outcome::Refused(r) if r.rule == Rule::ReparsePoint),
        "{o}"
    );
    assert!(outside.join("a.txt").exists());
}

#[test]
fn 安裝目錄不是這次建的就不刪() {
    let s = Setup::new();
    let mut begin = RunBegin {
        scope: RunScope::User,
        app_id: APP.into(),
        app_version: "1".into(),
        install_dir: s.dir.clone(),
        install_dir_created: false,
    };
    assert!(matches!(
        remove_install_dir_if_ours(&begin, &s.roots),
        Outcome::Kept(Why::NotCreatedByUs)
    ));
    assert!(s.dir.exists());

    // 跟允許的根不一致
    begin.install_dir_created = true;
    begin.install_dir = s.t.env.programs_dir.join("Other");
    fs::create_dir_all(&begin.install_dir).unwrap();
    assert!(matches!(
        remove_install_dir_if_ours(&begin, &s.roots),
        Outcome::Refused(_)
    ));
    assert!(begin.install_dir.exists());

    // 已經不在
    begin.install_dir = s.dir.clone();
    fs::remove_dir(&s.dir).unwrap();
    assert!(matches!(
        remove_install_dir_if_ours(&begin, &s.roots),
        Outcome::Skipped(Why::NotFound)
    ));
}
