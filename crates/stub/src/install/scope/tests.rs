//! `check_scopes` 的測試。全部在 TestEnv 的暫存資料夾和測試機碼底下，不碰 HKLM。

use std::fs;

use payload::InstallScope::{self, Machine, User};

use super::super::tests::{Setup, look};
use super::super::{Kind, install};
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
