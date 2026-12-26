//! 日誌（ADR-0002）：安裝時每個有副作用的動作，**先記再做**。
//!
//! 檔案是 `<解除安裝資料夾>\uninstall-journal.jsonl`（ADR-0009）：UTF-8，一行一個 JSON 物件，`\n` 結尾，只往後加。
//! 這個模組只管日誌本身的格式、寫入、讀取，不執行任何動作、不做還原（還原是 005）。
//!
//! 一份日誌可以有好幾段（run）：第一次安裝一段，之後每次升級、重新安裝、降版各接一段（ADR-0013）。
//! 一段用 `run_commit` 結尾是完成；用 `abort` 結尾是已經回滾完，之後讀的時候跳過它。

mod b64;
mod read;
mod write;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use read::{JournalError, Run, read};
pub use write::{JournalWriter, write_abort};

/// 日誌的檔名，放在解除安裝資料夾裡（ADR-0009）。
pub const FILE_NAME: &str = "uninstall-journal.jsonl";
/// 目前的格式版本。讀到比這個新的就拒絕，不猜。
pub const SCHEMA: u64 = 1;
/// 讀取時整份日誌的大小上限。
pub const MAX_JOURNAL_LEN: u64 = 64 << 20;

/// 安裝範圍：目前使用者或整台電腦（ADR-0006、ADR-0015）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunScope {
    #[serde(rename = "user")]
    User,
    #[serde(rename = "machine")]
    Machine,
}

/// 一個 run 的第一行（`run_begin`）帶的資訊。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunBegin {
    pub scope: RunScope,
    pub app_id: String,
    pub app_version: String,
    /// 絕對路徑。
    pub install_dir: PathBuf,
    /// 安裝目錄是不是這次建的。建目錄發生在日誌存在之前（ADR-0007）。
    pub install_dir_created: bool,
    /// Dew 在安裝目錄上面建立了幾層資料夾（ADR-0019 第 5 節）。這裡只記層數，不記路徑，
    /// 路徑一律由允許的根裡的安裝目錄往上推算。0 時不寫入，舊的日誌沒有這個欄位時讀成 0。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub parents_created: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// 登錄表的根。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegRoot {
    #[serde(rename = "HKCU")]
    Hkcu,
    #[serde(rename = "HKLM")]
    Hklm,
}

/// 登錄表的一個值：型別（REG_SZ 之類的數字）和原始資料。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegValue {
    #[serde(rename = "type")]
    pub kind: u32,
    /// JSON 裡寫成 base64。
    #[serde(with = "b64")]
    pub data: Vec<u8>,
}

/// 一個有副作用的動作。還原時倒著做。
///
/// 所有 `path` 都是絕對路徑；`key` 是相對於 `root` 的路徑。
/// 不認得的 `op` 一律是讀取錯誤：略過就等於拆不乾淨。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// 建了一個資料夾（只在原本不存在時記）。
    CreateDir { path: PathBuf },
    /// 寫了一個新檔案。
    CreateFile {
        path: PathBuf,
        size: u64,
        #[serde(with = "crc_hex")]
        crc32: u32,
    },
    /// 建了一個機碼（只在原本不存在時記）。
    RegCreateKey { root: RegRoot, key: String },
    /// 寫了一個值；`prev` 是寫之前的舊值，原本沒有就是 `None`。
    RegSetValue {
        root: RegRoot,
        key: String,
        name: String,
        prev: Option<RegValue>,
    },
    /// 建了一個 .lnk。
    CreateShortcut { path: PathBuf },
    /// 原本就有的檔案：先改名搬到 `backup`，再寫新的（ADR-0013 第 3 點）。
    /// `size`／`crc32` 是新檔的。
    ReplaceFile {
        path: PathBuf,
        backup: PathBuf,
        size: u64,
        #[serde(with = "crc_hex")]
        crc32: u32,
    },
    /// 舊版有、新版沒有的檔案：改名搬到 `backup`（ADR-0013 第 3 點）。
    RemoveFile { path: PathBuf, backup: PathBuf },
    /// 在 PATH 加入一個項目。`created_value` 代表 `Path` 這個值原本不存在。
    AddPathEntry { dir: PathBuf, created_value: bool },
    /// 從 PATH 移除一個由舊版加入的項目。`index` 是它原本的位置，從 0 開始。
    RemovePathEntry { dir: PathBuf, index: u32 },
    /// 在桌面建立捷徑。`name` 是包含 `.lnk` 的檔名，資料夾由 `Env` 決定（ADR-0020）。
    CreateDesktopShortcut { name: String, target: PathBuf },
    /// 從桌面移除由舊版建立的捷徑。`target` 用來在回滾時重新建立。
    RemoveDesktopShortcut { name: String, target: PathBuf },
}

