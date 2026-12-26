//! 安裝和升級時依照負載的 `path_exe` 修改 PATH（ADR-0017 第 3、5 節）。
//!
//! 這裡只決定要加入或移除哪一個資料夾。讀寫登錄表和記日誌由 [`path_env`] 處理。
//! 解除安裝和回滾由日誌的還原處理，不在這裡。

use std::io;
use std::path::{Path, PathBuf};

use payload::Manifest;

use super::{Ctx, InstallError, Prior, relative_path, step};
use crate::journal;
use crate::ops::files;
use crate::ops::path_env::{self, Added};
use crate::ops::recorder::Recorder;
use crate::version::{self, VersionOrder};

#[cfg(test)]
mod tests;

/// 這次要加進 PATH 的資料夾。`path_exe` 沒有值，或路徑無法安全地加進 PATH 時是 `None`。
fn wanted(install_dir: &Path, manifest: &Manifest, log: &mut dyn FnMut(&str)) -> Option<PathBuf> {
    let exe = relative_path(install_dir, manifest.path_exe.as_deref()?);
    // 由路徑元件重新組合，安裝目錄裡的 `/` 會換成 `\`，結尾的 `\` 會去掉。
    let dir: PathBuf = exe.parent()?.components().collect();
    if !dir.to_str().is_some_and(payload::path_dir_is_safe) {
        log("安裝資料夾的路徑含有無法加進 PATH 的字元，沒有加進 PATH");
        return None;
    }
    Some(dir)
}

/// 這次是否以相同版本重新安裝。重新安裝等同修復，使用者移除過的項目會再次加入。
/// 全新安裝時是 `false`。桌面捷徑使用同一個判斷。
pub(super) fn is_reinstall(prior: Option<&Prior>, manifest: &Manifest) -> bool {
    prior.and_then(|p| p.runs.last()).is_some_and(|r| {
        version::compare(&manifest.app_version, &r.begin.app_version) == VersionOrder::Same
    })
}

/// 依照新舊版的設定修改 PATH。先記日誌再修改。
///
/// 不論是否修改了 PATH，結束前都經過停靠點 `after_path`。
pub(super) fn apply(
    ctx: &mut Ctx,
    rec: &mut Recorder,
    manifest: &Manifest,
) -> Result<(), InstallError> {
    change(ctx, rec, manifest)?;
    ctx.stop_point("after_path")
}

fn change(ctx: &mut Ctx, rec: &mut Recorder, manifest: &Manifest) -> Result<(), InstallError> {
    let prior = ctx.prior;
    let owned = prior.and_then(|p| journal::owned_path_entry(&p.runs));
    let wanted = wanted(ctx.install_dir, manifest, &mut *ctx.log);
    let reinstall = is_reinstall(prior, manifest);
    let (root, key) = ctx.roots.path_location();
    let fail = |e: io::Error| step("修改 PATH")(e);

    match (owned, wanted) {
        (None, None) => ctx.say("PATH 不需要更動"),
        (None, Some(new)) => add(ctx, rec, &new)?,
        (Some(old), Some(new)) if files::path_key(&old) == files::path_key(&new) => {
            if reinstall {
                add(ctx, rec, &new)?;
            } else {
                // 不讀取 PATH，使用者移除過的項目因此不會加回來。
                ctx.say("PATH 不需要更動");
            }
        }
        (Some(old), None) => match path_env::remove(rec, root, key, &old) {
            Ok(true) => ctx.say(&format!("已從 PATH 移除舊的項目：{}", old.display())),
            Ok(false) => ctx.say("PATH 不需要更動"),
            // 這時不需要加入任何項目，PATH 無法辨識不應該阻止更新。
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                ctx.say(&format!("沒有移除 PATH 的舊項目：{e}"));
            }
            Err(e) => return Err(fail(e)),
        },
        (Some(old), Some(new)) => {
            let removed = path_env::remove(rec, root, key, &old).map_err(fail)?;
            if removed {
                ctx.say(&format!("已從 PATH 移除舊的項目：{}", old.display()));
            }
            if removed || reinstall {
                add(ctx, rec, &new)?;
            } else {
                ctx.say("使用者已經移除 PATH 的項目，沒有再加入");
            }
        }
    }
    Ok(())
}

/// 把 `dir` 加進 PATH，並記錄結果。
fn add(ctx: &mut Ctx, rec: &mut Recorder, dir: &Path) -> Result<(), InstallError> {
    let (root, key) = ctx.roots.path_location();
    match path_env::add(rec, root, key, dir).map_err(step("修改 PATH"))? {
        Added::Added => ctx.say(&format!("已加進 PATH：{}", dir.display())),
        Added::AlreadyThere => ctx.say("PATH 已經有相同的項目，沒有更動"),
    }
    Ok(())
}
