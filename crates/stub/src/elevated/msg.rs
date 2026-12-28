//! 管道上的訊息格式。一則訊息是一行 UTF-8 的 JSON，以 `\n` 結尾。

use std::fmt;
use std::io;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::busy::BusyApp;
use crate::item::Item;

/// 一行訊息的長度上限，單位是 bytes，不含結尾的 `\n`。
pub const MAX_LINE: usize = 64 * 1024;

/// 寫檔程式送給安裝畫面的訊息。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "msg", rename_all = "snake_case")]
pub enum ToUi {
    /// 寫檔程式已經呼叫 AllowSetForegroundWindow，安裝畫面可以把自己移到前景（ADR-0015 第 2 節）。
    Foreground,
    /// 進度。`done` 不大於 `total`。
    Progress { done: u64, total: u64 },
    /// 安裝或解除安裝結束。`Finished::Installed` 的 `desktop_shortcut` 是 `true` 時，
    /// 之後還會以 `DesktopShortcut` 回覆安裝畫面的要求。`Finished::Uninstalled` 的 `can_recycle`
    /// 是 `true` 時，安裝畫面送出 [`ToWorker::RecycleKept`] 之後還會有一則 `Recycled`。
    /// 其他情況這是最後一則訊息。
    Finished { result: Finished },
    /// 回覆 [`ToWorker::DesktopShortcut`]。`present` 是操作之後桌面捷徑的實際狀態。
    DesktopShortcut { present: bool },
    /// 回覆 [`ToWorker::RecycleKept`]。`moved` 是移到資源回收筒的檔案數，`files` 和 `dirs` 是
    /// 保留下來的檔案和資料夾，`more` 是清單放不進訊息而省略的項目數。
    Recycled {
        moved: usize,
        files: Vec<Item>,
        dirs: Vec<Item>,
        more: usize,
    },
}

/// 安裝或解除安裝的結果，內容對應畫面的結果頁。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Finished {
    /// 安裝完成。`kept` 是升級時改名保留的檔案（相對安裝資料夾的路徑），
    /// `left_behind` 表示有刪不掉、留到下次處理的暫存檔，`main_exe` 是主程式的絕對路徑。
    /// `desktop_shortcut` 表示完成之後可以傳送 [`ToWorker::DesktopShortcut`]。
    Installed {
        kept: Vec<Item>,
        left_behind: bool,
        main_exe: PathBuf,
        desktop_shortcut: bool,
    },
    /// 安裝失敗，已全部還原。
    RolledBack { cause: WireCause },
    /// 安裝失敗，還有沒拆掉的東西。
    Incomplete { left: Vec<Item> },
    /// 已經裝過，而且無法升級。
    AlreadyInstalled,
    /// 使用者取消，已全部還原。
    Cancelled,
    /// 有程式開著升級要取代或搬走的檔案，什麼都沒動。
    InUse { apps: Vec<BusyApp> },
    /// 解除安裝完成。`kept` 是留下的檔案和資料夾，`more` 是清單放不進訊息而省略的項目數。
    /// `can_recycle` 表示寫檔程式仍在等待 [`ToWorker::RecycleKept`]。
    Uninstalled {
        kept: Vec<Item>,
        more: usize,
        can_recycle: bool,
    },
    /// 解除安裝沒有做完。入口還在，可以再解除安裝一次。
    UninstallIncomplete { left: Vec<Item> },
    /// 有程式開著要刪除的檔案，什麼都沒動。
    UninstallInUse { apps: Vec<BusyApp> },
    /// 解除安裝失敗。`removed` 是 `true` 時程式已經移除，只是收尾沒有做完。
    UninstallFailed { removed: bool },
}

/// 安裝失敗的原因，對應畫面的 `Cause`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireCause {
    DiskFull,
    Blocked,
    Other,
}

/// 安裝畫面送給寫檔程式的訊息。
///
/// 規則：寫檔程式不從管道接收任何會改變安裝內容的資訊，例如安裝目錄或檔案（ADR-0015 第 2 節）。
/// `Cancel` 不帶任何資料。`DesktopShortcut` 是 ADR-0020 第 8 節的例外：安裝完成之後，
/// 安裝畫面可以要求移除或重新建立這一次安裝建立的桌面捷徑。它只帶一個布林值，
/// 不可以包含檔名、路徑或目標，這些一律由寫檔程式自行決定。
/// `RecycleKept` 是 ADR-0024 的例外：解除安裝完成之後，安裝畫面可以要求把保留下來的檔案移到
/// 資源回收筒。要移動的檔案清單由寫檔程式自己保存，訊息不帶任何資料，不可以包含檔名、路徑
/// 或數量。
/// 之後若要新增種類，必須先確認它不會改變要安裝什麼、裝到哪裡。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "msg", rename_all = "snake_case")]
pub enum ToWorker {
    /// 使用者按了關閉。寫檔程式盡快停下來並還原。
    Cancel,
    /// 安裝完成之後移除（`present` 是 `false`）或重新建立（`true`）桌面捷徑。
    DesktopShortcut { present: bool },
    /// 解除安裝完成之後，把寫檔程式記錄的保留檔案移到資源回收筒。
    RecycleKept,
}

