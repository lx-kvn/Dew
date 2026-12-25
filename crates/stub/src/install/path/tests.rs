//! 安裝流程處理 PATH 的測試。每個情境都實際執行安裝。
//!
//! 全部使用 `TestEnv`，PATH 是測試機碼底下的 `Environment`，不讀寫真正的 PATH。

use std::sync::atomic::AtomicBool;

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    KEY_SET_VALUE, REG_BINARY, REG_EXPAND_SZ, REG_VALUE_TYPE, RegSetValueExW,
};
use windows::core::HSTRING;

use super::*;
use crate::env::testing::{fake_exe, hkcu_key_exists, manifest_for, write_installer};
use crate::install::tests::{APP_ID, Setup, look};
use crate::install::{Hooks, InstallReport, install, install_with, prepare_test_env};
use crate::journal::{Op, RegRoot, RegValue, Run};
use crate::ops::registry;
use crate::uninstall;

const CLI: &str = "cli.exe";
const DEEP: &str = "tools/bin/cli.exe";
/// 安裝前就有的內容，含有空的項目和 `%變數%`。
const BEFORE: &str = r"C:\t\A;%SystemRoot%\t;;C:\t\B";

/// 重寫安裝檔。
fn pack(s: &Setup, version: &str, path_exe: Option<&str>) {
    let mut files: Vec<(&str, &[u8])> = s
        .files
        .iter()
        .map(|(p, d)| (p.as_str(), d.as_slice()))
        .collect();
    files.push((CLI, b"MZ-cli"));
    files.push((DEEP, b"MZ-deep-cli"));
    let mut manifest = manifest_for(&files);
    manifest.app_version = version.into();
    manifest.path_exe = path_exe.map(Into::into);
    let contents: Vec<&[u8]> = files.iter().map(|(_, d)| *d).collect();
    write_installer(
        &s.exe,
        &fake_exe(),
        &manifest,
        &contents,
        payload::Codec::Xz,
    );
}

/// 打包指定的版本和設定，然後安裝。
#[track_caller]
fn put(s: &Setup, version: &str, path_exe: Option<&str>) -> InstallReport {
    pack(s, version, path_exe);
    install(s.env(), &s.exe, &s.dir).unwrap_or_else(|e| panic!("{version}：{e:?}"))
}

fn go(s: &Setup, hooks: &Hooks, cancel: &AtomicBool) -> Result<InstallReport, InstallError> {
    install_with(
        s.env(),
        &s.exe,
        &s.dir,
        hooks,
        &mut |_| {},
        &mut |_| {},
        cancel,
    )
}

#[track_caller]
fn remove_app(s: &Setup) {
    let journal = s.udir().join(journal::FILE_NAME);
    let r = uninstall::uninstall(s.env(), &journal).unwrap();
    assert!(r.report.is_clean(), "{r:?}");
}

fn key(s: &Setup) -> &str {
    let key = &s.env().path_key;
    assert!(key.starts_with(&s.t.reg_root));
    key
}

