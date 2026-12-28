//! 解除安裝核心（任務單 013）：照日誌拆掉一次已經裝好的安裝，最後說留下了什麼。
//!
//! 這裡不管自我刪除（014、015）和畫面。呼叫 [`uninstall`] 的時候，解除安裝資料夾裡的
//! uninstall.exe 不能是正在跑的那支（015 會先把自己交給暫存資料夾裡的副本），這裡把它當
//! 一般檔案刪。例外是 [`uninstall_running`]（任務單 097）：整台電腦範圍的寫檔程式就是那支
//! uninstall.exe，所以它拆完本體之後先把自己改名搬走，再拆入口。
//!
//! 程式還開著（任務單 024）：
//! - 動手前先問 Windows 哪些程式開著會被刪的檔案（`in_use`），有的話什麼都不動，回 `InUse`。
//! - 順序：不是單純倒著拆。分兩段，先倒著拆「本體」（安裝資料夾裡的東西、捷徑），
//!   本體全部拆乾淨了，才倒著拆「入口」：「設定 → 應用程式」的機碼和解除安裝資料夾裡的
//!   uninstall.exe。檢查完才被開起來、本體拆不掉的話，入口還在，使用者結束程式後
//!   還找得到地方再拆一次。安裝失敗的回滾（`undo` 的 Rollback）順序不變。
//!
//! 做到一半當掉（ADR-0007 的最後一題）：不加標記。還原跑兩次沒問題，日誌最後才刪，
//! 重跑就會接著拆完。拆到入口、機碼拿掉之後才當掉的話，「設定 → 應用程式」找不到它，
//! 由安裝檔處理：解除安裝資料夾裡有已 commit 的日誌、機碼不在 → 先呼叫這裡收完再裝。
//! 改成兩段之後這條規則還是對的：機碼只會在本體拆完之後才消失。
//!
//! 更新時放在解除安裝資料夾裡的備份（ADR-0019 第 6 節）如果收尾沒有刪除，解除安裝資料夾
//! 就無法移除，所以在刪日誌之前依照日誌逐一刪除（[`remove_side_backups`]）。
//!
//! 好幾段日誌（任務單 054、ADR-0013）：升級、重裝、降版會在同一份日誌後面接新的段。
//! 已經回滾完的段（`abort`）跳過，剩下的每一段都要已經 commit，而且是同一個程式
//! 裝在同一個地方，不然當日誌壞掉、什麼都不動（[`installed`]）。拆的時候倒著退全部的段；
//! 「本體」「入口」的分法照舊，只是涵蓋全部的段。

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::busy::{BusyApp, joined_names};
use crate::env::Env;
use crate::install::UNINSTALL_EXE;
use crate::journal::{self, JournalError, Op, Run};
use crate::ops::remove::delete_file;
use crate::pending;
use crate::roots::{AllowedRoots, Reject, Rule};
use crate::self_delete;
use crate::undo::{
    Item, Mode, Outcome, Report, Why, remove_install_dir_if_ours, remove_parents_if_ours,
    remove_uninstall_dir_if_empty, undo,
};

pub(crate) mod in_use;
pub mod recycle;
pub mod shell_bin;
#[cfg(test)]
mod tests;

/// 拆完了（可能留下使用者的東西）。
#[derive(Debug)]
pub struct UninstallReport {
    /// 005 的還原報告，全部項目。
    pub report: Report,
    /// 使用者改過、所以留下來的檔案。
    pub kept_files: Vec<PathBuf>,
    /// 裡面還有東西、所以留下來的資料夾（含安裝目錄本身）。
    pub kept_dirs: Vec<PathBuf>,
    /// 可以移到資源回收筒的保留檔案（任務單 184）。只有解除安裝成功，而且至少有一個可以
    /// 處理的檔案時才有。用 `Box` 是為了讓含有這份報告的錯誤型別維持小的大小。
    pub leftovers: Option<Box<recycle::Leftovers>>,
}

