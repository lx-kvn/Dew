//! 未完成標記（ADR-0007）：安裝一開始、動任何東西之前先寫，整個安裝成功後最後一步才刪。
//! 位置 `<data_dir>\<App ID>\pending.json`，也就是解除安裝資料夾裡（ADR-0016）。標記本身不記進日誌，它是用來找日誌的。

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows::core::PCWSTR;

use crate::env::Env;
use crate::journal::RunScope;
use crate::roots;

/// 目前的標記格式版本。
pub const SCHEMA: u32 = 1;
/// 標記檔在解除安裝資料夾裡的檔名（ADR-0016 第 3 點）。
pub const FILE_NAME: &str = "pending.json";
/// 標記大小上限，擋掉亂塞的檔案。
const MAX_LEN: u64 = 1 << 20;

/// 標記的內容。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub schema: u32,
    /// 這次安裝的 run 識別碼。標記是在日誌開始之前寫的，所以一開始是 `None`，
    /// 日誌開始後會補上。`None` 代表「日誌裡的 run 就是這次的」。
    pub run: Option<String>,
    pub scope: RunScope,
    /// 絕對路徑。
    pub install_dir: PathBuf,
    /// 日誌檔的絕對路徑。
    pub journal: PathBuf,
}

/// 標記讀不懂。不要猜上次裝到哪，呼叫的人要回報給使用者，不刪標記。
#[derive(Debug)]
pub enum PendingError {
    Io(io::Error),
    Corrupt(String),
}

impl fmt::Display for PendingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "讀未完成標記失敗：{e}"),
            Self::Corrupt(why) => write!(f, "未完成標記壞掉了：{why}"),
        }
    }
}

impl std::error::Error for PendingError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Corrupt(_) => None,
        }
    }
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.to_string())
}

/// 標記檔的位置。App ID 只能是英數字，不能帶路徑。
pub fn marker_path(env: &Env, app_id: &str) -> io::Result<PathBuf> {
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(invalid("App ID 只能是英數字"));
    }
    Ok(roots::uninstall_dir(env, app_id).join(FILE_NAME))
}

/// 寫標記：先寫同資料夾的暫存檔並 flush，再用 `MoveFileExW` 換上去（寫穿）。
/// 已經有標記就整個換掉。
pub fn write(env: &Env, app_id: &str, marker: &Marker) -> io::Result<()> {
    let path = marker_path(env, app_id)?;
    let dir = path.parent().ok_or_else(|| invalid("標記路徑沒有上層"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{FILE_NAME}.tmp"));
    let json = serde_json::to_vec_pretty(marker).map_err(io::Error::other)?;
    {
        let mut f = File::create(&tmp)?;
        f.write_all(&json)?;
        f.sync_all()?;
    }
    let from: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: 兩個字串都以 0 結尾，呼叫期間一直有效。
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(io::Error::from)
}

/// 讀標記。沒有標記回傳 `Ok(None)`；有但讀不懂回傳 `Err`。
pub fn read(env: &Env, app_id: &str) -> Result<Option<Marker>, PendingError> {
    let path = marker_path(env, app_id).map_err(PendingError::Io)?;
    let len = match fs::metadata(&path) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(PendingError::Io(e)),
    };
    if len > MAX_LEN {
        return Err(PendingError::Corrupt(format!("檔案太大（{len} bytes）")));
    }
    // 檢查大小之後到讀取之間，檔案可能被加長：最多讀上限多一個 byte，超過就視為壞掉。
    let mut bytes = Vec::new();
    File::open(&path)
        .and_then(|f| f.take(MAX_LEN + 1).read_to_end(&mut bytes))
        .map_err(PendingError::Io)?;
    if bytes.len() as u64 > MAX_LEN {
        return Err(PendingError::Corrupt(format!(
            "檔案太大（超過 {MAX_LEN} bytes）"
        )));
    }
    let marker: Marker =
        serde_json::from_slice(&bytes).map_err(|e| PendingError::Corrupt(e.to_string()))?;
    if marker.schema != SCHEMA {
        return Err(PendingError::Corrupt(format!(
            "格式版本 {} 不認得",
            marker.schema
        )));
    }
    if !marker.install_dir.is_absolute() || !marker.journal.is_absolute() {
        return Err(PendingError::Corrupt("路徑不是絕對路徑".into()));
    }
    Ok(Some(marker))
}

/// 刪標記。本來就沒有也算成功。
pub fn remove(env: &Env, app_id: &str) -> io::Result<()> {
    let path = marker_path(env, app_id)?;
    remove_file_if_present(&path)
}

/// 刪除 `uninstall_dir` 直接底下的標記檔。檔案不存在時回傳 `Ok(())`。
pub fn remove_in(uninstall_dir: &Path) -> io::Result<()> {
    remove_file_if_present(&uninstall_dir.join(FILE_NAME))
}

fn remove_file_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// 標記檔存在嗎（給測試和日誌用）。
pub fn exists(env: &Env, app_id: &str) -> bool {
    marker_path(env, app_id).is_ok_and(|p| p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::testing::TestEnv;

    const APP: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn 標記_放在解除安裝資料夾裡() {
        let t = TestEnv::new();
        assert_eq!(
            marker_path(&t.env, APP).unwrap(),
            roots::uninstall_dir(&t.env, APP).join("pending.json")
        );
    }

    #[test]
    fn remove_in_檔案不在也算成功() {
        let t = TestEnv::new();
        let dir = t.root.join("empty");
        fs::create_dir_all(&dir).unwrap();
        assert!(remove_in(&dir).is_ok());
    }
}
