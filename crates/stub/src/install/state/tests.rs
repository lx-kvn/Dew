//! `assume_cleaned` 與 `classify` 的每一條路徑。`Observed` 直接組出來，不碰登錄表。

use super::*;
use crate::env::testing::TestEnv;
use crate::journal::{RunBegin, RunScope};

const APP: &str = "0123456789abcdef0123456789abcdef";
const OTHER_APP: &str = "fedcba9876543210fedcba9876543210";

/// 一段安裝，裝在 `programs_dir` 底下。`committed` 為 `false` 時是還沒 commit 的段。
fn run(t: &TestEnv, id: &str, committed: bool, aborted: bool) -> Run {
    Run {
        id: id.to_string(),
        begin: RunBegin {
            scope: RunScope::User,
            app_id: APP.to_string(),
            app_version: "1.0".to_string(),
            install_dir: t.env.programs_dir.join("Haze"),
            install_dir_created: true,
            parents_created: 0,
        },
        ops: Vec::new(),
        committed,
        aborted,
    }
}

fn empty() -> Observed {
    Observed {
        key_there: false,
        listed: false,
        registry_version: None,
        journal_there: false,
        runs: None,
    }
}

/// 登錄表和日誌都在，日誌是 `runs`。
fn installed_with(runs: Vec<Run>) -> Observed {
    Observed {
        key_there: true,
        listed: true,
        registry_version: Some("2.0".to_string()),
        journal_there: true,
        runs: Some(runs),
    }
}

#[test]
fn 都不在_是第一次() {
    let t = TestEnv::new();
    assert!(matches!(classify(&t.env, APP, &empty()), Situation::Fresh));
}

#[test]
fn 只有登錄表_認不得() {
    let t = TestEnv::new();
    let o = Observed {
        key_there: true,
        listed: true,
        registry_version: Some("1.0".to_string()),
        ..empty()
    };
    assert!(matches!(classify(&t.env, APP, &o), Situation::Unrecognized));
}

#[test]
fn 日誌讀不懂_認不得() {
    let t = TestEnv::new();
    let o = Observed {
        journal_there: true,
        runs: None,
        ..empty()
    };
    assert!(matches!(classify(&t.env, APP, &o), Situation::Unrecognized));
}

#[test]
fn 日誌完整_機碼不在_解除安裝沒做完() {
    let t = TestEnv::new();
    let o = Observed {
        journal_there: true,
        runs: Some(vec![run(&t, "a", true, false)]),
        ..empty()
    };
    assert!(matches!(
        classify(&t.env, APP, &o),
        Situation::UninstallUnfinished
    ));
}

#[test]
fn 日誌完整_機碼在但沒有_display_name_解除安裝沒做完() {
    let t = TestEnv::new();
    let o = Observed {
        key_there: true,
        listed: false,
        journal_there: true,
        runs: Some(vec![run(&t, "a", true, false)]),
        ..empty()
    };
    assert!(matches!(
        classify(&t.env, APP, &o),
        Situation::UninstallUnfinished
    ));
}

#[test]
fn 日誌完整_登錄表在_認得() {
    let t = TestEnv::new();
    let o = installed_with(vec![run(&t, "a", true, false)]);
    match classify(&t.env, APP, &o) {
        Situation::Recognized { installed, total } => {
            assert_eq!(installed.runs.len(), 1);
            assert_eq!(total, 1);
        }
        _ => panic!("應該認得"),
    }
}

#[test]
fn 回滾完的段_算進總段數() {
    let t = TestEnv::new();
    let o = installed_with(vec![run(&t, "a", true, false), run(&t, "b", false, true)]);
    match classify(&t.env, APP, &o) {
        Situation::Recognized { installed, total } => {
            assert_eq!(installed.runs.len(), 1);
            assert_eq!(total, 2);
        }
        _ => panic!("應該認得"),
    }
}

#[test]
fn 別的_app_id_認不得() {
    let t = TestEnv::new();
    let o = installed_with(vec![run(&t, "a", true, false)]);
    assert!(matches!(
        classify(&t.env, OTHER_APP, &o),
        Situation::Unrecognized
    ));
}

#[test]
fn 最後一段沒_commit_認不得() {
    let t = TestEnv::new();
    let o = installed_with(vec![run(&t, "a", true, false), run(&t, "b", false, false)]);
    assert!(matches!(classify(&t.env, APP, &o), Situation::Unrecognized));
}

#[test]
fn 沒有標記_照原樣() {
    let t = TestEnv::new();
    let o = installed_with(vec![run(&t, "a", false, false)]);
    let (after, unfinished) = assume_cleaned(o.clone(), false);
    assert_eq!(after, o);
    assert!(!unfinished);
}

#[test]
fn 有標記_日誌都完成_照原樣() {
    let t = TestEnv::new();
    let o = installed_with(vec![run(&t, "a", true, false)]);
    let (after, unfinished) = assume_cleaned(o.clone(), true);
    assert_eq!(after, o);
    assert!(!unfinished);
}

#[test]
fn 有標記_第一段沒裝完_當成都不在() {
    let t = TestEnv::new();
    let o = installed_with(vec![run(&t, "a", false, false)]);
    let (after, unfinished) = assume_cleaned(o, true);
    assert_eq!(after, empty());
    assert!(unfinished);
}

#[test]
fn 有標記_升級沒裝完_留下前面的段() {
    let t = TestEnv::new();
    let first = run(&t, "a", true, false);
    let o = installed_with(vec![first.clone(), run(&t, "b", false, false)]);
    let (after, unfinished) = assume_cleaned(o, true);
    assert!(after.key_there);
    assert!(after.listed);
    assert!(after.journal_there);
    assert_eq!(after.registry_version, None);
    assert_eq!(after.runs, Some(vec![first]));
    assert!(unfinished);
}

#[test]
fn 有標記_日誌讀不懂_當成都不在() {
    let o = Observed {
        journal_there: true,
        runs: None,
        ..empty()
    };
    let (after, unfinished) = assume_cleaned(o, true);
    assert_eq!(after, empty());
    assert!(unfinished);
}
