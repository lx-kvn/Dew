//! 安裝流程處理檔案關聯的測試。決定做法的部分以純函式測試，其他情境實際執行安裝。
//!
//! 全部使用 `TestEnv`，檔案關聯寫在測試機碼底下，不讀寫真正的 `Software\Classes`。

use std::cell::Cell;
use std::sync::atomic::AtomicBool;

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, KEY_WRITE, REG_OPTION_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegSetValueExW,
};
use windows::core::HSTRING;

use super::*;
use crate::env::testing::{fake_exe, hkcu_key_exists, manifest_for, write_installer};
use crate::install::tests::{APP_ID, RegTree, Setup, reg_snapshot};
use crate::install::{Hooks, InstallReport, install_with};
use crate::journal::{Op, RegRoot, Run};
use crate::ops::registry;
use crate::uninstall;

// ---- 決定做法（純函式） ----

const EXE: &str = r"C:\x\app.exe";
const OTHER_EXE: &str = r"C:\x\other.exe";

fn old_prog(name: &str, exe: &str) -> Old {
    Old {
        prog: Some((name.into(), exe.into())),
        supported: Vec::new(),
    }
}

fn old_supported(exe: &str) -> Old {
    Old {
        prog: None,
        supported: vec![exe.into()],
    }
}

/// 呼叫 [`decide`]。`handler`、`registered` 是 `None` 時表示不應該呼叫它。
#[track_caller]
fn choose(
    old: &Old,
    new: Option<(&str, &str)>,
    reinstall: bool,
    handler: Option<Handler>,
    registered: Option<bool>,
) -> Action {
    let asked_handler = Cell::new(false);
    let asked_registered = Cell::new(false);
    let action = decide(
        old,
        new.map(|(n, e)| (n, Path::new(e))),
        reinstall,
        || {
            asked_handler.set(true);
            Ok(handler.expect("不應該呼叫 handler"))
        },
        |_, _| {
            asked_registered.set(true);
            Ok(registered.expect("不應該呼叫 is_registered"))
        },
    )
    .unwrap();
    assert_eq!(asked_handler.get(), handler.is_some(), "handler");
    assert_eq!(asked_registered.get(), registered.is_some(), "registered");
    action
}

#[test]
fn 決定做法的每一列() {
    use Action::*;
    use Handler::Other;
    let none = Old::default();
    let new = Some(("n", EXE));
    // 舊版沒有登錄。
    for reinstall in [false, true] {
        let a = choose(&none, new, reinstall, Some(Handler::None), None);
        assert_eq!(a, Register(Kind::ProgId));
        let a = choose(&none, new, reinstall, Some(Other), None);
        assert_eq!(a, Register(Kind::Supported));
    }
    // ProgID，名稱和 exe 相同（路徑不分大小寫）。
    let old = old_prog("n", r"C:\X\APP.EXE");
    assert_eq!(choose(&old, new, false, None, None), Keep);
    assert_eq!(choose(&old, new, true, None, Some(true)), Keep);
    let a = choose(&old, new, true, Some(Handler::None), Some(false));
    assert_eq!(a, ReplaceProgId(Kind::ProgId));
    let a = choose(&old, new, true, Some(Other), Some(false));
    assert_eq!(a, ReplaceProgId(Kind::Supported));
    // 名稱或 exe 不同。
    for reinstall in [false, true] {
        for old in [old_prog("舊", EXE), old_prog("n", OTHER_EXE)] {
            let a = choose(&old, new, reinstall, None, None);
            assert_eq!(a, ReplaceProgId(Kind::ProgId));
        }
        // 名稱要完全相同。
        let a = choose(&old_prog("N", EXE), new, reinstall, None, None);
        assert_eq!(a, ReplaceProgId(Kind::ProgId));
    }
    // SupportedTypes。
    let old = old_supported(EXE);
    assert_eq!(choose(&old, new, false, None, None), Keep);
    assert_eq!(choose(&old, new, true, Some(Other), None), Repair);
    let a = choose(&old, new, true, Some(Handler::None), None);
    assert_eq!(a, ReplaceSupported(Kind::ProgId));
    for reinstall in [false, true] {
        let old = old_supported(OTHER_EXE);
        let a = choose(&old, new, reinstall, Some(Other), None);
        assert_eq!(a, ReplaceSupported(Kind::Supported));
        let a = choose(&old, new, reinstall, Some(Handler::None), None);
        assert_eq!(a, ReplaceSupported(Kind::ProgId));
    }
    // 這次不登錄。
    for old in [none, old_prog("n", EXE), old_supported(EXE)] {
        assert_eq!(choose(&old, None, false, None, None), Remove);
    }
}