#[derive(Debug)]
pub enum UninstallError {
    /// 日誌不存在（已經拆過了，或根本沒裝）。
    NoJournal(PathBuf),
    /// 日誌讀不懂。
    Journal(JournalError),
    /// 日誌的內容或位置不對，為了安全不動。
    Mismatch(String),
    /// 允許的根不放行。
    Roots(Reject),
    /// 有程式開著會被刪的檔案。什麼都沒動，結束那些程式後再拆一次。
    InUse(Vec<BusyApp>),
    /// 有項目沒拆掉（`Refused`、`Failed`）：日誌留著，重跑會接著拆。
    Incomplete(UninstallReport),
    /// 項目都拆了，但收尾（刪日誌、刪資料夾）失敗：日誌如果還在，重跑會接著收。
    Cleanup(String),
    /// 本體拆完了，但正在執行的解除安裝程式搬不走：入口和日誌都還在，重跑會接著拆。
    MoveAway(io::Error),
}

impl fmt::Display for UninstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoJournal(p) => write!(f, "找不到解除安裝紀錄：{}", p.display()),
            Self::Journal(e) => write!(f, "解除安裝紀錄讀不懂，為了安全先不動：{e}"),
            Self::Mismatch(why) => write!(f, "解除安裝紀錄對不起來，為了安全先不動：{why}"),
            Self::Roots(r) => write!(f, "解除安裝紀錄指到不被允許的位置：{r}"),
            Self::InUse(apps) => write!(
                f,
                "這些程式開著要刪的檔案，什麼都沒動：{}",
                joined_names(apps)
            ),
            Self::Incomplete(r) => write!(
                f,
                "有 {} 項沒拆掉（例如檔案正在使用），再執行一次解除安裝會接著拆",
                r.report.problems().count()
            ),
            Self::Cleanup(why) => write!(f, "都拆完了，但收尾失敗：{why}"),
            Self::MoveAway(e) => write!(
                f,
                "無法移走正在執行的解除安裝程式：{e}。再執行一次解除安裝會接著拆"
            ),
        }
    }
}

impl std::error::Error for UninstallError {}

/// 只有測試才有欄位：模擬拆到一半被殺掉、檢查完才被鎖住。
#[derive(Default)]
struct Hooks {
    /// 照實際拆的順序（本體倒著、再入口倒著）只拆前 N 項，然後什麼都不收、直接回錯誤。
    #[cfg(test)]
    stop_after: Option<usize>,
    /// 跳過「有沒有程式開著」的檢查：模擬檢查完到真的刪之間才被開起來。
    #[cfg(test)]
    skip_in_use_check: bool,
}

/// 倒數之前先問一次：有沒有程式開著會被刪的檔案（沒有就空的）。
///
/// 只讀日誌、只問 Windows，不碰任何檔案和登錄表。讀不懂日誌或問不到就當沒有，
/// 交給真的拆時 [`uninstall`] 的檢查（那裡也會擋讀不懂的日誌）。
pub fn in_use_now(journal_path: &Path) -> Vec<BusyApp> {
    in_use::who_uses(&files_in_use_check(journal_path)).unwrap_or_default()
}

/// 解除安裝會刪除、所以要檢查的檔案。無法讀取日誌時是空的。只讀取資料，不寫入任何東西。
pub fn files_in_use_check(journal_path: &Path) -> Vec<PathBuf> {
    let Ok(runs) = journal::read(journal_path) else {
        return Vec::new();
    };
    if !journal::is_finished(&runs) {
        return Vec::new();
    }
    let live: Vec<Run> = journal::live_runs(&runs).cloned().collect();
    files_to_check(&live)
}

