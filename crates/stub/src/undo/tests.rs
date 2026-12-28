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
/// 直接呼叫 `undo_one` 時使用的段識別碼。
const RUN_ID: &str = "r1";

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
                parents_created: 0,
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

// ---- 桌面捷徑（ADR-0020） ----

impl Setup {
    fn desktop(&self) -> PathBuf {
        self.t.env.desktop_dir.clone().unwrap()
    }

    /// 只含一個桌面項目的已完成日誌，還原之後回傳那一項的結果。
    fn undo_desktop(&self, op: Op, mode: Mode) -> Outcome {
        let mut w = self.begin();
        w.record(&[op]).unwrap();
        w.commit().unwrap();
        let mut report = undo(&self.runs(), mode, &self.roots);
        fs::remove_file(&self.journal).unwrap();
        report.items.remove(0).outcome
    }

    fn create_op(&self) -> Op {
        Op::CreateDesktopShortcut {
            name: "Foo.lnk".into(),
            target: self.dir.join("app.exe"),
        }
    }

    fn remove_op(&self) -> Op {
        Op::RemoveDesktopShortcut {
            name: "Foo.lnk".into(),
            target: self.dir.join("app.exe"),
        }
    }
}

#[test]
fn 還原建立桌面捷徑的每一種情況() {
    for mode in [Mode::Rollback, Mode::Uninstall] {
        let s = Setup::new();
        let link = s.desktop().join("Foo.lnk");
        // 桌面資料夾不存在；日誌已經寫入但是檔案還沒有建立。
        let o = s.undo_desktop(s.create_op(), mode);
        assert!(matches!(o, Outcome::Skipped(Why::NotFound)), "{o}");
        fs::create_dir_all(s.desktop()).unwrap();
        let o = s.undo_desktop(s.create_op(), mode);
        assert!(matches!(o, Outcome::Skipped(Why::NotFound)), "{o}");

        fs::create_dir(&link).unwrap();
        let o = s.undo_desktop(s.create_op(), mode);
        assert!(matches!(o, Outcome::Kept(Why::WrongKind)), "{o}");
        assert!(link.is_dir());
        fs::remove_dir(&link).unwrap();

        fs::write(&link, b"x").unwrap();
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&link)
            .unwrap();
        let o = s.undo_desktop(s.create_op(), mode);
        assert!(matches!(o, Outcome::Failed(_)), "{o}");
        drop(locked);

        let o = s.undo_desktop(s.create_op(), mode);
        assert!(matches!(o, Outcome::Done), "{o}");
        assert!(!link.exists());

        // 唯讀的捷徑也刪得掉。
        fs::write(&link, b"x").unwrap();
        let mut perm = fs::metadata(&link).unwrap().permissions();
        perm.set_readonly(true);
        fs::set_permissions(&link, perm).unwrap();
        let o = s.undo_desktop(s.create_op(), mode);
        assert!(matches!(o, Outcome::Done), "{o}");
        assert!(!link.exists());

        // 捷徑的位置是 junction。
        let outside = s.t.root.join("Outside");
        fs::create_dir_all(&outside).unwrap();
        junction(&link, &outside);
        let o = s.undo_desktop(s.create_op(), mode);
        assert!(matches!(o, Outcome::Refused(_)), "{o}");
        assert!(link.exists() && outside.is_dir());
    }
}

