//! 升級的收尾（任務單 059，ADR-0013 第 3 點「完成之後」）。
//!
//! 升級 commit 之後，被取代或移除的舊檔還留在備份暫存資料夾 `<安裝目錄>\.dew-<run>\` 裡。
//! 收尾依序做三件事：
//! 1. 處理每個備份：沒改過的刪掉，使用者改過的改名搬回原本的資料夾。
//! 2. 刪除日誌裡 `create_dir` 記過、現在已經是空的資料夾，由深到淺。
//! 3. 刪除備份暫存資料夾。
//!
//! 收尾不另外記日誌。每一步都依照磁碟的現況和日誌的內容重新計算，所以收尾中途當機之後再執行一次，
//! 結果會相同。收尾的失敗一律只留下項目並記一則警告，不會讓升級失敗，也不會觸發回滾。

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fmt::Display;
use std::fs;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
use windows::core::HSTRING;

use super::{Hooks, InstallError};
use crate::journal::{Op, Run};
use crate::ops::files::{Recorded, crc_of};
use crate::product::BACKUP_PREFIX;
use crate::roots::{AllowedRoots, backup_dir_name};
use crate::undo::{Outcome, Why, delete_empty_dir, delete_file};

/// 同一個檔案名稱最多試到第幾個編號。
const MAX_BESIDE: u32 = 99;

/// 收尾的結果。
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Finished {
    /// 改過、已經改名搬回原資料夾的檔案（新的路徑）。
    pub kept_beside: Vec<PathBuf>,
    /// 留在備份暫存資料夾裡的東西：刪不掉的檔案或資料夾，以及名稱試到 99 仍然撞名的檔案。
    pub left_behind: Vec<PathBuf>,
    /// 給使用者看的警告，每個留下的項目一則。
    pub warnings: Vec<String>,
}

/// 收尾進行中的狀態：結果，加上記錄用的 `log`。
struct Work<'a> {
    out: Finished,
    log: &'a mut dyn FnMut(&str),
}

impl Work<'_> {
    /// 這個項目沒有處理，留在原處，記一則警告。
    fn left(&mut self, path: &Path, why: impl Display) {
        let msg = format!("收尾時沒有處理「{}」：{why}", path.display());
        (self.log)(&msg);
        self.out.left_behind.push(path.to_path_buf());
        self.out.warnings.push(msg);
    }
}

/// 測試停靠點：只有模擬當機（`crash`）時，指定的停靠點才會回傳錯誤。
fn gate(hooks: &Hooks, name: &'static str, n: usize) -> Result<(), InstallError> {
    #[cfg(test)]
    if super::crashing(hooks)
        && (hooks.fail_point == Some(name) || hooks.fail_nth == Some((name, n)))
    {
        return Err(super::step_msg(name, format!("測試在第 {n} 個故意當機")));
    }
    let _ = (hooks, name, n);
    Ok(())
}

/// 收尾：處理日誌裡每一個有效的段留下的備份，再刪除用不到的空資料夾與備份暫存資料夾。
/// 只有測試模擬當機時才會回傳錯誤。
///
/// `runs` 是日誌讀回來的全部的段，這裡只取已經 commit 而且沒有 `abort` 的段。
/// 警告同時用 `log` 記下來，並放進回傳的 [`Finished::warnings`]。
///
/// 測試停靠點（第 n 個從 0 數）：`finish_backup`（每個備份項目一次）、`finish_dir`（每個存在的
/// 空資料夾候選一次）、`finish_backup_dir`（每個存在的備份暫存資料夾一次）。
pub(super) fn finish(
    runs: &[Run],
    roots: &AllowedRoots,
    hooks: &Hooks,
    log: &mut dyn FnMut(&str),
) -> Result<Finished, InstallError> {
    let valid: Vec<Run> = runs
        .iter()
        .filter(|r| r.committed && !r.aborted)
        .cloned()
        .collect();
    let mut w = Work {
        out: Finished::default(),
        log,
    };

    // 第 1 步：處理每個備份。
    let mut n = 0;
    for (k, run) in valid.iter().enumerate() {
        // 第 k 段開始之前，每個檔案應該有的大小與 CRC。
        let before = Recorded::from_runs(&valid[..k]);
        // 第 k 段的舊版本：第 k 段之前最後一個有效的段的版本。
        let old_version = k
            .checked_sub(1)
            .map(|i| valid[i].begin.app_version.as_str());
        for op in &run.ops {
            let (Op::ReplaceFile { path, backup, .. } | Op::RemoveFile { path, backup }) = op
            else {
                continue;
            };
            let job = Job {
                op,
                path,
                backup,
                run,
                before: &before,
                old_version,
                roots,
            };
            backup_one(&mut w, &job);
            gate(hooks, "finish_backup", n)?;
            n += 1;
        }
    }

    // 第 2 步：刪除用不到的空資料夾。
    let mut seen = HashSet::new();
    let mut dirs: Vec<&Path> = Vec::new();
    for run in &valid {
        for op in &run.ops {
            let Op::CreateDir { path } = op else {
                continue;
            };
            if is_backup_dir(path, &run.begin.install_dir, roots) || !seen.insert(path_key(path)) {
                continue;
            }
            dirs.push(path);
        }
    }
    // 由深到淺：先刪裡面的，外面的才會變空。排序是穩定的，同一層維持日誌的順序。
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    let mut n = 0;
    for dir in dirs {
        if remove_empty_dir(&mut w, dir, roots, true) {
            gate(hooks, "finish_dir", n)?;
            n += 1;
        }
    }

    // 第 3 步：刪除備份暫存資料夾。
    let mut n = 0;
    for run in &valid {
        let dir = run.begin.install_dir.join(backup_dir_name(&run.id));
        if remove_empty_dir(&mut w, &dir, roots, false) {
            gate(hooks, "finish_backup_dir", n)?;
            n += 1;
        }
    }
    Ok(w.out)
}

