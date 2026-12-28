//! 無訊息解除安裝（ADR-0019 第 7、8、9 節）。
//!
//! 由解除安裝資料夾裡正在執行的 `uninstall.exe` 在同一個行程完成。這裡不顯示任何視窗和
//! 訊息框，結果只以結束代碼和記錄檔回報。記錄檔的內容使用英文，所以不使用現有錯誤型別的
//! `Display`。

use std::path::{Path, PathBuf};

use super::apps;
use super::args::{CloseApps, Job};
use super::code::Code;
use super::log::Log;
use crate::end_apps;
use crate::env::{Env, Scope};
use crate::journal::{Op, RegRoot};
use crate::ops::file_type;
use crate::ops::path_env;
use crate::undo::{Item, Outcome};
use crate::uninstall::{self, UninstallError, UninstallReport};

/// 一次無訊息解除安裝需要的資料。
pub struct Request<'a> {
    pub user: &'a Env,
    pub machine: &'a Env,
    /// 這次的範圍，由呼叫的人以 `uninstall_env` 選出，是 `user` 或 `machine`。
    pub env: &'a Env,
    pub journal: &'a Path,
    pub exe: &'a Path,
    pub close_apps: CloseApps,
    /// 目前的行程有沒有系統管理員權限。查不到時是 `false`。
    pub elevated: bool,
}

/// 解除安裝，傳回結束代碼。
pub fn run(req: &Request) -> Code {
    let env = req.env;
    // App ID 取自日誌上層資料夾的名稱。不是英數字時，記錄檔不會寫入任何內容。
    let app_id = req
        .journal
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .unwrap_or_default();

    // 正式的所有使用者範圍需要系統管理員權限。這時不讀取日誌的內容，也不結束任何程式。
    if env.scope == Scope::AllUsers && env.reg_root == RegRoot::Hklm && !req.elevated {
        let mut log = Log::open(req.user, app_id, Job::Uninstall);
        log.line("Administrator rights are required.");
        log.finish(Code::NeedsAdmin);
        return Code::NeedsAdmin;
    }

    let mut log = Log::open(env, app_id, Job::Uninstall);
    let code = remove(req, &mut log);
    log.finish(code);
    code
}

/// 清除暫存檔、處理正在使用檔案的程式，然後解除安裝。
fn remove(req: &Request, log: &mut Log) -> Code {
    let env = req.env;
    super::sweep_trash(env, log);

    // 工作資料夾是解除安裝資料夾時，Windows 不允許刪除它。
    let _ = std::env::set_current_dir(&env.data_dir);

    // 日誌不屬於這次的安裝時，在結束任何程式之前停下來。
    let files = match uninstall::checked_files(env, req.journal, req.exe) {
        Ok(files) => files,
        Err(e) => {
            log_error(env, &e, log);
            return code_of(&e);
        }
    };
    // 只用來決定要不要記錄「已經結束程式」。
    let had_apps = !end_apps::find(&files).is_empty();
    if let Err(busy) = apps::close(&files, req.close_apps) {
        for app in &busy {
            log.line(&format!("In use by: {}", app.name));
        }
        return Code::InUse;
    }
    if had_apps {
        log.line("Apps using the files were closed.");
    }

    let result = uninstall::uninstall_running(env, req.journal, req.exe, &mut |_| {
        log.line("Warning: the uninstaller file could not be fully cleaned up.");
    });
    let code = match &result {
        Ok(report) => {
            log_kept(report, log);
            log.line("Uninstalled.");
            Code::Done
        }
        Err(e) => {
            log_error(env, e, log);
            code_of(e)
        }
    };
    file_type::notify(env);
    path_env::notify(env, &mut |_| {
        log.line("Warning: other windows could not be notified that PATH changed.");
    });
    code
}

/// 解除安裝核心的錯誤對應的結束代碼。列出全部的變體，新增錯誤時編譯會失敗。
fn code_of(error: &UninstallError) -> Code {
    match error {
        UninstallError::InUse(_) => Code::InUse,
        UninstallError::NoJournal(_)
        | UninstallError::Journal(_)
        | UninstallError::Mismatch(_)
        | UninstallError::Roots(_) => Code::UnknownInstall,
        UninstallError::Incomplete(_)
        | UninstallError::Cleanup(_)
        | UninstallError::MoveAway(_) => Code::Incomplete,
    }
}

fn log_error(env: &Env, error: &UninstallError, log: &mut Log) {
    let unusable = |name: &str| format!("The installation record cannot be used: {name}");
    match error {
        UninstallError::InUse(busy) => {
            for app in busy {
                log.line(&format!("In use by: {}", app.name));
            }
        }
        UninstallError::NoJournal(_) => log.line(&unusable("missing")),
        UninstallError::Journal(_) => log.line(&unusable("unreadable")),
        UninstallError::Mismatch(_) => log.line(&unusable("mismatch")),
        UninstallError::Roots(_) => log.line(&unusable("not allowed")),
        UninstallError::Incomplete(report) => {
            log_kept(report, log);
            for item in report.report.problems() {
                log.line(&not_removed(env, item));
            }
        }
        UninstallError::Cleanup(_) => log.line("Cleanup failed."),
        UninstallError::MoveAway(e) => {
            let mut line = "The uninstaller could not be moved.".to_string();
            if let Some(code) = e.raw_os_error() {
                line.push_str(&format!(" (os error {code})"));
            }
            log.line(&line);
        }
    }
}

