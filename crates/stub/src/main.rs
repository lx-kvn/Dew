#![windows_subsystem = "windows"]

//! 入口（任務單 009、016、020）。先用 `role::detect` 看自己是誰，再看參數選環境和模式：
//!
//! ```text
//! 安裝檔，雙擊（沒有參數）：  正式環境，開安裝畫面，裝到預設位置
//! 安裝檔，開畫面測試：       stub.exe --test-env <暫存根目錄> <HKCU 底下的測試機碼> [--log <檔案>]
//! 安裝檔，沒有畫面（測試）： stub.exe --install-to <資料夾> --test-env <暫存根目錄> <測試機碼> [--log <檔案>]
//! 解除安裝：                uninstall.exe --test-env <暫存根目錄> <測試機碼> [--log <檔案>]
//! ```
//!
//! 解除安裝會把自己複製到暫存資料夾、從那裡啟動並結束（任務單 015），暫存那份收到
//! `--uninstall-from <日誌> --parent <handle>`（只有 stub 自己會傳）才真的動手拆。
//! 解除安裝的畫面還沒接（任務單 021），正式環境的解除安裝先不動作。
//!
//! 有參數就一定要 `--test-env`，測試機碼一定要在 `Software\DewTest\` 底下，
//! 安裝資料夾一定要在暫存根目錄底下。結果寫進 `--log`（視窗程式沒有主控台）。

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

use stub::env::Env;
use stub::install::{self, Check, InstallError, InstallReport, Progress, TEST_REG_PREFIX};
use stub::journal::Op;
use stub::product::PRODUCT_NAME;
use stub::role::{self, Role};
use stub::self_delete::{self, ARG_FROM, ARG_PARENT};
use stub::ui::{self, Cause, Mode as UiMode, Notifier, Outcome as UiOutcome, Screen, Worker};
use stub::undo::{Outcome, Report};
use stub::uninstall::{self, UninstallError, UninstallReport};

/// 暫存那份的最後一行，整合測試靠這行知道它做完了。
const COPY_DONE: &str = "暫存那份結束";

#[derive(Debug, PartialEq, Eq)]
struct Args {
    install_to: Option<PathBuf>,
    test_root: PathBuf,
    reg_root: String,
    log: Option<PathBuf>,
    /// `--uninstall-from`：只有暫存那份會收到。
    from: Option<PathBuf>,
    /// `--parent`：只有暫存那份會收到。
    parent: Option<String>,
}

/// 這次是哪種身分（決定哪些參數可以出現）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Install,
    Uninstall,
    /// 交棒出去的暫存那份。
    Copy,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut install_to = None;
    let mut test_env = None;
    let mut log = None;
    let mut from = None;
    let mut parent = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--install-to" => {
                install_to = Some(PathBuf::from(
                    it.next().ok_or("--install-to 後面要接資料夾")?,
                ));
            }
            "--test-env" => {
                let root = it.next().ok_or("--test-env 後面要接暫存根目錄和測試機碼")?;
                let reg = it.next().ok_or("--test-env 後面要接暫存根目錄和測試機碼")?;
                test_env = Some((PathBuf::from(root), reg.clone()));
            }
            "--log" => log = Some(PathBuf::from(it.next().ok_or("--log 後面要接檔案")?)),
            ARG_FROM => {
                from = Some(PathBuf::from(
                    it.next().ok_or("--uninstall-from 後面要接日誌")?,
                ));
            }
            ARG_PARENT => parent = Some(it.next().ok_or("--parent 後面要接值")?.clone()),
            other => return Err(format!("不認得的參數：{other}")),
        }
    }
    let (test_root, reg_root) =
        test_env.ok_or("要加 --test-env <暫存根目錄> <測試機碼>（沒有任何參數才是正式環境）")?;

    if !(reg_root.starts_with(TEST_REG_PREFIX)
        && reg_root.len() > TEST_REG_PREFIX.len()
        && !reg_root.contains(".."))
    {
        return Err(format!(
            "測試機碼一定要在 {TEST_REG_PREFIX} 底下：{reg_root}"
        ));
    }
    let plain =
        |p: &Path| p.is_absolute() && !p.components().any(|c| matches!(c, Component::ParentDir));
    if !plain(&test_root) {
        return Err("暫存根目錄要是絕對路徑，而且不能有 ..".into());
    }
    if let Some(install_to) = &install_to {
        if !plain(install_to) {
            return Err("暫存根目錄和安裝資料夾都要是絕對路徑，而且不能有 ..".into());
        }
        if !install_to.starts_with(&test_root) || *install_to == test_root {
            return Err("安裝資料夾一定要在暫存根目錄底下".into());
        }
    }
    if let Some(from) = &from
        && !plain(from)
    {
        return Err("--uninstall-from 的日誌要是絕對路徑，而且不能有 ..".into());
    }
    Ok(Args {
        install_to,
        test_root,
        reg_root,
        log,
        from,
        parent,
    })
}

