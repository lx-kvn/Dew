//! 全部在 TestEnv 的暫存資料夾底下。

use std::fs;
use std::path::PathBuf;

use super::*;
use crate::env::testing::TestEnv;
use crate::journal::{self, RunBegin, RunScope};

const APP_ID: &str = "0123456789abcdef0123456789abcdef";

struct Setup {
    t: TestEnv,
    install_dir: PathBuf,
    roots: AllowedRoots,
    journal: PathBuf,
}

impl Setup {
    fn new() -> Setup {
        let t = TestEnv::new();
        let install_dir = t.env.programs_dir.join("Foo");
        fs::create_dir_all(&install_dir).unwrap();
        let roots = AllowedRoots::for_run(&t.env, &install_dir, APP_ID).unwrap();
        Setup {
            journal: t.root.join("journal.jsonl"),
            install_dir,
            roots,
            t,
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

    fn ops(&self) -> Vec<Op> {
        journal::read(&self.journal).unwrap().remove(0).ops
    }

    fn outside_batch(&self) -> Vec<Op> {
        vec![
            Op::CreateDir {
                path: self.install_dir.join("a"),
            },
            Op::CreateFile {
                path: self.t.root.join("外面.txt"),
                size: 0,
                crc32: 0,
            },
        ]
    }
}

#[test]
fn 通過的項目照寫進日誌() {
    let s = Setup::new();
    let mut w = s.begin();
    let op = Op::CreateDir {
        path: s.install_dir.join("a"),
    };
    {
        let mut rec = Recorder::new(&mut w, &s.roots);
        rec.record(std::slice::from_ref(&op)).unwrap();
    }
    drop(w);
    assert_eq!(s.ops(), vec![op]);
}

#[test]
fn 有一項被拒_整批都不寫() {
    let s = Setup::new();
    let mut w = s.begin();
    {
        let mut rec = Recorder::new(&mut w, &s.roots);
        let err = rec.record(&s.outside_batch()).unwrap_err();
        assert!(matches!(err, RecordError::Refused(_)), "{err}");
    }
    drop(w);
    assert!(s.ops().is_empty());
}

#[test]
fn 被拒時錯誤寫出目標() {
    let s = Setup::new();
    let mut w = s.begin();
    let mut rec = Recorder::new(&mut w, &s.roots);
    match rec.record(&s.outside_batch()).unwrap_err() {
        RecordError::Refused(r) => assert!(r.target.contains("外面.txt"), "{}", r.target),
        e => panic!("應該是 Refused：{e}"),
    }
}

#[test]
fn 空的批次不寫() {
    let s = Setup::new();
    let mut w = s.begin();
    {
        let mut rec = Recorder::new(&mut w, &s.roots);
        rec.record(&[]).unwrap();
    }
    drop(w);
    assert!(s.ops().is_empty());
}

#[test]
fn 轉成_io_error_是_permission_denied() {
    let s = Setup::new();
    let mut w = s.begin();
    let mut rec = Recorder::new(&mut w, &s.roots);
    let err = rec.record(&s.outside_batch()).unwrap_err();
    let io_err = io::Error::from(err);
    assert_eq!(io_err.kind(), io::ErrorKind::PermissionDenied);
}
