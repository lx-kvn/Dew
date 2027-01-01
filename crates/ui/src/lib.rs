//! 安裝檔和打包工具共用的畫法（ADR-0010）：顏色、字型、語言、圖示、影子、彈簧動畫，
//! 還有讀系統深色模式、動畫設定這類只讀不寫的小工具。
//!
//! 這裡不放任何會動到檔案、登錄表的東西（登錄表只讀不寫），
//! 所以兩邊都能放心用。

pub mod clipboard;
pub mod color;
pub mod geom;
pub mod i18n;
pub mod image;
pub mod product;
pub mod shadow;
pub mod shape;
pub mod spring;
pub mod system;
pub mod text;