/// 參數決定的環境和模式。
#[derive(Debug, PartialEq, Eq)]
enum Launch {
    /// 沒有任何參數（雙擊）：正式環境，開畫面。
    Production,
    /// 只有 `--test-env`（可加 `--log`）：測試環境，開畫面。
    TestUi(Args),
    /// 有 `--install-to`、或交棒用的參數：測試環境，沒有畫面（照舊）。
    Headless(Args),
}

fn launch(argv: &[String]) -> Result<Launch, String> {
    if argv.is_empty() {
        return Ok(Launch::Production);
    }
    let args = parse(argv)?;
    Ok(
        if args.install_to.is_none() && args.from.is_none() && args.parent.is_none() {
            Launch::TestUi(args)
        } else {
            Launch::Headless(args)
        },
    )
}

/// 這個身分該有哪些參數、不該有哪些。
fn check_shape(args: &Args, kind: Kind) -> Result<(), String> {
    match kind {
        Kind::Install => {
            if args.install_to.is_none() {
                return Err("缺 --install-to <資料夾>".into());
            }
            if args.from.is_some() || args.parent.is_some() {
                return Err(format!(
                    "{ARG_FROM}、{ARG_PARENT} 只有暫存的解除安裝程式能用"
                ));
            }
        }
        Kind::Uninstall => {
            if args.install_to.is_some() {
                return Err("解除安裝不能加 --install-to".into());
            }
            if args.from.is_some() || args.parent.is_some() {
                return Err(format!(
                    "{ARG_FROM}、{ARG_PARENT} 只有暫存的解除安裝程式能用"
                ));
            }
        }
        Kind::Copy => {
            if args.install_to.is_some() {
                return Err("解除安裝不能加 --install-to".into());
            }
            if args.from.is_none() || args.parent.is_none() {
                return Err(format!("{ARG_FROM} 和 {ARG_PARENT} 要一起給"));
            }
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    // 第一件事：之後才載入的 DLL 一律只從 System32 找（匯入表裡的 DLL 由連結參數
    // /DEPENDENTLOADFLAG 負責，見 build.rs）。擋不住就不要繼續跑。
    // SAFETY: 沒有指標參數，只改這個行程之後載 DLL 的搜尋範圍。
    let lockdown = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };

    let argv: Vec<String> = std::env::args().skip(1).collect();
    // 參數錯的時候也要想辦法留下紀錄：先單獨找 --log。
    let early_log = argv
        .iter()
        .position(|a| a == "--log")
        .and_then(|i| argv.get(i + 1))
        .map(PathBuf::from);
    // 暫存那份：原檔已經寫過 log，要用附加的；它的最後一行固定是 COPY_DONE。
    let is_copy_run = argv.iter().any(|a| a == ARG_FROM);
    let mut out = early_log.as_ref().and_then(|p| {
        if is_copy_run {
            OpenOptions::new().create(true).append(true).open(p).ok()
        } else {
            File::create(p).ok()
        }
    });
    let mut say = |line: &str| {
        if let Some(f) = out.as_mut() {
            let _ = writeln!(f, "{line}");
            let _ = f.flush();
        }
    };
    let code = match lockdown {
        Err(e) => {
            say(&format!("無法鎖定 DLL 載入位置，不繼續執行：{e}"));
            2
        }
        Ok(()) => run(&argv, &mut say),
    };
    if is_copy_run {
        say(COPY_DONE);
    }
    ExitCode::from(code)
}

fn run(argv: &[String], say: &mut dyn FnMut(&str)) -> u8 {
    let launch = match launch(argv) {
        Ok(l) => l,
        Err(e) => {
            say(&format!("參數錯誤：{e}"));
            return 2;
        }
    };
    let env = match &launch {
        Launch::Production => match Env::current_user() {
            Ok(env) => env,
            Err(e) => {
                say(&format!("取得系統資料夾失敗：{e}"));
                show_error("無法取得系統資料夾，安裝無法開始。");
                return 2;
            }
        },
        Launch::TestUi(args) | Launch::Headless(args) => {
            let env = Env::for_test(&args.test_root, &args.reg_root);
            if let Err(e) = install::prepare_test_env(&env, &args.reg_root) {
                say(&format!("準備測試環境失敗：{e}"));
                return 2;
            }
            env
        }
    };
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            say(&format!("找不到自己的位置：{e}"));
            return 2;
        }
    };

    // 清掉之前留下的暫存那份（失敗不影響後面）。自己是暫存那份的話會跳過自己。
    let swept = self_delete::sweep(&env, &exe);
    say(&format!("清殘留：刪掉 {} 個", swept.removed.len()));
    for (p, why) in &swept.skipped {
        say(&format!("  沒刪 {}：{why}", p.display()));
    }

    // 暫存那份是從暫存資料夾啟動的，旁邊沒有日誌，不能用 detect 判斷。
    if let Launch::Headless(args) = &launch
        && (args.from.is_some() || args.parent.is_some())
    {
        if let Err(e) = check_shape(args, Kind::Copy) {
            say(&format!("參數錯誤：{e}"));
            return 2;
        }
        return run_copy(&env, args, &exe, say);
    }
    match role::detect(&exe) {
        Ok(Role::Install) => match &launch {
            Launch::Headless(args) => {
                if let Err(e) = check_shape(args, Kind::Install) {
                    say(&format!("參數錯誤：{e}"));
                    return 2;
                }
                run_install(&env, args, &exe, say)
            }
            Launch::Production | Launch::TestUi(_) => run_install_ui(&env, &exe, say),
        },
        Ok(Role::Uninstall { journal }) => match &launch {
            Launch::TestUi(args) | Launch::Headless(args) => {
                if let Err(e) = check_shape(args, Kind::Uninstall) {
                    say(&format!("參數錯誤：{e}"));
                    return 2;
                }
                run_hand_off(&env, args, &exe, &journal, say)
            }
            Launch::Production => {
                // 解除安裝的畫面是任務單 021，還沒接。
                say("正式環境的解除安裝還沒接上畫面");
                show_error("解除安裝的畫面還沒完成，目前無法使用。");
                2
            }
        },
        Err(e) => {
            say(&format!("判斷不出身分：{e}"));
            2
        }
    }
}

