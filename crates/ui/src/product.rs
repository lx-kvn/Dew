//! 名稱集中放一處。所有會出現在使用者電腦上的名字都從這裡拿，不要到處寫死。

/// 本專案的名稱。資料夾、標記檔位置都用它。
pub const PRODUCT_NAME: &str = "Dew";

/// 升級時備份暫存資料夾的開頭（ADR-0013 第 3 點）：`<安裝目錄>\.dew-<run>\`。
/// 就是 `.` + 小寫的 [`PRODUCT_NAME`] + `-`（常數沒辦法在編譯時轉小寫，測試確認兩個一致）。
pub const BACKUP_PREFIX: &str = ".dew-";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 備份資料夾的開頭跟產品名稱一致() {
        assert_eq!(
            BACKUP_PREFIX,
            format!(".{}-", PRODUCT_NAME.to_ascii_lowercase())
        );
    }
}
