//! 全部在 TestEnv 的暫存資料夾和測試機碼底下，不讀寫真正的 `Software\Classes` 和 `FileExts`。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{KEY_READ, REG_BINARY, RegEnumKeyExW, RegQueryValueExW};

use super::*;
use crate::env::testing::TestEnv;
use crate::journal::{self, JournalWriter, Run, RunBegin, RunScope};
use crate::undo::{Mode, Report, undo};

const APP: &str = "com.example.one";
const APP2: &str = "com.example.two";

/// 一個 App：安裝資料夾、主程式、允許的根和日誌。
struct App {
    id: &'static str,
    dir: PathBuf,
    exe: PathBuf,
    journal: PathBuf,
    roots: AllowedRoots,
}

struct Setup {
    t: TestEnv,
    one: App,
}

fn app(t: &TestEnv, id: &'static str, folder: &str, exe: &str) -> App {
    let dir = t.env.programs_dir.join(folder);
    fs::create_dir_all(&dir).unwrap();
    App {
        id,
        exe: dir.join(exe),
        journal: dir.join(journal::FILE_NAME),
        roots: AllowedRoots::for_run(&t.env, &dir, id).unwrap(),
        dir,
    }
}

impl Setup {
    fn new() -> Setup {
        let t = TestEnv::new();
        // 正式環境一定有 Classes 機碼，日誌也不記錄它。
        registry::create_key(RegRoot::Hkcu, &t.env.classes_key).unwrap();
        // `Applications` 由各個 App 共用，還原時不刪除它，所以比較之前也先建立。
        let applications = format!(r"{}\Applications", t.env.classes_key);
        registry::create_key(RegRoot::Hkcu, &applications).unwrap();
        let one = app(&t, APP, "One", "One.exe");
        Setup { t, one }
    }

    /// 測試機碼底下的路徑。
    fn key(&self, sub: &str) -> String {
        let key = format!(r"{}\{sub}", self.t.env.classes_key);
        assert!(key.starts_with(&self.t.reg_root));
        key
    }

    fn set(&self, sub: &str, name: &str, text: &str) {
        write_text(RegRoot::Hkcu, &self.key(sub), name, text).unwrap();
    }

    fn get(&self, sub: &str, name: &str) -> Option<RegValue> {
        registry::read_value(RegRoot::Hkcu, &self.key(sub), name).unwrap()
    }

    fn text(&self, sub: &str, name: &str) -> Option<String> {
        self.get(sub, name)
            .map(|v| String::from_utf16(&units(&v).unwrap()).unwrap())
    }

    fn exists(&self, sub: &str) -> bool {
        registry::key_exists(RegRoot::Hkcu, &self.key(sub)).unwrap()
    }

    fn delete(&self, sub: &str, name: &str) {
        assert!(registry::delete_value(RegRoot::Hkcu, &self.key(sub), name).unwrap());
    }

    fn snapshot(&self) -> Snapshot {
        snapshot(&self.t.env.classes_key)
    }

    fn handler(&self, ext: &str) -> Handler {
        handler(&self.t.env, &self.one.roots, ext).unwrap()
    }
}

/// 機碼（相對路徑）對應到它的值：名稱、類型、資料。
type Snapshot = BTreeMap<String, Vec<(String, u32, Vec<u8>)>>;

