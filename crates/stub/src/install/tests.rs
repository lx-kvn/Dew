//! 全部在 TestEnv 的暫存資料夾和測試機碼底下，不碰真的開始功能表、登錄表。

use std::collections::BTreeMap;
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_ENUMERATE_SUB_KEYS, KEY_READ, RegDeleteTreeW, RegEnumKeyExW,
    RegEnumValueW,
};
use windows::core::{HSTRING, PWSTR};

use super::*;
use crate::env::testing::{TestEnv, fake_exe, hkcu_key_exists, manifest_for, write_installer};
use crate::journal::{RegRoot, RunScope};
use crate::ops::registry::{open, read_value_in};

pub(crate) const APP_ID: &str = "0123456789abcdef0123456789abcdef";
const STUB_LEN: usize = 0x400;
/// 全部的停靠點（`after_commit` 另外測，因為那時安裝已經完成）。
const POINTS: [&str; 13] = [
    "after_pending",
    "after_dir",
    "after_uninstall_dir",
    "after_begin",
    "after_files",
    "after_uninstall_exe",
    "after_icon",
    "after_screen",
    "after_registry",
    "after_desktop",
    "after_file_types",
    "after_path",
    "before_commit",
];

pub(crate) struct Setup {
    pub(crate) t: TestEnv,
    pub(crate) exe: PathBuf,
    pub(crate) dir: PathBuf,
    pub(crate) files: Vec<(String, Vec<u8>)>,
    /// 清單裡的圖示（預設有一張，`without_icon` 沒有）。
    pub(crate) icon: Option<Vec<u8>>,
    /// 清單裡的版本（預設 1.2.3）。
    pub(crate) version: String,
    /// 清單裡的程式名稱（`None` 沿用 `manifest_for` 的「測試程式」）。
    pub(crate) app_name: Option<String>,
    /// 清單裡的 `desktop_shortcut`（預設關閉）。
    pub(crate) desktop_shortcut: bool,
    /// 清單裡的背景圖（預設沒有）。
    pub(crate) background: Option<Vec<u8>>,
    /// 清單裡的自訂箭頭（預設沒有）。
    pub(crate) arrow_png: Option<Vec<u8>>,
    /// `true` 時 `Setup` 改用 `t.env_all_users`（整台電腦範圍的測試環境）。
    pub(crate) all_users: bool,
}

/// 測試用的圖示：PNG 開頭加一點內容就好，安裝只檢查開頭和大小，不解碼。
pub(crate) fn test_icon() -> Vec<u8> {
    let mut v = payload::PNG_SIGNATURE.to_vec();
    v.extend_from_slice(b"fake icon for tests");
    v
}

impl Setup {
    pub(crate) fn new() -> Setup {
        Setup::with_files(Setup::default_files())
    }

    fn default_files() -> Vec<(String, Vec<u8>)> {
        [
            ("app.exe", "MZ-fake-main"),
            ("a.txt", "第一個檔案"),
            ("sub/b.txt", "bbb bbb bbb"),
            ("sub/deep/c.dat", "cccccccccccccccccc"),
            ("d/e.txt", "最後一個"),
        ]
        .iter()
        .map(|(p, d)| (p.to_string(), d.as_bytes().to_vec()))
        .collect()
    }

    /// 打包時沒放圖示。
    pub(crate) fn without_icon() -> Setup {
        let mut s = Setup::new();
        s.icon = None;
        s.rebuild();
        s
    }

    /// 與 `new` 相同，但安裝到 `t.env_all_users`（整台電腦範圍的測試環境）。
    pub(crate) fn all_users() -> Setup {
        Setup::build(Setup::default_files(), true)
    }

    pub(crate) fn with_files(files: Vec<(String, Vec<u8>)>) -> Setup {
        Setup::build(files, false)
    }

    fn build(files: Vec<(String, Vec<u8>)>, all_users: bool) -> Setup {
        let t = TestEnv::new();
        let env = if all_users { &t.env_all_users } else { &t.env };
        // 開始功能表資料夾正式環境裡一定在。程式資料夾不一定（新電腦可能還沒有），
        // 這裡先建好；沒有的情況另外測（`程式資料夾還不存在也裝得起來`）。
        fs::create_dir_all(&env.start_menu_dir).unwrap();
        fs::create_dir_all(&env.programs_dir).unwrap();
        let exe = t.root.join("setup.exe");
        let s = Setup {
            dir: env.programs_dir.join("Foo"),
            exe,
            t,
            files,
            icon: Some(test_icon()),
            version: "1.2.3".into(),
            app_name: None,
            desktop_shortcut: false,
            background: None,
            arrow_png: None,
            all_users,
        };
        s.rebuild();
        s
    }

    /// 這個 `Setup` 安裝時用的環境。
    pub(crate) fn env(&self) -> &Env {
        if self.all_users {
            &self.t.env_all_users
        } else {
            &self.t.env
        }
    }

    /// 照 `files`、`icon` 重寫安裝檔。
    pub(crate) fn rebuild(&self) {
        let refs: Vec<(&str, &[u8])> = self
            .files
            .iter()
            .map(|(p, d)| (p.as_str(), d.as_slice()))
            .collect();
        let mut manifest = manifest_for(&refs);
        manifest.icon_png = self.icon.clone();
        manifest.app_version = self.version.clone();
        manifest.desktop_shortcut = self.desktop_shortcut;
        manifest.background = self.background.clone();
        manifest.arrow_png = self.arrow_png.clone();
        if let Some(name) = &self.app_name {
            manifest.app_name = name.clone();
        }
        let contents: Vec<&[u8]> = self.files.iter().map(|(_, d)| d.as_slice()).collect();
        write_installer(
            &self.exe,
            &fake_exe(),
            &manifest,
            &contents,
            payload::Codec::Xz,
        );
    }

    fn go(&self, hooks: &Hooks) -> Result<InstallReport, InstallError> {
        let cancel = AtomicBool::new(false);
        self.go_watched(hooks, &mut |_| {}, &cancel)
    }

    fn go_watched(
        &self,
        hooks: &Hooks,
        progress: &mut dyn FnMut(Progress),
        cancel: &AtomicBool,
    ) -> Result<InstallReport, InstallError> {
        install_with(
            self.env(),
            &self.exe,
            &self.dir,
            hooks,
            &mut |_| {},
            progress,
            cancel,
        )
    }

    pub(crate) fn plain(&self) -> Result<InstallReport, InstallError> {
        install(self.env(), &self.exe, &self.dir)
    }

    pub(crate) fn marker(&self) -> bool {
        pending::exists(self.env(), APP_ID)
    }

    /// 解除安裝資料夾（ADR-0009）。
    pub(crate) fn udir(&self) -> PathBuf {
        uninstall_dir(self.env(), APP_ID)
    }

    pub(crate) fn key(&self) -> String {
        format!(r"{}\{APP_ID}", self.env().uninstall_key_parent)
    }
}

pub(crate) type RegTree = BTreeMap<String, BTreeMap<String, (u32, String)>>;

/// 環境的樣子：資料夾裡的東西（不含本程式自己的資料夾）和整棵測試機碼。
/// 值裡面的暫存根目錄換成 `<ROOT>`，讓不同環境可以比。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Look {
    fs: BTreeMap<String, Option<(u64, u32)>>,
    reg: RegTree,
}

/// `key` 底下整棵機碼的內容，給檔案關聯的測試比較。`key` 要在測試機碼底下。
pub(crate) fn reg_snapshot(s: &Setup, key: &str) -> RegTree {
    assert!(key.starts_with(&s.t.reg_root));
    let mut reg = RegTree::new();
    reg_tree(key, key, &s.t.root, &mut reg);
    reg
}

pub(crate) fn look(s: &Setup) -> Look {
    let mut fs_map = BTreeMap::new();
    walk(&s.t.root, &s.t.root, &mut fs_map);
    let mut reg = RegTree::new();
    reg_tree(&s.t.reg_root, &s.t.reg_root, &s.t.root, &mut reg);
    Look { fs: fs_map, reg }
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Option<(u64, u32)>>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
        // 本程式自己的資料夾：`Data`、`Data\Installer Cache` 這兩層是本程式自己的，
        // 留著沒關係，只看裡面（解除安裝資料夾）。未完成標記在解除安裝資料夾直接底下，
        // 由各測試另外檢查，這裡跳過。
        let own = ["Data", r"Data\Installer Cache"];
        let is_marker = p.file_name().is_some_and(|n| n == pending::FILE_NAME)
            && p.parent()
                .and_then(Path::parent)
                .and_then(|g| g.strip_prefix(root).ok())
                .is_some_and(|g| {
                    g == Path::new(r"Data\Installer Cache")
                        || g == Path::new(r"Machine\Data\Installer Cache")
                });
        if is_marker {
            continue;
        }
        if own.contains(&rel.as_str()) {
            walk(root, &p, out);
            continue;
        }
        if p.is_dir() {
            out.insert(rel, None);
            walk(root, &p, out);
        } else {
            let data = fs::read(&p).unwrap();
            // 日誌（時間、run 識別碼、install_dir_created）和捷徑（內含路徑）每次內容不一樣，
            // 只比有沒有這個檔案。
            let volatile = rel.ends_with(journal::FILE_NAME) || rel.ends_with(".lnk");
            let sig = if volatile {
                (0, 0)
            } else {
                (data.len() as u64, crc32fast::hash(&data))
            };
            out.insert(rel, Some(sig));
        }
    }
}

fn reg_tree(key: &str, base: &str, root: &Path, out: &mut RegTree) {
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
        let shown = if v.kind == 1 {
            let units: Vec<u16> = v
                .data
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&u| u != 0)
                .collect();
            String::from_utf16_lossy(&units).replace(&root.display().to_string(), "<ROOT>")
        } else {
            format!("{:02x?}", v.data)
        };
        values.insert(name, (v.kind, shown));
        i += 1;
    }
    out.insert(key[base.len()..].to_string(), values);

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
    for sub in subs {
        reg_tree(&format!(r"{key}\{sub}"), base, root, out);
    }
}

fn reg_string(key: &str, name: &str) -> Option<String> {
    let v = registry::read_value(RegRoot::Hkcu, key, name).unwrap()?;
    assert_eq!(v.kind, 1, "{name} 應該是 REG_SZ");
    let units: Vec<u16> = v
        .data
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

fn reg_dword(key: &str, name: &str) -> Option<u32> {
    let v = registry::read_value(RegRoot::Hkcu, key, name).unwrap()?;
    assert_eq!(v.kind, 4, "{name} 應該是 REG_DWORD");
    Some(u32::from_le_bytes(v.data.try_into().unwrap()))
}

/// 裝好之後該有的東西都在，而且標記不在、日誌最後一行是 run_commit。
pub(crate) fn assert_installed(s: &Setup, report: &InstallReport) {
    for (p, d) in &s.files {
        let mut path = s.dir.clone();
        path.extend(p.split('/'));
        assert_eq!(&fs::read(&path).unwrap(), d, "{p}");
    }
    // 安裝目錄裡只有程式本身的檔案（ADR-0009）。
    assert!(
        !s.dir.join(UNINSTALL_EXE).exists(),
        "安裝目錄不該有 uninstall.exe"
    );
    assert!(
        !s.dir.join(journal::FILE_NAME).exists(),
        "安裝目錄不該有日誌"
    );
    let un = fs::read(s.udir().join(UNINSTALL_EXE)).unwrap();
    let stub = fs::read(&s.exe).unwrap();
    assert_eq!(un.len(), STUB_LEN);
    assert_eq!(un[..], stub[..STUB_LEN]);
    // 打包時放的圖示原封不動存一份（任務單 026）；沒放就沒有這個檔。
    match &s.icon {
        Some(png) => assert_eq!(&fs::read(s.udir().join(ICON_PNG)).unwrap(), png),
        None => assert!(!s.udir().join(ICON_PNG).exists()),
    }

    let key = s.key();
    assert_eq!(reg_string(&key, "DisplayName").unwrap(), "測試程式");
    assert_eq!(reg_string(&key, "DisplayVersion").unwrap(), s.version);
    assert_eq!(reg_string(&key, "Publisher").unwrap(), "Dew 測試");
    assert_eq!(
        reg_string(&key, "InstallLocation").unwrap(),
        s.dir.display().to_string()
    );
    assert_eq!(
        reg_string(&key, "DisplayIcon").unwrap(),
        s.dir.join("app.exe").display().to_string()
    );
    let uninstall = format!("\"{}\"", s.udir().join(UNINSTALL_EXE).display());
    assert_eq!(reg_string(&key, "UninstallString").unwrap(), uninstall);
    assert_eq!(
        reg_string(&key, "QuietUninstallString").unwrap(),
        format!("{uninstall} /quiet")
    );
    let total: usize = s.files.iter().map(|(_, d)| d.len()).sum::<usize>() + STUB_LEN;
    assert_eq!(
        reg_dword(&key, "EstimatedSize").unwrap() as usize,
        total.div_ceil(1024)
    );
    assert_eq!(reg_dword(&key, "NoModify"), Some(1));
    assert_eq!(reg_dword(&key, "NoRepair"), Some(1));

    assert!(report.shortcut.is_file());
    assert!(report.shortcut.starts_with(&s.t.env.start_menu_dir));
    assert!(!s.marker(), "未完成標記應該已經刪掉");

    let text = fs::read_to_string(s.udir().join(journal::FILE_NAME)).unwrap();
    let last = text.lines().last().unwrap();
    assert!(last.contains(r#""op":"run_commit""#), "{last}");
    let runs = journal::read(&s.udir().join(journal::FILE_NAME)).unwrap();
    assert_eq!(runs.len(), 1);
    assert!(runs[0].committed);
}

/// 日誌檔不存在、標記不在、環境跟 `before` 一模一樣。
fn assert_untouched(s: &Setup, before: &Look, what: &str) {
    assert!(!s.marker(), "{what}：標記還在");
    assert_eq!(&look(s), before, "{what}：環境跟安裝前不一樣");
}

#[test]
fn 正常安裝() {
    let s = Setup::new();
    let before = look(&s);
    let mut lines = Vec::new();
    let report =
        install_logged(&s.t.env, &s.exe, &s.dir, &mut |l| lines.push(l.to_string())).unwrap();
    assert_installed(&s, &report);
    assert_eq!(report.files, 5);
    assert!(report.previous_cleanup.is_none());
    assert!(report.warnings.is_empty());
    assert!(lines.len() >= 8, "{lines:?}");
    assert_ne!(look(&s), before);
    // 日誌第一個 run 記著安裝目錄是這次建的。
    let runs = journal::read(&s.udir().join(journal::FILE_NAME)).unwrap();
    assert!(runs[0].begin.install_dir_created);
}

#[test]
fn 程式資料夾還不存在也裝得起來() {
    // 新電腦的 %LOCALAPPDATA%\Programs 可能還沒有（020 手動測試踩到）。
    let s = Setup::new();
    fs::remove_dir(&s.t.env.programs_dir).unwrap();
    let report = s.plain().unwrap();
    assert_installed(&s, &report);

    // 失敗回滾時：安裝資料夾收掉，程式資料夾是系統資料夾，留著。
    for point in POINTS {
        let s = Setup::new();
        fs::remove_dir(&s.t.env.programs_dir).unwrap();
        let hooks = Hooks {
            fail_point: Some(point),
            ..Hooks::default()
        };
        match s.go(&hooks) {
            Err(InstallError::RolledBack { report, .. }) => assert!(report.is_clean()),
            other => panic!("{point}：{other:?}"),
        }
        assert!(!s.dir.exists(), "{point}：安裝資料夾還在");
        assert!(!s.marker(), "{point}：標記還在");
    }
}

#[test]
fn 其他位置的上層不存在_照舊不幫忙建() {
    let mut s = Setup::new();
    s.dir = s.t.env.programs_dir.join("nope").join("Foo");
    assert!(s.plain().is_err());
    assert!(!s.t.env.programs_dir.join("nope").exists());
}

#[test]
fn uninstall_上層機碼不存在_照樣安裝() {
    let s = Setup::new();
    let parent = s.t.env.uninstall_key_parent.clone();
    assert!(
        parent.starts_with(&s.t.reg_root),
        "只能刪測試機碼底下的東西"
    );
    let name = HSTRING::from(parent.as_str());
    // SAFETY: 只刪測試機碼底下的 Uninstall，name 以 0 結尾。
    let err = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &name) };
    assert_eq!(err, ERROR_SUCCESS);
    assert!(!registry::key_exists(RegRoot::Hkcu, &parent).unwrap());

    let report = s.plain().unwrap();
    assert_installed(&s, &report);
    assert!(registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());

    uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap();
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
    assert!(registry::key_exists(RegRoot::Hkcu, &parent).unwrap());
}

#[test]
fn 空資料夾也可以裝() {
    let s = Setup::new();
    fs::create_dir_all(&s.dir).unwrap();
    let report = s.plain().unwrap();
    assert_installed(&s, &report);
    let runs = journal::read(&s.udir().join(journal::FILE_NAME)).unwrap();
    assert!(!runs[0].begin.install_dir_created);
}

#[test]
fn 裝完再裝一次是重新安裝_換一個資料夾照舊擋下來() {
    let s = Setup::new();
    s.plain().unwrap();
    // 同一個資料夾：重新安裝（任務單 058），日誌多一段，清單裡的檔案內容都一樣，所以都不動。
    let report = s.plain().unwrap();
    assert!(!s.marker());
    assert_eq!(report.install_dir, s.dir);
    let runs = journal::read(&s.udir().join(journal::FILE_NAME)).unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|r| r.committed));
    // 換一個資料夾仍然擋（看的是 App ID，而且日誌裡裝在別處）。
    let before = look(&s);
    let other = s.t.env.programs_dir.join("Other");
    let err = install(&s.t.env, &s.exe, &other).unwrap_err();
    assert!(matches!(err, InstallError::AlreadyInstalled { .. }));
    assert!(!other.exists());
    assert_eq!(look(&s), before);
}

/// 兩種起點：安裝目錄不存在、安裝目錄原本是空的。
fn starts() -> [bool; 2] {
    [false, true]
}

#[test]
fn 第n次記日誌失敗_每一步都還原乾淨() {
    for pre_dir in starts() {
        let mut n = 0;
        loop {
            let s = Setup::new();
            if pre_dir {
                fs::create_dir_all(&s.dir).unwrap();
            }
            let before = look(&s);
            let hooks = Hooks {
                fail_record_at: Some(n),
                batch_files: Some(2),
                ..Hooks::default()
            };
            match s.go(&hooks) {
                Ok(report) => {
                    assert_installed(&s, &report);
                    break;
                }
                Err(InstallError::RolledBack { cause, report }) => {
                    assert!(report.is_clean(), "n={n}");
                    assert!(cause.to_string().contains("記日誌"), "n={n}：{cause}");
                    assert_untouched(&s, &before, &format!("n={n} pre_dir={pre_dir}"));
                }
                Err(e) => panic!("n={n}：不該是這個錯誤：{e:?}"),
            }
            n += 1;
        }
        // 檔案 3 批（5 個檔案、每批 2 個）＋ uninstall.exe ＋ 登錄表 ≥ 11 ＋ 捷徑，至少 15 次。
        assert!(n >= 15, "只跑了 {n} 個失敗點，pre_dir={pre_dir}");
        println!("pre_dir={pre_dir}：record 失敗點 N 實際跑了 0..{n}");
    }
}

