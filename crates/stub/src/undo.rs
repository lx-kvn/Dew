//! 倒著還原（ADR-0002、ADR-0007）：回滾和解除安裝共用。這是整個程式唯一會刪東西的地方。
//!
//! 原則：
//! - 每一項先問允許的根（004 的 `check_op`），不過就 `Refused`，記下來、做下一項。
//! - 只刪日誌裡記的東西；資料夾、機碼只刪空的，不遞迴。
//! - 碰到錯誤不停：拆越多越好，最後由呼叫的人決定怎麼跟使用者說。
//! - 檔案用「不跟隨重新導向點」的方式打開，確認**實際開到的位置**就是日誌寫的那個，
//!   再用同一個 handle 刪掉。這樣 004 檢查完之後才有人把中間某層換成 junction，也刪不到外面。
//! - 把備份搬回原位（`replace_file`、`remove_file` 的回滾，ADR-0013 第 4 點）也一樣：備份檔和
//!   目標資料夾都先打開、確認實際位置，再用備份的 handle 改名。目標資料夾打開時不給別人
//!   刪除／改名的權限，這段期間它和它上面每一層都換不掉，改名用的完整路徑才可靠。
//!   只用同一顆磁碟的改名，不複製；目標已經有東西就失敗，不蓋。

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::ffi::OsStrExt;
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
    FILE_NAME_NORMALIZED, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FILE_WRITE_ATTRIBUTES, FileBasicInfo, FileDispositionInfo, FileDispositionInfoEx,
    FileRenameInfo, GETFINALPATHNAMEBYHANDLE_FLAGS, GetFinalPathNameByHandleW,
    SetFileInformationByHandle, VOLUME_NAME_DOS,
};

use crate::journal::{Op, Run, RunBegin};
use crate::ops::registry;
use crate::roots::{AllowedRoots, Reject, Rule, opened_matches};

/// 還原的模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// 沒完成的 run：使用者還沒拿到程式，這次建的東西全部拆掉。
    Rollback,
    /// 已完成的 run：程式裝好之後使用者可能改過東西，要小心（改過的檔案留下）。
    Uninstall,
}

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

/// 還原報告的一項。
#[derive(Debug)]
pub struct Item {
    pub run: String,
    pub op: Op,
    pub outcome: Outcome,
}

/// 還原報告：每一項做了什麼，依實際還原的順序（倒著）。
#[derive(Debug, Default)]
pub struct Report {
    pub items: Vec<Item>,
}

impl Report {
    /// 每一項都拆掉、跳過或故意留下，沒有 `Refused`／`Failed`。
    pub fn is_clean(&self) -> bool {
        !self.items.iter().any(|i| i.outcome.is_problem())
    }

    pub fn problems(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| i.outcome.is_problem())
    }
}

/// runs 依日誌順序傳進來，這裡會倒著處理（最後的 run 先拆、每個 run 裡最後的項目先拆）。
pub fn undo(runs: &[Run], mode: Mode, roots: &AllowedRoots) -> Report {
    let mut report = Report::default();
    for run in runs.iter().rev() {
        for op in run.ops.iter().rev() {
            report.items.push(Item {
                run: run.id.clone(),
                op: op.clone(),
                outcome: undo_one(op, &run.id, mode, roots),
            });
        }
    }
    report
}

