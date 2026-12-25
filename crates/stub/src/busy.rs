//! 正在使用檔案的程式（ADR-0018）。寫檔程式和安裝畫面之間傳送名稱和種類。

use serde::{Deserialize, Serialize};

/// 正在使用檔案的程式屬於哪一類（ADR-0018 第 2 節）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BusyKind {
    Window,
    NoWindow,
    Explorer,
    /// 畫面行程沒有權限結束的 App，例如以系統管理員權限執行的程式。
    Protected,
    System,
}

/// 列在畫面上的程式。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusyApp {
    pub name: String,
    pub kind: BusyKind,
}

/// 用頓號串接程式名稱，供錯誤訊息和記錄檔使用。
pub fn joined_names(apps: &[BusyApp]) -> String {
    apps.iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join("、")
}