#[test]
fn 每個停靠點失敗_都還原乾淨() {
    for pre_dir in starts() {
        for point in POINTS {
            let s = Setup::new();
            if pre_dir {
                fs::create_dir_all(&s.dir).unwrap();
            }
            let before = look(&s);
            let hooks = Hooks {
                fail_point: Some(point),
                ..Hooks::default()
            };
            match s.go(&hooks) {
                Err(InstallError::RolledBack { report, .. }) => assert!(report.is_clean()),
                other => panic!("{point}：{other:?}"),
            }
            assert_untouched(&s, &before, point);
        }
    }
}

/// 當機之後再裝一次：收拾上次的、這次正常裝好，結果跟一次正常安裝一模一樣。
fn recover_and_compare(s: &Setup, baseline: &Look, what: &str) {
    let report = s.plain().unwrap_or_else(|e| panic!("{what}：{e:?}"));
    assert!(report.previous_cleanup.is_some(), "{what}：沒有收拾上次的");
    assert_installed(s, &report);
    assert_eq!(&look(s), baseline, "{what}：跟正常安裝的結果不一樣");
}

fn baseline(pre_dir: bool) -> Look {
    let b = Setup::new();
    if pre_dir {
        fs::create_dir_all(&b.dir).unwrap();
    }
    b.plain().unwrap();
    look(&b)
}

#[test]
fn 第n次記日誌時當機_再裝一次收拾乾淨() {
    for pre_dir in starts() {
        let base = baseline(pre_dir);
        let mut n = 0;
        loop {
            let s = Setup::new();
            if pre_dir {
                fs::create_dir_all(&s.dir).unwrap();
            }
            let hooks = Hooks {
                fail_record_at: Some(n),
                crash: true,
                batch_files: Some(2),
                ..Hooks::default()
            };
            match s.go(&hooks) {
                Ok(_) => break,
                Err(InstallError::Step { .. }) => {}
                Err(e) => panic!("n={n}：當機模擬不該有別的錯誤：{e:?}"),
            }
            // 當機：標記、日誌、做到一半的東西都還在。
            assert!(s.marker(), "n={n}：標記不見了");
            recover_and_compare(&s, &base, &format!("n={n} pre_dir={pre_dir}"));
            n += 1;
        }
        assert!(n >= 15, "只跑了 {n} 個失敗點");
        println!("pre_dir={pre_dir}：當機模擬 N 實際跑了 0..{n}");
    }
}

#[test]
fn 每個停靠點當機_再裝一次收拾乾淨() {
    for pre_dir in starts() {
        let base = baseline(pre_dir);
        for point in POINTS {
            let s = Setup::new();
            if pre_dir {
                fs::create_dir_all(&s.dir).unwrap();
            }
            let hooks = Hooks {
                fail_point: Some(point),
                crash: true,
                ..Hooks::default()
            };
            assert!(matches!(s.go(&hooks), Err(InstallError::Step { .. })));
            assert!(s.marker(), "{point}：標記不見了");
            recover_and_compare(&s, &base, point);
        }
    }
}

#[test]
fn 寫完標記就當機_標記在日誌不在_下次直接刪標記() {
    let s = Setup::new();
    let hooks = Hooks {
        fail_point: Some("after_pending"),
        crash: true,
        ..Hooks::default()
    };
    assert!(s.go(&hooks).is_err());
    assert!(s.marker());
    assert!(!s.dir.exists());
    let report = s.plain().unwrap();
    // 只刪標記：還原報告是空的。
    assert!(report.previous_cleanup.unwrap().items.is_empty());
    assert_installed(&s, &InstallReport { ..report_stub(&s) });
}

/// 重新組一個只有 shortcut 位置的報告給 `assert_installed` 用。
fn report_stub(s: &Setup) -> InstallReport {
    InstallReport {
        install_dir: s.dir.clone(),
        main_exe: s.dir.join("app.exe"),
        shortcut: s.t.env.start_menu_dir.join("測試程式.lnk"),
        desktop_shortcut: None,
        files: 0,
        bytes: 0,
        previous_cleanup: None,
        kept_beside: Vec::new(),
        left_behind: Vec::new(),
        warnings: Vec::new(),
    }
}

#[test]
fn 建完資料夾就當機_留下空資料夾_下次還是裝得起來() {
    let s = Setup::new();
    let hooks = Hooks {
        fail_point: Some("after_dir"),
        crash: true,
        ..Hooks::default()
    };
    assert!(s.go(&hooks).is_err());
    assert!(s.marker() && s.dir.is_dir());
    assert!(!s.udir().join(journal::FILE_NAME).exists());
    let report = s.plain().unwrap();
    assert_installed(&s, &report);
}

#[test]
fn commit_之後才失敗_不回滾_只是警告() {
    let s = Setup::new();
    let hooks = Hooks {
        fail_point: Some("after_commit"),
        ..Hooks::default()
    };
    let report = s.go(&hooks).unwrap();
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert!(s.marker(), "刪標記沒做到，標記應該還在");
    assert!(s.dir.join("app.exe").is_file());
    // 下次開：標記指的 run 其實已經 commit → 只刪標記，然後照已經裝了處理（重新安裝）。
    let report = s.plain().unwrap();
    assert!(report.previous_cleanup.is_some());
    assert!(!s.marker());
    let runs = journal::read(&s.udir().join(journal::FILE_NAME)).unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|r| r.committed));
}

#[test]
fn commit_之後當機_下次只刪標記() {
    let s = Setup::new();
    let hooks = Hooks {
        fail_point: Some("after_commit"),
        crash: true,
        ..Hooks::default()
    };
    assert!(s.go(&hooks).is_err());
    assert!(s.marker());
    let report = s.plain().unwrap();
    assert!(report.previous_cleanup.is_some());
    assert!(!s.marker());
    let runs = journal::read(&s.udir().join(journal::FILE_NAME)).unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|r| r.committed));
}

#[test]
fn 標記壞掉_回傳錯誤_不動任何東西() {
    for content in [
        "這不是 JSON".as_bytes().to_vec(),
        br#"{"schema":2,"run":null,"scope":"user","install_dir":"C:\\x","journal":"C:\\x\\j"}"#
            .to_vec(),
        br#"{"schema":1}"#.to_vec(),
        Vec::new(),
    ] {
        let s = Setup::new();
        let path = pending::marker_path(&s.t.env, APP_ID).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &content).unwrap();
        // 標記在解除安裝資料夾裡，資料夾要先建好才寫得進去，所以寫完標記才記錄環境的樣子。
        let before = look(&s);
        let err = s.plain().unwrap_err();
        assert!(matches!(err, InstallError::PendingCorrupt(_)), "{err:?}");
        assert_eq!(fs::read(&path).unwrap(), content, "標記不該被動");
        assert_eq!(look(&s), before);
    }
}

#[test]
fn 標記太大_回傳錯誤_不動任何東西() {
    let s = Setup::new();
    let path = pending::marker_path(&s.t.env, APP_ID).unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let size = (1u64 << 20) + 1;
    fs::write(&path, vec![b' '; size as usize]).unwrap();
    // 標記在解除安裝資料夾裡，所以寫完標記才記錄環境的樣子。
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(matches!(err, InstallError::PendingCorrupt(_)), "{err:?}");
    assert_eq!(fs::metadata(&path).unwrap().len(), size, "標記不該被動");
    assert_eq!(look(&s), before);
}

#[test]
fn 標記的日誌路徑跟安裝資料夾對不起來_不動() {
    let s = Setup::new();
    let other = s.t.root.join("elsewhere.jsonl");
    let marker = Marker {
        schema: pending::SCHEMA,
        run: None,
        scope: RunScope::User,
        install_dir: s.dir.clone(),
        journal: other,
    };
    pending::write(&s.t.env, APP_ID, &marker).unwrap();
    // 標記在解除安裝資料夾裡，所以寫完標記才記錄環境的樣子。
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(matches!(err, InstallError::PendingCorrupt(_)), "{err:?}");
    assert!(s.marker());
    assert_eq!(look(&s), before);
}

#[test]
fn 標記指到不被允許的位置_不動() {
    let s = Setup::new();
    let bad = PathBuf::from(r"C:\Windows");
    let marker = Marker {
        schema: pending::SCHEMA,
        run: None,
        scope: RunScope::User,
        install_dir: bad.clone(),
        journal: bad.join(journal::FILE_NAME),
    };
    pending::write(&s.t.env, APP_ID, &marker).unwrap();
    // 標記在解除安裝資料夾裡，所以寫完標記才記錄環境的樣子。
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(matches!(err, InstallError::Roots(_)), "{err:?}");
    assert!(s.marker());
    assert_eq!(look(&s), before);
}

#[test]
fn 安裝資料夾已經有別的檔案_擋下來_檔案沒被動() {
    let s = Setup::new();
    fs::create_dir_all(&s.dir).unwrap();
    fs::write(s.dir.join("mine.txt"), "別人的").unwrap();
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(matches!(err, InstallError::DirNotEmpty { .. }), "{err:?}");
    assert_eq!(
        fs::read_to_string(s.dir.join("mine.txt")).unwrap(),
        "別人的"
    );
    assert_untouched(&s, &before, "DirNotEmpty");

    // 安裝目錄是個檔案也一樣擋。
    let s2 = Setup::new();
    fs::write(&s2.dir, "我是檔案").unwrap();
    let err = s2.plain().unwrap_err();
    assert!(matches!(err, InstallError::DirNotEmpty { .. }), "{err:?}");
    assert_eq!(fs::read_to_string(&s2.dir).unwrap(), "我是檔案");
}

#[test]
fn 上層資料夾不存在_不幫忙建() {
    let s = Setup::new();
    let deep = s.t.root.join("no-such").join("Foo");
    let before = look(&s);
    let err = install(&s.t.env, &s.exe, &deep).unwrap_err();
    assert!(matches!(err, InstallError::RolledBack { .. }), "{err:?}");
    assert!(!s.t.root.join("no-such").exists());
    assert_untouched(&s, &before, "上層不存在");
}

#[test]
fn 捷徑已經有同名檔案_安裝失敗還原_別人的捷徑留著() {
    let s = Setup::new();
    let lnk = s.t.env.start_menu_dir.join("測試程式.lnk");
    fs::write(&lnk, "別人的捷徑").unwrap();
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(matches!(err, InstallError::RolledBack { .. }), "{err:?}");
    assert_eq!(fs::read_to_string(&lnk).unwrap(), "別人的捷徑");
    assert_untouched(&s, &before, "捷徑衝突");
}

#[test]
fn 不是安裝檔_回傳沒有負載() {
    let s = Setup::new();
    let plain = s.t.root.join("plain.exe");
    fs::write(&plain, fake_exe()).unwrap();
    let before = look(&s);
    let err = install(&s.t.env, &plain, &s.dir).unwrap_err();
    assert!(matches!(err, InstallError::NoPayload), "{err:?}");
    assert_eq!(look(&s), before);
}

#[test]
fn 收拾上次的時候有東西拆不掉_標記和日誌留著_放開後下次成功() {
    let s = Setup::new();
    let hooks = Hooks {
        fail_point: Some("after_registry"),
        crash: true,
        ..Hooks::default()
    };
    assert!(s.go(&hooks).is_err());
    // 佔住 uninstall.exe：不給刪。
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(s.udir().join(UNINSTALL_EXE))
        .unwrap();
    let err = s.plain().unwrap_err();
    assert!(
        matches!(&err, InstallError::PreviousCleanupIncomplete { report } if report.problems().count() == 1),
        "{err:?}"
    );
    assert!(s.marker());
    assert!(s.udir().join(journal::FILE_NAME).is_file());
    drop(lock);
    let report = s.plain().unwrap();
    assert_installed(&s, &report);
}

#[test]
fn 回滾時有東西拆不掉_標記留著_下次再試() {
    let s = Setup::new();
    let before = look(&s);
    let hooks = Hooks {
        fail_point: Some("after_uninstall_exe"),
        ..Hooks::default()
    };
    let mut lock = None;
    let cancel = AtomicBool::new(false);
    let err = install_with(
        &s.t.env,
        &s.exe,
        &s.dir,
        &hooks,
        &mut |l| {
            if l.contains("uninstall.exe") {
                lock = Some(
                    fs::OpenOptions::new()
                        .read(true)
                        .share_mode(0)
                        .open(s.udir().join(UNINSTALL_EXE))
                        .unwrap(),
                );
            }
        },
        &mut |_| {},
        &cancel,
    )
    .unwrap_err();
    assert!(
        matches!(&err, InstallError::RollbackIncomplete { report, .. } if report.problems().count() == 1),
        "{err:?}"
    );
    assert!(err.to_string().contains("沒有拆乾淨"));
    assert!(s.marker());
    assert!(s.udir().join(journal::FILE_NAME).is_file());
    drop(lock);
    let report = s.plain().unwrap();
    assert!(report.previous_cleanup.is_some());
    assert_installed(&s, &report);
    let _ = before;
}

#[test]
fn 日誌裡有別的_run_不動() {
    let s = Setup::new();
    // 做出一份有兩個 run 的日誌，加上指到它的標記。
    fs::create_dir_all(&s.dir).unwrap();
    fs::create_dir_all(s.udir()).unwrap();
    let jp = s.udir().join(journal::FILE_NAME);
    for _ in 0..2 {
        let w = JournalWriter::begin(
            &jp,
            RunBegin {
                scope: RunScope::User,
                app_id: APP_ID.into(),
                app_version: "1".into(),
                install_dir: s.dir.clone(),
                install_dir_created: true,
                parents_created: 0,
            },
        )
        .unwrap();
        drop(w);
    }
    let marker = Marker {
        schema: pending::SCHEMA,
        run: None,
        scope: RunScope::User,
        install_dir: s.dir.clone(),
        journal: jp.clone(),
    };
    pending::write(&s.t.env, APP_ID, &marker).unwrap();
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(matches!(err, InstallError::PendingMismatch(_)), "{err:?}");
    assert!(s.marker());
    assert_eq!(look(&s), before);
}

#[test]
fn prepare_test_env_只認測試前綴() {
    let t = TestEnv::new();
    assert!(prepare_test_env(&t.env, &t.reg_root).is_ok());
    for bad in [
        r"Software\Microsoft\Windows",
        r"Software\DewTest\",
        r"Software\DewTest\..\x",
        "",
    ] {
        let env = Env::for_test(&t.root, bad);
        assert!(prepare_test_env(&env, bad).is_err(), "{bad}");
    }
}

