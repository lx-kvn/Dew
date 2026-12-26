//! 無訊息安裝（ADR-0019 第 2、3、4、8、9 節，任務單 157）。
//!
//! 安裝檔在同一個行程完成安裝，不啟動寫檔程式，也不建立具名管道。這裡不顯示任何視窗和
//! 訊息框，結果只以結束代碼和記錄檔回報。記錄檔的內容使用英文，所以不使用現有錯誤型別的
//! `Display`。
//!
//! 呼叫安裝核心之前的檢查只寫入記錄檔，不變更其他內容，也不結束任何程式。

use std::io;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use payload::InstallScope;

use super::apps;
use super::args::{CloseApps, Job, Silent};
use super::code::Code;
use super::log::Log;
use crate::end_apps;
use crate::env::Env;
use crate::install::place::PlaceError;
use crate::install::{
    self, BlockedWhy, Check, FixedWhy, InstallError, InstallReport, Kind, ScopeCheck,
    ScopeDecision, check_scopes,
};
use crate::journal::RegRoot;
use crate::ops::files::path_key;
use crate::ops::path_env;
use crate::uninstall::UninstallError;

/// 一次無訊息安裝需要的資料。
pub struct Request<'a> {
    pub user: &'a Env,
    pub machine: &'a Env,
    pub exe: &'a Path,
    pub args: &'a Silent,
    /// 目前的行程有沒有系統管理員權限。查不到時是 `false`。
    pub elevated: bool,
    /// 目前的帳號是不是 `SYSTEM`。查不到時是 `false`。
    pub local_system: bool,
}

/// 安裝，傳回結束代碼。
pub fn run(req: &Request) -> Code {
    // 沒有 App ID 就不知道記錄檔的名稱，所以這裡失敗時不寫記錄檔。
    let Ok(Some(payload)) = payload::open(req.exe) else {
        return Code::Failed;
    };
    let app_id = payload.manifest().app_id.clone();
    drop(payload);

    match check_scopes(req.user, req.machine, req.exe) {
        Ok(scopes) => proceed(req, &app_id, &scopes),
        Err(e) => {
            let mut log = Log::open(req.user, &app_id, Job::Install);
            log_error(&e, &mut log);
            // 這時的檢查使用預設位置，所以和 `/dir` 無關。
            let code = code_of(&e, false);
            log.finish(code);
            code
        }
    }
}

/// 兩種範圍檢查完之後的步驟：決定範圍、檢查權限和帳號，然後安裝。
fn proceed(req: &Request, app_id: &str, scopes: &ScopeCheck) -> Code {
    let scope = match choose_scope(scopes.decision, req.args.scope) {
        Ok(scope) => scope,
        Err(code) => {
            let mut log = Log::open(req.user, app_id, Job::Install);
            log.line(&scope_reason(scopes.decision));
            log.finish(code);
            return code;
        }
    };
    let env = match scope {
        InstallScope::User => req.user,
        InstallScope::Machine => req.machine,
    };
    let check = scopes.check_for(scope);
    let choosable = matches!(scopes.decision, ScopeDecision::Choosable { .. });

    let stopped = if check.kind == Kind::Unrecognized {
        Some((
            "The app is already installed, but the installation record cannot be used.",
            Code::UnknownInstall,
        ))
    } else if scope == InstallScope::Machine && env.reg_root == RegRoot::Hklm && !req.elevated {
        let reason = if choosable {
            "Administrator rights are required. Run as administrator, or use /currentuser."
        } else {
            "Administrator rights are required. Run the installer as administrator."
        };
        Some((reason, Code::NeedsAdmin))
    } else if scope == InstallScope::User && req.local_system {
        let reason = if choosable {
            "The SYSTEM account cannot install for the current user. Use /allusers."
        } else {
            "The SYSTEM account cannot install for the current user."
        };
        Some((reason, Code::WrongScope))
    } else {
        None
    };
    if let Some((reason, code)) = stopped {
        let mut log = Log::open(req.user, app_id, Job::Install);
        log_target(scope, check, req.args, &mut log);
        log.line(reason);
        log.finish(code);
        return code;
    }

    // 從這裡開始寫入選定範圍的記錄檔。所有使用者範圍已經確認有權限。
    let mut log = Log::open(env, app_id, Job::Install);
    log_target(scope, check, req.args, &mut log);
    let code = install_checked(req, env, check, &mut log);
    log.finish(code);
    code
}

