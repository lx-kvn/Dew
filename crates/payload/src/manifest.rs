//! 清單（Manifest）：負載裡不壓縮的 UTF-8 JSON，記程式資訊和每個檔案。
//!
//! 不認得的欄位忽略（之後加欄位不用升版本）；缺必要欄位就是錯誤。

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::PayloadError;
use crate::background::{
    Aspect, MAX_ARROW_LEN, MAX_ARROW_SIDE, MAX_BACKGROUND_LEN, MAX_BACKGROUND_SIDE,
};
use crate::file_type::{FileType, check_file_types};
use crate::image::{ImageFormat, image_info};

/// 單一路徑元件的長度上限（UTF-16 字元數，跟 Windows 一樣算法）。
pub const MAX_COMPONENT_LEN: usize = 255;
/// 整個相對路徑的長度上限（UTF-16 字元數）。
pub const MAX_PATH_LEN: usize = 400;
/// 程式圖示 PNG 的大小上限（解開 base64 之後）。
pub const MAX_ICON_LEN: usize = 1 << 20;
/// PNG 檔開頭一定是這 8 bytes。
pub const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// 安裝範圍：裝給目前使用者或整台電腦（ADR-0006、ADR-0015）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstallScope {
    #[default]
    #[serde(rename = "user")]
    User,
    #[serde(rename = "machine")]
    Machine,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// 同一個程式所有版本共用的識別碼，32 個小寫十六進位字元。
    pub app_id: String,
    /// 顯示名稱，任何語言。
    pub app_name: String,
    pub app_version: String,
    /// 發行者，可以是空字串或省略。
    #[serde(default)]
    pub publisher: String,
    /// 安裝資料夾名，只能 ASCII，規則同路徑元件。
    pub folder_name: String,
    /// 撞名時改用的安裝資料夾名，可以省略。沒填時安裝檔用「`<folder_name> 2`」。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict_folder_name: Option<String>,
    /// 主程式的相對路徑，必須出現在 `files` 裡。
    pub main_exe: String,
    /// 要加進 PATH 的執行檔的相對路徑，必須出現在 `files` 裡。省略時不加進 PATH（ADR-0017）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_exe: Option<String>,
    /// 安裝時要不要建立桌面捷徑。省略時不建立（ADR-0020）。
    #[serde(default, skip_serializing_if = "is_false")]
    pub desktop_shortcut: bool,
    /// App 可以開啟的檔案類型。省略時是空的清單（ADR-0022）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_types: Vec<FileType>,
    /// 依資料區的順序排列。
    pub files: Vec<FileEntry>,
    /// 程式圖示：一張 PNG 檔的內容，JSON 裡用 base64 寫。可以省略，省略時畫面用一般的程式圖示
    /// （2026-12-13，任務單 018）。舊的安裝檔沒有這個欄位，照樣讀得懂。
    #[serde(default, skip_serializing_if = "Option::is_none", with = "icon_b64")]
    pub icon_png: Option<Vec<u8>>,
    /// 安裝畫面的視窗比例。省略時是 10:7（ADR-0023）。
    #[serde(default, skip_serializing_if = "is_standard_aspect")]
    pub aspect: Aspect,
    /// 安裝畫面的背景圖，PNG 或 JPEG 檔的內容。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "background_b64"
    )]
    pub background: Option<Vec<u8>>,
    /// 深色模式使用的背景圖。省略時兩種模式共用 `background`。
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
    /// 解除安裝畫面另外使用的背景圖。省略時和安裝畫面相同（ADR-0023）。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "uninstall_background_b64"
    )]
    pub uninstall_background: Option<Vec<u8>>,
    /// 解除安裝畫面不使用背景圖。
    #[serde(default, skip_serializing_if = "is_false")]
    pub uninstall_plain: bool,
    /// 預設的安裝範圍。省略時是目前使用者，舊的安裝檔沒有這個欄位（ADR-0015）。
    #[serde(default, skip_serializing_if = "is_user")]
    pub scope_default: InstallScope,
    /// 是否鎖定範圍。鎖定時安裝的人不能切換。省略時是不鎖定（ADR-0015）。
    #[serde(default, skip_serializing_if = "is_false")]
    pub scope_locked: bool,
}

fn is_user(s: &InstallScope) -> bool {
    *s == InstallScope::User
}