#[test]
fn 安裝目錄只有程式本身的檔案() {
    let s = Setup::new();
    s.plain().unwrap();
    let mut names: Vec<String> = fs::read_dir(&s.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["a.txt", "app.exe", "d", "sub"]);
    let mut udir: Vec<String> = fs::read_dir(s.udir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    udir.sort();
    // 解除安裝資料夾：日誌、打包時放的圖示（任務單 026）、uninstall.exe。
    let mut want = [journal::FILE_NAME, ICON_PNG, UNINSTALL_EXE];
    want.sort();
    assert_eq!(udir, want);
}

#[test]
fn 解除安裝資料夾裡有沒_commit_的日誌_機碼不在_算裝過_不動() {
    let s = Setup::new();
    s.plain().unwrap();
    // 機碼拿掉（模擬解除安裝做到一半），日誌還在。
    let key = s.key();
    for v in [
        "DisplayName",
        "DisplayVersion",
        "Publisher",
        "InstallLocation",
        "DisplayIcon",
        "UninstallString",
        "QuietUninstallString",
        "EstimatedSize",
        "NoModify",
        "NoRepair",
    ] {
        registry::restore_value(RegRoot::Hkcu, &key, v, None).unwrap();
    }
    assert!(matches!(
        registry::delete_key_if_empty(RegRoot::Hkcu, &key).unwrap(),
        Outcome::Done
    ));
    // 日誌拿掉最後的 run_commit：不是一次完整的安裝，不猜，不接著拆（任務單 013）。
    let jp = s.udir().join(journal::FILE_NAME);
    let text = fs::read_to_string(&jp).unwrap();
    let mut lines: Vec<&str> = text.lines().collect();
    lines.pop();
    fs::write(&jp, lines.join("\n") + "\n").unwrap();
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(
        matches!(err, InstallError::AlreadyInstalled { version: None }),
        "{err:?}"
    );
    assert_eq!(look(&s), before);
}

#[test]
fn 標記的日誌指到舊位置_安裝目錄裡_不動() {
    let s = Setup::new();
    fs::create_dir_all(&s.dir).unwrap();
    let marker = Marker {
        schema: pending::SCHEMA,
        run: None,
        scope: RunScope::User,
        install_dir: s.dir.clone(),
        journal: s.dir.join(journal::FILE_NAME),
    };
    pending::write(&s.t.env, APP_ID, &marker).unwrap();
    // 標記在解除安裝資料夾裡，所以寫完標記才記錄環境的樣子。
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(matches!(err, InstallError::PendingCorrupt(_)), "{err:?}");
    assert!(s.marker());
    assert_eq!(look(&s), before);
}

#[test]
fn 解除安裝資料夾是_junction_擋下來_指過去的地方沒被動() {
    let s = Setup::new();
    let elsewhere = s.t.root.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let ud = s.udir();
    fs::create_dir_all(ud.parent().unwrap()).unwrap();
    let out = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(&ud)
        .arg(&elsewhere)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(
        matches!(&err, InstallError::Roots(r) if r.rule == crate::roots::Rule::ReparsePoint),
        "{err:?}"
    );
    // 動手之前就擋下：指過去的地方、安裝目錄、標記都沒動。
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    assert!(!s.dir.exists());
    assert_eq!(look(&s), before);
    assert!(!s.marker());
    fs::remove_dir(&ud).unwrap();
}

// ---- 任務單 017：進度、取消、事先檢查 ----

/// 多個檔案、中間夾一個 3 MB 的大檔案。內容是有規律的資料，xz 壓得快。
fn big_setup() -> Setup {
    let big: Vec<u8> = (0..3 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
    let files = vec![
        ("app.exe".to_string(), b"MZ-fake-main".to_vec()),
        ("a.txt".to_string(), "第一個檔案".as_bytes().to_vec()),
        ("data/big.bin".to_string(), big),
        ("data/c.txt".to_string(), b"after big".to_vec()),
        ("z.txt".to_string(), "最後一個".as_bytes().to_vec()),
    ];
    Setup::with_files(files)
}

/// 每一塊都回報，不節流（測試要看到大檔案中間的回報）。
fn every_chunk() -> Hooks {
    Hooks {
        report_every: Some(Duration::ZERO),
        ..Hooks::default()
    }
}

/// 第 `n` 個檔案之前所有檔案的大小加總。
fn offset_of(s: &Setup, n: usize) -> u64 {
    s.files[..n].iter().map(|(_, d)| d.len() as u64).sum()
}

fn total_of(s: &Setup) -> u64 {
    offset_of(s, s.files.len())
}

/// 取消後還原乾淨：結果是 `RolledBack { cause: Cancelled }`，環境跟安裝前一模一樣。
fn assert_cancelled_clean(
    s: &Setup,
    r: Result<InstallReport, InstallError>,
    before: &Look,
    what: &str,
) {
    match r {
        Err(ref e @ InstallError::RolledBack { ref cause, .. }) => {
            assert!(matches!(**cause, InstallError::Cancelled), "{what}：{e:?}");
            assert!(e.is_cancelled());
        }
        other => panic!("{what}：應該是取消後還原乾淨：{other:?}"),
    }
    assert!(!s.dir.exists(), "{what}：安裝資料夾還在");
    assert!(!s.udir().exists(), "{what}：解除安裝資料夾還在");
    assert!(!hkcu_key_exists(&s.key()), "{what}：解除安裝機碼還在");
    assert_untouched(s, before, what);
}

#[test]
fn 進度只會遞增_最後一次是全部_大檔案中間也有回報() {
    let s = big_setup();
    let total = total_of(&s);
    let big_start = offset_of(&s, 2);
    let big_end = offset_of(&s, 3);
    let cancel = AtomicBool::new(false);
    let mut seen = Vec::new();
    let report = s
        .go_watched(&every_chunk(), &mut |p| seen.push(p), &cancel)
        .unwrap();
    assert_installed(&s, &report);

    assert!(seen.iter().all(|p| p.total_bytes == total));
    assert!(
        seen.windows(2).all(|w| w[0].done_bytes < w[1].done_bytes),
        "進度要嚴格遞增"
    );
    assert_eq!(seen.last().unwrap().done_bytes, total);
    // 100% 只出現一次（最後）。
    assert_eq!(seen.iter().filter(|p| p.done_bytes == total).count(), 1);
    let inside = seen
        .iter()
        .filter(|p| p.done_bytes > big_start && p.done_bytes < big_end)
        .count();
    assert!(inside >= 2, "大檔案中間只有 {inside} 次回報");
}

#[test]
fn 正式的節流也是遞增_最後一次是全部() {
    let s = big_setup();
    let total = total_of(&s);
    let cancel = AtomicBool::new(false);
    let mut seen = Vec::new();
    let report = install_watched(&s.t.env, &s.exe, &s.dir, &mut |p| seen.push(p), &cancel).unwrap();
    assert_installed(&s, &report);
    assert!(seen.windows(2).all(|w| w[0].done_bytes < w[1].done_bytes));
    assert_eq!(
        seen.last().copied().unwrap(),
        Progress {
            done_bytes: total,
            total_bytes: total
        }
    );
}

#[test]
fn 寫到第n個檔案時取消_還原乾淨() {
    // 第一個、大檔案、大檔案後面一個、最後一個。
    for n in [0, 2, 3, 4] {
        let s = big_setup();
        let before = look(&s);
        let at = offset_of(&s, n);
        let cancel = AtomicBool::new(false);
        let r = s.go_watched(
            &every_chunk(),
            &mut |p| {
                if p.done_bytes >= at {
                    cancel.store(true, Ordering::Release);
                }
            },
            &cancel,
        );
        assert_cancelled_clean(&s, r, &before, &format!("第 {n} 個檔案"));
    }
}

#[test]
fn 大檔案寫到一半取消_還原乾淨() {
    let s = big_setup();
    let before = look(&s);
    let at = offset_of(&s, 2) + 1024 * 1024;
    let cancel = AtomicBool::new(false);
    let mut last = 0;
    let r = s.go_watched(
        &every_chunk(),
        &mut |p| {
            last = p.done_bytes;
            if p.done_bytes >= at {
                cancel.store(true, Ordering::Release);
            }
        },
        &cancel,
    );
    // 真的停在大檔案中間，不是寫完才停。
    assert!(last >= at && last < offset_of(&s, 3), "停在 {last}");
    assert_cancelled_clean(&s, r, &before, "大檔案中間");
}

#[test]
fn 每個停靠點取消_還原乾淨() {
    // `after_files` 就是寫 uninstall.exe 之前。
    for point in POINTS {
        let s = Setup::new();
        let before = look(&s);
        let hooks = Hooks {
            cancel_at: Some(point),
            ..Hooks::default()
        };
        let cancel = AtomicBool::new(false);
        let r = s.go_watched(&hooks, &mut |_| {}, &cancel);
        assert_cancelled_clean(&s, r, &before, point);
    }
}

#[test]
fn 一開始就取消_什麼都沒建() {
    let s = Setup::new();
    let before = look(&s);
    let cancel = AtomicBool::new(true);
    let mut called = false;
    let r = s.go_watched(&Hooks::default(), &mut |_| called = true, &cancel);
    assert!(matches!(r, Err(InstallError::Cancelled)), "{r:?}");
    assert!(r.unwrap_err().is_cancelled());
    assert!(!called, "沒開始就不該回報進度");
    assert!(!s.dir.exists());
    assert!(!s.udir().exists());
    assert_untouched(&s, &before, "一開始就取消");
}

#[test]
fn commit_之後才取消_照樣裝好() {
    let s = Setup::new();
    let total = total_of(&s);
    let cancel = AtomicBool::new(false);
    // 收到 100%（commit 之後）才按取消。
    let report = s
        .go_watched(
            &every_chunk(),
            &mut |p| {
                if p.done_bytes == total {
                    cancel.store(true, Ordering::Release);
                }
            },
            &cancel,
        )
        .unwrap();
    assert!(cancel.load(Ordering::Acquire));
    assert_installed(&s, &report);
}

#[test]
fn 一般失敗不算取消() {
    let s = Setup::new();
    let hooks = Hooks {
        fail_point: Some("after_files"),
        ..Hooks::default()
    };
    let e = s.go(&hooks).unwrap_err();
    assert!(matches!(e, InstallError::RolledBack { .. }), "{e:?}");
    assert!(!e.is_cancelled());
}

/// `check` 前後環境一模一樣，標記也還是原本的樣子。
/// `look` 只比日誌在不在（內容每次裝都不一樣），這裡另外比日誌和標記的內容一個 byte 都沒變。
fn check_untouched(s: &Setup) -> Check {
    let bytes = |p: PathBuf| fs::read(p).ok();
    let journal = || bytes(s.udir().join(journal::FILE_NAME));
    let marker_file = || bytes(pending::marker_path(&s.t.env, APP_ID).unwrap());
    let before = look(s);
    let marker = s.marker();
    let (journal_before, marker_before) = (journal(), marker_file());
    let c = check(&s.t.env, &s.exe).unwrap();
    assert_eq!(look(s), before, "check 動到了東西");
    assert_eq!(s.marker(), marker, "check 動到了未完成標記");
    assert!(journal() == journal_before, "check 動到了日誌");
    assert!(
        marker_file() == marker_before,
        "check 動到了未完成標記的內容"
    );
    c
}

#[test]
fn check_沒裝過() {
    let s = Setup::new();
    let c = check_untouched(&s);
    assert!(c.installed.is_none());
    assert!(!c.previous_unfinished);
    assert_eq!(c.manifest.app_id, APP_ID);
    assert_eq!(c.manifest.app_name, "測試程式");
    assert_eq!(c.install_dir, s.t.env.programs_dir.join("TestApp"));
    assert_eq!(c.kind, Kind::Fresh);
    assert_eq!(c.version_order, None);
    // 真的照它說的去裝，裝得起來。
    s.plain().unwrap();
}

#[test]
fn check_裝過了() {
    let s = Setup::new();
    s.plain().unwrap();
    let c = check_untouched(&s);
    assert_eq!(
        c.installed,
        Some(Installed {
            version: Some("1.2.3".into())
        })
    );
    assert!(!c.previous_unfinished);
    assert_eq!(c.kind, Kind::Reinstall);
    assert_eq!(c.version_order, Some(VersionOrder::Same));
    // 裝在哪以日誌為準（這個 Setup 裝到 Foo，不是預設的 TestApp）。
    assert_eq!(c.install_dir, s.dir);
    // 跟真的安裝的判斷一致：照重新安裝處理。
    s.plain().unwrap();
}

#[test]
fn check_有未完成標記() {
    // 寫到登錄表之後當掉：機碼已經在了，但安裝會先把它還原掉，所以不算裝過。
    for point in [
        "after_pending",
        "after_files",
        "after_registry",
        "before_commit",
    ] {
        let s = Setup::new();
        let hooks = Hooks {
            fail_point: Some(point),
            crash: true,
            ..Hooks::default()
        };
        assert!(s.go(&hooks).is_err());
        assert!(s.marker());
        let c = check_untouched(&s);
        assert!(c.installed.is_none(), "{point}：{c:?}");
        assert!(c.previous_unfinished, "{point}");
        assert_eq!(c.kind, Kind::Fresh, "{point}");
        assert_eq!(c.install_dir, s.t.env.programs_dir.join("TestApp"));
        // 跟真的安裝的判斷一致：收拾完上次的就裝得起來。
        let report = s.plain().unwrap();
        assert!(report.previous_cleanup.is_some(), "{point}");
    }
}

#[test]
fn check_解除安裝沒做完() {
    let s = Setup::new();
    s.plain().unwrap();
    // 只刪解除安裝資訊機碼，日誌留著，模擬解除安裝拆到登錄表之後就停了。
    let key = s.key();
    assert!(key.starts_with(&s.t.reg_root), "只能刪測試機碼底下的東西");
    let name = HSTRING::from(key.as_str());
    // SAFETY: 只刪測試機碼底下的解除安裝資訊機碼，name 以 0 結尾。
    let err = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &name) };
    assert_eq!(err, ERROR_SUCCESS);
    let c = check_untouched(&s);
    assert!(c.installed.is_none(), "{c:?}");
    assert!(c.uninstall_unfinished, "{c:?}");
    assert!(!c.previous_unfinished, "{c:?}");
    assert_eq!(c.kind, Kind::Fresh);
}

#[test]
fn check_裝完但標記沒刪掉_算裝過() {
    let s = Setup::new();
    let hooks = Hooks {
        fail_point: Some("after_commit"),
        crash: true,
        ..Hooks::default()
    };
    assert!(s.go(&hooks).is_err());
    assert!(s.marker());
    let c = check_untouched(&s);
    assert!(!c.previous_unfinished);
    assert!(c.installed.is_some());
    assert_eq!(c.kind, Kind::Reinstall);
    s.plain().unwrap();
}

// ---- 任務單 057：判斷是第一次、升級、重新安裝還是降版 ----
// 安裝檔裡的版本是 1.2.3；已經裝好的版本改日誌來模擬（版本以日誌為準）。

fn journal_path(s: &Setup) -> PathBuf {
    s.udir().join(journal::FILE_NAME)
}

/// 把日誌第一段記的版本改掉（登錄表的 `DisplayVersion` 不動，還是 1.2.3）。
fn set_journal_version(s: &Setup, v: &str) {
    let path = journal_path(s);
    let text = fs::read_to_string(&path).unwrap();
    let mut lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(
        lines[0].get("app_version").is_some(),
        "第一行要是 run_begin"
    );
    lines[0]["app_version"] = v.into();
    let out: String = lines.iter().map(|v| format!("{v}\n")).collect();
    fs::write(&path, out).unwrap();
}

/// 在裝好的日誌後面接一段（裝在同一個地方）。
fn next_run(s: &Setup, version: &str) -> JournalWriter {
    next_run_in(s, version, &s.dir)
}

fn next_run_in(s: &Setup, version: &str, dir: &Path) -> JournalWriter {
    JournalWriter::begin(
        &journal_path(s),
        RunBegin {
            scope: RunScope::User,
            app_id: APP_ID.into(),
            app_version: version.into(),
            install_dir: dir.to_path_buf(),
            install_dir_created: false,
            parents_created: 0,
        },
    )
    .unwrap()
}

fn upgrade_from(v: &str) -> Kind {
    Kind::Upgrade { from: v.into() }
}

/// 裝好、日誌版本改成 `v` 之後 check。
fn check_against(v: &str) -> (Setup, Check) {
    let s = Setup::new();
    s.plain().unwrap();
    set_journal_version(&s, v);
    let c = check_untouched(&s);
    (s, c)
}

#[test]
fn check_新版_升級_版本看日誌不看登錄表() {
    let (s, c) = check_against("1.0.0");
    assert_eq!(c.kind, upgrade_from("1.0.0"));
    assert_eq!(c.version_order, Some(VersionOrder::Newer));
    assert_eq!(
        c.installed,
        Some(Installed {
            version: Some("1.0.0".into())
        })
    );
    assert_eq!(c.install_dir, s.dir);
    assert!(!c.previous_unfinished);
    // 真的安裝也照升級處理。
    s.plain().unwrap();
}

#[test]
fn check_舊版_降版() {
    let (s, c) = check_against("2.0");
    assert_eq!(c.kind, Kind::Downgrade { from: "2.0".into() });
    assert_eq!(c.version_order, Some(VersionOrder::Older));
    assert_eq!(c.install_dir, s.dir);
}

#[test]
fn check_比不出來_當升級() {
    let (_, c) = check_against("nightly");
    assert_eq!(c.kind, upgrade_from("nightly"));
    assert_eq!(c.version_order, Some(VersionOrder::Unknown));
}

#[test]
fn check_兩段_取最後一段() {
    let s = Setup::new();
    s.plain().unwrap();
    set_journal_version(&s, "1.0");
    next_run(&s, "1.2.4").commit().unwrap();
    let c = check_untouched(&s);
    assert_eq!(
        c.kind,
        Kind::Downgrade {
            from: "1.2.4".into()
        }
    );
    assert_eq!(c.install_dir, s.dir);
}

#[test]
fn check_最後一段回滾完_看前面那段() {
    let s = Setup::new();
    s.plain().unwrap();
    next_run(&s, "9.0").abort().unwrap();
    let c = check_untouched(&s);
    assert_eq!(c.kind, Kind::Reinstall);
    assert!(!c.previous_unfinished);
}

/// 第二段開始了、還沒 commit 就當掉：日誌有那段，未完成標記也在。
fn crashed_second_run(s: &Setup, version: &str) {
    let w = next_run(s, version);
    let marker = pending::Marker {
        schema: pending::SCHEMA,
        run: Some(w.run_id().to_string()),
        scope: RunScope::User,
        install_dir: s.dir.clone(),
        journal: journal_path(s),
    };
    pending::write(&s.t.env, APP_ID, &marker).unwrap();
    drop(w);
}

#[test]
fn check_有標記_最後一段沒commit_當它已經還原_看前面那段() {
    let s = Setup::new();
    s.plain().unwrap();
    set_journal_version(&s, "1.0");
    crashed_second_run(&s, "1.2.3");
    let c = check_untouched(&s);
    assert!(c.previous_unfinished);
    assert_eq!(c.kind, upgrade_from("1.0"));
    assert_eq!(
        c.installed,
        Some(Installed {
            version: Some("1.0".into())
        })
    );
    assert_eq!(c.install_dir, s.dir);
}

#[test]
fn check_有標記_最後一段已經commit_看最後一段() {
    let s = Setup::new();
    s.plain().unwrap();
    set_journal_version(&s, "1.0");
    next_run(&s, "1.1").commit().unwrap();
    let marker = pending::Marker {
        schema: pending::SCHEMA,
        run: None,
        scope: RunScope::User,
        install_dir: s.dir.clone(),
        journal: journal_path(&s),
    };
    pending::write(&s.t.env, APP_ID, &marker).unwrap();
    let c = check_untouched(&s);
    assert!(!c.previous_unfinished);
    assert_eq!(c.kind, upgrade_from("1.1"));
}

#[test]
fn check_只有登錄表沒有日誌_認不得_照舊擋() {
    let s = Setup::new();
    s.plain().unwrap();
    fs::remove_file(journal_path(&s)).unwrap();
    let c = check_untouched(&s);
    assert_eq!(c.kind, Kind::Unrecognized);
    assert_eq!(c.version_order, None);
    // 版本退回登錄表的；裝到哪不猜，照預設。
    assert_eq!(
        c.installed,
        Some(Installed {
            version: Some("1.2.3".into())
        })
    );
    assert_eq!(c.install_dir, s.t.env.programs_dir.join("TestApp"));
    assert!(matches!(
        s.plain(),
        Err(InstallError::AlreadyInstalled { .. })
    ));
}

#[test]
fn check_日誌對不起來_認不得_照舊擋() {
    type Case = (&'static str, fn(&Setup));
    let cases: [Case; 3] = [
        ("兩段的安裝目錄不一樣", |s| {
            let other = s.t.env.programs_dir.join("Other");
            next_run_in(s, "2.0", &other).commit().unwrap();
        }),
        ("最後一段沒 commit、也沒有標記", |s| {
            drop(next_run(s, "2.0"));
        }),
        ("日誌讀不懂", |s| {
            fs::write(journal_path(s), "{壞掉\n").unwrap();
        }),
    ];
    for (name, prep) in cases {
        let s = Setup::new();
        s.plain().unwrap();
        prep(&s);
        let c = check_untouched(&s);
        assert_eq!(c.kind, Kind::Unrecognized, "{name}");
        assert!(c.installed.is_some(), "{name}");
        assert_eq!(
            c.install_dir,
            s.t.env.programs_dir.join("TestApp"),
            "{name}"
        );
    }
}

// ---- 任務單 026：打包時放的圖示存一份給解除安裝畫面 ----

#[test]
fn 有圖示_存成_icon_png_日誌有記() {
    let s = Setup::new();
    let report = s.plain().unwrap();
    assert_installed(&s, &report);
    let icon = s.udir().join(ICON_PNG);
    let png = test_icon();
    let runs = journal::read(&s.udir().join(journal::FILE_NAME)).unwrap();
    assert!(runs[0].ops.iter().any(|o| matches!(o,
        Op::CreateFile { path, size, crc32 }
            if *path == icon && *size == png.len() as u64 && *crc32 == crc32fast::hash(&png))));
}

#[test]
fn 沒圖示_不寫也不記() {
    let s = Setup::without_icon();
    let report = s.plain().unwrap();
    assert_installed(&s, &report);
    let runs = journal::read(&s.udir().join(journal::FILE_NAME)).unwrap();
    assert!(!runs[0].ops.iter().any(|o| matches!(o,
        Op::CreateFile { path, .. } if path.ends_with(ICON_PNG))));
}

#[test]
fn 停在寫完圖示之後_回滾連圖示一起收掉() {
    let s = Setup::new();
    let hooks = Hooks {
        fail_point: Some("after_icon"),
        ..Hooks::default()
    };
    match s.go(&hooks) {
        Err(InstallError::RolledBack { report, .. }) => assert!(report.is_clean()),
        other => panic!("{other:?}"),
    }
    assert!(!s.udir().exists(), "解除安裝資料夾還在");
    assert!(!s.dir.exists());
}

// ---- 任務單 200：解除安裝畫面的外觀存成 screen.json ----

/// 測試用的背景圖和箭頭：只有 PNG 的檔頭。安裝只讀檔頭，不解碼。`tag` 讓內容彼此不同。
pub(crate) fn test_picture(tag: u8) -> Vec<u8> {
    let mut v = payload::PNG_SIGNATURE.to_vec();
    v.extend_from_slice(&13u32.to_be_bytes());
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&10u32.to_be_bytes());
    v.extend_from_slice(&10u32.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0, tag]);
    v
}

fn screen_path(s: &Setup) -> PathBuf {
    s.udir().join(SCREEN_JSON)
}

/// 依照目前安裝檔的清單，`screen.json` 應有的內容。
fn screen_json(s: &Setup) -> Vec<u8> {
    let payload = payload::open(&s.exe).unwrap().unwrap();
    UninstallScreen::from_manifest(payload.manifest())
        .to_json()
        .unwrap()
}

/// 日誌第 `run` 段裡動到 `screen.json` 的項目。
fn screen_ops(s: &Setup, run: usize) -> Vec<Op> {
    let path = screen_path(s);
    journal::read(&journal_path(s)).unwrap()[run]
        .ops
        .iter()
        .filter(|o| {
            matches!(o,
                Op::CreateFile { path: p, .. }
                | Op::ReplaceFile { path: p, .. }
                | Op::RemoveFile { path: p, .. }
                    if *p == path)
        })
        .cloned()
        .collect()
}

/// 裝好 1.0，再把安裝檔換成 2.0。`old`、`new` 是兩版有沒有背景圖。
fn screen_upgrade(old: bool, new: bool) -> Setup {
    let mut s = Setup::new();
    s.version = "1.0".into();
    s.background = old.then(|| test_picture(1));
    s.rebuild();
    s.plain().unwrap();
    s.files = v2_files();
    s.version = "2.0".into();
    s.background = new.then(|| test_picture(2));
    s.rebuild();
    s
}

