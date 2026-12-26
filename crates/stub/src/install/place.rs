//! 檢查和建立自訂的安裝資料夾（任務單 158，ADR-0019 第 5 節）。
//!
//! 所有使用者範圍的安裝資料夾由系統管理員權限的行程建立。實驗 19 確認，從磁碟機根目錄到
//! 安裝資料夾只要有一層可以由一般使用者改名，App 就可以整個被替換，所以每一層都要檢查，
//! 不存在的層在建立時就設定權限。
//!
//! 這個模組不修改既有資料夾的權限。唯一的刪除是 [`create`] 在安裝資料夾建立之前失敗時，
//! 刪除同一次呼叫建立而且仍然是空的上層資料夾。安裝資料夾建立之後的還原由呼叫的人處理。

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
    GetVolumeInformationW, READ_CONTROL,
};
use windows::Win32::System::SystemServices::FILE_PERSISTENT_ACLS;
use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;
use windows::core::HSTRING;

use crate::env::{Env, Scope};
use crate::ops::remove::{Outcome, delete_empty_dir, final_path, to_io};
use crate::roots::opened_matches;
use crate::secure::{self, Level};

/// 檢查之後的結果。
#[derive(Debug, PartialEq, Eq)]
pub struct Place {
    dir: PathBuf,
    /// 還不存在的上層資料夾，由上往下排列，不含 `dir`。目前使用者範圍一定是空的。
    missing: Vec<PathBuf>,
    /// 檢查時 `dir` 是否已經存在。
    existed: bool,
}

/// 不能在指定的位置安裝的原因。
#[derive(Debug)]
pub enum PlaceError {
    /// 不是本機的固定磁碟機。
    NotFixedDrive,
    /// 磁碟機不支援存取權限，例如 exFAT。只用於所有使用者範圍。
    NoPermissions,
    /// 目前使用者範圍的上層資料夾不存在。
    ParentMissing(PathBuf),
    /// 這一層不是資料夾，或是重新導向點，或實際位置和路徑不同。
    NotPlainFolder(PathBuf),
    /// 一般使用者可以修改或替換這一層。
    NotProtected(PathBuf),
    Io(PathBuf, io::Error),
}

impl fmt::Display for PlaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFixedDrive => f.write_str("安裝位置不在本機的固定磁碟機"),
            Self::NoPermissions => f.write_str("安裝位置所在的磁碟機不支援存取權限"),
            Self::ParentMissing(p) => {
                write!(f, "安裝資料夾的上層資料夾不存在：{}", p.display())
            }
            Self::NotPlainFolder(p) => write!(f, "這個位置不是一般的資料夾：{}", p.display()),
            Self::NotProtected(p) => {
                write!(f, "一般使用者可以修改或替換這個資料夾：{}", p.display())
            }
            Self::Io(p, e) => write!(f, "處理安裝資料夾失敗：{}：{e}", p.display()),
        }
    }
}

impl std::error::Error for PlaceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(_, e) => Some(e),
            _ => None,
        }
    }
}

impl Place {
    /// 第一層還不存在的上層資料夾。上層都存在時是 `None`。
    pub(super) fn missing_parent(&self) -> Option<&Path> {
        self.missing.first().map(PathBuf::as_path)
    }
}

/// 只讀取，不建立也不修改任何東西。
///
/// 呼叫的人要先以 `AllowedRoots::for_run` 檢查過 `dir`，並另外確認資料夾是空的。
pub fn check(env: &Env, dir: &Path) -> Result<Place, PlaceError> {
    // 第一項是磁碟機根目錄，最後一項是安裝資料夾。
    let mut levels = levels(dir)?;
    check_drive(env, &levels[0])?;

    let mut first_missing = levels.len();
    for (i, level) in levels.iter().enumerate() {
        let Some(folder) = check_level(env, level)? else {
            // 磁碟機根目錄一定存在，開不到時不能當成「還沒建立」。
            if i == 0 {
                return Err(PlaceError::Io(
                    level.clone(),
                    io::ErrorKind::NotFound.into(),
                ));
            }
            first_missing = i;
            break;
        };
        if env.scope == Scope::AllUsers {
            let position = if i == 0 {
                Level::Root
            } else if i + 1 == levels.len() {
                Level::Target
            } else {
                Level::Parent
            };
            match secure::is_protected(env, &folder, position) {
                Ok(true) => {}
                Ok(false) => return Err(PlaceError::NotProtected(level.clone())),
                Err(e) => return Err(PlaceError::Io(level.clone(), e)),
            }
        }
    }

    let mut missing = levels.split_off(first_missing);
    let existed = missing.is_empty();
    // `missing` 的最後一項是安裝資料夾本身；不是空的時候把它拿掉。
    let dir = match missing.pop() {
        Some(dir) => dir,
        None => levels.pop().ok_or(PlaceError::NotFixedDrive)?,
    };
    if env.scope == Scope::CurrentUser
        && let Some(parent) = missing.first()
    {
        return Err(PlaceError::ParentMissing(parent.clone()));
    }
    Ok(Place {
        dir,
        missing,
        existed,
    })
}