fn log_kept(report: &UninstallReport, log: &mut Log) {
    for path in &report.kept_files {
        log.line(&format!("Kept modified file: {}", path.display()));
    }
    for path in &report.kept_dirs {
        log.line(&format!("Kept folder: {}", path.display()));
    }
}

/// 一個沒有移除的項目在記錄檔裡的內容。
fn not_removed(env: &Env, item: &Item) -> String {
    let mut line = format!("Not removed: {}", item.op.name());
    if let Some(path) = path_of(env, &item.op) {
        line.push_str(&format!(" {}", path.display()));
    }
    if let Outcome::Failed(e) = &item.outcome
        && let Some(code) = e.raw_os_error()
    {
        line.push_str(&format!(" (os error {code})"));
    }
    line
}

/// 項目指到的檔案系統路徑。登錄表的項目沒有路徑。
fn path_of(env: &Env, op: &Op) -> Option<PathBuf> {
    match op {
        Op::CreateDir { path }
        | Op::CreateFile { path, .. }
        | Op::CreateShortcut { path }
        | Op::ReplaceFile { path, .. }
        | Op::RemoveFile { path, .. } => Some(path.clone()),
        Op::AddPathEntry { dir, .. } | Op::RemovePathEntry { dir, .. } => Some(dir.clone()),
        Op::CreateDesktopShortcut { name, .. } | Op::RemoveDesktopShortcut { name, .. } => {
            env.desktop_dir.as_ref().map(|d| d.join(name))
        }
        Op::AddFileType { exe, .. }
        | Op::RemoveFileType { exe, .. }
        | Op::AddAppCommand { exe }
        | Op::RemoveAppCommand { exe }
        | Op::AddSupportedType { exe, .. }
        | Op::RemoveSupportedType { exe, .. } => Some(exe.clone()),
        Op::RegCreateKey { .. } | Op::RegSetValue { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;

    use super::*;
    use crate::env::testing::TestEnv;
    use crate::journal::JournalError;
    use crate::product::LOGS_DIR_NAME;
    use crate::roots::{Reject, Rule};
    use crate::undo::Report;

    const APP: &str = "0123456789abcdef0123456789abcdef";

    fn incomplete() -> UninstallReport {
        UninstallReport {
            report: Report::default(),
            kept_files: Vec::new(),
            kept_dirs: Vec::new(),
            leftovers: None,
        }
    }

    #[test]
    fn 每一種錯誤的代碼() {
        let reject = Reject {
            rule: Rule::OutsideRoots,
            target: "x".into(),
        };
        for (error, code) in [
            (UninstallError::InUse(Vec::new()), Code::InUse),
            (
                UninstallError::NoJournal(PathBuf::from("x")),
                Code::UnknownInstall,
            ),
            (
                UninstallError::Journal(JournalError::Io(io::Error::other("x"))),
                Code::UnknownInstall,
            ),
            (UninstallError::Mismatch("x".into()), Code::UnknownInstall),
            (UninstallError::Roots(reject), Code::UnknownInstall),
            (UninstallError::Incomplete(incomplete()), Code::Incomplete),
            (UninstallError::Cleanup("x".into()), Code::Incomplete),
            (
                UninstallError::MoveAway(io::Error::other("x")),
                Code::Incomplete,
            ),
        ] {
            assert_eq!(code_of(&error), code, "{error:?}");
        }
    }

    /// 這個測試只能走到權限檢查。`elevated` 是 `false`，所以不會讀寫 HKLM。
    #[test]
    fn 正式的所有使用者範圍沒有權限() {
        let t = TestEnv::new();
        let machine = Env {
            reg_root: RegRoot::Hklm,
            ..t.env_all_users.clone()
        };
        let dir = machine.data_dir.join(APP);
        fs::create_dir_all(&dir).unwrap();
        let journal = dir.join(crate::journal::FILE_NAME);
        fs::write(&journal, b"record").unwrap();
        let exe = dir.join("uninstall.exe");

        let code = run(&Request {
            user: &t.env,
            machine: &machine,
            env: &machine,
            journal: &journal,
            exe: &exe,
            close_apps: CloseApps::Force,
            elevated: false,
        });

        assert_eq!(code, Code::NeedsAdmin);
        assert_eq!(fs::read(&journal).unwrap(), b"record");
        assert!(!machine.data_dir.join(LOGS_DIR_NAME).exists());
        let log = fs::read_to_string(
            t.env
                .data_dir
                .join(LOGS_DIR_NAME)
                .join(format!("{APP}-uninstall.log")),
        )
        .unwrap();
        assert!(log.contains("Administrator rights are required."), "{log}");
        assert!(log.trim_end().ends_with("Exit code: 10"), "{log}");
    }
}
