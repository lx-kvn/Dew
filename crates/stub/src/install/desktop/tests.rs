//! 安裝流程處理桌面捷徑的測試。每個情境都實際執行安裝。
//!
//! 全部使用 `TestEnv`，桌面和「開始」功能表都是暫存根目錄底下的資料夾。

use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

use crate::install::tests::{Setup, look};
use crate::install::{Hooks, InstallError, InstallReport, install, install_logged, install_with};
use crate::journal::{self, Op, Run};
use crate::ops::desktop::shortcut_name;
use crate::ops::shortcut::{link_target, shortcut_path};
use crate::uninstall;

const APP: &str = "測試程式";

/// 有兩個可以當主程式的檔案。桌面資料夾已經建立。
fn setup() -> Setup {
    let s = without_desktop();
    fs::create_dir_all(desktop(&s)).unwrap();
    s
}

fn without_desktop() -> Setup {
    Setup::with_files(vec![
        ("app.exe".to_string(), b"MZ-main".to_vec()),
        ("bin/tool.exe".to_string(), b"MZ-tool".to_vec()),
    ])
}

fn desktop(s: &Setup) -> PathBuf {
    s.env().desktop_dir.clone().unwrap()
}

/// 清單目前的主程式。
fn main_exe(s: &Setup) -> PathBuf {
    let mut p = s.dir.clone();
    p.extend(s.files[0].0.split('/'));
    p
}

fn name(s: &Setup) -> &str {
    s.app_name.as_deref().unwrap_or(APP)
}

fn link(s: &Setup) -> PathBuf {
    desktop(s).join(shortcut_name(name(s), &main_exe(s)))
}

fn pack(s: &mut Setup, version: &str, enabled: bool) {
    s.version = version.into();
    s.desktop_shortcut = enabled;
    s.rebuild();
}

/// 執行安裝，回傳記錄中和桌面有關的行。
#[track_caller]
fn run(s: &Setup) -> Vec<String> {
    let mut lines = Vec::new();
    install_logged(s.env(), &s.exe, &s.dir, &mut |l| {
        if l.contains("桌面") {
            lines.push(l.to_string());
        }
    })
    .unwrap_or_else(|e| panic!("{e:?}"));
    lines
}

#[track_caller]
fn put(s: &mut Setup, version: &str, enabled: bool) -> Vec<String> {
    pack(s, version, enabled);
    run(s)
}

fn go(s: &Setup, hooks: &Hooks) -> Result<InstallReport, InstallError> {
    install_with(
        s.env(),
        &s.exe,
        &s.dir,
        hooks,
        &mut |_| {},
        &mut |_| {},
        &AtomicBool::new(false),
    )
}

#[track_caller]
fn remove_app(s: &Setup) {
    let journal = s.udir().join(journal::FILE_NAME);
    let r = uninstall::uninstall(s.env(), &journal).unwrap();
    assert!(r.report.is_clean(), "{r:?}");
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = match fs::read_dir(dir) {
        Ok(entries) => entries
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => Vec::new(),
    };
    v.sort();
    v
}

/// 「開始」功能表只有一個捷徑，名稱是 `app`，指向 `target`。
#[track_caller]
fn start_menu_is(s: &Setup, app: &str, target: &Path) {
    let dir = &s.env().start_menu_dir;
    let want = shortcut_path(dir, app, target);
    let file = want.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(names_in(dir), [file], "「開始」功能表");
    assert_eq!(link_target(&want).unwrap(), target);
}

#[track_caller]
fn start_menu_ok(s: &Setup) {
    start_menu_is(s, name(s), &main_exe(s));
}

/// 桌面只有一個捷徑，名稱是 `app`，指向 `target`。
#[track_caller]
fn desktop_is(s: &Setup, app: &str, target: &Path) {
    let file = shortcut_name(app, target);
    assert_eq!(names_in(&desktop(s)), [file.as_str()], "桌面");
    assert_eq!(link_target(&desktop(s).join(file)).unwrap(), target);
}

#[track_caller]
fn desktop_ok(s: &Setup) {
    desktop_is(s, name(s), &main_exe(s));
}