/// 無訊息模式在結束程式之前使用的檔案清單。先做解除安裝核心的檢查，日誌不屬於這次的安裝時
/// 傳回錯誤。清單不含 `exe` 本身，也不含允許的根以外的路徑。只讀取資料，不寫入任何東西。
///
/// 解除安裝核心之後仍然會重新檢查一次，因為等待程式結束的期間日誌可能改變。
pub fn checked_files(
    env: &Env,
    journal_path: &Path,
    exe: &Path,
) -> Result<Vec<PathBuf>, UninstallError> {
    let Installed { runs, roots } = open_checked(env, journal_path, Some(exe))?;
    let mut files = files_to_check(&runs);
    files.retain(|f| {
        !f.as_os_str().eq_ignore_ascii_case(exe.as_os_str()) && roots.check_path(f).is_ok()
    });
    Ok(files)
}

/// 日誌裡要拆的那幾段，和以最後一段建的允許的根（任務單 054）。
pub struct Installed {
    /// 跳過已經回滾完的段，照日誌順序，至少一段，每一段都已經 commit。
    /// 安裝目錄是不是這次建的只看第一段；安裝目錄、名稱、版本以最後一段為準
    /// （每一段都 commit 了，所以最後一段就是 `last_committed`）。
    pub runs: Vec<Run>,
    pub roots: AllowedRoots,
}

/// 從讀出來的日誌挑出要拆的段，並檢查它們是同一次安裝：同一個 App ID、同一個安裝目錄。
/// 有一段沒 commit 就擋下來，那段要先由安裝檔照 ADR-0007 收。
pub fn installed(env: &Env, runs: &[Run]) -> Result<Installed, UninstallError> {
    let runs: Vec<Run> = journal::live_runs(runs).cloned().collect();
    let Some(last) = runs.last() else {
        return Err(UninstallError::Mismatch("紀錄裡沒有裝好的安裝".into()));
    };
    if runs.iter().any(|r| !r.committed) {
        return Err(UninstallError::Mismatch(
            "上次安裝沒有完成，請重新執行安裝檔，它會先收拾".into(),
        ));
    }
    let roots = AllowedRoots::for_run(env, &last.begin.install_dir, &last.begin.app_id)
        .map_err(UninstallError::Roots)?;
    for (i, r) in runs.iter().enumerate() {
        if r.begin.app_id != last.begin.app_id {
            return Err(UninstallError::Mismatch(format!(
                "第 {} 段的 App ID 跟最後一段不一樣",
                i + 1
            )));
        }
        // 比對用允許的根的正規化規則（不分大小寫）；順便擋路上的重新導向點。
        roots
            .check_is_install_dir(&r.begin.install_dir)
            .map_err(|e| match e.rule {
                Rule::OutsideRoots => UninstallError::Mismatch(format!(
                    "第 {} 段的安裝目錄 {} 跟最後一段不一樣",
                    i + 1,
                    r.begin.install_dir.display()
                )),
                _ => UninstallError::Roots(e),
            })?;
    }
    Ok(Installed { runs, roots })
}

/// 照 `journal` 解除安裝。`journal` 必須是這個程式的解除安裝資料夾裡的日誌。
pub fn uninstall(env: &Env, journal: &Path) -> Result<UninstallReport, UninstallError> {
    uninstall_with(env, journal, &Hooks::default(), None)
}

/// 由解除安裝資料夾裡正在執行的 `exe` 自己解除安裝（整台電腦範圍的寫檔程式，任務單 097）。
/// 與 [`uninstall`] 的差別是拆完本體之後，先把 `exe` 改名搬走，再拆入口。
pub fn uninstall_running(
    env: &Env,
    journal: &Path,
    exe: &Path,
    log: &mut dyn FnMut(&str),
) -> Result<UninstallReport, UninstallError> {
    let running = Running { exe, log };
    uninstall_with(env, journal, &Hooks::default(), Some(running))
}

/// [`uninstall_running`] 才有的資料。
struct Running<'a> {
    /// 正在執行的解除安裝程式。
    exe: &'a Path,
    log: &'a mut dyn FnMut(&str),
}