/// 決定範圍。不讀寫任何東西。
fn choose_scope(
    decision: ScopeDecision,
    asked: Option<InstallScope>,
) -> Result<InstallScope, Code> {
    match decision {
        ScopeDecision::Blocked(_) => Err(Code::WrongScope),
        ScopeDecision::Choosable { initial } => Ok(asked.unwrap_or(initial)),
        ScopeDecision::Fixed { scope, .. } => {
            if asked.is_none_or(|asked| asked == scope) {
                Ok(scope)
            } else {
                Err(Code::WrongScope)
            }
        }
    }
}

/// [`choose_scope`] 失敗時寫入記錄檔的原因。
fn scope_reason(decision: ScopeDecision) -> String {
    let name = |scope| match scope {
        InstallScope::User => "the current user",
        InstallScope::Machine => "all users",
    };
    let arg = |scope| match scope {
        InstallScope::User => "/currentuser",
        InstallScope::Machine => "/allusers",
    };
    match decision {
        ScopeDecision::Blocked(BlockedWhy::InstalledInBoth) => {
            "The app is installed for both the current user and all users. Uninstall one of them first."
                .to_string()
        }
        ScopeDecision::Blocked(BlockedWhy::LockedToOther { installed }) => format!(
            "The app is installed for {}, but this installer only installs for the other scope. Uninstall the app first.",
            name(installed)
        ),
        ScopeDecision::Fixed {
            scope,
            why: FixedWhy::InstalledBefore,
        } => format!(
            "The app is installed for {}. Use {}, or omit the scope.",
            name(scope),
            arg(scope)
        ),
        ScopeDecision::Fixed {
            scope,
            why: FixedWhy::Locked,
        } => format!(
            "This installer only installs for {}. Use {}, or omit the scope.",
            name(scope),
            arg(scope)
        ),
        // 可以選擇範圍時 `choose_scope` 不會失敗。
        ScopeDecision::Choosable { .. } => "The scope cannot be used.".to_string(),
    }
}

/// 第一次安裝而且 `/dir` 和預設位置不同時傳回指定的資料夾。
fn chosen_dir<'a>(check: &Check, args: &'a Silent) -> Option<&'a Path> {
    if check.installed.is_some() {
        return None;
    }
    args.dir
        .as_deref()
        .filter(|asked| path_key(asked) != path_key(&check.install_dir))
}

fn log_target(scope: InstallScope, check: &Check, args: &Silent, log: &mut Log) {
    log.line(match scope {
        InstallScope::User => "Scope: current user",
        InstallScope::Machine => "Scope: all users",
    });
    let dir = chosen_dir(check, args).unwrap_or(&check.install_dir);
    log.line(&format!("Folder: {}", dir.display()));
}