#[test]
fn 兩種登錄都有時以_prog_id_的列處理並移除_supported_types() {
    let both = Old {
        prog: Some(("n".into(), EXE.into())),
        supported: vec![EXE.into()],
    };
    let a = choose(&both, Some(("n", EXE)), false, None, None);
    assert_eq!(a, Action::Keep);
    assert!(a.removes_supported(&both));
    assert!(!Action::Keep.uses_command(&both));
    assert!(Action::Keep.uses_command(&old_supported(EXE)));
    assert!(!Action::Keep.removes_supported(&old_supported(EXE)));
}

#[test]
fn 判斷失敗時傳回錯誤() {
    let fail = || Err(io::Error::other("失敗"));
    let new = Some(("n", Path::new(EXE)));
    assert!(decide(&Old::default(), new, false, fail, |_, _| Ok(true)).is_err());
    let old = old_prog("n", EXE);
    let registered = |_: &str, _: &Path| Err(io::Error::other("失敗"));
    assert!(decide(&old, new, true, fail, registered).is_err());
}

#[test]
fn 沒有設定名稱時的預設名稱和沿用舊版的名稱() {
    assert_eq!(default_type_name("haze", Lang::ZhTw), "HAZE 檔案");
    assert_eq!(default_type_name("haze", Lang::ZhCn), "HAZE 文件");
    assert_eq!(default_type_name("haze", Lang::En), "HAZE File");
    assert_eq!(default_type_name("haze", Lang::Ja), "HAZE ファイル");

    // 改變語言之後升級，名稱不變，因此決定的做法是不更動。
    let old = old_prog("HAZE 檔案", EXE);
    let name = type_name(None, &old, "haze", Lang::En);
    assert_eq!(name, "HAZE 檔案");
    let a = choose(&old, Some((&name, EXE)), false, None, None);
    assert_eq!(a, Action::Keep);
    assert_eq!(type_name(Some("自訂"), &old, "haze", Lang::En), "自訂");
    let fresh = type_name(None, &Old::default(), "haze", Lang::En);
    assert_eq!(fresh, "HAZE File");
}

// ---- 實際安裝 ----

const OTHER: &str = "other.exe";
const SUB: &str = "sub/app.exe";
const MAIN: &str = "app.exe";
const COMMAND_APP: &str = r"Applications\app.exe\shell\open\command";

/// 一個版本的內容。
#[derive(Clone, Copy)]
struct Version {
    version: &'static str,
    types: &'static [(&'static str, Option<&'static str>)],
    main: &'static str,
}

const fn v(
    version: &'static str,
    types: &'static [(&'static str, Option<&'static str>)],
) -> Version {
    Version {
        version,
        types,
        main: MAIN,
    }
}

/// `foo` 沒有其他 App，`bar` 有（見 [`setup`]）。
const BOTH: &[(&str, Option<&str>)] = &[("foo", Some("Foo 檔案")), ("bar", None)];

fn pack(s: &Setup, version: Version) {
    let mut files: Vec<(&str, &[u8])> = s
        .files
        .iter()
        .map(|(p, d)| (p.as_str(), d.as_slice()))
        .collect();
    files.push((OTHER, b"MZ-other"));
    files.push((SUB, b"MZ-sub"));
    let mut manifest = manifest_for(&files);
    manifest.app_version = version.version.into();
    manifest.main_exe = version.main.into();
    manifest.file_types = version
        .types
        .iter()
        .map(|(ext, name)| payload::FileType {
            ext: (*ext).into(),
            name: name.map(Into::into),
        })
        .collect();
    let contents: Vec<&[u8]> = files.iter().map(|(_, d)| *d).collect();
    write_installer(
        &s.exe,
        &fake_exe(),
        &manifest,
        &contents,
        payload::Codec::Xz,
    );
}

fn go(s: &Setup, hooks: &Hooks, lines: &mut Vec<String>) -> Result<InstallReport, InstallError> {
    install_with(
        s.env(),
        &s.exe,
        &s.dir,
        hooks,
        &mut |line| lines.push(line.to_string()),
        &mut |_| {},
        &AtomicBool::new(false),
    )
}

