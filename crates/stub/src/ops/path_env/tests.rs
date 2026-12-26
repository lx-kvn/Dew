//! PATH 的測試。全部使用測試機碼底下的 `Environment`，不讀寫真正的 PATH。

use std::cell::RefCell;
use std::path::PathBuf;

use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_BINARY, REG_DWORD, REG_OPTION_NON_VOLATILE,
    RegCloseKey, RegCreateKeyExW,
};

use super::*;
use crate::env::testing::TestEnv;
use crate::journal::{self, JournalWriter, RegValue, RunBegin, RunScope};
use crate::roots::AllowedRoots;

thread_local! {
    /// 日誌記好之後、重新讀取之前執行一次的動作。
    pub(super) static AFTER_RECORD: RefCell<Option<Box<dyn FnOnce()>>> =
        const { RefCell::new(None) };
}

const APP: &str = "com.example.path";
const TYPES: [REG_VALUE_TYPE; 2] = [REG_SZ, REG_EXPAND_SZ];

struct Setup {
    t: TestEnv,
    /// 安裝目錄。
    dir: PathBuf,
    journal: PathBuf,
    writer: JournalWriter,
    roots: AllowedRoots,
}

impl Setup {
    /// 建立測試環境和 `Environment` 機碼。
    fn new() -> Setup {
        let s = Setup::without_key();
        create_key(&s.t, s.key());
        s
    }

    fn without_key() -> Setup {
        let t = TestEnv::new();
        let dir = t.env.programs_dir.join("App");
        let roots = AllowedRoots::for_run(&t.env, &dir, APP).unwrap();
        let journal = t.root.join(journal::FILE_NAME);
        let writer = JournalWriter::begin(
            &journal,
            RunBegin {
                scope: RunScope::User,
                app_id: APP.into(),
                app_version: "1.0".into(),
                install_dir: dir.clone(),
                install_dir_created: true,
                parents_created: 0,
            },
        )
        .unwrap();
        Setup {
            t,
            dir,
            journal,
            writer,
            roots,
        }
    }

    fn key(&self) -> &str {
        assert!(self.t.env.path_key.starts_with(&self.t.reg_root));
        &self.t.env.path_key
    }

    fn add(&mut self, dir: &Path) -> io::Result<Added> {
        let mut rec = Recorder::new(&mut self.writer, &self.roots);
        assert!(self.t.env.path_key.starts_with(&self.t.reg_root));
        add(&mut rec, RegRoot::Hkcu, &self.t.env.path_key, dir)
    }

    fn remove(&mut self, dir: &Path) -> io::Result<bool> {
        let mut rec = Recorder::new(&mut self.writer, &self.roots);
        assert!(self.t.env.path_key.starts_with(&self.t.reg_root));
        remove(&mut rec, RegRoot::Hkcu, &self.t.env.path_key, dir)
    }

    fn contains(&self, dir: &Path) -> io::Result<bool> {
        contains(RegRoot::Hkcu, self.key(), dir)
    }

    fn undo_add(&self, dir: &Path, created_value: bool) -> Outcome {
        undo_add(RegRoot::Hkcu, self.key(), dir, created_value).unwrap()
    }

    fn undo_remove(&self, dir: &Path, index: u32) -> Outcome {
        undo_remove(RegRoot::Hkcu, self.key(), dir, index).unwrap()
    }

    fn ops(&self) -> Vec<Op> {
        journal::read(&self.journal).unwrap().remove(0).ops
    }

    fn value(&self) -> Option<RegValue> {
        registry::read_value(RegRoot::Hkcu, self.key(), NAME).unwrap()
    }

    fn set_raw(&self, kind: REG_VALUE_TYPE, data: &[u8]) {
        set_raw(self.key(), kind, data);
    }

    fn set(&self, kind: REG_VALUE_TYPE, text: &str) {
        self.set_raw(kind, &sz(text));
    }

    /// 值的類型和原始資料要與 `text` 加一個 NUL 相同。
    #[track_caller]
    fn expect(&self, kind: REG_VALUE_TYPE, text: &str) {
        assert_eq!(
            self.value(),
            Some(RegValue {
                kind: kind.0,
                data: sz(text),
            }),
            "應該是 {text:?}"
        );
    }
}