/// 檢查版本和安裝資料夾，處理正在使用檔案的程式，然後呼叫安裝核心。
fn install_checked(req: &Request, env: &Env, check: &Check, log: &mut Log) -> Code {
    let version = &check.manifest.app_version;
    if let Kind::Downgrade { from } = &check.kind
        && !req.args.allow_downgrade
    {
        log.line(&format!(
            "A newer version ({from}) is installed. Use /allowdowngrade to replace it."
        ));
        return Code::NewerInstalled;
    }

    // 第一次安裝可以用 `/dir` 指定位置。其他情況使用已安裝的位置或預設位置，不採用撞名時的
    // 備用名稱。指定的位置能不能使用由安裝核心檢查；`check.conflict` 只代表預設位置。
    let chosen = chosen_dir(check, req.args);
    let dir = chosen.unwrap_or(&check.install_dir);
    if check.installed.is_some() {
        if let Some(asked) = &req.args.dir
            && path_key(asked) != path_key(dir)
        {
            log.line(&format!(
                "The app is installed in another folder. Omit /dir to update it: {}",
                dir.display()
            ));
            return Code::BadDir;
        }
    } else if chosen.is_none() && check.conflict.is_some() {
        log.line(&format!("The folder is already in use: {}", dir.display()));
        return Code::FolderTaken;
    }

    match &check.kind {
        Kind::Fresh => log.line(&format!("New install of version {version}.")),
        Kind::Upgrade { from } => log.line(&format!("Updating from {from} to {version}.")),
        Kind::Reinstall => log.line(&format!("Reinstalling version {version}.")),
        Kind::Downgrade { from } => {
            log.line(&format!("Replacing newer version {from} with {version}."))
        }
        // 呼叫的人已經擋下這種情況。
        Kind::Unrecognized => {}
    }

    super::sweep_trash(env, log);

    // 所有檢查都通過之後才可以結束程式。
    let files = install::files_in_use_check(env, req.exe, dir);
    // 只用來決定要不要記錄「已經結束程式」。
    let had_apps = !end_apps::find(&files).is_empty();
    if let Err(busy) = apps::close(&files, req.args.close_apps) {
        for app in &busy {
            log.line(&format!("In use by: {}", app.name));
        }
        match req.args.close_apps {
            CloseApps::No => log.line("Use /closeapps or /forcecloseapps."),
            CloseApps::Ask => log.line("Use /forcecloseapps."),
            CloseApps::Force => log.line("Some apps could not be closed."),
        }
        return Code::InUse;
    }
    if had_apps {
        log.line("Apps using the files were closed.");
    }

    let cancel = AtomicBool::new(false);
    let result = if chosen.is_some() {
        install::install_chosen(env, req.exe, dir, &mut |_| {}, &cancel)
    } else {
        install::install_watched(env, req.exe, dir, &mut |_| {}, &cancel)
    };
    let code = match &result {
        Ok(report) => {
            log_report(report, log);
            Code::Done
        }
        Err(e) => {
            log_error(e, log);
            code_of(e, req.args.dir.is_some())
        }
    };
    path_env::notify(env, &mut |_| {
        log.line("Warning: other windows could not be notified that PATH changed.");
    });
    code
}

fn log_report(report: &InstallReport, log: &mut Log) {
    log.line("Installed.");
    for path in &report.kept_beside {
        log.line(&format!("Kept modified file: {}", path.display()));
    }
    for path in &report.left_behind {
        log.line(&format!("Leftover file still in use: {}", path.display()));
    }
    if !report.warnings.is_empty() {
        log.line("Warning: some cleanup steps did not finish.");
    }
}

/// 安裝核心的錯誤對應的結束代碼。`asked_dir` 是參數有沒有 `/dir`。
/// 列出全部的變體，新增錯誤時編譯會失敗。
fn code_of(error: &InstallError, asked_dir: bool) -> Code {
    match error {
        InstallError::Payload(_)
        | InstallError::NoPayload
        | InstallError::Step { .. }
        | InstallError::Cancelled
        | InstallError::RolledBack { .. } => Code::Failed,
        InstallError::PendingCorrupt(_)
        | InstallError::PendingMismatch(_)
        | InstallError::AlreadyInstalled { .. } => Code::UnknownInstall,
        InstallError::PreviousCleanupIncomplete { .. }
        | InstallError::RollbackIncomplete { .. } => Code::Incomplete,
        InstallError::PreviousUninstallIncomplete(UninstallError::InUse(_))
        | InstallError::InUse { .. } => Code::InUse,
        InstallError::PreviousUninstallIncomplete(_) => Code::Incomplete,
        InstallError::Roots(_) | InstallError::Place(_) if asked_dir => Code::BadDir,
        InstallError::Roots(_) | InstallError::Place(_) => Code::Failed,
        InstallError::DirNotEmpty { .. } => Code::FolderTaken,
    }
}