impl Op {
    /// 所有種類在日誌裡的 `op` 名稱，順序與列舉的宣告順序相同。讀日誌時用來判斷一行是不是動作。
    pub const NAMES: [&'static str; 11] = [
        "create_dir",
        "create_file",
        "reg_create_key",
        "reg_set_value",
        "create_shortcut",
        "replace_file",
        "remove_file",
        "add_path_entry",
        "remove_path_entry",
        "create_desktop_shortcut",
        "remove_desktop_shortcut",
    ];

    /// 這一項之後，日誌認為這個檔案路徑上應該是什麼內容。
    ///
    /// - `create_file`、`replace_file`：`Some((path, Some((size, crc32))))`，內容是新寫的檔案。
    /// - `remove_file`：`Some((path, None))`，檔案已經被搬走。
    /// - `create_dir`、`create_shortcut`、`reg_create_key`、`reg_set_value`、`add_path_entry`、
    ///   `remove_path_entry`、`create_desktop_shortcut`、`remove_desktop_shortcut`：`None`。
    ///   捷徑沒有記錄大小和 CRC32，所以不算。
    pub fn file_content(&self) -> Option<(&Path, Option<(u64, u32)>)> {
        match self {
            Op::CreateFile { path, size, crc32 }
            | Op::ReplaceFile {
                path, size, crc32, ..
            } => Some((path.as_path(), Some((*size, *crc32)))),
            Op::RemoveFile { path, .. } => Some((path.as_path(), None)),
            Op::CreateDir { .. }
            | Op::RegCreateKey { .. }
            | Op::RegSetValue { .. }
            | Op::CreateShortcut { .. }
            | Op::AddPathEntry { .. }
            | Op::RemovePathEntry { .. }
            | Op::CreateDesktopShortcut { .. }
            | Op::RemoveDesktopShortcut { .. } => None,
        }
    }

    /// 這一項寫進去的檔案和它的大小、CRC32：`create_file`、`replace_file` 才有，其他都是 `None`。
    pub fn written(&self) -> Option<(&Path, u64, u32)> {
        match self.file_content() {
            Some((path, Some((size, crc32)))) => Some((path, size, crc32)),
            Some((_, None)) | None => None,
        }
    }

    /// 這一項把原本的檔案搬到哪裡：`replace_file`、`remove_file` 回傳 `Some((path, backup))`，其他都是 `None`。
    /// `remove_desktop_shortcut` 沒有備份，所以也是 `None`。
    pub fn moved_aside(&self) -> Option<(&Path, &Path)> {
        match self {
            Op::ReplaceFile { path, backup, .. } | Op::RemoveFile { path, backup } => {
                Some((path.as_path(), backup.as_path()))
            }
            Op::CreateDir { .. }
            | Op::CreateFile { .. }
            | Op::RegCreateKey { .. }
            | Op::RegSetValue { .. }
            | Op::CreateShortcut { .. }
            | Op::AddPathEntry { .. }
            | Op::RemovePathEntry { .. }
            | Op::CreateDesktopShortcut { .. }
            | Op::RemoveDesktopShortcut { .. } => None,
        }
    }

