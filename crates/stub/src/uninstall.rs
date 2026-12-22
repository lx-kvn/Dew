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
//!
//! 好幾段日誌（任務單 054、ADR-0013）：升級、重裝、降版會在同一份日誌後面接新的段。
//! 已經回滾完的段（`abort`）跳過，剩下的每一段都要已經 commit，而且是同一個程式
//! 裝在同一個地方，不然當日誌壞掉、什麼都不動（[`installed`]）。拆的時候倒著退全部的段；
//! 「本體」「入口」的分法照舊，只是涵蓋全部的段。

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::env::Env;
use crate::journal::{self, JournalError, Op, Run};
use crate::pending;
use crate::roots::{AllowedRoots, Reject, Rule};
use crate::undo::{
    Mode, Outcome, Report, Why, remove_install_dir_if_ours, remove_uninstall_dir_if_empty, undo,
};

pub(crate) mod in_use;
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
    if !journal::is_finished(&runs) {
        return Vec::new();
    }
    let live: Vec<Run> = journal::live_runs(&runs).cloned().collect();
    in_use::who_uses(&files_to_check(&live)).unwrap_or_default()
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
    uninstall_with(env, journal, &Hooks::default())
}

fn uninstall_with(
    env: &Env,
    journal_path: &Path,
    hooks: &Hooks,
) -> Result<UninstallReport, UninstallError> {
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

    // 4. 有程式開著會被刪的檔案：什麼都不動。
    //    問不到（Restart Manager 自己失敗）就照常拆：入口最後才拆，拆不掉也還能再拆一次。
    #[cfg(test)]
    let check = !hooks.skip_in_use_check;
    #[cfg(not(test))]
    let check = true;
    if check {
        let files = files_to_check(&runs);
        if let Ok(names) = in_use::who_uses(&files)
            && !names.is_empty()
        {
            return Err(UninstallError::InUse(names));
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
    if report.is_clean() {
        report
            .items
            .extend(undo(&entry, Mode::Uninstall, &roots).items);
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

    Ok(UninstallReport {
        report,
        kept_files,
        kept_dirs,
    })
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
        Op::CreateShortcut { .. } => false,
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
