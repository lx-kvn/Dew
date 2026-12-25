//! 打包時使用的空殼從哪裡來（任務單 127）。

use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};

use crate::BuildError;

/// 編譯時由 `build.rs` 依環境變數 `DEW_STUB` 放進程式的空殼。
const EMBEDDED: Option<&'static [u8]> = include!(concat!(env!("OUT_DIR"), "/embedded_stub.rs"));

/// 空殼的來源。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stub {
    /// 編譯時放進程式的空殼。
    Embedded(&'static [u8]),
    /// 磁碟上的空殼。
    File(PathBuf),
}

impl Stub {
    /// 沒有指定空殼時使用的來源。有內嵌的空殼就使用它，否則使用 `exe` 旁邊的 `stub.exe`。
    pub fn for_exe(exe: &Path) -> Stub {
        choose(EMBEDDED, exe)
    }

    pub(crate) fn read(&self) -> Result<Cow<'static, [u8]>, BuildError> {
        match self {
            Stub::Embedded(bytes) => Ok(Cow::Borrowed(bytes)),
            Stub::File(path) => fs::read(path)
                .map(Cow::Owned)
                .map_err(|e| BuildError::ReadStub {
                    path: path.display().to_string(),
                    source: e,
                }),
        }
    }
}

/// 內嵌的空殼以參數傳入，讓測試不受環境變數影響。
fn choose(embedded: Option<&'static [u8]>, exe: &Path) -> Stub {
    match embedded {
        // 有內嵌的空殼時忽略旁邊的 `stub.exe`，避免用到舊版的檔案。
        Some(bytes) => Stub::Embedded(bytes),
        None => Stub::File(match exe.parent() {
            Some(dir) => dir.join("stub.exe"),
            None => "stub.exe".into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 有內嵌的空殼就用內嵌的() {
        let dir = std::env::temp_dir().join(format!("DewTest-stub-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("stub.exe"), b"old").unwrap();
        let got = choose(Some(b"MZ"), &dir.join("Dew.exe"));
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(got, Stub::Embedded(b"MZ"));
    }

    #[test]
    fn 沒有內嵌時用旁邊的檔案() {
        // 這個資料夾沒有建立，所以檔案不存在。
        let dir = std::env::temp_dir().join(format!("DewTest-nostub-{}", std::process::id()));
        assert_eq!(
            choose(None, &dir.join("Dew.exe")),
            Stub::File(dir.join("stub.exe"))
        );
    }
}
