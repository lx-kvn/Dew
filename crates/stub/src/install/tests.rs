//! 全部在 TestEnv 的暫存資料夾和測試機碼底下，不碰真的開始功能表、登錄表。

use std::collections::BTreeMap;
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    KEY_ENUMERATE_SUB_KEYS, KEY_READ, RegEnumKeyExW, RegEnumValueW,
};
use windows::core::PWSTR;

use super::*;
use crate::env::testing::{TestEnv, fake_exe, hkcu_key_exists, manifest_for, write_installer};
use crate::ops::registry::{open, read_value_in};

pub(crate) const APP_ID: &str = "0123456789abcdef0123456789abcdef";
const STUB_LEN: usize = 0x400;
/// 全部的停靠點（`after_commit` 另外測，因為那時安裝已經完成）。
const POINTS: [&str; 9] = [
    "after_pending",
    "after_dir",
    "after_uninstall_dir",
    "after_begin",
    "after_files",
    "after_uninstall_exe",
    "after_icon",
    "after_registry",
    "before_commit",
];

pub(crate) struct Setup {
    pub(crate) t: TestEnv,
    pub(crate) exe: PathBuf,
    pub(crate) dir: PathBuf,
    pub(crate) files: Vec<(String, Vec<u8>)>,
    /// 清單裡的圖示（預設有一張，`without_icon` 沒有）。
    pub(crate) icon: Option<Vec<u8>>,
}

/// 測試用的圖示：PNG 開頭加一點內容就好，安裝只檢查開頭和大小，不解碼。
pub(crate) fn test_icon() -> Vec<u8> {
    let mut v = payload::PNG_SIGNATURE.to_vec();
    v.extend_from_slice(b"fake icon for tests");
    v
}

impl Setup {
    pub(crate) fn new() -> Setup {
        let files: Vec<(String, Vec<u8>)> = [
            ("app.exe", "MZ-fake-main"),
            ("a.txt", "第一個檔案"),
            ("sub/b.txt", "bbb bbb bbb"),
            ("sub/deep/c.dat", "cccccccccccccccccc"),
            ("d/e.txt", "最後一個"),
        ]
        .iter()
        .map(|(p, d)| (p.to_string(), d.as_bytes().to_vec()))
        .collect();
        Setup::with_files(files)
    }

    /// 打包時沒放圖示。
    pub(crate) fn without_icon() -> Setup {
        let mut s = Setup::new();
        s.icon = None;
        s.rebuild();
        s
    }

    pub(crate) fn with_files(files: Vec<(String, Vec<u8>)>) -> Setup {
        let t = TestEnv::new();
        // 開始功能表資料夾正式環境裡一定在。程式資料夾不一定（新電腦可能還沒有），
        // 這裡先建好；沒有的情況另外測（`程式資料夾還不存在也裝得起來`）。
        fs::create_dir_all(&t.env.start_menu_dir).unwrap();
        fs::create_dir_all(&t.env.programs_dir).unwrap();
        let exe = t.root.join("setup.exe");
        let s = Setup {
            dir: t.env.programs_dir.join("Foo"),
            exe,
            t,
            files,
            icon: Some(test_icon()),
        };
        s.rebuild();
        s
    }

    /// 照 `files`、`icon` 重寫安裝檔。
    fn rebuild(&self) {
        let refs: Vec<(&str, &[u8])> = self
            .files
            .iter()
            .map(|(p, d)| (p.as_str(), d.as_slice()))
            .collect();
        let mut manifest = manifest_for(&refs);
        manifest.icon_png = self.icon.clone();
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
            &self.t.env,
            &self.exe,
            &self.dir,
            hooks,
            &mut |_| {},
            progress,
            cancel,
        )
    }

    pub(crate) fn plain(&self) -> Result<InstallReport, InstallError> {
        install(&self.t.env, &self.exe, &self.dir)
    }

    pub(crate) fn marker(&self) -> bool {
        pending::exists(&self.t.env, APP_ID)
    }

    /// 解除安裝資料夾（ADR-0009）。
    pub(crate) fn udir(&self) -> PathBuf {
        uninstall_dir(&self.t.env, APP_ID)
    }

    pub(crate) fn key(&self) -> String {
        format!(r"{}\{APP_ID}", self.t.env.uninstall_key_parent)
    }
}

type RegTree = BTreeMap<String, BTreeMap<String, (u32, String)>>;