fn undo_one(op: &Op, run: &str, mode: Mode, roots: &AllowedRoots) -> Outcome {
    if let Err(r) = roots.check_op(op, run) {
        return Outcome::Refused(r);
    }
    let reg = |r: io::Result<Outcome>| r.unwrap_or_else(Outcome::Failed);
    match op {
        Op::CreateFile { path, size, crc32 } => {
            let expect = (mode == Mode::Uninstall).then_some((*size, *crc32));
            remove(path, Kind::File(expect))
        }
        Op::CreateShortcut { path } => remove(path, Kind::File(None)),
        Op::CreateDir { path } => remove(path, Kind::Dir),
        Op::RegSetValue {
            key, name, prev, ..
        } => reg(registry::restore_value(key, name, prev.as_ref())),
        Op::RegCreateKey { key, .. } => reg(registry::delete_key_if_empty(key)),
        // 解除安裝：跟 create_file 一樣，沒改過才刪。回滾：刪新檔、舊檔搬回來。
        Op::ReplaceFile {
            path,
            backup,
            size,
            crc32,
        } => match mode {
            Mode::Uninstall => remove(path, Kind::File(Some((*size, *crc32)))),
            Mode::Rollback => move_back(backup, path, true),
        },
        // 解除安裝：檔案在那一段就移走了，沒東西可拆。回滾：搬回來。
        Op::RemoveFile { path, backup } => match mode {
            Mode::Uninstall => Outcome::Skipped(Why::NotFound),
            Mode::Rollback => move_back(backup, path, false),
        },
    }
}

/// 把 `backup` 搬回 `path`。呼叫前兩個路徑都已經過允許的根檢查。
///
/// - 備份不在：代表安裝時還沒搬走，原檔沒動過 → `Skipped(NotFound)`，**`path` 上的東西不碰**。
/// - `replace_new` 為真（`replace_file`）：先刪 `path` 上的新檔（不看內容），再搬。
///   `path` 現在是資料夾 → 不刪也不搬，`Failed`（舊檔還在備份裡）。
/// - 搬的時候 `path` 已經有東西 → `Failed`，不蓋。
///
/// 順序：先打開備份和目標資料夾、都確認過，才刪新檔；刪完才改名。
fn move_back(backup: &Path, path: &Path, replace_new: bool) -> Outcome {
    let src = match open_no_follow(backup) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Outcome::Skipped(Why::NotFound),
        Err(e) => return Outcome::Failed(e),
    };
    match check_opened(backup, &src) {
        Ok(Ok(true)) => {}
        Ok(Ok(false)) => return Outcome::Failed(io::Error::other("備份是資料夾，不是檔案")),
        Ok(Err(r)) => return Outcome::Refused(r),
        Err(e) => return Outcome::Failed(e),
    }

    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Outcome::Failed(io::Error::other("原位置沒有上層資料夾"));
    };
    let dir = match open_pinned_dir(parent) {
        Ok(f) => f,
        Err(e) => return Outcome::Failed(e),
    };
    match check_opened(parent, &dir) {
        Ok(Ok(false)) => {}
        Ok(Ok(true)) => return Outcome::Failed(io::Error::other("原位置的上層不是資料夾")),
        Ok(Err(r)) => return Outcome::Refused(r),
        Err(e) => return Outcome::Failed(e),
    }

    if replace_new {
        match remove(path, Kind::File(None)) {
            Outcome::Done | Outcome::Skipped(Why::NotFound) => {}
            Outcome::Kept(Why::WrongKind) => {
                return Outcome::Failed(io::Error::other("原位置現在是資料夾，舊檔留在備份裡"));
            }
            other => return other,
        }
    }

    let name: Vec<u16> = name.encode_wide().collect();
    match rename_into(&src, &dir, &name) {
        Ok(()) => Outcome::Done,
        Err(e) => Outcome::Failed(e),
    }
}