fn assert_no_backups(s: &Setup, what: &str) {
    assert!(backup_dirs(s).is_empty(), "{what}：備份資料夾還在");
    assert!(side_backups(s).is_empty(), "{what}：備份檔案還在");
}

#[test]
fn 有背景_存成_screen_json_日誌有記() {
    let mut s = Setup::new();
    s.background = Some(test_picture(1));
    s.rebuild();
    let report = s.plain().unwrap();
    assert_installed(&s, &report);
    let want = screen_json(&s);
    assert_ne!(want, b"{}");
    assert_eq!(fs::read(screen_path(&s)).unwrap(), want);
    let ops = screen_ops(&s, 0);
    assert!(
        matches!(ops.as_slice(), [Op::CreateFile { size, crc32, .. }]
            if *size == want.len() as u64 && *crc32 == crc32fast::hash(&want)),
        "{ops:?}"
    );
}

#[test]
fn 沒有背景和箭頭_不寫也不記畫面設定檔() {
    let s = Setup::new();
    s.plain().unwrap();
    assert!(!screen_path(&s).exists());
    assert!(screen_ops(&s, 0).is_empty());
}

#[test]
fn 只有自訂箭頭_也寫畫面設定檔() {
    let mut s = Setup::new();
    s.arrow_png = Some(test_picture(3));
    s.rebuild();
    s.plain().unwrap();
    assert_eq!(fs::read(screen_path(&s)).unwrap(), screen_json(&s));
    assert_eq!(screen_ops(&s, 0).len(), 1);
}

#[test]
fn 停在寫完畫面設定檔之後_回滾全部收掉() {
    let mut s = Setup::new();
    s.background = Some(test_picture(1));
    s.rebuild();
    let hooks = Hooks {
        fail_point: Some("after_screen"),
        ..Hooks::default()
    };
    match s.go(&hooks) {
        Err(InstallError::RolledBack { report, .. }) => assert!(report.is_clean()),
        other => panic!("{other:?}"),
    }
    assert!(!s.udir().exists(), "解除安裝資料夾還在");
    assert!(!s.dir.exists());
}

#[test]
fn 升級_畫面設定檔() {
    for (old, new) in [(false, false), (false, true), (true, false), (true, true)] {
        let what = format!("舊版 {old}、新版 {new}");
        let s = screen_upgrade(old, new);
        let old_bytes = fs::read(screen_path(&s)).ok();
        assert_eq!(old_bytes.is_some(), old, "{what}");
        let report = s.plain().unwrap();
        assert_current(&s, 2);
        let ops = screen_ops(&s, 1);
        match (old, new) {
            (false, false) => {
                assert!(!screen_path(&s).exists(), "{what}");
                assert!(ops.is_empty(), "{what}：{ops:?}");
            }
            (false, true) => {
                assert_eq!(fs::read(screen_path(&s)).unwrap(), screen_json(&s));
                assert!(
                    matches!(ops.as_slice(), [Op::CreateFile { .. }]),
                    "{what}：{ops:?}"
                );
            }
            (true, _) => {
                let got = fs::read(screen_path(&s)).unwrap();
                assert_eq!(got, screen_json(&s), "{what}");
                assert_eq!(got == b"{}", !new, "{what}");
                assert_ne!(Some(got), old_bytes, "{what}");
                assert!(
                    matches!(ops.as_slice(), [Op::ReplaceFile { .. }]),
                    "{what}：{ops:?}"
                );
            }
        }
        assert_no_backups(&s, &what);
        assert!(report.left_behind.is_empty(), "{what}");
        assert!(report.kept_beside.is_empty(), "{what}");
    }
}

#[test]
fn 升級停在畫面設定檔的停靠點_還原成舊版() {
    for new in [true, false] {
        for name in [
            "before_replace_screen",
            "after_backup_screen",
            "after_screen",
        ] {
            let what = format!("新版 {new}、{name}");
            let s = screen_upgrade(true, new);
            let before = fs::read(screen_path(&s)).unwrap();
            let old_journal = journal_bytes(&s);
            match s.go(&hooks_at(name, 0, false, false)) {
                Err(InstallError::RolledBack { report, .. }) => {
                    assert!(report.is_clean(), "{what}")
                }
                other => panic!("{what}：{other:?}"),
            }
            assert_eq!(fs::read(screen_path(&s)).unwrap(), before, "{what}");
            assert_no_backups(&s, &what);
            assert_aborted(&s, &old_journal, name);
        }
    }
}

#[test]
fn 畫面設定檔的位置是資料夾_升級失敗而且不動它() {
    for new in [true, false] {
        let s = screen_upgrade(false, new);
        fs::create_dir(screen_path(&s)).unwrap();
        let inside = screen_path(&s).join("mine.txt");
        fs::write(&inside, "使用者的檔案").unwrap();
        match s.plain() {
            Err(InstallError::RolledBack { report, .. }) => assert!(report.is_clean(), "{new}"),
            other => panic!("{new}：{other:?}"),
        }
        assert!(screen_path(&s).is_dir(), "{new}");
        assert_eq!(fs::read(&inside).unwrap(), "使用者的檔案".as_bytes());
        assert_eq!(reg_string(&s.key(), "DisplayVersion").unwrap(), "1.0");
    }
}

#[test]
fn 跨磁碟區_畫面設定檔也備份在解除安裝資料夾() {
    let s = screen_upgrade(true, true);
    s.go(&side_hooks(None, false)).unwrap();
    assert_current(&s, 2);
    assert_eq!(fs::read(screen_path(&s)).unwrap(), screen_json(&s));
    let ops = screen_ops(&s, 1);
    match ops.as_slice() {
        [Op::ReplaceFile { backup, .. }] => assert_eq!(backup.parent().unwrap(), s.udir()),
        other => panic!("{other:?}"),
    }
    assert_no_backups(&s, "更新成功");

    for crash in [false, true] {
        let s = screen_upgrade(true, true);
        let before = fs::read(screen_path(&s)).unwrap();
        assert!(
            s.go(&side_hooks(Some("after_backup_screen"), crash))
                .is_err()
        );
        if crash {
            assert!(!screen_path(&s).exists(), "舊檔應該在備份位置");
            cleanup_previous(s.env(), APP_ID, &mut |_| {}).unwrap();
            assert!(!s.marker());
        }
        assert_eq!(fs::read(screen_path(&s)).unwrap(), before, "{crash}");
        assert_no_backups(&s, "還原");
    }
}

#[test]
fn 使用中的檔案_包括原本就有的畫面設定檔() {
    for (old, new) in [(true, false), (true, true), (false, true)] {
        let s = screen_upgrade(old, new);
        let files = files_in_use_check(s.env(), &s.exe, &s.dir);
        assert!(files.contains(&s.dir.join("app.exe")), "{files:?}");
        assert_eq!(
            files.contains(&screen_path(&s)),
            old,
            "舊版 {old}、新版 {new}：{files:?}"
        );
    }
}

// ---- 任務單 058：升級、重新安裝、降版時只寫有變的檔案 ----
// 實驗 12 的情境：舊版 1.0 裝好之後，使用者改了一個檔案、放了一個自己的檔案，再裝新版 2.0。

fn v1_files() -> Vec<(String, Vec<u8>)> {
    Setup::new().files
}

fn v2_files() -> Vec<(String, Vec<u8>)> {
    [
        // 內容有變：取代。
        ("app.exe", "MZ-fake-main-v2"),
        // 沒變：跳過。
        ("a.txt", "第一個檔案"),
        // 內容有變：取代。
        ("sub/b.txt", "bbb v2"),
        // 新增（連資料夾）：新建。
        ("new/n.txt", "新檔案"),
        // `sub/deep/c.dat` 和 `d/e.txt` 新版沒有。
    ]
    .iter()
    .map(|(p, d)| (p.to_string(), d.as_bytes().to_vec()))
    .collect()
}

fn path_of(s: &Setup, rel: &str) -> PathBuf {
    let mut p = s.dir.clone();
    p.extend(rel.split('/'));
    p
}

/// 裝好 1.0，再把安裝檔換成 2.0。
fn ready_to_upgrade() -> Setup {
    let mut s = Setup::new();
    s.version = "1.0".into();
    s.rebuild();
    s.plain().unwrap();
    s.files = v2_files();
    s.version = "2.0".into();
    s.rebuild();
    s
}

/// 使用者改了舊版有、新版沒有的 `sub/deep/c.dat`，另外放了一個自己的檔案。
fn user_edits(s: &Setup) {
    fs::write(path_of(s, "sub/deep/c.dat"), "使用者改過的內容").unwrap();
    fs::write(path_of(s, "mine.txt"), "使用者自己的檔案").unwrap();
}

/// 備份資料夾的名字裡有 run 識別碼，每次不一樣；比較前換成固定的。
fn norm(mut l: Look) -> Look {
    l.fs =
        l.fs.into_iter()
            .map(|(k, v)| {
                let k = k
                    .split('\\')
                    .map(|c| if c.starts_with(".dew-") { ".dew-X" } else { c })
                    .collect::<Vec<_>>()
                    .join("\\");
                (k, v)
            })
            .collect();
    l
}

fn backup_dirs(s: &Setup) -> Vec<PathBuf> {
    fs::read_dir(&s.dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(crate::product::BACKUP_PREFIX)
        })
        .collect()
}

fn journal_bytes(s: &Setup) -> Vec<u8> {
    fs::read(journal_path(s)).unwrap()
}