#[test]
fn 還原移除桌面捷徑的每一種情況() {
    let s = Setup::new();
    let link = s.desktop().join("Foo.lnk");

    let o = s.undo_desktop(s.remove_op(), Mode::Rollback);
    assert!(matches!(o, Outcome::Skipped(Why::NotFound)), "{o}");
    assert!(!s.desktop().exists(), "不建立桌面資料夾");

    fs::create_dir_all(s.desktop()).unwrap();
    let o = s.undo_desktop(s.remove_op(), Mode::Uninstall);
    assert!(matches!(o, Outcome::Skipped(Why::NotFound)), "{o}");
    assert!(!link.exists());

    let o = s.undo_desktop(s.remove_op(), Mode::Rollback);
    assert!(matches!(o, Outcome::Done), "{o}");
    assert_eq!(
        crate::ops::shortcut::link_target(&link).unwrap(),
        s.dir.join("app.exe")
    );

    // 日誌已經寫入但是檔案還沒有移除：同名的項目不蓋掉。
    fs::write(&link, b"mine").unwrap();
    let o = s.undo_desktop(s.remove_op(), Mode::Rollback);
    assert!(matches!(o, Outcome::Skipped(Why::NotFound)), "{o}");
    assert_eq!(fs::read(&link).unwrap(), b"mine");

    // 沒有可以使用的桌面。
    let mut env = s.t.env.clone();
    env.desktop_dir = None;
    let roots = AllowedRoots::for_run(&env, &s.dir, APP).unwrap();
    for op in [s.create_op(), s.remove_op()] {
        let o = undo_one(&op, RUN_ID, Mode::Rollback, &roots);
        assert!(matches!(o, Outcome::Skipped(Why::NotFound)), "{o}");
    }
    assert_eq!(fs::read(&link).unwrap(), b"mine");
}

#[test]
fn 桌面是_junction_時拒絕還原_指過去的地方沒被動() {
    let s = Setup::new();
    let outside = s.t.root.join("Outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("Foo.lnk"), b"victim").unwrap();
    junction(&s.desktop(), &outside);

    for op in [s.create_op(), s.remove_op()] {
        let o = s.undo_desktop(op, Mode::Rollback);
        assert!(matches!(o, Outcome::Refused(_)), "{o}");
    }
    assert_eq!(fs::read(outside.join("Foo.lnk")).unwrap(), b"victim");
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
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
    let prev = registry::read_value(RegRoot::Hkcu, key, name).unwrap();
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
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.app_key()).unwrap());
    assert!(registry::key_exists(RegRoot::Hkcu, &s.t.env.uninstall_key_parent).unwrap());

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
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.app_key()).unwrap());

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
        registry::read_value(RegRoot::Hkcu, &key, "Path").unwrap(),
        Some(RegValue {
            kind: REG_EXPAND_SZ.0,
            data: old
        })
    );
    assert_eq!(
        registry::read_value(RegRoot::Hkcu, &key, "Fresh").unwrap(),
        None
    );
    assert_eq!(registry::read_value(RegRoot::Hkcu, &key, "").unwrap(), None);
    assert_eq!(
        registry::read_value(RegRoot::Hkcu, &key, "Keep")
            .unwrap()
            .unwrap()
            .data,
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
    assert!(registry::key_exists(RegRoot::Hkcu, &s.app_key()).unwrap());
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
    assert!(registry::key_exists(RegRoot::Hkcu, &s.t.reg_root).unwrap());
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
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.app_key()).unwrap());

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

    let o = delete_file(&s.dir.join(r"sub\a.txt"), None);
    assert!(
        matches!(&o, Outcome::Refused(r) if r.rule == Rule::PathChanged),
        "{o}"
    );
    assert!(outside.join("a.txt").exists());

    // junction 本身：不跟隨，看到的是重新導向點
    let o = delete_empty_dir(&s.dir.join("sub"));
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
        parents_created: 0,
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

// ---- 取代、移除檔案（053） ----

/// 這一段的第 `n` 個備份：`<安裝目錄>\.dew-<run>\<n>`。
fn backup_of(s: &Setup, w: &JournalWriter, n: u32) -> PathBuf {
    s.dir
        .join(crate::roots::backup_dir_name(w.run_id()))
        .join(n.to_string())
}

/// 先記，再把原檔搬到備份，再寫新的（ADR-0013 第 3 點的順序）。
fn replace(w: &mut JournalWriter, p: &Path, backup: &Path, data: &[u8]) {
    record_replace(w, p, backup, data);
    move_away(p, backup);
    fs::write(p, data).unwrap();
}

fn record_replace(w: &mut JournalWriter, p: &Path, backup: &Path, data: &[u8]) {
    w.record(&[Op::ReplaceFile {
        path: p.into(),
        backup: backup.into(),
        size: data.len() as u64,
        crc32: crc32fast::hash(data),
    }])
    .unwrap();
}