#[track_caller]
fn desktop_empty(s: &Setup) {
    assert_eq!(names_in(&desktop(s)), Vec::<String>::new(), "桌面");
}

fn runs(s: &Setup) -> Vec<Run> {
    journal::read(&s.udir().join(journal::FILE_NAME)).unwrap()
}

/// 最後一段日誌裡的桌面捷徑項目，格式是 `+檔名` 和 `-檔名`。
fn last_ops(s: &Setup) -> Vec<String> {
    runs(s)
        .last()
        .unwrap()
        .ops
        .iter()
        .filter_map(|op| match op {
            Op::CreateDesktopShortcut { name, .. } => Some(format!("+{name}")),
            Op::RemoveDesktopShortcut { name, .. } => Some(format!("-{name}")),
            _ => None,
        })
        .collect()
}

/// 檔案識別碼、修改時間和內容。
fn stamp(path: &Path) -> (u32, u64, SystemTime, Vec<u8>) {
    let f = fs::File::open(path).unwrap();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: handle 是開著的；info 是自己的輸出變數。
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info) }.unwrap();
    let id = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    (
        info.dwVolumeSerialNumber,
        id,
        f.metadata().unwrap().modified().unwrap(),
        fs::read(path).unwrap(),
    )
}

fn lock(path: &Path) -> fs::File {
    fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .unwrap()
}

/// 讓暫存的桌面資料夾拒絕新增檔案，效果和「受控資料夾存取權」相似。離開範圍時復原。
struct DenyNewFiles(PathBuf);

impl DenyNewFiles {
    fn on(dir: PathBuf) -> DenyNewFiles {
        icacls(&dir, &["/deny", "*S-1-1-0:(WD)"]);
        DenyNewFiles(dir)
    }
}

impl Drop for DenyNewFiles {
    fn drop(&mut self) {
        icacls(&self.0, &["/remove:d", "*S-1-1-0"]);
    }
}

fn icacls(dir: &Path, args: &[&str]) {
    let out = Command::new("icacls")
        .arg(dir)
        .args(args)
        .output()
        .expect("執行 icacls 失敗");
    assert!(out.status.success(), "icacls 失敗：{out:?}");
}

#[test]
fn 全新安裝_沒有設定就不碰() {
    let mut s = setup();
    assert_eq!(put(&mut s, "1.0.0", false), ["桌面捷徑不需要更動"]);
    desktop_empty(&s);
    assert!(last_ops(&s).is_empty());
    start_menu_ok(&s);
    // 沒有桌面時也不讀取桌面，所以記錄相同。
    s.t.env.desktop_dir = None;
    assert_eq!(put(&mut s, "1.1.0", false), ["桌面捷徑不需要更動"]);
    start_menu_ok(&s);
}

#[test]
fn 全新安裝_建立捷徑() {
    let mut s = setup();
    assert_eq!(put(&mut s, "1.0.0", true), ["已建立桌面捷徑"]);
    desktop_ok(&s);
    assert_eq!(last_ops(&s), ["+測試程式.lnk"]);
    start_menu_ok(&s);
}

#[test]
fn 全新安裝_桌面已有同名檔案() {
    let mut s = setup();
    pack(&mut s, "1.0.0", true);
    fs::write(link(&s), b"mine").unwrap();
    assert_eq!(run(&s), ["桌面已經有同名的項目，沒有建立捷徑"]);
    assert_eq!(fs::read(link(&s)).unwrap(), b"mine");
    assert!(last_ops(&s).is_empty());
    start_menu_ok(&s);
}

#[test]
fn 全新安裝_桌面不存在或沒有桌面() {
    for none in [false, true] {
        let mut s = without_desktop();
        let dir = desktop(&s);
        if none {
            s.t.env.desktop_dir = None;
        }
        assert_eq!(
            put(&mut s, "1.0.0", true),
            ["無法使用桌面資料夾，沒有更動桌面捷徑"],
            "{none}"
        );
        assert!(!dir.exists(), "{none}");
        assert!(last_ops(&s).is_empty());
        start_menu_ok(&s);
        remove_app(&s);
    }
}