/// 建立不存在的上層資料夾和安裝資料夾。每建立一層上層資料夾就把 `parents` 加 1，
/// 建立安裝資料夾之後把 `created` 設成 `true`。
///
/// 在安裝資料夾建立之前失敗時，由下往上刪除這一次呼叫建立的上層資料夾，每刪除一層就把
/// `parents` 減 1，遇到第一個沒有刪除的就停止，然後傳回原本的錯誤。呼叫的人只能從安裝資料夾
/// 往上推算，只建立一部分時無法對應到正確的資料夾，所以在這裡處理。
/// 安裝資料夾建立之後才失敗時不刪除任何資料夾，由呼叫的人還原。
pub fn create(
    env: &Env,
    place: &Place,
    parents: &mut u32,
    created: &mut bool,
) -> Result<(), PlaceError> {
    // `missing` 的前 `made` 項是這一次呼叫建立的。
    let mut made = 0;
    let levels = (|| {
        for level in &place.missing {
            // 檢查之後才有別的程式建立時也會失敗，不沿用它。
            create_level(env, level).map_err(|e| PlaceError::Io(level.clone(), e))?;
            made += 1;
            *parents += 1;
        }
        match create_level(env, &place.dir) {
            Ok(()) => *created = true,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && place.existed => {}
            Err(e) => return Err(PlaceError::Io(place.dir.clone(), e)),
        }
        Ok(())
    })();
    if let Err(e) = levels {
        remove_made(&place.missing[..made], parents);
        return Err(e);
    }

    // 再檢查一次，避免上層在兩次檢查之間被替換。
    let again = check(env, &place.dir)?;
    if !again.existed {
        return Err(PlaceError::Io(
            place.dir.clone(),
            io::ErrorKind::NotFound.into(),
        ));
    }
    Ok(())
}

/// 由下往上刪除 [`create`] 這一次建立的上層資料夾 `made`（由上往下排列）。只刪除空的資料夾，
/// 每刪除一層就把 `parents` 減 1，遇到第一個沒有刪除的就停止。
fn remove_made(made: &[PathBuf], parents: &mut u32) {
    for dir in made.iter().rev() {
        if !matches!(delete_empty_dir(dir), Outcome::Done) {
            break;
        }
        *parents -= 1;
    }
}

/// 只建立最後一層。已經存在時傳回錯誤。
fn create_level(env: &Env, dir: &Path) -> io::Result<()> {
    match env.scope {
        Scope::AllUsers => secure::create_protected(env, dir),
        Scope::CurrentUser => fs::create_dir(dir),
    }
}

/// 把 `dir` 拆成由磁碟機根目錄往下的每一層。
///
/// 只接受 `X:\` 開頭、至少有一層資料夾，而且沒有 `..` 的路徑。
fn levels(dir: &Path) -> Result<Vec<PathBuf>, PlaceError> {
    let not_plain = || PlaceError::NotPlainFolder(dir.to_path_buf());
    let mut components = dir.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Err(PlaceError::NotFixedDrive);
    };
    let Prefix::Disk(drive) = prefix.kind() else {
        return Err(PlaceError::NotFixedDrive);
    };
    if components.next() != Some(Component::RootDir) {
        return Err(not_plain());
    }
    let mut path = PathBuf::from(format!("{}:\\", char::from(drive)));
    let mut levels = vec![path.clone()];
    for component in components {
        let Component::Normal(name) = component else {
            return Err(not_plain());
        };
        path.push(name);
        levels.push(path.clone());
    }
    if levels.len() < 2 {
        return Err(not_plain());
    }
    Ok(levels)
}

/// 磁碟機必須是本機的固定磁碟機。所有使用者範圍另外要求支援存取權限。
fn check_drive(env: &Env, root: &Path) -> Result<(), PlaceError> {
    let name = HSTRING::from(root.as_os_str());
    // SAFETY: name 以 0 結尾，呼叫期間有效。
    if unsafe { GetDriveTypeW(&name) } != DRIVE_FIXED {
        return Err(PlaceError::NotFixedDrive);
    }
    if env.scope != Scope::AllUsers {
        return Ok(());
    }
    let mut flags = 0u32;
    // SAFETY: name 以 0 結尾；flags 是本地變數。
    unsafe { GetVolumeInformationW(&name, None, None, None, Some(&mut flags), None) }
        .map_err(|e| PlaceError::Io(root.to_path_buf(), to_io(e)))?;
    if flags & FILE_PERSISTENT_ACLS == 0 {
        return Err(PlaceError::NoPermissions);
    }
    Ok(())
}

/// 不存在時是 `None`。存在時必須是一般的資料夾，而且實際位置和 `level` 相同，傳回開啟的資料夾。
/// 所有使用者範圍開啟的資料夾可以讀取權限。
fn check_level(env: &Env, level: &Path) -> Result<Option<File>, PlaceError> {
    // 目前使用者範圍不檢查權限，不多要求 READ_CONTROL，避免原本可以使用的資料夾失敗。
    let access = match env.scope {
        Scope::AllUsers => FILE_READ_ATTRIBUTES.0 | READ_CONTROL.0,
        Scope::CurrentUser => FILE_READ_ATTRIBUTES.0,
    };
    let io_error = |e| PlaceError::Io(level.to_path_buf(), e);
    let opened = OpenOptions::new()
        .access_mode(access)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        // 不跟隨重新導向點；BACKUP_SEMANTICS 才能開資料夾。
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(level);
    let file = match opened {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_error(e)),
    };
    let meta = file.metadata().map_err(io_error)?;
    let plain = meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 && meta.is_dir();
    if !plain
        || !opened_matches(
            level,
            &final_path(HANDLE(file.as_raw_handle())).map_err(io_error)?,
        )
    {
        return Err(PlaceError::NotPlainFolder(level.to_path_buf()));
    }
    Ok(Some(file))
}

#[cfg(test)]
mod tests;
