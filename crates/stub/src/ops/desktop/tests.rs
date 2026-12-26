//! 全部在 TestEnv 的暫存資料夾底下，不會碰到真正的桌面。

use std::cell::Cell;
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::Command;

use super::*;
use crate::env::testing::TestEnv;
use crate::journal::{self, JournalWriter, RunBegin, RunScope};
use crate::ops::shortcut::link_target;

thread_local! {
    /// 讓下一次寫入捷徑內容失敗。
    pub static FAIL_SAVE: Cell<bool> = const { Cell::new(false) };
}

const APP: &str = "com.example.desktop";

struct Setup {
    t: TestEnv,
    dir: PathBuf,
    journal: PathBuf,
    roots: AllowedRoots,
    w: JournalWriter,
}

impl Setup {
    /// 桌面資料夾已經建立。
    fn new() -> Setup {
        let s = Setup::without_desktop();
        fs::create_dir_all(s.desktop()).unwrap();
        s
    }

    fn without_desktop() -> Setup {
        let t = TestEnv::new();
        let dir = t.env.programs_dir.join("Foo");
        fs::create_dir_all(&dir).unwrap();
        let roots = AllowedRoots::for_run(&t.env, &dir, APP).unwrap();
        let journal = dir.join(journal::FILE_NAME);
        let w = JournalWriter::begin(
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
            roots,
            w,
        }
    }

    fn desktop(&self) -> PathBuf {
        self.t.env.desktop_dir.clone().unwrap()
    }

    fn link(&self) -> PathBuf {
        self.desktop().join("Foo.lnk")
    }

    fn target(&self) -> PathBuf {
        self.dir.join("app.exe")
    }

    fn create(&mut self) -> Created {
        let target = self.target();
        let mut rec = Recorder::new(&mut self.w, &self.roots);
        create(&mut rec, &self.roots, "Foo.lnk", &target).unwrap()
    }

    fn remove(&mut self) -> Removed {
        let target = self.target();
        let mut rec = Recorder::new(&mut self.w, &self.roots);
        remove(&mut rec, &self.roots, "Foo.lnk", &target).unwrap()
    }

    fn ops(&self) -> Vec<Op> {
        journal::read(&self.journal).unwrap().remove(0).ops
    }
}

#[test]
fn 檔名和開始功能表的捷徑相同() {
    let target = PathBuf::from(r"C:\x\Foo\app.exe");
    assert_eq!(shortcut_name("A:B", &target), "A_B.lnk");
    assert_eq!(shortcut_name("...", &target), "Foo.lnk");
}

#[test]
fn 建立成功() {
    let mut s = Setup::new();
    assert!(!exists(&s.roots, "Foo.lnk").unwrap());
    let r = s.create();
    assert!(matches!(r, Created::Created), "{r:?}");
    assert!(exists(&s.roots, "Foo.lnk").unwrap());
    assert_eq!(link_target(&s.link()).unwrap(), s.target());
    assert_eq!(
        s.ops(),
        [Op::CreateDesktopShortcut {
            name: "Foo.lnk".into(),
            target: s.target()
        }]
    );
}

#[test]
fn 已有同名的項目_不更動也不記日誌() {
    let mut s = Setup::new();
    fs::write(s.link(), b"mine").unwrap();
    assert!(matches!(s.create(), Created::AlreadyThere));
    assert_eq!(fs::read(s.link()).unwrap(), b"mine");
    fs::remove_file(s.link()).unwrap();
    fs::create_dir(s.link()).unwrap();
    assert!(matches!(s.create(), Created::AlreadyThere));
    assert!(s.ops().is_empty());
}

#[test]
fn 桌面資料夾不存在_不建立資料夾() {
    let mut s = Setup::without_desktop();
    assert!(matches!(s.create(), Created::Unavailable));
    assert!(matches!(s.remove(), Removed::NotThere));
    assert!(!s.desktop().exists());
    assert!(s.ops().is_empty());
}

#[test]
fn 沒有桌面() {
    let mut s = Setup::new();
    let mut env = s.t.env.clone();
    env.desktop_dir = None;
    s.roots = AllowedRoots::for_run(&env, &s.dir, APP).unwrap();
    assert!(!exists(&s.roots, "Foo.lnk").unwrap());
    assert!(matches!(s.create(), Created::Unavailable));
    assert!(matches!(s.remove(), Removed::Unavailable));
    assert!(s.ops().is_empty());
}

#[test]
fn 寫入捷徑失敗_不留下檔案() {
    let mut s = Setup::new();
    FAIL_SAVE.set(true);
    let r = s.create();
    assert!(matches!(r, Created::Failed(_)), "{r:?}");
    assert!(!s.link().exists());
    assert_eq!(s.ops().len(), 1);

    // 回滾時重新建立失敗，也不留下空檔案。
    FAIL_SAVE.set(true);
    let o = undo_remove(&s.roots, "Foo.lnk", &s.target());
    assert!(matches!(o, Outcome::Failed(_)), "{o}");
    assert!(!s.link().exists());
}