fn record_remove(w: &mut JournalWriter, p: &Path, backup: &Path) {
    w.record(&[Op::RemoveFile {
        path: p.into(),
        backup: backup.into(),
    }])
    .unwrap();
}

fn move_away(p: &Path, backup: &Path) {
    fs::create_dir_all(backup.parent().unwrap()).unwrap();
    fs::rename(p, backup).unwrap();
}

/// 第一段裝好 a.txt（內容 old），回傳第二段的 writer。
fn installed_then_upgrading(s: &Setup) -> JournalWriter {
    let mut w = s.begin();
    file(&mut w, &s.dir.join("a.txt"), b"old");
    w.commit().unwrap();
    s.begin()
}

fn pending(s: &Setup) -> Vec<Run> {
    s.runs().into_iter().filter(|r| !r.committed).collect()
}

fn only_outcome(r: &Report) -> &Outcome {
    assert_eq!(r.items.len(), 1, "{:#?}", outcomes(r));
    &r.items[0].outcome
}

#[test]
fn 回滾_取代_新檔刪掉_舊檔搬回來() {
    let s = Setup::new();
    let mut w = installed_then_upgrading(&s);
    let a = s.dir.join("a.txt");
    let b = backup_of(&s, &w, 1);
    replace(&mut w, &a, &b, b"new!");
    drop(w);

    let report = undo(&pending(&s), Mode::Rollback, &s.roots);
    assert!(matches!(only_outcome(&report), Outcome::Done));
    assert_eq!(fs::read(&a).unwrap(), b"old");
    assert!(!b.exists());
}

#[test]
fn 回滾_取代_備份還沒搬_原檔不動() {
    let s = Setup::new();
    let mut w = installed_then_upgrading(&s);
    let a = s.dir.join("a.txt");
    let b = backup_of(&s, &w, 1);
    record_replace(&mut w, &a, &b, b"new!");
    drop(w); // 記了就當掉，還沒搬

    let report = undo(&pending(&s), Mode::Rollback, &s.roots);
    assert!(matches!(
        only_outcome(&report),
        Outcome::Skipped(Why::NotFound)
    ));
    assert_eq!(fs::read(&a).unwrap(), b"old");
}

#[test]
fn 回滾_取代_搬走了但新檔還沒寫() {
    let s = Setup::new();
    let mut w = installed_then_upgrading(&s);
    let a = s.dir.join("a.txt");
    let b = backup_of(&s, &w, 1);
    record_replace(&mut w, &a, &b, b"new!");
    move_away(&a, &b);
    drop(w);

    let report = undo(&pending(&s), Mode::Rollback, &s.roots);
    assert!(matches!(only_outcome(&report), Outcome::Done));
    assert_eq!(fs::read(&a).unwrap(), b"old");
    assert!(!b.exists());
}

#[test]
fn 回滾_取代_原位置被換成資料夾_不動_舊檔留在備份() {
    let s = Setup::new();
    let mut w = installed_then_upgrading(&s);
    let a = s.dir.join("a.txt");
    let b = backup_of(&s, &w, 1);
    record_replace(&mut w, &a, &b, b"new!");
    move_away(&a, &b);
    fs::create_dir(&a).unwrap();
    fs::write(a.join("inside.txt"), b"x").unwrap();
    drop(w);

    let report = undo(&pending(&s), Mode::Rollback, &s.roots);
    assert!(matches!(only_outcome(&report), Outcome::Failed(_)));
    assert!(a.join("inside.txt").exists());
    assert_eq!(fs::read(&b).unwrap(), b"old");
}

