//! 無訊息模式結束正在使用檔案的 App（ADR-0019 第 8 節）。
//!
//! 分類和結束的方法沿用 [`crate::end_apps`]。無訊息模式沒有畫面，所以畫面上列出的清單
//! 由這裡在同一個行程查詢。

use std::path::PathBuf;

use super::args::CloseApps;
use crate::busy::BusyApp;
use crate::end_apps::{self, Ended};

/// 傳回 `Ok` 時可以繼續。傳回 `Err` 時是仍在使用檔案的程式。
pub fn close(files: &[PathBuf], how: CloseApps) -> Result<(), Vec<BusyApp>> {
    let busy = end_apps::find(files);
    if busy.is_empty() {
        return Ok(());
    }
    if how == CloseApps::No {
        return Err(busy);
    }
    let left = match end_apps::ask(files, &names(&busy)) {
        Ended::All => return Ok(()),
        // 清單改變，或含有不能結束的程式。這時不強制結束。
        Ended::Changed(apps) => return Err(apps),
        Ended::Left(apps) => apps,
    };
    if how != CloseApps::Force {
        return Err(left);
    }
    match end_apps::force(files, &names(&left)) {
        Ended::All => Ok(()),
        Ended::Changed(apps) | Ended::Left(apps) => Err(apps),
    }
}

fn names(apps: &[BusyApp]) -> Vec<String> {
    apps.iter().map(|a| a.name.clone()).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::end_apps::tests::{App, Role, fixture};
    use crate::env::testing::TestEnv;

    /// 行程放開檔案之後可能還沒完全結束，所以等待一小段時間。
    fn ended(app: &mut App) -> bool {
        let start = Instant::now();
        while app.running() {
            if start.elapsed() > Duration::from_secs(5) {
                return false;
            }
            thread::sleep(Duration::from_millis(50));
        }
        true
    }

    #[test]
    fn 沒有程式使用檔案() {
        let env = TestEnv::new();
        let path = env.root.join("unused.bin");
        fs::write(&path, b"x").unwrap();
        for how in [CloseApps::No, CloseApps::Ask, CloseApps::Force] {
            assert_eq!(close(std::slice::from_ref(&path), how), Ok(()), "{how:?}");
        }
    }

    #[test]
    fn 有視窗的程式_no_不結束_ask_結束() {
        let mut f = fixture(Role::Window, 1);
        let busy = close(&f.files, CloseApps::No).unwrap_err();
        assert_eq!(busy.len(), 1, "{busy:?}");
        assert!(f.apps[0].running());
        assert_eq!(close(&f.files, CloseApps::Ask), Ok(()));
        assert!(ended(&mut f.apps[0]));
    }

    #[test]
    fn 拒絕結束的程式只有_force_結束() {
        let mut f = fixture(Role::Refuse, 1);
        assert!(close(&f.files, CloseApps::Ask).is_err());
        assert!(f.apps[0].running());
        assert_eq!(close(&f.files, CloseApps::Force), Ok(()));
        assert!(ended(&mut f.apps[0]));
    }

    #[test]
    fn 沒有視窗的程式只有_force_結束() {
        let mut f = fixture(Role::Console, 1);
        assert!(close(&f.files, CloseApps::Ask).is_err());
        assert!(f.apps[0].running());
        assert_eq!(close(&f.files, CloseApps::Force), Ok(()));
        assert!(ended(&mut f.apps[0]));
    }
}