/// 把錯誤的種類寫入記錄檔。
fn log_error(error: &InstallError, log: &mut Log) {
    match error {
        InstallError::Payload(_) => log.line("The installer content cannot be read."),
        InstallError::NoPayload => log.line("The installer has no content."),
        InstallError::PendingCorrupt(_) => {
            log.line("The record of an unfinished installation cannot be read.");
        }
        InstallError::PendingMismatch(_) => {
            log.line("The record of an unfinished installation does not match.");
        }
        InstallError::PreviousCleanupIncomplete { .. } => log.line(
            "An unfinished installation could not be cleaned up. Run the installer again to finish.",
        ),
        InstallError::AlreadyInstalled { .. } => log.line("The app is already installed."),
        InstallError::Cancelled => log.line("The installation was cancelled."),
        InstallError::PreviousUninstallIncomplete(e) => {
            log.line("An unfinished uninstall could not be completed.");
            if let UninstallError::InUse(busy) = e {
                for app in busy {
                    log.line(&format!("In use by: {}", app.name));
                }
            }
        }
        InstallError::Roots(_) => log.line("The folder is not allowed."),
        InstallError::Place(e) => log.line(&place_reason(e)),
        InstallError::DirNotEmpty { path } => {
            log.line(&format!("The folder is already in use: {}", path.display()));
        }
        InstallError::Step { source, .. } => {
            let mut line = "An installation step failed.".to_string();
            if let Some(code) = source
                .downcast_ref::<io::Error>()
                .and_then(io::Error::raw_os_error)
            {
                line.push_str(&format!(" (os error {code})"));
            }
            log.line(&line);
        }
        InstallError::RolledBack { cause, .. } => {
            log_error(cause, log);
            log.line("All changes were undone.");
        }
        InstallError::RollbackIncomplete { cause, .. } => {
            log_error(cause, log);
            log.line("Some changes could not be undone. Run the installer again to finish.");
        }
        InstallError::InUse { apps } => {
            for app in apps {
                log.line(&format!("In use by: {}", app.name));
            }
        }
    }
}

