//! 結果頁清單中的項目。寫檔程式和安裝畫面之間只傳送項目的種類，文字由畫面決定。

use std::path::Path;

use serde::{Deserialize, Serialize};

/// 結果頁清單中的一個項目。固定的名稱只記錄種類，由畫面依照自己的語言取得文字。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Item {
    /// 檔案或資料夾。內容是顯示用的路徑，在安裝資料夾裡時是相對路徑。
    Path(String),
    /// 安裝資料夾本身。
    InstallDir,
    /// 開始功能表的捷徑。
    StartMenuShortcut,
    /// 桌面捷徑。
    DesktopShortcut,
    /// 登錄表中的項目。
    Registry,
    /// 無法得知是哪一個項目。
    Unknown,
}

impl Item {
    /// 檔案或資料夾在畫面上的項目。
    pub fn from_path(path: &Path, install_dir: &Path) -> Item {
        match path.strip_prefix(install_dir) {
            Ok(rel) if rel.as_os_str().is_empty() => Item::InstallDir,
            Ok(rel) => Item::Path(rel.display().to_string()),
            Err(_) => Item::Path(path.display().to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 路徑項目_安裝資料夾裡是相對路徑() {
        let dir = Path::new(r"C:\t\Foo");
        assert_eq!(
            Item::from_path(&dir.join("data").join("a.bin"), dir),
            Item::Path(r"data\a.bin".to_string())
        );
        assert_eq!(Item::from_path(dir, dir), Item::InstallDir);
        assert_eq!(
            Item::from_path(Path::new(r"D:\elsewhere\x"), dir),
            Item::Path(r"D:\elsewhere\x".to_string())
        );
    }
}