#[test]
fn 回滾_移除_搬回來_還沒搬就不動() {
    let s = Setup::new();
    let mut w = s.begin();
    file(&mut w, &s.dir.join("a.txt"), b"a");
    file(&mut w, &s.dir.join("b.txt"), b"b");
    w.commit().unwrap();

    let mut w = s.begin();
    let (a, b) = (s.dir.join("a.txt"), s.dir.join("b.txt"));
    let (ba, bb) = (backup_of(&s, &w, 1), backup_of(&s, &w, 2));
    record_remove(&mut w, &a, &ba);
    move_away(&a, &ba);
    record_remove(&mut w, &b, &bb); // 記了還沒搬
    drop(w);

    let report = undo(&pending(&s), Mode::Rollback, &s.roots);
    let got = outcomes(&report);
    assert_eq!(
        got,
        ["remove_file 跳過：已經不在了", "remove_file 完成"],
        "{got:#?}"
    );
    assert_eq!(fs::read(&a).unwrap(), b"a");
    assert_eq!(fs::read(&b).unwrap(), b"b");
    assert!(!ba.exists());
}

#[test]
fn 回滾_移除_原位置已經有東西_不蓋() {
    let s = Setup::new();
    let mut w = installed_then_upgrading(&s);
    let a = s.dir.join("a.txt");
    let b = backup_of(&s, &w, 1);
    record_remove(&mut w, &a, &b);
    move_away(&a, &b);
    fs::write(&a, b"someone else").unwrap();
    drop(w);

    let report = undo(&pending(&s), Mode::Rollback, &s.roots);
    assert!(matches!(only_outcome(&report), Outcome::Failed(_)));
    assert_eq!(fs::read(&a).unwrap(), b"someone else");
    assert_eq!(fs::read(&b).unwrap(), b"old");
}

#[test]
fn 回滾_備份不在這一段的備份資料夾_拒絕_什麼都不動() {
    let s = Setup::new();
    let mut w = installed_then_upgrading(&s);
    let a = s.dir.join("a.txt");
    let b = s.dir.join("b.txt"); // 安裝目錄裡，但不是備份資料夾
    replace(&mut w, &a, &b, b"new!");
    drop(w);

    let report = undo(&pending(&s), Mode::Rollback, &s.roots);
    assert!(
        matches!(only_outcome(&report), Outcome::Refused(r) if r.rule == Rule::NotBackup),
        "{:#?}",
        outcomes(&report)
    );
    assert_eq!(fs::read(&a).unwrap(), b"new!");
    assert_eq!(fs::read(&b).unwrap(), b"old");
}