/// 升級完成之後（新版 `s.files`、`s.version`）該有的樣子，日誌多一段，最後一行是 run_commit。
fn assert_current(s: &Setup, runs_expected: usize) {
    for (p, d) in &s.files {
        assert_eq!(&fs::read(path_of(s, p)).unwrap(), d, "{p}");
    }
    let un = fs::read(s.udir().join(UNINSTALL_EXE)).unwrap();
    let stub = fs::read(&s.exe).unwrap();
    assert_eq!(un[..], stub[..STUB_LEN]);
    match &s.icon {
        Some(png) => assert_eq!(&fs::read(s.udir().join(ICON_PNG)).unwrap(), png),
        None => assert!(!s.udir().join(ICON_PNG).exists()),
    }
    let key = s.key();
    assert_eq!(reg_string(&key, "DisplayVersion").unwrap(), s.version);
    assert_eq!(reg_string(&key, "DisplayName").unwrap(), "測試程式");
    assert!(!s.marker(), "未完成標記應該已經刪掉");
    let text = String::from_utf8(journal_bytes(s)).unwrap();
    assert!(
        text.lines()
            .last()
            .unwrap()
            .contains(r#""op":"run_commit""#),
        "最後一行不是 run_commit"
    );
    let runs = journal::read(&journal_path(s)).unwrap();
    assert_eq!(runs.len(), runs_expected);
    assert!(runs.last().unwrap().committed);
}

#[test]
fn 升級_新增_取代_沒變_搬走_使用者的檔案不動() {
    let s = ready_to_upgrade();
    user_edits(&s);
    let old_journal = journal_bytes(&s);
    let report = s.plain().unwrap();
    assert!(report.previous_cleanup.is_none());
    assert_current(&s, 2);

    // 前面那段原封不動，只往後加。
    assert!(journal_bytes(&s).starts_with(&old_journal));
    // 新版沒有、使用者沒改的：搬走。改過的、使用者自己的：留著。
    assert!(!path_of(&s, "d/e.txt").exists());
    assert_eq!(
        fs::read(path_of(&s, "sub/deep/c.dat")).unwrap(),
        "使用者改過的內容".as_bytes()
    );
    assert_eq!(
        fs::read(path_of(&s, "mine.txt")).unwrap(),
        "使用者自己的檔案".as_bytes()
    );

    let runs = journal::read(&journal_path(&s)).unwrap();
    let run = &runs[1];
    assert_eq!(run.begin.app_version, "2.0");
    assert!(!run.begin.install_dir_created);
    let names: Vec<(&str, PathBuf)> = run
        .ops
        .iter()
        .filter_map(|o| match o {
            Op::ReplaceFile { path, .. } => Some(("replace", path.clone())),
            Op::RemoveFile { path, .. } => Some(("remove", path.clone())),
            Op::CreateFile { path, .. } => Some(("create", path.clone())),
            _ => None,
        })
        .collect();
    let has = |kind: &str, p: PathBuf| names.iter().any(|(k, q)| *k == kind && *q == p);
    assert!(has("replace", path_of(&s, "app.exe")));
    assert!(has("replace", path_of(&s, "sub/b.txt")));
    assert!(has("create", path_of(&s, "new/n.txt")));
    assert!(has("remove", path_of(&s, "d/e.txt")));
    assert!(has("replace", s.udir().join(UNINSTALL_EXE)));
    assert!(has("replace", s.udir().join(ICON_PNG)));
    // 沒變的 a.txt、改過的 c.dat 都沒有任何紀錄。
    for p in ["a.txt", "sub/deep/c.dat"] {
        assert!(
            !run.ops.iter().any(|o| matches!(o,
                Op::ReplaceFile { path, .. } | Op::RemoveFile { path, .. } | Op::CreateFile { path, .. }
                    if *path == path_of(&s, p))),
            "{p}"
        );
    }
    // 新建的資料夾有記，原本就有的沒記。
    assert!(
        run.ops
            .iter()
            .any(|o| matches!(o, Op::CreateDir { path } if *path == path_of(&s, "new")))
    );
    assert!(
        !run.ops
            .iter()
            .any(|o| matches!(o, Op::CreateDir { path } if *path == path_of(&s, "sub")))
    );

    // 收尾（任務單 059）：備份的舊檔都沒改過，全部刪掉，備份資料夾也不在了。
    assert!(backup_dirs(&s).is_empty());
    assert!(report.kept_beside.is_empty());
    assert!(report.left_behind.is_empty());
    assert!(report.warnings.is_empty());
}

#[test]
fn 升級之後解除安裝_只留下使用者的東西和備份() {
    let s = ready_to_upgrade();
    user_edits(&s);
    s.plain().unwrap();
    let done = uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap();
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
    assert!(!s.udir().exists());
    assert!(!s.t.env.start_menu_dir.join("測試程式.lnk").exists());
    assert!(!path_of(&s, "app.exe").exists());
    assert!(!path_of(&s, "new").exists());
    assert!(!path_of(&s, "a.txt").exists());
    assert!(path_of(&s, "sub/deep/c.dat").exists());
    assert!(path_of(&s, "mine.txt").exists());
    assert!(!done.kept_files.is_empty());
    // 收尾已經把備份和備份資料夾刪掉了。
    assert!(backup_dirs(&s).is_empty());
}

#[test]
fn 沒改過的舊檔才搬走_改過的留下() {
    let s = ready_to_upgrade();
    // 沒有 user_edits：c.dat 也是沒改過的，會一起搬走。
    s.plain().unwrap();
    assert!(!path_of(&s, "sub/deep/c.dat").exists());
    assert!(!path_of(&s, "d/e.txt").exists());
    // 收尾把六個備份都刪掉，備份資料夾也不在了。
    assert!(backup_dirs(&s).is_empty());
}

#[test]
fn 重新安裝_修復缺的和壞的() {
    let s = Setup::new();
    s.plain().unwrap();
    // 刪一個、弄壞一個。
    fs::remove_file(path_of(&s, "a.txt")).unwrap();
    fs::write(path_of(&s, "sub/b.txt"), "壞掉了").unwrap();
    let report = s.plain().unwrap();
    assert!(report.previous_cleanup.is_none());
    assert_current(&s, 2);
    let runs = journal::read(&journal_path(&s)).unwrap();
    let ops = &runs[1].ops;
    assert!(
        ops.iter()
            .any(|o| matches!(o, Op::CreateFile { path, .. } if *path == path_of(&s, "a.txt")))
    );
    assert!(
        ops.iter().any(
            |o| matches!(o, Op::ReplaceFile { path, .. } if *path == path_of(&s, "sub/b.txt"))
        )
    );
    // 其他檔案沒有紀錄。
    for p in ["app.exe", "sub/deep/c.dat", "d/e.txt"] {
        assert!(
            !ops.iter().any(|o| matches!(o,
                Op::ReplaceFile { path, .. } | Op::CreateFile { path, .. }
                    if *path == path_of(&s, p))),
            "{p}"
        );
    }
    // 備份：壞掉的 b.txt、uninstall.exe、icon.png。收尾把後兩個刪掉，
    // 壞掉的 b.txt 跟日誌記的不一樣，視為使用者改過，改名留在原資料夾。
    assert!(backup_dirs(&s).is_empty());
    assert_eq!(report.kept_beside, vec![path_of(&s, "sub/b (1.2.3).txt")]);
    assert_eq!(
        fs::read(path_of(&s, "sub/b (1.2.3).txt")).unwrap(),
        "壞掉了".as_bytes()
    );
    uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap();
    assert!(!s.dir.join("app.exe").exists());
}

#[test]
fn 降版_換成舊版的檔案() {
    let mut s = Setup::new();
    s.files = v2_files();
    s.version = "2.0".into();
    s.rebuild();
    s.plain().unwrap();
    s.files = v1_files();
    s.version = "1.0".into();
    s.rebuild();
    let c = check(&s.t.env, &s.exe).unwrap();
    assert_eq!(c.kind, Kind::Downgrade { from: "2.0".into() });
    s.plain().unwrap();
    assert_current(&s, 2);
    assert!(!path_of(&s, "new/n.txt").exists());
    assert!(path_of(&s, "d/e.txt").exists());
    uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap();
    assert!(!s.udir().exists());
}

#[test]
fn 磁碟上已經是新版內容但日誌記的不一樣_照樣取代() {
    let s = ready_to_upgrade();
    // 使用者先手動把 sub/b.txt 換成新版的內容：日誌記的還是舊內容，所以不能跳過。
    fs::write(path_of(&s, "sub/b.txt"), "bbb v2").unwrap();
    s.plain().unwrap();
    assert_current(&s, 2);
    let runs = journal::read(&journal_path(&s)).unwrap();
    assert!(
        runs[1].ops.iter().any(
            |o| matches!(o, Op::ReplaceFile { path, .. } if *path == path_of(&s, "sub/b.txt"))
        )
    );
}

#[test]
fn 日誌記的跟新版一樣但磁碟上被改過_取代() {
    let s = Setup::new();
    s.plain().unwrap();
    // 大小一樣、內容不一樣：要靠 CRC32 才分得出來。
    let p = path_of(&s, "a.txt");
    let mut data = fs::read(&p).unwrap();
    *data.last_mut().unwrap() ^= 1;
    fs::write(&p, &data).unwrap();
    s.plain().unwrap();
    assert_current(&s, 2);
    let runs = journal::read(&journal_path(&s)).unwrap();
    assert!(
        runs[1]
            .ops
            .iter()
            .any(|o| matches!(o, Op::ReplaceFile { path, .. } if *path == p))
    );
}

#[test]
fn 要取代的目標是資料夾_回滾_舊的都還在() {
    let s = ready_to_upgrade();
    user_edits(&s);
    // 新版要寫 sub/b.txt，磁碟上卻是同名的資料夾。
    fs::remove_file(path_of(&s, "sub/b.txt")).unwrap();
    fs::create_dir(path_of(&s, "sub/b.txt")).unwrap();
    let before = norm(look(&s));
    let old_journal = journal_bytes(&s);
    match s.plain() {
        Err(InstallError::RolledBack { cause, report }) => {
            assert!(report.is_clean());
            assert!(cause.to_string().contains("不是一般檔案"), "{cause}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(norm(look(&s)), before);
    assert_aborted(&s, &old_journal, "");
}

/// 日誌前面的部分沒變，後面多了一段，最後一行是 abort，標記不在。
/// 失敗在 `run_begin` 寫進去之前（`after_pending`）日誌完全沒變。
fn assert_aborted(s: &Setup, old_journal: &[u8], name: &str) {
    let now = journal_bytes(s);
    assert!(now.starts_with(old_journal), "前面的紀錄被動到了");
    if name == "after_pending" {
        assert_eq!(now, old_journal, "{name}：日誌不該有變");
        assert!(!s.marker());
        return;
    }
    let text = String::from_utf8(now).unwrap();
    assert!(
        text.lines().last().unwrap().contains(r#""op":"abort""#),
        "最後一行不是 abort"
    );
    let runs = journal::read(&journal_path(s)).unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs[0].committed && runs[1].aborted);
    assert!(!s.marker());
}

const GATES: [&str; 5] = [
    "before_replace",
    "after_backup",
    "after_replace",
    "before_remove_file",
    "after_remove_file",
];

/// 升級流程所有的停靠點（名稱、第幾個）。取代的檔案有 app.exe 和 sub/b.txt 兩個，搬走的只有 d/e.txt。
const UPGRADE_POINTS: [(&str, usize); 30] = [
    ("after_pending", 0),
    ("after_begin", 0),
    ("after_backup_dir", 0),
    ("before_replace", 0),
    ("after_backup", 0),
    ("after_replace", 0),
    ("before_replace", 1),
    ("after_backup", 1),
    ("after_replace", 1),
    ("after_files", 0),
    ("before_remove_file", 0),
    ("after_remove_file", 0),
    ("after_remove", 0),
    ("before_replace_uninstall_exe", 0),
    ("after_backup_uninstall_exe", 0),
    ("after_uninstall_exe", 0),
    ("before_replace_icon", 0),
    ("after_backup_icon", 0),
    ("after_icon", 0),
    ("after_screen", 0),
    ("after_registry", 0),
    ("before_remove_shortcut", 0),
    ("after_remove_shortcut", 0),
    ("after_desktop", 0),
    ("after_file_types", 0),
    ("after_path", 0),
    ("before_commit", 0),
    // 下面三個是沒有取代那麼多檔案的情況：第 0 個以外的不存在，所以不會觸發。
    ("before_remove_file", 1),
    ("after_replace", 2),
    ("after_commit", 0),
];

fn hooks_at(name: &'static str, n: usize, crash: bool, cancel: bool) -> Hooks {
    let mut h = Hooks {
        crash,
        ..Hooks::default()
    };
    match (GATES.contains(&name), cancel) {
        (true, false) => h.fail_nth = Some((name, n)),
        (true, true) => h.cancel_nth = Some((name, n)),
        (false, false) => h.fail_point = Some(name),
        (false, true) => h.cancel_at = Some(name),
    }
    h
}

/// 在還沒 commit 的停靠點（也就是會被回滾的）。
fn rolls_back(name: &str, n: usize) -> bool {
    // 不存在的第幾個停靠點不會觸發，整個升級照樣成功。
    let missing = (name == "before_remove_file" && n >= 1) || (name == "after_replace" && n >= 2);
    !missing && name != "after_commit"
}

#[test]
fn 停靠點清單與全新安裝走過的一致() {
    let s = Setup::new();
    let hooks = Hooks::default();
    s.go(&hooks).unwrap();
    let seen = hooks.seen.lock().unwrap().clone();
    let mut want: Vec<&str> = POINTS.to_vec();
    want.push("after_commit");
    assert_eq!(seen, want);
}

#[test]
fn 停靠點清單與升級走過的一致() {
    /// `UPGRADE_POINTS` 依走到的順序排的項數。後面三項是不存在的第幾個和 `after_commit`，不比對。
    const WALKED: usize = 27;
    let s = ready_to_upgrade();
    user_edits(&s);
    let hooks = Hooks::default();
    s.go(&hooks).unwrap();
    let seen = hooks.seen.lock().unwrap().clone();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut got: Vec<(&str, usize)> = Vec::new();
    for name in seen {
        let n = counts.entry(name).or_insert(0);
        got.push((name, *n));
        *n += 1;
    }
    let mut want: Vec<(&str, usize)> = UPGRADE_POINTS[..WALKED].to_vec();
    want.push(("after_commit", 0));
    assert_eq!(got, want);
}

#[test]
fn 每個停靠點失敗_只還原這一段_日誌留著() {
    let probe = ready_to_upgrade();
    user_edits(&probe);
    probe.plain().unwrap();
    let want = norm(look(&probe));

    for (name, n) in UPGRADE_POINTS {
        let s = ready_to_upgrade();
        user_edits(&s);
        let before = norm(look(&s));
        let old_journal = journal_bytes(&s);
        let r = s.go(&hooks_at(name, n, false, false));
        if !rolls_back(name, n) {
            let report = r.unwrap_or_else(|e| panic!("{name}#{n}：{e:?}"));
            if name == "after_commit" {
                // commit 之後刪標記失敗只是警告，標記還在。
                assert_eq!(report.warnings.len(), 1);
                assert!(s.marker());
                assert_eq!(norm(look(&s)), want, "{name}#{n}");
                continue;
            }
            assert_current(&s, 2);
            assert_eq!(norm(look(&s)), want, "{name}#{n}");
            continue;
        }
        match r {
            Err(InstallError::RolledBack { report, .. }) => {
                assert!(report.is_clean(), "{name}#{n}")
            }
            other => panic!("{name}#{n}：{other:?}"),
        }
        assert_eq!(norm(look(&s)), before, "{name}#{n}：沒有回到升級之前");
        assert_aborted(&s, &old_journal, name);
        assert!(backup_dirs(&s).is_empty(), "{name}#{n}：備份資料夾還在");
        // 舊版完整：解除安裝資料夾、機碼都還在，版本還是 1.0。
        assert_eq!(reg_string(&s.key(), "DisplayVersion").unwrap(), "1.0");
        // 之後再升級一次可以成功，結果跟一次成功的一樣。
        s.plain()
            .unwrap_or_else(|e| panic!("{name}#{n}：再升級 {e:?}"));
        assert_current(&s, if name == "after_pending" { 2 } else { 3 });
        assert_eq!(norm(look(&s)), want, "{name}#{n}：再升級的結果不一樣");
    }
}

#[test]
fn 每個停靠點取消_舊版完整回來() {
    for (name, n) in UPGRADE_POINTS {
        if !rolls_back(name, n) {
            continue;
        }
        let s = ready_to_upgrade();
        user_edits(&s);
        let before = norm(look(&s));
        let old_journal = journal_bytes(&s);
        let cancel = AtomicBool::new(false);
        let r = s.go_watched(&hooks_at(name, n, false, true), &mut |_| {}, &cancel);
        let err = r.unwrap_err();
        assert!(err.is_cancelled(), "{name}#{n}：{err:?}");
        match &err {
            InstallError::RolledBack { report, .. } => assert!(report.is_clean(), "{name}#{n}"),
            other => panic!("{name}#{n}：{other:?}"),
        }
        assert_eq!(norm(look(&s)), before, "{name}#{n}");
        assert_aborted(&s, &old_journal, name);
    }
}

#[test]
fn 每個停靠點當機_再裝一次_回到升級之前再升級完() {
    let probe = ready_to_upgrade();
    user_edits(&probe);
    probe.plain().unwrap();
    let want = norm(look(&probe));

    for (name, n) in UPGRADE_POINTS {
        if !rolls_back(name, n) {
            continue;
        }
        let s = ready_to_upgrade();
        user_edits(&s);
        let old_journal = journal_bytes(&s);
        assert!(s.go(&hooks_at(name, n, true, false)).is_err(), "{name}#{n}");
        // 當機：什麼都沒收，標記還在。
        assert!(s.marker(), "{name}#{n}：標記不見了");
        let report = s.plain().unwrap_or_else(|e| panic!("{name}#{n}：{e:?}"));
        assert!(report.previous_cleanup.is_some(), "{name}#{n}");
        assert_current(&s, if name == "after_pending" { 2 } else { 3 });
        assert_eq!(norm(look(&s)), want, "{name}#{n}");
        // 當機那一段是 abort，前面的紀錄沒被動到。
        assert!(journal_bytes(&s).starts_with(&old_journal));
        let runs = journal::read(&journal_path(&s)).unwrap();
        // 當機在 run_begin 寫進去之前（after_pending）日誌裡沒有那一段。
        if name == "after_pending" {
            assert_eq!(runs.len(), 2, "{name}#{n}");
        } else {
            assert!(runs[1].aborted, "{name}#{n}");
        }
    }
}

#[test]
fn commit_之後當機_是升級後的樣子_下次只刪標記() {
    let s = ready_to_upgrade();
    user_edits(&s);
    assert!(s.go(&hooks_at("after_commit", 0, true, false)).is_err());
    assert!(s.marker());
    let runs = journal::read(&journal_path(&s)).unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs[1].committed);
    for (p, d) in &s.files {
        assert_eq!(&fs::read(path_of(&s, p)).unwrap(), d, "{p}");
    }
    assert_eq!(reg_string(&s.key(), "DisplayVersion").unwrap(), "2.0");
    let c = check_untouched(&s);
    assert_eq!(c.kind, Kind::Reinstall);
    // 下次安裝檔只刪標記（不還原），再接著當成重新安裝。
    let report = s.plain().unwrap();
    assert!(report.previous_cleanup.is_some());
    assert_current(&s, 3);
}

#[test]
fn 第n次記日誌失敗_回滾和當機都回到升級之前() {
    let probe = ready_to_upgrade();
    user_edits(&probe);
    probe.plain().unwrap();
    let want = norm(look(&probe));

    for crash in [false, true] {
        let mut n = 0;
        loop {
            let s = ready_to_upgrade();
            user_edits(&s);
            let before = norm(look(&s));
            let old_journal = journal_bytes(&s);
            let hooks = Hooks {
                fail_record_at: Some(n),
                crash,
                batch_files: Some(2),
                ..Hooks::default()
            };
            match s.go(&hooks) {
                Ok(_) => {
                    assert_current(&s, 2);
                    break;
                }
                Err(InstallError::RolledBack { report, .. }) if !crash => {
                    assert!(report.is_clean(), "n={n}");
                    assert_eq!(norm(look(&s)), before, "n={n}");
                    assert_aborted(&s, &old_journal, "");
                }
                Err(InstallError::Step { .. }) if crash => {
                    assert!(s.marker(), "n={n}");
                    let report = s.plain().unwrap_or_else(|e| panic!("n={n}：{e:?}"));
                    assert!(report.previous_cleanup.is_some(), "n={n}");
                    assert_current(&s, 3);
                    assert_eq!(norm(look(&s)), want, "n={n}");
                }
                Err(e) => panic!("n={n} crash={crash}：{e:?}"),
            }
            n += 1;
        }
        // 備份資料夾、取代 2 個、搬走 1 個、新建 1 個（含資料夾）、uninstall.exe、icon、登錄表……
        assert!(n >= 8, "只跑了 {n} 個失敗點");
    }
}

#[test]
fn 當機時日誌最後一行寫到一半_再裝一次照樣收拾() {
    let s = ready_to_upgrade();
    user_edits(&s);
    let old_journal = journal_bytes(&s);
    assert!(
        s.go(&hooks_at("after_backup", 0, true, false)).is_err(),
        "應該當機"
    );
    // 模擬寫到一半被殺掉：最後多一行不完整的。
    let mut f = fs::OpenOptions::new()
        .append(true)
        .open(journal_path(&s))
        .unwrap();
    std::io::Write::write_all(&mut f, br#"{"schema":1,"op":"replace_fi"#).unwrap();
    drop(f);
    s.plain().unwrap();
    assert_current(&s, 3);
    assert!(journal_bytes(&s).starts_with(&old_journal));
}

#[test]
fn 取消時進度照常回報_跳過的檔案也算() {
    let s = ready_to_upgrade();
    let cancel = AtomicBool::new(false);
    let mut seen = Vec::new();
    s.go_watched(
        &Hooks {
            report_every: Some(Duration::ZERO),
            ..Hooks::default()
        },
        &mut |p| seen.push(p),
        &cancel,
    )
    .unwrap();
    let last = seen.last().unwrap();
    assert_eq!(last.done_bytes, last.total_bytes);
    assert!(seen.windows(2).all(|w| w[0].done_bytes <= w[1].done_bytes));
    // a.txt 是跳過的，它的位元組也算進進度：總量等於新版清單的大小。
    let total: u64 = s.files.iter().map(|(_, d)| d.len() as u64).sum();
    assert_eq!(last.total_bytes, total);
}

#[test]
fn 認不得的日誌或別的資料夾_升級照舊擋下來() {
    // 日誌讀不懂。
    let s = Setup::new();
    s.plain().unwrap();
    fs::write(journal_path(&s), "{壞掉\n").unwrap();
    let before = look(&s);
    assert!(matches!(
        s.plain(),
        Err(InstallError::AlreadyInstalled { .. })
    ));
    assert_eq!(look(&s), before);

    // 日誌說裝在別處，這次要裝到 Foo。
    let s = Setup::new();
    s.plain().unwrap();
    let other = s.t.env.programs_dir.join("Other");
    fs::create_dir_all(&other).unwrap();
    set_journal_install_dir(&s, &other);
    let before = look(&s);
    assert!(matches!(
        s.plain(),
        Err(InstallError::AlreadyInstalled { .. })
    ));
    assert_eq!(look(&s), before);
    assert!(!s.marker());
}

/// 把日誌每一段記的安裝目錄都改成 `dir`。
fn set_journal_install_dir(s: &Setup, dir: &Path) {
    let path = journal_path(s);
    let text = fs::read_to_string(&path).unwrap();
    let mut lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    for l in &mut lines {
        if l.get("op").and_then(|o| o.as_str()) == Some("run_begin") {
            l["install_dir"] = serde_json::Value::String(dir.display().to_string());
        }
    }
    let mut out = String::new();
    for l in lines {
        out.push_str(&serde_json::to_string(&l).unwrap());
        out.push('\n');
    }
    fs::write(&path, out).unwrap();
}

#[test]
fn 裝過但安裝資料夾不見了_重新安裝_補回全部檔案() {
    let s = Setup::new();
    s.plain().unwrap();
    fs::remove_dir_all(&s.dir).unwrap();
    let report = s.plain().unwrap();
    // `assert_installed` 要求日誌只有一段，這裡有兩段，所以改用 `assert_current`，再補檢查捷徑。
    assert_current(&s, 2);
    assert!(report.shortcut.is_file());
    let runs = journal::read(&journal_path(&s)).unwrap();
    assert!(!runs[1].begin.install_dir_created);
    assert!(backup_dirs(&s).is_empty());
    assert!(!s.marker());
}

#[test]
fn check_裝過但安裝資料夾不見了_是重新安裝() {
    let s = Setup::new();
    s.plain().unwrap();
    fs::remove_dir_all(&s.dir).unwrap();
    let before = look(&s);
    let c = check(&s.t.env, &s.exe).unwrap();
    assert_eq!(c.kind, Kind::Reinstall);
    assert!(c.installed.is_some());
    assert_eq!(c.install_dir, s.dir);
    assert_eq!(look(&s), before);
    assert!(!s.dir.exists());
}

#[test]
fn 升級時安裝資料夾不見了_照常升級() {
    let s = ready_to_upgrade();
    fs::remove_dir_all(&s.dir).unwrap();
    s.plain().unwrap();
    for (p, d) in &s.files {
        assert_eq!(&fs::read(path_of(&s, p)).unwrap(), d, "{p}");
    }
    // 舊版有、新版沒有的檔案不存在。
    assert!(!path_of(&s, "d/e.txt").exists());
    assert_eq!(reg_string(&s.key(), "DisplayVersion").unwrap(), "2.0");
}

#[test]
fn 安裝資料夾不見了_重新安裝失敗_回滾後留下空的安裝資料夾() {
    let s = Setup::new();
    s.plain().unwrap();
    fs::remove_dir_all(&s.dir).unwrap();
    let before = look(&s);
    let hooks = Hooks {
        fail_point: Some("after_files"),
        ..Hooks::default()
    };
    match s.go(&hooks) {
        Err(InstallError::RolledBack { report, .. }) => assert!(report.is_clean()),
        other => panic!("{other:?}"),
    }
    assert!(s.dir.is_dir());
    assert!(fs::read_dir(&s.dir).unwrap().next().is_none());
    fs::remove_dir(&s.dir).unwrap();
    // `look` 只比日誌在不在，所以日誌多一段 abort 不影響比較。
    assert_eq!(look(&s), before);
    assert!(!s.marker());
}

#[test]
fn 安裝資料夾不見了_重新安裝後解除安裝_全部清乾淨() {
    let s = Setup::new();
    s.plain().unwrap();
    fs::remove_dir_all(&s.dir).unwrap();
    s.plain().unwrap();
    uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap();
    assert!(!s.dir.exists());
    assert!(!registry::key_exists(RegRoot::Hkcu, &s.key()).unwrap());
    assert!(!s.t.env.start_menu_dir.join("測試程式.lnk").exists());
    assert!(!s.udir().exists());
}

#[test]
fn 安裝資料夾不見了_上層也不見了_什麼都不建() {
    let mut s = Setup::new();
    let parent = s.t.env.programs_dir.join("nope");
    s.dir = parent.join("Foo");
    fs::create_dir(&parent).unwrap();
    s.plain().unwrap();
    fs::remove_dir_all(&parent).unwrap();
    assert!(matches!(s.plain(), Err(InstallError::RolledBack { .. })));
    assert!(!parent.exists());
    assert!(!s.marker());
    assert_eq!(journal::read(&journal_path(&s)).unwrap().len(), 1);
}

#[test]
fn 新版沒有圖示_舊的圖示留著() {
    let mut s = Setup::new();
    s.plain().unwrap();
    let old_icon = fs::read(s.udir().join(ICON_PNG)).unwrap();
    s.icon = None;
    s.rebuild();
    s.plain().unwrap();
    assert_eq!(fs::read(s.udir().join(ICON_PNG)).unwrap(), old_icon);
}

#[test]
fn 重新安裝_捷徑換成新的() {
    let s = Setup::new();
    let report = s.plain().unwrap();
    let again = s.plain().unwrap();
    assert_eq!(again.shortcut, report.shortcut);
    assert!(again.shortcut.exists());
    assert_eq!(link_target(&again.shortcut).unwrap(), s.dir.join("app.exe"));
    let runs = journal::read(&journal_path(&s)).unwrap();
    let ops = &runs[1].ops;
    let remove = ops
        .iter()
        .position(|o| matches!(o, Op::RemoveFile { path, .. } if *path == again.shortcut))
        .expect("沒有移除舊捷徑");
    let create = ops
        .iter()
        .position(|o| matches!(o, Op::CreateShortcut { path } if *path == again.shortcut))
        .expect("沒有建立新捷徑");
    assert!(remove < create);
}

// ---- 任務單 059：升級的收尾 ----

fn files_of(list: &[(&str, &str)]) -> Vec<(String, Vec<u8>)> {
    list.iter()
        .map(|(p, d)| (p.to_string(), d.as_bytes().to_vec()))
        .collect()
}

/// 裝好舊版 `v1`（版本 `v1_version`），呼叫 `edit` 模擬使用者的改動，再升級成 `v2`（版本 2.0）。
fn upgraded(
    v1: &[(&str, &str)],
    v1_version: &str,
    v2: &[(&str, &str)],
    edit: impl FnOnce(&Setup),
) -> (Setup, InstallReport) {
    let mut s = Setup::with_files(files_of(v1));
    s.version = v1_version.into();
    s.rebuild();
    s.plain().unwrap();
    edit(&s);
    s.files = files_of(v2);
    s.version = "2.0".into();
    s.rebuild();
    let report = s.plain().unwrap();
    (s, report)
}

/// 收尾做完之後的共同狀態：標記不在、備份暫存資料夾不在、沒有警告。
fn assert_finished_clean(s: &Setup, report: &InstallReport) {
    assert!(!s.marker());
    assert!(backup_dirs(s).is_empty(), "備份暫存資料夾還在");
    assert!(report.left_behind.is_empty());
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
}

#[test]
fn 旁邊的名稱_各種檔名() {
    use std::ffi::{OsStr, OsString};
    let cases = [
        ("config.ini", "1.0", 1, "config (1.0).ini"),
        ("config.ini", "1.0", 2, "config (1.0) 2.ini"),
        ("README", "1.0", 1, "README (1.0)"),
        ("lib.tar.gz", "1.0", 1, "lib.tar (1.0).gz"),
        (".env", "1.0", 1, ".env (1.0)"),
        ("a.txt", "1.0/beta", 1, "a (1.0_beta).txt"),
        ("a.txt", "1.0", 99, "a (1.0) 99.txt"),
        ("a.txt", r#"v\:*?"<>|"#, 1, "a (v________).txt"),
        ("a.txt", "1\t0", 1, "a (1_0).txt"),
    ];
    for (name, version, n, want) in cases {
        assert_eq!(
            finish::beside_name(OsStr::new(name), version, n),
            OsString::from(want),
            "{name} {version} {n}"
        );
    }
}

#[test]
fn 收尾_沒改過的備份刪除() {
    let (s, report) = upgraded(
        &[("app.exe", "v1"), ("a.txt", "舊")],
        "1.0",
        &[("app.exe", "v1"), ("a.txt", "新")],
        |_| {},
    );
    assert_current(&s, 2);
    assert_finished_clean(&s, &report);
    assert!(report.kept_beside.is_empty());
}

#[test]
fn 收尾_改過的留在旁邊() {
    let (s, report) = upgraded(
        &[("app.exe", "v1"), ("config.ini", "舊")],
        "1.0",
        &[("app.exe", "v1"), ("config.ini", "新")],
        |s| fs::write(path_of(s, "config.ini"), "使用者改過").unwrap(),
    );
    assert_current(&s, 2);
    assert_finished_clean(&s, &report);
    let beside = path_of(&s, "config (1.0).ini");
    assert_eq!(report.kept_beside, vec![beside.clone()]);
    assert_eq!(fs::read(&beside).unwrap(), "使用者改過".as_bytes());
    assert_eq!(
        fs::read(path_of(&s, "config.ini")).unwrap(),
        "新".as_bytes()
    );
    // 留下來的檔案不記在日誌裡，解除安裝也不會刪它。
    uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap();
    assert!(beside.exists());
}

#[test]
fn 收尾_剛好改成新版的直接刪() {
    let (s, report) = upgraded(
        &[("app.exe", "v1"), ("config.ini", "舊")],
        "1.0",
        &[("app.exe", "v1"), ("config.ini", "新")],
        |s| fs::write(path_of(s, "config.ini"), "新").unwrap(),
    );
    assert_current(&s, 2);
    assert_finished_clean(&s, &report);
    assert!(report.kept_beside.is_empty());
    assert!(!path_of(&s, "config (1.0).ini").exists());
}

#[test]
fn 收尾_撞名加數字() {
    let (s, report) = upgraded(
        &[("app.exe", "v1"), ("config.ini", "舊")],
        "1.0",
        &[("app.exe", "v1"), ("config.ini", "新")],
        |s| {
            fs::write(path_of(s, "config.ini"), "使用者改過").unwrap();
            fs::write(path_of(s, "config (1.0).ini"), "使用者先放的").unwrap();
        },
    );
    assert_finished_clean(&s, &report);
    let beside = path_of(&s, "config (1.0) 2.ini");
    assert_eq!(report.kept_beside, vec![beside.clone()]);
    assert_eq!(fs::read(&beside).unwrap(), "使用者改過".as_bytes());
    // 既有的檔案沒有被蓋掉。
    assert_eq!(
        fs::read(path_of(&s, "config (1.0).ini")).unwrap(),
        "使用者先放的".as_bytes()
    );
}

#[test]
fn 收尾_撞到99留在備份() {
    let (s, report) = upgraded(
        &[("app.exe", "v1"), ("config.ini", "舊")],
        "1.0",
        &[("app.exe", "v1"), ("config.ini", "新")],
        |s| {
            fs::write(path_of(s, "config.ini"), "使用者改過").unwrap();
            fs::write(path_of(s, "config (1.0).ini"), "佔名").unwrap();
            for n in 2..=99 {
                fs::write(path_of(s, &format!("config (1.0) {n}.ini")), "佔名").unwrap();
            }
        },
    );
    assert!(!s.marker());
    assert!(report.kept_beside.is_empty());
    // 留下的有兩項：備份檔案，和因此刪不掉的備份暫存資料夾。
    assert_eq!(report.left_behind.len(), 2);
    assert!(!report.warnings.is_empty());
    // 備份還在備份暫存資料夾裡，內容是使用者改過的版本。
    let dirs = backup_dirs(&s);
    assert_eq!(dirs.len(), 1);
    assert_eq!(report.left_behind[0].parent().unwrap(), dirs[0]);
    assert_eq!(report.left_behind[1], dirs[0]);
    assert_eq!(
        fs::read(&report.left_behind[0]).unwrap(),
        "使用者改過".as_bytes()
    );
    assert_eq!(fs::read_dir(&dirs[0]).unwrap().count(), 1);
    // 100 個名稱以外沒有多出別的檔案。
    assert!(!path_of(&s, "config (1.0) 100.ini").exists());
}

#[test]
fn 收尾_版本號有斜線() {
    let (s, report) = upgraded(
        &[("app.exe", "v1"), ("config.ini", "舊")],
        "1.0/beta",
        &[("app.exe", "v1"), ("config.ini", "新")],
        |s| fs::write(path_of(s, "config.ini"), "使用者改過").unwrap(),
    );
    assert_finished_clean(&s, &report);
    assert_eq!(
        report.kept_beside,
        vec![path_of(&s, "config (1.0_beta).ini")]
    );
}

#[test]
fn 收尾_移除的舊檔備份刪除() {
    let (s, report) = upgraded(
        &[("app.exe", "v1"), ("old.txt", "舊檔")],
        "1.0",
        &[("app.exe", "v1")],
        |_| {},
    );
    assert_current(&s, 2);
    assert_finished_clean(&s, &report);
    assert!(!path_of(&s, "old.txt").exists());
    assert!(report.kept_beside.is_empty());
}

#[test]
fn 收尾_空資料夾刪除() {
    let (s, report) = upgraded(
        &[("app.exe", "v1"), ("sub/deep/a.txt", "舊檔")],
        "1.0",
        &[("app.exe", "v1")],
        |_| {},
    );
    assert_finished_clean(&s, &report);
    // 由深到淺：兩層都是空的，都刪掉。
    assert!(!path_of(&s, "sub").exists());
    assert!(s.dir.is_dir());
}

#[test]
fn 收尾_使用者放東西的資料夾不刪() {
    let (s, report) = upgraded(
        &[("app.exe", "v1"), ("sub/deep/a.txt", "舊檔")],
        "1.0",
        &[("app.exe", "v1")],
        |s| fs::write(path_of(s, "sub/mine.txt"), "我的").unwrap(),
    );
    assert_finished_clean(&s, &report);
    assert_eq!(
        fs::read(path_of(&s, "sub/mine.txt")).unwrap(),
        "我的".as_bytes()
    );
    // 裡面的 `deep` 是空的，已經刪掉；`sub` 因為使用者的檔案還在。
    assert!(!path_of(&s, "sub/deep").exists());
}

#[test]
fn 收尾_新版還有檔案的資料夾不刪() {
    let (s, report) = upgraded(
        &[("app.exe", "v1"), ("sub/a.txt", "舊"), ("sub/b.txt", "舊")],
        "1.0",
        &[("app.exe", "v1"), ("sub/b.txt", "舊")],
        |_| {},
    );
    assert_finished_clean(&s, &report);
    assert!(path_of(&s, "sub/b.txt").is_file());
    assert!(!path_of(&s, "sub/a.txt").exists());
}

fn names_under(dir: &Path, out: &mut Vec<String>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        out.push(p.file_name().unwrap().to_string_lossy().into_owned());
        if p.is_dir() {
            names_under(&p, out);
        }
    }
}

#[test]
fn 收尾_解除安裝資料夾的備份一律刪() {
    let (s, report) = upgraded(
        &[("app.exe", "v1"), ("a.txt", "舊")],
        "1.0",
        &[("app.exe", "v1"), ("a.txt", "新")],
        |s| {
            // 使用者（或別的程式）動過這兩個檔案，備份跟日誌記的不一樣，仍然一律刪除。
            fs::write(s.udir().join(UNINSTALL_EXE), "改過的解除安裝程式").unwrap();
            fs::write(s.udir().join(ICON_PNG), "改過的圖示").unwrap();
        },
    );
    assert_current(&s, 2);
    assert_finished_clean(&s, &report);
    assert!(report.kept_beside.is_empty());
    let mut names = Vec::new();
    names_under(&s.dir, &mut names);
    names_under(&s.udir(), &mut names);
    assert!(
        !names
            .iter()
            .any(|n| n.starts_with("uninstall (") || n.starts_with("icon (")),
        "{names:?}"
    );
}

/// 使用者改了 `app.exe`，新版取代它，所以收尾要把它留在旁邊。
/// 另外 `sub/b.txt` 沒改過會刪掉，`d`、`sub/deep` 兩個資料夾會變空而刪掉。
fn finish_scenario() -> Setup {
    let s = ready_to_upgrade();
    fs::write(path_of(&s, "app.exe"), "使用者改過的主程式").unwrap();
    s
}

#[test]
fn 收尾_每個停靠點當機後重跑結果一樣() {
    let probe = finish_scenario();
    let report = probe.plain().unwrap();
    assert_finished_clean(&probe, &report);
    assert_eq!(report.kept_beside, vec![path_of(&probe, "app (1.0).exe")]);
    assert!(!path_of(&probe, "d").exists());
    assert!(!path_of(&probe, "sub/deep").exists());
    let want = norm(look(&probe));

    // 每一種停靠點都要試到沒有第 n 個為止，而且至少試過這麼多個。
    let kinds = [
        ("finish_backup", 6),
        ("finish_dir", 4),
        ("finish_backup_dir", 1),
    ];
    for (name, at_least) in kinds {
        let mut n = 0;
        loop {
            let s = finish_scenario();
            let hooks = Hooks {
                fail_nth: Some((name, n)),
                crash: true,
                ..Hooks::default()
            };
            if s.go(&hooks).is_ok() {
                break;
            }
            assert!(s.marker(), "{name}#{n}：標記不見了");
            let report = s.plain().unwrap_or_else(|e| panic!("{name}#{n}：{e:?}"));
            assert!(report.previous_cleanup.is_some(), "{name}#{n}");
            assert_finished_clean(&s, &report);
            assert_eq!(norm(look(&s)), want, "{name}#{n}");
            assert_eq!(
                fs::read(path_of(&s, "app (1.0).exe")).unwrap(),
                "使用者改過的主程式".as_bytes(),
                "{name}#{n}"
            );
            n += 1;
        }
        assert!(n >= at_least, "{name} 只試了 {n} 個");
    }

    // commit 之後、收尾之前當機。
    let s = finish_scenario();
    assert!(s.go(&hooks_at("after_commit", 0, true, false)).is_err());
    assert!(s.marker());
    assert!(!backup_dirs(&s).is_empty());
    let report = s.plain().unwrap();
    assert!(report.previous_cleanup.is_some());
    assert_finished_clean(&s, &report);
    assert_eq!(norm(look(&s)), want);
}

/// 升級 commit 之後、收尾之前當機，再用不含 `FILE_SHARE_DELETE` 的方式開著其中一個備份，
/// 然後執行 v2 的安裝檔：收尾刪不掉那個備份。
fn locked_leftover() -> (Setup, fs::File, InstallReport) {
    let s = ready_to_upgrade();
    user_edits(&s);
    assert!(s.go(&hooks_at("after_commit", 0, true, false)).is_err());
    let dirs = backup_dirs(&s);
    assert_eq!(dirs.len(), 1);
    let victim = fs::read_dir(&dirs[0])
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    // 1 是 FILE_SHARE_READ：只允許別人讀，不允許刪除、改名或寫入。
    let handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&victim)
        .unwrap();
    let report = s.plain().unwrap();
    (s, handle, report)
}

#[test]
fn 收尾_備份被開著_升級成功並留下() {
    let (s, _handle, report) = locked_leftover();
    assert_current(&s, 3);
    assert!(!s.marker());
    // 留下的有兩項：被開著的備份，和因此刪不掉的備份暫存資料夾。
    assert_eq!(report.left_behind.len(), 2);
    assert!(!report.warnings.is_empty());
    // 備份暫存資料夾還在，裡面只剩被開著的那一個。
    let dirs = backup_dirs(&s);
    assert_eq!(dirs.len(), 1);
    assert_eq!(fs::read_dir(&dirs[0]).unwrap().count(), 1);
    assert!(report.left_behind[0].starts_with(&dirs[0]));
}

#[test]
fn 收尾_留下的備份下次收掉() {
    let (s, handle, _) = locked_leftover();
    assert_eq!(backup_dirs(&s).len(), 1);
    drop(handle);
    let report = s.plain().unwrap();
    assert_current(&s, 4);
    assert_finished_clean(&s, &report);
}

#[test]
fn 收尾_第一次安裝不受影響() {
    let s = Setup::new();
    let report = s.plain().unwrap();
    assert!(report.kept_beside.is_empty());
    assert!(report.left_behind.is_empty());
    assert!(report.warnings.is_empty());
    assert!(backup_dirs(&s).is_empty());
}

// ---------- 060：升級前先查程式有沒有開著 ----------

/// 開著 `p`。`share` 為 0 時不允許別人讀、寫、刪除或改名，Restart Manager 認得出這種開法；
/// 為 1 時只允許別人讀。
fn open_file(p: &Path, share: u32) -> fs::File {
    fs::OpenOptions::new()
        .read(true)
        .share_mode(share)
        .open(p)
        .unwrap()
}

/// 開著 `locked`，升級會回傳 `InUse`；放開之後什麼都沒變，再升級一次就成功。
fn assert_in_use_changes_nothing(locked: impl Fn(&Setup) -> PathBuf) {
    let s = ready_to_upgrade();
    let before = look(&s);
    let old_journal = journal_bytes(&s);
    let handle = open_file(&locked(&s), 0);
    match s.plain() {
        Err(InstallError::InUse { apps }) => assert!(!apps.is_empty()),
        other => panic!("應該回傳 InUse：{other:?}"),
    }
    drop(handle);
    assert_eq!(look(&s), before);
    assert_eq!(journal_bytes(&s), old_journal);
    assert!(!s.marker());
    assert!(backup_dirs(&s).is_empty());
    s.plain().unwrap();
    assert_current(&s, 2);
}

#[test]
fn 升級_要取代的檔案開著_什麼都不動() {
    assert_in_use_changes_nothing(|s| path_of(s, "app.exe"));
}

#[test]
fn 升級_要搬走的舊檔開著_什麼都不動() {
    assert_in_use_changes_nothing(|s| path_of(s, "sub/deep/c.dat"));
}

#[test]
fn 升級_解除安裝程式開著_什麼都不動() {
    assert_in_use_changes_nothing(|s| s.udir().join(UNINSTALL_EXE));
}

#[test]
fn 升級_沒變的檔案開著_照常升級() {
    let s = ready_to_upgrade();
    let before = fs::read(path_of(&s, "a.txt")).unwrap();
    let handle = open_file(&path_of(&s, "a.txt"), 1);
    s.plain().unwrap();
    assert_current(&s, 2);
    drop(handle);
    assert_eq!(fs::read(path_of(&s, "a.txt")).unwrap(), before);
}

#[test]
fn 升級_使用者改過而留下的舊檔開著_照常升級() {
    let s = ready_to_upgrade();
    user_edits(&s);
    let handle = open_file(&path_of(&s, "sub/deep/c.dat"), 0);
    s.plain().unwrap();
    drop(handle);
    assert_eq!(
        fs::read(path_of(&s, "sub/deep/c.dat")).unwrap(),
        "使用者改過的內容".as_bytes()
    );
}

#[test]
fn 升級_問完才被鎖住_回滾乾淨() {
    let s = ready_to_upgrade();
    let old_journal = journal_bytes(&s);
    let handle = open_file(&path_of(&s, "app.exe"), 0);
    let hooks = Hooks {
        skip_in_use_check: true,
        ..Hooks::default()
    };
    assert!(matches!(s.go(&hooks), Err(InstallError::RolledBack { .. })));
    drop(handle);
    assert_aborted(&s, &old_journal, "此測試");
    assert_eq!(
        fs::read(path_of(&s, "app.exe")).unwrap(),
        "MZ-fake-main".as_bytes()
    );
    assert_eq!(
        fs::read(path_of(&s, "sub/b.txt")).unwrap(),
        "bbb bbb bbb".as_bytes()
    );
    assert_eq!(
        fs::read(path_of(&s, "d/e.txt")).unwrap(),
        "最後一個".as_bytes()
    );
    s.plain().unwrap();
    assert_current(&s, 3);
}

/// 照 `install_with` 的方式從日誌認出上一次的安裝。認不得就 panic。
fn prior_of(s: &Setup) -> Prior {
    let roots = AllowedRoots::for_run(&s.t.env, &s.dir, APP_ID).unwrap();
    let observed = state::observe(RegRoot::Hkcu, &roots.uninstall_key(), &journal_path(s)).unwrap();
    match state::classify(&s.t.env, APP_ID, &observed) {
        state::Situation::Recognized { installed, total } => Prior {
            runs: installed.runs,
            total,
        },
        _ => panic!("日誌應該認得"),
    }
}

#[test]
fn 升級要查的檔案_清單正確() {
    let s = ready_to_upgrade();
    user_edits(&s);
    let prior = prior_of(&s);
    let payload = payload::open(&s.exe).unwrap().unwrap();
    let mut got = in_use_targets(&s.t.env, &s.dir, payload.manifest(), &prior);
    let key = |p: &PathBuf| p.to_string_lossy().to_lowercase();
    got.sort_by_key(key);
    let mut want = vec![
        path_of(&s, "app.exe"),
        path_of(&s, "sub/b.txt"),
        path_of(&s, "d/e.txt"),
        s.udir().join(UNINSTALL_EXE),
        s.udir().join(ICON_PNG),
    ];
    want.sort_by_key(key);
    assert_eq!(got, want);
}

#[test]
fn 第一次安裝_檔案開著也不查() {
    let s = Setup::new();
    let report = s.plain().unwrap();
    assert_installed(&s, &report);
}

// ---- 任務單 061：預設位置有別人的同名資料夾 ----
// 測試環境的 `folder_name` 是 `TestApp`，撞名時的名稱預設是 `TestApp 2`。

const OTHER_TEXT: &str = "別人的東西";

fn programs(s: &Setup, name: &str) -> PathBuf {
    s.t.env.programs_dir.join(name)
}

/// 在 `programs_dir\<name>` 放一個別人的檔案。
fn put_other(s: &Setup, name: &str) {
    let dir = programs(s, name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("other.txt"), OTHER_TEXT).unwrap();
}

/// 資料夾裡全部的項目（相對路徑）與檔案內容，資料夾的內容記為 `None`。
fn snapshot(dir: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    fn rec(root: &Path, dir: &Path, out: &mut BTreeMap<String, Option<Vec<u8>>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if path.is_dir() {
                out.insert(rel, None);
                rec(root, &path, out);
            } else {
                out.insert(rel, Some(fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = BTreeMap::new();
    rec(dir, dir, &mut out);
    out
}

/// `TestApp` 放別人的檔案與子資料夾裡的檔案，回傳 `check` 找到的改裝位置。
fn conflict_setup() -> (Setup, PathBuf) {
    let s = Setup::new();
    put_other(&s, "TestApp");
    let sub = programs(&s, "TestApp").join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("keep.txt"), OTHER_TEXT).unwrap();
    let c = check_untouched(&s);
    let proposed = c.conflict.unwrap().proposed.unwrap();
    assert_eq!(proposed, programs(&s, "TestApp 2"));
    (s, proposed)
}

#[test]
fn 撞名_預設位置不存在_不算撞名() {
    let s = Setup::new();
    let c = check_untouched(&s);
    assert_eq!(c.conflict, None);
}

#[test]
fn 撞名_預設位置是空資料夾_不算撞名() {
    let s = Setup::new();
    fs::create_dir_all(programs(&s, "TestApp")).unwrap();
    let c = check_untouched(&s);
    assert_eq!(c.conflict, None);
}

#[test]
fn 撞名_預設位置有別人的檔案_改裝成撞名時的名稱() {
    let s = Setup::new();
    put_other(&s, "TestApp");
    let c = check_untouched(&s);
    assert_eq!(
        c.conflict,
        Some(Conflict {
            existing: programs(&s, "TestApp"),
            proposed: Some(programs(&s, "TestApp 2")),
        })
    );
    assert_eq!(c.install_dir, programs(&s, "TestApp"));
    assert_eq!(c.kind, Kind::Fresh);
}

#[test]
fn 撞名_預設位置是檔案_也算撞名() {
    let s = Setup::new();
    fs::write(programs(&s, "TestApp"), OTHER_TEXT).unwrap();
    let c = check_untouched(&s);
    let conflict = c.conflict.unwrap();
    assert_eq!(conflict.existing, programs(&s, "TestApp"));
    assert_eq!(conflict.proposed, Some(programs(&s, "TestApp 2")));
}

#[test]
fn 撞名_撞名時的名稱是空資料夾_可以用() {
    let s = Setup::new();
    put_other(&s, "TestApp");
    fs::create_dir_all(programs(&s, "TestApp 2")).unwrap();
    let c = check_untouched(&s);
    assert_eq!(
        c.conflict.unwrap().proposed,
        Some(programs(&s, "TestApp 2"))
    );
}

#[test]
fn 撞名_連撞好幾個_往後加數字() {
    let s = Setup::new();
    for name in ["TestApp", "TestApp 2", "TestApp 3"] {
        put_other(&s, name);
    }
    let c = check_untouched(&s);
    assert_eq!(
        c.conflict.unwrap().proposed,
        Some(programs(&s, "TestApp 4"))
    );
}

#[test]
fn 撞名_撞到99_裝不了() {
    let s = Setup::new();
    put_other(&s, "TestApp");
    for n in 2..=99 {
        put_other(&s, &format!("TestApp {n}"));
    }
    let c = check_untouched(&s);
    let conflict = c.conflict.unwrap();
    assert_eq!(conflict.existing, programs(&s, "TestApp"));
    assert_eq!(conflict.proposed, None);
}

#[test]
fn 撞名_上次沒裝完在預設位置_不算撞名() {
    let mut s = Setup::new();
    s.dir = programs(&s, "TestApp");
    let hooks = Hooks {
        fail_point: Some("after_registry"),
        crash: true,
        ..Hooks::default()
    };
    assert!(s.go(&hooks).is_err());
    assert!(fs::read_dir(&s.dir).unwrap().next().is_some());
    let c = check_untouched(&s);
    assert_eq!(c.conflict, None);
    assert!(c.previous_unfinished);
    let report = s.plain().unwrap();
    assert_installed(&s, &report);
}

#[test]
fn 撞名_已經裝過_不看預設位置() {
    let mut s = Setup::new();
    s.plain().unwrap();
    put_other(&s, "TestApp");
    s.version = "1.2.4".into();
    s.rebuild();
    let c = check_untouched(&s);
    assert_eq!(c.kind, upgrade_from("1.2.3"));
    assert_eq!(c.conflict, None);
}

#[test]
fn 撞名_裝到撞名時的名稱_撞名的資料夾原封不動() {
    let (mut s, proposed) = conflict_setup();
    let taken = snapshot(&programs(&s, "TestApp"));
    s.dir = proposed;
    let report = s.plain().unwrap();
    assert_installed(&s, &report);
    assert_eq!(snapshot(&programs(&s, "TestApp")), taken);
    uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap();
    assert_eq!(snapshot(&programs(&s, "TestApp")), taken);
}

#[test]
fn 撞名_裝到撞名時的名稱失敗_撞名的資料夾原封不動() {
    let (mut s, proposed) = conflict_setup();
    let taken = snapshot(&programs(&s, "TestApp"));
    s.dir = proposed;
    let hooks = Hooks {
        fail_point: Some("before_commit"),
        ..Hooks::default()
    };
    match s.go(&hooks) {
        Err(InstallError::RolledBack { .. }) => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(snapshot(&programs(&s, "TestApp")), taken);
    assert!(!programs(&s, "TestApp 2").exists());
}

#[test]
fn 撞名_按下去之前又被使用_不自己換名稱() {
    let (mut s, proposed) = conflict_setup();
    put_other(&s, "TestApp 2");
    let first = snapshot(&programs(&s, "TestApp"));
    let second = snapshot(&programs(&s, "TestApp 2"));
    s.dir = proposed.clone();
    match s.plain() {
        Err(InstallError::DirNotEmpty { path }) => assert_eq!(path, proposed),
        other => panic!("{other:?}"),
    }
    assert!(!programs(&s, "TestApp 3").exists());
    assert_eq!(snapshot(&programs(&s, "TestApp")), first);
    assert_eq!(snapshot(&programs(&s, "TestApp 2")), second);
}

#[test]
fn 撞名_候選名稱() {
    // (base, 第一個, 最後一個, 總數)
    let cases = [
        ("Haze 2", "Haze 2", "Haze 99", 98),
        ("App 5", "App 5", "App 99", 95),
        ("Haze Copy", "Haze Copy", "Haze Copy 99", 99),
        ("Haze 99", "Haze 99", "Haze 99", 1),
        ("Haze 150", "Haze 150", "Haze 150", 1),
        ("Haze 007", "Haze 007", "Haze 99", 93),
    ];
    for (base, first, last, count) in cases {
        let names = conflict_candidates(base);
        assert_eq!(names.first().map(String::as_str), Some(first), "{base}");
        assert_eq!(names.last().map(String::as_str), Some(last), "{base}");
        assert_eq!(names.len(), count, "{base}");
    }
}

// ---- 任務單 064：升級時更新開始功能表捷徑 ----

use crate::ops::shortcut::link_target;

fn lnks(s: &Setup) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(&s.t.env.start_menu_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")))
        .collect();
    v.sort();
    v
}

/// 裝好 1.0（主程式 `a.exe`），再把安裝檔換成 2.0（主程式 `bin/a.exe`）。
fn moved_main_exe() -> Setup {
    let mut s = Setup::with_files(files_of(&[("a.exe", "MZ-1"), ("x.txt", "x")]));
    s.version = "1.0".into();
    s.rebuild();
    s.plain().unwrap();
    s.files = files_of(&[("bin/a.exe", "MZ-2"), ("x.txt", "x")]);
    s.version = "2.0".into();
    s.rebuild();
    s
}

/// 裝好名稱 `Haze` 的 1.0，再把安裝檔換成名稱 `Haze Pro` 的 2.0。
fn renamed_app() -> Setup {
    let mut s = Setup::new();
    s.version = "1.0".into();
    s.app_name = Some("Haze".into());
    s.rebuild();
    s.plain().unwrap();
    s.version = "2.0".into();
    s.app_name = Some("Haze Pro".into());
    s.rebuild();
    s
}

#[test]
fn 升級_主程式換位置_捷徑指到新位置() {
    let s = moved_main_exe();
    s.plain().unwrap();
    let l = lnks(&s);
    assert_eq!(l.len(), 1);
    assert_eq!(link_target(&l[0]).unwrap(), s.dir.join(r"bin\a.exe"));
}

#[test]
fn 升級_程式名稱改變_舊捷徑移除_新捷徑建立() {
    let s = renamed_app();
    s.plain().unwrap();
    let dir = &s.t.env.start_menu_dir;
    assert_eq!(lnks(&s), vec![dir.join("Haze Pro.lnk")]);
    assert!(!dir.join("Haze.lnk").exists());
}

#[test]
fn 升級_使用者刪掉捷徑_升級後補回() {
    let s = ready_to_upgrade();
    let old = lnks(&s);
    assert_eq!(old.len(), 1);
    fs::remove_file(&old[0]).unwrap();
    s.plain().unwrap();
    let l = lnks(&s);
    assert_eq!(l.len(), 1);
    assert_eq!(link_target(&l[0]).unwrap(), s.dir.join("app.exe"));
    let runs = journal::read(&journal_path(&s)).unwrap();
    assert!(
        !runs[1]
            .ops
            .iter()
            .any(|o| matches!(o, Op::RemoveFile { path, .. } if *path == l[0]))
    );
}

#[test]
fn 升級_新捷徑位置有別人的檔案_不動() {
    let s = renamed_app();
    let dir = s.t.env.start_menu_dir.clone();
    let other = dir.join("Haze Pro.lnk");
    fs::write(&other, "別人的捷徑").unwrap();
    let report = s.plain().unwrap();
    assert_eq!(fs::read_to_string(&other).unwrap(), "別人的捷徑");
    assert!(!dir.join("Haze.lnk").exists());
    assert_eq!(report.shortcut, other);
    let runs = journal::read(&journal_path(&s)).unwrap();
    assert!(
        !runs[1]
            .ops
            .iter()
            .any(|o| matches!(o, Op::CreateShortcut { .. }))
    );
}

#[test]
fn 升級_舊捷徑位置是資料夾_不動() {
    let s = ready_to_upgrade();
    let old = lnks(&s).remove(0);
    fs::remove_file(&old).unwrap();
    fs::create_dir(&old).unwrap();
    s.plain().unwrap();
    assert!(old.is_dir());
    let runs = journal::read(&journal_path(&s)).unwrap();
    assert!(
        !runs[1]
            .ops
            .iter()
            .any(|o| matches!(o, Op::RemoveFile { path, .. } if *path == old))
    );
}

const SHORTCUT_POINTS: [&str; 3] = [
    "before_remove_shortcut",
    "after_remove_shortcut",
    "before_commit",
];

#[test]
fn 升級_捷徑中斷點_捷徑回到原處() {
    for name in SHORTCUT_POINTS {
        for cancel in [false, true] {
            let s = moved_main_exe();
            let old_journal = journal_bytes(&s);
            let err = s.go(&hooks_at(name, 0, false, cancel)).expect_err(name);
            match &err {
                InstallError::RolledBack { report, .. } => {
                    assert!(report.is_clean(), "{name}#{cancel}")
                }
                other => panic!("{name}#{cancel}：{other:?}"),
            }
            assert_aborted(&s, &old_journal, name);
            let l = lnks(&s);
            assert_eq!(l.len(), 1, "{name}#{cancel}");
            assert_eq!(
                link_target(&l[0]).unwrap(),
                s.dir.join("a.exe"),
                "{name}#{cancel}"
            );
        }
    }
}

#[test]
fn 升級_捷徑當機_再裝一次_捷徑正確() {
    for name in SHORTCUT_POINTS {
        let s = moved_main_exe();
        assert!(s.go(&hooks_at(name, 0, true, false)).is_err(), "{name}");
        s.plain().unwrap_or_else(|e| panic!("{name}：{e:?}"));
        let l = lnks(&s);
        assert_eq!(l.len(), 1, "{name}");
        assert_eq!(
            link_target(&l[0]).unwrap(),
            s.dir.join(r"bin\a.exe"),
            "{name}"
        );
    }
}

#[test]
fn 升級後解除安裝_捷徑拆乾淨() {
    let s = moved_main_exe();
    s.plain().unwrap();
    uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap();
    assert!(lnks(&s).is_empty());
}

#[test]
fn 升級_收尾刪除捷徑備份() {
    let s = ready_to_upgrade();
    let report = s.plain().unwrap();
    assert_eq!(lnks(&s).len(), 1);
    for e in fs::read_dir(&s.t.env.start_menu_dir).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.contains("(1.0)"), "{name}");
    }
    assert!(backup_dirs(&s).is_empty());
    assert!(report.left_behind.is_empty());
}

#[test]
fn prior_shortcuts_建立後搬走就不算() {
    let run = |ops: Vec<Op>| Run {
        id: "r".into(),
        begin: RunBegin {
            scope: RunScope::User,
            app_id: APP_ID.into(),
            app_version: "1.0".into(),
            install_dir: PathBuf::from(r"C:\x\Foo"),
            install_dir_created: false,
            parents_created: 0,
        },
        ops,
        committed: true,
        aborted: false,
    };
    let lnk = |p: &str| Op::CreateShortcut {
        path: PathBuf::from(p),
    };
    let rm = |p: &str| Op::RemoveFile {
        path: PathBuf::from(p),
        backup: PathBuf::from(r"C:\x\.dew-r\0"),
    };
    let runs = vec![
        run(vec![lnk(r"C:\SM\A.lnk"), lnk(r"C:\SM\B.lnk")]),
        run(vec![rm("c:/sm/a.LNK"), lnk(r"C:\SM\c.lnk")]),
    ];
    assert_eq!(
        prior_shortcuts(&runs),
        vec![PathBuf::from(r"C:\SM\B.lnk"), PathBuf::from(r"C:\SM\c.lnk")]
    );
}

#[test]
fn 整台電腦的測試環境裝得起來也拆得掉() {
    let s = Setup::all_users();
    let report = s.plain().unwrap();
    let machine = &s.t.env_all_users;
    let user = &s.t.env;

    // 日誌的開始紀錄是整台電腦範圍，所有登錄表項目都在 HKCU（測試不寫 HKLM）。
    let runs = journal::read(&journal_path(&s)).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].begin.scope, RunScope::Machine);
    let mut reg_ops = 0;
    for op in &runs[0].ops {
        match op {
            Op::RegCreateKey { root, .. } | Op::RegSetValue { root, .. } => {
                assert_eq!(*root, RegRoot::Hkcu, "{op:?}");
                reg_ops += 1;
            }
            _ => {}
        }
    }
    assert!(reg_ops > 0, "日誌裡沒有登錄表項目");

    // 解除安裝資訊機碼只在整台電腦的位置。
    let key_of = |e: &Env| format!(r"{}\{APP_ID}", e.uninstall_key_parent);
    assert!(registry::key_exists(RegRoot::Hkcu, &key_of(machine)).unwrap());
    assert!(!registry::key_exists(RegRoot::Hkcu, &key_of(user)).unwrap());

    // 捷徑只在整台電腦的開始功能表。
    assert!(report.shortcut.is_file());
    assert!(report.shortcut.starts_with(&machine.start_menu_dir));
    let lnks = |dir: &Path| -> usize {
        if !dir.exists() {
            return 0;
        }
        fs::read_dir(dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|x| x == "lnk")
            })
            .count()
    };
    assert_eq!(lnks(&machine.start_menu_dir), 1);
    assert_eq!(lnks(&user.start_menu_dir), 0);

    // 目前使用者範圍的位置完全沒有被碰到。
    assert!(!user.programs_dir.exists());
    assert!(!user.data_dir.exists());

    let done = uninstall::uninstall(machine, &journal_path(&s)).unwrap();
    assert!(done.report.is_clean(), "{:?}", done.report);
    assert!(!s.dir.exists());
    assert!(!report.shortcut.exists());
    assert!(!registry::key_exists(RegRoot::Hkcu, &key_of(machine)).unwrap());
    assert!(!s.udir().exists());
    assert!(!user.programs_dir.exists());
    assert!(!user.data_dir.exists());
}

#[test]
fn 回滾_解除安裝資料夾和標記都刪掉() {
    let s = Setup::new();
    let hooks = Hooks {
        fail_point: Some("after_files"),
        ..Hooks::default()
    };
    let e = s.go(&hooks).unwrap_err();
    assert!(matches!(e, InstallError::RolledBack { .. }), "{e:?}");
    assert!(!s.udir().exists(), "解除安裝資料夾還在");
    assert!(!pending::exists(s.env(), APP_ID), "未完成標記還在");
}

#[test]
fn 只剩標記_下次安裝收乾淨() {
    let s = Setup::new();
    fs::create_dir_all(s.udir()).unwrap();
    let marker = pending::Marker {
        schema: pending::SCHEMA,
        run: None,
        scope: s.env().run_scope(),
        install_dir: s.dir.clone(),
        journal: s.udir().join(journal::FILE_NAME),
    };
    pending::write(s.env(), APP_ID, &marker).unwrap();
    assert!(s.udir().join(pending::FILE_NAME).exists());
    s.plain().unwrap();
    assert!(!s.udir().join(pending::FILE_NAME).exists());
    assert!(!s.marker());
}

#[test]
fn 空的解除安裝資料夾_當成沒裝過() {
    let s = Setup::new();
    fs::create_dir_all(s.udir()).unwrap();
    let c = check(s.env(), &s.exe).unwrap();
    assert!(c.installed.is_none());
    assert!(!c.previous_unfinished);
    assert!(!c.uninstall_unfinished);
    s.plain().unwrap();
}

/// 任務單 108。安裝檔寫在暫存資料夾，`check` 對正式環境只讀取，不會寫入。
#[test]
fn 整台電腦的正式環境可以檢查安裝檔() {
    let t = TestEnv::new();
    let exe = t.root.join("setup.exe");
    let data: &[u8] = b"MZ-fake-main";
    let mut manifest = manifest_for(&[("app.exe", data)]);
    manifest.app_id = "de000000000000000000000000000108".into();
    manifest.folder_name = "DewTest-108".into();
    write_installer(&exe, &fake_exe(), &manifest, &[data], payload::Codec::Xz);

    let env = Env::all_users().expect("取得系統資料夾失敗");
    let c = check(&env, &exe).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(c.kind, Kind::Fresh);
    assert_eq!(c.install_dir, env.programs_dir.join("DewTest-108"));
    assert_eq!(c.conflict, None);
}

// ---------- 138：要檢查的檔案 ----------

#[test]
fn 安裝要檢查的檔案_第一次安裝是空的() {
    let s = Setup::new();
    assert_eq!(
        files_in_use_check(s.env(), &s.exe, &s.dir),
        Vec::<PathBuf>::new()
    );
}

/// 安裝舊版之後，換成主程式內容不同的新版安裝檔。
fn installed_then_newer() -> Setup {
    let mut s = Setup::new();
    s.plain().unwrap();
    s.files[0].1 = b"MZ-fake-main-new".to_vec();
    s.version = "1.3.0".into();
    s.rebuild();
    s
}

#[test]
fn 安裝要檢查的檔案_更新時包含舊的主程式() {
    let s = installed_then_newer();
    let files = files_in_use_check(s.env(), &s.exe, &s.dir);
    assert!(files.contains(&s.dir.join("app.exe")), "{files:?}");
    assert!(files.contains(&s.udir().join(UNINSTALL_EXE)), "{files:?}");
}

/// 暫存根目錄裡每一項的大小和修改時間。
fn stamps(dir: &Path) -> BTreeMap<PathBuf, (u64, std::time::SystemTime)> {
    let mut out = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        if meta.is_dir() {
            out.extend(stamps(&path));
        }
        out.insert(path, (meta.len(), meta.modified().unwrap()));
    }
    out
}