#[test]
fn 全新安裝_建立失敗照常完成() {
    let mut s = setup();
    pack(&mut s, "1.0.0", true);
    let deny = DenyNewFiles::on(desktop(&s));
    let lines = run(&s);
    drop(deny);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("無法建立桌面捷徑，照常繼續："),
        "{lines:?}"
    );
    desktop_empty(&s);
    assert_eq!(last_ops(&s), ["+測試程式.lnk"]);
    start_menu_ok(&s);
    // 日誌仍然有建立的項目，更新時不再建立。
    assert_eq!(put(&mut s, "1.1.0", true), ["桌面捷徑不需要更動"]);
    desktop_empty(&s);
    remove_app(&s);
}

#[test]
fn 整台電腦範圍使用自己的桌面() {
    let mut s = Setup::all_users();
    let user = s.t.env.desktop_dir.clone().unwrap();
    fs::create_dir_all(&user).unwrap();
    fs::create_dir_all(desktop(&s)).unwrap();
    put(&mut s, "1.0.0", true);
    assert_eq!(desktop(&s), s.t.root.join("Machine").join("Desktop"));
    desktop_ok(&s);
    assert!(names_in(&user).is_empty());
    start_menu_ok(&s);
    remove_app(&s);
    desktop_empty(&s);
}

#[test]
fn 更新時設定相同_捷徑不重新建立() {
    let mut s = setup();
    put(&mut s, "1.0.0", true);
    let before = stamp(&link(&s));
    for version in ["1.1.0", "1.0.0"] {
        assert_eq!(put(&mut s, version, true), ["桌面捷徑不需要更動"]);
        assert_eq!(stamp(&link(&s)), before, "{version}");
        assert!(last_ops(&s).is_empty());
        start_menu_ok(&s);
    }
    // 重新安裝時捷徑還在，同樣不重新建立。
    assert_eq!(
        put(&mut s, "1.0.0", true),
        ["桌面已經有同名的項目，沒有建立捷徑"]
    );
    assert_eq!(stamp(&link(&s)), before);
    assert!(last_ops(&s).is_empty());
    start_menu_ok(&s);
    // 不需要更動時不讀取桌面。
    s.t.env.desktop_dir = None;
    assert_eq!(put(&mut s, "1.2.0", true), ["桌面捷徑不需要更動"]);
}

#[test]
fn 只有大小寫不同視為相同() {
    let mut s = setup();
    s.app_name = Some("Haze".into());
    put(&mut s, "1.0.0", true);
    s.app_name = Some("HAZE".into());
    assert_eq!(put(&mut s, "1.1.0", true), ["桌面捷徑不需要更動"]);
    assert!(last_ops(&s).is_empty());
    assert_eq!(names_in(&desktop(&s)), ["Haze.lnk"]);
    start_menu_ok(&s);
}

#[test]
fn 更新時開啟和關閉設定() {
    let mut s = setup();
    // 1.0.0 的日誌沒有任何桌面捷徑的項目，和舊版寫的日誌相同。
    put(&mut s, "1.0.0", false);
    assert!(last_ops(&s).is_empty());
    assert_eq!(put(&mut s, "1.1.0", true), ["已建立桌面捷徑"]);
    desktop_ok(&s);
    start_menu_ok(&s);
    assert_eq!(put(&mut s, "1.2.0", false), ["已移除舊的桌面捷徑"]);
    desktop_empty(&s);
    assert_eq!(last_ops(&s), ["-測試程式.lnk"]);
    start_menu_ok(&s);
}

/// 安裝 1.1.0 之後，模擬使用者刪除桌面捷徑。
fn installed_then_deleted() -> Setup {
    let mut s = setup();
    put(&mut s, "1.1.0", true);
    fs::remove_file(link(&s)).unwrap();
    s
}

#[test]
fn 使用者刪除後更新和降版不建立_重新安裝才建立() {
    let mut s = installed_then_deleted();
    for version in ["1.2.0", "1.0.0"] {
        assert_eq!(put(&mut s, version, true), ["桌面捷徑不需要更動"]);
        desktop_empty(&s);
        assert!(last_ops(&s).is_empty());
        start_menu_ok(&s);
    }
    assert_eq!(put(&mut s, "1.0.0", true), ["已建立桌面捷徑"]);
    desktop_ok(&s);
    start_menu_ok(&s);
}

