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
