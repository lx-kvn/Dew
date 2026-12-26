//! 全部在 TestEnv 的資料夾底下，不碰真的開始功能表。

use std::fs;
use std::path::PathBuf;

use windows::Win32::Foundation::MAX_PATH;
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};

use super::*;
use crate::env::testing::TestEnv;
use crate::journal::{self, JournalWriter, RunBegin, RunScope};
use crate::roots::AllowedRoots;
use crate::undo::{Mode, undo};

const APP_ID: &str = "0123456789abcdef0123456789abcdef";

struct Setup {
    t: TestEnv,
    journal_path: PathBuf,
    target: PathBuf,
}

impl Setup {
    fn new() -> Setup {
        let t = TestEnv::new();
        fs::create_dir_all(&t.env.start_menu_dir).unwrap();
        let dest = t.env.programs_dir.join("Foo");
        fs::create_dir_all(&dest).unwrap();
        Setup {
            journal_path: t.root.join("journal.jsonl"),
            target: dest.join("app.exe"),
            t,
        }
    }

    fn roots(&self) -> AllowedRoots {
        AllowedRoots::for_run(&self.t.env, &self.t.env.programs_dir.join("Foo"), APP_ID).unwrap()
    }

    fn begin(&self) -> JournalWriter {
        JournalWriter::begin(
            &self.journal_path,
            RunBegin {
                scope: RunScope::User,
                app_id: APP_ID.into(),
                app_version: "1.0.0".into(),
                install_dir: self.t.env.programs_dir.join("Foo"),
                install_dir_created: true,
                parents_created: 0,
            },
        )
        .unwrap()
    }
}

/// 讀回捷徑的目標和工作目錄。
fn read_link(path: &Path) -> (PathBuf, PathBuf) {
    let w = wide(path);
    let _com = ComGuard::init().unwrap();
    // SAFETY: 緩衝區是自己的；字串以 0 結尾；COM 已初始化。
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        let file: IPersistFile = link.cast().unwrap();
        file.Load(PCWSTR(w.as_ptr()), STGM(0)).unwrap();
        let to_path = |buf: &[u16]| {
            let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            PathBuf::from(String::from_utf16_lossy(&buf[..n]))
        };
        let mut buf = [0u16; MAX_PATH as usize];
        let mut fd = WIN32_FIND_DATAW::default();
        link.GetPath(&mut buf, &mut fd, 0).unwrap();
        let target = to_path(&buf);
        let mut wd = [0u16; MAX_PATH as usize];
        link.GetWorkingDirectory(&mut wd).unwrap();
        (target, to_path(&wd))
    }
}

#[test]
fn 建出捷徑且目標和工作目錄正確() {
    let s = Setup::new();
    let mut w = s.begin();
    let roots = s.roots();
    let mut rec = Recorder::new(&mut w, &roots);
    let p = create_shortcut(&mut rec, &s.t.env.start_menu_dir, "我的 App", &s.target).unwrap();
    assert_eq!(p, s.t.env.start_menu_dir.join("我的 App.lnk"));
    assert!(p.is_file());
    let (target, workdir) = read_link(&p);
    assert_eq!(target, s.target);
    assert_eq!(workdir, s.target.parent().unwrap());
}

#[test]
fn 名稱不能用的字元換成底線() {
    let s = Setup::new();
    let mut w = s.begin();
    let roots = s.roots();
    let mut rec = Recorder::new(&mut w, &roots);
    let p = create_shortcut(&mut rec, &s.t.env.start_menu_dir, "A:B?C*D", &s.target).unwrap();
    assert_eq!(p.file_name().unwrap(), "A_B_C_D.lnk");
    assert!(p.is_file());
    assert_eq!(read_link(&p).0, s.target);
}

#[test]
fn 名稱整理規則() {
    assert_eq!(
        sanitize_name(r#"a\b/c:d*e?f"g<h>i|j"#),
        "a_b_c_d_e_f_g_h_i_j"
    );
    assert_eq!(sanitize_name("名稱. . "), "名稱");
    assert_eq!(sanitize_name("  x  "), "x");
    assert_eq!(sanitize_name(". ."), "");
    assert_eq!(sanitize_name(""), "");
    // Windows 保留名稱
    assert_eq!(sanitize_name("CON"), "CON_");
    assert_eq!(sanitize_name("nul"), "nul_");
    assert_eq!(sanitize_name("Com1"), "Com1_");
    assert_eq!(sanitize_name("LPT9.app"), "LPT9_.app");
    assert_eq!(sanitize_name("COM10"), "COM10");
    assert_eq!(sanitize_name("Console"), "Console");
}

#[test]
fn 名稱是空的就用安裝資料夾名() {
    let s = Setup::new();
    let mut w = s.begin();
    let roots = s.roots();
    let mut rec = Recorder::new(&mut w, &roots);
    let p = create_shortcut(&mut rec, &s.t.env.start_menu_dir, " . ", &s.target).unwrap();
    assert_eq!(p.file_name().unwrap(), "Foo.lnk");
}

#[test]
fn 已經存在就擋下來且不動原檔也不記日誌() {
    let s = Setup::new();
    let existing = s.t.env.start_menu_dir.join("Foo.lnk");
    fs::write(&existing, b"not mine").unwrap();
    let mut w = s.begin();
    let roots = s.roots();
    let mut rec = Recorder::new(&mut w, &roots);
    let err = create_shortcut(&mut rec, &s.t.env.start_menu_dir, "Foo", &s.target).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&existing).unwrap(), b"not mine");
    drop(w);
    let runs = journal::read(&s.journal_path).unwrap();
    assert!(runs[0].ops.is_empty());
}

#[test]
fn 捷徑在允許的根外面_不建立() {
    let s = Setup::new();
    let other = s.t.root.join("別的資料夾");
    fs::create_dir_all(&other).unwrap();
    let mut w = s.begin();
    let roots = s.roots();
    let mut rec = Recorder::new(&mut w, &roots);
    let err = create_shortcut(&mut rec, &other, "Foo", &s.target).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    drop(w);
    assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
    let runs = journal::read(&s.journal_path).unwrap();
    assert!(runs[0].ops.is_empty());
}

#[test]
fn 日誌有記且回滾後捷徑消失() {
    let s = Setup::new();
    let mut w = s.begin();
    let roots = s.roots();
    let mut rec = Recorder::new(&mut w, &roots);
    let p = create_shortcut(&mut rec, &s.t.env.start_menu_dir, "Foo", &s.target).unwrap();
    drop(w);
    let runs = journal::read(&s.journal_path).unwrap();
    assert_eq!(runs[0].ops, vec![Op::CreateShortcut { path: p.clone() }]);

    let roots = AllowedRoots::for_run(&s.t.env, &s.t.env.programs_dir.join("Foo"), APP_ID).unwrap();
    let report = undo(&runs, Mode::Rollback, &roots);
    assert!(report.is_clean(), "{report:?}");
    assert!(!p.exists());
}

#[test]
fn com_已經用別的模式初始化也能建() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    let s = Setup::new();
    let mut w = s.begin();
    let roots = s.roots();
    let mut rec = Recorder::new(&mut w, &roots);
    // 這個測試執行緒先用 MTA 初始化，create_shortcut 會遇到 RPC_E_CHANGED_MODE。
    // SAFETY: 配對的 CoUninitialize 在最後。
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let p = create_shortcut(&mut rec, &s.t.env.start_menu_dir, "Foo", &s.target).unwrap();
    assert!(p.is_file());
    // SAFETY: 對應上面成功的初始化。
    unsafe { CoUninitialize() };
}