fn sz(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// 建立 `Environment` 機碼，並寫入 `Path`。
fn set_raw(s: &Setup, kind: REG_VALUE_TYPE, data: &[u8]) {
    prepare_test_env(s.env(), &s.t.reg_root).unwrap();
    let k = registry::open(RegRoot::Hkcu, key(s), KEY_SET_VALUE)
        .unwrap()
        .expect("測試機碼不見了");
    // SAFETY: k 是開著的測試機碼；資料是自己的切片。
    let err = unsafe { RegSetValueExW(k.raw(), &HSTRING::from("Path"), None, kind, Some(data)) };
    assert_eq!(err, ERROR_SUCCESS);
}

fn set(s: &Setup, text: &str) {
    set_raw(s, REG_EXPAND_SZ, &sz(text));
}

fn value(s: &Setup) -> Option<RegValue> {
    registry::read_value(RegRoot::Hkcu, key(s), "Path").unwrap()
}

/// `Path` 的類型是 `REG_EXPAND_SZ`，原始資料是 `text` 加一個 NUL。
#[track_caller]
fn expect(s: &Setup, text: &str) {
    assert_eq!(
        value(s),
        Some(RegValue {
            kind: REG_EXPAND_SZ.0,
            data: sz(text),
        }),
        "應該是 {text:?}"
    );
}

fn top(s: &Setup) -> String {
    s.dir.display().to_string()
}

fn deep(s: &Setup) -> String {
    s.dir.join("tools").join("bin").display().to_string()
}

fn runs(s: &Setup) -> Vec<Run> {
    journal::read(&s.udir().join(journal::FILE_NAME)).unwrap()
}

/// 這一段日誌裡的 PATH 項目。
fn path_ops(run: &Run) -> Vec<&Op> {
    run.ops
        .iter()
        .filter(|op| matches!(op, Op::AddPathEntry { .. } | Op::RemovePathEntry { .. }))
        .collect()
}

#[test]
fn 沒有設定就不碰() {
    let s = Setup::new();
    put(&s, "1.0.0", None);
    assert!(!hkcu_key_exists(key(&s)));
    assert!(path_ops(&runs(&s)[0]).is_empty());
    put(&s, "1.1.0", None);
    assert!(!hkcu_key_exists(key(&s)));
}

#[test]
fn 全新安裝加入再解除安裝() {
    for all_users in [false, true] {
        for path_exe in [CLI, DEEP] {
            for initial in [Some(BEFORE), None] {
                let s = if all_users {
                    Setup::all_users()
                } else {
                    Setup::new()
                };
                match initial {
                    Some(text) => set(&s, text),
                    None => prepare_test_env(s.env(), &s.t.reg_root).unwrap(),
                }
                let old = value(&s);
                put(&s, "1.0.0", Some(path_exe));
                let dir = if path_exe == CLI { top(&s) } else { deep(&s) };
                match initial {
                    Some(text) => expect(&s, &format!("{text};{dir}")),
                    None => expect(&s, &dir),
                }
                remove_app(&s);
                assert_eq!(value(&s), old, "{all_users} {path_exe} {initial:?}");
            }
        }
    }
}

#[test]
fn 原本就有的項目不動() {
    let s = Setup::new();
    let text = format!(r"C:\t\A;{};C:\t\B", top(&s));
    set(&s, &text);
    put(&s, "1.0.0", Some(CLI));
    expect(&s, &text);
    assert!(path_ops(&runs(&s)[0]).is_empty());
    remove_app(&s);
    expect(&s, &text);
}

#[test]
fn 路徑含有不安全的字元就略過() {
    for name in ["Foo;Bar", "Foo%Bar"] {
        let mut s = Setup::new();
        s.dir = s.env().programs_dir.join(name);
        set(&s, BEFORE);
        pack(&s, "1.0.0", Some(CLI));
        let mut lines = Vec::new();
        install_with(
            s.env(),
            &s.exe,
            &s.dir,
            &Hooks::default(),
            &mut |line| lines.push(line.to_string()),
            &mut |_| {},
            &AtomicBool::new(false),
        )
        .unwrap_or_else(|e| panic!("{name}：{e:?}"));
        expect(&s, BEFORE);
        assert!(path_ops(&runs(&s)[0]).is_empty());
        assert!(
            lines
                .iter()
                .any(|l| l == "安裝資料夾的路徑含有無法加進 PATH 的字元，沒有加進 PATH"),
            "{lines:?}"
        );
    }
}

#[test]
fn 無法處理的_path_會讓安裝回滾() {
    let s = Setup::new();
    pack(&s, "1.0.0", Some(CLI));
    set_raw(&s, REG_BINARY, &[1, 2, 3]);
    let before = look(&s);
    match install(s.env(), &s.exe, &s.dir) {
        Err(InstallError::RolledBack { cause, report }) => {
            assert!(report.is_clean());
            assert!(
                matches!(*cause, InstallError::Step { step, .. } if step == "修改 PATH"),
                "{cause:?}"
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(!s.marker());
    assert_eq!(look(&s), before);
}

#[test]
fn 更新時不變() {
    let s = Setup::new();
    set(&s, BEFORE);
    put(&s, "1.0.0", Some(CLI));
    let installed = value(&s);
    put(&s, "1.1.0", Some(CLI));
    assert_eq!(value(&s), installed);
    assert!(path_ops(&runs(&s)[1]).is_empty());

    set_raw(&s, REG_BINARY, &[1, 2, 3]);
    let broken = value(&s);
    put(&s, "1.2.0", Some(CLI));
    assert_eq!(value(&s), broken);
    assert!(path_ops(&runs(&s)[2]).is_empty());
}

#[test]
fn 更新換了資料夾() {
    let s = Setup::new();
    set(&s, BEFORE);
    put(&s, "1.0.0", Some(CLI));
    put(&s, "1.1.0", Some(DEEP));
    expect(&s, &format!("{BEFORE};{}", deep(&s)));
    remove_app(&s);
    expect(&s, BEFORE);
}

#[test]
fn 更新取消設定() {
    let s = Setup::new();
    set(&s, BEFORE);
    put(&s, "1.0.0", Some(CLI));
    put(&s, "1.1.0", None);
    expect(&s, BEFORE);
    remove_app(&s);
    expect(&s, BEFORE);
}

#[test]
fn 更新才開始設定() {
    let s = Setup::new();
    set(&s, BEFORE);
    put(&s, "1.0.0", None);
    expect(&s, BEFORE);
    put(&s, "1.1.0", Some(CLI));
    expect(&s, &format!("{BEFORE};{}", top(&s)));
    remove_app(&s);
    expect(&s, BEFORE);
}

/// 安裝 1.1.0 之後，模擬使用者自己移除 PATH 的項目。
fn installed_then_removed() -> Setup {
    let s = Setup::new();
    set(&s, BEFORE);
    put(&s, "1.1.0", Some(CLI));
    set(&s, BEFORE);
    s
}

#[test]
fn 使用者移除後更新和降版不加() {
    let s = installed_then_removed();
    put(&s, "1.2.0", Some(CLI));
    expect(&s, BEFORE);
    put(&s, "1.0.0", Some(CLI));
    expect(&s, BEFORE);
}

#[test]
fn 使用者移除後更新並換了資料夾也不加() {
    let s = installed_then_removed();
    put(&s, "1.2.0", Some(DEEP));
    expect(&s, BEFORE);
    assert!(path_ops(&runs(&s)[1]).is_empty());
}

#[test]
fn 使用者移除後重新安裝會加() {
    for path_exe in [CLI, DEEP] {
        let s = installed_then_removed();
        put(&s, "1.1.0", Some(path_exe));
        let dir = if path_exe == CLI { top(&s) } else { deep(&s) };
        expect(&s, &format!("{BEFORE};{dir}"));
        remove_app(&s);
        expect(&s, BEFORE);
    }
}

#[test]
fn 取消設定時_path_無法處理也能更新() {
    let s = Setup::new();
    set(&s, BEFORE);
    put(&s, "1.0.0", Some(CLI));
    set_raw(&s, REG_BINARY, &[1, 2, 3]);
    let broken = value(&s);
    put(&s, "1.1.0", None);
    assert_eq!(value(&s), broken);
    assert!(path_ops(&runs(&s)[1]).is_empty());
}

/// 裝好 1.0.0 之後，把本程式的項目移到中間。回傳這時的內容。
fn installed_in_middle() -> (Setup, String) {
    let s = Setup::new();
    set(&s, BEFORE);
    put(&s, "1.0.0", Some(CLI));
    let text = format!(r"C:\t\A;{};C:\t\B", top(&s));
    set(&s, &text);
    (s, text)
}

#[test]
fn 升級失敗會恢復原本的_path() {
    for point in ["after_path", "before_commit"] {
        for new in [Some(DEEP), None] {
            let (s, text) = installed_in_middle();
            pack(&s, "1.1.0", new);
            let hooks = Hooks {
                fail_point: Some(point),
                ..Hooks::default()
            };
            match go(&s, &hooks, &AtomicBool::new(false)) {
                Err(InstallError::RolledBack { report, .. }) => {
                    assert!(report.is_clean(), "{point} {new:?}")
                }
                other => panic!("{point} {new:?}：{other:?}"),
            }
            expect(&s, &text);
        }
    }
}

#[test]
fn 取消安裝會恢復() {
    for upgrade in [false, true] {
        let s = Setup::new();
        set(&s, BEFORE);
        let mut want = BEFORE.to_string();
        if upgrade {
            put(&s, "1.0.0", Some(CLI));
            want = format!("{BEFORE};{}", top(&s));
        }
        pack(&s, "1.1.0", Some(DEEP));
        let hooks = Hooks {
            cancel_at: Some("after_path"),
            ..Hooks::default()
        };
        let err = go(&s, &hooks, &AtomicBool::new(false)).unwrap_err();
        assert!(err.is_cancelled(), "{upgrade}：{err:?}");
        expect(&s, &want);
    }
}

#[test]
fn 當機後再次執行會恢復() {
    for upgrade in [false, true] {
        let s = Setup::new();
        set(&s, BEFORE);
        if upgrade {
            put(&s, "1.0.0", Some(CLI));
        }
        pack(&s, "1.1.0", Some(DEEP));
        let hooks = Hooks {
            fail_point: Some("after_path"),
            crash: true,
            ..Hooks::default()
        };
        assert!(go(&s, &hooks, &AtomicBool::new(false)).is_err());
        assert!(s.marker());
        expect(&s, &format!("{BEFORE};{}", deep(&s)));

        let report = install(s.env(), &s.exe, &s.dir).unwrap();
        assert!(report.previous_cleanup.is_some(), "{upgrade}");
        expect(&s, &format!("{BEFORE};{}", deep(&s)));
    }
}

#[test]
fn 多次更新後解除安裝() {
    for initial in [Some(BEFORE), None] {
        let s = Setup::new();
        match initial {
            Some(text) => set(&s, text),
            None => prepare_test_env(s.env(), &s.t.reg_root).unwrap(),
        }
        let old = value(&s);
        put(&s, "1.0.0", Some(CLI));
        put(&s, "1.1.0", Some(DEEP));
        put(&s, "1.2.0", None);
        put(&s, "1.3.0", Some(CLI));
        match initial {
            Some(text) => expect(&s, &format!("{text};{}", top(&s))),
            None => expect(&s, &top(&s)),
        }
        remove_app(&s);
        assert_eq!(value(&s), old, "{initial:?}");
    }
}

#[test]
fn 解除安裝保留後來加入的項目() {
    let s = Setup::new();
    set(&s, BEFORE);
    put(&s, "1.0.0", Some(CLI));
    set(&s, &format!(r"C:\t\front;{BEFORE};{};C:\t\back", top(&s)));
    remove_app(&s);
    expect(&s, &format!(r"C:\t\front;{BEFORE};C:\t\back"));
}

#[test]
fn 準備測試環境時建立_path_key() {
    let s = Setup::new();
    for env in [&s.t.env, &s.t.env_all_users] {
        assert!(!hkcu_key_exists(&env.path_key));
        prepare_test_env(env, &s.t.reg_root).unwrap();
        assert!(hkcu_key_exists(&env.path_key));

        let mut outside = env.clone();
        outside.path_key = format!(r"Software\DewTest\outside-{APP_ID}\Environment");
        let err = prepare_test_env(&outside, &s.t.reg_root).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(!hkcu_key_exists(&outside.path_key));
    }
}
