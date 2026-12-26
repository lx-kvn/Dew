//! 名稱集中放一處。所有會出現在使用者電腦上的名字都從這裡拿，不要到處寫死。

/// 本專案的名稱。管道名稱、視窗類別名稱、訊息框標題和測試資料夾名稱都用它。
pub const PRODUCT_NAME: &str = "Dew";

/// 本程式自己的資料夾名稱（ADR-0016）。不帶產品名稱，避免使用者以為多裝了一個程式。
pub const DATA_DIR_NAME: &str = "Installer Cache";

/// 解除安裝程式在 `%TEMP%` 底下的資料夾名稱開頭（ADR-0016 第 6 點），後面接 32 個小寫十六進位字元。
pub const UNINSTALL_COPY_PREFIX: &str = "Uninstall-";

/// 整台電腦範圍的解除安裝程式把自己改名搬走時使用的資料夾，在 `data_dir` 底下（任務單 097）。
/// 名稱含有底線，App ID 只有英數字，所以不會與某個程式的解除安裝資料夾同名。
pub const TRASH_DIR_NAME: &str = "_trash";

/// 無訊息模式的記錄檔所在的資料夾，在 `data_dir` 底下（ADR-0019 第 9 節）。
/// 名稱含有底線的理由和 [`TRASH_DIR_NAME`] 相同。
pub const LOGS_DIR_NAME: &str = "_logs";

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
