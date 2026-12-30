//! 解除安裝畫面的外觀和畫面設定檔（`screen.json`，ADR-0023）。
//!
//! 放在 `payload` 是因為安裝和讀取要使用相同的檢查。

use serde::{Deserialize, Serialize};

use crate::PayloadError;
use crate::background::{Aspect, MAX_ARROW_LEN, MAX_BACKGROUND_LEN};
use crate::manifest::{
    Manifest, arrow_b64, background_b64, background_dark_b64, check_screen, is_false,
    is_standard_aspect,
};

/// 解除安裝畫面的外觀。安裝時寫成解除安裝資料夾裡的 `screen.json`（ADR-0023）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallScreen {
    /// 視窗比例。
    #[serde(default, skip_serializing_if = "is_standard_aspect")]
    pub aspect: Aspect,
    /// 背景圖，PNG 或 JPEG 檔的內容。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "background_b64"
    )]
    pub background: Option<Vec<u8>>,
    /// 深色模式使用的背景圖。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "background_dark_b64"
    )]
    pub background_dark: Option<Vec<u8>>,
    /// 自訂的箭頭，PNG 檔的內容。
    #[serde(default, skip_serializing_if = "Option::is_none", with = "arrow_b64")]
    pub arrow_png: Option<Vec<u8>>,
    /// 不顯示箭頭。
    #[serde(default, skip_serializing_if = "is_false")]
    pub arrow_hidden: bool,
}

/// `screen.json` 的大小上限：兩張背景和一張箭頭的 base64 長度，再加上其他文字。
pub const MAX_SCREEN_LEN: usize =
    MAX_BACKGROUND_LEN.div_ceil(3) * 4 * 2 + MAX_ARROW_LEN.div_ceil(3) * 4 + 4096;

impl UninstallScreen {
    /// 依照清單的設定決定解除安裝畫面的外觀。
    pub fn from_manifest(m: &Manifest) -> Self {
        let (aspect, background, background_dark) = if m.background.is_none() || m.uninstall_plain {
            (Aspect::Standard, None, None)
        } else if m.uninstall_background.is_some() {
            (m.aspect, m.uninstall_background.clone(), None)
        } else {
            (m.aspect, m.background.clone(), m.background_dark.clone())
        };
        UninstallScreen {
            aspect,
            background,
            background_dark,
            arrow_png: m.arrow_png.clone(),
            arrow_hidden: m.arrow_hidden,
        }
    }

    /// 內容是不是全部沒有設定。
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// `screen.json` 的內容。沒有設定的欄位不寫。
    pub fn to_json(&self) -> Result<Vec<u8>, PayloadError> {
        serde_json::to_vec(self).map_err(|e| PayloadError::ManifestInvalid(e.to_string()))
    }

    /// 讀 `screen.json` 的內容：先檢查長度，再解析，最後檢查欄位。
    pub fn from_json(bytes: &[u8]) -> Result<Self, PayloadError> {
        let invalid = |why: String| PayloadError::ManifestInvalid(why);
        if bytes.len() > MAX_SCREEN_LEN {
            return Err(invalid("screen.json 太大".to_string()));
        }
        // serde 會把 JSON 陣列當成依序列出欄位的結構，所以要另外確認最外層是物件。
        if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            return Err(invalid("screen.json 不是 JSON 物件".to_string()));
        }
        let screen: Self = serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))?;
        check_screen(
            screen.aspect,
            screen.background.as_deref(),
            screen.background_dark.as_deref(),
            screen.arrow_png.as_deref(),
            screen.arrow_hidden,
        )?;
        Ok(screen)
    }
}