#[test]
fn 使用者刪除後關閉設定() {
    let mut s = installed_then_deleted();
    assert_eq!(
        put(&mut s, "1.2.0", false),
        ["使用者已經移除桌面捷徑，沒有再建立"]
    );
    desktop_empty(&s);
    assert!(last_ops(&s).is_empty());
    start_menu_ok(&s);
}

#[test]
fn 名稱改變只留下新的捷徑() {
    let mut s = setup();
    put(&mut s, "1.0.0", true);
    s.app_name = Some("Haze".into());
    assert_eq!(
        put(&mut s, "1.1.0", true),
        ["已移除舊的桌面捷徑", "已建立桌面捷徑"]
    );
    desktop_ok(&s);
    assert_eq!(last_ops(&s), ["-測試程式.lnk", "+Haze.lnk"]);
    start_menu_ok(&s);
}

#[test]
fn 主程式改變時捷徑指向新的主程式() {
    let mut s = setup();
    put(&mut s, "1.0.0", true);
    s.files.swap(0, 1);
    assert_eq!(
        put(&mut s, "1.1.0", true),
        ["已移除舊的桌面捷徑", "已建立桌面捷徑"]
    );
    desktop_ok(&s);
    start_menu_ok(&s);
}

#[test]
fn 名稱改變而且舊捷徑已經刪除() {
    let mut s = installed_then_deleted();
    s.app_name = Some("Haze".into());
    assert_eq!(
        put(&mut s, "1.2.0", true),
        ["使用者已經移除桌面捷徑，沒有再建立"]
    );
    desktop_empty(&s);
    assert!(last_ops(&s).is_empty());
    start_menu_ok(&s);
    assert_eq!(put(&mut s, "1.2.0", true), ["已建立桌面捷徑"]);
    desktop_ok(&s);
    start_menu_ok(&s);
}

#[test]
fn 名稱改變而且新名稱已被使用() {
    let mut s = setup();
    put(&mut s, "1.0.0", true);
    s.app_name = Some("Haze".into());
    pack(&mut s, "1.1.0", true);
    fs::write(link(&s), b"mine").unwrap();
    assert_eq!(
        run(&s),
        ["已移除舊的桌面捷徑", "桌面已經有同名的項目，沒有建立捷徑"]
    );
    assert_eq!(names_in(&desktop(&s)), ["Haze.lnk"]);
    assert_eq!(fs::read(link(&s)).unwrap(), b"mine");
    start_menu_ok(&s);
}

#[test]
fn 更新時沒有桌面() {
    for (enabled, rename) in [(false, false), (true, true)] {
        let mut s = setup();
        put(&mut s, "1.0.0", true);
        let old = link(&s);
        s.t.env.desktop_dir = None;
        if rename {
            s.app_name = Some("Haze".into());
        }
        // 只有一行，代表移除之後沒有接著建立。
        assert_eq!(
            put(&mut s, "1.1.0", enabled),
            ["無法使用桌面資料夾，沒有更動桌面捷徑"],
            "{enabled}"
        );
        assert!(old.is_file());
        assert!(last_ops(&s).is_empty());
        start_menu_ok(&s);
    }
}

#[test]
fn 更新時舊捷徑無法移除() {
    for (enabled, rename) in [(false, false), (true, true)] {
        let mut s = setup();
        put(&mut s, "1.0.0", true);
        let old = link(&s);
        if rename {
            s.app_name = Some("Haze".into());
        }
        pack(&mut s, "1.1.0", enabled);
        let locked = lock(&old);
        let lines = run(&s);
        drop(locked);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].starts_with("無法移除舊的桌面捷徑，照常繼續："),
            "{lines:?}"
        );
        assert_eq!(names_in(&desktop(&s)), ["測試程式.lnk"], "{enabled}");
        assert_eq!(last_ops(&s), ["-測試程式.lnk"]);
        start_menu_ok(&s);
    }
}

#[test]
fn 全新安裝失敗時移除捷徑() {
    for point in ["after_desktop", "after_path", "before_commit"] {
        let mut s = setup();
        pack(&mut s, "1.0.0", true);
        let before = look(&s);
        let hooks = Hooks {
            fail_point: Some(point),
            ..Hooks::default()
        };
        match go(&s, &hooks) {
            Err(InstallError::RolledBack { report, .. }) => assert!(report.is_clean()),
            other => panic!("{point}：{other:?}"),
        }
        desktop_empty(&s);
        assert_eq!(look(&s), before, "{point}");
    }
}