/// 解除安裝的第 1 到第 3 步：讀日誌、挑出要拆的段，並檢查日誌和 `exe` 的位置。只讀取資料，
/// 不寫入任何東西。`exe` 是正在執行的解除安裝程式，不是由它自己拆的時候是 `None`。
fn open_checked(
    env: &Env,
    journal_path: &Path,
    exe: Option<&Path>,
) -> Result<Installed, UninstallError> {
    // 1. 讀日誌：跳過回滾完的段，剩下的每一段都 commit 了，而且是同一次安裝。
    match fs::symlink_metadata(journal_path) {
        Ok(m) if m.is_file() => {}
        Ok(_) => {
            return Err(UninstallError::Mismatch(format!(
                "{} 不是一般檔案",
                journal_path.display()
            )));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(UninstallError::NoJournal(journal_path.to_path_buf()));
        }
        Err(e) => return Err(UninstallError::Journal(JournalError::Io(e))),
    }
    let runs = journal::read(journal_path).map_err(UninstallError::Journal)?;

    // 2、3. 允許的根（以最後一段為準）；日誌必須就在這個程式的解除安裝資料夾裡（防止有人把
    //       uninstall.exe 和一份改過的日誌搬到別的地方跑）。比對用允許的根的正規化規則，
    //       不分大小寫、擋重新導向點。
    let Installed { runs, roots } = installed(env, &runs)?;
    roots
        .check_in_uninstall_dir(journal_path)
        .map_err(UninstallError::Roots)?;
    let is_journal = journal_path
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(journal::FILE_NAME));
    if !is_journal {
        return Err(UninstallError::Mismatch(format!(
            "{} 不是解除安裝紀錄",
            journal_path.display()
        )));
    }
    // 自己拆的時候，搬走的一定要是這個程式的解除安裝程式。
    if let Some(exe) = exe {
        roots
            .check_in_uninstall_dir(exe)
            .map_err(UninstallError::Roots)?;
        let is_uninstaller = exe
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(UNINSTALL_EXE));
        if !is_uninstaller {
            return Err(UninstallError::Mismatch(format!(
                "{} 不是解除安裝程式",
                exe.display()
            )));
        }
    }

    Ok(Installed { runs, roots })
}