#[test]
fn 安裝要檢查的檔案_不寫入任何東西() {
    let s = installed_then_newer();
    let check = || {
        let before = stamps(&s.t.root);
        let looked = look(&s);
        let files = files_in_use_check(s.env(), &s.exe, &s.dir);
        assert!(!files.is_empty());
        assert_eq!(stamps(&s.t.root), before);
        assert_eq!(look(&s), looked);
    };
    check();
    let marker = pending::Marker {
        schema: pending::SCHEMA,
        run: None,
        scope: s.env().run_scope(),
        install_dir: s.dir.clone(),
        journal: s.udir().join(journal::FILE_NAME),
    };
    pending::write(s.env(), APP_ID, &marker).unwrap();
    check();
    assert!(s.marker());
}

/// 日誌列出的路徑經過 `..` 指到安裝資料夾以外時，清單不含那個檔案（任務單 157）。
#[test]
fn 安裝要檢查的檔案_不含允許的根以外的檔案() {
    let s = installed_then_newer();
    // 字面上在安裝資料夾底下，實際位置在上一層。
    let outside = s.dir.join("..").join("outside.bin");
    fs::write(&outside, b"outside").unwrap();
    let journal_path = s.udir().join(journal::FILE_NAME);
    let begin = journal::read(&journal_path).unwrap()[0].begin.clone();
    let mut w = JournalWriter::append_run(&journal_path, begin).unwrap();
    w.record(&[Op::CreateFile {
        path: outside.clone(),
        size: 7,
        crc32: crc32fast::hash(b"outside"),
    }])
    .unwrap();
    w.commit().unwrap();

    // 沒有過濾的清單含有這個檔案。
    let runs = journal::read(&journal_path).unwrap();
    let prior = Prior {
        total: runs.len(),
        runs,
    };
    let payload = payload::open(&s.exe).unwrap().unwrap();
    let all = in_use_targets(s.env(), &s.dir, payload.manifest(), &prior);
    assert!(all.contains(&outside), "{all:?}");

    let files = files_in_use_check(s.env(), &s.exe, &s.dir);
    assert!(!files.contains(&outside), "{files:?}");
    assert!(files.contains(&s.dir.join("app.exe")), "{files:?}");
    assert!(files.contains(&s.udir().join(UNINSTALL_EXE)), "{files:?}");
}