/// 打包並安裝指定的版本，傳回安裝的記錄。
#[track_caller]
fn put(s: &Setup, version: Version) -> Vec<String> {
    pack(s, version);
    let mut lines = Vec::new();
    go(s, &Hooks::default(), &mut lines).unwrap_or_else(|e| panic!("{}：{e:?}", version.version));
    lines
}

#[track_caller]
fn remove_app(s: &Setup) {
    let journal = s.udir().join(journal::FILE_NAME);
    let r = uninstall::uninstall(s.env(), &journal).unwrap();
    assert!(r.report.is_clean(), "{r:?}");
}

/// 測試機碼底下的完整路徑。`classes` 是某一個範圍的 Classes 機碼。
fn path(s: &Setup, classes: &str, sub: &str) -> String {
    let key = format!(r"{classes}\{sub}");
    assert!(key.starts_with(&s.t.reg_root));
    key
}

/// 這次安裝寫入的 Classes 底下的路徑。
fn own(s: &Setup, sub: &str) -> String {
    path(s, &s.env().classes_key, sub)
}

fn set_at(key: &str, name: &str, text: &str) {
    registry::create_key(RegRoot::Hkcu, key).unwrap();
    let k = registry::open(RegRoot::Hkcu, key, KEY_SET_VALUE)
        .unwrap()
        .unwrap();
    let data: Vec<u8> = text
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    // SAFETY: k 是開著的測試機碼；資料是自己的切片。
    let err = unsafe { RegSetValueExW(k.raw(), &HSTRING::from(name), None, REG_SZ, Some(&data)) };
    assert_eq!(err, ERROR_SUCCESS);
}

fn text(s: &Setup, sub: &str, name: &str) -> Option<String> {
    registry::read_value(RegRoot::Hkcu, &own(s, sub), name)
        .unwrap()
        .map(|v| {
            let units: Vec<u16> = v
                .data
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .take_while(|&u| u != 0)
                .collect();
            String::from_utf16(&units).unwrap()
        })
}

fn delete(s: &Setup, sub: &str, name: &str) {
    assert!(registry::delete_value(RegRoot::Hkcu, &own(s, sub), name).unwrap());
}

fn prog(ext: &str) -> String {
    format!("Dew.{APP_ID}.{ext}")
}

fn listed(s: &Setup, ext: &str) -> bool {
    text(s, &format!(r".{ext}\OpenWithProgids"), &prog(ext)).is_some()
}

fn supported(s: &Setup, exe: &str, ext: &str) -> bool {
    text(
        s,
        &format!(r"Applications\{exe}\SupportedTypes"),
        &format!(".{ext}"),
    )
    .is_some()
}

fn command_of(s: &Setup, main: &str) -> String {
    let exe: PathBuf = s.dir.join(main).components().collect();
    format!("\"{}\" \"%1\"", exe.display())
}

/// 讓 `ext` 有另一個 App。寫在目前使用者的位置。
fn other_app(s: &Setup, ext: &str) {
    let classes = s.t.env.classes_key.clone();
    set_at(&path(s, &classes, "Other.Type"), "", "其他");
    set_at(
        &path(s, &classes, &format!(r".{ext}\OpenWithProgids")),
        "Other.Type",
        "",
    );
}

/// 建立正式環境一定有的機碼。`Applications` 由各個 App 共用，還原時不刪除，也先建立。
fn prepare(s: &Setup) {
    for classes in [&s.t.env.classes_key, &s.t.env_all_users.classes_key] {
        registry::create_key(RegRoot::Hkcu, &path(s, classes, "Applications")).unwrap();
    }
}

/// 兩個範圍的 Classes 都建好，`bar` 已經有其他 App。
fn setup() -> Setup {
    let s = Setup::new();
    prepare(&s);
    other_app(&s, "bar");
    s
}

fn snapshot(s: &Setup) -> [RegTree; 2] {
    [
        reg_snapshot(s, &s.t.env.classes_key),
        reg_snapshot(s, &s.t.env_all_users.classes_key),
    ]
}

fn runs(s: &Setup) -> Vec<Run> {
    journal::read(&s.udir().join(journal::FILE_NAME)).unwrap()
}