#[test]
fn 回滾_備份資料夾被換成_junction_拒絕_外面的東西還在() {
    let s = Setup::new();
    let mut w = installed_then_upgrading(&s);
    let a = s.dir.join("a.txt");
    let b = backup_of(&s, &w, 1);
    replace(&mut w, &a, &b, b"new!");
    drop(w);

    // 備份資料夾換成指向外面的 junction，外面剛好有同名檔案
    let outside = s.t.root.join("Outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("1"), b"outside").unwrap();
    fs::remove_file(&b).unwrap();
    fs::remove_dir(b.parent().unwrap()).unwrap();
    junction(b.parent().unwrap(), &outside);

    let report = undo(&pending(&s), Mode::Rollback, &s.roots);
    assert!(
        matches!(only_outcome(&report), Outcome::Refused(r) if r.rule == Rule::ReparsePoint),
        "{:#?}",
        outcomes(&report)
    );
    assert_eq!(fs::read(outside.join("1")).unwrap(), b"outside");
    assert_eq!(fs::read(&a).unwrap(), b"new!");

    // 檢查之後才被換掉：直接呼叫搬回那一步。實際開到的位置不對 → 拒絕，而且**新檔也還沒刪**。
    let o = move_back(&b, &a, true);
    assert!(
        matches!(&o, Outcome::Refused(r) if r.rule == Rule::PathChanged),
        "{o}"
    );
    assert_eq!(fs::read(outside.join("1")).unwrap(), b"outside");
    assert_eq!(fs::read(&a).unwrap(), b"new!");
}

#[test]
fn 搬回去的資料夾被換成_junction_不會搬到外面() {
    let s = Setup::new();
    let mut w = s.begin();
    mkdir(&mut w, &s.dir.join("sub"));
    file(&mut w, &s.dir.join(r"sub\a.txt"), b"old");
    w.commit().unwrap();
    let mut w = s.begin();
    let a = s.dir.join(r"sub\a.txt");
    let b = backup_of(&s, &w, 1);
    record_remove(&mut w, &a, &b);
    move_away(&a, &b);
    drop(w);

    let outside = s.t.root.join("Outside");
    fs::create_dir_all(&outside).unwrap();
    fs::remove_dir(s.dir.join("sub")).unwrap();
    junction(&s.dir.join("sub"), &outside);

    // 檢查之後才被換掉：直接呼叫搬回那一步
    let o = move_back(&b, &a, false);
    assert!(
        matches!(&o, Outcome::Refused(r) if r.rule == Rule::ReparsePoint),
        "{o}"
    );
    assert!(!outside.join("a.txt").exists());
    assert_eq!(fs::read(&b).unwrap(), b"old");

    // 走正常流程也一樣
    let report = undo(&pending(&s), Mode::Rollback, &s.roots);
    assert!(report.problems().count() == 1, "{:#?}", outcomes(&report));
    assert!(!outside.join("a.txt").exists());
    assert_eq!(fs::read(&b).unwrap(), b"old");
}

#[test]
fn 解除安裝_取代的檔案沒改過才刪_移除的不動() {
    let s = Setup::new();
    let mut w = s.begin();
    for n in ["a.txt", "b.txt", "c.txt"] {
        file(&mut w, &s.dir.join(n), b"v1");
    }
    w.commit().unwrap();

    let mut w = s.begin();
    let (a, b, c) = (
        s.dir.join("a.txt"),
        s.dir.join("b.txt"),
        s.dir.join("c.txt"),
    );
    let bk: Vec<PathBuf> = (1..=3).map(|n| backup_of(&s, &w, n)).collect();
    replace(&mut w, &a, &bk[0], b"v2");
    replace(&mut w, &b, &bk[1], b"v2");
    record_remove(&mut w, &c, &bk[2]);
    move_away(&c, &bk[2]);
    w.commit().unwrap();

    fs::write(&b, b"user edit").unwrap();
    fs::write(&c, b"user made a new c").unwrap();

    let report = undo(&s.runs(), Mode::Uninstall, &s.roots);
    assert!(report.is_clean(), "{:#?}", outcomes(&report));
    assert!(!a.exists());
    assert_eq!(fs::read(&b).unwrap(), b"user edit");
    assert_eq!(fs::read(&c).unwrap(), b"user made a new c");
    // 第二段：c 不動、b 改過留下、a 刪掉；第一段：c、b 跟 v1 不一樣留下、a 已經不在
    assert_eq!(
        outcomes(&report),
        [
            "remove_file 跳過：已經不在了",
            "replace_file 留下：內容被改過",
            "replace_file 完成",
            "create_file 留下：內容被改過",
            "create_file 留下：內容被改過",
            "create_file 跳過：已經不在了",
        ]
    );
}

#[test]
fn 兩段日誌_後面取代前面的檔案_解除安裝拆乾淨() {
    let s = Setup::new();
    let mut w = s.begin();
    mkdir(&mut w, &s.dir.join("bin"));
    file(&mut w, &s.dir.join(r"bin\app.exe"), b"app 1.0");
    w.commit().unwrap();
    let mut w = s.begin();
    let exe = s.dir.join(r"bin\app.exe");
    let b = backup_of(&s, &w, 1);
    replace(&mut w, &exe, &b, b"app 2.0");
    w.commit().unwrap();
    // 059 收尾會刪備份；這裡自己刪，模擬收完尾
    fs::remove_file(&b).unwrap();
    fs::remove_dir(b.parent().unwrap()).unwrap();

    let report = undo(&s.runs(), Mode::Uninstall, &s.roots);
    assert!(report.is_clean(), "{:#?}", outcomes(&report));
    assert_eq!(leftovers(&s), Vec::<PathBuf>::new());
}

#[test]
fn 兩段日誌_改過的檔案兩段都留() {
    let s = Setup::new();
    let mut w = s.begin();
    file(&mut w, &s.dir.join("app.exe"), b"app 1.0");
    w.commit().unwrap();
    let mut w = s.begin();
    let exe = s.dir.join("app.exe");
    let b = backup_of(&s, &w, 1);
    replace(&mut w, &exe, &b, b"app 2.0");
    w.commit().unwrap();
    fs::write(&exe, b"patched by user").unwrap();

    let report = undo(&s.runs(), Mode::Uninstall, &s.roots);
    assert_eq!(
        outcomes(&report),
        [
            "replace_file 留下：內容被改過",
            "create_file 留下：內容被改過"
        ]
    );
    assert_eq!(fs::read(&exe).unwrap(), b"patched by user");
}

#[test]
fn 目標資料夾開著的時候_它和上層都不能改名() {
    // rename_into 靠這一點：用完整路徑改名之前，路徑上每一層都換不掉。
    let s = Setup::new();
    let sub = s.dir.join("sub");
    fs::create_dir(&sub).unwrap();
    let pinned = open_pinned_dir(&sub).unwrap();
    assert!(fs::rename(&sub, s.dir.join("sub2")).is_err());
    assert!(fs::remove_dir(&sub).is_err());
    let moved = s.dir.with_file_name("Foo2");
    assert!(fs::rename(&s.dir, &moved).is_err());
    drop(pinned);
    fs::rename(&sub, s.dir.join("sub2")).unwrap();
}

// ---- PATH 項目（ADR-0017） ----

impl Setup {
    /// 測試機碼底下的 `Environment`。
    fn path_key(&self) -> String {
        assert!(self.t.env.path_key.starts_with(&self.t.reg_root));
        self.t.env.path_key.clone()
    }

    fn path_value(&self) -> Option<RegValue> {
        registry::read_value(RegRoot::Hkcu, &self.path_key(), "Path").unwrap()
    }

    fn set_path(&self, text: &str) {
        set_raw(&self.path_key(), "Path", REG_SZ.0, &sz(text));
    }
}

#[test]
fn path_加入的項目在兩種模式都移除() {
    for mode in [Mode::Rollback, Mode::Uninstall] {
        let s = Setup::new();
        let dir = s.dir.join("bin");
        s.set_path(&format!(r"C:\t\A;{}", dir.display()));
        let mut w = s.begin();
        w.record(&[Op::AddPathEntry {
            dir,
            created_value: false,
        }])
        .unwrap();
        w.commit().unwrap();

        let r = undo(&s.runs(), mode, &s.roots);
        assert!(matches!(r.items[0].outcome, Outcome::Done), "{mode:?}");
        assert_eq!(s.path_value().unwrap().data, sz(r"C:\t\A"), "{mode:?}");
    }
}

#[test]
fn path_移除的項目只有回滾時放回() {
    for mode in [Mode::Rollback, Mode::Uninstall] {
        let s = Setup::new();
        let dir = s.dir.join("bin");
        s.set_path(r"C:\t\A;C:\t\B");
        let mut w = s.begin();
        w.record(&[Op::RemovePathEntry {
            dir: dir.clone(),
            index: 1,
        }])
        .unwrap();
        w.commit().unwrap();

        let r = undo(&s.runs(), mode, &s.roots);
        let expect = match mode {
            Mode::Rollback => {
                assert!(matches!(r.items[0].outcome, Outcome::Done));
                format!(r"C:\t\A;{};C:\t\B", dir.display())
            }
            Mode::Uninstall => {
                assert!(matches!(
                    r.items[0].outcome,
                    Outcome::Skipped(Why::NotFound)
                ));
                r"C:\t\A;C:\t\B".to_string()
            }
        };
        assert_eq!(s.path_value().unwrap().data, sz(&expect), "{mode:?}");
    }
}

#[test]
fn path_項目在安裝目錄以外時拒絕而且不修改() {
    for mode in [Mode::Rollback, Mode::Uninstall] {
        let s = Setup::new();
        let outside = s.t.env.programs_dir.join("Other");
        let original = format!(r"C:\t\A;{}", outside.display());
        s.set_path(&original);
        let mut w = s.begin();
        // 直接寫日誌，模擬日誌被改過的情況。
        w.record(&[
            Op::AddPathEntry {
                dir: outside.clone(),
                created_value: true,
            },
            Op::RemovePathEntry {
                dir: s.t.env.programs_dir.join("Another"),
                index: 0,
            },
        ])
        .unwrap();
        w.commit().unwrap();

        let r = undo(&s.runs(), mode, &s.roots);
        for item in &r.items {
            assert!(matches!(item.outcome, Outcome::Refused(_)), "{mode:?}");
        }
        assert_eq!(s.path_value().unwrap().data, sz(&original), "{mode:?}");
    }
}

#[test]
fn path_經過兩段安裝_解除安裝後值被刪除() {
    let s = Setup::new();
    let old = s.dir.join("old");
    let new = s.dir.join("new");
    // 目前的狀態：第一段建立值並加入 old，第二段移除 old 再加入 new。
    s.set_path(&new.display().to_string());
    let mut w = s.begin();
    w.record(&[Op::AddPathEntry {
        dir: old.clone(),
        created_value: true,
    }])
    .unwrap();
    w.commit().unwrap();
    let mut w = s.begin();
    w.record(&[
        Op::RemovePathEntry { dir: old, index: 0 },
        Op::AddPathEntry {
            dir: new,
            created_value: false,
        },
    ])
    .unwrap();
    w.commit().unwrap();

    let r = undo(&s.runs(), Mode::Uninstall, &s.roots);
    assert!(r.is_clean(), "{:?}", outcomes(&r));
    assert_eq!(s.path_value(), None);
}

// ---- 移除 Dew 建立的上層資料夾（任務單 159） ----

/// 整台電腦範圍、安裝資料夾由 Dew 建立的開始紀錄。
fn parents_begin(app: &Path, parents_created: u32) -> RunBegin {
    RunBegin {
        scope: RunScope::Machine,
        app_id: APP.into(),
        app_version: "1".into(),
        install_dir: app.to_path_buf(),
        install_dir_created: true,
        parents_created,
    }
}

/// `<暫存根目錄>\P1\P2`，安裝資料夾 `P2\App` 已經移除。
fn two_parents(s: &Setup) -> (PathBuf, PathBuf, AllowedRoots) {
    let p1 = s.t.root.join("P1");
    let p2 = p1.join("P2");
    fs::create_dir_all(&p2).unwrap();
    let roots = AllowedRoots::for_run(&s.t.env, &p2.join("App"), APP).unwrap();
    (p1, p2, roots)
}

#[test]
fn 兩層空的上層資料夾都刪除() {
    let s = Setup::new();
    let (p1, p2, roots) = two_parents(&s);
    let begin = parents_begin(&p2.join("App"), 2);
    assert!(remove_parents_if_ours(&begin, &roots).is_empty());
    assert!(!p1.exists());
    assert!(s.t.root.is_dir());
}

#[test]
fn 上層資料夾含有檔案就停止() {
    let s = Setup::new();
    let (p1, p2, roots) = two_parents(&s);
    let file = p2.join("other.txt");
    fs::write(&file, b"keep").unwrap();
    let begin = parents_begin(&p2.join("App"), 2);
    assert!(remove_parents_if_ours(&begin, &roots).is_empty());
    assert!(p1.is_dir());
    assert_eq!(fs::read(file).unwrap(), b"keep");
}

#[test]
fn 層數很大也只刪除空的資料夾() {
    let s = Setup::new();
    let (p1, p2, roots) = two_parents(&s);
    // 讓移除停在暫存根目錄。
    let file = s.t.root.join("keep.txt");
    fs::write(&file, b"keep").unwrap();
    let begin = parents_begin(&p2.join("App"), u32::MAX);
    assert!(remove_parents_if_ours(&begin, &roots).is_empty());
    assert!(!p1.exists());
    assert_eq!(fs::read(file).unwrap(), b"keep");
}

#[test]
fn 目前使用者範圍或安裝資料夾不是這次建的_不刪上層() {
    let s = Setup::new();
    let (_, p2, roots) = two_parents(&s);
    let user = RunBegin {
        scope: RunScope::User,
        ..parents_begin(&p2.join("App"), 2)
    };
    let existing = RunBegin {
        install_dir_created: false,
        ..parents_begin(&p2.join("App"), 2)
    };
    for begin in [user, existing] {
        assert!(remove_parents_if_ours(&begin, &roots).is_empty());
        assert!(p2.is_dir());
    }
}

#[test]
fn 上層是_junction_就停止_目標沒有改變() {
    // junction 是直接的上層；junction 在更上面一層。
    for nested in [false, true] {
        let s = Setup::new();
        let target = s.t.root.join("Target");
        fs::create_dir_all(target.join("P2")).unwrap();
        let link = s.t.root.join("Link");
        junction(&link, &target);
        let parent = if nested {
            link.join("P2")
        } else {
            link.clone()
        };
        let app = parent.join("App");
        let roots = AllowedRoots::for_run(&s.t.env, &app, APP).unwrap();
        let left = remove_parents_if_ours(&parents_begin(&app, 2), &roots);
        assert_eq!(left, [parent]);
        assert!(link.exists());
        assert!(target.join("P2").is_dir());
    }
}

// ---- 檔案關聯（ADR-0022） ----

#[test]
fn 檔案關聯的副檔名不正確時_還原之前就拒絕() {
    let s = Setup::new();
    // `.exe` 的機碼放一個別人的內容，確認沒有被修改。
    let classes = s.t.env.classes_key.clone();
    assert!(classes.starts_with(&s.t.reg_root));
    let list = format!(r"{classes}\.exe\OpenWithProgids");
    let prog_id = s.roots.prog_id("exe");
    registry::create_key(RegRoot::Hkcu, &list).unwrap();
    set_raw(&list, &prog_id, REG_SZ.0, &sz("x"));
    let before = registry::read_value(RegRoot::Hkcu, &list, &prog_id).unwrap();

    for ext in ["exe", r"a\b"] {
        for mode in [Mode::Rollback, Mode::Uninstall] {
            let run = Run {
                id: RUN_ID.into(),
                begin: RunBegin {
                    scope: RunScope::User,
                    app_id: APP.into(),
                    app_version: "1.0".into(),
                    install_dir: s.dir.clone(),
                    install_dir_created: true,
                    parents_created: 0,
                },
                ops: vec![
                    Op::AddFileType {
                        ext: ext.into(),
                        name: "n".into(),
                        exe: s.dir.join("a.exe"),
                        created_ext: true,
                        created_list: true,
                    },
                    Op::AddSupportedType {
                        ext: ext.into(),
                        exe: s.dir.join("a.exe"),
                    },
                ],
                committed: true,
                aborted: false,
            };
            let report = undo(&[run], mode, &s.roots);
            for item in &report.items {
                assert!(matches!(item.outcome, Outcome::Refused(_)), "{item:?}");
            }
        }
    }
    assert_eq!(
        registry::read_value(RegRoot::Hkcu, &list, &prog_id).unwrap(),
        before
    );
}

#[test]
fn 移除類的檔案關聯項目_解除安裝時跳過() {
    let s = Setup::new();
    let exe = s.dir.join("a.exe");
    let mut w = s.begin();
    w.record(&[
        Op::RemoveFileType {
            ext: "foo".into(),
            name: "n".into(),
            exe: exe.clone(),
            listed: true,
        },
        Op::RemoveAppCommand { exe: exe.clone() },
        Op::RemoveSupportedType {
            ext: "foo".into(),
            exe,
        },
    ])
    .unwrap();
    w.commit().unwrap();
    let report = undo(&s.runs(), Mode::Uninstall, &s.roots);
    assert_eq!(report.items.len(), 3);
    for item in &report.items {
        assert!(
            matches!(item.outcome, Outcome::Skipped(Why::NotFound)),
            "{item:?}"
        );
    }
    let classes = &s.t.env.classes_key;
    assert!(!registry::key_exists(RegRoot::Hkcu, classes).unwrap());
}
