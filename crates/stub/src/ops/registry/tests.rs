//! 全部在 TestEnv 的測試機碼底下，不碰別的登錄表。

use std::collections::BTreeMap;
use std::path::PathBuf;

use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    KEY_ENUMERATE_SUB_KEYS, KEY_READ, REG_EXPAND_SZ, REG_SZ, RegEnumKeyExW, RegEnumValueW,
};
use windows::core::PWSTR;

use super::*;
use crate::env::testing::TestEnv;
use crate::journal::{self, JournalWriter, RunBegin, RunScope};
use crate::roots::AllowedRoots;
use crate::undo::{Mode, Report, undo};

const APP_ID: &str = "0123456789abcdef0123456789abcdef";

/// 故意失敗的位置：第 `at` 個有副作用的動作；`midway` 見 `inject`。
#[derive(Clone, Copy)]
pub(super) struct Fail {
    pub at: usize,
    pub midway: bool,
}

struct Setup {
    t: TestEnv,
    roots: AllowedRoots,
    journal: PathBuf,
    install_dir: PathBuf,
}

impl Setup {
    fn new() -> Setup {
        let t = TestEnv::new();
        let install_dir = t.env.programs_dir.join("Foo");
        let roots = AllowedRoots::for_run(&t.env, &install_dir, APP_ID).unwrap();
        Setup {
            journal: t.root.join("journal.jsonl"),
            install_dir,
            roots,
            t,
        }
    }

    /// `<Uninstall>\<App ID>` 底下的路徑。
    fn key(&self, sub: &str) -> String {
        if sub.is_empty() {
            self.roots.uninstall_key()
        } else {
            format!(r"{}\{sub}", self.roots.uninstall_key())
        }
    }

    fn begin(&self) -> JournalWriter {
        JournalWriter::begin(
            &self.journal,
            RunBegin {
                scope: RunScope::User,
                app_id: APP_ID.into(),
                app_version: "1.0.0".into(),
                install_dir: self.install_dir.clone(),
                install_dir_created: false,
                parents_created: 0,
            },
        )
        .unwrap()
    }

    fn undo(&self, mode: Mode) -> Report {
        let runs = journal::read(&self.journal).unwrap();
        undo(&runs, mode, &self.roots)
    }

    fn ops(&self) -> Vec<Op> {
        journal::read(&self.journal).unwrap().remove(0).ops
    }

    fn snapshot(&self) -> Tree {
        let mut tree = Tree::new();
        snapshot_into(&self.t.reg_root, &mut tree);
        tree
    }
}

type Tree = BTreeMap<String, BTreeMap<String, (u32, Vec<u8>)>>;