    /// 日誌裡的 `op` 名稱。
    pub fn name(&self) -> &'static str {
        match self {
            Op::CreateDir { .. } => "create_dir",
            Op::CreateFile { .. } => "create_file",
            Op::RegCreateKey { .. } => "reg_create_key",
            Op::RegSetValue { .. } => "reg_set_value",
            Op::CreateShortcut { .. } => "create_shortcut",
            Op::ReplaceFile { .. } => "replace_file",
            Op::RemoveFile { .. } => "remove_file",
            Op::AddPathEntry { .. } => "add_path_entry",
            Op::RemovePathEntry { .. } => "remove_path_entry",
            Op::CreateDesktopShortcut { .. } => "create_desktop_shortcut",
            Op::RemoveDesktopShortcut { .. } => "remove_desktop_shortcut",
        }
    }

    /// 欄位本身合不合規則（路徑要是絕對路徑、機碼要是相對路徑）。寫和讀都檢查。
    pub(crate) fn check(&self) -> Result<(), &'static str> {
        match self {
            Op::CreateDir { path } | Op::CreateFile { path, .. } | Op::CreateShortcut { path } => {
                if !path.is_absolute() {
                    return Err("path 不是絕對路徑");
                }
            }
            Op::ReplaceFile { path, backup, .. } | Op::RemoveFile { path, backup } => {
                if !path.is_absolute() || !backup.is_absolute() {
                    return Err("path 和 backup 都要是絕對路徑");
                }
                if path == backup {
                    return Err("backup 不能跟 path 一樣");
                }
            }
            Op::RegCreateKey { key, .. } | Op::RegSetValue { key, .. } => {
                if key.is_empty() || key.starts_with('\\') || key.contains('\0') {
                    return Err("key 要是不以 \\ 開頭的相對路徑");
                }
            }
            Op::AddPathEntry { dir, .. } | Op::RemovePathEntry { dir, .. } => {
                if !dir.is_absolute() {
                    return Err("dir 不是絕對路徑");
                }
            }
            Op::CreateDesktopShortcut { name, target }
            | Op::RemoveDesktopShortcut { name, target } => {
                if !target.is_absolute() {
                    return Err("target 不是絕對路徑");
                }
                if !desktop_name_ok(name) {
                    return Err("name 不是桌面捷徑的檔名");
                }
            }
        }
        Ok(())
    }
}

/// 最後一段已經完成的安裝（ADR-0013 第 1 點：版本、安裝目錄以它為準）。
pub fn last_committed(runs: &[Run]) -> Option<&Run> {
    runs.iter().rev().find(|r| r.committed)
}

/// 跳過已經回滾完（`abort`）的段，其他照日誌順序。
pub fn live_runs(runs: &[Run]) -> impl Iterator<Item = &Run> {
    runs.iter().filter(|r| !r.aborted)
}

/// 日誌是不是一次裝好的安裝：跳過已經回滾完（`abort`）的段之後至少剩一段，
/// 而且剩下的每一段都已經 `run_commit`（任務單 054）。
pub fn is_finished(runs: &[Run]) -> bool {
    let mut live = live_runs(runs).peekable();
    live.peek().is_some() && live.all(|r| r.committed)
}

/// 目前由本程式加進 PATH 的資料夾（ADR-0017）。依照順序走過沒有回滾的段，`add_path_entry`
/// 記住資料夾，`remove_path_entry` 清除。呼叫的人只傳入已經完成的段。
pub fn owned_path_entry(runs: &[Run]) -> Option<PathBuf> {
    let mut owned = None;
    for op in live_runs(runs).flat_map(|r| &r.ops) {
        match op {
            Op::AddPathEntry { dir, .. } => owned = Some(dir.clone()),
            Op::RemovePathEntry { .. } => owned = None,
            _ => {}
        }
    }
    owned
}

/// 桌面捷徑的檔名是否正確：只有一個元件，副檔名是 `.lnk`。
///
/// 一定要以 `.lnk` 結尾，所以 `.`、`..` 和結尾是空白的名稱不需要另外檢查。
pub(crate) fn desktop_name_ok(name: &str) -> bool {
    const EXT: &[u8] = b".lnk";
    let b = name.as_bytes();
    b.len() > EXT.len()
        && b[b.len() - EXT.len()..].eq_ignore_ascii_case(EXT)
        && !name.chars().any(|c| c < ' ' || r#"\/:*?"<>|"#.contains(c))
        && name.encode_utf16().count() <= 255
}

/// 目前由 Dew 建立的桌面捷徑：最後一個還沒有被移除的 `create_desktop_shortcut`。
/// 依照順序走過沒有回滾的段。呼叫的人只傳入已經完成的段。
pub fn owned_desktop_shortcut(runs: &[Run]) -> Option<(String, PathBuf)> {
    let mut owned = None;
    for op in live_runs(runs).flat_map(|r| &r.ops) {
        match op {
            Op::CreateDesktopShortcut { name, target } => {
                owned = Some((name.clone(), target.clone()));
            }
            Op::RemoveDesktopShortcut { .. } => owned = None,
            _ => {}
        }
    }
    owned
}

impl RunBegin {
    pub(crate) fn check(&self) -> Result<(), &'static str> {
        if !self.install_dir.is_absolute() {
            return Err("install_dir 不是絕對路徑");
        }
        Ok(())
    }
}

mod crc_hex {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &u32, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("{v:08x}"))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
        let s = String::deserialize(d)?;
        if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(D::Error::custom("crc32 要是 8 個十六進位字元"));
        }
        u32::from_str_radix(&s, 16).map_err(D::Error::custom)
    }
}