pub(crate) fn is_false(b: &bool) -> bool {
    !*b
}

pub(crate) fn is_standard_aspect(a: &Aspect) -> bool {
    *a == Aspect::Standard
}

fn b64_serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(bytes) => s.serialize_str(&b64::encode(bytes)),
        // 有 skip_serializing_if，不會走到這裡。
        None => s.serialize_none(),
    }
}

fn b64_deserialize<'de, D: Deserializer<'de>>(
    d: D,
    max: usize,
    field: &str,
) -> Result<Option<Vec<u8>>, D::Error> {
    use serde::de::Error;

    let s = String::deserialize(d)?;
    if s.len() > max.div_ceil(3) * 4 {
        return Err(D::Error::custom(format!("{field} 太大")));
    }
    b64::decode(&s)
        .map(Some)
        .ok_or_else(|| D::Error::custom(format!("{field} 不是合法的 base64")))
}

/// `icon_png` 的 base64。有寫就一定要是字串（`null` 也算壞資料），長度先擋再解，不白配記憶體。
mod icon_b64 {
    use serde::{Deserializer, Serializer};

    use super::{MAX_ICON_LEN, b64_deserialize, b64_serialize};

    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        b64_serialize(v, s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        b64_deserialize(d, MAX_ICON_LEN, "icon_png")
    }
}

/// `background` 的 base64。規則跟圖示相同。
pub(crate) mod background_b64 {
    use serde::{Deserializer, Serializer};

    use super::{MAX_BACKGROUND_LEN, b64_deserialize, b64_serialize};

    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        b64_serialize(v, s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        b64_deserialize(d, MAX_BACKGROUND_LEN, "background")
    }
}

/// `background_dark` 的 base64。規則跟圖示相同。
pub(crate) mod background_dark_b64 {
    use serde::{Deserializer, Serializer};

    use super::{MAX_BACKGROUND_LEN, b64_deserialize, b64_serialize};

    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        b64_serialize(v, s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        b64_deserialize(d, MAX_BACKGROUND_LEN, "background_dark")
    }
}

/// `uninstall_background` 的 base64。規則跟圖示相同。
mod uninstall_background_b64 {
    use serde::{Deserializer, Serializer};

    use super::{MAX_BACKGROUND_LEN, b64_deserialize, b64_serialize};

    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        b64_serialize(v, s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        b64_deserialize(d, MAX_BACKGROUND_LEN, "uninstall_background")
    }
}

/// `arrow_png` 的 base64。規則跟圖示相同。
pub(crate) mod arrow_b64 {
    use serde::{Deserializer, Serializer};

    use super::{MAX_ARROW_LEN, b64_deserialize, b64_serialize};

    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        b64_serialize(v, s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        b64_deserialize(d, MAX_ARROW_LEN, "arrow_png")
    }
}

/// 標準 base64（有 `=` 補齊）。跟 `stub` 的 `journal/b64.rs` 同一套規則；只有圖示用得到，不另外加套件。
pub(crate) mod b64 {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(data: &[u8]) -> String {
        let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
        for chunk in data.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(ALPHABET[(n >> (18 - 6 * i) & 0x3F) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    /// 以位元組為索引的對照表。不是標準字元的位元組是 `INVALID`。
    const INVALID: u8 = 0xFF;
    const DECODE: [u8; 256] = {
        let mut table = [INVALID; 256];
        let mut i = 0;
        while i < ALPHABET.len() {
            table[ALPHABET[i] as usize] = i as u8;
            i += 1;
        }
        table
    };

    /// 嚴格解碼：長度要是 4 的倍數、只能有標準字元、`=` 只能在最後、多出來的位元要是 0。
    pub fn decode(s: &str) -> Option<Vec<u8>> {
        let s = s.as_bytes();
        if !s.len().is_multiple_of(4) {
            return None;
        }
        let value = |c: u8| {
            let v = DECODE[c as usize];
            (v != INVALID).then_some(u32::from(v))
        };
        let mut out = Vec::with_capacity(s.len() / 4 * 3);
        for (ci, chunk) in s.chunks(4).enumerate() {
            let last = ci == s.len() / 4 - 1;
            let pad = chunk.iter().rev().take_while(|&&c| c == b'=').count();
            if pad > 2 || (pad > 0 && !last) {
                return None;
            }
            let mut n = 0u32;
            for &c in &chunk[..4 - pad] {
                n = (n << 6) | value(c)?;
            }
            n <<= 6 * pad as u32;
            let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
            let keep = 3 - pad;
            // 補齊時被丟掉的位元一定要是 0，不然同一份資料會有兩種寫法
            if bytes[keep..].iter().any(|&b| b != 0) {
                return None;
            }
            out.extend_from_slice(&bytes[..keep]);
        }
        Some(out)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// 相對安裝目錄的路徑，用 `/` 分隔。
    pub path: String,
    pub size: u64,
    /// JSON 裡寫成 8 個十六進位字元。
    #[serde(with = "crc_hex")]
    pub crc32: u32,
}

mod crc_hex {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &u32, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("{v:08x}"))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
        let s = String::deserialize(d)?;
        if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(D::Error::custom("crc32 要是 8 個十六進位字元"));
        }
        u32::from_str_radix(&s, 16).map_err(D::Error::custom)
    }
}

impl Manifest {
    /// 撞名時要用的安裝資料夾名：有填就用，沒填就是「`<folder_name> 2`」。
    pub fn conflict_folder_name_or_default(&self) -> String {
        self.conflict_folder_name
            .clone()
            .unwrap_or_else(|| format!("{} 2", self.folder_name))
    }

