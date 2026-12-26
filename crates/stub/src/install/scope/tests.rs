//! `check_scopes` 的測試。全部在 TestEnv 的暫存資料夾和測試機碼底下，不碰 HKLM。

use std::fs;
use std::sync::atomic::AtomicBool;

use payload::InstallScope::{self, Machine, User};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};
use windows::core::HSTRING;

use super::super::tests::{APP_ID, Setup, look};
use super::super::{Hooks, Kind, TEST_REG_PREFIX, install, install_with};
use super::*;
use crate::env::testing::{fake_exe, manifest_for, write_installer};

/// 照 `s.files` 重寫安裝檔，清單的範圍設定改成指定的值。
fn write_scoped(s: &Setup, default: InstallScope, locked: bool) {
    let refs: Vec<(&str, &[u8])> = s
        .files
        .iter()
        .map(|(p, d)| (p.as_str(), d.as_slice()))
        .collect();
    let mut manifest = manifest_for(&refs);
    manifest.scope_default = default;
    manifest.scope_locked = locked;
    let contents: Vec<&[u8]> = s.files.iter().map(|(_, d)| d.as_slice()).collect();
    write_installer(
        &s.exe,
        &fake_exe(),
        &manifest,
        &contents,
        payload::Codec::Xz,
    );
}

/// 用各環境預設的安裝位置安裝一次。
fn install_in(s: &Setup, scope: InstallScope) {
    let env = match scope {
        User => &s.t.env,
        Machine => &s.t.env_all_users,
    };
    fs::create_dir_all(&env.start_menu_dir).unwrap();
    fs::create_dir_all(&env.programs_dir).unwrap();
    let folder = payload::open(&s.exe)
        .unwrap()
        .unwrap()
        .manifest()
        .folder_name
        .clone();
    install(env, &s.exe, &env.programs_dir.join(folder)).unwrap();
}

/// 讓 `s` 的環境在 `after_files` 當掉，留下未完成標記。
/// `Setup::go` 只有 `install::tests` 看得到，所以這裡直接呼叫 `install_with`。
fn crash_after_files(s: &Setup) {
    let hooks = Hooks {
        fail_point: Some("after_files"),
        crash: true,
        ..Hooks::default()
    };
    let cancel = AtomicBool::new(false);
    let result = install_with(
        s.env(),
        &s.exe,
        &s.dir,
        &hooks,
        &mut |_| {},
        &mut |_| {},
        &cancel,
    );
    assert!(result.is_err());
    assert!(s.marker());
}

/// 先在整台電腦範圍正常安裝，再刪掉解除安裝資訊機碼，模擬上次解除安裝拆到登錄表之後就停了。
fn uninstall_unfinished_in_machine(s: &Setup) {
    install_in(s, Machine);
    let key = format!(r"{}\{APP_ID}", s.t.env_all_users.uninstall_key_parent);
    assert!(key.starts_with(TEST_REG_PREFIX), "只能刪測試機碼底下的東西");
    let name = HSTRING::from(key.as_str());
    // SAFETY: 只刪測試機碼底下的解除安裝資訊機碼，name 以 0 結尾。
    let err = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &name) };
    assert_eq!(err, ERROR_SUCCESS);
    let c = check(&s.t.env_all_users, &s.exe).unwrap();
    assert!(c.uninstall_unfinished, "{c:?}");
}

fn scopes(s: &Setup) -> ScopeCheck {
    check_scopes(&s.t.env, &s.t.env_all_users, &s.exe).unwrap()
}