fn snapshot(base: &str) -> Snapshot {
    fn walk(base: &str, sub: &str, out: &mut Snapshot) {
        let full = format!("{base}{sub}");
        let k = registry::open(RegRoot::Hkcu, &full, KEY_READ)
            .unwrap()
            .expect("機碼要存在");
        let mut values = Vec::new();
        for name in value_names(RegRoot::Hkcu, &full).unwrap() {
            let wide = HSTRING::from(name.as_str());
            let mut kind = REG_BINARY;
            let mut data = vec![0u8; 4096];
            let mut len = data.len() as u32;
            // SAFETY: k 是開著的機碼；data 有 len bytes。
            let err = unsafe {
                RegQueryValueExW(
                    k.raw(),
                    &wide,
                    None,
                    Some(&mut kind),
                    Some(data.as_mut_ptr()),
                    Some(&mut len),
                )
            };
            assert_eq!(err, ERROR_SUCCESS);
            data.truncate(len as usize);
            values.push((name, kind.0, data));
        }
        values.sort();
        out.insert(sub.to_string(), values);
        for index in 0.. {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            // SAFETY: k 是開著的機碼；buf 有 len 個 u16。
            let err = unsafe {
                RegEnumKeyExW(
                    k.raw(),
                    index,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if err == ERROR_NO_MORE_ITEMS {
                break;
            }
            assert_eq!(err, ERROR_SUCCESS);
            let child = String::from_utf16(&buf[..len as usize]).unwrap();
            walk(base, &format!(r"{sub}\{child}"), out);
        }
    }
    let mut out = Snapshot::new();
    walk(base, "", &mut out);
    out
}

/// 開一段安裝，執行 `f`，再完成這一段。
fn run(app: &App, f: impl FnOnce(&mut Recorder, &AllowedRoots)) {
    let mut w = JournalWriter::begin(
        &app.journal,
        RunBegin {
            scope: RunScope::User,
            app_id: app.id.into(),
            app_version: "1.0".into(),
            install_dir: app.dir.clone(),
            install_dir_created: true,
            parents_created: 0,
        },
    )
    .unwrap();
    f(&mut Recorder::new(&mut w, &app.roots), &app.roots);
    w.commit().unwrap();
}

fn runs(app: &App) -> Vec<Run> {
    journal::read(&app.journal).unwrap()
}

fn undo_runs(app: &App, runs: &[Run], mode: Mode) -> Report {
    let report = undo(runs, mode, &app.roots);
    assert!(report.is_clean(), "{:?}", report.items);
    report
}

fn uninstall(app: &App) -> Report {
    undo_runs(app, &runs(app), Mode::Uninstall)
}

fn rollback_last(app: &App) -> Report {
    let all = runs(app);
    undo_runs(app, &all[all.len() - 1..], Mode::Rollback)
}

fn done(r: Result<Changed, RecordError>) {
    let r = r.unwrap();
    assert!(matches!(r, Changed::Done), "{r:?}");
}

fn not_there(r: Result<Changed, RecordError>) {
    let r = r.unwrap();
    assert!(matches!(r, Changed::NotThere), "{r:?}");
}

fn add(app: &App, ext: &str, name: &str) {
    run(app, |rec, roots| {
        done(add_type(rec, roots, ext, name, &app.exe));
    });
}

fn prog(ext: &str) -> String {
    format!("Dew.{APP}.{ext}")
}

fn command(exe: &Path) -> String {
    format!("\"{}\" \"%1\"", exe.display())
}

fn ops_count(app: &App) -> usize {
    runs(app).iter().map(|r| r.ops.len()).sum()
}

// ---- handler ----

#[test]
fn handler_完全沒有和只有自己的項目() {
    let s = Setup::new();
    assert_eq!(s.handler("foo"), Handler::None);
    add(&s.one, "foo", "Foo 檔案");
    assert_eq!(s.handler("foo"), Handler::None);
    // 大小寫不同的自己的名稱。
    let upper = prog("foo").to_uppercase();
    s.set(".foo", "", &upper);
    s.set(r".foo\OpenWithProgids", &upper, "");
    assert_eq!(s.handler("foo"), Handler::None);
}

#[test]
fn handler_使用者選擇過() {
    let s = Setup::new();
    let key = format!(r"{}\.foo\UserChoice", s.t.env.user_choice_key);
    assert!(key.starts_with(&s.t.reg_root));
    registry::create_key(RegRoot::Hkcu, &key).unwrap();
    assert_eq!(s.handler("foo"), Handler::Other);
    assert_eq!(s.handler("bar"), Handler::None);
}

#[test]
fn handler_預設值() {
    let s = Setup::new();
    // 預設值指向不存在的 ProgID。
    s.set(".foo", "", "Other.Type");
    assert_eq!(s.handler("foo"), Handler::None);
    s.set("Other.Type", "", "x");
    assert_eq!(s.handler("foo"), Handler::Other);
    s.set(".foo", "", "  ");
    assert_eq!(s.handler("foo"), Handler::None);
}

#[test]
fn handler_另一個位置的預設值() {
    let s = Setup::new();
    let machine = &s.t.env_all_users.classes_key;
    assert!(machine.starts_with(&s.t.reg_root));
    write_text(RegRoot::Hkcu, &format!(r"{machine}\.foo"), "", "Other.Type").unwrap();
    assert_eq!(s.handler("foo"), Handler::None);
    // 名稱的機碼可以在任何一個位置。
    s.set("Other.Type", "", "x");
    assert_eq!(s.handler("foo"), Handler::Other);
}

#[test]
fn handler_清單的項目() {
    let s = Setup::new();
    // 過期的項目和名稱空白的值。
    s.set(r".foo\OpenWithProgids", "Gone.Type", "");
    s.set(r".foo\OpenWithProgids", "", "");
    assert_eq!(s.handler("foo"), Handler::None);
    s.set("Other.Type", "", "x");
    s.set(r".foo\OpenWithProgids", "Other.Type", "");
    assert_eq!(s.handler("foo"), Handler::Other);
}

#[test]
fn handler_名稱含有反斜線() {
    let s = Setup::new();
    s.set(r"Other\Type", "", "x");
    s.set(".foo", "", r"Other\Type");
    s.set(r".foo\OpenWithProgids", r"Other\Type", "");
    assert_eq!(s.handler("foo"), Handler::None);
}

#[test]
fn handler_拒絕不正確的副檔名() {
    let s = Setup::new();
    for ext in ["exe", r"a\b", "", ".foo", "FOO"] {
        assert!(handler(&s.t.env, &s.one.roots, ext).is_err(), "{ext}");
    }
}

/// 在使用者選擇的機碼底下建立 `sub`。`prog_id` 是 `None` 時不寫 `ProgId` 值。
fn choose(s: &Setup, sub: &str, prog_id: Option<&str>) {
    let key = format!(r"{}\.foo\{sub}", s.t.env.user_choice_key);
    assert!(key.starts_with(&s.t.reg_root));
    registry::create_key(RegRoot::Hkcu, &key).unwrap();
    if let Some(id) = prog_id {
        write_text(RegRoot::Hkcu, &key, "ProgId", id).unwrap();
    }
}

const LATEST: &str = r"UserChoiceLatest\ProgId";
const PREVIOUS: &str = "UserChoice";

#[test]
fn handler_只有其中一種使用者選擇() {
    for sub in [LATEST, PREVIOUS] {
        let s = Setup::new();
        choose(&s, sub, Some("Other.Type"));
        assert_eq!(s.handler("foo"), Handler::Other, "{sub}");
    }
}

#[test]
fn handler_兩種選擇不同時以_latest_為準() {
    let s = Setup::new();
    choose(&s, LATEST, Some(&prog("foo")));
    choose(&s, PREVIOUS, Some("Other.Type"));
    assert_eq!(s.handler("foo"), Handler::None);

    let s = Setup::new();
    choose(&s, LATEST, Some("Other.Type"));
    choose(&s, PREVIOUS, Some(&prog("foo")));
    assert_eq!(s.handler("foo"), Handler::Other);
}

#[test]
fn handler_選擇是自己() {
    for sub in [LATEST, PREVIOUS] {
        for own in [prog("foo"), prog("foo").to_uppercase()] {
            let s = Setup::new();
            s.set("Other.Type", "", "x");
            s.set(r".foo\OpenWithProgids", "Other.Type", "");
            choose(&s, sub, Some(&own));
            assert_eq!(s.handler("foo"), Handler::None, "{sub} {own}");
        }
    }
}

#[test]
fn handler_選擇的機碼沒有_prog_id() {
    for sub in ["UserChoiceLatest", LATEST, PREVIOUS] {
        for value in [None, Some("")] {
            let s = Setup::new();
            choose(&s, sub, value);
            assert_eq!(s.handler("foo"), Handler::Other, "{sub} {value:?}");
        }
    }
}

// ---- add_type ----

#[test]
fn add_type_的內容和類型() {
    let s = Setup::new();
    add(&s.one, "foo", "Foo 檔案");
    let p = prog("foo");
    assert_eq!(s.text(&p, "").as_deref(), Some("Foo 檔案"));
    assert_eq!(
        s.text(&format!(r"{p}\DefaultIcon"), ""),
        Some(format!("\"{}\",0", s.one.exe.display()))
    );
    let cmd = format!(r"{p}\shell\open\command");
    assert_eq!(s.text(&cmd, ""), Some(command(&s.one.exe)));
    for key in [p.clone(), format!(r"{p}\DefaultIcon"), cmd] {
        assert_eq!(s.get(&key, "").unwrap().kind, REG_SZ.0);
    }
    let listed = s.get(r".foo\OpenWithProgids", &p).unwrap();
    assert_eq!((listed.kind, listed.data.len()), (REG_NONE.0, 0));
    assert_eq!(s.get(".foo", ""), None);
    assert!(matches!(
        &runs(&s.one)[0].ops[..],
        [Op::AddFileType {
            created_ext: true,
            created_list: true,
            ..
        }]
    ));
}

#[test]
fn add_type_不改變其他內容_還原之後完全相同() {
    let s = Setup::new();
    s.set(".foo", "", "Other.Type");
    s.set(".foo", "Content Type", "text/plain");
    s.set(r".foo\OpenWithProgids", "Other.Type", "");
    s.set("Other.Type", "", "x");
    let before = s.snapshot();
    add(&s.one, "foo", "Foo");
    let after = s.snapshot();
    for (key, values) in &before {
        for v in values {
            assert!(after[key].contains(v), "{key} {v:?}");
        }
    }
    uninstall(&s.one);
    assert_eq!(s.snapshot(), before);
}

#[test]
fn add_type_之後還原_和之前相同() {
    // 原本沒有 .ext；原本有空白的 .ext；原本有空白的清單。
    for existing in [None, Some(".foo"), Some(r".foo\OpenWithProgids")] {
        for mode in [Mode::Rollback, Mode::Uninstall] {
            let s = Setup::new();
            if let Some(sub) = existing {
                registry::create_key(RegRoot::Hkcu, &s.key(sub)).unwrap();
            }
            let before = s.snapshot();
            add(&s.one, "foo", "Foo");
            undo_runs(&s.one, &runs(&s.one), mode);
            assert_eq!(s.snapshot(), before, "{existing:?} {mode:?}");
        }
    }
}

#[test]
fn 其他_app_之後加入的內容保留() {
    let s = Setup::new();
    add(&s.one, "foo", "Foo");
    s.set(".foo", "", "Other.Type");
    s.set(r".foo\OpenWithProgids", "Other.Type", "");
    uninstall(&s.one);
    assert_eq!(s.text(".foo", "").as_deref(), Some("Other.Type"));
    assert!(s.get(r".foo\OpenWithProgids", "Other.Type").is_some());
    assert!(s.get(r".foo\OpenWithProgids", &prog("foo")).is_none());
    assert!(!s.exists(&prog("foo")));
}

#[test]
fn 使用者改過的_prog_id_保留() {
    let s = Setup::new();
    add(&s.one, "foo", "Foo");
    let p = prog("foo");
    let cmd = format!(r"{p}\shell\open\command");
    s.set(&cmd, "", "other.exe \"%1\"");
    s.set(&p, "FriendlyTypeName", "自訂");
    s.set(&format!(r"{p}\shell\edit"), "", "編輯");
    let report = uninstall(&s.one);
    assert!(matches!(report.items[0].outcome, Outcome::Kept(_)));
    assert_eq!(s.text(&cmd, "").as_deref(), Some("other.exe \"%1\""));
    assert_eq!(s.text(&p, "FriendlyTypeName").as_deref(), Some("自訂"));
    assert_eq!(
        s.text(&format!(r"{p}\shell\edit"), "").as_deref(),
        Some("編輯")
    );
    // 沒有改過的部分仍然移除。
    assert_eq!(s.get(&p, ""), None);
    assert!(!s.exists(&format!(r"{p}\DefaultIcon")));
    assert!(!s.exists(".foo"));
}

#[test]
fn add_type_只寫了日誌或一部分時_回滾清除乾淨() {
    // 寫到第幾步中斷。
    for steps in 0..4 {
        let s = Setup::new();
        let before = s.snapshot();
        let p = prog("foo");
        run(&s.one, |rec, _| {
            rec.record(&[Op::AddFileType {
                ext: "foo".into(),
                name: "Foo".into(),
                exe: s.one.exe.clone(),
                created_ext: true,
                created_list: true,
            }])
            .unwrap();
        });
        let defaults = prog_defaults(
            &s.key(&p),
            "Foo",
            exe_text(&s.one.exe).expect("測試路徑要正確"),
        );
        for (key, content) in defaults.iter().take(steps) {
            write_text(RegRoot::Hkcu, key, "", content).unwrap();
        }
        if steps == 3 {
            registry::create_key(RegRoot::Hkcu, &s.key(r".foo\OpenWithProgids")).unwrap();
        }
        let report = rollback_last(&s.one);
        assert_eq!(s.snapshot(), before, "{steps}");
        if steps == 0 {
            assert!(matches!(
                report.items[0].outcome,
                Outcome::Skipped(Why::NotFound)
            ));
        }
    }
}

#[test]
fn add_type_內容相同時不寫日誌() {
    let s = Setup::new();
    add(&s.one, "foo", "Foo");
    let installed = s.snapshot();
    run(&s.one, |rec, roots| {
        not_there(add_type(rec, roots, "foo", "Foo", &s.one.exe));
    });
    assert!(runs(&s.one)[1].ops.is_empty());
    rollback_last(&s.one);
    assert_eq!(s.snapshot(), installed);
}

#[test]
fn add_type_拒絕不正確的內容() {
    let s = Setup::new();
    let before = s.snapshot();
    let bad_exe = [
        s.one.dir.join("100%.exe"),
        s.one.dir.join("a\"b.exe"),
        s.one.dir.join("a.dll"),
        PathBuf::from("a.exe"),
    ];
    run(&s.one, |rec, roots| {
        let failed = |r: Result<Changed, RecordError>| {
            assert!(matches!(r.unwrap(), Changed::Failed(_)));
        };
        for ext in ["exe", r"a\b", ".foo"] {
            failed(add_type(rec, roots, ext, "Foo", &s.one.exe));
        }
        for name in ["", "  ", "a\nb"] {
            failed(add_type(rec, roots, "foo", name, &s.one.exe));
        }
        for exe in &bad_exe {
            failed(add_type(rec, roots, "foo", "Foo", exe));
            failed(add_command(rec, &s.t.env, roots, exe));
        }
        // 安裝資料夾以外的主程式在寫日誌時被擋下。
        let outside = s.t.env.programs_dir.join("Elsewhere").join("a.exe");
        assert!(matches!(
            add_type(rec, roots, "foo", "Foo", &outside),
            Err(RecordError::Refused(_))
        ));
    });
    assert_eq!(ops_count(&s.one), 0);
    assert_eq!(s.snapshot(), before);
}

// ---- remove_type ----

fn remove_record(s: &Setup, listed: bool) {
    run(&s.one, |rec, _| {
        rec.record(&[Op::RemoveFileType {
            ext: "foo".into(),
            name: "Foo".into(),
            exe: s.one.exe.clone(),
            listed,
        }])
        .unwrap();
    });
}

#[test]
fn remove_type_回滾之後恢復原狀_解除安裝不重新登錄() {
    let s = Setup::new();
    let empty = s.snapshot();
    add(&s.one, "foo", "Foo");
    let installed = s.snapshot();
    run(&s.one, |rec, roots| {
        done(remove_type(rec, roots, "foo", "Foo", &s.one.exe));
    });
    assert!(!s.exists(&prog("foo")));
    assert!(s.get(r".foo\OpenWithProgids", &prog("foo")).is_none());
    assert!(s.exists(r".foo\OpenWithProgids"));
    rollback_last(&s.one);
    assert_eq!(s.snapshot(), installed);

    run(&s.one, |rec, roots| {
        done(remove_type(rec, roots, "foo", "Foo", &s.one.exe));
    });
    uninstall(&s.one);
    assert_eq!(s.snapshot(), empty);
}

#[test]
fn remove_type_沒有東西時不寫日誌() {
    let s = Setup::new();
    run(&s.one, |rec, roots| {
        not_there(remove_type(rec, roots, "foo", "Foo", &s.one.exe));
    });
    assert_eq!(ops_count(&s.one), 0);
}

#[test]
fn remove_type_沒有列在清單時_回滾不加入() {
    let s = Setup::new();
    add(&s.one, "foo", "Foo");
    s.delete(r".foo\OpenWithProgids", &prog("foo"));
    let before = s.snapshot();
    run(&s.one, |rec, roots| {
        done(remove_type(rec, roots, "foo", "Foo", &s.one.exe));
    });
    assert!(matches!(
        runs(&s.one)[1].ops[..],
        [Op::RemoveFileType { listed: false, .. }]
    ));
    rollback_last(&s.one);
    assert_eq!(s.snapshot(), before);
}

#[test]
fn remove_type_中斷之後回滾恢復原狀() {
    // 0：只刪除清單的值。1 到 3：再刪除一部分的 ProgID。
    for steps in 0..4 {
        let s = Setup::new();
        add(&s.one, "foo", "Foo");
        let installed = s.snapshot();
        let p = prog("foo");
        remove_record(&s, true);
        s.delete(r".foo\OpenWithProgids", &p);
        let keys = [
            s.key(&format!(r"{p}\shell\open\command")),
            s.key(&format!(r"{p}\DefaultIcon")),
            s.key(&p),
        ];
        for key in keys.iter().take(steps) {
            registry::delete_value(RegRoot::Hkcu, key, "").unwrap();
            registry::delete_key_if_empty(RegRoot::Hkcu, key).unwrap();
        }
        rollback_last(&s.one);
        assert_eq!(s.snapshot(), installed, "{steps}");
    }
}

#[test]
fn remove_type_回滾保留使用者改過的命令() {
    let s = Setup::new();
    add(&s.one, "foo", "Foo");
    let cmd = format!(r"{}\shell\open\command", prog("foo"));
    s.set(&cmd, "", "other.exe \"%1\"");
    let changed = s.snapshot();
    run(&s.one, |rec, roots| {
        done(remove_type(rec, roots, "foo", "Foo", &s.one.exe));
    });
    assert_eq!(s.text(&cmd, "").as_deref(), Some("other.exe \"%1\""));
    rollback_last(&s.one);
    assert_eq!(s.snapshot(), changed);
}

#[test]
fn 升級改名之後回滾_兩段解除安裝() {
    let s = Setup::new();
    let empty = s.snapshot();
    add(&s.one, "foo", "舊名稱");
    let first = s.snapshot();
    let upgrade = || {
        run(&s.one, |rec, roots| {
            done(remove_type(rec, roots, "foo", "舊名稱", &s.one.exe));
            done(add_type(rec, roots, "foo", "新名稱", &s.one.exe));
        });
    };
    upgrade();
    assert_eq!(s.text(&prog("foo"), "").as_deref(), Some("新名稱"));
    assert!(matches!(
        runs(&s.one)[1].ops[1],
        Op::AddFileType {
            created_ext: false,
            created_list: false,
            ..
        }
    ));
    rollback_last(&s.one);
    assert_eq!(s.snapshot(), first);

    // 回滾過的段不在這裡重做，另外建立一次安裝再升級。
    let s = Setup::new();
    add(&s.one, "foo", "舊名稱");
    run(&s.one, |rec, roots| {
        done(remove_type(rec, roots, "foo", "舊名稱", &s.one.exe));
        done(add_type(rec, roots, "foo", "新名稱", &s.one.exe));
    });
    uninstall(&s.one);
    assert_eq!(s.snapshot(), empty);
}

#[test]
fn 升級移除副檔名之後解除安裝_空的機碼由原本的項目處理() {
    let s = Setup::new();
    let empty = s.snapshot();
    add(&s.one, "foo", "Foo");
    run(&s.one, |rec, roots| {
        done(remove_type(rec, roots, "foo", "Foo", &s.one.exe));
    });
    uninstall(&s.one);
    assert_eq!(s.snapshot(), empty);
}

// ---- 兩個 App 使用相同的副檔名 ----

#[test]
fn 兩個_app_相同的副檔名_兩種解除安裝順序() {
    for first_leaves_first in [true, false] {
        let s = Setup::new();
        let empty = s.snapshot();
        let two = app(&s.t, APP2, "Two", "Two.exe");
        add(&s.one, "foo", "One");
        add(&two, "foo", "Two");
        if first_leaves_first {
            uninstall(&s.one);
            assert!(s.exists(&format!("Dew.{APP2}.foo")));
            uninstall(&two);
            // 第一個 App 建立了 .foo，但是移除時裡面還有第二個 App 的值，所以留到最後。
            // 第二個 App 沒有建立它，因此留下空的機碼。這是可以接受的結果。
            let mut expected = empty.clone();
            expected.insert(r"\.foo".into(), Vec::new());
            expected.insert(r"\.foo\OpenWithProgids".into(), Vec::new());
            assert_eq!(s.snapshot(), expected);
        } else {
            uninstall(&two);
            assert!(s.exists(&prog("foo")));
            uninstall(&s.one);
            assert_eq!(s.snapshot(), empty);
        }
    }
}

// ---- add_command、add_supported ----

fn app_sub(app: &App) -> String {
    format!(
        r"Applications\{}",
        app.exe.file_name().unwrap().to_str().unwrap()
    )
}

fn command_sub(app: &App) -> String {
    format!(r"{}\shell\open\command", app_sub(app))
}

#[test]
fn add_command_不存在_相同_不同() {
    let s = Setup::new();
    let empty = s.snapshot();
    let exe = s.one.exe.clone();
    run(&s.one, |rec, roots| {
        done(add_command(rec, &s.t.env, roots, &exe));
        not_there(add_command(rec, &s.t.env, roots, &exe));
    });
    assert_eq!(s.text(&command_sub(&s.one), ""), Some(command(&exe)));
    assert_eq!(ops_count(&s.one), 1);
    uninstall(&s.one);
    assert_eq!(s.snapshot(), empty);

    // 相同而且不是 Dew 寫入時，解除安裝之後仍然存在。
    let s = Setup::new();
    let exe = s.one.exe.clone();
    s.set(&command_sub(&s.one), "", &command(&exe));
    let before = s.snapshot();
    run(&s.one, |rec, roots| {
        not_there(add_command(rec, &s.t.env, roots, &exe));
    });
    uninstall(&s.one);
    assert_eq!(s.snapshot(), before);

    s.set(&command_sub(&s.one), "", "other.exe \"%1\"");
    let before = s.snapshot();
    run(&s.one, |rec, roots| {
        let r = add_command(rec, &s.t.env, roots, &exe).unwrap();
        assert!(matches!(r, Changed::Conflict), "{r:?}");
        let r = add_supported(rec, roots, "foo", &exe).unwrap();
        assert!(matches!(r, Changed::Conflict), "{r:?}");
        not_there(remove_command(rec, roots, &exe));
    });
    assert_eq!(ops_count(&s.one), 0);
    assert_eq!(s.snapshot(), before);
}

#[test]
fn add_command_和兩個_add_supported_倒著還原() {
    for mode in [Mode::Rollback, Mode::Uninstall] {
        let s = Setup::new();
        let empty = s.snapshot();
        let exe = s.one.exe.clone();
        run(&s.one, |rec, roots| {
            done(add_command(rec, &s.t.env, roots, &exe));
            done(add_supported(rec, roots, "foo", &exe));
            done(add_supported(rec, roots, "bar", &exe));
            not_there(add_supported(rec, roots, "bar", &exe));
        });
        let types = format!(r"{}\SupportedTypes", app_sub(&s.one));
        assert_eq!(s.text(&types, ".foo").as_deref(), Some(""));
        assert_eq!(s.get(&types, ".foo").unwrap().kind, REG_SZ.0);
        undo_runs(&s.one, &runs(&s.one), mode);
        assert_eq!(s.snapshot(), empty);
    }
}

#[test]
fn remove_supported_不影響其他值() {
    let s = Setup::new();
    let exe = s.one.exe.clone();
    run(&s.one, |rec, roots| {
        done(add_command(rec, &s.t.env, roots, &exe));
        done(add_supported(rec, roots, "foo", &exe));
        done(add_supported(rec, roots, "bar", &exe));
    });
    let types = format!(r"{}\SupportedTypes", app_sub(&s.one));
    run(&s.one, |rec, roots| {
        done(remove_supported(rec, roots, "foo", &exe));
        not_there(remove_supported(rec, roots, "foo", &exe));
    });
    assert_eq!(s.get(&types, ".foo"), None);
    assert!(s.get(&types, ".bar").is_some());

    // 命令屬於其他 exe 時不修改。
    s.set(&command_sub(&s.one), "", "other.exe \"%1\"");
    let before = s.snapshot();
    run(&s.one, |rec, roots| {
        not_there(remove_supported(rec, roots, "bar", &exe));
    });
    uninstall(&s.one);
    assert_eq!(s.snapshot(), before);
}

#[test]
fn 值的內容改變時_supported_不刪除() {
    let s = Setup::new();
    let exe = s.one.exe.clone();
    run(&s.one, |rec, roots| {
        done(add_command(rec, &s.t.env, roots, &exe));
        done(add_supported(rec, roots, "foo", &exe));
    });
    let types = format!(r"{}\SupportedTypes", app_sub(&s.one));
    s.set(&types, ".foo", "改過");
    run(&s.one, |rec, roots| {
        not_there(remove_supported(rec, roots, "foo", &exe));
    });
    uninstall(&s.one);
    assert_eq!(s.text(&types, ".foo").as_deref(), Some("改過"));
}

#[test]
fn 移除_supported_和命令之後回滾恢復原狀() {
    let s = Setup::new();
    let empty = s.snapshot();
    let exe = s.one.exe.clone();
    run(&s.one, |rec, roots| {
        done(add_command(rec, &s.t.env, roots, &exe));
        done(add_supported(rec, roots, "foo", &exe));
    });
    let installed = s.snapshot();
    let remove = || {
        run(&s.one, |rec, roots| {
            done(remove_supported(rec, roots, "foo", &exe));
            done(remove_command(rec, roots, &exe));
        });
    };
    remove();
    assert_eq!(s.snapshot(), empty);
    rollback_last(&s.one);
    assert_eq!(s.snapshot(), installed);

    let s = Setup::new();
    let exe = s.one.exe.clone();
    run(&s.one, |rec, roots| {
        done(add_command(rec, &s.t.env, roots, &exe));
        done(add_supported(rec, roots, "foo", &exe));
    });
    run(&s.one, |rec, roots| {
        done(remove_supported(rec, roots, "foo", &exe));
        done(remove_command(rec, roots, &exe));
    });
    uninstall(&s.one);
    assert_eq!(s.snapshot(), empty);
}

#[test]
fn add_command_其他位置有不同的命令時不寫入() {
    // 兩個方向：裝給目前使用者時查看所有使用者的位置，裝給所有使用者時查看目前使用者的位置。
    for install_all_users in [false, true] {
        let s = Setup::new();
        let (env, other) = if install_all_users {
            (&s.t.env_all_users, &s.t.env)
        } else {
            (&s.t.env, &s.t.env_all_users)
        };
        registry::create_key(RegRoot::Hkcu, &env.classes_key).unwrap();
        // 這裡只修改登錄表，所以兩種範圍使用同一個安裝資料夾。
        let roots = AllowedRoots::for_run(env, &s.one.dir, APP).unwrap();
        let other_command = format!(r"{}\{}", other.classes_key, command_sub(&s.one));
        assert!(other_command.starts_with(&s.t.reg_root));
        write_text(RegRoot::Hkcu, &other_command, "", "other.exe \"%1\"").unwrap();
        let own_command = format!(r"{}\{}", env.classes_key, command_sub(&s.one));
        let exe = s.one.exe.clone();
        let mut w = JournalWriter::begin(
            &s.one.journal,
            RunBegin {
                scope: env.run_scope(),
                app_id: APP.into(),
                app_version: "1.0".into(),
                install_dir: s.one.dir.clone(),
                install_dir_created: true,
                parents_created: 0,
            },
        )
        .unwrap();
        let mut rec = Recorder::new(&mut w, &roots);
        let r = add_command(&mut rec, env, &roots, &exe).unwrap();
        assert!(matches!(r, Changed::Conflict), "{install_all_users} {r:?}");
        assert!(!registry::key_exists(RegRoot::Hkcu, &own_command).unwrap());

        // 其他位置的命令相同時可以寫入。
        write_text(RegRoot::Hkcu, &other_command, "", &command(&exe)).unwrap();
        done(add_command(&mut rec, env, &roots, &exe));
        w.commit().unwrap();
        assert_eq!(runs(&s.one)[0].ops.len(), 1);
    }
}

// ---- 中斷留下的空機碼 ----

#[test]
fn 機碼已經建立但是值還沒寫入時_還原清除乾淨() {
    // `add_command` 中斷在建立機碼之後；`add_supported` 中斷在建立 `SupportedTypes` 之後。
    for mode in [Mode::Rollback, Mode::Uninstall] {
        for created in ["", r"\shell", r"\shell\open\command"] {
            let s = Setup::new();
            let before = s.snapshot();
            let exe = s.one.exe.clone();
            run(&s.one, |rec, _| {
                rec.record(&[Op::AddAppCommand { exe: exe.clone() }])
                    .unwrap();
            });
            let key = s.key(&format!("{}{created}", app_sub(&s.one)));
            registry::create_key(RegRoot::Hkcu, &key).unwrap();
            let report = undo_runs(&s.one, &runs(&s.one), mode);
            assert!(matches!(report.items[0].outcome, Outcome::Done));
            assert_eq!(s.snapshot(), before, "{mode:?} {created}");
            let report = undo_runs(&s.one, &runs(&s.one), mode);
            assert!(matches!(
                report.items[0].outcome,
                Outcome::Skipped(Why::NotFound)
            ));
        }

        let s = Setup::new();
        let before = s.snapshot();
        let exe = s.one.exe.clone();
        run(&s.one, |rec, roots| {
            done(add_command(rec, &s.t.env, roots, &exe));
            rec.record(&[Op::AddSupportedType {
                ext: "foo".into(),
                exe: exe.clone(),
            }])
            .unwrap();
        });
        let types = s.key(&format!(r"{}\SupportedTypes", app_sub(&s.one)));
        registry::create_key(RegRoot::Hkcu, &types).unwrap();
        undo_runs(&s.one, &runs(&s.one), mode);
        assert_eq!(s.snapshot(), before, "{mode:?}");
    }
}

#[test]
fn 命令屬於其他_exe_時_空的機碼也不修改() {
    let s = Setup::new();
    let exe = s.one.exe.clone();
    s.set(&command_sub(&s.one), "", "other.exe \"%1\"");
    let types = s.key(&format!(r"{}\SupportedTypes", app_sub(&s.one)));
    registry::create_key(RegRoot::Hkcu, &types).unwrap();
    let before = s.snapshot();
    run(&s.one, |rec, _| {
        rec.record(&[
            Op::AddAppCommand { exe: exe.clone() },
            Op::AddSupportedType {
                ext: "foo".into(),
                exe: exe.clone(),
            },
        ])
        .unwrap();
    });
    uninstall(&s.one);
    assert_eq!(s.snapshot(), before);
}

// ---- is_registered 和通知 ----

#[test]
fn is_registered_要三個預設值和清單都相同() {
    let s = Setup::new();
    let registered = |name: &str| is_registered(&s.one.roots, "foo", name, &s.one.exe).unwrap();
    assert!(!registered("Foo"));
    add(&s.one, "foo", "Foo");
    assert!(registered("Foo"));
    assert!(!registered("Bar"));
    s.delete(r".foo\OpenWithProgids", &prog("foo"));
    assert!(!registered("Foo"));
    add(&s.one, "foo", "Foo");
    let cmd = format!(r"{}\shell\open\command", prog("foo"));
    s.set(&cmd, "", "other.exe");
    assert!(!registered("Foo"));
    assert!(is_registered(&s.one.roots, "exe", "Foo", &s.one.exe).is_err());
}

#[test]
fn notify_在測試環境不傳送_但是重設狀態() {
    let s = Setup::new();
    assert!(!s.t.env.notify_environment);
    CHANGED.set(false);
    add(&s.one, "foo", "Foo");
    assert!(CHANGED.get());
    notify(&s.t.env);
    assert!(!CHANGED.get());
    // 刪除值也要記下變更。
    uninstall(&s.one);
    assert!(CHANGED.get());
    notify(&s.t.env);
    assert!(!CHANGED.get());
}