    /// 所有檔案大小的總和；溢位回傳 `None`。
    pub fn total_size(&self) -> Option<u64> {
        self.files
            .iter()
            .try_fold(0u64, |sum, f| sum.checked_add(f.size))
    }

    /// 檢查所有欄位。讀的時候和寫的時候都會呼叫。
    pub fn validate(&self) -> Result<(), PayloadError> {
        let invalid = |why: &str| Err(PayloadError::ManifestInvalid(why.to_string()));

        if self.app_id.len() != 32
            || !self
                .app_id
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return invalid("app_id 要是 32 個小寫十六進位字元");
        }
        check_text(&self.app_name, "app_name", 256, false)?;
        check_text(&self.app_version, "app_version", 64, false)?;
        check_text(&self.publisher, "publisher", 256, true)?;

        check_folder_name(&self.folder_name)
            .map_err(|r| bad_path(&self.folder_name, r.reason()))?;
        if let Some(name) = &self.conflict_folder_name {
            check_folder_name(name).map_err(|r| bad_path(name, r.reason()))?;
            if name.eq_ignore_ascii_case(&self.folder_name) {
                return invalid("conflict_folder_name 不能跟 folder_name 一樣（不分大小寫）");
            }
        }

        let mut files = HashSet::new();
        let mut dirs = HashSet::new();
        for f in &self.files {
            check_path(&f.path)?;
            let lower = f.path.to_lowercase();
            if !files.insert(lower.clone()) {
                return Err(bad_path(&f.path, "跟另一個檔案重複（不分大小寫）"));
            }
            let mut end = 0;
            while let Some(i) = lower[end..].find('/') {
                end += i;
                dirs.insert(lower[..end].to_string());
                end += 1;
            }
        }
        if let Some(f) = self
            .files
            .iter()
            .find(|f| dirs.contains(&f.path.to_lowercase()))
        {
            return Err(bad_path(&f.path, "同時是檔案又是別的檔案的資料夾"));
        }

