//! 解除安裝核心（任務單 013）：照日誌拆掉一次已經裝好的安裝，最後說留下了什麼。
//!
//! 這裡不管自我刪除（014、015）和畫面。呼叫的時候，解除安裝資料夾裡的 uninstall.exe
//! 不能是正在跑的那支（015 會先把自己交給暫存資料夾裡的副本），這裡把它當一般檔案刪。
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

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::env::Env;
use crate::journal::{self, JournalError, Op, Run};
use crate::roots::{AllowedRoots, Reject};
use crate::undo::{
    Mode, Outcome, Report, Why, remove_install_dir_if_ours, remove_uninstall_dir_if_empty, undo,
};

mod in_use;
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
    /// 有程式開著會被刪的檔案（程式名稱）。什麼都沒動，結束那些程式後再拆一次。
    InUse(Vec<String>),
    /// 有項目沒拆掉（`Refused`、`Failed`）：日誌留著，重跑會接著拆。
    Incomplete(UninstallReport),
    /// 項目都拆了，但收尾（刪日誌、刪資料夾）失敗：日誌如果還在，重跑會接著收。
    Cleanup(String),
}

impl fmt::Display for UninstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoJournal(p) => write!(f, "找不到解除安裝紀錄：{}", p.display()),
            Self::Journal(e) => write!(f, "解除安裝紀錄讀不懂，為了安全先不動：{e}"),
            Self::Mismatch(why) => write!(f, "解除安裝紀錄對不起來，為了安全先不動：{why}"),
            Self::Roots(r) => write!(f, "解除安裝紀錄指到不被允許的位置：{r}"),
            Self::InUse(names) => write!(
                f,
                "這些程式開著要刪的檔案，什麼都沒動：{}",
                names.join("、")
            ),
            Self::Incomplete(r) => write!(
                f,
                "有 {} 項沒拆掉（例如檔案正在使用），再執行一次解除安裝會接著拆",
                r.report.problems().count()
            ),
            Self::Cleanup(why) => write!(f, "都拆完了，但收尾失敗：{why}"),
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

/// 倒數之前先問一次：有沒有程式開著會被刪的檔案（程式名稱，沒有就空的）。
///
/// 只讀日誌、只問 Windows，不碰任何檔案和登錄表。讀不懂日誌或問不到就當沒有，
/// 交給真的拆時 [`uninstall`] 的檢查（那裡也會擋讀不懂的日誌）。
pub fn in_use_now(journal_path: &Path) -> Vec<String> {
    let Ok(runs) = journal::read(journal_path) else {
        return Vec::new();
    };
    let [run] = runs.as_slice() else {
        return Vec::new();
    };
    if !run.committed {
        return Vec::new();
    }
    in_use::who_uses(&files_to_check(run)).unwrap_or_default()
}

/// 照 `journal` 解除安裝。`journal` 必須是這個程式的解除安裝資料夾裡的日誌。
pub fn uninstall(env: &Env, journal: &Path) -> Result<UninstallReport, UninstallError> {
    uninstall_with(env, journal, &Hooks::default())
}