// ---------- 154：安裝資料夾和解除安裝資料夾在不同的磁碟區 ----------

/// 測試自己建立的資料夾，結束時（包含測試失敗時）刪除。
struct ScratchDir(PathBuf);

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn 重現_安裝資料夾在另一個磁碟區_更新成功() {
    let mut s = Setup::new();
    // 另一個位置取自目前測試執行檔所在的資料夾。
    let exe = std::env::current_exe().unwrap();
    let base = exe.parent().unwrap();
    let drive = |p: &Path| {
        p.components()
            .next()
            .map(|c| c.as_os_str().to_ascii_lowercase())
    };
    if drive(base) == drive(&s.t.root) {
        eprintln!(
            "略過：測試執行檔（{}）和暫存資料夾（{}）在同一個磁碟區",
            base.display(),
            s.t.root.display()
        );
        return;
    }
    let name = s.t.root.file_name().unwrap().to_string_lossy();
    let scratch = ScratchDir(base.join(format!("dew-154-{name}-{}", std::process::id())));
    fs::create_dir(&scratch.0).unwrap();
    s.dir = scratch.0.join("Foo");

    s.version = "1.0".into();
    s.rebuild();
    s.plain().unwrap();
    s.files = v2_files();
    s.version = "2.0".into();
    s.rebuild();
    s.plain().unwrap_or_else(|e| panic!("更新失敗：{e}"));
    assert_current(&s, 2);
    assert!(backup_dirs(&s).is_empty());
    assert!(side_backups(&s).is_empty());

    uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap();
    assert!(!s.udir().exists());
    assert!(!s.dir.exists());
}