/// 這一段日誌裡檔案關聯項目的名稱。
fn file_ops(run: &Run) -> Vec<&'static str> {
    run.ops
        .iter()
        .filter(|op| {
            matches!(
                op,
                Op::AddFileType { .. }
                    | Op::RemoveFileType { .. }
                    | Op::AddAppCommand { .. }
                    | Op::RemoveAppCommand { .. }
                    | Op::AddSupportedType { .. }
                    | Op::RemoveSupportedType { .. }
            )
        })
        .map(Op::name)
        .collect()
}

fn last_ops(s: &Setup) -> Vec<&'static str> {
    file_ops(runs(s).last().unwrap())
}

#[track_caller]
fn has_line(lines: &[String], line: &str) {
    assert!(lines.iter().any(|l| l == line), "{line:?}：{lines:?}");
}

#[test]
fn 全新安裝的兩種登錄和解除安裝() {
    for all_users in [false, true] {
        let s = if all_users {
            Setup::all_users()
        } else {
            Setup::new()
        };
        prepare(&s);
        other_app(&s, "bar");
        let before = snapshot(&s);
        let lines = put(&s, v("1.0.0", BOTH));

        assert_eq!(text(&s, &prog("foo"), "").as_deref(), Some("Foo 檔案"));
        let cmd = format!(r"{}\shell\open\command", prog("foo"));
        assert_eq!(text(&s, &cmd, ""), Some(command_of(&s, MAIN)));
        assert!(listed(&s, "foo"));
        assert!(!hkcu_key_exists(&own(&s, &prog("bar"))));
        assert!(!listed(&s, "bar"));
        assert!(supported(&s, MAIN, "bar"));
        assert!(!supported(&s, MAIN, "foo"));
        assert_eq!(text(&s, COMMAND_APP, ""), Some(command_of(&s, MAIN)));
        assert_eq!(
            last_ops(&s),
            ["add_file_type", "add_app_command", "add_supported_type"]
        );
        has_line(&lines, ".foo：已登錄，按兩下時使用這個程式開啟");
        has_line(&lines, ".bar：已加入「開啟檔案」的清單");
        // 所有使用者範圍寫在 `Machine\Classes`，目前使用者的位置不變。
        if all_users {
            assert_eq!(snapshot(&s)[0], before[0]);
        }

        remove_app(&s);
        assert_eq!(snapshot(&s), before, "{all_users}");
    }
}

#[test]
fn 沒有設定名稱時使用預設名稱() {
    let s = setup();
    put(&s, v("1.0.0", &[("haze", None)]));
    assert_eq!(
        text(&s, &prog("haze"), ""),
        Some(default_type_name("haze", Lang::system()))
    );
}

#[test]
fn 沒有_file_types_時沒有新的項目() {
    let s = setup();
    let before = snapshot(&s);
    let lines = put(&s, v("1.0.0", &[]));
    put(&s, v("1.1.0", &[]));
    assert_eq!(snapshot(&s), before);
    assert!(runs(&s).iter().all(|r| file_ops(r).is_empty()));
    has_line(&lines, UNCHANGED);
}

/// 使用者對已經登錄的內容做的修改。
const USER_EDITS: [&str; 4] = ["prog_id", "list", "supported", "command"];

fn edit(s: &Setup, what: &str) {
    match what {
        "prog_id" => {
            let p = prog("foo");
            delete(s, r".foo\OpenWithProgids", &p);
            for sub in [
                format!(r"{p}\shell\open\command"),
                format!(r"{p}\shell\open"),
                format!(r"{p}\shell"),
                format!(r"{p}\DefaultIcon"),
                p,
            ] {
                let _ = registry::delete_value(RegRoot::Hkcu, &own(s, &sub), "").unwrap();
                registry::delete_key_if_empty(RegRoot::Hkcu, &own(s, &sub)).unwrap();
            }
        }
        "list" => delete(s, r".foo\OpenWithProgids", &prog("foo")),
        // 空的機碼一併移除，還原時本來就會刪除 Dew 寫入之後留下的空機碼。
        "supported" => {
            let key = r"Applications\app.exe\SupportedTypes";
            delete(s, key, ".bar");
            registry::delete_key_if_empty(RegRoot::Hkcu, &own(s, key)).unwrap();
        }
        "command" => set_at(
            &own(s, &format!(r"{}\shell\open\command", prog("foo"))),
            "",
            "user.exe \"%1\"",
        ),
        _ => unreachable!(),
    }
}

