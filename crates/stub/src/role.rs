//! 身分判斷：同一支 stub 開起來是「安裝」還是「解除安裝」（ADR-0001、ADR-0009）。
//! 只看自己的樣子，不看命令列參數，也不讀日誌內容。

use std::fmt;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::journal;

/// 這支程式這次要做什麼。
#[derive(Debug, PartialEq, Eq)]
pub enum Role {
    Install,
    /// 日誌的絕對路徑
    Uninstall {
        journal: PathBuf,
    },
}

#[derive(Debug)]
pub enum RoleError {
    /// 負載讀不懂（壞掉、格式版本不認得等），不能當成「沒有負載」。
    Payload(payload::PayloadError),
    /// 沒有負載，旁邊也沒有（合格的）日誌。
    Unknown,
    /// 取得自己的路徑失敗，或路徑沒有上層資料夾。
    NoParent,
}

impl fmt::Display for RoleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Payload(e) => write!(f, "讀不懂程式裡的安裝內容：{e}"),
            Self::Unknown => write!(f, "這支程式沒有安裝內容，旁邊也找不到解除安裝日誌"),
            Self::NoParent => write!(f, "找不到程式所在的資料夾"),
        }
    }
}

impl std::error::Error for RoleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Payload(e) => Some(e),
            _ => None,
        }
    }
}

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// 是不是一般檔案：不是資料夾、不是符號連結、不是重新導向點。
fn is_plain_file(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            m.is_file()
                && !m.file_type().is_symlink()
                && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
        }
        Err(_) => false,
    }
}

/// 判斷身分。`exe` 通常是 `std::env::current_exe()`；測試傳自己做的檔案。
pub fn detect(exe: &Path) -> Result<Role, RoleError> {
    match payload::open(exe) {
        Ok(Some(_)) => return Ok(Role::Install),
        Ok(None) => {}
        Err(e) => return Err(RoleError::Payload(e)),
    }
    let abs = std::path::absolute(exe).map_err(|_| RoleError::NoParent)?;
    let dir = abs.parent().ok_or(RoleError::NoParent)?;
    let journal = dir.join(journal::FILE_NAME);
    if is_plain_file(&journal) {
        Ok(Role::Uninstall { journal })
    } else {
        Err(RoleError::Unknown)
    }
}

#[cfg(test)]
mod tests;
