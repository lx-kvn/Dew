use std::fmt;
use std::io;

/// 打包失敗的原因。訊息都講到是哪個檔案出事。
#[derive(Debug)]
pub enum BuildError {
    /// 輸出檔在來源資料夾裡面。
    OutputInsideSource { out: String, source: String },
    /// 讀來源資料夾或裡面的檔案失敗。
    ReadSource { path: String, source: io::Error },
    /// 來源資料夾裡有資料夾或檔案連結（符號連結或交接點），不打包。`path` 是相對來源資料夾、以 `/` 分隔的路徑。
    Link { path: String },
    /// 要加進 PATH 的執行檔不在來源資料夾裡。`path` 是 `path_exe` 的值。
    PathExeNotFound { path: String },
    /// 讀圖示 PNG 失敗。
    ReadIcon { path: String, source: io::Error },
    /// 從主程式挖圖示失敗。
    ExtractIcon(String),
    /// 套圓角失敗（多半是圖示 PNG 讀不懂）。
    RoundIcon(String),
    /// 讀圖片檔失敗。
    ReadPicture { path: String, source: io::Error },
    /// 圖片無法使用。`arrow` 是自訂箭頭；`detail` 是繁體中文的原因說明。
    BadPicture {
        path: String,
        arrow: bool,
        detail: String,
    },
    /// 把圖示和版本資訊寫進安裝檔失敗。
    StampResources(String),
    /// 讀空殼 exe 失敗。
    ReadStub { path: String, source: io::Error },
    /// 來源檔案加起來太大。
    TooLarge,
    /// 清單不合格。
    Manifest(payload::PayloadError),
    /// 寫輸出檔失敗（含建立、改名）。
    WriteOutput { path: String, source: io::Error },
    /// 寫負載失敗。
    Payload(payload::PayloadError),
    /// 呼叫的人要求取消。
    Cancelled,
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutputInsideSource { out, source } => {
                write!(f, "輸出檔 {out} 在來源資料夾 {source} 裡面，會把自己打進去")
            }
            Self::ReadSource { path, source } => write!(f, "讀 {path} 失敗：{source}"),
            Self::Link { path } => write!(
                f,
                "讀 {path} 失敗：是資料夾或檔案連結（symlink／junction），不支援"
            ),
            Self::PathExeNotFound { path } => {
                write!(f, "來源資料夾中找不到要加入 PATH 的執行檔 {path}。")
            }
            Self::ReadIcon { path, source } => write!(f, "讀圖示 {path} 失敗：{source}"),
            Self::ExtractIcon(e) => write!(f, "從主程式挖圖示失敗：{e}"),
            Self::RoundIcon(e) => write!(f, "套圓角失敗，圖示可能不是正常的 PNG：{e}"),
            Self::ReadPicture { path, source } => write!(f, "讀圖片 {path} 失敗：{source}"),
            Self::BadPicture {
                path,
                arrow,
                detail,
            } => {
                if *arrow {
                    write!(f, "無法使用箭頭圖片 {path}：{detail}")
                } else {
                    write!(f, "無法使用圖片 {path}：{detail}")
                }
            }
            Self::StampResources(e) => write!(f, "無法寫入安裝檔的圖示和版本資訊：{e}"),
            Self::ReadStub { path, source } => write!(f, "讀空殼 {path} 失敗：{source}"),
            Self::TooLarge => write!(f, "來源檔案加起來太大"),
            Self::Manifest(e) => write!(f, "打包設定不合格：{e}"),
            Self::WriteOutput { path, source } => write!(f, "寫輸出檔 {path} 失敗：{source}"),
            Self::Payload(e) => write!(f, "寫負載失敗：{e}"),
            Self::Cancelled => write!(f, "已取消製作"),
        }
    }
}

impl std::error::Error for BuildError {}