/// 處理一個備份所需要的資料。
struct Job<'a> {
    op: &'a Op,
    /// 備份對應的原本路徑。
    path: &'a Path,
    backup: &'a Path,
    /// 備份所在的段。
    run: &'a Run,
    /// 這一段之前的記錄。
    before: &'a Recorded,
    /// 這一段的舊版本，第一個有效的段沒有。
    old_version: Option<&'a str>,
    roots: &'a AllowedRoots,
}

/// 處理一個備份：已經不在就跳過，沒改過就刪，改過就改名搬回原本的資料夾。
/// 任何失敗都只是留在原處並記一則警告。
fn backup_one(w: &mut Work, job: &Job) {
    let backup = job.backup;
    let meta = match fs::symlink_metadata(backup) {
        // 已經處理過，或是這一段根本沒有搬走這個檔案。
        Err(e) if e.kind() == io::ErrorKind::NotFound => return,
        Err(e) => return w.left(backup, e),
        Ok(m) => m,
    };
    if let Err(r) = job.roots.check_backup(backup, &job.run.id) {
        return w.left(backup, r);
    }
    if !meta.is_file() {
        return w.left(backup, "不是一般檔案");
    }
    let keep = match should_keep(job.op, meta.len(), backup, job.before, job.roots) {
        Ok(keep) => keep,
        Err(e) => return w.left(backup, format!("無法比對內容：{e}")),
    };
    if !keep {
        match delete_file(backup, None) {
            // 剛好在這時被別人刪掉，也算處理完了。
            Outcome::Done | Outcome::Skipped(Why::NotFound) => {}
            other => w.left(backup, other),
        }
        return;
    }
    keep_beside(w, job);
}

/// 這個備份是使用者改過的（要留在旁邊），還是可以刪除。
/// `before` 是第 k 段之前的記錄。
///
/// 規則依序如下，先符合的先決定：
/// 1. 原本的路徑在解除安裝資料夾裡（`uninstall.exe`、`icon.png`），或是開始功能表的捷徑：一律刪除。
/// 2. 備份的大小與 CRC 跟 `before` 記的一樣：沒有改過，刪除。
/// 3. 這個項目是 `replace_file`，而且備份跟新版的大小與 CRC 一樣：刪除。
/// 4. 其他情況：使用者改過，要留在旁邊。
///
/// 大小不同時不讀檔，只有大小相同時才讀整個檔案算 CRC。
pub(super) fn should_keep(
    op: &Op,
    backup_len: u64,
    backup: &Path,
    before: &Recorded,
    roots: &AllowedRoots,
) -> io::Result<bool> {
    let (Op::ReplaceFile { path, .. } | Op::RemoveFile { path, .. }) = op else {
        return Err(io::Error::other("不是備份的項目"));
    };
    if roots.check_in_uninstall_dir(path).is_ok() {
        return Ok(false);
    }
    // 捷徑沒有記錄 CRC，備份一律刪除，不改名留在開始功能表。
    if matches!(op, Op::RemoveFile { .. }) && roots.check_shortcut(path).is_ok() {
        return Ok(false);
    }
    // 兩條規則都要比 CRC，所以算過一次就記起來。
    let mut crc: Option<u32> = None;
    let mut same_as = |size: u64, want: u32| -> io::Result<bool> {
        if backup_len != size {
            return Ok(false);
        }
        let actual = match crc {
            Some(c) => c,
            None => {
                let c = crc_of(backup).map_err(|e| io::Error::other(e.to_string()))?;
                crc = Some(c);
                c
            }
        };
        Ok(actual == want)
    };
    if let Some(Some((size, want))) = before.last(path)
        && same_as(size, want)?
    {
        return Ok(false);
    }
    if let Op::ReplaceFile { size, crc32, .. } = op
        && same_as(*size, *crc32)?
    {
        return Ok(false);
    }
    Ok(true)
}