/// 不能使用指定位置的原因。
fn place_reason(error: &PlaceError) -> String {
    match error {
        PlaceError::NotFixedDrive => "The folder must be on a local fixed drive.".to_string(),
        PlaceError::NoPermissions => {
            "The drive does not support file permissions, which are required to install for all users."
                .to_string()
        }
        PlaceError::ParentMissing(path) => {
            format!("The parent folder does not exist: {}", path.display())
        }
        PlaceError::NotPlainFolder(path) => format!("Not a regular folder: {}", path.display()),
        PlaceError::NotProtected(path) => format!(
            "Standard users can change or replace this folder: {}. Choose a parent folder that does not exist yet, or one that only administrators can change.",
            path.display()
        ),
        PlaceError::Io(path, e) => {
            let mut line = format!("The folder cannot be used: {}", path.display());
            // 不是由 Windows 傳回的錯誤沒有錯誤碼。
            if let Some(code) = e.raw_os_error() {
                line.push_str(&format!(" (os error {code})"));
            }
            line
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use payload::PayloadError;

    use super::*;
    use crate::busy::BusyApp;
    use crate::env::testing::{TestEnv, fake_exe, hkcu_key_exists, manifest_for, write_installer};
    use crate::pending::PendingError;
    use crate::product::LOGS_DIR_NAME;
    use crate::roots::{Reject, Rule};
    use crate::undo::Report;

    const APP: &str = "0123456789abcdef0123456789abcdef";
    const SCOPES: [InstallScope; 2] = [InstallScope::User, InstallScope::Machine];

    #[test]
    fn 決定範圍() {
        use InstallScope::{Machine, User};
        for initial in SCOPES {
            let decision = ScopeDecision::Choosable { initial };
            assert_eq!(choose_scope(decision, None), Ok(initial));
            assert_eq!(choose_scope(decision, Some(User)), Ok(User));
            assert_eq!(choose_scope(decision, Some(Machine)), Ok(Machine));
        }
        for why in [FixedWhy::Locked, FixedWhy::InstalledBefore] {
            for (scope, other) in [(User, Machine), (Machine, User)] {
                let decision = ScopeDecision::Fixed { scope, why };
                assert_eq!(choose_scope(decision, None), Ok(scope));
                assert_eq!(choose_scope(decision, Some(scope)), Ok(scope));
                assert_eq!(choose_scope(decision, Some(other)), Err(Code::WrongScope));
            }
        }
        for why in [
            BlockedWhy::InstalledInBoth,
            BlockedWhy::LockedToOther { installed: User },
            BlockedWhy::LockedToOther { installed: Machine },
        ] {
            for asked in [None, Some(User), Some(Machine)] {
                assert_eq!(
                    choose_scope(ScopeDecision::Blocked(why), asked),
                    Err(Code::WrongScope),
                    "{why:?} {asked:?}"
                );
            }
        }
    }

    #[test]
    fn 每一種錯誤的代碼() {
        let reject = || Reject {
            rule: Rule::OutsideRoots,
            target: "x".into(),
        };
        let cause = || Box::new(InstallError::InUse { apps: Vec::new() });
        for (error, code) in [
            (InstallError::Payload(PayloadError::NotExe), Code::Failed),
            (InstallError::NoPayload, Code::Failed),
            (
                InstallError::Step {
                    step: "x",
                    source: Box::new(io::Error::other("x")),
                },
                Code::Failed,
            ),
            (InstallError::Cancelled, Code::Failed),
            (
                InstallError::RolledBack {
                    cause: cause(),
                    report: Report::default(),
                },
                Code::Failed,
            ),
            (
                InstallError::PendingCorrupt(PendingError::Corrupt("x".into())),
                Code::UnknownInstall,
            ),
            (
                InstallError::PendingMismatch("x".into()),
                Code::UnknownInstall,
            ),
            (
                InstallError::AlreadyInstalled { version: None },
                Code::UnknownInstall,
            ),
            (
                InstallError::PreviousCleanupIncomplete {
                    report: Report::default(),
                },
                Code::Incomplete,
            ),
            (
                InstallError::RollbackIncomplete {
                    cause: cause(),
                    report: Report::default(),
                    note: None,
                },
                Code::Incomplete,
            ),
            (
                InstallError::PreviousUninstallIncomplete(UninstallError::InUse(
                    Vec::<BusyApp>::new(),
                )),
                Code::InUse,
            ),
            (
                InstallError::PreviousUninstallIncomplete(UninstallError::Cleanup("x".into())),
                Code::Incomplete,
            ),
            (
                InstallError::DirNotEmpty {
                    path: PathBuf::from("x"),
                },
                Code::FolderTaken,
            ),
            (InstallError::InUse { apps: Vec::new() }, Code::InUse),
        ] {
            for asked_dir in [false, true] {
                assert_eq!(code_of(&error, asked_dir), code, "{error:?}");
            }
        }
        for error in [
            InstallError::Roots(reject()),
            InstallError::Place(PlaceError::NotFixedDrive),
        ] {
            assert_eq!(code_of(&error, true), Code::BadDir, "{error:?}");
            assert_eq!(code_of(&error, false), Code::Failed, "{error:?}");
        }
    }

    #[test]
    fn 每一種位置錯誤的記錄() {
        let path = || PathBuf::from(r"D:\Apps");
        for (error, text) in [
            (
                PlaceError::NotFixedDrive,
                "The folder must be on a local fixed drive.",
            ),
            (
                PlaceError::NoPermissions,
                "The drive does not support file permissions, which are required to install for all users.",
            ),
            (
                PlaceError::ParentMissing(path()),
                r"The parent folder does not exist: D:\Apps",
            ),
            (
                PlaceError::NotPlainFolder(path()),
                r"Not a regular folder: D:\Apps",
            ),
            (
                PlaceError::NotProtected(path()),
                r"Standard users can change or replace this folder: D:\Apps. Choose a parent folder that does not exist yet, or one that only administrators can change.",
            ),
            (
                PlaceError::Io(path(), io::Error::from_raw_os_error(5)),
                r"The folder cannot be used: D:\Apps (os error 5)",
            ),
        ] {
            assert_eq!(place_reason(&error), text);
        }
    }

    /// 測試資料夾裡的安裝檔。
    fn installer(t: &TestEnv) -> PathBuf {
        let content: &[u8] = b"MZ fake app";
        let manifest = manifest_for(&[("app.exe", content)]);
        let exe = t.root.join("setup.exe");
        write_installer(
            &exe,
            &fake_exe(),
            &manifest,
            &[content],
            payload::Codec::None,
        );
        exe
    }

    fn args(scope: InstallScope) -> Silent {
        Silent {
            scope: Some(scope),
            dir: None,
            close_apps: CloseApps::No,
            allow_downgrade: false,
        }
    }

    /// 兩種範圍都沒有安裝任何東西。
    fn assert_nothing_installed(t: &TestEnv) {
        for env in [&t.env, &t.env_all_users] {
            assert!(!env.programs_dir.join("TestApp").exists());
            assert!(!env.data_dir.join(APP).exists());
            assert!(!hkcu_key_exists(&format!(
                r"{}\{APP}",
                env.uninstall_key_parent
            )));
        }
    }

    fn log_of(env: &Env) -> String {
        let path = env
            .data_dir
            .join(LOGS_DIR_NAME)
            .join(format!("{APP}-install.log"));
        fs::read_to_string(path).unwrap_or_default()
    }

    /// 檢查範圍時使用 HKCU 的測試環境，之後才換成 `Hklm`，所以這個測試不讀寫 HKLM。
    #[test]
    fn 正式的所有使用者範圍沒有權限() {
        let t = TestEnv::new();
        let exe = installer(&t);
        let scopes = check_scopes(&t.env, &t.env_all_users, &exe).unwrap();
        let machine = Env {
            reg_root: RegRoot::Hklm,
            ..t.env_all_users.clone()
        };
        let args = args(InstallScope::Machine);

        let code = proceed(
            &Request {
                user: &t.env,
                machine: &machine,
                exe: &exe,
                args: &args,
                elevated: false,
                local_system: false,
            },
            APP,
            &scopes,
        );

        assert_eq!(code, Code::NeedsAdmin);
        assert_nothing_installed(&t);
        assert!(!machine.programs_dir.exists());
        assert!(!machine.data_dir.exists());
        assert!(!t.env.programs_dir.exists());
        let log = log_of(&t.env);
        assert!(log.contains("Administrator rights are required."), "{log}");
        assert!(log.trim_end().ends_with("Exit code: 10"), "{log}");
    }

    fn run_as_system(t: &TestEnv, scope: InstallScope) -> Code {
        let exe = installer(t);
        let args = args(scope);
        run(&Request {
            user: &t.env,
            machine: &t.env_all_users,
            exe: &exe,
            args: &args,
            elevated: true,
            local_system: true,
        })
    }

    #[test]
    fn system_帳號不能安裝給目前使用者() {
        let t = TestEnv::new();
        assert_eq!(run_as_system(&t, InstallScope::User), Code::WrongScope);
        assert_nothing_installed(&t);
        let log = log_of(&t.env);
        assert!(log.contains("The SYSTEM account"), "{log}");
        assert!(log.contains("/allusers"), "{log}");
    }

    #[test]
    fn system_帳號可以安裝給所有使用者() {
        let t = TestEnv::new();
        assert_eq!(
            run_as_system(&t, InstallScope::Machine),
            Code::Done,
            "{}",
            log_of(&t.env_all_users)
        );
        let app = t.env_all_users.programs_dir.join("TestApp").join("app.exe");
        assert!(app.is_file());
        assert!(log_of(&t.env_all_users).contains("Scope: all users"));
        assert!(!t.env.data_dir.exists());
    }
}