#[test]
fn 一般升級和降版設定不變時不修改() {
    for what in USER_EDITS {
        for version in ["1.1.0", "0.9.0"] {
            let s = setup();
            put(&s, v("1.0.0", BOTH));
            edit(&s, what);
            let edited = snapshot(&s);
            put(&s, v(version, BOTH));
            assert_eq!(snapshot(&s), edited, "{what} {version}");
            assert!(last_ops(&s).is_empty(), "{what} {version}");
        }
    }
}

#[test]
fn 重新安裝恢復內容_完整時不寫日誌() {
    let s = setup();
    put(&s, v("1.0.0", BOTH));
    let installed = snapshot(&s);
    put(&s, v("1.0.0", BOTH));
    assert!(last_ops(&s).is_empty());
    assert_eq!(snapshot(&s), installed);
    for what in USER_EDITS {
        edit(&s, what);
        put(&s, v("1.0.0", BOTH));
        assert_eq!(snapshot(&s), installed, "{what}");
        assert!(!last_ops(&s).is_empty(), "{what}");
    }
}

#[test]
fn 重新安裝時其他_app_已經移除_改用_prog_id() {
    let s = setup();
    put(&s, v("1.0.0", BOTH));
    delete(&s, r".bar\OpenWithProgids", "Other.Type");
    put(&s, v("1.0.0", BOTH));
    assert!(listed(&s, "bar"));
    assert!(!supported(&s, MAIN, "bar"));
    // 已經沒有副檔名使用 SupportedTypes，所以命令一併移除。
    assert!(!hkcu_key_exists(&own(&s, r"Applications\app.exe")));
    assert_eq!(
        last_ops(&s),
        [
            "remove_supported_type",
            "remove_app_command",
            "add_file_type"
        ]
    );
}

#[test]
fn 升級時增加_移除副檔名和改變名稱() {
    let s = setup();
    let empty = snapshot(&s);
    put(&s, v("1.0.0", &[("foo", Some("舊"))]));
    put(
        &s,
        v(
            "1.1.0",
            &[("foo", Some("舊")), ("bar", None), ("baz", None)],
        ),
    );
    assert!(supported(&s, MAIN, "bar"));
    assert!(listed(&s, "baz"));
    assert_eq!(
        last_ops(&s),
        ["add_app_command", "add_supported_type", "add_file_type"]
    );

    // 之後才出現的其他 App 不改變已經以 ProgID 登錄的副檔名。
    other_app(&s, "foo");
    let lines = put(&s, v("1.2.0", &[("foo", Some("新"))]));
    assert_eq!(text(&s, &prog("foo"), "").as_deref(), Some("新"));
    assert!(listed(&s, "foo"));
    assert!(!hkcu_key_exists(&own(&s, &prog("baz"))));
    assert!(!hkcu_key_exists(&own(&s, r"Applications\app.exe")));
    assert_eq!(
        last_ops(&s),
        [
            "remove_supported_type",
            "remove_app_command",
            "remove_file_type",
            "add_file_type",
            "remove_file_type"
        ]
    );
    has_line(&lines, ".bar：已移除舊的登錄");
    has_line(&lines, ".baz：已移除舊的登錄");

    remove_app(&s);
    let classes = &s.t.env.classes_key;
    registry::delete_value(
        RegRoot::Hkcu,
        &path(&s, classes, r".foo\OpenWithProgids"),
        "Other.Type",
    )
    .unwrap();
    for sub in [r".foo\OpenWithProgids", r".foo"] {
        registry::delete_key_if_empty(RegRoot::Hkcu, &path(&s, classes, sub)).unwrap();
    }
    assert_eq!(snapshot(&s), empty);
}

#[test]
fn 主程式改變時兩種登錄都改用新的路徑() {
    for main in [OTHER, SUB] {
        let file = main.rsplit('/').next().unwrap();
        let s = setup();
        let empty = snapshot(&s);
        put(&s, v("1.0.0", BOTH));
        put(
            &s,
            Version {
                main,
                ..v("1.1.0", BOTH)
            },
        );
        let cmd = format!(r"{}\shell\open\command", prog("foo"));
        assert_eq!(text(&s, &cmd, ""), Some(command_of(&s, main)), "{main}");
        assert!(listed(&s, "foo"));
        assert!(supported(&s, file, "bar"), "{main}");
        let app_cmd = format!(r"Applications\{file}\shell\open\command");
        assert_eq!(text(&s, &app_cmd, ""), Some(command_of(&s, main)), "{main}");
        if file != MAIN {
            assert!(!hkcu_key_exists(&own(&s, r"Applications\app.exe")));
        }
        assert_eq!(
            last_ops(&s),
            [
                "remove_supported_type",
                "remove_app_command",
                "remove_file_type",
                "add_file_type",
                "add_app_command",
                "add_supported_type"
            ],
            "{main}"
        );
        remove_app(&s);
        assert_eq!(snapshot(&s), empty, "{main}");
    }
}

