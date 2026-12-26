//! 倒回：依照日誌倒著還原一次沒完成的安裝，再收掉這次留下的痕跡（ADR-0007、ADR-0013 第 3 點）。
//! 安裝失敗時的回滾，與下次開啟安裝檔時收拾上一次，都呼叫這裡。
//! 未完成標記放在解除安裝資料夾裡（ADR-0016），所以 `Target::Whole` 會在刪解除安裝資料夾之前先刪標記。
//! `Target::Last` 不刪標記，由呼叫的人處理。

use std::fs;
use std::io;
use std::path::Path;

use crate::journal::{self, Run, RunBegin};
use crate::pending;
use crate::roots::{AllowedRoots, Reject};
use crate::undo::{
    Mode, Outcome, Report, remove_install_dir_if_ours, remove_parents_if_ours,
    remove_uninstall_dir_if_empty, undo,
};

/// 要倒回的範圍。
pub(super) enum Target<'a> {
    /// 全新安裝：倒著還原 `runs` 全部的段，刪日誌，安裝目錄是這次建的就刪，
    /// 再刪未完成標記，最後解除安裝資料夾空了就刪。
    /// `runs` 可以是空的（日誌還沒寫）。`begin` 決定安裝目錄要不要刪。
    Whole {
        runs: &'a [Run],
        begin: &'a RunBegin,
    },
    /// 升級：只倒著還原 `run` 這一段，然後在日誌裡寫一行這一段的 `abort`。
    /// 日誌和前面的段都不動，安裝目錄和解除安裝資料夾也不動。
    Last { run: &'a Run },
}

/// 倒回停在哪一步。
#[derive(Debug)]
pub(super) enum Stop {
    /// 倒著還原時有項目沒拆乾淨（`Report::is_clean` 是 `false`）。
    Unclean,
    /// 日誌不在解除安裝資料夾裡，不刪。
    JournalRefused(Reject),
    /// 刪日誌失敗。
    RemoveJournal(io::Error),
    /// 刪安裝目錄有問題（`Outcome::is_problem` 是 `true`）。
    InstallDir(Outcome),
    /// 刪未完成標記失敗。
    RemoveMarker(io::Error),
    /// 解除安裝資料夾刪不掉，內容是 `drop_uninstall_dir` 的訊息。
    UninstallDir(String),
    /// 寫 `abort` 失敗。
    WriteAbort(io::Error),
}

/// 倒回沒有做完。`report` 是倒著還原的結果，`stop` 是停下來的那一步。
#[derive(Debug)]
pub(super) struct Failed {
    pub report: Report,
    pub stop: Stop,
}

/// 倒回。成功時回傳倒著還原的結果。
///
/// 任何一步失敗就立刻回傳，後面的步驟都不做。這裡不寫任何記錄訊息。`Target::Whole` 會刪未完成標記，`Target::Last` 不刪。
pub(super) fn rewind(
    journal_path: &Path,
    roots: &AllowedRoots,
    target: Target,
) -> Result<Report, Failed> {
    match target {
        Target::Whole { runs, begin } => {
            let report = undo(runs, Mode::Rollback, roots);
            if !report.is_clean() {
                return Err(Failed {
                    report,
                    stop: Stop::Unclean,
                });
            }
            if journal_path.exists() {
                if let Err(r) = roots.check_in_uninstall_dir(journal_path) {
                    return Err(Failed {
                        report,
                        stop: Stop::JournalRefused(r),
                    });
                }
                if let Err(e) = fs::remove_file(journal_path) {
                    return Err(Failed {
                        report,
                        stop: Stop::RemoveJournal(e),
                    });
                }
            }
            let dir = remove_install_dir_if_ours(begin, roots);
            if dir.is_problem() {
                return Err(Failed {
                    report,
                    stop: Stop::InstallDir(dir),
                });
            }
            // 安裝資料夾已經不在時，移除 Dew 建立的上層資料夾。上層資料夾沒有刪除時不讓
            // 倒回失敗，因為 App 的內容已經清除。
            if matches!(dir, Outcome::Done | Outcome::Skipped(_)) {
                remove_parents_if_ours(begin, roots);
            }
            if let Err(e) = pending::remove_in(&roots.uninstall_dir()) {
                return Err(Failed {
                    report,
                    stop: Stop::RemoveMarker(e),
                });
            }
            if let Err(note) = drop_uninstall_dir(roots) {
                return Err(Failed {
                    report,
                    stop: Stop::UninstallDir(note),
                });
            }
            Ok(report)
        }
        Target::Last { run } => {
            let report = undo(std::slice::from_ref(run), Mode::Rollback, roots);
            if !report.is_clean() {
                return Err(Failed {
                    report,
                    stop: Stop::Unclean,
                });
            }
            if let Err(e) = journal::write_abort(journal_path, &run.id) {
                return Err(Failed {
                    report,
                    stop: Stop::WriteAbort(e),
                });
            }
            Ok(report)
        }
    }
}

/// 解除安裝資料夾空了就刪；不在也算好。裡面還有東西就是問題（不該有我們以外的東西）。
pub(super) fn drop_uninstall_dir(roots: &AllowedRoots) -> Result<(), String> {
    match remove_uninstall_dir_if_empty(roots) {
        Outcome::Done | Outcome::Skipped(_) => Ok(()),
        other => Err(format!(
            "解除安裝資料夾 {}：{other}",
            roots.uninstall_dir().display()
        )),
    }
}

#[cfg(test)]
mod tests;