        if !self.files.iter().any(|f| f.path == self.main_exe) {
            return invalid("main_exe 不在 files 裡");
        }
        if !self.main_exe.to_ascii_lowercase().ends_with(".exe") {
            return invalid("main_exe 要是 .exe");
        }
        if let Some(path_exe) = &self.path_exe {
            if !self.files.iter().any(|f| &f.path == path_exe) {
                return invalid("path_exe 不在 files 裡");
            }
            if !path_exe.to_ascii_lowercase().ends_with(".exe") {
                return invalid("path_exe 要是 .exe");
            }
            let dir = path_exe.rsplit_once('/').map_or("", |(dir, _)| dir);
            let folders = [Some(dir), Some(self.folder_name.as_str())]
                .into_iter()
                .chain([self.conflict_folder_name.as_deref()])
                .flatten();
            for folder in folders {
                if !path_dir_is_safe(folder) {
                    return invalid("path_exe 所在的資料夾名稱不能含有 ; % \"");
                }
            }
        }
        if let Err(e) = check_file_types(&self.file_types) {
            return invalid(&format!("file_types {e}"));
        }
        if self.total_size().is_none() {
            return invalid("檔案總大小溢位");
        }
        if let Some(icon) = &self.icon_png {
            if icon.len() > MAX_ICON_LEN {
                return invalid("icon_png 太大（上限 1 MB）");
            }
            if !icon.starts_with(&PNG_SIGNATURE) {
                return invalid("icon_png 不是 PNG");
            }
        }
        if self.uninstall_background.is_some() && self.background.is_none() {
            return invalid("uninstall_background 沒有 background");
        }
        if self.uninstall_plain && self.background.is_none() {
            return invalid("uninstall_plain 沒有 background");
        }
        if self.uninstall_background.is_some() && self.uninstall_plain {
            return invalid("uninstall_background 和 uninstall_plain 不能同時設定");
        }
        check_screen(
            self.aspect,
            self.background.as_deref(),
            self.background_dark.as_deref(),
            self.arrow_png.as_deref(),
            self.arrow_hidden,
        )?;
        if let Some(background) = &self.uninstall_background {
            check_photo(
                background,
                "uninstall_background",
                MAX_BACKGROUND_LEN,
                MAX_BACKGROUND_SIDE,
            )?;
        }
        Ok(())
    }
}

/// 檢查畫面外觀的五個欄位。清單和畫面設定檔（`screen.json`）使用同一份規則。
pub(crate) fn check_screen(
    aspect: Aspect,
    background: Option<&[u8]>,
    background_dark: Option<&[u8]>,
    arrow_png: Option<&[u8]>,
    arrow_hidden: bool,
) -> Result<(), PayloadError> {
    let invalid = |why: &str| Err(PayloadError::ManifestInvalid(why.to_string()));

    if background_dark.is_some() && background.is_none() {
        return invalid("background_dark 沒有 background");
    }
    if aspect != Aspect::Standard && background.is_none() {
        return invalid("沒有 background 時 aspect 要是 10:7");
    }
    if arrow_png.is_some() && arrow_hidden {
        return invalid("arrow_png 和 arrow_hidden 不能同時設定");
    }
    if let Some(background) = background {
        check_photo(
            background,
            "background",
            MAX_BACKGROUND_LEN,
            MAX_BACKGROUND_SIDE,
        )?;
    }
    if let Some(background) = background_dark {
        check_photo(
            background,
            "background_dark",
            MAX_BACKGROUND_LEN,
            MAX_BACKGROUND_SIDE,
        )?;
    }
    if let Some(arrow) = arrow_png {
        if arrow.len() > MAX_ARROW_LEN {
            return invalid("arrow_png 太大（上限 256 KB）");
        }
        let Some((format, width, height)) = image_info(arrow) else {
            return invalid("arrow_png 不是 PNG");
        };
        if format != ImageFormat::Png {
            return invalid("arrow_png 不是 PNG");
        }
        if width > MAX_ARROW_SIDE || height > MAX_ARROW_SIDE {
            return invalid("arrow_png 寬高不能超過 512");
        }
    }
    Ok(())
}

fn check_photo(
    bytes: &[u8],
    field: &str,
    max_len: usize,
    max_side: u32,
) -> Result<(), PayloadError> {
    if bytes.len() > max_len {
        return Err(PayloadError::ManifestInvalid(format!("{field} 太大")));
    }
    let Some((_, width, height)) = image_info(bytes) else {
        return Err(PayloadError::ManifestInvalid(format!(
            "{field} 不是 PNG 或 JPEG"
        )));
    };
    if width > max_side || height > max_side {
        return Err(PayloadError::ManifestInvalid(format!(
            "{field} 寬高不能超過 {max_side}"
        )));
    }
    Ok(())
}

fn bad_path(path: &str, reason: &'static str) -> PayloadError {
    PayloadError::BadPath {
        path: path.to_string(),
        reason,
    }
}

/// 會顯示在畫面上的文字：長度上限、不能有控制字元。
fn check_text(s: &str, field: &str, max: usize, may_be_empty: bool) -> Result<(), PayloadError> {
    let why = if !may_be_empty && s.trim().is_empty() {
        "不能是空的"
    } else if s.chars().count() > max {
        "太長"
    } else if s.chars().any(char::is_control) {
        "不能有控制字元"
    } else {
        return Ok(());
    };
    Err(PayloadError::ManifestInvalid(format!("{field} {why}")))
}