/// 把 `key` 底下整棵樹（機碼、值的名稱、型別、資料）讀進 `out`。
fn snapshot_into(key: &str, out: &mut Tree) {
    let k = open(RegRoot::Hkcu, key, KEY_READ | KEY_ENUMERATE_SUB_KEYS)
        .unwrap()
        .expect("測試機碼不見了");

    let mut values = BTreeMap::new();
    let mut i = 0u32;
    loop {
        let mut buf = vec![0u16; 16384];
        let mut len = buf.len() as u32;
        // SAFETY: buf 有 len 個 u16，函式只寫這麼多並回報實際長度。
        let err = unsafe {
            RegEnumValueW(
                k.raw(),
                i,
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
        assert_eq!(err, ERROR_SUCCESS, "列舉值失敗");
        let name = String::from_utf16(&buf[..len as usize]).unwrap();
        let v = read_value_in(&k, &name).unwrap().unwrap();
        values.insert(name, (v.kind, v.data));
        i += 1;
    }
    out.insert(key.to_string(), values);

    let mut subs = Vec::new();
    let mut i = 0u32;
    loop {
        let mut buf = vec![0u16; 256];
        let mut len = buf.len() as u32;
        // SAFETY: buf 有 len 個 u16，函式只寫這麼多並回報實際長度。
        let err = unsafe {
            RegEnumKeyExW(
                k.raw(),
                i,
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
        assert_eq!(err, ERROR_SUCCESS, "列舉機碼失敗");
        subs.push(String::from_utf16(&buf[..len as usize]).unwrap());
        i += 1;
    }
    drop(k);
    for s in subs {
        snapshot_into(&format!(r"{key}\{s}"), out);
    }
}

/// 測試用：不經日誌直接建機碼。
fn raw_create(key: &str) {
    create_key(RegRoot::Hkcu, key).unwrap();
}

/// 測試用：不經日誌直接寫值。
fn raw_set(key: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) {
    let k = open(RegRoot::Hkcu, key, KEY_SET_VALUE).unwrap().unwrap();
    let hname = HSTRING::from(name);
    // SAFETY: k 是開著的測試機碼；資料是我們自己的切片。
    let err = unsafe { RegSetValueExW(k.raw(), &hname, None, kind, Some(data)) };
    assert_eq!(err, ERROR_SUCCESS);
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn create_ops(keys: &[String]) -> Vec<Op> {
    keys.iter()
        .map(|k| Op::RegCreateKey {
            root: RegRoot::Hkcu,
            key: k.clone(),
        })
        .collect()
}

#[test]
fn 三層都不存在_依序記_回滾後全消失() {
    let s = Setup::new();
    let before = s.snapshot();
    let key = s.key(r"a\b\c");
    {
        let mut j = s.begin();
        let mut rec = Recorder::new(&mut j, &s.roots);
        RegistryWriter::new(&mut rec, RegRoot::Hkcu)
            .ensure_key(&key)
            .unwrap();
    }
    assert!(key_exists(RegRoot::Hkcu, &key).unwrap());
    // 連 <App ID> 那層也是這次建的，所以是四層，由淺到深。
    assert_eq!(
        s.ops(),
        create_ops(&[s.key(""), s.key("a"), s.key(r"a\b"), key.clone()])
    );
    let r = s.undo(Mode::Rollback);
    assert!(r.is_clean(), "{:?}", r.items);
    assert_eq!(s.snapshot(), before);
}

#[test]
fn 上層原本就存在_只記缺的() {
    let s = Setup::new();
    raw_create(&s.key("a"));
    let before = s.snapshot();
    let key = s.key(r"a\b\c");
    {
        let mut j = s.begin();
        let mut rec = Recorder::new(&mut j, &s.roots);
        let mut w = RegistryWriter::new(&mut rec, RegRoot::Hkcu);
        w.ensure_key(&key).unwrap();
        // 已經存在：什麼都不記。
        w.ensure_key(&key).unwrap();
    }
    assert_eq!(s.ops(), create_ops(&[s.key(r"a\b"), key]));
    assert!(s.undo(Mode::Rollback).is_clean());
    assert!(key_exists(RegRoot::Hkcu, &s.key("a")).unwrap());
    assert_eq!(s.snapshot(), before);
}

#[test]
fn 蓋掉_expand_sz_回滾後型別和內容都還原() {
    let s = Setup::new();
    let key = s.key("a");
    raw_create(&key);
    let old = utf16z(r"%ProgramFiles%\Foo");
    raw_set(&key, "Path", REG_EXPAND_SZ, &old);
    raw_set(&key, "", REG_SZ, &utf16z("預設值"));
    let before = s.snapshot();
    {
        let mut j = s.begin();
        let mut rec = Recorder::new(&mut j, &s.roots);
        let mut w = RegistryWriter::new(&mut rec, RegRoot::Hkcu);
        w.set_string(&key, "Path", "新的").unwrap();
        w.set_string(&key, "", "新預設值").unwrap();
        w.set_dword(&key, "Count", 7).unwrap();
    }
    let now = read_value(RegRoot::Hkcu, &key, "Path").unwrap().unwrap();
    assert_eq!((now.kind, now.data), (REG_SZ.0, utf16z("新的")));
    let c = read_value(RegRoot::Hkcu, &key, "Count").unwrap().unwrap();
    assert_eq!((c.kind, c.data), (REG_DWORD.0, 7u32.to_le_bytes().to_vec()));
    let d = read_value(RegRoot::Hkcu, &key, "").unwrap().unwrap();
    assert_eq!(d.data, utf16z("新預設值"));

    let ops = s.ops();
    assert_eq!(
        ops[0],
        Op::RegSetValue {
            root: RegRoot::Hkcu,
            key: key.clone(),
            name: "Path".into(),
            prev: Some(RegValue {
                kind: REG_EXPAND_SZ.0,
                data: old.clone()
            }),
        }
    );
    assert!(matches!(
        &ops[2],
        Op::RegSetValue { name, prev: None, .. } if name == "Count"
    ));

    let r = s.undo(Mode::Rollback);
    assert!(r.is_clean(), "{:?}", r.items);
    let back = read_value(RegRoot::Hkcu, &key, "Path").unwrap().unwrap();
    assert_eq!((back.kind, back.data), (REG_EXPAND_SZ.0, old));
    assert_eq!(s.snapshot(), before);
}

#[test]
fn 寫原本沒有的值_回滾後值消失() {
    let s = Setup::new();
    let key = s.key("a");
    raw_create(&key);
    let before = s.snapshot();
    {
        let mut j = s.begin();
        let mut rec = Recorder::new(&mut j, &s.roots);
        let mut w = RegistryWriter::new(&mut rec, RegRoot::Hkcu);
        w.set_string(&key, "DisplayName", "Foo").unwrap();
    }
    assert!(
        read_value(RegRoot::Hkcu, &key, "DisplayName")
            .unwrap()
            .is_some()
    );
    assert!(s.undo(Mode::Rollback).is_clean());
    assert!(
        read_value(RegRoot::Hkcu, &key, "DisplayName")
            .unwrap()
            .is_none()
    );
    assert_eq!(s.snapshot(), before);
}

#[test]
fn 使用者加了值_解除安裝後機碼留下() {
    let s = Setup::new();
    let key = s.key(r"a\b\c");
    {
        let mut j = s.begin();
        let mut rec = Recorder::new(&mut j, &s.roots);
        let mut w = RegistryWriter::new(&mut rec, RegRoot::Hkcu);
        w.ensure_key(&key).unwrap();
        w.set_string(&key, "DisplayName", "Foo").unwrap();
        j.commit().unwrap();
    }
    raw_set(&key, "UserValue", REG_SZ, &utf16z("使用者的"));
    let r = s.undo(Mode::Uninstall);
    assert!(r.problems().next().is_none(), "{:?}", r.items);
    assert!(key_exists(RegRoot::Hkcu, &key).unwrap());
    assert!(
        read_value(RegRoot::Hkcu, &key, "UserValue")
            .unwrap()
            .is_some()
    );
    assert!(
        read_value(RegRoot::Hkcu, &key, "DisplayName")
            .unwrap()
            .is_none()
    );
    // 使用者的值還在，所以上面各層也不空。
    assert!(key_exists(RegRoot::Hkcu, &s.key("a")).unwrap());
}

#[test]
fn 機碼不存在時不能寫值_而且什麼都不記() {
    let s = Setup::new();
    let key = s.key("nope");
    let mut j = s.begin();
    let mut rec = Recorder::new(&mut j, &s.roots);
    let e = RegistryWriter::new(&mut rec, RegRoot::Hkcu)
        .set_dword(&key, "X", 1)
        .unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::NotFound);
    drop(j);
    assert!(s.ops().is_empty());
    assert!(!key_exists(RegRoot::Hkcu, &key).unwrap());
}

#[test]
fn 機碼在允許的根外面_不寫() {
    let s = Setup::new();
    let key = format!(r"{}\外面\a", s.t.reg_root);
    let mut j = s.begin();
    let mut rec = Recorder::new(&mut j, &s.roots);
    let e = RegistryWriter::new(&mut rec, RegRoot::Hkcu)
        .ensure_key(&key)
        .unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
    drop(j);
    assert!(!key_exists(RegRoot::Hkcu, &key).unwrap());
    assert!(s.ops().is_empty());
}

#[test]
fn 壞的機碼路徑被擋下() {
    let s = Setup::new();
    let mut j = s.begin();
    let mut rec = Recorder::new(&mut j, &s.roots);
    let mut w = RegistryWriter::new(&mut rec, RegRoot::Hkcu);
    for bad in ["", r"\a", r"a\", r"a\\b", "a\0b"] {
        let e = w.ensure_key(bad).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
    }
    drop(j);
    assert!(s.ops().is_empty());
}

/// 一串動作：建三層、寫值、重寫同一個值，另外蓋掉 `pre` 底下原本就有的值。
/// 回傳到哪個動作為止都成功。
fn scenario(s: &Setup, fail: Option<Fail>) -> io::Result<()> {
    let mut j = s.begin();
    let mut rec = Recorder::new(&mut j, &s.roots);
    let mut w = RegistryWriter::new(&mut rec, RegRoot::Hkcu);
    w.fail = fail;
    let c = s.key(r"x\y\z");
    w.ensure_key(&c)?;
    w.set_string(&c, "DisplayName", "Foo")?;
    w.set_dword(&c, "N", 1)?;
    w.set_string(&c, "DisplayName", "Bar")?;
    w.set_string(&s.key("pre"), "Path", "新的")?;
    w.set_dword(&s.key("pre"), "Extra", 2)?;
    Ok(())
}

#[test]
fn 故意失敗_第_n_個動作失敗_回滾後跟開始前一模一樣() {
    {
        let s = Setup::new();
        // <App ID>\pre 原本就有，裡面有一個 REG_EXPAND_SZ 值。
        let pre = s.key("pre");
        raw_create(&pre);
        raw_set(&pre, "Path", REG_EXPAND_SZ, &utf16z("%TEMP%"));
        raw_set(&pre, "", REG_SZ, &utf16z("預設"));
        let before = s.snapshot();

        let mut failed = 0;
        for midway in [false, true] {
            for at in 0..12 {
                let r = scenario(&s, Some(Fail { at, midway }));
                if r.is_err() {
                    failed += 1;
                }
                let report = s.undo(Mode::Rollback);
                assert!(
                    report.is_clean(),
                    "at={at} midway={midway}: {:?}",
                    report.problems().collect::<Vec<_>>()
                );
                assert_eq!(s.snapshot(), before, "at={at} midway={midway}");
                std::fs::remove_file(&s.journal).unwrap();
            }
        }
        // 動作數：建 3 層（<App ID> 已經在）+ 5 次寫值 = 8 個，兩種 midway 各 8 次會失敗。
        assert_eq!(failed, 16);

        // 沒有故意失敗：全部做完，回滾也要回到原樣。
        scenario(&s, None).unwrap();
        assert_eq!(
            read_value(RegRoot::Hkcu, &s.key("pre"), "Path")
                .unwrap()
                .unwrap()
                .data,
            utf16z("新的")
        );
        assert!(s.undo(Mode::Rollback).is_clean());
        assert_eq!(s.snapshot(), before);
    }
}
