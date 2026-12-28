//! App 可以開啟的檔案類型（ADR-0022）。

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

/// 一項可以開啟的檔案類型。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileType {
    /// 小寫的副檔名，不含開頭的點。
    pub ext: String,
    /// 類型名稱。省略時由安裝檔產生。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// 檔案類型的數量上限。
pub const MAX_FILE_TYPES: usize = 32;
/// 副檔名的長度上限。
pub const MAX_EXT_LEN: usize = 32;
/// 類型名稱的長度上限。
pub const MAX_TYPE_NAME_LEN: usize = 128;

/// 拒絕的副檔名。這些檔案會由系統執行，或會改變系統的設定。
const BLOCKED_EXTS: &[&str] = &[
    "ade",
    "adp",
    "app",
    "appref-ms",
    "application",
    "appx",
    "appxbundle",
    "bat",
    "chm",
    "cmd",
    "com",
    "cpl",
    "desktop",
    "dll",
    "drv",
    "exe",
    "gadget",
    "hlp",
    "hta",
    "inf",
    "ins",
    "isp",
    "jar",
    "js",
    "jse",
    "lnk",
    "mmc",
    "msc",
    "msh",
    "msi",
    "msix",
    "msixbundle",
    "msp",
    "mst",
    "ocx",
    "pif",
    "ps1",
    "ps1xml",
    "ps2",
    "psc1",
    "psd1",
    "psm1",
    "reg",
    "scf",
    "scr",
    "search-ms",
    "settingcontent-ms",
    "sct",
    "shb",
    "shs",
    "sys",
    "theme",
    "themepack",
    "url",
    "vb",
    "vbe",
    "vbs",
    "website",
    "ws",
    "wsc",
    "wsf",
    "wsh",
    "xbap",
];

/// 檔案類型不合格的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileTypeError {
    /// 副檔名是空的。
    EmptyExt,
    /// 副檔名太長。內容是整理過的副檔名。
    ExtTooLong(String),
    /// 副檔名含有不允許的字元，或沒有先整理過。
    BadExt(String),
    /// 副檔名會執行系統程式或改變系統設定，不能當成檔案類型。
    BlockedExt(String),
    /// 副檔名重複了。
    DuplicateExt(String),
    /// 類型名稱不合格。內容是對應的副檔名。
    BadName(String),
    /// 檔案類型的數量超過上限。
    TooMany,
}

impl fmt::Display for FileTypeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyExt => f.write_str("副檔名不能是空的"),
            Self::ExtTooLong(ext) => write!(f, "副檔名「{ext}」太長，最多 {MAX_EXT_LEN} 個字元"),
            Self::BadExt(ext) if ext.is_empty() => f.write_str("副檔名不能是空的"),
            Self::BadExt(ext) => write!(
                f,
                "副檔名「{ext}」不正確，只能使用英文字母、數字、-、_ 和 +"
            ),
            Self::BlockedExt(ext) => write!(f, "副檔名「.{ext}」會影響系統，不能設定為檔案類型"),
            Self::DuplicateExt(ext) => write!(f, "副檔名「.{ext}」重複了"),
            Self::BadName(ext) => write!(
                f,
                "副檔名「.{ext}」的類型名稱不合格，不能只有空白、不能有控制字元，而且最多 {MAX_TYPE_NAME_LEN} 個字元"
            ),
            Self::TooMany => write!(f, "檔案類型最多 {MAX_FILE_TYPES} 項"),
        }
    }
}

impl std::error::Error for FileTypeError {}

/// 把使用者輸入的副檔名整理成小寫、不含開頭點的寫法，並檢查內容。
///
/// 前後空白會去掉，開頭最多去掉一個點。只有 `a`–`z`、`0`–`9`、`-`、`_` 和 `+`
/// 可以使用，長度是 1 到 [`MAX_EXT_LEN`] 個字元。
pub fn normalize_ext(text: &str) -> Result<String, FileTypeError> {
    let trimmed = text.trim();
    let without_dot = trimmed.strip_prefix('.').unwrap_or(trimmed);
    let ext = without_dot.to_ascii_lowercase();
    if ext.is_empty() {
        return Err(FileTypeError::EmptyExt);
    }
    if ext.chars().count() > MAX_EXT_LEN {
        return Err(FileTypeError::ExtTooLong(ext));
    }
    if !ext
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'+'))
    {
        return Err(FileTypeError::BadExt(ext));
    }
    Ok(ext)
}

/// 檢查整份檔案類型清單。
///
/// 每一項的 `ext` 必須已經是 [`normalize_ext`] 的結果。檢查的順序是數量，
/// 再依照清單的順序檢查每一項的副檔名、重複和名稱。
pub fn check_file_types(types: &[FileType]) -> Result<(), FileTypeError> {
    if types.len() > MAX_FILE_TYPES {
        return Err(FileTypeError::TooMany);
    }
    let mut seen = HashSet::with_capacity(types.len());
    for ft in types {
        let ext = ft.ext.as_str();
        if !matches!(normalize_ext(ext), Ok(normalized) if normalized == ext) {
            return Err(FileTypeError::BadExt(ext.to_string()));
        }
        if BLOCKED_EXTS.contains(&ext) {
            return Err(FileTypeError::BlockedExt(ext.to_string()));
        }
        if !seen.insert(ext) {
            return Err(FileTypeError::DuplicateExt(ext.to_string()));
        }
        if let Some(name) = &ft.name
            && (name.trim().is_empty()
                || name.chars().any(char::is_control)
                || name.chars().count() > MAX_TYPE_NAME_LEN)
        {
            return Err(FileTypeError::BadName(ext.to_string()));
        }
    }
    Ok(())
}