/// 把一則訊息轉成一行，含結尾的 `\n`。超過 [`MAX_LINE`] 時回傳錯誤。
pub fn encode<T: Serialize>(msg: &T) -> io::Result<Vec<u8>> {
    // serde_json::to_string 的輸出不含換行。
    let mut line = serde_json::to_string(msg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        .into_bytes();
    if line.len() > MAX_LINE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("訊息長度 {} bytes，超過上限 {MAX_LINE} bytes", line.len()),
        ));
    }
    line.push(b'\n');
    Ok(line)
}

/// 讀取訊息時發生的錯誤。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MsgError {
    /// 一行超過 [`MAX_LINE`]，或還沒成行的資料已經超過 [`MAX_LINE`]。
    TooLong,
    /// 不是 UTF-8，或不是這個型別認得的 JSON（包含不認得的 `msg` 或 `kind`）。
    Bad(String),
}

impl fmt::Display for MsgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MsgError::TooLong => write!(f, "訊息長度超過上限"),
            MsgError::Bad(why) => write!(f, "訊息格式不正確：{why}"),
        }
    }
}

impl std::error::Error for MsgError {}

/// 從位元組流切出一行一行的訊息。
///
/// 還沒成行的資料最多保留 [`MAX_LINE`] bytes，所以對方一直送不換行的資料時，記憶體用量有上限。
/// 回傳錯誤之後，這個物件會一直回傳同樣的錯誤。呼叫者收到錯誤就要中斷連線。
#[derive(Debug, Default)]
pub struct LineReader {
    /// 已經讀到但還沒成行的資料。
    buf: Vec<u8>,
    /// 曾經發生的錯誤。有值之後不再處理新的資料。
    failed: Option<MsgError>,
}

impl LineReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// 是否還有不成行的資料。對方關閉連線時，用來判斷最後一行是否被截斷。
    pub fn has_pending(&self) -> bool {
        !self.buf.is_empty()
    }

    /// 放入新讀到的資料，回傳這次湊成的每一則訊息。
    pub fn push<T: DeserializeOwned>(&mut self, data: &[u8]) -> Result<Vec<T>, MsgError> {
        if let Some(e) = &self.failed {
            return Err(e.clone());
        }
        match self.split(data) {
            Ok(v) => Ok(v),
            Err(e) => {
                self.buf = Vec::new();
                self.failed = Some(e.clone());
                Err(e)
            }
        }
    }

    fn split<T: DeserializeOwned>(&mut self, data: &[u8]) -> Result<Vec<T>, MsgError> {
        let mut out = Vec::new();
        let mut rest = data;
        while let Some(pos) = rest.iter().position(|&b| b == b'\n') {
            let (head, tail) = rest.split_at(pos);
            // 先檢查長度再複製，避免對方送來很大的資料時多用記憶體。
            if self.buf.len() + head.len() > MAX_LINE {
                return Err(MsgError::TooLong);
            }
            self.buf.extend_from_slice(head);
            let line = std::mem::take(&mut self.buf);
            out.push(parse_line(&line)?);
            rest = &tail[1..];
        }
        if self.buf.len() + rest.len() > MAX_LINE {
            return Err(MsgError::TooLong);
        }
        self.buf.extend_from_slice(rest);
        Ok(out)
    }
}

fn parse_line<T: DeserializeOwned>(line: &[u8]) -> Result<T, MsgError> {
    // serde_json 會略過前後的空白（包含 `\r`），但格式規定一行就是一個 JSON，所以這裡不容忍。
    if line.first().is_some_and(u8::is_ascii_whitespace)
        || line.last().is_some_and(u8::is_ascii_whitespace)
    {
        return Err(MsgError::Bad("訊息前後不可有空白".to_string()));
    }
    let text = std::str::from_utf8(line).map_err(|e| MsgError::Bad(e.to_string()))?;
    serde_json::from_str(text).map_err(|e| MsgError::Bad(e.to_string()))
}
