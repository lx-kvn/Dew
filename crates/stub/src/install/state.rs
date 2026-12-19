//! 安裝狀態：這個程式裝過沒、日誌認不認得（ADR-0013 第 1 點）。
//! 安裝前檢查（`check`）與真正安裝（`install_with`）共用這裡的判斷。
//! 這個模組只讀，不寫任何東西。

use std::fs;
use std::io;
use std::path::Path;

use super::{InstallError, step};
use crate::env::Env;
use crate::journal::{self, RegRoot, Run};
use crate::ops::registry;
use crate::uninstall;

/// 唯讀讀到的現況。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Observed {
    /// 解除安裝資訊的機碼在不在。
    pub key_there: bool,
    /// 機碼在，而且有 `DisplayName`（「設定 → 應用程式」看得到）。
    pub listed: bool,
    /// 登錄表的 `DisplayVersion`。機碼不在或讀不到是 `None`。
    pub registry_version: Option<String>,
    /// 日誌檔在不在。
    pub journal_there: bool,
    /// 日誌讀得懂時是全部的段（含回滾完的）。日誌不在或讀不懂是 `None`。
    pub runs: Option<Vec<Run>>,
}

/// 這次安裝面對的情況。
/// `uninstall::Installed` 沒有實作 `Debug`，所以這個列舉不加 `#[derive(Debug)]`。
pub(super) enum Situation {
    /// 沒有裝過。
    Fresh,
    /// 上次解除安裝拆到登錄表之後停了（任務單 013）：「設定 → 應用程式」看不到，
    /// 日誌卻是完整的一次安裝。真正安裝時要先接著解除安裝，安裝前檢查當成沒裝過。
    UninstallUnfinished,
    /// 裝過，而且日誌認得（每一段都裝好、同一個 App ID、同一個安裝目錄）。
    Recognized {
        installed: uninstall::Installed,
        /// 日誌裡全部的段數（含回滾完的），即 `Prior::total`。
        total: usize,
    },
    /// 裝過，但不是 Dew 正常會留下的樣子：只有登錄表、日誌讀不懂或對不上。
    Unrecognized,
}

/// 讀出現況。只讀，不寫。
pub(super) fn observe(
    reg_root: RegRoot,
    uninstall_key: &str,
    journal_path: &Path,
) -> Result<Observed, InstallError> {
    let key_there =
        registry::key_exists(reg_root, uninstall_key).map_err(step("檢查是否已經安裝"))?;
    let listed = key_there
        && registry::read_value(reg_root, uninstall_key, "DisplayName")
            .map_err(step("檢查是否已經安裝"))?
            .is_some();
    let registry_version = if key_there {
        installed_version(reg_root, uninstall_key)
    } else {
        None
    };
    let journal_there = match fs::symlink_metadata(journal_path) {
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(step("檢查是否已經安裝")(e)),
    };
    // 讀不懂就是 `None`：當成認不得，不猜。
    let runs = if journal_there {
        journal::read(journal_path).ok()
    } else {
        None
    };
    Ok(Observed {
        key_there,
        listed,
        registry_version,
        journal_there,
        runs,
    })
}

/// 安裝前檢查用：上次沒裝完的話，回傳「那一段已經還原」之後的現況。
/// 第二個回傳值是「有上次沒裝完的東西」，也就是 `Check::previous_unfinished`。
pub(super) fn assume_cleaned(observed: Observed, marker: bool) -> (Observed, bool) {
    // 有標記、日誌又不是每一段都裝好：安裝會先把最後那段還原掉，判斷時當它已經不在。
    // 有標記但日誌最後一段已經 commit（收尾沒做完）：安裝只刪標記，照最後一段判斷。
    let finished = observed.runs.as_deref().is_some_and(journal::is_finished);
    let previous_unfinished = marker && !finished;
    if !previous_unfinished {
        return (observed, false);
    }
    // 安裝時會把最後面沒 commit 的段還原掉：去掉回滾完的段，再去掉最後面沒 commit 的段。
    let mut live: Vec<Run> = observed
        .runs
        .as_deref()
        .map(|runs| journal::live_runs(runs).cloned().collect())
        .unwrap_or_default();
    while live.last().is_some_and(|r| !r.committed) {
        live.pop();
    }
    let after = if live.is_empty() {
        // 第一次安裝就沒裝完：還原後登錄表和日誌都不在。
        Observed {
            key_there: false,
            listed: false,
            registry_version: None,
            journal_there: false,
            runs: None,
        }
    } else {
        // 前面裝好的段還在：當成裝過。版本以日誌為準，不讀登錄表（登錄表還是沒裝完那段寫的）。
        Observed {
            key_there: true,
            listed: true,
            registry_version: None,
            journal_there: true,
            runs: Some(live),
        }
    };
    (after, true)
}

/// 判斷是哪一種情況。唯一一份判斷規則。
pub(super) fn classify(env: &Env, app_id: &str, observed: &Observed) -> Situation {
    let finished = observed.runs.as_deref().is_some_and(journal::is_finished);
    if !observed.listed && observed.journal_there && finished {
        return Situation::UninstallUnfinished;
    }
    if !observed.key_there && !observed.journal_there {
        return Situation::Fresh;
    }
    let recognized = observed.runs.as_ref().and_then(|all| {
        let installed = uninstall::installed(env, all).ok()?;
        let last = installed.runs.last()?;
        (last.begin.app_id == app_id).then_some((installed, all.len()))
    });
    match recognized {
        Some((installed, total)) => Situation::Recognized { installed, total },
        None => Situation::Unrecognized,
    }
}

/// 讀 `DisplayVersion`（字串值），讀不到就是 `None`。
pub(super) fn installed_version(reg_root: RegRoot, key: &str) -> Option<String> {
    let v = registry::read_value(reg_root, key, "DisplayVersion").ok()??;
    if v.kind != 1 && v.kind != 2 {
        return None;
    }
    let units: Vec<u16> = v
        .data
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

#[cfg(test)]
mod tests;
