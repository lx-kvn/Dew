//! 可讀 ID 和 App ID（任務單 032、ADR-0011）。
//!
//! 打包設定檔裡存開發者看得懂的可讀 ID（例如 `com.lai.haze`），負載裡的 App ID 從它算出來：
//! `SHA-256("dew-app-id-v1:" + 可讀 ID)` 取前 16 個位元組，寫成 32 個小寫十六進位字元。
//! **算法發佈後永遠不能改**：改了等於所有程式都換了身分，已經裝過的人會裝出第二份。

use std::fmt;

use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

/// 算 App ID 時加在可讀 ID 前面的固定字串。不能改（見模組說明）。
const APP_ID_PREFIX: &str = "dew-app-id-v1:";
/// 可讀 ID 最少幾個字元。
pub const MIN_LEN: usize = 3;
/// 可讀 ID 最多幾個字元。
pub const MAX_LEN: usize = 100;

/// 可讀 ID 哪一條規則沒過。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdError {
    Empty,
    TooShort,
    TooLong,
    /// 有不准的字元（只收英文字母、數字、`.`、`-`）。
    BadChar(char),
    NoDot,
    /// 開頭或結尾是 `.` 或 `-`。
    BadEdge,
    DoubleDot,
}

impl fmt::Display for IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IdError::Empty => write!(f, "可讀 ID 是空的"),
            IdError::TooShort => write!(f, "可讀 ID 至少要 {MIN_LEN} 個字元"),
            IdError::TooLong => write!(f, "可讀 ID 最多 {MAX_LEN} 個字元"),
            IdError::BadChar(c) => write!(
                f,
                "可讀 ID 不能有「{c}」，只能用英文字母、數字、「.」和「-」"
            ),
            IdError::NoDot => write!(f, "可讀 ID 至少要有一個「.」，例如 com.你的名字.程式名"),
            IdError::BadEdge => write!(f, "可讀 ID 的開頭和結尾不能是「.」或「-」"),
            IdError::DoubleDot => write!(f, "可讀 ID 不能有連續的「..」"),
        }
    }
}

impl std::error::Error for IdError {}

/// 去掉前後空白、轉小寫，再照 ADR-0011 的規則檢查。回傳整理過的可讀 ID。
pub fn normalize_readable_id(s: &str) -> Result<String, IdError> {
    let id = s.trim().to_ascii_lowercase();
    if id.is_empty() {
        return Err(IdError::Empty);
    }
    // 先檢查字元：非 ASCII 的字元（例如中文）在這裡擋掉，後面算長度才不會被多位元組影響。
    if let Some(c) = id
        .chars()
        .find(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '.' || *c == '-'))
    {
        return Err(IdError::BadChar(c));
    }
    if id.len() < MIN_LEN {
        return Err(IdError::TooShort);
    }
    if id.len() > MAX_LEN {
        return Err(IdError::TooLong);
    }
    if id.starts_with(['.', '-']) || id.ends_with(['.', '-']) {
        return Err(IdError::BadEdge);
    }
    if !id.contains('.') {
        return Err(IdError::NoDot);
    }
    if id.contains("..") {
        return Err(IdError::DoubleDot);
    }
    Ok(id)
}

