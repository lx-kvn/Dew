//! 刪除檔案和空資料夾的底層工具，還原、收尾和自我刪除共用。
//!
//! 每一個刪除都先以「不跟隨重新導向點」的方式打開目標，確認實際開到的位置就是要刪的路徑，
//! 再用同一個 handle 標記刪除。呼叫的人要先通過允許的根檢查。

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::{
    ERROR_DIR_NOT_EMPTY, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED,
    HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_DISPOSITION_INFO_EX_FLAGS,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ,
    FILE_NAME_NORMALIZED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FILE_WRITE_ATTRIBUTES, FileBasicInfo, FileDispositionInfo, FileDispositionInfoEx,
    GETFINALPATHNAMEBYHANDLE_FLAGS, GetFinalPathNameByHandleW, SetFileInformationByHandle,
    VOLUME_NAME_DOS,
};

use crate::roots::{Reject, Rule, opened_matches};

/// 為什麼跳過或留下。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// 目標已經不在了。
    NotFound,
    /// 檔案內容或大小跟日誌記的不一樣（使用者改過）。
    Modified,
    /// 資料夾或機碼裡面還有東西。
    NotEmpty,
    /// 種類不對：日誌說是檔案，現在卻是資料夾（或反過來）。
    WrongKind,
    /// 安裝目錄原本就存在，不是這次建的。
    NotCreatedByUs,
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Why::NotFound => "已經不在了",
            Why::Modified => "內容被改過",
            Why::NotEmpty => "裡面還有東西",
            Why::WrongKind => "種類跟紀錄的不一樣",
            Why::NotCreatedByUs => "不是這次安裝建的",
        })
    }
}

/// 一項還原的結果。
#[derive(Debug)]
pub enum Outcome {
    /// 拆掉了（或寫回舊值了）。
    Done,
    /// 本來就不在，不用做。
    Skipped(Why),
    /// 故意留下。
    Kept(Why),
    /// 允許的根不放行，沒動。
    Refused(Reject),
    /// 想拆但失敗（例如檔案被佔用）。
    Failed(io::Error),
}

impl Outcome {
    /// 有沒有「該拆卻沒拆掉」：`Refused` 或 `Failed`。
    pub fn is_problem(&self) -> bool {
        matches!(self, Outcome::Refused(_) | Outcome::Failed(_))
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Outcome::Done => f.write_str("完成"),
            Outcome::Skipped(w) => write!(f, "跳過：{w}"),
            Outcome::Kept(w) => write!(f, "留下：{w}"),
            Outcome::Refused(r) => write!(f, "拒絕：{r}"),
            Outcome::Failed(e) => write!(f, "失敗：{e}"),
        }
    }
}

/// 刪除一個檔案。`expect` 有值時，大小與 CRC 必須相同才刪除。呼叫前要先通過允許的根檢查。
pub(crate) fn delete_file(path: &Path, expect: Option<(u64, u32)>) -> Outcome {
    remove(path, Kind::File(expect))
}

/// 刪除一個空的資料夾，不是空的就回傳 `Kept`。呼叫前要先通過允許的根檢查。
pub(crate) fn delete_empty_dir(path: &Path) -> Outcome {
    remove(path, Kind::Dir)
}

enum Kind {
    /// 檔案；有給 (大小, CRC32) 的話要一樣才刪。
    File(Option<(u64, u32)>),
    /// 資料夾，只刪空的。
    Dir,
}

/// 刪一個檔案或空資料夾。呼叫前路徑已經過允許的根檢查。
fn remove(path: &Path, kind: Kind) -> Outcome {
    let f = match OpenOptions::new()
        .access_mode(DELETE.0 | FILE_GENERIC_READ.0 | FILE_WRITE_ATTRIBUTES.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        // 不跟隨重新導向點；BACKUP_SEMANTICS 才能開資料夾。
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Outcome::Skipped(Why::NotFound),
        Err(e) => return Outcome::Failed(e),
    };
    match remove_opened(path, &f, kind) {
        Ok(o) => o, // f 在這裡關掉，刪除在關掉時生效
        Err(e) => Outcome::Failed(e),
    }
}

