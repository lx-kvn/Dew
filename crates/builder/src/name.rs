/// 檢查安裝資料夾名或撞名時的名稱：跟負載清單用同一個檢查（`payload::check_folder_name`）。
pub use payload::check_folder_name;

/// 從程式名稱取安裝資料夾名：只留 ASCII 可見字元和空白，拿掉 Windows 不准的字元，
/// 去掉頭尾空白和結尾的 `.`。取完是空的或是 Windows 保留名就回傳 `None`。
pub fn folder_from_name(name: &str) -> Option<String> {
    let kept: String = name
        .chars()
        .filter(|c| (c.is_ascii_graphic() || *c == ' ') && !r#"\/:*?"<>|"#.contains(*c))
        .collect();
    let folder = kept.trim().trim_end_matches(['.', ' ']).to_string();
    let stem = folder
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    (!folder.is_empty() && !reserved).then_some(folder)
}