/// 更新的三種情境：建立、移除（同時更換主程式）、更換名稱。
#[derive(Clone, Copy, Debug)]
enum Change {
    Add,
    Remove,
    Rename,
}

const CHANGES: [Change; 3] = [Change::Add, Change::Remove, Change::Rename];

/// 裝好 1.0.0，再把安裝檔換成 1.1.0。
fn ready(change: Change) -> Setup {
    let mut s = setup();
    put(&mut s, "1.0.0", !matches!(change, Change::Add));
    match change {
        Change::Add => pack(&mut s, "1.1.0", true),
        Change::Remove => {
            s.files.swap(0, 1);
            pack(&mut s, "1.1.0", false);
        }
        Change::Rename => {
            s.app_name = Some("Haze".into());
            pack(&mut s, "1.1.0", true);
        }
    }
    s
}

/// 1.0.0 安裝完的桌面和「開始」功能表。
#[track_caller]
fn expect_old(s: &Setup, change: Change) {
    let target = s.dir.join("app.exe");
    match change {
        Change::Add => desktop_empty(s),
        Change::Remove | Change::Rename => desktop_is(s, APP, &target),
    }
    start_menu_is(s, APP, &target);
}

/// 1.1.0 安裝完的桌面和「開始」功能表。
#[track_caller]
fn expect_new(s: &Setup, change: Change) {
    match change {
        Change::Add | Change::Rename => desktop_ok(s),
        Change::Remove => desktop_empty(s),
    }
    start_menu_ok(s);
}

#[test]
fn 更新失敗時恢復原本的捷徑() {
    for change in CHANGES {
        for point in ["after_desktop", "after_path", "before_commit"] {
            let s = ready(change);
            let hooks = Hooks {
                fail_point: Some(point),
                ..Hooks::default()
            };
            match go(&s, &hooks) {
                Err(InstallError::RolledBack { report, .. }) => {
                    assert!(report.is_clean(), "{change:?} {point}")
                }
                other => panic!("{change:?} {point}：{other:?}"),
            }
            expect_old(&s, change);
        }
    }
}

#[test]
fn 在桌面步驟之後取消() {
    let hooks = Hooks {
        cancel_at: Some("after_desktop"),
        ..Hooks::default()
    };
    let mut s = setup();
    pack(&mut s, "1.0.0", true);
    let before = look(&s);
    let err = go(&s, &hooks).unwrap_err();
    assert!(err.is_cancelled(), "{err:?}");
    assert_eq!(look(&s), before);
    for change in CHANGES {
        let s = ready(change);
        let err = go(&s, &hooks).unwrap_err();
        assert!(err.is_cancelled(), "{change:?}：{err:?}");
        expect_old(&s, change);
    }
}

#[test]
fn 在桌面步驟之後當機_再次執行會完成() {
    let hooks = Hooks {
        fail_point: Some("after_desktop"),
        crash: true,
        ..Hooks::default()
    };
    let mut s = setup();
    pack(&mut s, "1.0.0", true);
    assert!(go(&s, &hooks).is_err());
    assert!(s.marker());
    desktop_ok(&s);
    let report = install(s.env(), &s.exe, &s.dir).unwrap();
    assert!(report.previous_cleanup.is_some());
    desktop_ok(&s);
    start_menu_ok(&s);
    for change in CHANGES {
        let s = ready(change);
        assert!(go(&s, &hooks).is_err());
        assert!(s.marker(), "{change:?}");
        let report = install(s.env(), &s.exe, &s.dir).unwrap();
        assert!(report.previous_cleanup.is_some(), "{change:?}");
        expect_new(&s, change);
    }
}

