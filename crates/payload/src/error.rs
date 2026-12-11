use std::fmt;
use std::io;

/// 讀寫負載時的錯誤。讀的時候每一種壞法都要分得出來。
#[derive(Debug)]
pub enum PayloadError {
    /// 不是 exe（找不到 PE 檔頭或區段表）。
    NotExe,
    /// 負載起點的標記不對。
    BadMagic,
    /// 格式版本比這支程式新，看不懂。
    VersionTooNew(u32),
    /// 固定檔頭的其他欄位不合法。
    BadHeader(&'static str),
    /// 清單長度超過上限。
    ManifestTooLarge(u64),
    /// 清單的 CRC32 不符。
    ManifestCrc,
    /// 清單不是合法的 JSON、缺欄位，或欄位內容不合規則。
    ManifestInvalid(String),
    /// 路徑不合法。
    BadPath { path: String, reason: &'static str },
    /// 檔頭記的長度超出檔案。
    DataOutOfRange,
    /// 解壓失敗，或解出來的資料跟清單對不起來。
    Decompress(String),
    /// 某個檔案的大小或 CRC32 跟清單不符。
    FileMismatch { path: String, reason: &'static str },
    /// 讀寫檔案失敗。
    Io(io::Error),
}

impl fmt::Display for PayloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotExe => write!(f, "不是 exe 檔"),
            Self::BadMagic => write!(f, "負載的開頭標記不對"),
            Self::VersionTooNew(v) => write!(f, "負載格式版本 {v} 比這支程式新"),
            Self::BadHeader(why) => write!(f, "負載檔頭不合法：{why}"),
            Self::ManifestTooLarge(n) => write!(f, "清單太大（{n} bytes）"),
            Self::ManifestCrc => write!(f, "清單的 CRC32 不符"),
            Self::ManifestInvalid(why) => write!(f, "清單不合法：{why}"),
            Self::BadPath { path, reason } => write!(f, "路徑不合法（{reason}）：{path:?}"),
            Self::DataOutOfRange => write!(f, "負載記的長度超出檔案"),
            Self::Decompress(why) => write!(f, "解壓失敗：{why}"),
            Self::FileMismatch { path, reason } => {
                write!(f, "檔案內容跟清單不符（{reason}）：{path}")
            }
            Self::Io(e) => write!(f, "讀寫失敗：{e}"),
        }
    }
}

impl std::error::Error for PayloadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for PayloadError {
    /// 讀檔案內容時的錯誤是包在 io::Error 裡傳出去的，這裡把它拆回原本的型別。
    fn from(e: io::Error) -> Self {
        if !e.get_ref().is_some_and(|i| i.is::<PayloadError>()) {
            return Self::Io(e);
        }
        let kind = e.kind();
        match e.into_inner().map(|i| i.downcast::<PayloadError>()) {
            Some(Ok(p)) => *p,
            _ => Self::Io(io::Error::from(kind)),
        }
    }
}

impl PayloadError {
    pub(crate) fn into_io(self) -> io::Error {
        match self {
            Self::Io(e) => e,
            other => io::Error::new(io::ErrorKind::InvalidData, other),
        }
    }
}
