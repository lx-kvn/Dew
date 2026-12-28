//! 倒著還原（ADR-0002、ADR-0007）：回滾和解除安裝共用。刪除的底層工具在 [`crate::ops::remove`]。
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

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_RENAME_INFO, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FileRenameInfo, SetFileInformationByHandle,
};

use crate::journal::{Op, Run, RunBegin, RunScope};
pub use crate::ops::remove::{Outcome, Why};
use crate::ops::remove::{delete_empty_dir, delete_file, final_path, to_io};
use crate::ops::{desktop, file_type, path_env, registry};
use crate::roots::{AllowedRoots, Reject, Rule, opened_matches};

/// 還原的模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// 沒完成的 run：使用者還沒拿到程式，這次建的東西全部拆掉。
    Rollback,
    /// 已完成的 run：程式裝好之後使用者可能改過東西，要小心（改過的檔案留下）。
    Uninstall,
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
            delete_file(path, expect)
        }
        Op::CreateShortcut { path } => delete_file(path, None),
        Op::CreateDir { path } => delete_empty_dir(path),
        Op::RegSetValue {
            root,
            key,
            name,
            prev,
        } => reg(registry::restore_value(*root, key, name, prev.as_ref())),
        Op::RegCreateKey { root, key } => reg(registry::delete_key_if_empty(*root, key)),
        // 解除安裝：跟 create_file 一樣，沒改過才刪。回滾：刪新檔、舊檔搬回來。
        Op::ReplaceFile {
            path,
            backup,
            size,
            crc32,
        } => match mode {
            Mode::Uninstall => delete_file(path, Some((*size, *crc32))),
            Mode::Rollback => move_back(backup, path, true),
        },
        // 解除安裝：檔案在那一段就移走了，沒東西可拆。回滾：搬回來。
        Op::RemoveFile { path, backup } => match mode {
            Mode::Uninstall => Outcome::Skipped(Why::NotFound),
            Mode::Rollback => move_back(backup, path, false),
        },
        // 登錄表的位置只取自允許的根，日誌沒有記錄位置。
        Op::AddPathEntry { dir, created_value } => {
            let (root, key) = roots.path_location();
            reg(path_env::undo_add(root, key, dir, *created_value))
        }
        // 解除安裝：舊版的項目在那一段就移除了，不放回去。回滾：放回原本的位置。
        Op::RemovePathEntry { dir, index } => match mode {
            Mode::Uninstall => Outcome::Skipped(Why::NotFound),
            Mode::Rollback => {
                let (root, key) = roots.path_location();
                reg(path_env::undo_remove(root, key, dir, *index))
            }
        },
        // 桌面的資料夾只取自允許的根，日誌只記錄檔名。
        Op::CreateDesktopShortcut { name, .. } => desktop::undo_create(roots, name),
        // 解除安裝：舊版的捷徑在那一段就移除了，不放回去。回滾：重新建立。
        Op::RemoveDesktopShortcut { name, target } => match mode {
            Mode::Uninstall => Outcome::Skipped(Why::NotFound),
            Mode::Rollback => desktop::undo_remove(roots, name, target),
        },
        // 檔案關聯（ADR-0022）。登錄表的位置只取自允許的根。
        Op::AddFileType {
            ext,
            name,
            exe,
            created_ext,
            created_list,
        } => file_type::undo_add_type(roots, ext, name, exe, *created_ext, *created_list),
        // 解除安裝：舊版的項目在那一段就移除了，不重新登錄。回滾：寫回缺少的部分。
        Op::RemoveFileType {
            ext,
            name,
            exe,
            listed,
        } => match mode {
            Mode::Uninstall => Outcome::Skipped(Why::NotFound),
            Mode::Rollback => file_type::undo_remove_type(roots, ext, name, exe, *listed),
        },
        Op::AddAppCommand { exe } => file_type::undo_add_command(roots, exe),
        Op::RemoveAppCommand { exe } => match mode {
            Mode::Uninstall => Outcome::Skipped(Why::NotFound),
            Mode::Rollback => file_type::undo_remove_command(roots, exe),
        },
        Op::AddSupportedType { ext, exe } => file_type::undo_add_supported(roots, ext, exe),
        Op::RemoveSupportedType { ext, exe } => match mode {
            Mode::Uninstall => Outcome::Skipped(Why::NotFound),
            Mode::Rollback => file_type::undo_remove_supported(roots, ext, exe),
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
        match delete_file(path, None) {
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
    delete_empty_dir(&dir)
}

/// 日誌檔刪掉之後呼叫：`run_begin` 說這個目錄是這次建的，而且現在是空的，才刪。
pub fn remove_install_dir_if_ours(begin: &RunBegin, roots: &AllowedRoots) -> Outcome {
    if !begin.install_dir_created {
        return Outcome::Kept(Why::NotCreatedByUs);
    }
    if let Err(r) = roots.check_is_install_dir(&begin.install_dir) {
        return Outcome::Refused(r);
    }
    delete_empty_dir(&begin.install_dir)
}

/// 安裝資料夾移除之後呼叫。刪除 Dew 建立而且已經清空的上層資料夾，由下往上，最多
/// `begin.parents_created` 層。傳回沒有刪除而且不是正常情況的資料夾。
///
/// 路徑只由允許的根的安裝資料夾往上推算，不使用日誌裡的路徑。每一層只刪除空的資料夾。
pub fn remove_parents_if_ours(begin: &RunBegin, roots: &AllowedRoots) -> Vec<PathBuf> {
    if begin.scope != RunScope::Machine || !begin.install_dir_created {
        return Vec::new();
    }
    let mut dir = roots.install_dir();
    for _ in 0..begin.parents_created {
        // 往上一層之後沒有上層資料夾，代表到了磁碟機根目錄，不處理它。
        if !dir.pop() || dir.parent().is_none() {
            break;
        }
        match delete_empty_dir(&dir) {
            Outcome::Done | Outcome::Skipped(_) => {}
            // 裡面還有其他內容，例如其他 App 也安裝在這裡。這是正常情況。
            Outcome::Kept(_) => break,
            Outcome::Refused(_) | Outcome::Failed(_) => return vec![dir],
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests;