/// 環境的樣子：資料夾裡的東西（不含本程式自己的資料夾）和整棵測試機碼。
/// 值裡面的暫存根目錄換成 `<ROOT>`，讓不同環境可以比。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Look {
    fs: BTreeMap<String, Option<(u64, u32)>>,
    reg: RegTree,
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
        // 本程式自己的資料夾：未完成標記另外檢查；`Data`、`Data\Dew`、`Data\Dew\Uninstall`
        // 這幾層是本程式自己的，留著沒關係，只看裡面（解除安裝資料夾）。
        let own = ["Data", r"Data\Dew", r"Data\Dew\Uninstall"];
        if rel == r"Data\Dew\pending" {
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
    let k = open(key, KEY_READ | KEY_ENUMERATE_SUB_KEYS)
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
    let v = registry::read_value(key, name).unwrap()?;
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
    let v = registry::read_value(key, name).unwrap()?;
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
    assert_eq!(reg_string(&key, "DisplayVersion").unwrap(), "1.2.3");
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
fn 空資料夾也可以裝() {
    let s = Setup::new();
    fs::create_dir_all(&s.dir).unwrap();
    let report = s.plain().unwrap();
    assert_installed(&s, &report);
    let runs = journal::read(&s.udir().join(journal::FILE_NAME)).unwrap();
    assert!(!runs[0].begin.install_dir_created);
}

#[test]
fn 裝完再裝一次會擋下來_什麼都沒動() {
    let s = Setup::new();
    s.plain().unwrap();
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(
        matches!(&err, InstallError::AlreadyInstalled { version: Some(v) } if v == "1.2.3"),
        "{err:?}"
    );
    assert_eq!(look(&s), before);
    assert!(!s.marker());
    // 換一個資料夾也一樣擋（看的是 App ID）。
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
        files: 0,
        bytes: 0,
        previous_cleanup: None,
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
    // 下次開：標記指的 run 其實已經 commit → 只刪標記，然後因為已經裝了而擋下。
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(
        matches!(err, InstallError::AlreadyInstalled { .. }),
        "{err:?}"
    );
    assert!(!s.marker());
    assert_eq!(look(&s), before);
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
    let before = look(&s);
    let err = s.plain().unwrap_err();
    assert!(matches!(err, InstallError::AlreadyInstalled { .. }));
    assert!(!s.marker());
    assert_eq!(look(&s), before);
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
        let before = look(&s);
        let path = pending::marker_path(&s.t.env, APP_ID).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &content).unwrap();
        let err = s.plain().unwrap_err();
        assert!(matches!(err, InstallError::PendingCorrupt(_)), "{err:?}");
        assert_eq!(fs::read(&path).unwrap(), content, "標記不該被動");
        assert_eq!(look(&s), before);
    }
}

#[test]
fn 標記的日誌路徑跟安裝資料夾對不起來_不動() {
    let s = Setup::new();
    let before = look(&s);
    let other = s.t.root.join("elsewhere.jsonl");
    let marker = Marker {
        schema: pending::SCHEMA,
        run: None,
        scope: RunScope::User,
        install_dir: s.dir.clone(),
        journal: other,
    };
    pending::write(&s.t.env, APP_ID, &marker).unwrap();
    let err = s.plain().unwrap_err();
    assert!(matches!(err, InstallError::PendingCorrupt(_)), "{err:?}");
    assert!(s.marker());
    assert_eq!(look(&s), before);
}

#[test]
fn 標記指到不被允許的位置_不動() {
    let s = Setup::new();
    let before = look(&s);
    let bad = PathBuf::from(r"C:\Windows");
    let marker = Marker {
        schema: pending::SCHEMA,
        run: None,
        scope: RunScope::User,
        install_dir: bad.clone(),
        journal: bad.join(journal::FILE_NAME),
    };
    pending::write(&s.t.env, APP_ID, &marker).unwrap();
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
        registry::restore_value(&key, v, None).unwrap();
    }
    assert!(matches!(
        registry::delete_key_if_empty(&key).unwrap(),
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
    let before = look(&s);
    let marker = Marker {
        schema: pending::SCHEMA,
        run: None,
        scope: RunScope::User,
        install_dir: s.dir.clone(),
        journal: s.dir.join(journal::FILE_NAME),
    };
    pending::write(&s.t.env, APP_ID, &marker).unwrap();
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
    // 跟真的安裝的判斷一致。
    assert!(matches!(
        s.plain(),
        Err(InstallError::AlreadyInstalled { .. })
    ));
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
    assert!(matches!(
        s.plain(),
        Err(InstallError::AlreadyInstalled { .. })
    ));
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
    // 這張單只判斷：真的安裝照舊擋下來。
    assert!(matches!(
        s.plain(),
        Err(InstallError::AlreadyInstalled { .. })
    ));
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