fn uninstall_with(
    env: &Env,
    journal_path: &Path,
    hooks: &Hooks,
    mut running: Option<Running<'_>>,
) -> Result<UninstallReport, UninstallError> {
    // 1 到 3. 讀日誌並檢查（見 `open_checked`）。
    let exe = running.as_ref().map(|r| r.exe);
    let Installed { runs, roots } = open_checked(env, journal_path, exe)?;

    // 4. 有程式開著會被刪的檔案：什麼都不動。
    //    問不到（Restart Manager 自己失敗）就照常拆：入口最後才拆，拆不掉也還能再拆一次。
    #[cfg(test)]
    let check = !hooks.skip_in_use_check;
    #[cfg(not(test))]
    let check = true;
    if check {
        let mut files = files_to_check(&runs);
        // 不排除的話，Windows 會回報寫檔程式自己正在使用這個檔案。
        if let Some(r) = &running {
            files.retain(|f| !f.as_os_str().eq_ignore_ascii_case(r.exe.as_os_str()));
        }
        if let Ok(apps) = in_use::who_uses(&files)
            && !apps.is_empty()
        {
            return Err(UninstallError::InUse(apps));
        }
    }

    // 5. 拆：先本體，本體乾淨了才拆入口。
    let (body, entry) = split(&runs, &roots);
    #[cfg(test)]
    if let Some(n) = hooks.stop_after {
        // 實際的順序是 body 倒著（段倒著、段裡的項目也倒著）、再 entry 倒著；
        // 照這個順序一項一項做前 n 項（還原要知道每一項是哪一段的）。
        let order = body.iter().rev().chain(entry.iter().rev()).flat_map(|r| {
            r.ops.iter().rev().map(move |op| Run {
                ops: vec![op.clone()],
                ..r.clone()
            })
        });
        for one in order.take(n) {
            let _ = undo(&[one], Mode::Uninstall, &roots);
        }
        return Err(UninstallError::Cleanup("測試用的當機".into()));
    }
    let _ = hooks;
    let mut report = undo(&body, Mode::Uninstall, &roots);
    let mut moved = None;
    if report.is_clean() {
        // 正在執行的 exe 刪不掉，先搬走。搬不走時入口還沒動。
        if let Some(r) = &running {
            moved = Some(self_delete::move_away(env, r.exe).map_err(UninstallError::MoveAway)?);
        }
        report
            .items
            .extend(undo(&entry, Mode::Uninstall, &roots).items);
        report.items.extend(remove_side_backups(&runs, &roots));
    }
    if let (Some(moved), Some(r)) = (&moved, running.as_mut()) {
        if !report.is_clean() {
            // 放回原位，使用者才能再解除安裝一次。
            if let Err(e) = self_delete::put_back(moved) {
                (r.log)(&format!("無法把解除安裝程式放回原位：{e}"));
            }
        } else if let Err(e) = self_delete::delete_on_reboot(env, moved) {
            (r.log)(&format!("無法登記重新開機時刪除：{e}"));
        }
    }

    let mut kept_files = Vec::new();
    let mut kept_dirs = Vec::new();
    // 好幾段都記了同一個檔案的話（後面的段取代前面的），留下時每一段都會回報一次：只列一次。
    let push = |list: &mut Vec<PathBuf>, p: &Path| {
        if !list.iter().any(|x| x == p) {
            list.push(p.to_path_buf());
        }
    };
    for item in &report.items {
        match &item.outcome {
            Outcome::Kept(Why::Modified) => {
                if let Some((path, _, _)) = item.op.written() {
                    push(&mut kept_files, path);
                }
            }
            Outcome::Kept(Why::NotEmpty) => {
                if let Op::CreateDir { path } = &item.op {
                    push(&mut kept_dirs, path);
                }
            }
            _ => {}
        }
    }
    if !report.is_clean() {
        // 有沒拆掉的：日誌留著（本體沒拆乾淨的話，入口也還在）。
        return Err(UninstallError::Incomplete(UninstallReport {
            report,
            kept_files,
            kept_dirs,
            leftovers: None,
        }));
    }

    // 6. 收尾：刪日誌 → 安裝目錄（第一段建的、而且空了）→ 未完成標記 → 解除安裝資料夾（空了）。
    //    未完成標記在解除安裝資料夾裡（ADR-0016），所以要先刪標記，資料夾才會空。
    //    能走到這裡，標記只可能是已 commit 的安裝沒來得及刪的，或升級剛寫完標記就停了，
    //    兩種情況下解除安裝都會拆掉全部的東西，標記已經沒有用處。
    //    「是不是我們建的」只看第一段：後面的段裝的時候目錄早就在了。
    fs::remove_file(journal_path)
        .map_err(|e| UninstallError::Cleanup(format!("刪解除安裝紀錄失敗：{e}")))?;
    let first = &runs[0].begin;
    match remove_install_dir_if_ours(first, &roots) {
        Outcome::Kept(Why::NotEmpty) => push(&mut kept_dirs, &first.install_dir),
        Outcome::Done | Outcome::Skipped(_) => {
            // 沒有刪除的上層資料夾列入保留的資料夾，解除安裝仍然算成功。
            for parent in remove_parents_if_ours(first, &roots) {
                push(&mut kept_dirs, &parent);
            }
        }
        o if o.is_problem() => {
            return Err(UninstallError::Cleanup(format!(
                "安裝資料夾 {}：{o}",
                first.install_dir.display()
            )));
        }
        _ => {}
    }
    pending::remove_in(&roots.uninstall_dir())
        .map_err(|e| UninstallError::Cleanup(format!("刪未完成標記失敗：{e}")))?;
    match remove_uninstall_dir_if_empty(&roots) {
        Outcome::Done | Outcome::Skipped(_) => {}
        o => {
            return Err(UninstallError::Cleanup(format!(
                "解除安裝資料夾 {}：{o}",
                roots.uninstall_dir().display()
            )));
        }
    }

    // 7. 收尾全部完成之後，記錄保留的檔案。記錄不到不影響解除安裝的結果。
    let dirs = runs
        .iter()
        .flat_map(|r| &r.ops)
        .filter_map(|op| match op {
            Op::CreateDir { path } => Some(path.clone()),
            _ => None,
        })
        .collect();
    let leftovers = recycle::Leftovers::capture(&kept_files, dirs, first, roots).map(Box::new);

    Ok(UninstallReport {
        report,
        kept_files,
        kept_dirs,
        leftovers,
    })
}