fn create_key(t: &TestEnv, key: &str) {
    assert!(key.starts_with(&t.reg_root));
    let sub = HSTRING::from(key);
    let mut h = HKEY::default();
    // SAFETY: 已確認在測試機碼底下；h 是自己的輸出變數。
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

fn set_raw(key: &str, kind: REG_VALUE_TYPE, data: &[u8]) {
    assert!(key.starts_with(r"Software\DewTest\"));
    let k = registry::open(RegRoot::Hkcu, key, KEY_SET_VALUE)
        .unwrap()
        .expect("測試機碼不見了");
    // SAFETY: k 是開著的測試機碼；資料是自己的切片。
    let err = unsafe { RegSetValueExW(k.raw(), &HSTRING::from(NAME), None, kind, Some(data)) };
    assert_eq!(err, ERROR_SUCCESS);
}

fn bytes(units: impl IntoIterator<Item = u16>) -> Vec<u8> {
    units.into_iter().flat_map(u16::to_le_bytes).collect()
}

fn sz(s: &str) -> Vec<u8> {
    bytes(s.encode_utf16().chain(std::iter::once(0)))
}

#[test]
fn 加入再還原_內容完全相同() {
    let originals = [
        r"C:\t\A;C:\t\B",
        r"C:\t\A;",
        r"C:\t\A;;C:\t\B",
        "",
        r"%SystemRoot%\System32;C:\t\A",
        r#""C:\t\A;B";C:\t\C"#,
        ";",
    ];
    for kind in TYPES {
        for original in originals {
            for terminated in [true, false] {
                let mut s = Setup::new();
                let mut data = sz(original);
                if !terminated {
                    data.truncate(data.len() - 2);
                }
                s.set_raw(kind, &data);
                let dir = s.dir.join("bin");

                assert_eq!(s.add(&dir).unwrap(), Added::Added);
                let added = if original.is_empty() {
                    dir.display().to_string()
                } else {
                    format!("{original};{}", dir.display())
                };
                s.expect(kind, &added);
                assert!(s.contains(&dir).unwrap());
                assert_eq!(
                    s.ops(),
                    [Op::AddPathEntry {
                        dir: dir.clone(),
                        created_value: false,
                    }]
                );

                assert!(matches!(s.undo_add(&dir, false), Outcome::Done));
                s.expect(kind, original);
            }
        }
    }
}

#[test]
fn 值不存在時建立_還原後刪除() {
    let mut s = Setup::new();
    let dir = s.dir.clone();
    assert!(!s.contains(&dir).unwrap());
    assert_eq!(s.add(&dir).unwrap(), Added::Added);
    s.expect(REG_EXPAND_SZ, &dir.display().to_string());
    assert_eq!(
        s.ops(),
        [Op::AddPathEntry {
            dir: dir.clone(),
            created_value: true,
        }]
    );
    assert!(matches!(s.undo_add(&dir, true), Outcome::Done));
    assert_eq!(s.value(), None);
    assert!(matches!(
        s.undo_add(&dir, true),
        Outcome::Skipped(Why::NotFound)
    ));
}

#[test]
fn 值原本是空字串_還原後仍是空字串() {
    for kind in TYPES {
        let mut s = Setup::new();
        s.set(kind, "");
        let dir = s.dir.clone();
        s.add(&dir).unwrap();
        assert!(matches!(s.undo_add(&dir, false), Outcome::Done));
        s.expect(kind, "");
    }
}

#[test]
fn 已經有相同的項目就不加也不記() {
    let system_root = std::env::var("SystemRoot").unwrap();
    let app = r"C:\t\App\bin".to_string();
    let cases = [
        (app.clone(), app.to_uppercase()),
        (app.clone(), format!(r"{app}\")),
        (app.clone(), format!("\"{app}\"")),
        (app.clone(), format!("  {app}  ")),
        (app.clone(), app.replace('\\', "/")),
        (
            format!(r"{system_root}\System32"),
            r"%SystemRoot%\System32".to_string(),
        ),
    ];
    for (dir, entry) in cases {
        let mut s = Setup::new();
        // 資料夾不必在安裝目錄底下，因為項目已經存在時不會寫日誌。
        let original = format!(r"C:\t\A;{entry}");
        s.set(REG_EXPAND_SZ, &original);
        let dir = PathBuf::from(dir);
        assert!(s.contains(&dir).unwrap(), "{entry}");
        assert_eq!(s.add(&dir).unwrap(), Added::AlreadyThere, "{entry}");
        s.expect(REG_EXPAND_SZ, &original);
        assert!(s.ops().is_empty(), "{entry}");
    }
}

#[test]
fn 引號包住的分號不會誤認() {
    for kind in TYPES {
        let mut s = Setup::new();
        let dir = s.dir.clone();
        let original = format!("\"{};x\"", dir.display());
        s.set(kind, &original);
        assert!(!s.contains(&dir).unwrap());

        assert_eq!(s.add(&dir).unwrap(), Added::Added);
        s.expect(kind, &format!("{original};{}", dir.display()));

        assert!(matches!(s.undo_add(&dir, false), Outcome::Done));
        s.expect(kind, &original);
        assert!(matches!(
            s.undo_add(&dir, false),
            Outcome::Skipped(Why::NotFound)
        ));
        s.expect(kind, &original);

        // 成對的引號仍然視為相同。
        s.set(kind, &format!("\"{}\"", dir.display()));
        assert!(s.contains(&dir).unwrap());
    }
}

#[test]
fn reg_sz_不展開環境變數() {
    let system_root = std::env::var("SystemRoot").unwrap();
    let dir = PathBuf::from(format!(r"{system_root}\System32"));
    let s = Setup::new();
    s.set(REG_SZ, r"%SystemRoot%\System32");
    assert!(!s.contains(&dir).unwrap());
    s.set(REG_EXPAND_SZ, r"%SystemRoot%\System32");
    assert!(s.contains(&dir).unwrap());
}

#[test]
fn 不誤認相似的資料夾() {
    let s = Setup::new();
    s.set(REG_EXPAND_SZ, r"C:\t\App2;C:\t\App\bin;;C:\t");
    assert!(!s.contains(Path::new(r"C:\t\App")).unwrap());
}

#[test]
fn 還原只移除自己的項目() {
    let mut s = Setup::new();
    s.set(REG_SZ, r"C:\t\A");
    let dir = s.dir.clone();
    s.add(&dir).unwrap();
    let d = dir.display();
    s.set(REG_SZ, &format!(r"C:\t\Before;C:\t\A;{d};;C:\t\After"));
    assert!(matches!(s.undo_add(&dir, false), Outcome::Done));
    s.expect(REG_SZ, r"C:\t\Before;C:\t\A;;C:\t\After");
}

#[test]
fn 使用者先移除了也算成功() {
    let mut s = Setup::new();
    s.set(REG_SZ, r"C:\t\A");
    let dir = s.dir.clone();
    s.add(&dir).unwrap();
    s.set(REG_SZ, r"C:\t\A");
    assert!(matches!(
        s.undo_add(&dir, false),
        Outcome::Skipped(Why::NotFound)
    ));
    s.expect(REG_SZ, r"C:\t\A");
}

#[test]
fn 有兩個相同的項目只移除最後一個() {
    let mut s = Setup::new();
    let dir = s.dir.clone();
    let d = dir.display().to_string();
    let original = format!(r"{d};C:\t\A;{d}\;C:\t\B");
    s.set(REG_SZ, &original);
    assert!(matches!(s.undo_add(&dir, false), Outcome::Done));
    s.expect(REG_SZ, &format!(r"{d};C:\t\A;C:\t\B"));

    s.set(REG_SZ, &original);
    assert!(s.remove(&dir).unwrap());
    s.expect(REG_SZ, &format!(r"{d};C:\t\A;C:\t\B"));
    assert_eq!(s.ops(), [Op::RemovePathEntry { dir, index: 2 }]);
}

#[test]
fn 移除後是空的時候寫回空字串() {
    let mut s = Setup::new();
    let dir = s.dir.clone();
    s.set(REG_SZ, &dir.display().to_string());
    assert!(s.remove(&dir).unwrap());
    s.expect(REG_SZ, "");
    assert!(!s.remove(&dir).unwrap());
    assert_eq!(s.ops().len(), 1);
}

#[test]
fn 值不存在時移除回傳_false() {
    let mut s = Setup::new();
    let dir = s.dir.clone();
    assert!(!s.remove(&dir).unwrap());
    assert_eq!(s.value(), None);
    assert!(s.ops().is_empty());
}

#[test]
fn 無法處理的內容不修改() {
    let mut odd = sz(r"C:\t\A");
    odd.push(0);
    let cases: [(REG_VALUE_TYPE, Vec<u8>); 5] = [
        (REG_BINARY, sz(r"C:\t\A")),
        (REG_DWORD, vec![1, 0, 0, 0]),
        (REG_SZ, odd),
        (REG_SZ, sz("C:\\t\\A\0C:\\t\\B")),
        (REG_EXPAND_SZ, bytes([u16::from(b'C'), 0xD800, 0])),
    ];
    for (kind, data) in cases {
        let mut s = Setup::new();
        s.set_raw(kind, &data);
        let before = s.value();
        let dir = s.dir.clone();
        let invalid = io::ErrorKind::InvalidData;
        assert_eq!(s.contains(&dir).unwrap_err().kind(), invalid);
        assert_eq!(s.add(&dir).unwrap_err().kind(), invalid);
        assert_eq!(s.remove(&dir).unwrap_err().kind(), invalid);
        for created in [false, true] {
            assert!(matches!(
                s.undo_add(&dir, created),
                Outcome::Kept(Why::Modified)
            ));
        }
        assert!(matches!(
            s.undo_remove(&dir, 0),
            Outcome::Kept(Why::Modified)
        ));
        assert_eq!(s.value(), before);
        assert!(s.ops().is_empty());
    }
}

#[test]
fn 太長就不加() {
    for (extra, fits) in [(0, true), (1, false)] {
        let mut s = Setup::new();
        let dir = s.dir.clone();
        let added = dir.to_str().unwrap().encode_utf16().count() + 1;
        let original = "x".repeat(MAX_UNITS - added + extra);
        s.set(REG_SZ, &original);
        let result = s.add(&dir);
        if fits {
            assert_eq!(result.unwrap(), Added::Added);
            s.expect(REG_SZ, &format!("{original};{}", dir.display()));
        } else {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
            s.expect(REG_SZ, &original);
            assert!(s.ops().is_empty());
        }
    }
}

#[test]
fn 放回後超過長度上限時不寫入() {
    let s = Setup::new();
    let original = "x".repeat(MAX_UNITS);
    s.set(REG_SZ, &original);
    let e = undo_remove(RegRoot::Hkcu, s.key(), &s.dir, 0).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
    s.expect(REG_SZ, &original);
}

#[test]
fn 機碼不存在就失敗也不建立機碼() {
    let mut s = Setup::without_key();
    let dir = s.dir.clone();
    assert!(!s.contains(&dir).unwrap());
    assert_eq!(s.add(&dir).unwrap_err().kind(), io::ErrorKind::NotFound);
    assert!(!s.remove(&dir).unwrap());
    assert!(matches!(
        s.undo_add(&dir, true),
        Outcome::Skipped(Why::NotFound)
    ));
    assert!(matches!(
        s.undo_remove(&dir, 0),
        Outcome::Skipped(Why::NotFound)
    ));
    assert!(!registry::key_exists(RegRoot::Hkcu, s.key()).unwrap());
    assert!(s.ops().is_empty());
}

#[test]
fn 先記再做() {
    // 允許的根拒絕時 PATH 不變。
    let mut s = Setup::new();
    s.set(REG_SZ, r"C:\t\A");
    let outside = s.t.env.programs_dir.join("Other");
    assert_eq!(
        s.add(&outside).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    s.expect(REG_SZ, r"C:\t\A");
    assert!(s.ops().is_empty());

    // 日誌已經記錄但還沒寫入時，還原不改變內容。
    let dir = s.dir.clone();
    Recorder::new(&mut s.writer, &s.roots)
        .record(&[Op::AddPathEntry {
            dir: dir.clone(),
            created_value: false,
        }])
        .unwrap();
    assert!(matches!(
        s.undo_add(&dir, false),
        Outcome::Skipped(Why::NotFound)
    ));
    s.expect(REG_SZ, r"C:\t\A");
}

#[test]
fn 記錄之後別人改了_path_不會被蓋掉() {
    // 加入
    let mut s = Setup::new();
    s.set(REG_SZ, r"C:\t\A");
    let dir = s.dir.clone();
    let key = s.key().to_string();
    AFTER_RECORD.set(Some(Box::new(move || {
        set_raw(&key, REG_EXPAND_SZ, &sz(r"C:\t\A;C:\t\Other"));
    })));
    assert_eq!(s.add(&dir).unwrap(), Added::Added);
    assert!(AFTER_RECORD.with_borrow(Option::is_none));
    s.expect(
        REG_EXPAND_SZ,
        &format!(r"C:\t\A;C:\t\Other;{}", dir.display()),
    );

    // 移除
    let key = s.key().to_string();
    let changed = format!(r"C:\t\New;C:\t\A;C:\t\Other;{};C:\t\Last", dir.display());
    AFTER_RECORD.set(Some(Box::new(move || {
        set_raw(&key, REG_SZ, &sz(&changed));
    })));
    assert!(s.remove(&dir).unwrap());
    assert!(AFTER_RECORD.with_borrow(Option::is_none));
    s.expect(REG_SZ, r"C:\t\New;C:\t\A;C:\t\Other;C:\t\Last");
}

#[test]
fn 移除再還原會回到原本的位置() {
    for position in 0..3u32 {
        let mut s = Setup::new();
        let dir = s.dir.clone();
        let mut entries = vec![r"C:\t\A".to_string(), r"C:\t\B".to_string()];
        entries.insert(position as usize, dir.display().to_string());
        let original = entries.join(";");
        s.set(REG_EXPAND_SZ, &original);

        assert!(s.remove(&dir).unwrap());
        s.expect(REG_EXPAND_SZ, r"C:\t\A;C:\t\B");
        assert_eq!(
            s.ops(),
            [Op::RemovePathEntry {
                dir: dir.clone(),
                index: position,
            }]
        );
        assert!(matches!(s.undo_remove(&dir, position), Outcome::Done));
        s.expect(REG_EXPAND_SZ, &original);
        // 已經恢復時不重複放入。
        assert!(matches!(
            s.undo_remove(&dir, position),
            Outcome::Skipped(Why::NotFound)
        ));
        s.expect(REG_EXPAND_SZ, &original);
    }

    // 清單變短之後放在最後面。
    let s = Setup::new();
    s.set(REG_SZ, r"C:\t\A");
    assert!(matches!(s.undo_remove(&s.dir, 5), Outcome::Done));
    s.expect(REG_SZ, &format!(r"C:\t\A;{}", s.dir.display()));

    // 值不存在時以 REG_EXPAND_SZ 建立。
    let s = Setup::new();
    assert!(matches!(s.undo_remove(&s.dir, 2), Outcome::Done));
    s.expect(REG_EXPAND_SZ, &s.dir.display().to_string());
}

#[test]
fn 修改之後才算有改變() {
    let mut s = Setup::new();
    let dir = s.dir.join("bin");
    let text = dir.display().to_string();
    take_changed();

    assert!(!s.remove(&dir).unwrap());
    assert!(!take_changed(), "沒有修改");

    assert_eq!(s.add(&dir).unwrap(), Added::Added);
    assert!(take_changed(), "加入");
    assert!(!take_changed(), "取出之後重設");

    assert_eq!(s.add(&dir).unwrap(), Added::AlreadyThere);
    assert!(!take_changed(), "已經存在");

    assert!(s.remove(&dir).unwrap());
    assert!(take_changed(), "移除");

    assert!(matches!(s.undo_remove(&dir, 0), Outcome::Done));
    assert!(take_changed(), "放回");
    assert!(matches!(s.undo_add(&dir, false), Outcome::Done));
    assert!(take_changed(), "還原加入");

    s.set(REG_EXPAND_SZ, &text);
    assert!(matches!(s.undo_add(&dir, true), Outcome::Done));
    assert_eq!(s.value(), None);
    assert!(take_changed(), "刪除值");
}

#[test]
fn 測試環境不傳送通知() {
    let mut s = Setup::new();
    assert!(!s.t.env.notify_environment);
    assert!(!s.t.env_all_users.notify_environment);
    let dir = s.dir.join("bin");
    assert_eq!(s.add(&dir).unwrap(), Added::Added);

    let mut lines = Vec::new();
    notify(&s.t.env, &mut |line| lines.push(line.to_string()));
    assert!(!take_changed(), "notify 要重設狀態");
    assert!(lines.is_empty(), "{lines:?}");
}
