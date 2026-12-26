//! 判斷這次安裝的範圍（任務單 093，ADR-0015 第 1、5 節）。
//!
//! 這裡只有唯讀的判斷。安裝畫面改用它是任務單 095 的範圍。

use std::path::Path;

use payload::InstallScope;

use super::{Check, InstallError, check};
use crate::env::{Env, Scope};

#[cfg(test)]
mod tests;

/// [`check_scopes`] 的結果。
#[derive(Debug)]
pub struct ScopeCheck {
    /// 目前使用者範圍的 [`check`] 結果。
    pub user: Check,
    /// 整台電腦範圍的 [`check`] 結果。
    pub machine: Check,
    /// 這次安裝的範圍要怎麼決定。
    pub decision: ScopeDecision,
}

/// 這次安裝的範圍要怎麼決定（ADR-0015 第 1、5 節）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeDecision {
    /// 安裝的人可以切換範圍。`initial` 是畫面一開始勾選的範圍。
    Choosable { initial: InstallScope },
    /// 範圍已經決定，安裝的人不能切換。
    Fixed { scope: InstallScope, why: FixedWhy },
    /// 不能安裝。
    Blocked(BlockedWhy),
}

/// 範圍固定的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedWhy {
    /// 打包的人鎖定了範圍。
    Locked,
    /// 已經以這個範圍安裝過，升級、重新安裝和降版沿用上次的範圍。
    InstalledBefore,
}

/// 不能安裝的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockedWhy {
    /// 打包的人鎖定的範圍與上次安裝的範圍不同。`installed` 是上次安裝的範圍。
    LockedToOther { installed: InstallScope },
    /// 兩種範圍都已經安裝過。
    InstalledInBoth,
}

impl ScopeCheck {
    /// 某一個範圍的 [`check`] 結果。
    pub fn check_for(&self, scope: InstallScope) -> &Check {
        match scope {
            InstallScope::User => &self.user,
            InstallScope::Machine => &self.machine,
        }
    }
}

/// 唯讀地檢查兩種範圍，決定這次安裝的範圍。不能有任何副作用，規則同 [`check`]。
///
/// `user` 必須是目前使用者範圍的環境，`machine` 必須是整台電腦範圍的環境，否則視為呼叫者的程式錯誤。
/// 兩個範圍的 [`check`] 都先呼叫，先檢查目前使用者，任何一個失敗就原樣回傳那個錯誤。
pub fn check_scopes(user: &Env, machine: &Env, exe: &Path) -> Result<ScopeCheck, InstallError> {
    assert!(
        user.scope == Scope::CurrentUser && machine.scope == Scope::AllUsers,
        "check_scopes 的兩個環境範圍不對"
    );
    let user_check = check(user, exe)?;
    let machine_check = check(machine, exe)?;
    // 兩份 Check 的清單相同，從目前使用者的取。
    let decision = decide(
        user_check.manifest.scope_default,
        user_check.manifest.scope_locked,
        occupied(&user_check),
        occupied(&machine_check),
    );
    Ok(ScopeCheck {
        user: user_check,
        machine: machine_check,
        decision,
    })
}

/// 帳號是 `SYSTEM` 時使用。只檢查所有使用者範圍，並當成目前使用者範圍沒有安裝過。
///
/// `SYSTEM` 的使用者資料夾位於 Windows 資料夾底下，允許的根會拒絕目前使用者範圍，
/// 而且這個帳號本來就不能安裝給目前使用者。和 [`check`] 一樣沒有任何副作用。
///
/// `machine` 必須是整台電腦範圍的環境，否則視為呼叫者的程式錯誤。
pub fn check_machine_only(
    machine: &Env,
    exe: &Path,
) -> Result<(Check, ScopeDecision), InstallError> {
    assert!(
        machine.scope == Scope::AllUsers,
        "check_machine_only 的環境範圍不對"
    );
    let machine_check = check(machine, exe)?;
    let decision = decide(
        machine_check.manifest.scope_default,
        machine_check.manifest.scope_locked,
        false,
        occupied(&machine_check),
    );
    Ok((machine_check, decision))
}

/// 這個範圍是否要當成已經安裝過：裝好的、上次沒裝完的、上次沒拆完的都算（ADR-0015 第 5 節）。
fn occupied(c: &Check) -> bool {
    c.installed.is_some() || c.previous_unfinished || c.uninstall_unfinished
}

/// 依清單的預設範圍 `d`、是否鎖定，以及兩種範圍是否已經安裝過，決定這次安裝的範圍。
///
/// 這裡的「已經安裝過」指已經安裝過，或有上次沒做完的安裝或解除安裝（見 [`occupied`]）。
/// 不看 `Kind`，包含 `Kind::Unrecognized`。
fn decide(
    d: InstallScope,
    locked: bool,
    user_installed: bool,
    machine_installed: bool,
) -> ScopeDecision {
    match (user_installed, machine_installed) {
        (true, true) => ScopeDecision::Blocked(BlockedWhy::InstalledInBoth),
        (false, false) if locked => ScopeDecision::Fixed {
            scope: d,
            why: FixedWhy::Locked,
        },
        (false, false) => ScopeDecision::Choosable { initial: d },
        (true, false) => installed_in(InstallScope::User, d, locked),
        (false, true) => installed_in(InstallScope::Machine, d, locked),
    }
}

/// 只有一種範圍裝過時：沿用那個範圍，但打包的人鎖定了另一個範圍時不能安裝。
fn installed_in(installed: InstallScope, d: InstallScope, locked: bool) -> ScopeDecision {
    if locked && d != installed {
        ScopeDecision::Blocked(BlockedWhy::LockedToOther { installed })
    } else {
        ScopeDecision::Fixed {
            scope: installed,
            why: FixedWhy::InstalledBefore,
        }
    }
}
