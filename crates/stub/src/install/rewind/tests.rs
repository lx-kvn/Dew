//! `rewind` 的每一條路徑。全部在 TestEnv 的暫存資料夾底下。

use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;

use super::*;
use crate::env::testing::TestEnv;
use crate::journal::{JournalWriter, Op, RunScope};
use crate::ops::recorder::Recorder;

const APP: &str = "0123456789abcdef0123456789abcdef";
const CONTENT: &[u8] = b"hello rewind";

struct Fixture {
    /// 只為了讓暫存環境活到測試結束。
    _t: TestEnv,
    install_dir: PathBuf,
    roots: AllowedRoots,
    journal_path: PathBuf,
}

impl Fixture {
    /// 建好安裝目錄和解除安裝資料夾，日誌的位置在解除安裝資料夾裡，但還沒寫。
    fn new() -> Fixture {
        let t = TestEnv::new();
        fs::create_dir_all(&t.env.programs_dir).unwrap();
        let install_dir = t.env.programs_dir.join("Haze");
        let roots = AllowedRoots::for_run(&t.env, &install_dir, APP).unwrap();
        fs::create_dir(&install_dir).unwrap();
        fs::create_dir_all(roots.uninstall_dir()).unwrap();
        let journal_path = roots.uninstall_dir().join(journal::FILE_NAME);
        Fixture {
            _t: t,
            install_dir,
            roots,
            journal_path,
        }
    }

    fn begin(&self, created: bool) -> RunBegin {
        RunBegin {
            scope: RunScope::User,
            app_id: APP.to_string(),
            app_version: "1.0".to_string(),
            install_dir: self.install_dir.clone(),
            install_dir_created: created,
            parents_created: 0,
        }
    }

    /// 寫出一個檔案，經由 `Recorder` 先記 `create_file` 再寫檔。
    fn put(&self, w: &mut JournalWriter, name: &str) -> PathBuf {
        let path = self.install_dir.join(name);
        let op = Op::CreateFile {
            path: path.clone(),
            size: CONTENT.len() as u64,
            crc32: crc32fast::hash(CONTENT),
        };
        Recorder::new(w, &self.roots).record(&[op]).unwrap();
        fs::write(&path, CONTENT).unwrap();
        path
    }
}

/// 開著這個檔案但不讓別人刪除，讓還原這個檔案時失敗。
fn lock(path: &PathBuf) -> File {
    OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .unwrap()
}

#[test]
fn 全新_倒回後日誌和資料夾都不在() {
    let f = Fixture::new();
    let mut w = JournalWriter::begin(&f.journal_path, f.begin(true)).unwrap();
    let file = f.put(&mut w, "a.txt");
    drop(w);
    let runs = journal::read(&f.journal_path).unwrap();

    let begin = f.begin(true);
    let r = rewind(
        &f.journal_path,
        &f.roots,
        Target::Whole {
            runs: &runs,
            begin: &begin,
        },
    );
    assert!(r.is_ok(), "{r:?}");
    assert!(!file.exists());
    assert!(!f.journal_path.exists());
    assert!(!f.install_dir.exists());
    assert!(!f.roots.uninstall_dir().exists());
}

#[test]
fn 全新_沒有日誌_只刪資料夾() {
    let f = Fixture::new();
    let begin = f.begin(true);
    let r = rewind(
        &f.journal_path,
        &f.roots,
        Target::Whole {
            runs: &[],
            begin: &begin,
        },
    );
    assert!(r.is_ok(), "{r:?}");
    assert!(!f.install_dir.exists());
    assert!(!f.roots.uninstall_dir().exists());
}

#[test]
fn 全新_安裝目錄不是這次建的_留著() {
    let f = Fixture::new();
    let mut w = JournalWriter::begin(&f.journal_path, f.begin(false)).unwrap();
    let file = f.put(&mut w, "a.txt");
    drop(w);
    let runs = journal::read(&f.journal_path).unwrap();

    let begin = f.begin(false);
    let r = rewind(
        &f.journal_path,
        &f.roots,
        Target::Whole {
            runs: &runs,
            begin: &begin,
        },
    );
    assert!(r.is_ok(), "{r:?}");
    assert!(!file.exists());
    assert!(!f.journal_path.exists());
    assert!(f.install_dir.exists());
}

#[test]
fn 全新_有項目沒拆乾淨_停在還原() {
    let f = Fixture::new();
    let mut w = JournalWriter::begin(&f.journal_path, f.begin(true)).unwrap();
    let file = f.put(&mut w, "a.txt");
    drop(w);
    let runs = journal::read(&f.journal_path).unwrap();
    let _held = lock(&file);

    let begin = f.begin(true);
    let r = rewind(
        &f.journal_path,
        &f.roots,
        Target::Whole {
            runs: &runs,
            begin: &begin,
        },
    );
    let Err(failed) = r else {
        panic!("應該失敗");
    };
    assert!(matches!(failed.stop, Stop::Unclean), "{:?}", failed.stop);
    assert!(!failed.report.is_clean());
    assert!(f.journal_path.exists());
}

#[test]
fn 全新_解除安裝資料夾還有別的檔案_停在解除安裝資料夾() {
    let f = Fixture::new();
    let mut w = JournalWriter::begin(&f.journal_path, f.begin(true)).unwrap();
    f.put(&mut w, "a.txt");
    drop(w);
    let runs = journal::read(&f.journal_path).unwrap();
    fs::write(f.roots.uninstall_dir().join("stray.txt"), b"x").unwrap();

    let begin = f.begin(true);
    let r = rewind(
        &f.journal_path,
        &f.roots,
        Target::Whole {
            runs: &runs,
            begin: &begin,
        },
    );
    let Err(failed) = r else {
        panic!("應該失敗");
    };
    assert!(
        matches!(failed.stop, Stop::UninstallDir(_)),
        "{:?}",
        failed.stop
    );
    assert!(!f.journal_path.exists());
}

/// 第一段已經 commit，第二段記了一個檔案但沒有 commit。回傳第二段寫出的檔案。
fn two_runs(f: &Fixture) -> PathBuf {
    let w = JournalWriter::begin(&f.journal_path, f.begin(true)).unwrap();
    w.commit().unwrap();
    let mut w = JournalWriter::append_run(&f.journal_path, f.begin(false)).unwrap();
    let file = f.put(&mut w, "b.txt");
    drop(w);
    file
}

#[test]
fn 升級_只倒回最後一段並寫_abort() {
    let f = Fixture::new();
    let file = two_runs(&f);
    let runs = journal::read(&f.journal_path).unwrap();
    let before_first = runs[0].clone();

    let r = rewind(&f.journal_path, &f.roots, Target::Last { run: &runs[1] });
    assert!(r.is_ok(), "{r:?}");
    assert!(!file.exists());
    assert!(f.journal_path.exists());
    assert!(f.install_dir.exists());
    assert!(f.roots.uninstall_dir().exists());
    let after = journal::read(&f.journal_path).unwrap();
    assert_eq!(after[0], before_first);
    assert!(after[1].aborted);
}

#[test]
fn 升級_有項目沒拆乾淨_不寫_abort() {
    let f = Fixture::new();
    let file = two_runs(&f);
    let runs = journal::read(&f.journal_path).unwrap();
    let _held = lock(&file);

    let r = rewind(&f.journal_path, &f.roots, Target::Last { run: &runs[1] });
    let Err(failed) = r else {
        panic!("應該失敗");
    };
    assert!(matches!(failed.stop, Stop::Unclean), "{:?}", failed.stop);
    let after = journal::read(&f.journal_path).unwrap();
    assert!(!after[1].aborted);
}
