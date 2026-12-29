//! 安裝畫面的背景和視窗比例（ADR-0023）。

use serde::{Deserialize, Serialize};

/// 安裝畫面的視窗比例（ADR-0023）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Aspect {
    #[default]
    #[serde(rename = "10:7")]
    Standard,
    #[serde(rename = "16:9")]
    Wide,
    #[serde(rename = "4:3")]
    Classic,
    #[serde(rename = "1:1")]
    Square,
    /// 直式。圖示上下排列。
    #[serde(rename = "3:4")]
    Portrait,
}

impl Aspect {
    pub const ALL: [Aspect; 5] = [
        Aspect::Standard,
        Aspect::Wide,
        Aspect::Classic,
        Aspect::Square,
        Aspect::Portrait,
    ];

    /// 視窗大小（DIP）。
    pub fn size(self) -> (u32, u32) {
        match self {
            Aspect::Standard => (600, 420),
            Aspect::Wide => (720, 405),
            Aspect::Classic => (600, 450),
            Aspect::Square => (540, 540),
            Aspect::Portrait => (480, 640),
        }
    }
}