/// 刪除日誌列出、放在解除安裝資料夾裡的備份。`runs` 是已經 commit 的段（[`installed`] 的結果）。
/// 只刪日誌裡記的路徑，而且該項目要通過允許的根檢查。備份不存在時略過；沒有通過檢查的項目
/// 在還原時已經回報，這裡不再處理。
fn remove_side_backups(runs: &[Run], roots: &AllowedRoots) -> Vec<Item> {
    let mut items = Vec::new();
    for run in runs {
        for op in &run.ops {
            let Some((_, backup)) = op.moved_aside() else {
                continue;
            };
            if roots.check_in_uninstall_dir(backup).is_err() || roots.check_op(op, &run.id).is_err()
            {
                continue;
            }
            match delete_file(backup, None) {
                Outcome::Skipped(Why::NotFound) => {}
                outcome => items.push(Item {
                    run: run.id.clone(),
                    op: op.clone(),
                    outcome,
                }),
            }
        }
    }
    items
}

/// 把每一段的項目分成「本體」和「入口」，各自照日誌順序（段的順序也不變）。
///
/// 入口是使用者拿來再解除安裝一次的東西：解除安裝資料夾裡的檔案（uninstall.exe）、
/// 「設定 → 應用程式」的機碼（本身、它底下的、以及為了它才建的上層）。其他都是本體。
fn split(runs: &[Run], roots: &AllowedRoots) -> (Vec<Run>, Vec<Run>) {
    let key = roots.uninstall_key().to_ascii_lowercase();
    let is_entry = |op: &Op| match op {
        Op::CreateFile { path, .. }
        | Op::CreateDir { path }
        | Op::ReplaceFile { path, .. }
        | Op::RemoveFile { path, .. } => roots.check_in_uninstall_dir(path).is_ok(),
        Op::RegCreateKey { key: k, .. } | Op::RegSetValue { key: k, .. } => {
            let k = k.to_ascii_lowercase();
            k == key || key.starts_with(&format!("{k}\\")) || k.starts_with(&format!("{key}\\"))
        }
        Op::CreateShortcut { .. }
        | Op::AddPathEntry { .. }
        | Op::RemovePathEntry { .. }
        | Op::CreateDesktopShortcut { .. }
        | Op::RemoveDesktopShortcut { .. }
        | Op::AddFileType { .. }
        | Op::RemoveFileType { .. }
        | Op::AddAppCommand { .. }
        | Op::RemoveAppCommand { .. }
        | Op::AddSupportedType { .. }
        | Op::RemoveSupportedType { .. } => false,
    };
    let part = |keep: &dyn Fn(&Op) -> bool| -> Vec<Run> {
        runs.iter()
            .map(|r| Run {
                ops: r.ops.iter().filter(|op| keep(op)).cloned().collect(),
                ..r.clone()
            })
            .collect()
    };
    (part(&|op| !is_entry(op)), part(&is_entry))
}

/// 要問「有沒有程式開著」的檔案：每一段日誌裡建的、取代的檔案，現在還在的全部（同一個只列一次）。
/// 被改過、會留下的也要問：要比對內容才知道該不該留，別的程式獨佔開著的話連比對都打不開。
fn files_to_check(runs: &[Run]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    for op in runs.iter().flat_map(|r| &r.ops) {
        if let Some((path, _, _)) = op.written()
            && !files.iter().any(|f| f == path)
            && fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
        {
            files.push(path.to_path_buf());
        }
    }
    files
}