/// 依序讓第 n 次記日誌失敗，直到安裝成功。回傳停在記桌面捷徑的次數。
fn fail_each_record(make: impl Fn() -> Setup, check: impl Fn(&Setup)) -> usize {
    let mut desktop_failures = 0;
    for n in 0.. {
        let s = make();
        let hooks = Hooks {
            fail_record_at: Some(n),
            ..Hooks::default()
        };
        match go(&s, &hooks) {
            Ok(_) => break,
            Err(InstallError::RolledBack { cause, report }) => {
                assert!(report.is_clean(), "n={n}");
                if matches!(*cause, InstallError::Step { step, .. } if step == "記桌面捷徑") {
                    desktop_failures += 1;
                }
                check(&s);
            }
            Err(e) => panic!("n={n}：{e:?}"),
        }
    }
    desktop_failures
}

#[test]
fn 記日誌失敗會停止並回滾() {
    let fresh = fail_each_record(
        || {
            let mut s = setup();
            pack(&mut s, "1.0.0", true);
            s
        },
        |s| {
            desktop_empty(s);
            assert!(names_in(&s.env().start_menu_dir).is_empty());
        },
    );
    assert_eq!(fresh, 1);
    for (change, records) in CHANGES.into_iter().zip([1, 1, 2]) {
        let found = fail_each_record(|| ready(change), |s| expect_old(s, change));
        assert_eq!(found, records, "{change:?}");
    }
}

/// 兩種範圍各一份，桌面資料夾已經建立。
fn both_scopes() -> [Setup; 2] {
    [Setup::new(), Setup::all_users()].map(|s| {
        fs::create_dir_all(desktop(&s)).unwrap();
        s
    })
}

#[test]
fn 報告只在這一次建立捷徑時有值() {
    for mut s in both_scopes() {
        pack(&mut s, "1.0.0", true);
        let report = s.plain().unwrap();
        assert!(report.desktop_shortcut.is_some());
        // 捷徑沒有改變。
        pack(&mut s, "1.1.0", true);
        assert_eq!(s.plain().unwrap().desktop_shortcut, None);
        // 相同版本重新安裝，捷徑已經被刪除。
        fs::remove_file(link(&s)).unwrap();
        assert!(s.plain().unwrap().desktop_shortcut.is_some());
        remove_app(&s);
    }
}

#[test]
fn 舊版沒有捷徑而新版有時報告有值() {
    for mut s in both_scopes() {
        pack(&mut s, "1.0.0", false);
        assert_eq!(s.plain().unwrap().desktop_shortcut, None);
        pack(&mut s, "1.1.0", true);
        assert!(s.plain().unwrap().desktop_shortcut.is_some());
    }
}

#[test]
fn 沒有建立捷徑時報告沒有值() {
    for mut s in both_scopes() {
        pack(&mut s, "1.0.0", true);
        fs::write(link(&s), b"mine").unwrap();
        assert_eq!(s.plain().unwrap().desktop_shortcut, None);
    }
    for mut s in both_scopes() {
        pack(&mut s, "1.0.0", true);
        let deny = DenyNewFiles::on(desktop(&s));
        let report = s.plain().unwrap();
        drop(deny);
        assert_eq!(report.desktop_shortcut, None);
    }
}

#[test]
fn 完成後移除捷徑_日誌不變_更新不重新建立() {
    for mut s in both_scopes() {
        pack(&mut s, "1.0.0", true);
        let shortcut = s.plain().unwrap().desktop_shortcut.unwrap();
        let journal = fs::read(s.udir().join(journal::FILE_NAME)).unwrap();
        assert!(!shortcut.set_present(s.env(), false).unwrap());
        assert!(!shortcut.exists(s.env()).unwrap());
        desktop_empty(&s);
        assert_eq!(
            fs::read(s.udir().join(journal::FILE_NAME)).unwrap(),
            journal
        );
        put(&mut s, "1.1.0", true);
        desktop_empty(&s);
        remove_app(&s);
    }
}

#[test]
fn 完成後移除再重新建立_解除安裝會刪除() {
    for mut s in both_scopes() {
        pack(&mut s, "1.0.0", true);
        let shortcut = s.plain().unwrap().desktop_shortcut.unwrap();
        assert!(!shortcut.set_present(s.env(), false).unwrap());
        assert!(shortcut.set_present(s.env(), true).unwrap());
        desktop_ok(&s);
        remove_app(&s);
        desktop_empty(&s);
    }
}