fn remove_opened(path: &Path, f: &File, kind: Kind) -> io::Result<Outcome> {
    let refuse = |rule| {
        Ok(Outcome::Refused(Reject {
            rule,
            target: path.display().to_string(),
        }))
    };
    let meta = f.metadata()?;
    let attrs = meta.file_attributes();
    if attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return refuse(Rule::ReparsePoint);
    }
    // 實際開到的位置要跟日誌寫的一樣：中間某層剛被換成 junction 的話，這裡會不一樣。
    let handle = HANDLE(f.as_raw_handle());
    if !opened_matches(path, &final_path(handle)?) {
        return refuse(Rule::PathChanged);
    }

    let is_dir = attrs & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    match kind {
        Kind::Dir if !is_dir => return Ok(Outcome::Kept(Why::WrongKind)),
        Kind::File(_) if is_dir => return Ok(Outcome::Kept(Why::WrongKind)),
        Kind::File(Some((size, crc))) => {
            if meta.len() != size || crc_of(f)? != crc {
                return Ok(Outcome::Kept(Why::Modified));
            }
        }
        _ => {}
    }

    match mark_delete(handle, attrs) {
        Ok(()) => Ok(Outcome::Done),
        Err(e) if e.raw_os_error() == Some(ERROR_DIR_NOT_EMPTY.0 as i32) => {
            Ok(Outcome::Kept(Why::NotEmpty))
        }
        Err(e) => Err(e),
    }
}

pub(crate) fn final_path(h: HANDLE) -> io::Result<Vec<u16>> {
    let mut buf = vec![0u16; 300];
    loop {
        // SAFETY: h 是開著的 handle；緩衝區是我們自己的。
        let n = unsafe {
            GetFinalPathNameByHandleW(
                h,
                &mut buf,
                GETFINALPATHNAMEBYHANDLE_FLAGS(FILE_NAME_NORMALIZED.0 | VOLUME_NAME_DOS.0),
            )
        } as usize;
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        if n < buf.len() {
            buf.truncate(n);
            return Ok(buf);
        }
        buf = vec![0u16; n + 1];
    }
}

fn crc_of(mut f: &File) -> io::Result<u32> {
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(h.finalize());
        }
        h.update(&buf[..n]);
    }
}

/// 標記成「關掉時刪除」。先用新的方式（無視唯讀、名字立刻消失）；
/// 檔案系統不支援（例如 FAT）就退回舊方式：先拿掉唯讀，再標記刪除。
pub(crate) fn mark_delete(h: HANDLE, attrs: u32) -> io::Result<()> {
    let ex = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_INFO_EX_FLAGS(
            FILE_DISPOSITION_FLAG_DELETE.0
                | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0
                | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE.0,
        ),
    };
    // SAFETY: h 是開著的 handle（有 DELETE 權限）；傳入的結構和大小一致。
    let r = unsafe {
        SetFileInformationByHandle(
            h,
            FileDispositionInfoEx,
            &ex as *const _ as *const _,
            size_of::<FILE_DISPOSITION_INFO_EX>() as u32,
        )
    };
    let e = match r {
        Ok(()) => return Ok(()),
        Err(e) => to_io(e),
    };
    let unsupported = [
        ERROR_INVALID_PARAMETER,
        ERROR_NOT_SUPPORTED,
        ERROR_INVALID_FUNCTION,
    ]
    .iter()
    .any(|c| e.raw_os_error() == Some(c.0 as i32));
    if !unsupported {
        return Err(e);
    }

    if attrs & FILE_ATTRIBUTE_READONLY.0 != 0 {
        let mut a = attrs & !FILE_ATTRIBUTE_READONLY.0;
        if a == 0 {
            a = FILE_ATTRIBUTE_NORMAL.0;
        }
        // 時間欄位填 0 代表不改。
        let basic = FILE_BASIC_INFO {
            FileAttributes: a,
            ..Default::default()
        };
        // SAFETY: 同上，有 FILE_WRITE_ATTRIBUTES 權限。
        unsafe {
            SetFileInformationByHandle(
                h,
                FileBasicInfo,
                &basic as *const _ as *const _,
                size_of::<FILE_BASIC_INFO>() as u32,
            )
        }
        .map_err(to_io)?;
    }
    let old = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: 同上。
    unsafe {
        SetFileInformationByHandle(
            h,
            FileDispositionInfo,
            &old as *const _ as *const _,
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    }
    .map_err(to_io)?;
    Ok(())
}

/// windows 套件的錯誤是 HRESULT（`0x8007xxxx`），轉回 Win32 錯誤碼，
/// 這樣 `raw_os_error()` 才比得到 `ERROR_DIR_NOT_EMPTY` 這些。
pub(crate) fn to_io(e: windows::core::Error) -> io::Error {
    let hr = e.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((hr & 0xFFFF) as i32)
    } else {
        io::Error::other(e)
    }
}