/// 資料夾路徑含有這些字元時，無法安全地加進 PATH（ADR-0017）。
pub fn path_dir_is_safe(dir: &str) -> bool {
    !dir.contains([';', '%', '"'])
}

/// 安裝資料夾名稱或路徑元件不合格的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    /// 空字串。
    Empty,
    /// 是 `.` 或 `..`。
    DotOrDotDot,
    /// 安裝資料夾名稱含 ASCII 以外的字元。只有 `check_folder_name` 會回傳這個。
    NonAscii,
    /// 含 U+0000～U+001F 的控制字元。
    Control,
    /// 含 `\ / : * ? " < > |` 之一。
    BadChar,
    /// 以空白或 `.` 結尾。
    Trailing,
    /// UTF-16 長度超過 `MAX_COMPONENT_LEN`。
    TooLong,
    /// 是 Windows 保留的名稱。
    Reserved,
}

impl NameError {
    /// 原因的說明文字。
    pub fn reason(self) -> &'static str {
        match self {
            Self::Empty => "有空的路徑元件",
            Self::DotOrDotDot => "不能是 . 或 ..",
            Self::NonAscii => "安裝資料夾名只能用 ASCII",
            Self::Control => "含控制字元",
            Self::BadChar => r#"含不允許的字元 \ / : * ? " < > |"#,
            Self::Trailing => "不能以空白或 . 結尾",
            Self::TooLong => "路徑元件太長",
            Self::Reserved => "是 Windows 保留的名稱",
        }
    }
}

impl std::fmt::Display for NameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason())
    }
}

impl std::error::Error for NameError {}

/// 檢查一個 `/` 分隔的相對路徑。
pub(crate) fn check_path(path: &str) -> Result<(), PayloadError> {
    if path.encode_utf16().count() > MAX_PATH_LEN {
        return Err(bad_path(path, "路徑太長"));
    }
    for c in path.split('/') {
        check_component(c).map_err(|r| bad_path(path, r.reason()))?;
    }
    Ok(())
}

/// 安裝資料夾名（`folder_name`、`conflict_folder_name`）的規則：只能用 ASCII，再加上一般路徑元件的規則。
/// 打包工具也用這個檢查，兩邊才不會不一樣。
pub fn check_folder_name(name: &str) -> Result<(), NameError> {
    if !name.is_ascii() {
        return Err(NameError::NonAscii);
    }
    check_component(name)
}

/// 檢查單一路徑元件（資料夾名或檔名）。
pub(crate) fn check_component(c: &str) -> Result<(), NameError> {
    if c.is_empty() {
        return Err(NameError::Empty);
    }
    if c == "." || c == ".." {
        return Err(NameError::DotOrDotDot);
    }
    if c.chars().any(|ch| (ch as u32) < 0x20) {
        return Err(NameError::Control);
    }
    if c.chars().any(|ch| r#"\/:*?"<>|"#.contains(ch)) {
        return Err(NameError::BadChar);
    }
    if c.ends_with(' ') || c.ends_with('.') {
        return Err(NameError::Trailing);
    }
    if c.encode_utf16().count() > MAX_COMPONENT_LEN {
        return Err(NameError::TooLong);
    }
    if is_reserved_name(c) {
        return Err(NameError::Reserved);
    }
    Ok(())
}

/// CON、PRN、AUX、NUL、COM0～9、LPT0～9（不分大小寫、不管副檔名）。
/// Windows 也把 CONIN$、CONOUT$ 和上標數字的 COM¹ 之類當保留名稱，一起擋。
/// 安裝檔的捷徑名稱和打包核心取安裝資料夾名稱時也用這個判斷。
pub fn is_reserved_name(c: &str) -> bool {
    let stem = c.split('.').next().unwrap_or("").trim_end_matches(' ');
    let stem = stem.to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let (Some(prefix), Some(rest)) = (stem.get(..3), stem.get(3..)) else {
        return false;
    };
    let mut rest = rest.chars();
    matches!(prefix, "COM" | "LPT")
        && matches!(rest.next(), Some('0'..='9' | '¹' | '²' | '³'))
        && rest.next().is_none()
}