/// 用「不跟隨重新導向點」的方式打開檔案或資料夾，要有改名（DELETE）的權限。
fn open_no_follow(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(DELETE.0 | FILE_GENERIC_READ.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
}

/// 打開搬回去的目標資料夾：不跟隨重新導向點，而且**不給別人刪除／改名**（沒有
/// `FILE_SHARE_DELETE`）。開著的期間，它和上面每一層都不能被改名或換成 junction
/// （Windows 不讓人改名「裡面有開著的東西」的資料夾）。
fn open_pinned_dir(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(FILE_GENERIC_READ.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
}

/// 打開的東西不是重新導向點、實際位置就是 `path`。回 `Ok(Ok(是不是檔案))`。
fn check_opened(path: &Path, f: &File) -> io::Result<Result<bool, Reject>> {
    let refuse = |rule| {
        Ok(Err(Reject {
            rule,
            target: path.display().to_string(),
        }))
    };
    let attrs = f.metadata()?.file_attributes();
    if attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return refuse(Rule::ReparsePoint);
    }
    if !opened_matches(path, &final_path(HANDLE(f.as_raw_handle()))?) {
        return refuse(Rule::PathChanged);
    }
    Ok(Ok(attrs & FILE_ATTRIBUTE_DIRECTORY.0 == 0))
}

/// 把 `src` 改名成 `dir` 底下的 `name`。目標已經存在就失敗（不蓋）；跨磁碟也會失敗（不複製）。
///
/// `SetFileInformationByHandle` 的改名不接受「資料夾 handle + 相對檔名」（`RootDirectory`
/// 不是 NULL 就回參數錯誤，2026-12-15 實測），所以用 `dir` 實際開到的完整路徑接上 `name`。
/// `dir` 是 [`open_pinned_dir`] 打開、`check_opened` 確認過的，開著的期間這條路徑換不掉。
fn rename_into(src: &File, dir: &File, name: &[u16]) -> io::Result<()> {
    let mut target = final_path(HANDLE(dir.as_raw_handle()))?;
    target.push(u16::from(b'\\'));
    target.extend_from_slice(name);

    let head = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let bytes = target.len() * 2;
    let total = size_of::<FILE_RENAME_INFO>() + bytes;
    // 用 u64 排，對齊才夠 FILE_RENAME_INFO 用（裡面有 HANDLE）。
    let mut buf = vec![0u64; total.div_ceil(8)];
    let info = buf.as_mut_ptr() as *mut FILE_RENAME_INFO;
    // SAFETY: buf 夠大（head + bytes < total）、對齊到 8；檔名從 FileName 的位置開始寫，不超出 buf。
    unsafe {
        (*info).Anonymous.ReplaceIfExists = false;
        (*info).FileNameLength = bytes as u32;
        let dst = (info as *mut u8).add(head) as *mut u16;
        std::ptr::copy_nonoverlapping(target.as_ptr(), dst, target.len());
    }
    // SAFETY: src 是開著的 handle（有 DELETE 權限）；info 跟 total 一致。
    unsafe {
        SetFileInformationByHandle(
            HANDLE(src.as_raw_handle()),
            FileRenameInfo,
            info as *const _,
            total as u32,
        )
    }
    .map_err(to_io)
}

/// 日誌檔刪掉之後呼叫（ADR-0009）：解除安裝資料夾空了才刪，只刪這一層。
/// 不在 → `Skipped(NotFound)`；不空 → `Kept(NotEmpty)`（裡面不該有別的東西，呼叫的人要當成問題）。
pub fn remove_uninstall_dir_if_empty(roots: &AllowedRoots) -> Outcome {
    let dir = roots.uninstall_dir();
    if let Err(r) = roots.check_is_uninstall_dir(&dir) {
        return Outcome::Refused(r);
    }
    remove(&dir, Kind::Dir)
}

/// 日誌檔刪掉之後呼叫：`run_begin` 說這個目錄是這次建的，而且現在是空的，才刪。
pub fn remove_install_dir_if_ours(begin: &RunBegin, roots: &AllowedRoots) -> Outcome {
    if !begin.install_dir_created {
        return Outcome::Kept(Why::NotCreatedByUs);
    }
    if let Err(r) = roots.check_is_install_dir(&begin.install_dir) {
        return Outcome::Refused(r);
    }
    remove(&begin.install_dir, Kind::Dir)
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
fn to_io(e: windows::core::Error) -> io::Error {
    let hr = e.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((hr & 0xFFFF) as i32)
    } else {
        io::Error::other(e)
    }
}

#[cfg(test)]
mod tests;