/// 解除安裝資料夾裡名稱以 `.dew-` 開頭的東西。
fn side_backups(s: &Setup) -> Vec<PathBuf> {
    fs::read_dir(s.udir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(crate::product::BACKUP_PREFIX)
        })
        .collect()
}

/// 解除安裝資料夾裡的舊檔更新時會用到的停靠點。
const SIDE_POINTS: [&str; 6] = [
    "before_replace_uninstall_exe",
    "after_backup_uninstall_exe",
    "before_replace_icon",
    "after_backup_icon",
    "before_remove_shortcut",
    "after_remove_shortcut",
];

/// 當成安裝目錄和解除安裝資料夾在不同的磁碟區；`point` 是要失敗或當機的停靠點。
fn side_hooks(point: Option<&'static str>, crash: bool) -> Hooks {
    Hooks {
        force_side_backup: true,
        fail_point: point,
        crash,
        ..Hooks::default()
    }
}

/// 更新已經 commit、收尾之前當機，備份還留在解除安裝資料夾裡。
pub(crate) fn upgraded_with_side_backups_left() -> Setup {
    let s = ready_to_upgrade();
    assert!(s.go(&side_hooks(Some("after_commit"), true)).is_err());
    assert_eq!(side_backups(&s).len(), 3);
    s
}

#[test]
fn 跨磁碟區_更新成功_三種檔案備份在解除安裝資料夾() {
    let s = ready_to_upgrade();
    let report = s.go(&side_hooks(None, false)).unwrap();
    assert_current(&s, 2);
    assert_finished_clean(&s, &report);
    assert!(side_backups(&s).is_empty());

    let runs = journal::read(&journal_path(&s)).unwrap();
    let run = &runs[1];
    let lnk = s.t.env.start_menu_dir.join("測試程式.lnk");
    let outside = [
        s.udir().join(UNINSTALL_EXE),
        s.udir().join(ICON_PNG),
        lnk.clone(),
    ];
    let mut in_udir = 0;
    for op in &run.ops {
        let Some((path, backup)) = op.moved_aside() else {
            continue;
        };
        if outside.iter().any(|p| p == path) {
            assert_eq!(backup.parent().unwrap(), s.udir(), "{path:?}");
            let name = backup.file_name().unwrap().to_string_lossy();
            assert!(name.starts_with(&format!(".dew-{}-", run.id)), "{name}");
            in_udir += 1;
        } else {
            assert_eq!(
                backup.parent().unwrap(),
                s.dir.join(backup_dir_name(&run.id)),
                "{path:?}"
            );
        }
    }
    assert_eq!(in_udir, 3);
    assert!(lnk.is_file());

    uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap();
    assert!(!s.udir().exists());
    assert!(!s.dir.exists());
    assert!(!lnk.exists());
}

#[test]
fn 跨磁碟區_每個停靠點失敗_回到更新之前() {
    for name in SIDE_POINTS {
        let s = ready_to_upgrade();
        let before = norm(look(&s));
        let old_journal = journal_bytes(&s);
        match s.go(&side_hooks(Some(name), false)) {
            Err(InstallError::RolledBack { report, .. }) => assert!(report.is_clean(), "{name}"),
            other => panic!("{name}：{other:?}"),
        }
        assert_eq!(norm(look(&s)), before, "{name}");
        assert!(side_backups(&s).is_empty(), "{name}");
        assert_aborted(&s, &old_journal, name);
    }
}

#[test]
fn 跨磁碟區_每個停靠點當機_下次執行可以還原() {
    for name in SIDE_POINTS {
        let s = ready_to_upgrade();
        let before = norm(look(&s));
        assert!(s.go(&side_hooks(Some(name), true)).is_err(), "{name}");
        assert!(s.marker(), "{name}");
        // 舊的解除安裝程式在原位置或備份位置。
        let old = fs::read(s.udir().join(UNINSTALL_EXE)).is_ok()
            || side_backups(&s).iter().any(|p| p.is_file());
        assert!(old, "{name}");
        cleanup_previous(s.env(), APP_ID, &mut |_| {}).unwrap();
        assert_eq!(norm(look(&s)), before, "{name}");
        assert!(side_backups(&s).is_empty(), "{name}");
        assert!(!s.marker(), "{name}");
    }
}

#[test]
fn 跨磁碟區_commit_之後當機_下次完成收尾() {
    let s = upgraded_with_side_backups_left();
    assert!(s.marker());
    cleanup_previous(s.env(), APP_ID, &mut |_| {}).unwrap();
    assert!(side_backups(&s).is_empty());
    assert!(backup_dirs(&s).is_empty());
    assert_current(&s, 2);
}

#[test]
fn 跨磁碟區_收尾刪不掉備份_之後解除安裝仍然移除整個解除安裝資料夾() {
    let s = upgraded_with_side_backups_left();
    let victim = side_backups(&s).remove(0);
    let handle = open_file(&victim, 1);
    cleanup_previous(s.env(), APP_ID, &mut |_| {}).unwrap();
    assert_eq!(side_backups(&s), vec![victim.clone()]);

    // 仍然開著時解除安裝：列入報告，日誌留著。
    match uninstall::uninstall(&s.t.env, &journal_path(&s)) {
        Err(UninstallError::Incomplete(r)) => assert_eq!(r.report.problems().count(), 1),
        other => panic!("{other:?}"),
    }
    assert!(journal_path(&s).is_file());
    assert!(victim.is_file());

    drop(handle);
    uninstall::uninstall(&s.t.env, &journal_path(&s)).unwrap();
    assert!(!s.udir().exists());
}

#[test]
fn 同一個磁碟區_備份位置在安裝目錄的備份資料夾() {
    let s = ready_to_upgrade();
    s.plain().unwrap();
    let runs = journal::read(&journal_path(&s)).unwrap();
    let want = s.dir.join(backup_dir_name(&runs[1].id));
    let backups: Vec<&Path> = runs[1]
        .ops
        .iter()
        .filter_map(|op| op.moved_aside().map(|(_, b)| b))
        .collect();
    assert!(backups.len() >= 6, "{backups:?}");
    for b in backups {
        assert_eq!(b.parent().unwrap(), want);
    }
}

// ---- 指定安裝資料夾（任務單 159） ----

/// 所有使用者的測試環境，安裝資料夾上面有兩層不存在的資料夾。
fn chosen_setup() -> Setup {
    let mut s = Setup::all_users();
    s.dir = s.t.root.join("Chosen").join("Apps").join("Foo");
    s
}

fn go_chosen(s: &Setup, hooks: &Hooks) -> Result<InstallReport, InstallError> {
    let cancel = AtomicBool::new(false);
    install_with(
        s.env(),
        &s.exe,
        Dest {
            dir: &s.dir,
            chosen: true,
        },
        hooks,
        &mut |_| {},
        &mut |_| {},
        &cancel,
    )
}

fn parents_of(s: &Setup) -> u32 {
    journal::read(&journal_path(s)).unwrap()[0]
        .begin
        .parents_created
}

/// 解除安裝之後，兩層上層資料夾和安裝資料夾都不存在。
fn uninstall_removes_parents(s: &Setup) {
    let report = uninstall::uninstall(s.env(), &journal_path(s)).unwrap();
    assert!(report.kept_dirs.is_empty(), "{:?}", report.kept_dirs);
    assert!(!s.t.root.join("Chosen").exists());
    assert!(s.t.root.is_dir());
}

#[test]
fn 指定資料夾_建立兩層_解除安裝後移除() {
    let s = chosen_setup();
    go_chosen(&s, &Hooks::default()).unwrap();
    assert!(s.dir.join("app.exe").is_file());
    assert_eq!(parents_of(&s), 2);
    uninstall_removes_parents(&s);
}

#[test]
fn 指定資料夾_失敗後還原_兩層都不存在() {
    for point in ["after_dir", "after_begin", "after_files", "before_commit"] {
        let s = chosen_setup();
        let hooks = Hooks {
            fail_point: Some(point),
            ..Hooks::default()
        };
        match go_chosen(&s, &hooks) {
            Err(InstallError::RolledBack { report, .. }) => assert!(report.is_clean()),
            other => panic!("{point}：{other:?}"),
        }
        assert!(!s.t.root.join("Chosen").exists(), "{point}");
        assert!(!s.udir().exists() && !s.marker(), "{point}");
    }
}

#[test]
fn 指定資料夾_建完資料夾就當機_下次裝得起來() {
    let s = chosen_setup();
    let hooks = Hooks {
        fail_point: Some("after_dir"),
        crash: true,
        ..Hooks::default()
    };
    assert!(go_chosen(&s, &hooks).is_err());
    assert!(s.dir.is_dir());
    go_chosen(&s, &Hooks::default()).unwrap();
    assert!(s.dir.join("app.exe").is_file());
    // 這時資料夾原本就在，所以沒有記錄層數。
    assert_eq!(parents_of(&s), 0);
}

#[test]
fn 指定資料夾_開始日誌後當機_下次移除後重新建立() {
    let s = chosen_setup();
    let hooks = Hooks {
        fail_point: Some("after_begin"),
        crash: true,
        ..Hooks::default()
    };
    assert!(go_chosen(&s, &hooks).is_err());
    assert!(s.dir.is_dir() && s.marker());
    let report = go_chosen(&s, &Hooks::default()).unwrap();
    assert!(report.previous_cleanup.is_some());
    assert_eq!(parents_of(&s), 2);
    uninstall_removes_parents(&s);
}

#[test]
fn 指定資料夾_更新後解除安裝_兩層仍然移除() {
    let mut s = chosen_setup();
    go_chosen(&s, &Hooks::default()).unwrap();
    s.version = "2.0.0".into();
    s.rebuild();
    s.plain().unwrap();
    let runs = journal::read(&journal_path(&s)).unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1].begin.parents_created, 0);
    uninstall_removes_parents(&s);
}

#[test]
fn 指定資料夾_上層有其他檔案_解除安裝後留下() {
    let s = chosen_setup();
    go_chosen(&s, &Hooks::default()).unwrap();
    let apps = s.t.root.join("Chosen").join("Apps");
    let other = apps.join("other.txt");
    fs::write(&other, b"keep").unwrap();
    let report = uninstall::uninstall(s.env(), &journal_path(&s)).unwrap();
    assert!(report.kept_dirs.is_empty(), "{:?}", report.kept_dirs);
    assert!(!s.dir.exists());
    assert_eq!(fs::read(other).unwrap(), b"keep");
}

#[test]
fn 指定資料夾_目前使用者的上層不存在_什麼都沒寫() {
    let mut s = Setup::new();
    s.dir = s.t.root.join("Chosen").join("Foo");
    let before = look(&s);
    let err = go_chosen(&s, &Hooks::default()).unwrap_err();
    assert!(
        matches!(&err, InstallError::Place(PlaceError::ParentMissing(p)) if *p == s.t.root.join("Chosen")),
        "{err:?}"
    );
    assert_eq!(look(&s), before);
    assert!(!s.udir().exists() && !s.marker());
}

#[test]
fn 預設位置的安裝_日誌沒有層數() {
    for s in [Setup::new(), Setup::all_users()] {
        s.plain().unwrap();
        let text = fs::read_to_string(journal_path(&s)).unwrap();
        assert!(!text.contains("parents_created"), "{text}");
    }
}

#[test]
fn 指定資料夾_會加進_path_而名稱有分號_什麼都沒寫() {
    let mut s = chosen_setup();
    s.dir = s.t.root.join("Chosen").join("a;b");
    let content: &[u8] = b"MZ fake app";
    let mut manifest = manifest_for(&[("app.exe", content)]);
    manifest.path_exe = Some("app.exe".into());
    write_installer(
        &s.exe,
        &fake_exe(),
        &manifest,
        &[content],
        payload::Codec::None,
    );
    let before = look(&s);
    let err = go_chosen(&s, &Hooks::default()).unwrap_err();
    assert!(
        matches!(&err, InstallError::Roots(r) if r.rule == Rule::BadChar),
        "{err:?}"
    );
    assert_eq!(look(&s), before);
    assert!(!s.udir().exists() && !s.marker());
}

#[test]
fn 指定資料夾_安裝資料夾被刪掉_在原位置重新建立() {
    let s = chosen_setup();
    go_chosen(&s, &Hooks::default()).unwrap();
    fs::remove_dir_all(&s.dir).unwrap();
    s.plain().unwrap();
    assert!(s.dir.join("app.exe").is_file());
    uninstall_removes_parents(&s);
}

#[test]
fn 指定資料夾_上層也被刪掉_不幫忙建() {
    let s = chosen_setup();
    go_chosen(&s, &Hooks::default()).unwrap();
    fs::remove_dir_all(s.t.root.join("Chosen")).unwrap();
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(
        matches!(err, InstallError::Place(PlaceError::ParentMissing(_))),
        "{err:?}"
    );
    assert_eq!(look(&s), before);
    assert!(!s.marker());
}

// ---------- check_chosen（任務單 194） ----------

/// 檢查之後暫存資料夾和測試機碼沒有任何改變，傳回檢查結果。
fn checked(s: &Setup, env: &Env, dir: &Path) -> Result<(), InstallError> {
    let before = look(s);
    let result = check_chosen(env, &s.exe, dir);
    assert_untouched(s, &before, &dir.display().to_string());
    result
}

#[test]
fn 選擇的位置_不存在和空的可以使用() {
    let s = Setup::new();
    let parent = s.t.root.join("Chosen");
    fs::create_dir(&parent).unwrap();
    let dir = parent.join("App");
    checked(&s, &s.t.env, &dir).unwrap();
    checked(&s, &s.t.env_all_users, &dir).unwrap();
    assert!(!dir.exists());
    fs::create_dir(&dir).unwrap();
    checked(&s, &s.t.env, &dir).unwrap();
}

#[test]
fn 選擇的位置_有內容_是檔案_重新導向點都不能使用() {
    let s = Setup::new();
    let parent = s.t.root.join("Chosen");
    fs::create_dir(&parent).unwrap();

    let full = parent.join("Full");
    fs::create_dir(&full).unwrap();
    fs::write(full.join("a.txt"), b"a").unwrap();
    let file = parent.join("File");
    fs::write(&file, b"a").unwrap();
    let empty = parent.join("Empty");
    fs::create_dir(&empty).unwrap();
    let link = parent.join("Link");
    let out = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&empty)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");

    for dir in [full, file, link] {
        let err = checked(&s, &s.t.env, &dir).unwrap_err();
        assert!(
            matches!(err, InstallError::DirNotEmpty { .. }),
            "{}：{err:?}",
            dir.display()
        );
    }
}

#[test]
fn 選擇的位置_上層不存在() {
    let s = Setup::new();
    let dir = s.t.root.join("沒有").join("App");
    let err = checked(&s, &s.t.env, &dir).unwrap_err();
    assert!(
        matches!(err, InstallError::Place(PlaceError::ParentMissing(_))),
        "{err:?}"
    );
    // 所有使用者範圍安裝時會建立不存在的上層
    checked(&s, &s.t.env_all_users, &dir).unwrap();
    assert!(!s.t.root.join("沒有").exists());
}

/// 保護的檢查只在登錄表根是 HKLM 時執行。這裡只呼叫唯讀的函式。
#[test]
fn 選擇的位置_一般使用者可以修改時不能給所有使用者使用() {
    let s = Setup::new();
    let parent = s.t.root.join("Chosen");
    fs::create_dir(&parent).unwrap();
    let mut env = s.t.env_all_users.clone();
    env.reg_root = RegRoot::Hklm;
    let err = checked(&s, &env, &parent.join("App")).unwrap_err();
    assert!(
        matches!(err, InstallError::Place(PlaceError::NotProtected(_))),
        "{err:?}"
    );
}