/// 視窗程式沒有主控台，畫面開不了的時候用系統訊息框說一句話。
fn show_error(text: &str) {
    // SAFETY: 兩個字串在呼叫期間都活著；沒有擁有者視窗。
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(PRODUCT_NAME),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// `check` 失敗時給使用者看的話（一句看得懂的，後面接原因）。
fn check_error_text(e: &InstallError) -> String {
    let lead = match e {
        InstallError::NoPayload => "這個安裝檔裡沒有要安裝的內容。請重新下載。",
        InstallError::Payload(_) => "安裝檔已損毀或不完整。請重新下載。",
        InstallError::PendingCorrupt(_) | InstallError::PendingMismatch(_) => {
            "上次安裝留下的紀錄無法讀取。為避免弄壞你的檔案，安裝已停止。"
        }
        InstallError::Roots(_) => "無法使用預設的安裝位置。",
        _ => "無法開始安裝。",
    };
    format!("{lead}\n\n{e}")
}

/// 畫面上要顯示的資料：已經裝過就直接顯示「已安裝」頁。
fn screen_for(check: &Check) -> Screen {
    let m = &check.manifest;
    Screen {
        mode: UiMode::Install,
        name: m.app_name.clone(),
        version: check
            .installed
            .as_ref()
            .and_then(|i| i.version.clone())
            .unwrap_or_else(|| m.app_version.clone()),
        install_path: check.install_dir.display().to_string(),
        icon_png: m.icon_png.clone(),
        already_installed: check.installed.is_some(),
    }
}

/// 安裝身分開畫面：先唯讀檢查，再由使用者把圖示拖進去才真的開始。
fn run_install_ui(env: &Env, exe: &Path, say: &mut dyn FnMut(&str)) -> u8 {
    let check = match install::check(env, exe) {
        Ok(c) => c,
        Err(e) => {
            say(&format!("安裝前檢查失敗：{e}"));
            show_error(&check_error_text(&e));
            return 1;
        }
    };
    say(&format!(
        "開畫面：{}，預設安裝到 {}{}",
        check.manifest.app_name,
        check.install_dir.display(),
        if check.installed.is_some() {
            "（已安裝）"
        } else {
            ""
        }
    ));
    let worker = InstallWorker {
        env: env.clone(),
        exe: exe.to_path_buf(),
        install_dir: check.install_dir.clone(),
        cancel: Arc::new(AtomicBool::new(false)),
        main_exe: Arc::new(Mutex::new(None)),
    };
    match ui::run(screen_for(&check), worker) {
        Ok(Some(UiOutcome::Installed)) => {
            say("成功");
            0
        }
        Ok(result) => {
            say(&format!("結束，沒有裝好：{result:?}"));
            1
        }
        Err(e) => {
            say(&format!("開不了安裝畫面：{e}"));
            show_error("無法開啟安裝畫面。");
            1
        }
    }
}

/// 畫面叫它做事：另一條執行緒呼叫安裝核心，進度和結果用 `Notifier` 送回畫面。
struct InstallWorker {
    env: Env,
    exe: PathBuf,
    install_dir: PathBuf,
    /// 畫面按關閉時設起來，核心會停下來並還原。
    cancel: Arc<AtomicBool>,
    /// 裝好後主程式的位置，給「開啟」用。
    main_exe: Arc<Mutex<Option<PathBuf>>>,
}

impl Worker for InstallWorker {
    fn start(&mut self, notify: Notifier) {
        let env = self.env.clone();
        let exe = self.exe.clone();
        let install_dir = self.install_dir.clone();
        let cancel = self.cancel.clone();
        let main_exe = self.main_exe.clone();
        let for_thread = notify.clone();
        let spawned = thread::Builder::new()
            .name("install".into())
            .spawn(move || {
                let mut progress = |p: Progress| {
                    if p.total_bytes > 0 {
                        for_thread.progress(p.done_bytes as f32 / p.total_bytes as f32);
                    }
                };
                let result =
                    install::install_watched(&env, &exe, &install_dir, &mut progress, &cancel);
                let (outcome, installed) = outcome_of(result, &install_dir);
                if let (Some(path), Ok(mut slot)) = (installed, main_exe.lock()) {
                    *slot = Some(path);
                }
                for_thread.done(outcome);
            });
        if spawned.is_err() {
            // 執行緒開不起來：什麼都還沒動。
            notify.done(UiOutcome::InstallRolledBack(Cause::Other));
        }
    }

    fn cancel(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }

    fn open_app(&mut self) {
        let Some(path) = self.main_exe.lock().ok().and_then(|p| p.clone()) else {
            return;
        };
        // SAFETY: 字串在呼叫期間都活著；沒有擁有者視窗，主程式在自己的資料夾裡執行。
        unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(path.as_os_str()),
                PCWSTR::null(),
                &HSTRING::from(self.install_dir.as_os_str()),
                SW_SHOWNORMAL,
            );
        }
    }
}