fn uninstall_with(
    env: &Env,
    journal_path: &Path,
    hooks: &Hooks,
) -> Result<UninstallReport, UninstallError> {
    // 1. 讀日誌：剛好一個 run，而且已經 commit。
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
    if runs.len() != 1 {
        return Err(UninstallError::Mismatch(format!(
            "紀錄裡有 {} 次安裝，只預期一次",
            runs.len()
        )));
    }
    let run = &runs[0];
    if !run.committed {
        return Err(UninstallError::Mismatch(
            "上次安裝沒有完成，請重新執行安裝檔，它會先收拾".into(),
        ));
    }

    // 2、3. 允許的根；日誌必須就在這個程式的解除安裝資料夾裡（防止有人把 uninstall.exe
    //       和一份改過的日誌搬到別的地方跑）。比對用允許的根的正規化規則，不分大小寫、擋重新導向點。
    let roots = AllowedRoots::for_run(env, &run.begin.install_dir, &run.begin.app_id)
        .map_err(UninstallError::Roots)?;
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

    // 4. 有程式開著會被刪的檔案：什麼都不動。
    //    問不到（Restart Manager 自己失敗）就照常拆：入口最後才拆，拆不掉也還能再拆一次。
    #[cfg(test)]
    let check = !hooks.skip_in_use_check;
    #[cfg(not(test))]
    let check = true;
    if check {
        let files = files_to_check(run);
        if let Ok(names) = in_use::who_uses(&files)
            && !names.is_empty()
        {
            return Err(UninstallError::InUse(names));
        }
    }

    // 5. 拆：先本體，本體乾淨了才拆入口。
    let (body, entry) = split(run, &roots);
    #[cfg(test)]
    if let Some(n) = hooks.stop_after {
        // 實際的順序是 body 倒著、再 entry 倒著；取前 n 項，再排回日誌順序交給 undo（它會倒著做）。
        let order: Vec<Op> = body
            .ops
            .iter()
            .rev()
            .chain(entry.ops.iter().rev())
            .cloned()
            .collect();
        let mut partial = run.clone();
        partial.ops = order.into_iter().take(n).rev().collect();
        let _ = undo(&[partial], Mode::Uninstall, &roots);
        return Err(UninstallError::Cleanup("測試用的當機".into()));
    }
    let _ = hooks;
    let mut report = undo(&[body], Mode::Uninstall, &roots);
    if report.is_clean() {
        report
            .items
            .extend(undo(&[entry], Mode::Uninstall, &roots).items);
    }

    let mut kept_files = Vec::new();
    let mut kept_dirs = Vec::new();
    for item in &report.items {
        match (&item.op, &item.outcome) {
            (Op::CreateFile { path, .. }, Outcome::Kept(Why::Modified)) => {
                kept_files.push(path.clone());
            }
            (Op::CreateDir { path }, Outcome::Kept(Why::NotEmpty)) => kept_dirs.push(path.clone()),
            _ => {}
        }
    }
    if !report.is_clean() {
        // 有沒拆掉的：日誌留著（本體沒拆乾淨的話，入口也還在）。
        return Err(UninstallError::Incomplete(UninstallReport {
            report,
            kept_files,
            kept_dirs,
        }));
    }

    // 6. 收尾：刪日誌 → 安裝目錄（我們建的、而且空了）→ 解除安裝資料夾（空了）。
    fs::remove_file(journal_path)
        .map_err(|e| UninstallError::Cleanup(format!("刪解除安裝紀錄失敗：{e}")))?;
    match remove_install_dir_if_ours(&run.begin, &roots) {
        Outcome::Kept(Why::NotEmpty) => kept_dirs.push(run.begin.install_dir.clone()),
        o if o.is_problem() => {
            return Err(UninstallError::Cleanup(format!(
                "安裝資料夾 {}：{o}",
                run.begin.install_dir.display()
            )));
        }
        _ => {}
    }
    match remove_uninstall_dir_if_empty(&roots) {
        Outcome::Done | Outcome::Skipped(_) => {}
        o => {
            return Err(UninstallError::Cleanup(format!(
                "解除安裝資料夾 {}：{o}",
                roots.uninstall_dir().display()
            )));
        }
    }

    Ok(UninstallReport {
        report,
        kept_files,
        kept_dirs,
    })
}

/// 把一次安裝的項目分成「本體」和「入口」，各自照日誌順序。
///
/// 入口是使用者拿來再解除安裝一次的東西：解除安裝資料夾裡的檔案（uninstall.exe）、
/// 「設定 → 應用程式」的機碼（本身、它底下的、以及為了它才建的上層）。其他都是本體。
fn split(run: &Run, roots: &AllowedRoots) -> (Run, Run) {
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
        Op::CreateShortcut { .. } => false,
    };
    let mut body = run.clone();
    let mut entry = run.clone();
    body.ops.retain(|op| !is_entry(op));
    entry.ops.retain(is_entry);
    (body, entry)
}

/// 要問「有沒有程式開著」的檔案：日誌裡建的檔案，現在還在的全部。
/// 被改過、會留下的也要問：要比對內容才知道該不該留，別的程式獨佔開著的話連比對都打不開。
fn files_to_check(run: &Run) -> Vec<PathBuf> {
    run.ops
        .iter()
        .filter_map(|op| match op {
            Op::CreateFile { path, .. } | Op::ReplaceFile { path, .. } => {
                fs::symlink_metadata(path)
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|_| path.clone())
            }
            _ => None,
        })
        .collect()
}
