//! 安裝和升級時依照負載的 `desktop_shortcut` 建立或移除桌面捷徑（ADR-0020 第 4、5 節）。
//!
//! 這裡只決定要建立或移除哪一個捷徑。動桌面和記日誌由 [`crate::ops::desktop`] 處理。
//! 解除安裝和回滾由日誌的還原處理，不在這裡。

use std::io;
use std::path::{Path, PathBuf};

use payload::Manifest;

use super::path::is_reinstall;
use super::{Ctx, InstallError, record_step};
use crate::env::Env;
use crate::journal;
use crate::ops::desktop::{self, Created, Removed};
use crate::ops::files;
use crate::ops::recorder::Recorder;
use crate::roots::AllowedRoots;

#[cfg(test)]
mod tests;

/// 這一次安裝建立的桌面捷徑。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopShortcut {
    name: String,
    target: PathBuf,
    install_dir: PathBuf,
    app_id: String,
}

impl DesktopShortcut {
    /// 移除或重新建立捷徑，傳回之後的實際狀態。會讀寫檔案，不可以在畫面執行緒呼叫。
    ///
    /// 不寫日誌（ADR-0020 第 8 節）。建立捷徑需要的 COM 由 `save_link` 自行初始化，
    /// 所以任何執行緒都可以呼叫。
    pub fn set_present(&self, env: &Env, present: bool) -> io::Result<bool> {
        desktop::set_present(&self.roots(env)?, &self.name, &self.target, present)
    }

    /// 桌面目前是否有這個捷徑名稱的項目。[`Self::set_present`] 失敗時用來查詢實際的狀態。
    pub fn exists(&self, env: &Env) -> io::Result<bool> {
        desktop::exists(&self.roots(env)?, &self.name)
    }

    fn roots(&self, env: &Env) -> io::Result<AllowedRoots> {
        AllowedRoots::for_run(env, &self.install_dir, &self.app_id)
            .map_err(|r| io::Error::new(io::ErrorKind::PermissionDenied, r))
    }
}

/// 依照新舊版的設定建立或移除桌面捷徑（ADR-0020 第 4 節）。
///
/// 建立或移除失敗時只寫入記錄。只有寫入日誌失敗和停靠點會回傳錯誤。
/// 不論是否更動桌面，結束前都經過停靠點 `after_desktop`。
/// 這一次確實建立了捷徑時傳回它，其他情況傳回 `None`。
pub(super) fn apply(
    ctx: &mut Ctx,
    rec: &mut Recorder,
    manifest: &Manifest,
    main_exe: &Path,
) -> Result<Option<DesktopShortcut>, InstallError> {
    let created = change(ctx, rec, manifest, main_exe)?;
    ctx.stop_point("after_desktop")?;
    Ok(created.map(|(name, target)| DesktopShortcut {
        name,
        target,
        install_dir: ctx.install_dir.to_path_buf(),
        app_id: manifest.app_id.clone(),
    }))
}

fn change(
    ctx: &mut Ctx,
    rec: &mut Recorder,
    manifest: &Manifest,
    main_exe: &Path,
) -> Result<Option<(String, PathBuf)>, InstallError> {
    let prior = ctx.prior;
    let owned = prior.and_then(|p| journal::owned_desktop_shortcut(&p.runs));
    let wanted = manifest.desktop_shortcut.then(|| {
        (
            desktop::shortcut_name(&manifest.app_name, main_exe),
            main_exe.to_path_buf(),
        )
    });
    let reinstall = is_reinstall(prior, manifest);

    let mut created = None;
    match (owned, wanted) {
        (None, None) => ctx.say(UNCHANGED),
        (None, Some(new)) => created = create(ctx, rec, new)?,
        (Some(old), Some(new)) if same(&old, &new) => {
            if reinstall {
                created = create(ctx, rec, new)?;
            } else {
                // 不讀取桌面，使用者刪除過的捷徑因此不會建回來。
                ctx.say(UNCHANGED);
            }
        }
        (Some(old), None) => match remove(ctx, rec, &old)? {
            Removed::NotThere => ctx.say(USER_REMOVED),
            Removed::Removed | Removed::Unavailable | Removed::Failed(_) => {}
        },
        (Some(old), Some(new)) => match remove(ctx, rec, &old)? {
            Removed::Removed => created = create(ctx, rec, new)?,
            Removed::NotThere if reinstall => created = create(ctx, rec, new)?,
            Removed::NotThere => ctx.say(USER_REMOVED),
            // 舊的捷徑可能還在，不建立新的，避免桌面同時有兩個捷徑。
            Removed::Unavailable | Removed::Failed(_) => {}
        },
    }
    Ok(created)
}

const UNCHANGED: &str = "桌面捷徑不需要更動";
const USER_REMOVED: &str = "使用者已經移除桌面捷徑，沒有再建立";
const UNAVAILABLE: &str = "無法使用桌面資料夾，沒有更動桌面捷徑";

/// 兩個捷徑的檔名和目標是否都相同。比較時不分大小寫。
fn same(old: &(String, PathBuf), new: &(String, PathBuf)) -> bool {
    files::path_key(Path::new(&old.0)) == files::path_key(Path::new(&new.0))
        && files::path_key(&old.1) == files::path_key(&new.1)
}

/// 建立捷徑，並記錄結果。確實建立時傳回傳入的檔名和目標。
fn create(
    ctx: &mut Ctx,
    rec: &mut Recorder,
    new: (String, PathBuf),
) -> Result<Option<(String, PathBuf)>, InstallError> {
    let made =
        desktop::create(rec, ctx.roots, &new.0, &new.1).map_err(record_step("記桌面捷徑"))?;
    let created = matches!(made, Created::Created);
    match made {
        Created::Created => ctx.say("已建立桌面捷徑"),
        Created::AlreadyThere => ctx.say("桌面已經有同名的項目，沒有建立捷徑"),
        Created::Unavailable => ctx.say(UNAVAILABLE),
        Created::Failed(e) => ctx.say(&format!("無法建立桌面捷徑，照常繼續：{e}")),
    }
    Ok(created.then_some(new))
}

/// 移除捷徑，並記錄結果。`NotThere` 的記錄取決於是否接著建立，由呼叫的人寫。
fn remove(
    ctx: &mut Ctx,
    rec: &mut Recorder,
    (name, target): &(String, PathBuf),
) -> Result<Removed, InstallError> {
    let removed =
        desktop::remove(rec, ctx.roots, name, target).map_err(record_step("記桌面捷徑"))?;
    match &removed {
        Removed::Removed => ctx.say("已移除舊的桌面捷徑"),
        Removed::NotThere => {}
        Removed::Unavailable => ctx.say(UNAVAILABLE),
        Removed::Failed(e) => ctx.say(&format!("無法移除舊的桌面捷徑，照常繼續：{e}")),
    }
    Ok(removed)
}