/// 把使用者改過的備份改名搬回原本的資料夾。名稱從 1 試到 99，已經有東西的名稱不蓋掉。
fn keep_beside(w: &mut Work, job: &Job) {
    let backup = job.backup;
    let Some(version) = job.old_version else {
        return w.left(backup, "找不到這一段的舊版本，無法取名");
    };
    let (Some(parent), Some(name)) = (job.path.parent(), job.path.file_name()) else {
        return w.left(backup, "原本的路徑沒有檔名");
    };
    for n in 1..=MAX_BESIDE {
        let target = parent.join(beside_name(name, version, n));
        match fs::symlink_metadata(&target) {
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return w.left(backup, e),
        }
        if let Err(r) = job.roots.check_in_install_dir(&target) {
            return w.left(backup, r);
        }
        match rename_new(backup, &target) {
            Ok(()) => {
                w.out.kept_beside.push(target);
                return;
            }
            // 檢查之後才有人建了同名的東西，換下一個編號。
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return w.left(backup, e),
        }
    }
    w.left(
        backup,
        format!("名稱 {MAX_BESIDE} 個都已經被使用，無法搬回原本的資料夾"),
    );
}

/// `<檔名> (<舊版本>)<副檔名>`，第 n 個（n ≥ 2）在括號後面加「 n」。
///
/// 只在最後一個點切開檔名與副檔名。點在第一個字元，或檔名沒有點時，視為沒有副檔名。
/// 版本號中的 `\ / : * ? " < > |` 與控制字元換成 `_`。
pub(super) fn beside_name(file_name: &OsStr, old_version: &str, n: u32) -> OsString {
    let name: Vec<u16> = file_name.encode_wide().collect();
    let dot = u16::from(b'.');
    let split = match name.iter().rposition(|&u| u == dot) {
        Some(0) | None => name.len(),
        Some(i) => i,
    };
    let version: String = old_version
        .chars()
        .map(|c| {
            if c.is_control() || "\\/:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut tail = format!(" ({version})");
    if n >= 2 {
        tail.push_str(&format!(" {n}"));
    }
    let mut out = name[..split].to_vec();
    out.extend(tail.encode_utf16());
    out.extend_from_slice(&name[split..]);
    OsString::from_wide(&out)
}

/// 把 `from` 改名成 `to`，`to` 已經有東西就失敗（`AlreadyExists`），不會蓋掉。
/// `std::fs::rename` 在 Windows 上會取代已經存在的檔案，所以這裡直接呼叫 `MoveFileExW`。
/// 沒有 `MOVEFILE_COPY_ALLOWED`，跨磁碟機時失敗，不會複製。
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let from = HSTRING::from(from.as_os_str());
    let to = HSTRING::from(to.as_os_str());
    // SAFETY: 兩個字串都是 HSTRING，在呼叫期間有效而且以 0 結尾。
    unsafe { MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)) }.map_err(|e| {
        let hr = e.code().0 as u32;
        if hr & 0xFFFF_0000 == 0x8007_0000 {
            io::Error::from_raw_os_error((hr & 0xFFFF) as i32)
        } else {
            io::Error::other(e)
        }
    })
}

/// 刪除一個空資料夾。回傳這個資料夾是不是存在（不存在就什麼都沒做，也不算一個停靠點）。
/// 資料夾不是空的時，`not_empty_is_normal` 為真就不記警告（使用者放了東西的資料夾本來就不刪），
/// 否則和其他失敗一樣留下並記一則警告。
fn remove_empty_dir(
    w: &mut Work,
    dir: &Path,
    roots: &AllowedRoots,
    not_empty_is_normal: bool,
) -> bool {
    match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return false,
        Err(e) => {
            w.left(dir, e);
            return true;
        }
        Ok(_) => {}
    }
    if let Err(r) = roots.check_in_install_dir(dir) {
        w.left(dir, r);
        return true;
    }
    match delete_empty_dir(dir) {
        Outcome::Done | Outcome::Skipped(_) => {}
        Outcome::Kept(Why::NotEmpty | Why::WrongKind) if not_empty_is_normal => {}
        other => w.left(dir, other),
    }
    true
}

/// 這個路徑是不是備份暫存資料夾本身：安裝目錄直接一層、名稱以 [`BACKUP_PREFIX`] 開頭。
fn is_backup_dir(path: &Path, run_install_dir: &Path, roots: &AllowedRoots) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let parent = path_key(parent);
    let in_install_dir =
        parent == path_key(run_install_dir) || parent == path_key(&roots.install_dir());
    let prefixed = path.file_name().is_some_and(|n| {
        n.to_string_lossy()
            .to_lowercase()
            .starts_with(BACKUP_PREFIX)
    });
    in_install_dir && prefixed
}

/// 比對路徑用的鍵：`/` 當 `\`、不分大小寫。
fn path_key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}