#[test]
fn decide_每一種組合() {
    use BlockedWhy::*;
    use FixedWhy::*;
    use ScopeDecision::*;
    // (d, locked, 目前使用者裝過, 整台電腦裝過, 預期)
    let table: Vec<(InstallScope, bool, bool, bool, ScopeDecision)> = vec![
        (Machine, false, false, false, Choosable { initial: Machine }),
        (User, false, false, false, Choosable { initial: User }),
        (
            Machine,
            true,
            false,
            false,
            Fixed {
                scope: Machine,
                why: Locked,
            },
        ),
        (
            User,
            true,
            false,
            false,
            Fixed {
                scope: User,
                why: Locked,
            },
        ),
        (
            Machine,
            false,
            true,
            false,
            Fixed {
                scope: User,
                why: InstalledBefore,
            },
        ),
        (
            User,
            false,
            true,
            false,
            Fixed {
                scope: User,
                why: InstalledBefore,
            },
        ),
        (
            User,
            true,
            true,
            false,
            Fixed {
                scope: User,
                why: InstalledBefore,
            },
        ),
        (
            Machine,
            true,
            true,
            false,
            Blocked(LockedToOther { installed: User }),
        ),
        (
            Machine,
            false,
            false,
            true,
            Fixed {
                scope: Machine,
                why: InstalledBefore,
            },
        ),
        (
            User,
            false,
            false,
            true,
            Fixed {
                scope: Machine,
                why: InstalledBefore,
            },
        ),
        (
            Machine,
            true,
            false,
            true,
            Fixed {
                scope: Machine,
                why: InstalledBefore,
            },
        ),
        (
            User,
            true,
            false,
            true,
            Blocked(LockedToOther { installed: Machine }),
        ),
        (Machine, false, true, true, Blocked(InstalledInBoth)),
        (User, false, true, true, Blocked(InstalledInBoth)),
        (Machine, true, true, true, Blocked(InstalledInBoth)),
        (User, true, true, true, Blocked(InstalledInBoth)),
    ];
    for (d, locked, user, machine, expected) in table {
        assert_eq!(
            decide(d, locked, user, machine),
            expected,
            "輸入：d={d:?}、locked={locked}、目前使用者裝過={user}、整台電腦裝過={machine}"
        );
    }
}

#[test]
fn 兩種都沒裝過_可以切換() {
    let s = Setup::new();
    write_scoped(&s, Machine, false);
    let c = scopes(&s);
    assert_eq!(c.decision, ScopeDecision::Choosable { initial: Machine });
    assert!(matches!(c.user.kind, Kind::Fresh));
    assert!(matches!(c.machine.kind, Kind::Fresh));
    assert!(c.user.installed.is_none() && c.machine.installed.is_none());
}

#[test]
fn 兩種都沒裝過_鎖定() {
    let s = Setup::new();
    write_scoped(&s, User, true);
    let c = scopes(&s);
    assert_eq!(
        c.decision,
        ScopeDecision::Fixed {
            scope: User,
            why: FixedWhy::Locked
        }
    );
}

fn machine_only(s: &Setup) -> (Check, ScopeDecision) {
    check_machine_only(&s.t.env_all_users, &s.exe).unwrap()
}

#[test]
fn check_machine_only_沒有安裝() {
    let s = Setup::new();
    write_scoped(&s, User, false);
    let before = look(&s);
    let (c, decision) = machine_only(&s);
    assert_eq!(decision, ScopeDecision::Choosable { initial: User });
    assert!(matches!(c.kind, Kind::Fresh));
    assert_eq!(look(&s), before);

    // 目前使用者範圍裝過也當成沒有安裝。
    install_in(&s, User);
    let (_, decision) = machine_only(&s);
    assert_eq!(decision, ScopeDecision::Choosable { initial: User });
}

#[test]
fn check_machine_only_已經安裝() {
    let s = Setup::new();
    write_scoped(&s, User, false);
    install_in(&s, Machine);
    let (c, decision) = machine_only(&s);
    assert_eq!(
        decision,
        ScopeDecision::Fixed {
            scope: Machine,
            why: FixedWhy::InstalledBefore
        }
    );
    assert!(matches!(c.kind, Kind::Reinstall));
}

#[test]
fn check_machine_only_鎖定目前使用者而且已經安裝到所有使用者() {
    let s = Setup::new();
    write_scoped(&s, User, false);
    install_in(&s, Machine);
    write_scoped(&s, User, true);
    let (_, decision) = machine_only(&s);
    assert_eq!(
        decision,
        ScopeDecision::Blocked(BlockedWhy::LockedToOther { installed: Machine })
    );
}

#[test]
fn 裝在目前使用者_沿用() {
    let s = Setup::new();
    write_scoped(&s, User, false);
    install_in(&s, User);
    let c = scopes(&s);
    assert_eq!(
        c.decision,
        ScopeDecision::Fixed {
            scope: User,
            why: FixedWhy::InstalledBefore
        }
    );
    assert!(matches!(c.user.kind, Kind::Reinstall));
    assert!(matches!(c.machine.kind, Kind::Fresh));
    assert!(matches!(c.check_for(User).kind, Kind::Reinstall));
    assert!(matches!(c.check_for(Machine).kind, Kind::Fresh));
}