/// 安裝核心的結果對到畫面的結果。第二個是裝好後的主程式位置。
fn outcome_of(
    result: Result<InstallReport, InstallError>,
    install_dir: &Path,
) -> (UiOutcome, Option<PathBuf>) {
    let report = match result {
        Ok(r) => return (UiOutcome::Installed, Some(r.main_exe)),
        Err(e) => e,
    };
    let outcome = match report {
        InstallError::Cancelled => UiOutcome::Cancelled,
        InstallError::AlreadyInstalled { .. } => UiOutcome::AlreadyInstalled,
        InstallError::RolledBack { cause, .. } if cause.is_cancelled() => UiOutcome::Cancelled,
        InstallError::RolledBack { cause, .. } => UiOutcome::InstallRolledBack(cause_of(&*cause)),
        InstallError::RollbackIncomplete { report, note, .. } => {
            UiOutcome::InstallIncomplete(left_over(&report, note.as_deref(), install_dir))
        }
        InstallError::PreviousCleanupIncomplete { report } => {
            UiOutcome::InstallIncomplete(left_over(&report, None, install_dir))
        }
        other => UiOutcome::InstallRolledBack(cause_of(&other)),
    };
    (outcome, None)
}

/// 沿著錯誤鏈找出系統層的原因：磁碟滿了、檔案被擋住，其他都用通用說法。
fn cause_of(e: &(dyn std::error::Error + 'static)) -> Cause {
    use io::ErrorKind::{PermissionDenied, StorageFull};
    let mut blocked = false;
    let mut cur = Some(e);
    while let Some(err) = cur {
        if let Some(io_err) = err.downcast_ref::<io::Error>() {
            // 112 磁碟已滿、39 磁碟已滿（控制代碼）
            if io_err.kind() == StorageFull || matches!(io_err.raw_os_error(), Some(112 | 39)) {
                return Cause::DiskFull;
            }
            // 5 存取被拒、32 共用違規、33 鎖定違規
            if io_err.kind() == PermissionDenied || matches!(io_err.raw_os_error(), Some(32 | 33)) {
                blocked = true;
            }
        }
        cur = err.source();
    }
    if blocked {
        Cause::Blocked
    } else {
        Cause::Other
    }
}

/// 沒拆掉的項目，用使用者看得懂的話：檔案和資料夾寫相對安裝資料夾的路徑，
/// 登錄表和捷徑用白話。
fn left_over(report: &Report, note: Option<&str>, install_dir: &Path) -> Vec<String> {
    let mut left: Vec<String> = Vec::new();
    for item in report.problems() {
        let text = match &item.op {
            Op::CreateFile { path, .. } | Op::CreateDir { path } => {
                match path.strip_prefix(install_dir) {
                    Ok(rel) if rel.as_os_str().is_empty() => "安裝資料夾".to_string(),
                    Ok(rel) => rel.display().to_string(),
                    Err(_) => path.display().to_string(),
                }
            }
            Op::CreateShortcut { .. } => "開始功能表的捷徑".to_string(),
            Op::RegCreateKey { .. } | Op::RegSetValue { .. } => "登錄表中的項目".to_string(),
        };
        if !left.contains(&text) {
            left.push(text);
        }
    }
    if left.is_empty() {
        left.push(note.map_or_else(|| "部分已安裝的項目".to_string(), str::to_string));
    }
    left
}

fn run_install(env: &Env, args: &Args, exe: &Path, say: &mut dyn FnMut(&str)) -> u8 {
    let Some(install_to) = &args.install_to else {
        return 2;
    };
    say(&format!("安裝到：{}", install_to.display()));
    match install::install_logged(env, exe, install_to, &mut *say) {
        Ok(report) => {
            if let Some(prev) = &report.previous_cleanup {
                say(&format!("收拾了上次的安裝（{} 項）", prev.items.len()));
            }
            for w in &report.warnings {
                say(&format!("警告：{w}"));
            }
            say(&format!(
                "成功：{} 個檔案、{} bytes，主程式 {}",
                report.files,
                report.bytes,
                report.main_exe.display()
            ));
            0
        }
        Err(e) => {
            say(&format!("失敗：{e}"));
            let report = match &e {
                InstallError::RolledBack { report, .. }
                | InstallError::RollbackIncomplete { report, .. }
                | InstallError::PreviousCleanupIncomplete { report } => Some(report),
                _ => None,
            };
            if let Some(r) = report {
                for item in &r.items {
                    say(&format!("  還原 {}：{}", item.op.name(), item.outcome));
                }
            }
            1
        }
    }
}

/// 解除安裝的原檔：交給暫存那份就結束，自己不拆。
fn run_hand_off(
    env: &Env,
    args: &Args,
    exe: &Path,
    journal: &Path,
    say: &mut dyn FnMut(&str),
) -> u8 {
    // 原樣傳下去的參數：--test-env <根> <機碼> [--log <檔案>]
    let mut pass: Vec<OsString> = vec![
        "--test-env".into(),
        args.test_root.as_os_str().to_owned(),
        args.reg_root.clone().into(),
    ];
    if let Some(log) = &args.log {
        pass.push("--log".into());
        pass.push(log.as_os_str().to_owned());
    }
    match self_delete::hand_off(env, exe, journal, &pass) {
        Ok(h) => {
            say(&format!("交給暫存那份：{}", h.copy.display()));
            0
        }
        Err(e) => {
            say(&format!("交棒失敗：{e}"));
            2
        }
    }
}

/// 暫存那份：等原檔結束，然後照日誌拆。
fn run_copy(env: &Env, args: &Args, exe: &Path, say: &mut dyn FnMut(&str)) -> u8 {
    let (Some(journal), Some(parent)) = (&args.from, &args.parent) else {
        return 2;
    };
    // 自己不能有負載（有的話是安裝檔，不是解除安裝程式）。
    match payload::open(exe) {
        Ok(None) => {}
        Ok(Some(_)) => {
            say("身分不對：這支程式有安裝內容，不是解除安裝程式");
            return 2;
        }
        Err(e) => {
            say(&format!("讀不懂程式裡的安裝內容：{e}"));
            return 2;
        }
    }
    if !self_delete::is_handed_off_copy(env, exe) {
        say("身分不對：這支程式不在暫存資料夾的交棒位置，不動手");
        return 2;
    }
    if let Err(e) = self_delete::wait_for_parent(parent) {
        say(&format!("等原檔失敗：{e}"));
        return 2;
    }
    match uninstall::uninstall(env, journal) {
        Ok(r) => {
            say_done(&r, say);
            0
        }
        Err(e) => {
            say(&format!("失敗：{e}"));
            if let UninstallError::Incomplete(r) = &e {
                for item in &r.report.items {
                    say(&format!("  還原 {}：{}", item.op.name(), item.outcome));
                }
            }
            1
        }
    }
}

fn say_done(r: &UninstallReport, say: &mut dyn FnMut(&str)) {
    let done = r
        .report
        .items
        .iter()
        .filter(|i| matches!(i.outcome, Outcome::Done))
        .count();
    say(&format!("完成：拆掉 {done} 項"));
    if !r.kept_files.is_empty() {
        say("留下這些你改過的檔案：");
        for p in &r.kept_files {
            say(&format!("  {}", p.display()));
        }
    }
    if !r.kept_dirs.is_empty() {
        say("留下這些資料夾（裡面還有東西）：");
        for p in &r.kept_dirs {
            say(&format!("  {}", p.display()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn 正確的參數() {
        let a = parse(&v(&[
            "--install-to",
            r"C:\t\Programs\Foo",
            "--test-env",
            r"C:\t",
            r"Software\DewTest\abc",
            "--log",
            r"C:\t\log.txt",
        ]))
        .unwrap();
        assert_eq!(a.install_to, Some(PathBuf::from(r"C:\t\Programs\Foo")));
        assert_eq!(a.reg_root, r"Software\DewTest\abc");
        assert_eq!(a.log, Some(PathBuf::from(r"C:\t\log.txt")));
    }

    #[test]
    fn 危險的參數一律拒絕() {
        let ok = ["--install-to", r"C:\t\Foo", "--test-env", r"C:\t"];
        let with = |reg: &str| {
            let mut a = v(&ok);
            a.push(reg.to_string());
            parse(&a)
        };
        assert!(with(r"Software\DewTest\abc").is_ok());
        assert!(with(r"Software\Microsoft\Windows\CurrentVersion\Uninstall").is_err());
        assert!(with(r"Software\DewTest\").is_err());
        assert!(with(r"Software\DewTest\..\x").is_err());
        // 沒有 --test-env
        assert!(parse(&v(&["--install-to", r"C:\t\Foo"])).is_err());
        // 安裝資料夾不在暫存根目錄底下、相對路徑、有 ..
        for bad in [r"D:\other\Foo", r"C:\t", r"Foo", r"C:\t\..\x"] {
            let a = v(&[
                "--install-to",
                bad,
                "--test-env",
                r"C:\t",
                r"Software\DewTest\abc",
            ]);
            assert!(parse(&a).is_err(), "{bad}");
        }
        assert!(parse(&v(&["--bogus"])).is_err());
    }

    #[test]
    fn 解除安裝的參數() {
        let base = ["--test-env", r"C:\t", r"Software\DewTest\abc"];
        let a = parse(&v(&base)).unwrap();
        assert!(check_shape(&a, Kind::Uninstall).is_ok());
        assert!(check_shape(&a, Kind::Install).is_err()); // 缺 --install-to
        assert!(check_shape(&a, Kind::Copy).is_err()); // 缺交棒參數

        // 沒給 --test-env 一律拒絕
        assert!(parse(&v(&[])).is_err());
        assert!(parse(&v(&[ARG_FROM, r"C:\t\j", ARG_PARENT, "4"])).is_err());

        // 解除安裝不能有 --install-to，也不能有交棒用的參數
        let mut with_install = v(&base);
        with_install.extend(v(&["--install-to", r"C:\t\Foo"]));
        let a = parse(&with_install).unwrap();
        assert!(check_shape(&a, Kind::Uninstall).is_err());
        assert!(check_shape(&a, Kind::Copy).is_err());
        let mut with_from = v(&base);
        with_from.extend(v(&[ARG_FROM, r"C:\t\j", ARG_PARENT, "4"]));
        let a = parse(&with_from).unwrap();
        assert!(check_shape(&a, Kind::Uninstall).is_err());
        assert!(check_shape(&a, Kind::Install).is_err());
        assert!(check_shape(&a, Kind::Copy).is_ok());
        // 交棒參數要成對
        let mut only_from = v(&base);
        only_from.extend(v(&[ARG_FROM, r"C:\t\j"]));
        let a = parse(&only_from).unwrap();
        assert!(check_shape(&a, Kind::Copy).is_err());
    }

    #[test]
    fn 日誌和根目錄要是絕對路徑() {
        let ok = ["--test-env", r"C:\t", r"Software\DewTest\abc"];
        for bad in ["j", r"C:\t\..\j"] {
            let mut a = v(&ok);
            a.extend(v(&[ARG_FROM, bad, ARG_PARENT, "4"]));
            assert!(parse(&a).is_err(), "{bad}");
        }
        for root in ["t", r"C:\t\..\x"] {
            let a = v(&["--test-env", root, r"Software\DewTest\abc"]);
            assert!(parse(&a).is_err(), "{root}");
        }
    }

    // ---------- 020：環境和模式 ----------

    #[test]
    fn 沒有參數是正式環境() {
        assert_eq!(launch(&v(&[])), Ok(Launch::Production));
    }

    #[test]
    fn 只有_test_env_是測試環境開畫面() {
        let l = launch(&v(&["--test-env", r"C:\t", r"Software\DewTest\abc"])).unwrap();
        let Launch::TestUi(a) = l else {
            panic!("應該是 TestUi：{l:?}");
        };
        assert_eq!(a.test_root, PathBuf::from(r"C:\t"));
        assert_eq!(a.reg_root, r"Software\DewTest\abc");
        // 加 --log 還是一樣
        let l = launch(&v(&[
            "--test-env",
            r"C:\t",
            r"Software\DewTest\abc",
            "--log",
            r"C:\t\l.txt",
        ]))
        .unwrap();
        assert!(matches!(l, Launch::TestUi(_)), "{l:?}");
    }

    #[test]
    fn 有_install_to_或交棒參數是沒有畫面的那條() {
        let base = ["--test-env", r"C:\t", r"Software\DewTest\abc"];
        let mut a = v(&base);
        a.extend(v(&["--install-to", r"C:\t\Foo"]));
        assert!(matches!(launch(&a), Ok(Launch::Headless(_))));
        let mut a = v(&base);
        a.extend(v(&[ARG_FROM, r"C:\t\j", ARG_PARENT, "4"]));
        assert!(matches!(launch(&a), Ok(Launch::Headless(_))));
    }

    #[test]
    fn 有參數就要符合測試環境的規則() {
        // 機碼不在 Software\DewTest\ 底下
        for reg in [
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            r"Software\DewTest\",
            r"Software\DewTest\..\x",
            r"Software\Other",
        ] {
            assert!(launch(&v(&["--test-env", r"C:\t", reg])).is_err(), "{reg}");
        }
        // 暫存根目錄不是絕對路徑
        assert!(launch(&v(&["--test-env", "t", r"Software\DewTest\abc"])).is_err());
        // 只有 --log、沒有 --test-env：不當成正式環境
        assert!(launch(&v(&["--log", r"C:\t\l.txt"])).is_err());
        assert!(launch(&v(&["--bogus"])).is_err());
    }

    // ---------- 020：結果對到畫面 ----------

    use stub::journal::RegRoot;
    use stub::undo::{Item, Why};

    fn item(op: Op, outcome: Outcome) -> Item {
        Item {
            run: "r".into(),
            op,
            outcome,
        }
    }

    fn step_err(e: io::Error) -> InstallError {
        InstallError::Step {
            step: "寫檔案",
            source: Box::new(e),
        }
    }

    fn rolled_back(cause: InstallError) -> InstallError {
        InstallError::RolledBack {
            cause: Box::new(cause),
            report: Report::default(),
        }
    }

    #[test]
    fn 成功回報主程式位置() {
        let report = InstallReport {
            install_dir: PathBuf::from(r"C:\t\Foo"),
            main_exe: PathBuf::from(r"C:\t\Foo\a.exe"),
            shortcut: PathBuf::from(r"C:\t\s.lnk"),
            files: 1,
            bytes: 1,
            previous_cleanup: None,
            warnings: vec![],
        };
        let (o, exe) = outcome_of(Ok(report), Path::new(r"C:\t\Foo"));
        assert_eq!(o, UiOutcome::Installed);
        assert_eq!(exe, Some(PathBuf::from(r"C:\t\Foo\a.exe")));
    }

    #[test]
    fn 取消對到取消_已安裝對到已安裝頁() {
        let dir = Path::new(r"C:\t\Foo");
        let of = |e| outcome_of(Err(e), dir).0;
        assert_eq!(of(InstallError::Cancelled), UiOutcome::Cancelled);
        assert_eq!(
            of(rolled_back(InstallError::Cancelled)),
            UiOutcome::Cancelled
        );
        assert_eq!(
            of(InstallError::AlreadyInstalled { version: None }),
            UiOutcome::AlreadyInstalled
        );
    }

    #[test]
    fn 失敗已還原_看原因選說法() {
        let dir = Path::new(r"C:\t\Foo");
        let of = |e| outcome_of(Err(e), dir).0;
        let rb = |c| UiOutcome::InstallRolledBack(c);
        // 錯誤包了好幾層也找得到
        let disk = io::Error::from_raw_os_error(112);
        assert_eq!(of(rolled_back(step_err(disk))), rb(Cause::DiskFull));
        let full = io::Error::from(io::ErrorKind::StorageFull);
        assert_eq!(of(rolled_back(step_err(full))), rb(Cause::DiskFull));
        for code in [5, 32, 33] {
            let e = io::Error::from_raw_os_error(code);
            assert_eq!(of(rolled_back(step_err(e))), rb(Cause::Blocked), "{code}");
        }
        assert_eq!(
            of(rolled_back(step_err(io::Error::other("x")))),
            rb(Cause::Other)
        );
        // 沒有動手之前的其他錯誤：通用說法
        assert_eq!(of(InstallError::NoPayload), rb(Cause::Other));
        assert_eq!(
            of(InstallError::DirNotEmpty {
                path: PathBuf::from("x")
            }),
            rb(Cause::Other)
        );
    }

    #[test]
    fn 沒拆乾淨列出項目_檔案寫相對路徑() {
        let dir = PathBuf::from(r"C:\t\Foo");
        let failed = || Outcome::Failed(io::Error::other("busy"));
        let report = Report {
            items: vec![
                item(
                    Op::CreateFile {
                        path: dir.join("data").join("a.bin"),
                        size: 1,
                        crc32: 0,
                    },
                    failed(),
                ),
                item(
                    Op::CreateFile {
                        path: dir.join("b.dll"),
                        size: 1,
                        crc32: 0,
                    },
                    Outcome::Kept(Why::Modified), // 故意留下，不算沒拆掉
                ),
                item(Op::CreateDir { path: dir.clone() }, failed()),
                item(
                    Op::CreateShortcut {
                        path: PathBuf::from(r"C:\t\s.lnk"),
                    },
                    failed(),
                ),
                item(
                    Op::RegCreateKey {
                        root: RegRoot::Hkcu,
                        key: "k".into(),
                    },
                    failed(),
                ),
                item(
                    Op::RegSetValue {
                        root: RegRoot::Hkcu,
                        key: "k".into(),
                        name: "n".into(),
                        prev: None,
                    },
                    failed(),
                ),
                item(
                    Op::CreateFile {
                        path: PathBuf::from(r"D:\elsewhere\x"),
                        size: 1,
                        crc32: 0,
                    },
                    failed(),
                ),
            ],
        };
        let err = InstallError::RollbackIncomplete {
            cause: Box::new(InstallError::Cancelled),
            report,
            note: None,
        };
        let (o, _) = outcome_of(Err(err), &dir);
        assert_eq!(
            o,
            UiOutcome::InstallIncomplete(vec![
                r"data\a.bin".into(),
                "安裝資料夾".into(),
                "開始功能表的捷徑".into(),
                "登錄表中的項目".into(),
                r"D:\elsewhere\x".into(),
            ])
        );
        // 沒有可列的項目時也不能給空清單
        let err = InstallError::RollbackIncomplete {
            cause: Box::new(InstallError::NoPayload),
            report: Report::default(),
            note: None,
        };
        let (o, _) = outcome_of(Err(err), &dir);
        assert!(matches!(o, UiOutcome::InstallIncomplete(l) if l.len() == 1));
    }
}