#[test]
fn 升級之後才開始設定和取消設定() {
    let s = setup();
    let empty = snapshot(&s);
    put(&s, v("1.0.0", &[]));
    put(&s, v("1.1.0", BOTH));
    assert!(listed(&s, "foo") && supported(&s, MAIN, "bar"));
    put(&s, v("1.2.0", &[]));
    assert!(!listed(&s, "foo") && !supported(&s, MAIN, "bar"));
    assert!(!hkcu_key_exists(&own(&s, r"Applications\app.exe")));
    remove_app(&s);
    assert_eq!(snapshot(&s), empty);
}

#[test]
fn 使用者移除之後改變設定不再登錄_重新安裝才登錄() {
    let s = setup();
    put(&s, v("1.0.0", BOTH));
    edit(&s, "prog_id");
    edit(&s, "supported");
    let renamed: Version = v("1.1.0", &[("foo", Some("新")), ("bar", None)]);
    let lines = put(
        &s,
        Version {
            main: OTHER,
            ..renamed
        },
    );
    assert!(!listed(&s, "foo") && !supported(&s, OTHER, "bar"));
    has_line(&lines, &format!(".foo：{USER_REMOVED}"));
    has_line(&lines, &format!(".bar：{USER_REMOVED}"));
    put(
        &s,
        Version {
            main: OTHER,
            ..renamed
        },
    );
    assert!(listed(&s, "foo") && supported(&s, OTHER, "bar"));
}

#[test]
fn applications_屬於其他_app_時不修改() {
    let s = setup();
    set_at(&own(&s, COMMAND_APP), "", "other.exe \"%1\"");
    let before = snapshot(&s);
    let lines = put(&s, v("1.0.0", &[("bar", None)]));
    assert_eq!(snapshot(&s), before);
    assert!(last_ops(&s).is_empty());
    has_line(&lines, &format!(".bar：{COMMAND_TAKEN}"));
    remove_app(&s);
    assert_eq!(snapshot(&s), before);
}

#[test]
fn 安裝資料夾含有百分號時不登錄() {
    let mut s = setup();
    s.dir = s.env().programs_dir.join("Foo%Bar");
    let before = snapshot(&s);
    let lines = put(&s, v("1.0.0", BOTH));
    assert_eq!(snapshot(&s), before);
    assert!(last_ops(&s).is_empty());
    has_line(&lines, &format!(".foo：{BAD_EXE}"));
    has_line(&lines, &format!(".bar：{BAD_EXE}"));
}

/// 每一種升級的前後版本。`None` 是全新安裝。
fn upgrades() -> Vec<(&'static str, Option<Version>, Version)> {
    let both = v("1.0.0", BOTH);
    vec![
        ("全新安裝", None, both),
        ("設定不變", Some(both), v("1.1.0", BOTH)),
        ("重新安裝", Some(both), both),
        ("增加", Some(v("1.0.0", &[("foo", None)])), v("1.1.0", BOTH)),
        ("移除", Some(both), v("1.1.0", &[("foo", Some("Foo 檔案"))])),
        ("取消設定", Some(both), v("1.1.0", &[])),
        ("開始設定", Some(v("1.0.0", &[])), v("1.1.0", BOTH)),
        (
            "改名",
            Some(both),
            v("1.1.0", &[("foo", Some("新")), ("bar", None)]),
        ),
        (
            "換檔名",
            Some(both),
            Version {
                main: OTHER,
                ..v("1.1.0", BOTH)
            },
        ),
        (
            "換資料夾",
            Some(both),
            Version {
                main: SUB,
                ..v("1.1.0", BOTH)
            },
        ),
    ]
}

