//! 桌面捷徑（ADR-0020）：先記日誌，才建立或移除 `.lnk`。
//!
//! 日誌只記錄檔名，資料夾由 [`AllowedRoots::desktop_shortcut_path`] 依照 `Env` 決定。
//! 所以這個模組建立和刪除的路徑都只會是桌面直接一層的 `.lnk`。
//! 桌面捷徑是附加的功能：建立或移除失敗時回傳 [`Created::Failed`]、[`Removed::Failed`]，
//! 只有寫日誌失敗時才回傳 `Err`，讓安裝停下來。出錯不自己回滾。

use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileAttributeTagInfo,
    GetFileInformationByHandleEx,
};

use crate::journal::Op;
use crate::ops::recorder::{RecordError, Recorder};
use crate::ops::remove::{Outcome, Why, final_path, mark_delete, to_io};
use crate::ops::shortcut::{save_link, shortcut_path};
use crate::roots::{AllowedRoots, Reject, Rule, is_cloud_tag, opened_matches};

#[cfg(test)]
mod tests;

/// [`create`] 的結果。
#[derive(Debug)]
pub enum Created {
    Created,
    /// 桌面已經有同名的項目，沒有更動，也沒有寫進日誌。
    AlreadyThere,
    /// 沒有可以使用的桌面，沒有寫進日誌。
    Unavailable,
    /// 已經寫進日誌，但是無法建立捷徑。桌面沒有留下這次建立的檔案。
    Failed(io::Error),
}

/// [`remove`] 的結果。
#[derive(Debug)]
pub enum Removed {
    Removed,
    /// 桌面沒有這個捷徑，沒有寫進日誌。
    NotThere,
    /// 沒有可以使用的桌面，沒有寫進日誌。
    Unavailable,
    /// 已經寫進日誌，但是無法移除捷徑。
    Failed(io::Error),
}