/// 從可讀 ID 算 App ID。`readable` 必須是 [`normalize_readable_id`] 整理過的，否則 panic
/// （同一個程式寫法不同會算出不同的 App ID，這種錯不能默默放過）。
pub fn app_id_from(readable: &str) -> String {
    assert_eq!(
        normalize_readable_id(readable).as_deref(),
        Ok(readable),
        "app_id_from 要傳整理過的可讀 ID"
    );
    let input = format!("{APP_ID_PREFIX}{readable}");
    let mut digest = [0u8; 32];
    // SAFETY: 用系統內建的 SHA-256 虛擬 handle（Windows 10 起有），不用開關演算法；
    // 輸入和輸出都是本函式擁有、活到呼叫結束的切片，輸出長度剛好是 SHA-256 的 32 位元組。
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            None,
            input.as_bytes(),
            &mut digest,
        )
    };
    assert!(status.is_ok(), "BCryptHash 失敗：{status:?}");
    digest[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// 從發行者和名稱湊一個建議的可讀 ID：`com.{發行者}.{名稱}`。
/// 任何一個轉不出英文字母或數字（空的、全中文）就回傳 `None`，不猜。
pub fn suggest_readable_id(publisher: &str, name: &str) -> Option<String> {
    let p = slug(publisher)?;
    let n = slug(name)?;
    normalize_readable_id(&format!("com.{p}.{n}")).ok()
}

/// 只留英文字母和數字，其他（空白、符號、中文）換成 `-`，連續的 `-` 合成一個，頭尾去掉 `-`，轉小寫。
fn slug(s: &str) -> Option<String> {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use payload::{FileEntry, Manifest};

    /// 固定測試值：用 .NET 的 SHA256 和 Python 的 hashlib 各算一次核對過（任務單 032「結果」）。
    /// **這些值永遠不准改**；測試不過代表算法被動到了。
    #[test]
    fn app_id_固定測試值() {
        assert_eq!(
            app_id_from("com.lai.haze"),
            "9744fed1a04543de324ad9d3a7a36899"
        );
        assert_eq!(
            app_id_from("com.dewtest.haze"),
            "dd195fb3339c3fbd880646003e8e261a"
        );
        assert_eq!(app_id_from("a.b"), "141dc3d9879acd309a8833ab41dce613");
        assert_eq!(
            app_id_from("org.example.my-app-2"),
            "ad3d9012c386dee6bb51bcc3ea0fa342"
        );
    }

    #[test]
    fn 算出來的_app_id_通過負載檢查() {
        for id in ["com.lai.haze", "a.b", "x-1.y-2.z"] {
            let m = Manifest {
                app_id: app_id_from(id),
                app_name: "Test".into(),
                app_version: "1.0".into(),
                publisher: String::new(),
                folder_name: "Test".into(),
                conflict_folder_name: None,
                main_exe: "a.exe".into(),
                path_exe: None,
                desktop_shortcut: false,
                file_types: Vec::new(),
                files: vec![FileEntry {
                    path: "a.exe".into(),
                    size: 1,
                    crc32: 0,
                }],
                icon_png: None,
                aspect: payload::Aspect::Standard,
                background: None,
                background_dark: None,
                arrow_png: None,
                arrow_hidden: false,
                uninstall_background: None,
                uninstall_plain: false,
                scope_default: payload::InstallScope::User,
                scope_locked: false,
            };
            m.validate().unwrap();
        }
    }

    #[test]
    #[should_panic(expected = "整理過")]
    fn app_id_不收沒整理過的() {
        app_id_from("Com.Lai.Haze");
    }

    #[test]
    fn 整理_過的例子() {
        let n = |s: &str| normalize_readable_id(s);
        assert_eq!(n("  Com.Lai.Haze  ").as_deref(), Ok("com.lai.haze"));
        assert_eq!(n("a.b").as_deref(), Ok("a.b"));
        assert_eq!(n("my-app.v2").as_deref(), Ok("my-app.v2"));
        assert_eq!(
            n(&format!("a.{}", "b".repeat(98))).map(|s| s.len()),
            Ok(100)
        );
    }

    #[test]
    fn 整理_不過的例子() {
        let n = |s: &str| normalize_readable_id(s);
        assert_eq!(n("   "), Err(IdError::Empty));
        assert_eq!(n("a."), Err(IdError::TooShort));
        assert_eq!(n(&format!("a.{}", "b".repeat(99))), Err(IdError::TooLong));
        assert_eq!(n("com.lai haze"), Err(IdError::BadChar(' ')));
        assert_eq!(n("com.lai_haze"), Err(IdError::BadChar('_')));
        assert_eq!(n("com.霧"), Err(IdError::BadChar('霧')));
        assert_eq!(n("com/lai"), Err(IdError::BadChar('/')));
        assert_eq!(n("haze"), Err(IdError::NoDot));
        assert_eq!(n(".com.lai"), Err(IdError::BadEdge));
        assert_eq!(n("com.lai."), Err(IdError::BadEdge));
        assert_eq!(n("-com.lai"), Err(IdError::BadEdge));
        assert_eq!(n("com.lai-"), Err(IdError::BadEdge));
        assert_eq!(n("com..lai"), Err(IdError::DoubleDot));
    }

    #[test]
    fn 建議值() {
        let s = |p: &str, n: &str| suggest_readable_id(p, n);
        assert_eq!(s("Lai", "Haze").as_deref(), Some("com.lai.haze"));
        assert_eq!(s("", "Haze"), None);
        assert_eq!(s("霧", "Haze"), None);
        assert_eq!(s("Lai", "霧"), None);
        assert_eq!(
            s("Lai Xuan", "My App 2").as_deref(),
            Some("com.lai-xuan.my-app-2")
        );
        assert_eq!(s("  --Lai!!  ", "霧 Haze").as_deref(), Some("com.lai.haze"));
    }
}