#[test]
fn 失敗和取消時恢復升級之前的登錄() {
    for (what, from, to) in upgrades() {
        for point in ["after_file_types", "after_path", "before_commit"] {
            for cancel in [false, true] {
                let s = setup();
                if let Some(from) = from {
                    put(&s, from);
                }
                let before = snapshot(&s);
                pack(&s, to);
                let hooks = if cancel {
                    Hooks {
                        cancel_at: Some(point),
                        ..Hooks::default()
                    }
                } else {
                    Hooks {
                        fail_point: Some(point),
                        ..Hooks::default()
                    }
                };
                match go(&s, &hooks, &mut Vec::new()) {
                    Err(InstallError::RolledBack { cause, report }) => {
                        assert!(report.is_clean(), "{what} {point}");
                        assert_eq!(cause.is_cancelled(), cancel, "{what} {point}");
                    }
                    other => panic!("{what} {point} {cancel}：{other:?}"),
                }
                assert_eq!(snapshot(&s), before, "{what} {point} {cancel}");
            }
        }
    }
}

#[test]
fn 重新安裝修復之後失敗_恢復修復之前的登錄() {
    // 使用者改過命令的情況另外由解除安裝處理，這裡只測試使用者移除的內容。
    for what in ["prog_id", "list", "supported"] {
        let s = setup();
        put(&s, v("1.0.0", BOTH));
        edit(&s, what);
        let before = snapshot(&s);
        let hooks = Hooks {
            fail_point: Some("after_file_types"),
            ..Hooks::default()
        };
        assert!(go(&s, &hooks, &mut Vec::new()).is_err());
        assert_eq!(snapshot(&s), before, "{what}");
    }
}

#[test]
fn 升級兩次之後解除安裝() {
    let s = setup();
    let empty = snapshot(&s);
    put(&s, v("1.0.0", BOTH));
    put(
        &s,
        Version {
            main: SUB,
            ..v("1.1.0", &[("foo", Some("新")), ("baz", None)])
        },
    );
    put(
        &s,
        Version {
            main: OTHER,
            ..v("1.2.0", BOTH)
        },
    );
    remove_app(&s);
    assert_eq!(snapshot(&s), empty);
}

#[test]
fn 日誌寫入失敗時回滾() {
    for from in [None, Some(v("1.0.0", BOTH))] {
        let to = Version {
            main: OTHER,
            ..v("1.1.0", BOTH)
        };
        let mut in_file_types = 0;
        for n in 0.. {
            let s = setup();
            if let Some(from) = from {
                put(&s, from);
            }
            let before = snapshot(&s);
            pack(&s, to);
            let hooks = Hooks {
                fail_record_at: Some(n),
                ..Hooks::default()
            };
            match go(&s, &hooks, &mut Vec::new()) {
                Ok(_) => break,
                Err(InstallError::RolledBack { cause, report }) => {
                    assert!(report.is_clean(), "{n}");
                    if matches!(*cause, InstallError::Step { step, .. } if step == "記檔案關聯")
                    {
                        in_file_types += 1;
                    }
                    assert_eq!(snapshot(&s), before, "{n}");
                }
                Err(other) => panic!("{n}：{other:?}"),
            }
        }
        // 全新安裝有三項；升級有六項。
        assert_eq!(in_file_types, if from.is_none() { 3 } else { 6 });
    }
}

/// 建立揮發性的機碼。它底下不能建立一般的子機碼，因此讀取正常而寫入失敗。
fn create_volatile(s: &Setup, key: &str) {
    assert!(key.starts_with(&s.t.reg_root));
    let mut h = HKEY::default();
    // SAFETY: h 是自己的輸出變數，建立成功後立刻關閉。
    let err = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            None,
            None,
            REG_OPTION_VOLATILE,
            KEY_WRITE,
            None,
            &mut h,
            None,
        )
    };
    assert_eq!(err, ERROR_SUCCESS);
    // SAFETY: 剛開成功的控制代碼。
    let _ = unsafe { RegCloseKey(h) };
}

#[test]
fn 登錄表無法寫入時安裝成功() {
    let s = Setup::new();
    create_volatile(&s, &s.t.env.classes_key);
    // 其他 App 寫在所有使用者的位置。
    let machine = &s.t.env_all_users.classes_key;
    set_at(&path(&s, machine, "Other.Type"), "", "其他");
    set_at(
        &path(&s, machine, r".bar\OpenWithProgids"),
        "Other.Type",
        "",
    );
    let lines = put(&s, v("1.0.0", BOTH));
    for start in [".foo：無法登錄", ".bar：無法寫入開啟命令"] {
        assert!(lines.iter().any(|l| l.starts_with(start)), "{lines:?}");
    }
    assert!(!hkcu_key_exists(&own(&s, &prog("foo"))));
    remove_app(&s);
}