/// 桌面捷徑的檔名，規則和「開始」功能表的捷徑相同。
pub fn shortcut_name(app_name: &str, target: &Path) -> String {
    shortcut_path(Path::new(""), app_name, target)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 桌面目前是否有名稱為 `name` 的項目。沒有可以使用的桌面時是 `false`。
/// 路徑沒有通過檢查，或查詢失敗時回傳 `Err`。
pub fn exists(roots: &AllowedRoots, name: &str) -> io::Result<bool> {
    let Some(path) = roots
        .desktop_shortcut_path(name)
        .map_err(|r| io::Error::new(io::ErrorKind::PermissionDenied, r))?
    else {
        return Ok(false);
    };
    match fs::symlink_metadata(&path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// 先記日誌，再在桌面建立指向 `target` 的捷徑。桌面已經有同名的項目時不更動。
pub fn create(
    rec: &mut Recorder,
    roots: &AllowedRoots,
    name: &str,
    target: &Path,
) -> Result<Created, RecordError> {
    let Ok(Some(path)) = roots.desktop_shortcut_path(name) else {
        return Ok(Created::Unavailable);
    };
    // Dew 不建立桌面資料夾。
    if !path.parent().is_some_and(Path::is_dir) {
        return Ok(Created::Unavailable);
    }
    // 記日誌之前先擋：不然日誌會記著一個不是我們建的檔案，回滾時就刪到別人的東西。
    match fs::symlink_metadata(&path) {
        Ok(_) => return Ok(Created::AlreadyThere),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Ok(Created::Unavailable),
    }

    rec.record(&[Op::CreateDesktopShortcut {
        name: name.to_string(),
        target: target.to_path_buf(),
    }])?;

    Ok(match place_link(&path, target) {
        Ok(()) => Created::Created,
        Err(e) => Created::Failed(e),
    })
}

/// 先記日誌，再移除桌面上名稱為 `name` 的捷徑。`target` 記在日誌裡，回滾時用來重新建立。
pub fn remove(
    rec: &mut Recorder,
    roots: &AllowedRoots,
    name: &str,
    target: &Path,
) -> Result<Removed, RecordError> {
    let Ok(Some(path)) = roots.desktop_shortcut_path(name) else {
        return Ok(Removed::Unavailable);
    };
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() => {}
        // 同名的資料夾不是我們建的捷徑，不更動。
        Ok(_) => return Ok(Removed::NotThere),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Removed::NotThere),
        Err(_) => return Ok(Removed::Unavailable),
    }

    rec.record(&[Op::RemoveDesktopShortcut {
        name: name.to_string(),
        target: target.to_path_buf(),
    }])?;

    Ok(match delete_link(&path) {
        // 寫日誌期間捷徑消失了，結果和移除相同。
        Outcome::Done | Outcome::Skipped(_) => Removed::Removed,
        Outcome::Failed(e) => Removed::Failed(e),
        other => Removed::Failed(io::Error::other(other.to_string())),
    })
}

/// 還原 `create_desktop_shortcut`：刪除桌面上的捷徑。
pub(crate) fn undo_create(roots: &AllowedRoots, name: &str) -> Outcome {
    match roots.desktop_shortcut_path(name) {
        Ok(Some(path)) => delete_link(&path),
        Ok(None) => Outcome::Skipped(Why::NotFound),
        Err(r) => Outcome::Refused(r),
    }
}

/// 還原 `remove_desktop_shortcut`：桌面沒有同名的項目時，以 `target` 重新建立。
pub(crate) fn undo_remove(roots: &AllowedRoots, name: &str, target: &Path) -> Outcome {
    let path = match roots.desktop_shortcut_path(name) {
        Ok(Some(path)) => path,
        Ok(None) => return Outcome::Skipped(Why::NotFound),
        Err(r) => return Outcome::Refused(r),
    };
    if !path.parent().is_some_and(Path::is_dir) {
        return Outcome::Skipped(Why::NotFound);
    }
    // 已經有同名的項目時不蓋掉。原因沿用 PATH 還原在項目已經存在時使用的值。
    match fs::symlink_metadata(&path) {
        Ok(_) => return Outcome::Skipped(Why::NotFound),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Outcome::Failed(e),
    }
    match place_link(&path, target) {
        Ok(()) => Outcome::Done,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Outcome::Skipped(Why::NotFound),
        Err(e) => Outcome::Failed(e),
    }
}

/// 安裝完成之後移除或重新建立桌面捷徑（ADR-0020 第 8 節）。不寫日誌。
/// 傳回操作之後桌面是否有名稱為 `name` 的項目。
///
/// 移除和建立分別沿用 [`undo_create`] 和 [`undo_remove`]，所以檢查的規則和日誌的還原相同。
///
/// 要求建立而 `target` 不是存在的一般檔案時不建立捷徑，只傳回實際的狀態。使用者可能在完成畫面
/// 開啟時解除安裝，這時建立的捷徑會指向不存在的程式，之後也沒有人移除它。檢查時不跟隨
/// 重新導向點。
pub(crate) fn set_present(
    roots: &AllowedRoots,
    name: &str,
    target: &Path,
    present: bool,
) -> io::Result<bool> {
    if present && !fs::symlink_metadata(target).is_ok_and(|m| m.is_file()) {
        return exists(roots, name);
    }
    let outcome = if present {
        undo_remove(roots, name, target)
    } else {
        undo_create(roots, name)
    };
    match outcome {
        Outcome::Failed(e) => Err(e),
        Outcome::Refused(r) => Err(io::Error::new(io::ErrorKind::PermissionDenied, r)),
        _ => exists(roots, name),
    }
}

/// 在 `path` 建立捷徑。先用 `create_new` 佔住檔名，`save_link` 才寫進這個空檔。
/// `create_new` 失敗時不刪除任何檔案。`save_link` 失敗時刪除剛建立的檔案。
fn place_link(path: &Path, target: &Path) -> io::Result<()> {
    drop(OpenOptions::new().write(true).create_new(true).open(path)?);
    let saved = save(path, target);
    if saved.is_err() {
        // 刪除失敗時仍然回報建立捷徑的錯誤，因為那才是原因。
        let _ = delete_link(path);
    }
    saved
}

/// 寫入捷徑的內容。測試版可以讓它失敗。
fn save(path: &Path, target: &Path) -> io::Result<()> {
    #[cfg(test)]
    if tests::FAIL_SAVE.take() {
        return Err(io::Error::other("測試用的失敗"));
    }
    save_link(path, target)
}

/// 刪除桌面上的捷徑。`path` 一定要是 [`AllowedRoots::desktop_shortcut_path`] 的結果。
///
/// 檢查和刪除使用同一個 handle。資料夾回傳 `Kept(WrongKind)`，雲端檔案以外的重新導向點
/// 和實際位置不同的檔案回傳 `Refused`。
fn delete_link(path: &Path) -> Outcome {
    let f = match OpenOptions::new()
        .access_mode(DELETE.0 | FILE_READ_ATTRIBUTES.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        // 不跟隨重新導向點。BACKUP_SEMANTICS 讓資料夾也能打開，才能分辨出它是資料夾。
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Outcome::Skipped(Why::NotFound),
        Err(e) => return Outcome::Failed(e),
    };
    let handle = HANDLE(f.as_raw_handle());
    let refuse = |rule| {
        Outcome::Refused(Reject {
            rule,
            target: path.display().to_string(),
        })
    };

    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: handle 是開著的；info 是自己的輸出變數，大小一起傳入。
    let queried = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileAttributeTagInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    if let Err(e) = queried {
        return Outcome::Failed(to_io(e));
    }
    let attrs = info.FileAttributes;
    if attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && !is_cloud_tag(info.ReparseTag) {
        return refuse(Rule::ReparsePoint);
    }
    match final_path(handle) {
        Ok(opened) if opened_matches(path, &opened) => {}
        Ok(_) => return refuse(Rule::PathChanged),
        Err(e) => return Outcome::Failed(e),
    }
    if attrs & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
        return Outcome::Kept(Why::WrongKind);
    }
    match mark_delete(handle, attrs) {
        Ok(()) => Outcome::Done, // f 關掉時刪除生效
        Err(e) => Outcome::Failed(e),
    }
}