#[test]
fn 佔住檔名失敗_不刪除任何檔案() {
    let s = Setup::new();
    fs::write(s.link(), b"mine").unwrap();
    let e = place_link(&s.link(), &s.target()).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(s.link()).unwrap(), b"mine");
}

#[test]
fn 移除成功() {
    let mut s = Setup::new();
    assert!(matches!(s.create(), Created::Created));
    let r = s.remove();
    assert!(matches!(r, Removed::Removed), "{r:?}");
    assert!(!s.link().exists());
    assert_eq!(
        s.ops()[1],
        Op::RemoveDesktopShortcut {
            name: "Foo.lnk".into(),
            target: s.target()
        }
    );
}

#[test]
fn 沒有捷徑或是同名的資料夾_不記日誌() {
    let mut s = Setup::new();
    assert!(matches!(s.remove(), Removed::NotThere));
    fs::create_dir(s.link()).unwrap();
    assert!(matches!(s.remove(), Removed::NotThere));
    assert!(s.link().is_dir());
    assert!(s.ops().is_empty());
}

#[test]
fn 移除失敗() {
    let mut s = Setup::new();
    fs::write(s.link(), b"x").unwrap();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(s.link())
        .unwrap();
    let r = s.remove();
    assert!(matches!(r, Removed::Failed(_)), "{r:?}");
    assert_eq!(s.ops().len(), 1);
    drop(locked);
    assert!(s.link().exists());
}

#[test]
fn 桌面是_junction_不建立也不移除() {
    let mut s = Setup::without_desktop();
    let outside = s.t.root.join("Outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("Foo.lnk"), b"victim").unwrap();
    let out = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(s.desktop())
        .arg(&outside)
        .output()
        .expect("執行 mklink 失敗");
    assert!(out.status.success(), "mklink 失敗：{out:?}");

    assert!(exists(&s.roots, "Foo.lnk").is_err());
    assert!(matches!(s.create(), Created::Unavailable));
    assert!(matches!(s.remove(), Removed::Unavailable));
    assert!(s.ops().is_empty());
    assert_eq!(fs::read(outside.join("Foo.lnk")).unwrap(), b"victim");
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
}

#[test]
fn 完成後移除和重新建立_不寫日誌() {
    let mut s = Setup::new();
    fs::write(s.target(), b"MZ").unwrap();
    assert!(matches!(s.create(), Created::Created));
    let ops = s.ops();
    let set = |present| set_present(&s.roots, "Foo.lnk", &s.target(), present).unwrap();

    assert!(!set(false));
    assert!(!s.link().exists());
    // 捷徑已經不存在時移除。
    assert!(!set(false));
    assert!(set(true));
    assert_eq!(link_target(&s.link()).unwrap(), s.target());
    // 捷徑已經存在時建立，內容沒有改變。
    let before = fs::read(s.link()).unwrap();
    assert!(set(true));
    assert_eq!(fs::read(s.link()).unwrap(), before);
    assert_eq!(s.ops(), ops);
}

#[test]
fn 重新建立時不覆寫使用者的同名檔案() {
    let mut s = Setup::new();
    fs::write(s.target(), b"MZ").unwrap();
    assert!(matches!(s.create(), Created::Created));
    assert!(!set_present(&s.roots, "Foo.lnk", &s.target(), false).unwrap());
    fs::write(s.link(), b"mine").unwrap();
    assert!(set_present(&s.roots, "Foo.lnk", &s.target(), true).unwrap());
    assert_eq!(fs::read(s.link()).unwrap(), b"mine");
}

#[test]
fn 同名的資料夾不刪除() {
    let s = Setup::new();
    fs::create_dir(s.link()).unwrap();
    assert!(set_present(&s.roots, "Foo.lnk", &s.target(), false).unwrap());
    assert!(s.link().is_dir());
}

#[test]
fn 目標不是一般檔案時不建立() {
    let s = Setup::new();
    let set = || set_present(&s.roots, "Foo.lnk", &s.target(), true).unwrap();
    // 目標不存在。
    assert!(!set());
    assert!(!s.link().exists());
    // 目標是資料夾。
    fs::create_dir(s.target()).unwrap();
    assert!(!set());
    assert!(!s.link().exists());
    // 桌面已經有同名的檔案時，傳回實際的狀態。
    fs::write(s.link(), b"mine").unwrap();
    assert!(set());
    assert_eq!(fs::read(s.link()).unwrap(), b"mine");
}

#[test]
fn 移除和建立失敗是錯誤() {
    let mut s = Setup::new();
    fs::write(s.target(), b"MZ").unwrap();
    assert!(matches!(s.create(), Created::Created));
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(s.link())
        .unwrap();
    assert!(set_present(&s.roots, "Foo.lnk", &s.target(), false).is_err());
    drop(locked);
    assert!(s.link().exists());

    fs::remove_file(s.link()).unwrap();
    FAIL_SAVE.set(true);
    assert!(set_present(&s.roots, "Foo.lnk", &s.target(), true).is_err());
    assert!(!s.link().exists());
}