#[test]
fn 裝在整台電腦_沿用() {
    let s = Setup::new();
    write_scoped(&s, User, false);
    install_in(&s, Machine);
    let c = scopes(&s);
    assert_eq!(
        c.decision,
        ScopeDecision::Fixed {
            scope: Machine,
            why: FixedWhy::InstalledBefore
        }
    );
    assert!(matches!(c.machine.kind, Kind::Reinstall));
    assert!(matches!(c.user.kind, Kind::Fresh));
}

#[test]
fn 鎖定的範圍與上次不同_擋下來() {
    let s = Setup::new();
    write_scoped(&s, User, false);
    install_in(&s, User);
    write_scoped(&s, Machine, true);
    let c = scopes(&s);
    assert_eq!(
        c.decision,
        ScopeDecision::Blocked(BlockedWhy::LockedToOther { installed: User })
    );
}

#[test]
fn 兩種都裝過_擋下來() {
    let s = Setup::new();
    write_scoped(&s, User, false);
    install_in(&s, User);
    install_in(&s, Machine);
    let c = scopes(&s);
    assert_eq!(
        c.decision,
        ScopeDecision::Blocked(BlockedWhy::InstalledInBoth)
    );
}

#[test]
fn check_scopes_沒有副作用() {
    let s = Setup::new();
    write_scoped(&s, Machine, false);
    // `look` 看的是整個暫存根目錄和整棵測試機碼，兩種範圍都包含在內。
    let before = look(&s);
    let c = scopes(&s);
    assert_eq!(c.decision, ScopeDecision::Choosable { initial: Machine });
    assert_eq!(look(&s), before);
}

#[test]
#[should_panic(expected = "check_scopes 的兩個環境範圍不對")]
fn 兩個環境放反了_直接中止() {
    let s = Setup::new();
    let _ = check_scopes(&s.t.env_all_users, &s.t.env, &s.exe);
}

#[test]
fn 目前使用者有未完成標記_固定在目前使用者() {
    let s = Setup::new();
    write_scoped(&s, User, false);
    crash_after_files(&s);
    let c = scopes(&s);
    assert_eq!(
        c.decision,
        ScopeDecision::Fixed {
            scope: User,
            why: FixedWhy::InstalledBefore
        }
    );
    assert!(c.user.installed.is_none());
    assert!(c.user.previous_unfinished);
}

#[test]
fn 整台電腦有未完成標記_固定在整台電腦() {
    let s = Setup::all_users();
    write_scoped(&s, User, false);
    crash_after_files(&s);
    let c = scopes(&s);
    assert_eq!(
        c.decision,
        ScopeDecision::Fixed {
            scope: Machine,
            why: FixedWhy::InstalledBefore
        }
    );
    assert!(c.machine.previous_unfinished);
}

#[test]
fn 整台電腦解除安裝沒做完_固定在整台電腦() {
    let s = Setup::new();
    write_scoped(&s, User, false);
    uninstall_unfinished_in_machine(&s);
    let c = scopes(&s);
    assert_eq!(
        c.decision,
        ScopeDecision::Fixed {
            scope: Machine,
            why: FixedWhy::InstalledBefore
        }
    );
    assert!(c.machine.uninstall_unfinished);
    assert!(!c.user.uninstall_unfinished);
}

#[test]
fn 有未完成標記_鎖定另一個範圍_擋下來() {
    let s = Setup::all_users();
    write_scoped(&s, User, false);
    crash_after_files(&s);
    write_scoped(&s, User, true);
    let c = scopes(&s);
    assert_eq!(
        c.decision,
        ScopeDecision::Blocked(BlockedWhy::LockedToOther { installed: Machine })
    );
}

#[test]
fn 一邊已安裝_另一邊有未完成標記_擋下來() {
    let s = Setup::all_users();
    write_scoped(&s, User, false);
    install_in(&s, User);
    crash_after_files(&s);
    let c = scopes(&s);
    assert_eq!(
        c.decision,
        ScopeDecision::Blocked(BlockedWhy::InstalledInBoth)
    );
}

#[test]
fn 有未完成標記時_check_scopes_沒有副作用() {
    let s = Setup::all_users();
    write_scoped(&s, User, false);
    crash_after_files(&s);
    let before = look(&s);
    let c = scopes(&s);
    assert!(matches!(c.decision, ScopeDecision::Fixed { .. }));
    assert_eq!(look(&s), before);
    assert!(s.marker());
}
