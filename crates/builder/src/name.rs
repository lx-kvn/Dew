use crate::id::normalize_readable_id;

/// 檢查安裝資料夾名或撞名時的名稱：跟負載清單用同一個檢查（`payload::check_folder_name`）。
pub use payload::{NameError, check_folder_name};

/// 從程式名稱取安裝資料夾名：只留 ASCII 可見字元和空白，拿掉 Windows 不准的字元，
/// 去掉頭尾空白和結尾的 `.`。取完不符合 `check_folder_name` 的規則（例如是空的、是 Windows 保留的名稱或太長）就回傳 `None`。
pub fn folder_from_name(name: &str) -> Option<String> {
    let kept: String = name
        .chars()
        .filter(|c| (c.is_ascii_graphic() || *c == ' ') && !r#"\/:*?"<>|"#.contains(*c))
        .collect();
    let folder = kept.trim().trim_end_matches(['.', ' ']).to_string();
    check_folder_name(&folder).is_ok().then_some(folder)
}

/// 從可讀 ID 取安裝資料夾名：整理過的可讀 ID（`normalize_readable_id`）最後一個「.」後面那一段，
/// 再照 [`folder_from_name`] 的規則處理。可讀 ID 不合格，或那一段不符合規則，就回傳 `None`。
pub fn folder_from_id(readable_id: &str) -> Option<String> {
    let id = normalize_readable_id(readable_id).ok()?;
    let (_, last) = id.rsplit_once('.')?;
    folder_from_name(last)
}

/// 預設的安裝資料夾名：先從程式名稱取（[`folder_from_name`]），取不出來改用可讀 ID 的最後一段
/// （[`folder_from_id`]），兩個都取不出來用 `App`。
pub fn default_folder_name(name: &str, readable_id: &str) -> String {
    folder_from_name(name)
        .or_else(|| folder_from_id(readable_id))
        .unwrap_or_else(|| "App".to_string())
}
