// 安裝檔和解除安裝程式不能跳出命令列視窗。測試程式保留主控台子系統，否則它啟動的主控台
// 程式（例如 `cmd`）會各自開啟新的終端機視窗，搶走正在使用電腦的人的焦點。
#![cfg_attr(not(test), windows_subsystem = "windows")]

//! 入口（任務單 009、016、020）。先用 `role::detect` 看自己是誰，再看參數選環境和模式：
//!
//! ```text
//! 安裝檔，雙擊（沒有參數）：  正式環境，開安裝畫面，裝到預設位置
//! 安裝檔，開畫面測試：       stub.exe --test-env <暫存根目錄> <HKCU 底下的測試機碼> [--log <檔案>] [--lang <語言>]
//! 安裝檔，沒有畫面（測試）： stub.exe --install-to <資料夾> --test-env <暫存根目錄> <測試機碼> [--log <檔案>]
//! 解除安裝，雙擊（沒有參數）：正式環境
//! 解除安裝，開畫面測試：     uninstall.exe --test-env <暫存根目錄> <測試機碼> [--log <檔案>] [--lang <語言>]
//! 解除安裝，沒有畫面（測試）：uninstall.exe --test-env <暫存根目錄> <測試機碼> [--log <檔案>] --no-ui
//! 解除安裝，無訊息模式：     uninstall.exe /quiet [/closeapps] [/forcecloseapps] [--test-env <暫存根目錄> <測試機碼>]
//! 安裝檔，無訊息模式：       stub.exe /quiet [/currentuser | /allusers] [/dir=<資料夾>] [/closeapps] [/forcecloseapps] [/allowdowngrade] [--test-env <暫存根目錄> <測試機碼>]
//! ```
//!
//! 有任何以 `/` 開頭的參數時是無訊息模式（ADR-0019），不顯示任何視窗和訊息框，結果以結束代碼
//! 和記錄檔回報。解除安裝由解除安裝資料夾裡的原檔在同一個行程完成，不複製到暫存資料夾。安裝檔
//! 也在同一個行程安裝，不啟動寫檔程式，安裝完成後不開啟 App。第一次安裝可以用 `/dir` 指定
//! 安裝資料夾；App 已經安裝時，`/dir` 必須和目前的位置相同。
//! 參數含有無法轉換成文字的內容時，以結束代碼 2 結束。
//!
//! 寫檔程式（任務單 095）：      stub.exe --worker <管道名稱> <畫面 pid> --install-to <資料夾> [--test-env <暫存根目錄> <測試機碼>] [--log <檔案>]
//! 寫檔程式解除安裝（任務單 097）：uninstall.exe --worker <管道名稱> <畫面 pid> --uninstall [--test-env <暫存根目錄> <測試機碼>] [--log <檔案>]
//!
//! 範圍是整台電腦而且要開畫面時，解除安裝資料夾裡的原檔直接開啟畫面，不建立暫存那份
//! （任務單 109）。一般權限的程式寫得進暫存資料夾，可以在啟動之前換掉複本，藉此取得系統管理員
//! 權限。
//!
//! 其他情況的原檔不開畫面：把自己複製到暫存資料夾、從那裡啟動並結束（任務單 015）。
//! 暫存那份收到 `--uninstall-from <日誌> --parent <handle>`（只有 stub 自己會傳）才真的動手拆，
//! 原檔收到的測試參數原樣跟在後面（正式環境就只有這兩個）。暫存那份開「拖到資源回收筒」的
//! 畫面（任務單 021），有 `--no-ui` 才照 016 不開畫面直接拆（整合測試用）。
//! 暫存那份依照日誌的位置選擇範圍。範圍是整台電腦時，畫面以系統管理員權限啟動解除安裝
//! 資料夾裡的寫檔程式（任務單 106）。
//!
//! 除了暫存那份的那兩個參數和無訊息模式的參數，有參數就一定要 `--test-env`，測試機碼一定要在
//! `Software\DewTest\` 底下，安裝資料夾一定要在暫存根目錄底下。結果寫進 `--log`（視窗程式沒有主控台）。
//!
//! `--lang <zh-TW|zh-CN|en|ja>` 指定畫面和訊息框的語言（任務單 116），只能和 `--test-env` 一起
//! 使用。沒有指定時使用系統的語言。解除安裝時重新讀取系統的語言，不記錄安裝時的語言。暫存那份
//! 解除安裝程式會收到原檔的 `--lang`。寫檔程式不顯示任何文字，所以不接受這個參數。
//!
//! 發佈用的版本在有系統管理員權限時不接受 `--test-env`、`--log`、`--no-ui`、`--lang`，程式直接
//! 以結束碼 2 結束（任務單 110、116）。前三個參數可以讓提升權限的程式在呼叫者指定的位置寫入或
//! 刪除檔案。
//! 除錯版不受這項限制，因為整合測試使用除錯版，而 GitHub Actions 的執行環境一律有系統管理員權限。

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    ShellExecuteExW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL,
};
use windows::core::{HSTRING, PCWSTR, w};

use ::ui::i18n::Text;

use payload::{InstallScope, UninstallScreen};
use stub::busy::{BusyApp, BusyKind, joined_names};
use stub::elevated::{
    self, DriveError, Driven, Event, Finished, RemoteDesktop, RemoteRecycle, Sender, ToUi,
    ToWorker, WireCause, WorkerProcess,
};
use stub::end_apps::{self, Ended};
use stub::env::{Env, Scope};
use stub::install::place::PlaceError;
use stub::install::{
    self, BlockedWhy, Check, Conflict, DesktopShortcut, InstallError, InstallReport,
    Kind as CheckKind, Progress, ScopeCheck, ScopeDecision, TEST_REG_PREFIX,
};
use stub::item::Item;
use stub::journal::{self, Op, RegRoot};
use stub::ops::file_type;
use stub::ops::path_env;
use stub::ops::registry;
use stub::product::PRODUCT_NAME;
use stub::role::{self, Role};
use stub::roots::{self, AllowedRoots};
use stub::secure;
use stub::self_delete::{self, ARG_FROM, ARG_PARENT};
use stub::silent::{self, args::Job, code::Code};
use stub::ui::{
    self, AppIcon, Arrow, Background, Blocked, Cause, ConflictPrompt, InstallKind, Lang, Location,
    LocationReason, Mode as UiMode, Notifier, Outcome as UiOutcome, ScopeOption, ScopeTarget,
    Screen, Worker, texts,
};
use stub::undo::{Outcome, Report};
use stub::uninstall::recycle::{Bin, BinError, Capacity, Leftovers, Recycled};
use stub::uninstall::shell_bin::ShellBin;
use stub::uninstall::{self, UninstallError, UninstallReport};
use stub::version::VersionOrder;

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
    /// `--no-ui`：不開畫面（解除安裝的整合測試用）。只有測試環境能用。
    no_ui: bool,
    /// `--lang`：指定畫面和訊息框的語言。只有測試環境能用。
    lang: Option<Lang>,
}

/// `--lang` 接受的值。
const LANG_ARGS: [(&str, Lang); 4] = [
    ("zh-TW", Lang::ZhTw),
    ("zh-CN", Lang::ZhCn),
    ("en", Lang::En),
    ("ja", Lang::Ja),
];

/// 畫面和訊息框使用的語言：有 `--lang` 時使用指定的語言，否則使用系統的語言。
fn ui_lang(test: Option<&Args>) -> Lang {
    test.and_then(|a| a.lang).unwrap_or_else(Lang::system)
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
    let mut no_ui = false;
    let mut lang = None;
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
            "--no-ui" => no_ui = true,
            "--lang" => {
                if lang.is_some() {
                    return Err("--lang 只能出現一次".into());
                }
                let value = it.next().ok_or("--lang 後面要接語言")?;
                let (_, chosen) = LANG_ARGS
                    .iter()
                    .find(|(name, _)| name == value)
                    .ok_or_else(|| format!("不認得的語言：{value}"))?;
                lang = Some(*chosen);
            }
            other => return Err(format!("不認得的參數：{other}")),
        }
    }
    let (test_root, reg_root) =
        test_env.ok_or("要加 --test-env <暫存根目錄> <測試機碼>（沒有任何參數才是正式環境）")?;

    check_test_env(&test_root, &reg_root)?;
    if let Some(install_to) = &install_to {
        check_install_in_root(install_to, &test_root)?;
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
        no_ui,
        lang,
    })
}

/// 測試機碼一定要在測試前綴底下，暫存根目錄要是乾淨的絕對路徑。`parse` 和 `parse_worker` 共用。
fn check_test_env(test_root: &Path, reg_root: &str) -> Result<(), String> {
    if !(reg_root.starts_with(TEST_REG_PREFIX)
        && reg_root.len() > TEST_REG_PREFIX.len()
        && !reg_root.contains(".."))
    {
        return Err(format!(
            "測試機碼一定要在 {TEST_REG_PREFIX} 底下：{reg_root}"
        ));
    }
    if !plain(test_root) {
        return Err("暫存根目錄要是絕對路徑，而且不能有 ..".into());
    }
    Ok(())
}

/// 安裝資料夾要是乾淨的絕對路徑，而且在暫存根目錄底下、不等於它。`parse` 和 `parse_worker` 共用。
fn check_install_in_root(install_to: &Path, test_root: &Path) -> Result<(), String> {
    if !plain(install_to) {
        return Err("暫存根目錄和安裝資料夾都要是絕對路徑，而且不能有 ..".into());
    }
    if !install_to.starts_with(test_root) || *install_to == *test_root {
        return Err("安裝資料夾一定要在暫存根目錄底下".into());
    }
    Ok(())
}

/// 絕對路徑、而且沒有 `..`。
fn plain(p: &Path) -> bool {
    p.is_absolute() && !p.components().any(|c| matches!(c, Component::ParentDir))
}

/// 參數決定的環境和模式。
#[derive(Debug, PartialEq, Eq)]
enum Launch {
    /// 沒有任何參數（雙擊）：正式環境，開畫面。
    Production,
    /// 剛好只有 `--uninstall-from <日誌> --parent <值>`：正式環境交棒出去的暫存那份，開畫面。
    ProductionCopy { from: PathBuf, parent: String },
    /// 有 `--test-env`、沒有 `--install-to` 和 `--no-ui`：測試環境，開畫面。
    TestUi(Args),
    /// 有 `--install-to` 或 `--no-ui`：測試環境，沒有畫面（照舊）。
    Headless(Args),
    /// `--worker`：以系統管理員權限執行的寫檔程式（任務單 095）。
    Worker(WorkerArgs),
    /// 有以 `/` 開頭的參數：無訊息模式（任務單 156）。
    Silent {
        /// 以 `/` 開頭的參數，還沒有解析。
        args: Vec<String>,
        /// `--test-env` 的兩個值。沒有時是正式環境。
        test: Option<(PathBuf, String)>,
    },
}

/// 寫檔程式的參數。
#[derive(Debug, PartialEq, Eq)]
struct WorkerArgs {
    /// 管道的完整名稱。格式由 `elevated::connect` 檢查，這裡不檢查。
    pipe: String,
    /// 安裝畫面的 pid。
    ui_pid: u32,
    job: WorkerJob,
    /// `--test-env` 的兩個值。沒有時是正式環境。
    test: Option<(PathBuf, String)>,
    log: Option<PathBuf>,
}

/// 寫檔程式要做的事。
#[derive(Debug, PartialEq, Eq)]
enum WorkerJob {
    Install {
        install_to: PathBuf,
    },
    /// 解除安裝自己所在的解除安裝資料夾對應的程式。
    Uninstall,
}

/// 解析 `--worker` 後面的參數（不含 `--worker` 本身）。
fn parse_worker(args: &[String]) -> Result<WorkerArgs, String> {
    let (Some(pipe), Some(pid)) = (args.first(), args.get(1)) else {
        return Err("--worker 後面要接管道名稱和畫面的 pid".into());
    };
    let ui_pid = match pid.parse::<u32>() {
        Ok(n) if n != 0 => n,
        _ => return Err("畫面的 pid 不正確".into()),
    };
    let mut install_to: Option<PathBuf> = None;
    let mut test: Option<(PathBuf, String)> = None;
    let mut log: Option<PathBuf> = None;
    let mut uninstall = false;
    let mut it = args[2..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--install-to" => {
                if install_to.is_some() {
                    return Err("--install-to 只能出現一次".into());
                }
                install_to = Some(PathBuf::from(
                    it.next().ok_or("--install-to 後面要接資料夾")?,
                ));
            }
            "--test-env" => {
                if test.is_some() {
                    return Err("--test-env 只能出現一次".into());
                }
                let root = it.next().ok_or("--test-env 後面要接暫存根目錄和測試機碼")?;
                let reg = it.next().ok_or("--test-env 後面要接暫存根目錄和測試機碼")?;
                test = Some((PathBuf::from(root), reg.clone()));
            }
            "--log" => {
                if log.is_some() {
                    return Err("--log 只能出現一次".into());
                }
                log = Some(PathBuf::from(it.next().ok_or("--log 後面要接檔案")?));
            }
            "--uninstall" => {
                if uninstall {
                    return Err("--uninstall 只能出現一次".into());
                }
                uninstall = true;
            }
            other => return Err(format!("不認得的參數：{other}")),
        }
    }
    let job = if uninstall {
        if install_to.is_some() {
            return Err("--uninstall 和 --install-to 不能一起使用".into());
        }
        WorkerJob::Uninstall
    } else {
        let install_to = install_to.ok_or("缺 --install-to <資料夾>")?;
        if !plain(&install_to) {
            return Err("安裝資料夾要是絕對路徑，而且不能有 ..".into());
        }
        WorkerJob::Install { install_to }
    };
    if let Some((root, reg)) = &test {
        check_test_env(root, reg)?;
        if let WorkerJob::Install { install_to } = &job {
            check_install_in_root(install_to, root)?;
        }
    }
    Ok(WorkerArgs {
        pipe: pipe.clone(),
        ui_pid,
        job,
        test,
        log,
    })
}

fn launch(argv: &[String]) -> Result<Launch, String> {
    if argv.is_empty() {
        return Ok(Launch::Production);
    }
    // 寫檔程式：`--worker` 一定是第一個參數。
    if argv[0] == "--worker" {
        return parse_worker(&argv[1..]).map(Launch::Worker);
    }
    // 正式環境的暫存那份：hand_off 傳的順序就是這樣，後面沒有別的參數。
    if let [f, from, p, parent] = argv
        && f == ARG_FROM
        && p == ARG_PARENT
    {
        let from = PathBuf::from(from);
        if !plain(&from) {
            return Err("--uninstall-from 的日誌要是絕對路徑，而且不能有 ..".into());
        }
        return Ok(Launch::ProductionCopy {
            from,
            parent: parent.clone(),
        });
    }
    if silent::args::is_silent(argv) {
        return parse_silent(argv);
    }
    let args = parse(argv)?;
    Ok(if args.install_to.is_some() || args.no_ui {
        Launch::Headless(args)
    } else {
        Launch::TestUi(args)
    })
}

/// 分開無訊息模式的參數和測試環境。以 `/` 開頭的參數之外，只接受一組 `--test-env`。
fn parse_silent(argv: &[String]) -> Result<Launch, String> {
    let mut args = Vec::new();
    let mut test: Option<(PathBuf, String)> = None;
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        if a == "--test-env" {
            if test.is_some() {
                return Err("--test-env 只能出現一次".into());
            }
            let root = it.next().ok_or("--test-env 後面要接暫存根目錄和測試機碼")?;
            let reg = it.next().ok_or("--test-env 後面要接暫存根目錄和測試機碼")?;
            test = Some((PathBuf::from(root), reg.clone()));
        } else if a.starts_with('/') {
            args.push(a.clone());
        } else {
            return Err(format!("不認得的參數：{a}"));
        }
    }
    if let Some((root, reg)) = &test {
        check_test_env(root, reg)?;
    }
    Ok(Launch::Silent { args, test })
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

/// 只有測試才會用到的參數。正式的流程不會傳這些參數。
const TEST_ONLY_ARGS: [&str; 4] = ["--test-env", "--log", "--no-ui", "--lang"];

/// 要不要因為測試用的參數而拒絕執行。
///
/// 除錯版一律不拒絕。發佈版只在參數含有 [`TEST_ONLY_ARGS`] 時查詢權限，有系統管理員權限或
/// 查不到權限時拒絕。
fn refuses_test_args(
    argv: &[String],
    debug_build: bool,
    elevation: impl FnOnce() -> io::Result<bool>,
) -> bool {
    if debug_build || !argv.iter().any(|a| TEST_ONLY_ARGS.contains(&a.as_str())) {
        return false;
    }
    // 無法確認權限時當成有權限。
    elevation().unwrap_or(true)
}

fn main() -> ExitCode {
    // 第一件事：之後才載入的 DLL 一律只從 System32 找（匯入表裡的 DLL 由連結參數
    // /DEPENDENTLOADFLAG 負責，見 build.rs）。擋不住就不要繼續跑。
    // SAFETY: 沒有指標參數，只改這個行程之後載 DLL 的搜尋範圍。
    let lockdown = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };

    // 參數含有無法轉換成文字的內容時直接結束，不寫入任何檔案。`std::env::args` 遇到這種
    // 參數時會 panic，所以使用 `args_os`。
    let argv: Result<Vec<String>, OsString> = std::env::args_os()
        .skip(1)
        .map(OsString::into_string)
        .collect();
    let Ok(argv) = argv else {
        return ExitCode::from(Code::BadArgs.value());
    };
    // 這項檢查要在建立或開啟任何檔案之前執行。拒絕時不寫記錄、不顯示訊息框，也不寫入任何
    // 檔案或登錄表，因為寫記錄本身就會寫入呼叫者指定的位置。
    if refuses_test_args(&argv, cfg!(debug_assertions), secure::elevation) {
        return ExitCode::from(2);
    }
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
        Launch::Production | Launch::ProductionCopy { .. } => match Env::current_user() {
            Ok(env) => env,
            Err(e) => {
                say(&format!("取得系統資料夾失敗：{e}"));
                show_error(ui_lang(None), texts::ERR_SYSTEM_FOLDERS, error_code(&e));
                return 2;
            }
        },
        // 寫檔程式不清殘留、不開視窗，也不建立一般的環境。
        Launch::Worker(args) => return run_worker(args, say),
        // 無訊息模式在這裡分開，因為下面的流程失敗時會顯示訊息框。
        Launch::Silent { args, test } => return run_silent(args, test.as_ref(), say),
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
    // 暫存那份一律在目前使用者的暫存資料夾，所以這裡和交棒都使用目前使用者的環境。
    let swept = self_delete::sweep(&env, &exe);
    say(&format!("清殘留：刪掉 {} 個", swept.removed.len()));
    for (p, why) in &swept.skipped {
        say(&format!("  沒刪 {}：{why}", p.display()));
    }
    // 目前使用者範圍的無訊息解除安裝會把 uninstall.exe 留在 `_trash`。
    sweep_trash(&env, say);

    // 暫存那份是從暫存資料夾啟動的，旁邊沒有日誌，不能用 detect 判斷。
    let test_args = match &launch {
        // 寫檔程式在上面已經回傳，不會走到這裡。
        Launch::Production | Launch::Worker(_) | Launch::Silent { .. } => None,
        Launch::ProductionCopy { from, parent } => {
            let Some(machine) = machine_env(None, say) else {
                return 2;
            };
            return run_copy(&env, &machine, from, parent, None, &exe, say);
        }
        Launch::TestUi(args) | Launch::Headless(args) => Some(args),
    };
    if let Some(args) = test_args
        && (args.from.is_some() || args.parent.is_some())
    {
        if let Err(e) = check_shape(args, Kind::Copy) {
            say(&format!("參數錯誤：{e}"));
            return 2;
        }
        let (Some(from), Some(parent)) = (&args.from, &args.parent) else {
            return 2;
        };
        let Some(machine) = machine_env(test_args, say) else {
            return 2;
        };
        return run_copy(&env, &machine, from, parent, test_args, &exe, say);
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
            _ => {
                // 安裝身分只有開安裝畫面時才需要整台電腦範圍的環境。
                let Some(machine) = machine_env(test_args, say) else {
                    return 2;
                };
                run_install_ui(&env, &machine, &exe, test_args, say)
            }
        },
        Ok(Role::Uninstall { journal }) => {
            if let Some(args) = test_args
                && let Err(e) = check_shape(args, Kind::Uninstall)
            {
                say(&format!("參數錯誤：{e}"));
                return 2;
            }
            let ui = !matches!(launch, Launch::Headless(_));
            if ui {
                let Some(machine) = machine_env(test_args, say) else {
                    return 2;
                };
                let chosen = uninstall_env(&env, &machine, &journal);
                if opens_in_place(chosen, ui) {
                    return run_in_place(chosen, &journal, test_args, say);
                }
            }
            run_hand_off(&env, test_args, ui, &exe, &journal, say)
        }
        Err(e) => {
            say(&format!("判斷不出身分：{e}"));
            2
        }
    }
}

/// 無訊息模式（任務單 156、157）。傳回 ADR-0019 的結束代碼。
///
/// 這個函式和它呼叫的函式不能使用 `show_error`、`machine_env` 或任何 `ui` 的視窗。
fn run_silent(args: &[String], test: Option<&(PathBuf, String)>, say: &mut dyn FnMut(&str)) -> u8 {
    let refused = Code::BadArgs.value();
    let (user, machine) = match test {
        Some((root, reg)) => {
            let user = Env::for_test(root, reg);
            let machine = Env::for_test_all_users(root, reg);
            if let Err(e) = install::prepare_test_env(&user, reg)
                .and_then(|()| install::prepare_test_env(&machine, reg))
            {
                say(&format!("準備測試環境失敗：{e}"));
                return refused;
            }
            (user, machine)
        }
        None => match (Env::current_user(), Env::all_users()) {
            (Ok(user), Ok(machine)) => (user, machine),
            (Err(e), _) | (_, Err(e)) => {
                say(&format!("取得系統資料夾失敗：{e}"));
                return refused;
            }
        },
    };
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            say(&format!("找不到自己的位置：{e}"));
            return refused;
        }
    };
    let swept = self_delete::sweep(&user, &exe);
    say(&format!("清殘留：刪掉 {} 個", swept.removed.len()));
    let journal = match role::detect(&exe) {
        Ok(Role::Uninstall { journal }) => journal,
        Ok(Role::Install) => {
            let parsed = match silent::args::parse(Job::Install, args) {
                Ok(parsed) => parsed,
                Err(e) => {
                    say(&format!("參數錯誤：{e}"));
                    return refused;
                }
            };
            return silent::install::run(&silent::install::Request {
                user: &user,
                machine: &machine,
                exe: &exe,
                args: &parsed,
                elevated: secure::is_elevated(),
                local_system: secure::is_local_system(),
            })
            .value();
        }
        Err(e) => {
            say(&format!("判斷不出身分：{e}"));
            return refused;
        }
    };
    let parsed = match silent::args::parse(Job::Uninstall, args) {
        Ok(parsed) => parsed,
        Err(e) => {
            say(&format!("參數錯誤：{e}"));
            return refused;
        }
    };
    silent::uninstall::run(&silent::uninstall::Request {
        user: &user,
        machine: &machine,
        env: uninstall_env(&user, &machine, &journal),
        journal: &journal,
        exe: &exe,
        close_apps: parsed.close_apps,
        elevated: secure::is_elevated(),
    })
    .value()
}

/// 建立畫面行程使用的整台電腦範圍環境。`test` 是 `None` 時是正式環境。
/// 失敗時寫入記錄（正式環境另外顯示訊息框）並回傳 `None`，呼叫的人以結束碼 2 結束。
fn machine_env(test: Option<&Args>, say: &mut dyn FnMut(&str)) -> Option<Env> {
    match test {
        Some(args) => {
            let machine = Env::for_test_all_users(&args.test_root, &args.reg_root);
            if let Err(e) = install::prepare_test_env(&machine, &args.reg_root) {
                say(&format!("準備測試環境失敗：{e}"));
                return None;
            }
            Some(machine)
        }
        None => match Env::all_users() {
            Ok(machine) => Some(machine),
            Err(e) => {
                say(&format!("取得系統資料夾失敗：{e}"));
                show_error(ui_lang(None), texts::ERR_SYSTEM_FOLDERS, error_code(&e));
                None
            }
        },
    }
}

/// 視窗程式沒有主控台，畫面開不了的時候用系統訊息框說一句話。
///
/// 訊息框不附上錯誤的原文，原文由呼叫的人先以 `say` 寫入記錄。
fn show_error(lang: Lang, text: Text, code: Option<u32>) {
    let mut message = text.get(lang).to_string();
    if let Some(code) = code {
        message.push_str(&format!("\n\n(0x{code:08X})"));
    }
    // SAFETY: 兩個字串在呼叫期間都活著；沒有擁有者視窗。
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message.as_str()),
            &HSTRING::from(PRODUCT_NAME),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// 沿著錯誤鏈找到第一個有 Windows 錯誤碼的 `io::Error`，轉成 `0x8007xxxx`。原始值是負數時
/// 本身就是 `HRESULT`，直接使用它的位元。找不到時回傳 `None`。
fn error_code(e: &(dyn std::error::Error + 'static)) -> Option<u32> {
    let mut cur = Some(e);
    while let Some(err) = cur {
        if let Some(raw) = err
            .downcast_ref::<io::Error>()
            .and_then(io::Error::raw_os_error)
        {
            return Some(if raw < 0 {
                raw as u32
            } else {
                0x8007_0000 | (raw as u32 & 0xFFFF)
            });
        }
        cur = err.source();
    }
    None
}

/// `check` 失敗時給使用者看的話。
fn check_error_text(e: &InstallError) -> Text {
    match e {
        InstallError::NoPayload => texts::ERR_NO_PAYLOAD,
        InstallError::Payload(_) => texts::ERR_PAYLOAD,
        InstallError::PendingCorrupt(_) | InstallError::PendingMismatch(_) => texts::ERR_PENDING,
        InstallError::Roots(_) => texts::ERR_ROOTS,
        _ => texts::ERR_START,
    }
}

/// 核心的安裝種類對到畫面的種類。第二個值是 `true` 時要顯示「已安裝」頁並擋下來
/// （只有 `CheckKind::Unrecognized`）。`Reinstall` 沒有帶版本，所以另外收已安裝的版本。
fn ui_kind(
    kind: &CheckKind,
    order: Option<VersionOrder>,
    installed_version: &str,
) -> (InstallKind, bool) {
    match kind {
        CheckKind::Fresh => (InstallKind::Fresh, false),
        CheckKind::Upgrade { from } if order == Some(VersionOrder::Unknown) => {
            (InstallKind::Unordered { from: from.clone() }, false)
        }
        CheckKind::Upgrade { from } => (InstallKind::Upgrade { from: from.clone() }, false),
        CheckKind::Reinstall => (
            InstallKind::Reinstall {
                from: installed_version.to_string(),
            },
            false,
        ),
        CheckKind::Downgrade { from } => (InstallKind::Downgrade { from: from.clone() }, false),
        CheckKind::Unrecognized => (InstallKind::Fresh, true),
    }
}

/// 撞名的資訊轉成畫面要顯示的字。資料夾名稱取路徑的最後一段（`file_name`）。
fn conflict_prompt(c: &Conflict) -> ConflictPrompt {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    ConflictPrompt {
        existing: name(&c.existing).unwrap_or_default(),
        proposed: c.proposed.as_deref().and_then(name),
        proposed_path: c.proposed.as_ref().map(|p| p.display().to_string()),
    }
}

/// 一個範圍的畫面資料：認不得的安裝才直接顯示「已安裝」頁。
fn screen_from_check(check: &Check, lang: Lang) -> Screen {
    let m = &check.manifest;
    let version = check
        .installed
        .as_ref()
        .and_then(|i| i.version.clone())
        .unwrap_or_else(|| m.app_version.clone());
    let (kind, already_installed) = ui_kind(&check.kind, check.version_order, &version);
    Screen {
        mode: UiMode::Install,
        lang,
        name: m.app_name.clone(),
        version,
        install_path: check.install_dir.display().to_string(),
        icon: m.icon_png.clone().map_or(AppIcon::Stock, AppIcon::Png),
        already_installed,
        kind,
        new_version: m.app_version.clone(),
        conflict: check.conflict.as_ref().map(conflict_prompt),
        scope: None,
        blocked: None,
        elevated: false,
        aspect: m.aspect,
        background: m.background.clone().map(|image| Background {
            image,
            dark: m.background_dark.clone(),
        }),
        arrow: ui_arrow(m.arrow_hidden, m.arrow_png.as_ref()),
    }
}

/// 清單或 `screen.json` 的箭頭設定轉成畫面使用的值。
fn ui_arrow(hidden: bool, png: Option<&Vec<u8>>) -> Arrow {
    if hidden {
        Arrow::Hidden
    } else if let Some(png) = png {
        Arrow::Image(png.clone())
    } else {
        Arrow::Builtin
    }
}

/// 範圍的判斷結果對到這次畫面使用的範圍。不安裝時，畫面只用它顯示名稱和圖示。
fn chosen_scope(decision: ScopeDecision) -> InstallScope {
    match decision {
        ScopeDecision::Choosable { initial } => initial,
        ScopeDecision::Fixed { scope, .. } => scope,
        ScopeDecision::Blocked(BlockedWhy::LockedToOther { installed }) => installed,
        ScopeDecision::Blocked(BlockedWhy::InstalledInBoth) => InstallScope::User,
    }
}

/// 畫面上要顯示的資料，依兩種範圍的檢查結果填入勾選框和不安裝的原因。
fn screen_for(sc: &ScopeCheck, lang: Lang) -> Screen {
    let chosen = chosen_scope(sc.decision);
    let mut screen = screen_from_check(sc.check_for(chosen), lang);
    match sc.decision {
        ScopeDecision::Choosable { initial } => {
            debug_assert!(
                sc.user.installed.is_none() && sc.machine.installed.is_none(),
                "可以切換範圍時，兩種範圍都不該安裝過"
            );
            let other_scope = match initial {
                InstallScope::User => InstallScope::Machine,
                InstallScope::Machine => InstallScope::User,
            };
            let other = sc.check_for(other_scope);
            screen.scope = Some(ScopeOption {
                machine: initial == InstallScope::Machine,
                enabled: true,
                other: Some(ScopeTarget {
                    install_path: other.install_dir.display().to_string(),
                    conflict: other.conflict.as_ref().map(conflict_prompt),
                }),
            });
        }
        ScopeDecision::Fixed { scope, .. } => {
            screen.scope = Some(ScopeOption {
                machine: scope == InstallScope::Machine,
                enabled: false,
                other: None,
            });
        }
        ScopeDecision::Blocked(why) => {
            screen.blocked = Some(match why {
                // 已安裝給目前使用者，此版本鎖定整台電腦。
                BlockedWhy::LockedToOther {
                    installed: InstallScope::User,
                } => Blocked::LockedToMachine,
                BlockedWhy::LockedToOther {
                    installed: InstallScope::Machine,
                } => Blocked::LockedToUser,
                BlockedWhy::InstalledInBoth => Blocked::InstalledInBoth,
            });
        }
    }
    screen
}

/// 安裝身分開畫面：先唯讀檢查，再由使用者把圖示拖進去才真的開始。
/// `test` 只用來組寫檔程式的命令列，正式環境是 `None`。
fn run_install_ui(
    user: &Env,
    machine: &Env,
    exe: &Path,
    test: Option<&Args>,
    say: &mut dyn FnMut(&str),
) -> u8 {
    let sc = match install::check_scopes(user, machine, exe) {
        Ok(c) => c,
        Err(e) => {
            say(&format!("安裝前檢查失敗：{e}"));
            show_error(ui_lang(test), check_error_text(&e), error_code(&e));
            return 1;
        }
    };
    let chosen = chosen_scope(sc.decision);
    let shown_check = sc.check_for(chosen);
    say(&format!(
        "開畫面：{}，範圍 {:?}，預設安裝到 {}{}",
        shown_check.manifest.app_name,
        sc.decision,
        shown_check.install_dir.display(),
        if shown_check.installed.is_some() {
            "（已安裝）"
        } else {
            ""
        }
    ));
    let slot = |env: &Env, check: &Check| ScopeSlot {
        env: env.clone(),
        install_dir: check.install_dir.clone(),
        proposed: check.conflict.as_ref().and_then(|c| c.proposed.clone()),
        conflicted: check.conflict.is_some(),
        chosen: None,
        suggested: None,
    };
    let log = Arc::new(Mutex::new(Vec::new()));
    let worker = InstallWorker {
        folder_name: shown_check.manifest.folder_name.clone(),
        user: slot(user, &sc.user),
        machine: slot(machine, &sc.machine),
        is_machine: chosen == InstallScope::Machine,
        exe: exe.to_path_buf(),
        test: worker_test(test),
        launcher: runas_worker,
        cancel: Arc::new(AtomicBool::new(false)),
        main_exe: Arc::new(Mutex::new(None)),
        log: log.clone(),
        desktop: Arc::new(Mutex::new(None)),
        desktop_threads: Arc::new(Mutex::new(Vec::new())),
    };
    let desktop = worker.desktop.clone();
    let desktop_threads = worker.desktop_threads.clone();
    let result = ui::run(screen_for(&sc, ui_lang(test)), worker);
    // 畫面已經關閉。等桌面捷徑的操作做完才結束行程，不然可能留下寫到一半的空檔案。
    finish_desktop(&desktop_threads, &desktop);
    for line in log.lock().map(|l| l.clone()).unwrap_or_default() {
        say(&line);
    }
    match result {
        Ok(Some(UiOutcome::Installed { .. })) => {
            say("成功");
            0
        }
        Ok(result) => {
            say(&format!("結束，沒有裝好：{result:?}"));
            1
        }
        Err(e) => {
            say(&format!("開不了安裝畫面：{e}"));
            show_error(
                ui_lang(test),
                texts::ERR_OPEN_INSTALL,
                Some(e.code().0 as u32),
            );
            1
        }
    }
}

/// 某一個範圍要用的環境和安裝位置。
struct ScopeSlot {
    env: Env,
    install_dir: PathBuf,
    /// 撞名時可以改裝的位置（`Check::conflict` 的 `proposed`）。
    proposed: Option<PathBuf>,
    /// `install_dir` 是否撞名。撞名時不建議使用它。
    conflicted: bool,
    /// 使用者選擇的安裝資料夾（ADR-0025）。`None` 代表使用 `install_dir`。
    chosen: Option<PathBuf>,
    /// 上一次不能使用時建議的位置。
    suggested: Option<PathBuf>,
}

impl ScopeSlot {
    /// 目前要安裝的資料夾。畫面顯示的路徑和它相同。
    fn dir(&self) -> &Path {
        self.chosen.as_deref().unwrap_or(&self.install_dir)
    }

    /// 改用 `dir`。它和 `install_dir` 相同時清除選擇，沿用原本的流程。
    fn adopt(&mut self, dir: PathBuf) -> Location {
        self.suggested = None;
        self.chosen = (!same_path(&dir, &self.install_dir)).then_some(dir);
        Location::Ready(self.dir().display().to_string())
    }
}

/// 選擇的資料夾對應的安裝資料夾：最後一層名稱和 `folder_name` 相同時就是它本身，其他情況是
/// 它底下的 `folder_name`。比較方式和 `ops::files::path_key` 相同，不分大小寫。
fn target_in(picked: &Path, folder_name: &str) -> PathBuf {
    match picked.file_name() {
        Some(name) if name.to_string_lossy().to_lowercase() == folder_name.to_lowercase() => {
            picked.to_path_buf()
        }
        _ => picked.join(folder_name),
    }
}

/// 兩個路徑是不是同一個位置。比較方式和 `ops::files::path_key` 相同。
fn same_path(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .to_lowercase()
            .trim_end_matches('\\')
            .to_string()
    };
    key(a) == key(b)
}

/// 路徑開頭的磁碟機代號。
fn drive_letter(path: &Path) -> Option<char> {
    match path.components().next()? {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => {
                Some(char::from(drive).to_ascii_uppercase())
            }
            _ => None,
        },
        _ => None,
    }
}

/// 所有使用者範圍建議的安裝資料夾：`picked` 所在磁碟機的 `Program Files`。這個磁碟機和
/// `programs_dir` 相同時使用 `programs_dir` 底下的預設位置。
fn suggestion_for(picked: &Path, programs_dir: &Path, folder_name: &str) -> Option<PathBuf> {
    let drive = drive_letter(picked)?;
    Some(if drive_letter(programs_dir) == Some(drive) {
        programs_dir.join(folder_name)
    } else {
        PathBuf::from(format!("{drive}:\\Program Files")).join(folder_name)
    })
}

/// 檢查失敗的原因對應到畫面上的說明。
fn location_reason(error: &InstallError) -> LocationReason {
    match error {
        InstallError::DirNotEmpty { path } => LocationReason::Occupied(
            path.file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        ),
        InstallError::Place(PlaceError::NotFixedDrive) => LocationReason::Drive,
        InstallError::Place(PlaceError::NoPermissions) => LocationReason::FileSystem,
        InstallError::Place(PlaceError::NotProtected(_)) => LocationReason::Shared,
        _ => LocationReason::Other,
    }
}

/// 組寫檔程式命令列用的測試參數：（暫存根目錄, 測試機碼, 寫檔程式的記錄檔）。
type WorkerTest = (PathBuf, String, Option<PathBuf>);

/// 由畫面行程的參數組出寫檔程式的測試參數。記錄檔是 `--log` 的檔名改用 `worker.txt` 副檔名。
fn worker_test(test: Option<&Args>) -> Option<WorkerTest> {
    test.map(|a| {
        (
            a.test_root.clone(),
            a.reg_root.clone(),
            a.log.as_ref().map(|l| l.with_extension("worker.txt")),
        )
    })
}

/// 啟動寫檔程式的方式。正式程式一律是 `runas_worker`，測試可以換成自己的函式。
type Launcher = fn(exe: &Path, args: &[OsString], owner: Option<HWND>) -> io::Result<WorkerProcess>;

/// 畫面叫它做事：目前使用者範圍在另一條執行緒呼叫安裝核心，
/// 整台電腦範圍則以系統管理員權限啟動寫檔程式。進度和結果都用 `Notifier` 送回畫面。
struct InstallWorker {
    user: ScopeSlot,
    machine: ScopeSlot,
    /// 清單中的 `folder_name`：選擇的資料夾底下要建立的資料夾名稱。
    folder_name: String,
    /// 目前選的範圍。`true` 代表整台電腦。
    is_machine: bool,
    exe: PathBuf,
    /// 正式環境是 `None`。
    test: Option<WorkerTest>,
    launcher: Launcher,
    /// 畫面按關閉時設起來，核心會停下來並還原。
    cancel: Arc<AtomicBool>,
    /// 裝好後主程式的位置，給「開啟」用。
    main_exe: Arc<Mutex<Option<PathBuf>>>,
    /// 目前使用者範圍的安裝錯誤。畫面關閉後由 `run_install_ui` 寫進記錄。
    log: Arc<Mutex<Vec<String>>>,
    /// 安裝完成而且這一次建立了桌面捷徑時是 `Some`。只有背景執行緒會鎖定它。
    desktop: Arc<Mutex<Option<DesktopControl>>>,
    /// 操作桌面捷徑的執行緒。畫面關閉後由 `run_install_ui` 等它們結束。
    desktop_threads: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

/// 安裝完成之後操作桌面捷徑的方式。
enum DesktopControl {
    /// 目前使用者範圍，在這個行程處理。
    Local {
        /// 環境的資料比較多，放在堆積上，讓這個列舉的兩種值大小相近。
        env: Box<Env>,
        shortcut: DesktopShortcut,
    },
    /// 所有使用者範圍，由仍在執行的寫檔程式處理。
    Remote(RemoteDesktop),
}

/// 移除或重新建立捷徑，傳回之後的實際狀態。失敗時寫入記錄並查詢實際的狀態，
/// 查詢也失敗時傳回和要求相反的值。
fn set_desktop_shortcut(
    shortcut: &DesktopShortcut,
    env: &Env,
    present: bool,
    say: &mut dyn FnMut(&str),
) -> bool {
    match shortcut.set_present(env, present) {
        Ok(now) => {
            say(&format!("桌面捷徑：要求 {present}，結果 {now}"));
            now
        }
        Err(e) => {
            say(&format!("無法更動桌面捷徑（要求 {present}）：{e}"));
            // 查詢也失敗時回覆和要求相反的值，代表沒有達成要求。
            shortcut.exists(env).unwrap_or(!present)
        }
    }
}

/// 處理畫面的一次要求，傳回要回報給畫面的值。會讀寫檔案或等待寫檔程式，
/// 不可以在畫面執行緒呼叫。和寫檔程式的連線發生錯誤時丟棄它，管道隨之關閉。
fn apply_desktop(
    control: &Mutex<Option<DesktopControl>>,
    present: bool,
    say: &mut dyn FnMut(&str),
) -> Option<bool> {
    let Ok(mut slot) = control.lock() else {
        return None;
    };
    match slot.as_mut()? {
        DesktopControl::Local { env, shortcut } => {
            Some(set_desktop_shortcut(shortcut, env, present, say))
        }
        DesktopControl::Remote(remote) => match remote.set_present(present) {
            Ok(now) => Some(now),
            Err(e) => {
                say(&format!(
                    "無法透過寫檔程式更動桌面捷徑（要求 {present}）：{e}"
                ));
                *slot = None;
                None
            }
        },
    }
}

/// 把操作桌面捷徑的方式放好。必須在 `Notifier::done` 之前呼叫。
fn keep_desktop(control: &Mutex<Option<DesktopControl>>, new: DesktopControl) {
    if let Ok(mut slot) = control.lock() {
        *slot = Some(new);
    }
}

/// 等操作桌面捷徑的執行緒結束，再丟棄操作的方式。只能在畫面關閉之後呼叫。
/// 所有使用者範圍的一次操作最多等待 10 秒。
fn finish_desktop(threads: &Mutex<Vec<JoinHandle<()>>>, control: &Mutex<Option<DesktopControl>>) {
    let handles = std::mem::take(&mut *threads.lock().unwrap_or_else(|e| e.into_inner()));
    for handle in handles {
        // 執行緒發生 panic 不影響安裝的結果。
        let _ = handle.join();
    }
    *control.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// 目前使用者範圍在這個行程安裝，傳回畫面的結果和裝好的主程式位置。`chosen` 代表
/// `install_dir` 是使用者選擇的資料夾（ADR-0025）。
/// 這一次建立了桌面捷徑時，傳回之前先把操作的方式放進 `desktop`。
fn install_local(
    env: &Env,
    exe: &Path,
    (install_dir, chosen): (&Path, bool),
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
    desktop: &Mutex<Option<DesktopControl>>,
    log: &Mutex<Vec<String>>,
) -> (UiOutcome, Option<PathBuf>) {
    let result = if chosen {
        install::install_chosen(env, exe, install_dir, progress, cancel)
    } else {
        install::install_watched(env, exe, install_dir, progress, cancel)
    };
    if let Err(e) = &result {
        push_line(log, &format!("失敗：{e}"));
    }
    if let Some(shortcut) = result
        .as_ref()
        .ok()
        .and_then(|r| r.desktop_shortcut.clone())
    {
        keep_desktop(
            desktop,
            DesktopControl::Local {
                env: Box::new(env.clone()),
                shortcut,
            },
        );
    }
    outcome_of(result, install_dir)
}

impl InstallWorker {
    fn slot(&self) -> &ScopeSlot {
        if self.is_machine {
            &self.machine
        } else {
            &self.user
        }
    }

    fn slot_mut(&mut self) -> &mut ScopeSlot {
        if self.is_machine {
            &mut self.machine
        } else {
            &mut self.user
        }
    }

    /// 檢查目前範圍能不能安裝到 `dir`。只讀取。
    fn check_location(&self, dir: &Path) -> Result<(), LocationReason> {
        // 測試環境的寫檔程式只接受暫存根目錄底下的位置，目前使用者範圍使用相同的限制
        if let Some((root, ..)) = &self.test
            && let Err(why) = check_install_in_root(dir, root)
        {
            push_line(&self.log, &why);
            return Err(LocationReason::Other);
        }
        install::check_chosen(&self.slot().env, &self.exe, dir).map_err(|e| {
            push_line(&self.log, &format!("不能安裝到 {}：{e}", dir.display()));
            location_reason(&e)
        })
    }

    /// 可以建議的位置。只有所有使用者範圍才有，而且要通過檢查。
    fn suggestion(&self, picked: &Path) -> Option<PathBuf> {
        if !self.is_machine {
            return None;
        }
        let slot = self.slot();
        let dir = suggestion_for(picked, &slot.env.programs_dir, &self.folder_name)?;
        if slot.conflicted && same_path(&dir, &slot.install_dir) {
            return None;
        }
        self.check_location(&dir).ok()?;
        Some(dir)
    }

    fn refuse(&mut self, reason: LocationReason, suggested: Option<PathBuf>) -> Location {
        let shown = suggested.as_ref().map(|p| p.display().to_string());
        self.slot_mut().suggested = suggested;
        Location::Refused {
            reason,
            suggested: shown,
        }
    }

    /// 整台電腦範圍：以 `runas` 啟動寫檔程式，由 `elevated::drive` 驅動。
    fn start_machine(&mut self, notify: Notifier) {
        let machine = MachineInstall {
            env: self.machine.env.clone(),
            exe: self.exe.clone(),
            install_dir: self.machine.dir().to_path_buf(),
            test: self.test.clone(),
            launcher: self.launcher,
        };
        let cancel = self.cancel.clone();
        let main_exe = self.main_exe.clone();
        let log = self.log.clone();
        let desktop = self.desktop.clone();
        let for_thread = notify.clone();
        // HWND 不能跨執行緒傳，所以先換成整數。
        let owner = notify.hwnd().0 as usize;
        let spawned = thread::Builder::new()
            .name("elevate".into())
            .spawn(move || {
                let (outcome, installed, remote) = drive_machine_install(
                    &machine,
                    Some(HWND(owner as _)),
                    &mut |p| for_thread.progress(p),
                    &mut || for_thread.foreground(),
                    &cancel,
                    &mut |line| push_line(&log, line),
                );
                if let (Some(path), Ok(mut slot)) = (installed, main_exe.lock()) {
                    *slot = Some(path);
                }
                if let Some(remote) = remote {
                    keep_desktop(&desktop, DesktopControl::Remote(remote));
                }
                for_thread.done(outcome);
            });
        if spawned.is_err() {
            // 執行緒開不起來：什麼都還沒動。
            notify.done(UiOutcome::InstallNotStarted);
        }
    }
}

/// 啟動安裝的寫檔程式需要的資料。
struct MachineInstall {
    env: Env,
    exe: PathBuf,
    install_dir: PathBuf,
    /// 正式環境是 `None`。
    test: Option<WorkerTest>,
    launcher: Launcher,
}

/// 要求權限之前先查詢正在使用檔案的程式（ADR-0018 第 3 節）。沒有時啟動寫檔程式並驅動它。
/// 回傳畫面的結果、裝好的主程式位置，以及仍在等待桌面捷徑要求的寫檔程式。
/// 會等待，呼叫端必須在背景執行緒呼叫。
fn drive_machine_install(
    machine: &MachineInstall,
    owner: Option<HWND>,
    progress: &mut dyn FnMut(f32),
    foreground: &mut dyn FnMut(),
    cancel: &AtomicBool,
    say: &mut dyn FnMut(&str),
) -> (UiOutcome, Option<PathBuf>, Option<RemoteDesktop>) {
    let files = install::files_in_use_check(&machine.env, &machine.exe, &machine.install_dir);
    let apps = end_apps::find(&files);
    if !apps.is_empty() {
        say(&format!(
            "要求權限之前查到正在使用檔案的程式：{}，沒有啟動寫檔程式",
            joined_names(&apps)
        ));
        return (UiOutcome::InstallInUse(apps), None, None);
    }
    let mut launch = |pipe: &str| {
        let args = worker_args(
            pipe,
            std::process::id(),
            &machine.install_dir,
            machine.test.as_ref(),
        );
        (machine.launcher)(&machine.exe, &args, owner)
    };
    drive_install(&mut launch, progress, foreground, cancel)
}

/// 結束程式的函式，簽章和 `end_apps::ask`、`end_apps::force` 相同。測試可以換成自己的函式。
type EndAction = fn(&[PathBuf], &[String]) -> Ended;

/// 依照 `force` 要求結束或強制結束，寫一行記錄，並把結果對到畫面的結果（ADR-0018）。
fn end_apps_outcome(
    mode: UiMode,
    force: bool,
    files: &[PathBuf],
    shown: &[String],
    ask: EndAction,
    force_end: EndAction,
    say: &mut dyn FnMut(&str),
) -> UiOutcome {
    let (action, run) = if force {
        ("強制結束", force_end)
    } else {
        ("要求結束", ask)
    };
    let ended = run(files, shown);
    let result = match &ended {
        Ended::All => "沒有程式正在使用檔案".to_string(),
        Ended::Changed(apps) => format!("清單和畫面不同，沒有結束任何程式：{}", joined_names(apps)),
        Ended::Left(apps) => format!("仍在執行：{}", joined_names(apps)),
    };
    say(&format!(
        "{action}：畫面列出 {}，結果是{result}",
        shown.join("、")
    ));
    match ended {
        Ended::All => UiOutcome::AppsEnded,
        Ended::Changed(apps) => match mode {
            UiMode::Install => UiOutcome::InstallInUse(apps),
            UiMode::Uninstall => UiOutcome::UninstallInUse(apps),
        },
        Ended::Left(apps) => UiOutcome::AppsLeft {
            apps,
            forced: force,
        },
    }
}

/// 在背景執行緒結束正在使用檔案的程式，完成後以 `notify.done` 送出結果。
/// `files` 在背景執行緒呼叫，取得要檢查的檔案。只有使用者按下按鈕時才可以呼叫這個函式。
fn spawn_end_apps(
    mode: UiMode,
    force: bool,
    shown: Vec<String>,
    files: impl FnOnce() -> Vec<PathBuf> + Send + 'static,
    log: Arc<Mutex<Vec<String>>>,
    notify: Notifier,
) {
    // 執行緒開不起來時，清單仍然要用來組畫面，所以先複製一份。
    let apps: Vec<BusyApp> = shown
        .iter()
        .map(|name| BusyApp {
            name: name.clone(),
            kind: BusyKind::Window,
        })
        .collect();
    let for_thread = notify.clone();
    let spawned = thread::Builder::new()
        .name("end-apps".into())
        .spawn(move || {
            let outcome = end_apps_outcome(
                mode,
                force,
                &files(),
                &shown,
                end_apps::ask,
                end_apps::force,
                &mut |line| push_line(&log, line),
            );
            for_thread.done(outcome);
        });
    if spawned.is_err() {
        notify.done(UiOutcome::AppsLeft {
            apps,
            forced: force,
        });
    }
}

/// 把一行記錄放進畫面關閉後才寫出的清單。
fn push_line(log: &Mutex<Vec<String>>, line: &str) {
    if let Ok(mut l) = log.lock() {
        l.push(line.to_string());
    }
}

impl Worker for InstallWorker {
    fn start(&mut self, notify: Notifier) {
        if self.is_machine {
            self.start_machine(notify);
            return;
        }
        let env = self.user.env.clone();
        let exe = self.exe.clone();
        let install_dir = self.user.dir().to_path_buf();
        let chosen = self.user.chosen.is_some();
        let cancel = self.cancel.clone();
        let main_exe = self.main_exe.clone();
        let log = self.log.clone();
        let desktop = self.desktop.clone();
        let for_thread = notify.clone();
        let spawned = thread::Builder::new()
            .name("install".into())
            .spawn(move || {
                let mut progress = |p: Progress| {
                    if p.total_bytes > 0 {
                        for_thread.progress(p.done_bytes as f32 / p.total_bytes as f32);
                    }
                };
                let (outcome, installed) = install_local(
                    &env,
                    &exe,
                    (&install_dir, chosen),
                    &mut progress,
                    &cancel,
                    &desktop,
                    &log,
                );
                if let (Some(path), Ok(mut slot)) = (installed, main_exe.lock()) {
                    *slot = Some(path);
                }
                for_thread.done(outcome);
                file_type::notify(&env);
                path_env::notify(&env, &mut |line| {
                    if let Ok(mut l) = log.lock() {
                        l.push(line.to_string());
                    }
                });
            });
        if spawned.is_err() {
            // 執行緒開不起來：什麼都還沒動。
            notify.done(UiOutcome::InstallRolledBack(Cause::Other));
        }
    }

    fn set_desktop_shortcut(&mut self, present: bool, notify: Notifier) {
        let desktop = self.desktop.clone();
        let log = self.log.clone();
        let for_thread = notify.clone();
        let spawned = thread::Builder::new()
            .name("desktop".into())
            .spawn(move || {
                let state = apply_desktop(&desktop, present, &mut |line| push_line(&log, line));
                for_thread.desktop_shortcut(state);
            });
        match spawned {
            Ok(handle) => {
                if let Ok(mut threads) = self.desktop_threads.lock() {
                    threads.push(handle);
                }
            }
            // 執行緒開不起來時沒有其他回報的人，由畫面執行緒回報。
            Err(_) => notify.desktop_shortcut(None),
        }
    }

    fn end_apps(&mut self, force: bool, shown: Vec<String>, notify: Notifier) {
        let exe = self.exe.clone();
        let env = self.slot().env.clone();
        let install_dir = self.slot().dir().to_path_buf();
        spawn_end_apps(
            UiMode::Install,
            force,
            shown,
            move || install::files_in_use_check(&env, &exe, &install_dir),
            self.log.clone(),
            notify,
        );
    }

    fn set_scope(&mut self, machine: bool) {
        self.is_machine = machine;
        for slot in [&mut self.user, &mut self.machine] {
            slot.chosen = None;
            slot.suggested = None;
        }
    }

    fn choose_location(&mut self, picked: &Path) -> Location {
        self.slot_mut().suggested = None;
        if picked.as_os_str().to_string_lossy().starts_with(r"\\") {
            return self.refuse(LocationReason::Drive, None);
        }
        if picked.parent().is_none() {
            let suggested = self.suggestion(picked);
            return self.refuse(LocationReason::DriveRoot, suggested);
        }
        let dir = target_in(picked, &self.folder_name);
        // 選到預設位置時沿用原本的流程，撞名時仍然顯示詢問頁
        if same_path(&dir, &self.slot().install_dir) {
            return self.slot_mut().adopt(dir);
        }
        match self.check_location(&dir) {
            Ok(()) => self.slot_mut().adopt(dir),
            Err(reason) => {
                let suggested = if reason == LocationReason::Shared {
                    self.suggestion(picked)
                } else {
                    None
                };
                self.refuse(reason, suggested)
            }
        }
    }

    fn use_suggested(&mut self) -> Location {
        let Some(dir) = self.slot().suggested.clone() else {
            return self.refuse(LocationReason::Other, None);
        };
        match self.check_location(&dir) {
            Ok(()) => self.slot_mut().adopt(dir),
            Err(reason) => self.refuse(reason, None),
        }
    }

    fn cancel(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }

    fn use_proposed(&mut self) {
        let slot = self.slot_mut();
        if let Some(p) = &slot.proposed {
            slot.install_dir = p.clone();
            slot.chosen = None;
        }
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
                &HSTRING::from(self.slot().dir().as_os_str()),
                SW_SHOWNORMAL,
            );
        }
    }

    fn show_folder(&mut self) {
        // SAFETY: 字串在呼叫期間都活著；沒有擁有者視窗。
        unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(self.slot().dir().as_os_str()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

/// 寫檔程式的參數，不含程式本身的路徑。順序固定，`--worker` 一定是第一個。
fn worker_args(
    pipe: &str,
    ui_pid: u32,
    install_to: &Path,
    test: Option<&WorkerTest>,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "--worker".into(),
        pipe.into(),
        ui_pid.to_string().into(),
        "--install-to".into(),
        install_to.as_os_str().to_owned(),
    ];
    push_test_args(&mut args, test);
    args
}

/// 解除安裝的寫檔程式的參數，不含程式本身的路徑。順序固定，`--worker` 一定是第一個。
fn uninstall_worker_args(pipe: &str, ui_pid: u32, test: Option<&WorkerTest>) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "--worker".into(),
        pipe.into(),
        ui_pid.to_string().into(),
        "--uninstall".into(),
    ];
    push_test_args(&mut args, test);
    args
}

/// 在寫檔程式的參數後面接上測試參數。正式環境什麼都不接。
fn push_test_args(args: &mut Vec<OsString>, test: Option<&WorkerTest>) {
    if let Some((root, reg, log)) = test {
        args.push("--test-env".into());
        args.push(root.as_os_str().to_owned());
        args.push(reg.into());
        if let Some(log) = log {
            args.push("--log".into());
            args.push(log.as_os_str().to_owned());
        }
    }
}

/// 把參數接成一行命令列，引號和反斜線照 `CommandLineToArgvW` 的規則處理。
fn join_args(args: &[OsString]) -> OsString {
    const BACKSLASH: u16 = b'\\' as u16;
    const QUOTE: u16 = b'"' as u16;
    let mut out: Vec<u16> = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            out.push(u16::from(b' '));
        }
        let units: Vec<u16> = arg.encode_wide().collect();
        let bare = !units.is_empty()
            && !units
                .iter()
                .any(|&u| matches!(u, 0x20 | 0x09 | 0x0A) || u == QUOTE);
        if bare {
            out.extend(units);
            continue;
        }
        out.push(QUOTE);
        let mut backslashes = 0usize;
        for u in units {
            match u {
                BACKSLASH => backslashes += 1,
                QUOTE => {
                    out.extend(std::iter::repeat_n(BACKSLASH, backslashes * 2 + 1));
                    out.push(QUOTE);
                    backslashes = 0;
                }
                other => {
                    out.extend(std::iter::repeat_n(BACKSLASH, backslashes));
                    out.push(other);
                    backslashes = 0;
                }
            }
        }
        out.extend(std::iter::repeat_n(BACKSLASH, backslashes * 2));
        out.push(QUOTE);
    }
    OsString::from_wide(&out)
}

/// 以 `runas` 啟動寫檔程式。權限確認視窗在這裡出現，這個呼叫會等到使用者回應。
fn runas_worker(exe: &Path, args: &[OsString], owner: Option<HWND>) -> io::Result<WorkerProcess> {
    let file = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(join_args(args).as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: owner.unwrap_or_default(),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: info 與裡面的字串在呼叫期間都有效。
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        let c = e.code().0 as u32;
        return Err(if c >> 16 == 0x8007 {
            io::Error::from_raw_os_error((c & 0xffff) as i32)
        } else {
            io::Error::other(e)
        });
    }
    if info.hProcess.is_invalid() {
        return Err(io::Error::other("沒有取得寫檔程式的行程"));
    }
    // SAFETY: hProcess 是 ShellExecuteExW 剛交給我們的行程 handle，之後只由這個 OwnedHandle 擁有。
    let handle = unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) };
    WorkerProcess::from_handle(handle)
}

/// 驅動寫檔程式，回傳畫面的結果、裝好的主程式位置，以及仍在等待桌面捷徑要求的寫檔程式。
fn drive_install(
    launch: &mut dyn FnMut(&str) -> io::Result<WorkerProcess>,
    progress: &mut dyn FnMut(f32),
    foreground: &mut dyn FnMut(),
    cancel: &AtomicBool,
) -> (UiOutcome, Option<PathBuf>, Option<RemoteDesktop>) {
    let mut on_event = |e: Event| match e {
        Event::Foreground => foreground(),
        Event::Progress { done, total } => {
            if total > 0 {
                progress(done as f32 / total as f32);
            }
        }
    };
    driven_outcome(elevated::drive(launch, &mut on_event, cancel))
}

/// [`elevated::drive`] 的傳回值拆成畫面的結果和仍在等待的寫檔程式。
/// 沒有可以操作的寫檔程式時，畫面不顯示桌面捷徑的勾選框。
fn driven_outcome(
    r: Result<Driven, DriveError>,
) -> (UiOutcome, Option<PathBuf>, Option<RemoteDesktop>) {
    let (result, desktop) = match r {
        Ok(d) => (Ok(d.finished), d.desktop),
        Err(e) => (Err(e), None),
    };
    let (mut outcome, main_exe) = drive_outcome(result);
    if desktop.is_none()
        && let UiOutcome::Installed {
            desktop_shortcut, ..
        } = &mut outcome
    {
        *desktop_shortcut = false;
    }
    (outcome, main_exe, desktop)
}

/// `drive` 的結果對到畫面的結果。
fn drive_outcome(r: Result<Finished, DriveError>) -> (UiOutcome, Option<PathBuf>) {
    match r {
        Ok(f) => ui_outcome(f),
        // ERROR_CANCELLED：使用者在權限確認視窗按了「否」。
        Err(DriveError::Launch(e)) if e.raw_os_error() == Some(1223) => {
            (UiOutcome::ElevationDenied, None)
        }
        Err(DriveError::Launch(_) | DriveError::Pipe(_) | DriveError::NotConnected(_)) => {
            (UiOutcome::InstallNotStarted, None)
        }
        Err(DriveError::Lost(_)) => (UiOutcome::InstallInterrupted, None),
    }
}

/// 安裝核心的結果對到畫面的結果。第二個是裝好後的主程式位置。
fn outcome_of(
    result: Result<InstallReport, InstallError>,
    install_dir: &Path,
) -> (UiOutcome, Option<PathBuf>) {
    ui_outcome(finished_of(result, install_dir))
}

/// 安裝核心的結果轉成管道上的結果。
fn finished_of(result: Result<InstallReport, InstallError>, install_dir: &Path) -> Finished {
    let report = match result {
        Ok(r) => {
            let kept = r
                .kept_beside
                .iter()
                .map(|p| Item::from_path(p, &r.install_dir))
                .collect();
            let left_behind = !r.left_behind.is_empty();
            return Finished::Installed {
                kept,
                left_behind,
                main_exe: r.main_exe,
                desktop_shortcut: r.desktop_shortcut.is_some(),
            };
        }
        Err(e) => e,
    };
    match report {
        InstallError::Cancelled => Finished::Cancelled,
        InstallError::AlreadyInstalled { .. } => Finished::AlreadyInstalled,
        InstallError::RolledBack { cause, .. } if cause.is_cancelled() => Finished::Cancelled,
        InstallError::RolledBack { cause, .. } => Finished::RolledBack {
            cause: wire_cause(cause_of(&*cause)),
        },
        InstallError::RollbackIncomplete { report, .. } => Finished::Incomplete {
            left: left_over(&report, install_dir),
        },
        InstallError::PreviousCleanupIncomplete { report } => Finished::Incomplete {
            left: left_over(&report, install_dir),
        },
        InstallError::InUse { apps } => Finished::InUse { apps },
        other => Finished::RolledBack {
            cause: wire_cause(cause_of(&other)),
        },
    }
}

/// 管道上的結果轉成畫面的結果。第二個值是主程式的位置，只有安裝完成時有值。
fn ui_outcome(f: Finished) -> (UiOutcome, Option<PathBuf>) {
    match f {
        Finished::Installed {
            kept,
            left_behind,
            main_exe,
            desktop_shortcut,
        } => (
            UiOutcome::Installed {
                kept,
                left_behind,
                desktop_shortcut,
            },
            Some(main_exe),
        ),
        Finished::RolledBack { cause } => (UiOutcome::InstallRolledBack(ui_cause(cause)), None),
        Finished::Incomplete { left } => (UiOutcome::InstallIncomplete(left), None),
        Finished::AlreadyInstalled => (UiOutcome::AlreadyInstalled, None),
        Finished::Cancelled => (UiOutcome::Cancelled, None),
        Finished::InUse { apps } => (UiOutcome::InstallInUse(apps), None),
        Finished::Uninstalled {
            kept,
            more,
            can_recycle,
        } => (
            UiOutcome::Uninstalled {
                kept,
                more,
                can_recycle,
            },
            None,
        ),
        Finished::UninstallIncomplete { left } => (UiOutcome::UninstallIncomplete(left), None),
        Finished::UninstallInUse { apps } => (UiOutcome::UninstallInUse(apps), None),
        Finished::UninstallFailed { removed } => (UiOutcome::UninstallFailed { removed }, None),
    }
}

fn wire_cause(c: Cause) -> WireCause {
    match c {
        Cause::DiskFull => WireCause::DiskFull,
        Cause::Blocked => WireCause::Blocked,
        Cause::Other => WireCause::Other,
    }
}

fn ui_cause(c: WireCause) -> Cause {
    match c {
        WireCause::DiskFull => Cause::DiskFull,
        WireCause::Blocked => Cause::Blocked,
        WireCause::Other => Cause::Other,
    }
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

/// 沒拆掉的項目。沒有可列的項目時回傳 [`Item::Unknown`]，清單不會是空的。
fn left_over(report: &Report, install_dir: &Path) -> Vec<Item> {
    let mut left: Vec<Item> = Vec::new();
    for item in report.problems() {
        let entry = match &item.op {
            Op::CreateFile { path, .. }
            | Op::CreateDir { path }
            | Op::ReplaceFile { path, .. }
            | Op::RemoveFile { path, .. } => Item::from_path(path, install_dir),
            Op::CreateShortcut { .. } => Item::StartMenuShortcut,
            Op::CreateDesktopShortcut { .. } | Op::RemoveDesktopShortcut { .. } => {
                Item::DesktopShortcut
            }
            Op::RegCreateKey { .. }
            | Op::RegSetValue { .. }
            | Op::AddPathEntry { .. }
            | Op::RemovePathEntry { .. }
            | Op::AddFileType { .. }
            | Op::RemoveFileType { .. }
            | Op::AddAppCommand { .. }
            | Op::RemoveAppCommand { .. }
            | Op::AddSupportedType { .. }
            | Op::RemoveSupportedType { .. } => Item::Registry,
        };
        if !left.contains(&entry) {
            left.push(entry);
        }
    }
    if left.is_empty() {
        left.push(Item::Unknown);
    }
    left
}

/// 送出安裝或解除安裝的結果，傳回是否送出。送出失敗只寫 log，因為這時沒有別的管道可以回報。
fn send_finished(sender: &Sender, finished: Finished, say: &mut dyn FnMut(&str)) -> bool {
    match sender.send(&ToUi::Finished { result: finished }) {
        Ok(()) => true,
        Err(e) => {
            say(&format!("送不出結果：{e}"));
            false
        }
    }
}

/// 寫檔程式還沒動手就停下來：寫 log，並把呼叫的人決定的結果告訴安裝畫面。
fn worker_refuse(sender: &Sender, finished: Finished, why: &str, say: &mut dyn FnMut(&str)) -> u8 {
    say(why);
    send_finished(sender, finished, say);
    1
}

/// 安裝的寫檔程式停下來時的結果：什麼都沒有寫入，等同已經還原。
fn install_refused() -> Finished {
    Finished::RolledBack {
        cause: WireCause::Other,
    }
}

/// 建立寫檔程式用的整台電腦範圍環境。
fn worker_env(args: &WorkerArgs) -> Result<Env, String> {
    match &args.test {
        Some((root, reg)) => {
            let env = Env::for_test_all_users(root, reg);
            install::prepare_test_env(&env, reg).map_err(|e| format!("準備測試環境失敗：{e}"))?;
            Ok(env)
        }
        None => Env::all_users().map_err(|e| format!("取得系統資料夾失敗：{e}")),
    }
}

/// 清掉之前搬走、還沒刪除的解除安裝程式。結果只寫 log。
fn sweep_trash(env: &Env, say: &mut dyn FnMut(&str)) {
    let swept = self_delete::sweep_trash(env);
    say(&format!(
        "清除搬走的解除安裝程式：刪掉 {} 個",
        swept.removed.len()
    ));
    for (p, why) in &swept.skipped {
        say(&format!("  沒刪 {}：{why}", p.display()));
    }
}

/// 寫檔程式（任務單 095、097，ADR-0015 第 2 節）。結束碼：0 安裝或解除安裝完成、1 沒有做完、
/// 3 連不上安裝畫面（這時什麼都沒有寫入）。
fn run_worker(args: &WorkerArgs, say: &mut dyn FnMut(&str)) -> u8 {
    // 1. 連上管道。在這之前不讀寫任何安裝相關的東西。
    let conn = match elevated::connect(&args.pipe, args.ui_pid) {
        Ok(c) => c,
        Err(e) => {
            say(&format!("連不上安裝畫面：{e}"));
            return 3;
        }
    };
    // 2. 允許安裝畫面移到前景。失敗也不影響安裝，所以忽略。
    // SAFETY: 沒有指標參數，只是允許指定的行程呼叫 SetForegroundWindow。
    let _ = unsafe { AllowSetForegroundWindow(args.ui_pid) };
    if let Err(e) = conn.send(&ToUi::Foreground) {
        say(&format!("送不出訊息：{e}"));
        return 3;
    }
    match &args.job {
        WorkerJob::Install { install_to } => run_install_worker(args, conn, install_to, say),
        WorkerJob::Uninstall => run_uninstall_worker(args, conn, say),
    }
}

/// 寫檔程式的安裝流程，接在 [`run_worker`] 連上管道之後。
fn run_install_worker(
    args: &WorkerArgs,
    conn: elevated::Conn,
    install_to: &Path,
    say: &mut dyn FnMut(&str),
) -> u8 {
    // 3. 開始接收訊息。接收的執行緒拿走 conn，主執行緒之後只用 sender 送訊息。
    let sender = match conn.sender() {
        Ok(s) => s,
        Err(e) => {
            say(&format!("無法複製管道：{e}"));
            return 3;
        }
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    // 送出可以操作桌面捷徑的結果之前設起來。在這之前收到的桌面捷徑訊息一律忽略。
    let ready = Arc::new(AtomicBool::new(false));
    let accepting = ready.clone();
    let (requests, incoming) = mpsc::channel::<bool>();
    let spawned = thread::Builder::new()
        .name("worker-recv".into())
        .spawn(move || {
            let mut conn = conn;
            // 安裝畫面關閉了管道或讀取失敗時離開迴圈，`requests` 隨執行緒結束而丟棄。
            while let Ok(msgs) = conn.recv::<ToWorker>()
                && !msgs.is_empty()
            {
                for msg in msgs {
                    match msg {
                        ToWorker::Cancel => flag.store(true, Ordering::Release),
                        // 只有解除安裝的寫檔程式處理這則訊息。
                        ToWorker::RecycleKept => {}
                        ToWorker::DesktopShortcut { present } => {
                            if accepting.load(Ordering::Acquire) {
                                // 主執行緒不再接收時，行程即將結束。
                                let _ = requests.send(present);
                            }
                        }
                    }
                }
            }
            // 安裝畫面不在了，安裝要停下來還原。
            flag.store(true, Ordering::Release);
        });
    if let Err(e) = spawned {
        say(&format!("無法開啟接收訊息的執行緒：{e}"));
        return 3;
    }
    // 4. 建立環境。
    let env = match worker_env(args) {
        Ok(env) => env,
        Err(why) => return worker_refuse(&sender, install_refused(), &why, say),
    };
    // 5. 取得自己的位置。
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            return worker_refuse(
                &sender,
                install_refused(),
                &format!("找不到自己的位置：{e}"),
                say,
            );
        }
    };
    // 6. 核對身分和安裝資料夾。以下任何一項不成立，都還沒有寫入任何東西。
    match role::detect(&exe) {
        Ok(Role::Install) => {}
        Ok(_) => {
            return worker_refuse(
                &sender,
                install_refused(),
                "身分不對：這支程式不是安裝檔",
                say,
            );
        }
        Err(e) => {
            return worker_refuse(
                &sender,
                install_refused(),
                &format!("判斷不出身分：{e}"),
                say,
            );
        }
    }
    let check = match install::check(&env, &exe) {
        Ok(c) => c,
        Err(e) => {
            return worker_refuse(
                &sender,
                install_refused(),
                &format!("安裝前檢查失敗：{e}"),
                say,
            );
        }
    };
    if check.manifest.scope_locked && check.manifest.scope_default == payload::InstallScope::User {
        return worker_refuse(
            &sender,
            install_refused(),
            "這個安裝檔鎖定只安裝給目前使用者，不動手",
            say,
        );
    }
    let proposed = check.conflict.as_ref().and_then(|c| c.proposed.as_ref());
    // 預設位置和撞名的改裝位置照原本的流程。使用者選擇的其他位置只接受第一次安裝（ADR-0025）。
    let computed =
        install_to == check.install_dir || Some(install_to) == proposed.map(PathBuf::as_path);
    if !computed {
        if !matches!(check.kind, install::Kind::Fresh) {
            return worker_refuse(
                &sender,
                install_refused(),
                &format!(
                    "已經安裝時不能改變安裝位置，不動手：{}",
                    install_to.display()
                ),
                say,
            );
        }
        // 這個行程有系統管理員權限，不能信任畫面行程的檢查。通過之前不寫入也不刪除任何東西。
        if let Err(e) = install::check_chosen(&env, &exe, install_to) {
            return worker_refuse(
                &sender,
                install_refused(),
                &format!("選擇的安裝資料夾不能使用，不動手：{e}"),
                say,
            );
        }
    }
    say(&format!("安裝到：{}", install_to.display()));
    sweep_trash(&env, say);
    // 7. 安裝。進度送不出去就算了，結果才重要。
    let mut progress = |p: Progress| {
        let _ = sender.send(&ToUi::Progress {
            done: p.done_bytes,
            total: p.total_bytes,
        });
    };
    let result = if computed {
        install::install_watched(&env, &exe, install_to, &mut progress, &cancel)
    } else {
        install::install_chosen(&env, &exe, install_to, &mut progress, &cancel)
    };
    // 8. 送出結果。
    if let Err(e) = &result {
        say(&format!("失敗：{e}"));
    }
    let shortcut = result
        .as_ref()
        .ok()
        .and_then(|r| r.desktop_shortcut.clone());
    let finished = fit_finished(finished_of(result, install_to));
    say(&format!("結果：{finished:?}"));
    let code = if matches!(finished, Finished::Installed { .. }) {
        0
    } else {
        1
    };
    ready.store(shortcut.is_some(), Ordering::Release);
    let sent = send_finished(&sender, finished, say);
    file_type::notify(&env);
    path_env::notify(&env, say);
    // 9. 這一次建立了桌面捷徑時，等安裝畫面的要求，直到管道關閉（ADR-0020 第 8 節）。
    //    結果沒有送出時安裝畫面不會送出要求，所以不等待。
    if sent && let Some(shortcut) = shortcut {
        // 接收執行緒結束後，已經收到的要求仍然會逐一處理完，迴圈才結束。
        for present in incoming {
            let now = set_desktop_shortcut(&shortcut, &env, present, say);
            if let Err(e) = sender.send(&ToUi::DesktopShortcut { present: now }) {
                say(&format!("送不出訊息：{e}"));
            }
        }
    }
    // 不等接收執行緒。行程結束時管道自動關閉，已經寫入的資料仍然讀得到。
    code
}

/// 寫檔程式的解除安裝流程，接在 [`run_worker`] 連上管道之後（任務單 097）。
///
/// 解除安裝不能取消，所以解除安裝期間不接收訊息。`conn` 保留到函式結束；安裝畫面中途關閉時
/// 照樣做完，只是結果送不出去。解除安裝完成而且有可以移到資源回收筒的檔案時，另外等待
/// 安裝畫面的要求（[`serve_recycle`]）。
fn run_uninstall_worker(
    args: &WorkerArgs,
    mut conn: elevated::Conn,
    say: &mut dyn FnMut(&str),
) -> u8 {
    let sender = match conn.sender() {
        Ok(s) => s,
        Err(e) => {
            say(&format!("無法複製管道：{e}"));
            return 3;
        }
    };
    // 以下到呼叫解除安裝核心為止，任何一步失敗時都還沒有刪除任何東西。
    let refused = Finished::UninstallFailed { removed: false };
    let env = match worker_env(args) {
        Ok(env) => env,
        Err(why) => return worker_refuse(&sender, refused, &why, say),
    };
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            return worker_refuse(&sender, refused, &format!("找不到自己的位置：{e}"), say);
        }
    };
    let journal = match role::detect(&exe) {
        Ok(Role::Uninstall { journal }) => journal,
        Ok(_) => {
            return worker_refuse(&sender, refused, "身分不對：這支程式不是解除安裝程式", say);
        }
        Err(e) => {
            return worker_refuse(&sender, refused, &format!("判斷不出身分：{e}"), say);
        }
    };
    // 工作資料夾是解除安裝資料夾時，那個資料夾會刪不掉。
    let _ = std::env::set_current_dir(&env.data_dir);
    let install_dir = match uninstall_target(&env, &exe, &journal) {
        Ok(dir) => dir,
        Err(why) => return worker_refuse(&sender, refused, &why, say),
    };
    sweep_trash(&env, say);
    let mut result = uninstall::uninstall_running(&env, &journal, &exe, say);
    log_uninstall(&result, say);
    // 只有安裝畫面和這個行程是同一個帳號時，才提供移到資源回收筒。
    let same_user = matches!(&result, Ok(r) if r.leftovers.is_some()) && {
        let same = secure::same_user_as(args.ui_pid);
        if !same {
            say("安裝畫面是另一個帳號，不提供移到資源回收筒");
        }
        same
    };
    let finished = fit_finished(uninstall_finished(&result, &install_dir, same_user));
    let leftovers = match &mut result {
        Ok(r) if same_user => r.leftovers.take(),
        _ => None,
    };
    say(&format!("結果：{finished:?}"));
    let code = if matches!(finished, Finished::Uninstalled { .. }) {
        0
    } else {
        1
    };
    let sent = send_finished(&sender, finished, say);
    file_type::notify(&env);
    path_env::notify(&env, say);
    if sent && let Some(leftovers) = leftovers {
        serve_recycle(&mut conn, &sender, *leftovers, &install_dir, shell_bin, say);
    }
    code
}

/// 寫檔程式送出結果之後，等待安裝畫面要求移到資源回收筒。最多執行一次。管道關閉或讀取失敗時
/// 不移動任何檔案。要移動的檔案清單在 `leftovers` 裡，訊息不提供任何資料。
fn serve_recycle(
    conn: &mut elevated::Conn,
    sender: &Sender,
    leftovers: Leftovers,
    install_dir: &Path,
    make: MakeBin,
    say: &mut dyn FnMut(&str),
) {
    loop {
        match conn.recv::<ToWorker>() {
            Ok(messages) if messages.is_empty() => return,
            Ok(messages) => {
                if messages.contains(&ToWorker::RecycleKept) {
                    break;
                }
            }
            Err(e) => {
                say(&format!("讀不到安裝畫面的要求：{e}"));
                return;
            }
        }
    }
    let r = fit_recycled(recycle_leftovers(leftovers, install_dir, make, say));
    let message = ToUi::Recycled {
        moved: r.moved,
        files: r.files,
        dirs: r.dirs,
        more: r.more,
    };
    if let Err(e) = sender.send(&message) {
        say(&format!("送不出移到資源回收筒的結果：{e}"));
    }
}

/// 建立資源回收筒的方式。正式程式是 `ShellBin`，測試換成自己的實作。
type MakeBin = fn() -> io::Result<Box<dyn Bin>>;

fn shell_bin() -> io::Result<Box<dyn Bin>> {
    Ok(Box::new(ShellBin::new()?))
}

/// `ShellBin` 無法建立時使用。容量一律是無法取得，所以核心不會移動任何檔案。
struct NoBin;

impl Bin for NoBin {
    fn capacity(&self, _path: &Path) -> Capacity {
        Capacity::Unknown
    }

    fn recycle(&self, _path: &Path) -> Result<Recycled, BinError> {
        Err(BinError::Other(io::Error::other("無法使用資源回收筒")))
    }
}

/// 把保留檔案移到資源回收筒，傳回畫面要顯示的結果。`make` 在呼叫這個函式的執行緒建立資源
/// 回收筒，之後的操作也在同一條執行緒。
fn recycle_leftovers(
    leftovers: Leftovers,
    install_dir: &Path,
    make: MakeBin,
    say: &mut dyn FnMut(&str),
) -> ui::Recycled {
    let bin = make().unwrap_or_else(|e| {
        say(&format!("無法使用資源回收筒：{e}"));
        Box::new(NoBin)
    });
    let report = leftovers.recycle(bin.as_ref(), say);
    say(&format!("移到資源回收筒：{} 個檔案", report.moved));
    let files = report
        .kept_files
        .iter()
        .map(|(p, _)| Item::from_path(p, install_dir))
        .collect();
    let mut dirs = Vec::new();
    for d in &report.kept_dirs {
        if report.kept_files.iter().any(|(f, _)| f.starts_with(d)) {
            continue;
        }
        let entry = Item::from_path(d, install_dir);
        if !dirs.contains(&entry) {
            dirs.push(entry);
        }
    }
    ui::Recycled {
        moved: report.moved,
        files,
        dirs,
        more: 0,
    }
}

/// 解除安裝前的檢查，回傳日誌記的安裝資料夾。這個函式不刪除任何東西。
///
/// 順序不能改變：先由 `exe` 上層資料夾的名稱取得 App ID，設定並檢查那個資料夾的存取權限，
/// 之後才讀取日誌。
fn uninstall_target(env: &Env, exe: &Path, journal_path: &Path) -> Result<PathBuf, String> {
    let dir = exe.parent().ok_or("解除安裝程式沒有上層資料夾")?;
    let app_id = dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or("解除安裝資料夾的名稱不是 App ID")?;
    if !roots::uninstall_dir(env, app_id)
        .as_os_str()
        .eq_ignore_ascii_case(dir.as_os_str())
    {
        return Err(format!(
            "解除安裝程式不在這個範圍的解除安裝資料夾裡，不動手：{}",
            exe.display()
        ));
    }
    secure::secure_existing(env, app_id)
        .map_err(|e| format!("無法設定解除安裝資料夾的存取權限：{e}"))?;
    let runs = journal::read(journal_path).map_err(|e| format!("讀不懂解除安裝紀錄：{e}"))?;
    let installed = uninstall::installed(env, &runs).map_err(|e| e.to_string())?;
    let last = installed.runs.last().ok_or("紀錄裡沒有裝好的安裝")?;
    if !last.begin.app_id.eq_ignore_ascii_case(app_id) {
        return Err("解除安裝紀錄的 App ID 跟資料夾名稱不一樣".into());
    }
    Ok(last.begin.install_dir.clone())
}

/// 清單在管道訊息裡最多使用的大小。一則訊息的上限是 64 KB（`elevated::MAX_LINE`）。
const LIST_LIMIT: usize = 48 * 1024;

/// 縮短清單，讓結果放得進一則管道訊息。超過上限的那一項和後面全部的項目都捨去。
fn fit_list(list: Vec<BusyApp>) -> Vec<BusyApp> {
    let mut used = 0usize;
    list.into_iter()
        .take_while(|app| {
            // JSON 會把反斜線寫成兩個字元，所以乘以 2。另外加上欄位名稱、種類、括號、引號和逗號。
            used += app.name.len() * 2 + 32;
            used <= LIST_LIMIT
        })
        .collect()
}

/// 和 [`fit_list`] 相同，對象是結果頁的項目。另外傳回省略的項目數。
fn fit_items(list: Vec<Item>) -> (Vec<Item>, usize) {
    fit_items_within(list, &mut 0)
}

/// `used` 是同一則訊息裡已經使用的大小。多個清單共用同一個上限時，依序傳入同一個 `used`。
fn fit_items_within(mut list: Vec<Item>, used: &mut usize) -> (Vec<Item>, usize) {
    let fits = list
        .iter()
        .take_while(|item| {
            *used += match item {
                // 路徑乘以 2 的理由和 `fit_list` 相同。另外加上種類名稱、括號、引號和逗號。
                Item::Path(path) => path.len() * 2 + 16,
                Item::InstallDir
                | Item::StartMenuShortcut
                | Item::DesktopShortcut
                | Item::Registry
                | Item::Unknown => 32,
            };
            *used <= LIST_LIMIT
        })
        .count();
    let omitted = list.len() - fits;
    list.truncate(fits);
    (list, omitted)
}

/// 縮短移到資源回收筒的結果。檔案和資料夾合計不超過上限，檔案優先。
fn fit_recycled(r: ui::Recycled) -> ui::Recycled {
    let mut used = 0;
    let (files, files_omitted) = fit_items_within(r.files, &mut used);
    let (dirs, dirs_omitted) = fit_items_within(r.dirs, &mut used);
    ui::Recycled {
        moved: r.moved,
        files,
        dirs,
        more: r.more + files_omitted + dirs_omitted,
    }
}

/// 縮短安裝和解除安裝結果裡的清單。
fn fit_finished(finished: Finished) -> Finished {
    match finished {
        Finished::Installed {
            kept,
            left_behind,
            main_exe,
            desktop_shortcut,
        } => Finished::Installed {
            kept: fit_items(kept).0,
            left_behind,
            main_exe,
            desktop_shortcut,
        },
        Finished::Incomplete { left } => Finished::Incomplete {
            left: fit_items(left).0,
        },
        Finished::InUse { apps } => Finished::InUse {
            apps: fit_list(apps),
        },
        Finished::Uninstalled {
            kept,
            more,
            can_recycle,
        } => {
            let (kept, omitted) = fit_items(kept);
            Finished::Uninstalled {
                kept,
                more: more + omitted,
                can_recycle,
            }
        }
        Finished::UninstallIncomplete { left } => Finished::UninstallIncomplete {
            left: fit_items(left).0,
        },
        Finished::UninstallInUse { apps } => Finished::UninstallInUse {
            apps: fit_list(apps),
        },
        other => other,
    }
}

fn run_install(env: &Env, args: &Args, exe: &Path, say: &mut dyn FnMut(&str)) -> u8 {
    let Some(install_to) = &args.install_to else {
        return 2;
    };
    say(&format!("安裝到：{}", install_to.display()));
    let code = match install::install_logged(env, exe, install_to, &mut *say) {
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
    };
    file_type::notify(env);
    path_env::notify(env, say);
    code
}

/// 原檔交給暫存那份時，跟在交棒參數後面原樣傳下去的參數。測試環境：
/// `--test-env <根> <機碼> [--log <檔案>] [--no-ui] [--lang <語言>]`；正式環境什麼都不傳，暫存那份就會
/// 用正式環境。
fn pass_down(test: Option<&Args>) -> Vec<OsString> {
    let Some(args) = test else {
        return Vec::new();
    };
    let mut pass: Vec<OsString> = vec![
        "--test-env".into(),
        args.test_root.as_os_str().to_owned(),
        args.reg_root.clone().into(),
    ];
    if let Some(log) = &args.log {
        pass.push("--log".into());
        pass.push(log.as_os_str().to_owned());
    }
    if args.no_ui {
        pass.push("--no-ui".into());
    }
    if let Some((name, _)) = LANG_ARGS.iter().find(|(_, l)| Some(*l) == args.lang) {
        pass.push("--lang".into());
        pass.push(name.into());
    }
    pass
}

/// 要不要由解除安裝資料夾裡的原檔直接開啟畫面。
///
/// 整台電腦範圍的畫面會要求系統管理員權限，使用者從 Windows「設定」解除安裝時，畫面本身也已經
/// 有系統管理員權限。一般權限的程式寫得進暫存資料夾，可以在複製之後、啟動之前換掉複本，
/// 所以這個範圍的畫面不能從暫存資料夾開啟。
fn opens_in_place(env: &Env, ui: bool) -> bool {
    ui && env.scope == Scope::AllUsers
}

/// 解除安裝的原檔直接開啟畫面（任務單 109）。
fn run_in_place(env: &Env, journal: &Path, test: Option<&Args>, say: &mut dyn FnMut(&str)) -> u8 {
    // 工作資料夾是解除安裝資料夾時，寫檔程式會刪不掉那個資料夾。
    let _ = std::env::set_current_dir(&env.data_dir);
    say("直接從解除安裝資料夾開啟畫面");
    run_uninstall_ui(env, journal, test, say)
}

/// 解除安裝的原檔：不開畫面，交給暫存那份就結束，自己不拆。`ui`：失敗時跳訊息框。
fn run_hand_off(
    env: &Env,
    test: Option<&Args>,
    ui: bool,
    exe: &Path,
    journal: &Path,
    say: &mut dyn FnMut(&str),
) -> u8 {
    match self_delete::hand_off(env, exe, journal, &pass_down(test)) {
        Ok(h) => {
            say(&format!("交給暫存那份：{}", h.copy.display()));
            0
        }
        Err(e) => {
            say(&format!("交棒失敗：{e}"));
            if ui {
                show_error(ui_lang(test), texts::ERR_UNINSTALL_START, error_code(&e));
            }
            2
        }
    }
}

/// 依照日誌的位置選擇解除安裝要用的環境。日誌在整台電腦範圍的 `data_dir` 底下剛好兩層
/// （`<data_dir>\<App ID>\<日誌>`）時是整台電腦，其他情況都是目前使用者。
/// 這裡只選環境。日誌的位置是不是正確，由 `uninstall` 的允許的根檢查決定。
fn uninstall_env<'a>(user: &'a Env, machine: &'a Env, journal: &Path) -> &'a Env {
    let base = journal.parent().and_then(Path::parent);
    if base.is_some_and(|b| {
        b.as_os_str()
            .eq_ignore_ascii_case(machine.data_dir.as_os_str())
    }) {
        machine
    } else {
        user
    }
}

/// 暫存那份：確認身分、等原檔結束，依照日誌的位置選擇範圍，然後開畫面或直接照日誌拆。
/// `user` 是目前使用者的環境，確認暫存那份的位置時使用。`test` 是 `None` 時是正式環境，
/// 一律開畫面。
fn run_copy(
    user: &Env,
    machine: &Env,
    journal: &Path,
    parent: &str,
    test: Option<&Args>,
    exe: &Path,
    say: &mut dyn FnMut(&str),
) -> u8 {
    let ui = test.is_none_or(|a| !a.no_ui);
    let mut refuse = |why: String| {
        say(&why);
        if ui {
            show_error(ui_lang(test), texts::ERR_UNINSTALL_START, None);
        }
        2
    };
    // 自己不能有負載（有的話是安裝檔，不是解除安裝程式）。
    match payload::open(exe) {
        Ok(None) => {}
        Ok(Some(_)) => return refuse("身分不對：這支程式有安裝內容，不是解除安裝程式".into()),
        Err(e) => return refuse(format!("讀不懂程式裡的安裝內容：{e}")),
    }
    if !self_delete::is_handed_off_copy(user, exe) {
        return refuse("身分不對：這支程式不在暫存資料夾的交棒位置，不動手".into());
    }
    if let Err(e) = self_delete::wait_for_parent(parent) {
        return refuse(format!("等原檔失敗：{e}"));
    }
    let env = uninstall_env(user, machine, journal);
    // 正常流程不會走到這裡。這是避免別的程式以參數要求暫存那份處理整台電腦範圍。
    if opens_in_place(env, ui) {
        return refuse("整台電腦範圍的解除安裝程式不能從暫存資料夾執行，不動手".into());
    }
    if ui {
        return run_uninstall_ui(env, journal, test, say);
    }
    let code = log_uninstall(&uninstall::uninstall(env, journal), say);
    file_type::notify(env);
    path_env::notify(env, say);
    code
}

/// 解除安裝的結果寫進 log，回傳結束碼。
fn log_uninstall(
    result: &Result<UninstallReport, UninstallError>,
    say: &mut dyn FnMut(&str),
) -> u8 {
    match result {
        Ok(r) => {
            say_done(r, say);
            0
        }
        Err(e) => {
            say(&format!("失敗：{e}"));
            if let UninstallError::Incomplete(r) = e {
                for item in &r.report.items {
                    say(&format!("  還原 {}：{}", item.op.name(), item.outcome));
                }
            }
            1
        }
    }
}

/// 暫存那份開「拖到資源回收筒」的畫面，使用者拖進去才真的拆。
/// `test` 只用來組寫檔程式的命令列，正式環境是 `None`。
fn run_uninstall_ui(
    env: &Env,
    journal: &Path,
    test: Option<&Args>,
    say: &mut dyn FnMut(&str),
) -> u8 {
    let lang = ui_lang(test);
    let screen = match uninstall_screen(env, journal, secure::is_elevated(), lang) {
        Ok(s) => s,
        Err(e) => {
            say(&format!("讀不懂解除安裝紀錄：{e}"));
            show_error(lang, texts::ERR_UNINSTALL_RECORD, None);
            return 2;
        }
    };
    say(&format!(
        "開畫面（解除安裝）：{}，安裝在 {}",
        screen.name, screen.install_path
    ));
    let log = Arc::new(Mutex::new(Vec::new()));
    let worker = uninstall_worker(
        env,
        journal,
        Path::new(&screen.install_path),
        test,
        log.clone(),
    );
    let recycle = worker.recycle.clone();
    let recycle_thread = worker.recycle_thread.clone();
    let result = ui::run(screen, worker);
    finish_recycle(&recycle_thread, &recycle);
    for line in log.lock().map(|l| l.clone()).unwrap_or_default() {
        say(&line);
    }
    match result {
        Ok(None) => {
            say("沒開始就關掉了，什麼都沒動");
            0
        }
        Ok(Some(UiOutcome::Uninstalled { .. })) => 0,
        Ok(Some(o)) => {
            say(&format!("結束，沒有拆完：{o:?}"));
            1
        }
        Err(e) => {
            say(&format!("開不了解除安裝畫面：{e}"));
            show_error(lang, texts::ERR_OPEN_UNINSTALL, Some(e.code().0 as u32));
            2
        }
    }
}

/// 畫面要顯示的資料，全部從日誌和登錄表讀（只讀，不動手）。日誌讀不懂就不開畫面。
fn uninstall_screen(
    env: &Env,
    journal_path: &Path,
    elevated: bool,
    lang: Lang,
) -> Result<Screen, String> {
    let runs = journal::read(journal_path).map_err(|e| e.to_string())?;
    // 跟真的拆同一套規則（任務單 054）：名稱、版本、安裝目錄取最後一段。
    let uninstall::Installed { runs, roots } =
        uninstall::installed(env, &runs).map_err(|e| e.to_string())?;
    let Some(run) = runs.last() else {
        return Err("紀錄裡沒有裝好的安裝".into());
    };
    let dir = &run.begin.install_dir;
    let key = roots.uninstall_key();
    let name = reg_string(env.reg_root, &key, "DisplayName")
        .filter(|s| !s.trim().is_empty())
        .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| texts::NAME_UNKNOWN.get(lang).to_string());
    // 圖示：先用安裝時存下的那張（打包時放的，跟安裝畫面同一張，任務單 026）；
    // 沒有或不對勁（舊版裝的、打包時沒放圖）就從主程式挖，只認安裝資料夾裡的；再不行用一般圖示。
    let icon = match stored_icon(&roots) {
        Some(png) => AppIcon::Png(png),
        None => reg_string(env.reg_root, &key, "DisplayIcon")
            .map(PathBuf::from)
            .filter(|p| plain(p) && p.starts_with(dir))
            .map_or(AppIcon::Stock, AppIcon::Exe),
    };
    // 安裝時保存的背景圖、比例和箭頭。沒有或不合格時是沒有設定的值
    let look = stored_screen(&roots);
    Ok(Screen {
        mode: UiMode::Uninstall,
        lang,
        name,
        version: run.begin.app_version.clone(),
        install_path: dir.display().to_string(),
        icon,
        already_installed: false,
        kind: InstallKind::Fresh,
        new_version: run.begin.app_version.clone(),
        conflict: None,
        // 只有整台電腦範圍填入，畫面用它決定要不要等待權限。
        scope: (env.scope == Scope::AllUsers).then_some(ScopeOption {
            machine: true,
            enabled: false,
            other: None,
        }),
        blocked: None,
        elevated,
        aspect: look.aspect,
        arrow: ui_arrow(look.arrow_hidden, look.arrow_png.as_ref()),
        background: look.background.map(|image| Background {
            image,
            dark: look.background_dark,
        }),
    })
}

/// 解除安裝資料夾裡安裝時保存的檔案。要在解除安裝資料夾裡、是一般檔案（不是資料夾或連結）、
/// 不超過 `max` 個位元組。任何一項不符或讀不到就是 `None`。
fn stored_file(roots: &AllowedRoots, name: &str, max: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let path = roots.uninstall_dir().join(name);
    roots.check_in_uninstall_dir(&path).ok()?;
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > max as u64 {
        return None;
    }
    // 檢查完到讀之間檔案可能變大：最多讀上限多一個 byte，超過就不要。
    let mut data = Vec::new();
    File::open(&path)
        .ok()?
        .take(max as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() <= max).then_some(data)
}

/// 解除安裝資料夾裡安裝時存下的圖示。檔案要合格而且開頭是 PNG，否則換下一個來源，
/// 不讓解除安裝因為圖示失敗。內容能不能解碼交給畫圖那邊，解不開會退回一般圖示。
fn stored_icon(roots: &AllowedRoots) -> Option<Vec<u8>> {
    stored_file(roots, install::ICON_PNG, payload::MAX_ICON_LEN)
        .filter(|data| data.starts_with(&payload::PNG_SIGNATURE))
}

/// 解除安裝資料夾裡安裝時保存的畫面外觀（`screen.json`）。檔案不合格、讀不到或內容不符合格式時
/// 傳回沒有設定的值，不顯示錯誤，也不讓解除安裝失敗。
fn stored_screen(roots: &AllowedRoots) -> UninstallScreen {
    stored_file(roots, install::SCREEN_JSON, payload::MAX_SCREEN_LEN)
        .and_then(|data| UninstallScreen::from_json(&data).ok())
        .unwrap_or_default()
}

/// 讀登錄表的字串值（REG_SZ、REG_EXPAND_SZ，不展開）。沒有或不是字串就 `None`。
fn reg_string(root: RegRoot, key: &str, name: &str) -> Option<String> {
    let v = registry::read_value(root, key, name).ok()??;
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

/// 畫面叫它做事：目前使用者範圍在另一條執行緒呼叫解除安裝核心，整台電腦範圍則以系統管理員
/// 權限啟動寫檔程式。不能取消（2026-12-13 使用者決定）。
struct UninstallWorker {
    env: Env,
    journal: PathBuf,
    install_dir: PathBuf,
    /// 核心的詳細結果，畫面關掉之後寫進 log。
    log: Arc<Mutex<Vec<String>>>,
    /// 整台電腦範圍時是 `Some`：以系統管理員權限啟動解除安裝資料夾裡的程式。
    machine: Option<MachineUninstall>,
    /// 按下「移到資源回收筒」時要使用的資料。取出後就是 `None`，所以只會使用一次。
    recycle: Arc<Mutex<Option<RecycleControl>>>,
    /// 正在移到資源回收筒的執行緒。
    recycle_thread: Arc<Mutex<Option<JoinHandle<()>>>>,
}

/// 移到資源回收筒由誰執行。
enum RecycleControl {
    /// 目前使用者範圍：由畫面行程執行。
    Local { leftovers: Box<Leftovers> },
    /// 整台電腦範圍：由仍在執行的寫檔程式執行。
    Remote(RemoteRecycle),
}

/// 目前使用者範圍解除安裝的執行緒內容。`recycle` 在呼叫 `done` 之前填入。
fn run_uninstall_local(
    env: &Env,
    journal: &Path,
    install_dir: &Path,
    log: &Mutex<Vec<String>>,
    recycle: &Mutex<Option<RecycleControl>>,
    done: impl FnOnce(UiOutcome),
) {
    let mut result = uninstall::uninstall(env, journal);
    log_uninstall(&result, &mut |l| push_line(log, l));
    let outcome = uninstall_outcome(&result, install_dir);
    if let Ok(r) = &mut result
        && let Some(leftovers) = r.leftovers.take()
        && let Ok(mut slot) = recycle.lock()
    {
        *slot = Some(RecycleControl::Local { leftovers });
    }
    done(outcome);
}

/// 移到資源回收筒。沒有可以使用的資料，或無法得知寫檔程式的結果時傳回 `None`。
fn run_recycle(
    control: Option<RecycleControl>,
    install_dir: &Path,
    make: MakeBin,
    say: &mut dyn FnMut(&str),
) -> Option<ui::Recycled> {
    match control? {
        RecycleControl::Local { leftovers } => {
            Some(recycle_leftovers(*leftovers, install_dir, make, say))
        }
        RecycleControl::Remote(remote) => match remote.run() {
            Ok(r) => Some(ui::Recycled {
                moved: r.moved,
                files: r.files,
                dirs: r.dirs,
                more: r.more,
            }),
            Err(e) => {
                say(&format!("無法取得移到資源回收筒的結果：{e}"));
                None
            }
        },
    }
}

/// 解除安裝畫面關閉之後呼叫。先等待移動完成，再丟棄沒有使用的資料。丟棄 `RemoteRecycle` 會
/// 關閉管道，寫檔程式隨之結束。
fn finish_recycle(thread: &Mutex<Option<JoinHandle<()>>>, recycle: &Mutex<Option<RecycleControl>>) {
    let running = thread.lock().ok().and_then(|mut t| t.take());
    if let Some(running) = running {
        let _ = running.join();
    }
    if let Ok(mut slot) = recycle.lock() {
        *slot = None;
    }
}

/// 啟動解除安裝的寫檔程式需要的資料。
#[derive(Clone)]
struct MachineUninstall {
    /// 解除安裝資料夾裡的 `uninstall.exe`。不能使用暫存那份，因為一般權限的程式寫得進去。
    exe: PathBuf,
    /// 正式環境是 `None`。
    test: Option<WorkerTest>,
    launcher: Launcher,
}

/// 依照環境的範圍建立解除安裝畫面的 `Worker`。
fn uninstall_worker(
    env: &Env,
    journal: &Path,
    install_dir: &Path,
    test: Option<&Args>,
    log: Arc<Mutex<Vec<String>>>,
) -> UninstallWorker {
    let machine = (env.scope == Scope::AllUsers).then(|| MachineUninstall {
        // 日誌和解除安裝程式在同一個解除安裝資料夾裡。
        exe: journal.with_file_name(self_delete::COPY_NAME),
        test: worker_test(test),
        launcher: runas_worker,
    });
    UninstallWorker {
        env: env.clone(),
        journal: journal.to_path_buf(),
        install_dir: install_dir.to_path_buf(),
        log,
        machine,
        recycle: Arc::new(Mutex::new(None)),
        recycle_thread: Arc::new(Mutex::new(None)),
    }
}

impl UninstallWorker {
    /// 整台電腦範圍：以 `runas` 啟動寫檔程式，由 `elevated::drive` 驅動。
    fn start_machine(&self, machine: MachineUninstall, notify: Notifier) {
        let journal = self.journal.clone();
        let log = self.log.clone();
        let recycle = self.recycle.clone();
        let for_thread = notify.clone();
        // HWND 不能跨執行緒傳，所以先換成整數。
        let owner = notify.hwnd().0 as usize;
        let spawned = thread::Builder::new()
            .name("elevate".into())
            .spawn(move || {
                let (outcome, remote) = drive_machine_uninstall(
                    &journal,
                    &machine,
                    Some(HWND(owner as _)),
                    &mut |p| for_thread.progress(p),
                    &mut || for_thread.foreground(),
                    &mut |line| push_line(&log, line),
                );
                if let Ok(mut slot) = recycle.lock() {
                    *slot = remote.map(RecycleControl::Remote);
                }
                for_thread.done(outcome);
            });
        if spawned.is_err() {
            // 執行緒開不起來：什麼都還沒動。
            notify.done(UiOutcome::UninstallFailed { removed: false });
        }
    }
}

/// 要求權限之前先查詢正在使用檔案的程式（ADR-0018 第 3 節）。沒有時啟動寫檔程式並驅動它。
/// 寫檔程式可以移到資源回收筒時，另外傳回 `RemoteRecycle`。
/// 會等待，呼叫端必須在背景執行緒呼叫。
fn drive_machine_uninstall(
    journal: &Path,
    machine: &MachineUninstall,
    owner: Option<HWND>,
    progress: &mut dyn FnMut(f32),
    foreground: &mut dyn FnMut(),
    say: &mut dyn FnMut(&str),
) -> (UiOutcome, Option<RemoteRecycle>) {
    // 畫面行程自己就是 uninstall.exe，`find` 會排除自己。
    let apps = end_apps::find(&uninstall::files_in_use_check(journal));
    if !apps.is_empty() {
        say(&format!(
            "要求權限之前查到正在使用檔案的程式：{}，沒有啟動寫檔程式",
            joined_names(&apps)
        ));
        return (UiOutcome::UninstallInUse(apps), None);
    }
    let mut launch = |pipe: &str| {
        let args = uninstall_worker_args(pipe, std::process::id(), machine.test.as_ref());
        (machine.launcher)(&machine.exe, &args, owner)
    };
    let mut on_event = |e: Event| match e {
        Event::Foreground => foreground(),
        Event::Progress { done, total } => {
            if total > 0 {
                progress(done as f32 / total as f32);
            }
        }
    };
    // 解除安裝不能取消，所以取消旗標永遠不會設起來。
    let never = AtomicBool::new(false);
    let (result, recycle) = match elevated::drive(&mut launch, &mut on_event, &never) {
        Ok(d) => (Ok(d.finished), d.recycle),
        Err(e) => (Err(e), None),
    };
    say(&format!("寫檔程式的結果：{result:?}"));
    (drive_uninstall_outcome(result), recycle)
}

/// `drive` 的結果對到解除安裝畫面的結果。
fn drive_uninstall_outcome(r: Result<Finished, DriveError>) -> UiOutcome {
    match r {
        Ok(
            f @ (Finished::Uninstalled { .. }
            | Finished::UninstallIncomplete { .. }
            | Finished::UninstallInUse { .. }
            | Finished::UninstallFailed { .. }),
        ) => ui_outcome(f).0,
        // 安裝的結果，正常不會發生。
        Ok(_) => UiOutcome::UninstallInterrupted,
        // ERROR_CANCELLED：使用者在權限確認視窗按了「否」。
        Err(DriveError::Launch(e)) if e.raw_os_error() == Some(1223) => UiOutcome::ElevationDenied,
        Err(DriveError::Launch(_) | DriveError::Pipe(_) | DriveError::NotConnected(_)) => {
            UiOutcome::UninstallFailed { removed: false }
        }
        Err(DriveError::Lost(_)) => UiOutcome::UninstallInterrupted,
    }
}

impl Worker for UninstallWorker {
    fn start(&mut self, notify: Notifier) {
        if let Some(machine) = &self.machine {
            self.start_machine(machine.clone(), notify);
            return;
        }
        let env = self.env.clone();
        let journal = self.journal.clone();
        let install_dir = self.install_dir.clone();
        let log = self.log.clone();
        let recycle = self.recycle.clone();
        let for_thread = notify.clone();
        let spawned = thread::Builder::new()
            .name("uninstall".into())
            .spawn(move || {
                run_uninstall_local(&env, &journal, &install_dir, &log, &recycle, |outcome| {
                    for_thread.done(outcome)
                });
                file_type::notify(&env);
                path_env::notify(&env, &mut |line| push_line(&log, line));
            });
        if spawned.is_err() {
            // 執行緒開不起來：什麼都還沒動。
            notify.done(UiOutcome::UninstallFailed { removed: false });
        }
    }

    fn recycle_kept(&mut self, notify: Notifier) {
        let recycle = self.recycle.clone();
        let install_dir = self.install_dir.clone();
        let log = self.log.clone();
        let for_thread = notify.clone();
        let spawned = thread::Builder::new()
            .name("recycle".into())
            .spawn(move || {
                // 鎖在這一行結束時就釋放，移動期間不持有。
                let control = recycle.lock().ok().and_then(|mut slot| slot.take());
                let result = run_recycle(control, &install_dir, shell_bin, &mut |line| {
                    push_line(&log, line)
                });
                for_thread.recycled(result);
            });
        match spawned {
            Ok(running) => {
                if let Ok(mut t) = self.recycle_thread.lock() {
                    *t = Some(running);
                }
            }
            // 執行緒開不起來：沒有改變任何檔案。
            Err(_) => notify.recycled(None),
        }
    }

    fn check(&mut self, notify: Notifier) {
        let journal = self.journal.clone();
        let log = self.log.clone();
        // 開不起來就算了：倒數完真的拆時核心還會再查
        let _ = thread::Builder::new()
            .name("in-use-check".into())
            .spawn(move || {
                let apps = uninstall::in_use_now(&journal);
                if apps.is_empty() {
                    return;
                }
                if let Ok(mut l) = log.lock() {
                    l.push(format!("倒數時的檢查查到正在執行：{}", joined_names(&apps)));
                }
                notify.in_use(apps);
            });
    }

    fn end_apps(&mut self, force: bool, shown: Vec<String>, notify: Notifier) {
        let journal = self.journal.clone();
        spawn_end_apps(
            UiMode::Uninstall,
            force,
            shown,
            move || uninstall::files_in_use_check(&journal),
            self.log.clone(),
            notify,
        );
    }

    fn show_folder(&mut self) {
        // SAFETY: 字串在呼叫期間都活著；沒有擁有者視窗。
        unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(self.install_dir.as_os_str()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

/// 解除安裝核心的結果對到畫面的結果。
fn uninstall_outcome(
    result: &Result<UninstallReport, UninstallError>,
    install_dir: &Path,
) -> UiOutcome {
    ui_outcome(uninstall_finished(result, install_dir, true)).0
}

/// 解除安裝核心的結果轉成管道上的結果。`can_recycle` 是呼叫的人能不能提供移到資源回收筒。
/// 解除安裝成功而且有可以移動的檔案時，結果的 `can_recycle` 才是 `true`。
fn uninstall_finished(
    result: &Result<UninstallReport, UninstallError>,
    install_dir: &Path,
    can_recycle: bool,
) -> Finished {
    match result {
        Ok(r) => Finished::Uninstalled {
            kept: kept_list(r, install_dir),
            more: 0,
            can_recycle: can_recycle && r.leftovers.is_some(),
        },
        Err(UninstallError::Incomplete(r)) => Finished::UninstallIncomplete {
            left: left_over(&r.report, install_dir),
        },
        // 入口還在，可以再解除安裝一次。
        Err(UninstallError::MoveAway(_)) => Finished::UninstallIncomplete {
            left: vec![Item::Path(install::UNINSTALL_EXE.to_string())],
        },
        // 有程式開著要刪的檔案：什麼都沒動，請使用者先結束它們（任務單 024）。
        Err(UninstallError::InUse(apps)) => Finished::UninstallInUse { apps: apps.clone() },
        // 項目都拆了，只剩日誌或空資料夾沒收掉。
        Err(UninstallError::Cleanup(_)) => Finished::UninstallFailed { removed: true },
        // 日誌讀不懂、對不起來、位置不允許：什麼都沒動。
        Err(_) => Finished::UninstallFailed { removed: false },
    }
}

/// 留下來的東西：改過的檔案，加上裡面有新東西的資料夾（已經因為留下的檔案而在的就不重複列）。
fn kept_list(r: &UninstallReport, install_dir: &Path) -> Vec<Item> {
    let mut kept: Vec<Item> = r
        .kept_files
        .iter()
        .map(|p| Item::from_path(p, install_dir))
        .collect();
    for d in &r.kept_dirs {
        if r.kept_files.iter().any(|f| f.starts_with(d)) {
            continue;
        }
        let entry = Item::from_path(d, install_dir);
        if !kept.contains(&entry) {
            kept.push(entry);
        }
    }
    kept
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
    use std::os::windows::io::{FromRawHandle, OwnedHandle};

    use windows::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
    use windows::Win32::System::Threading::GetCurrentProcess;

    use std::sync::atomic::AtomicUsize;

    use super::*;
    use stub::item::Item as ListItem;
    use stub::ui::Aspect;

    /// 測試用的圖片：只有 PNG 的檔頭。安裝和讀取只檢查檔頭，不解碼。`tag` 讓內容彼此不同。
    fn test_picture(tag: u8) -> Vec<u8> {
        let mut v = payload::PNG_SIGNATURE.to_vec();
        v.extend_from_slice(&13u32.to_be_bytes());
        v.extend_from_slice(b"IHDR");
        v.extend_from_slice(&10u32.to_be_bytes());
        v.extend_from_slice(&10u32.to_be_bytes());
        v.extend_from_slice(&[8, 6, 0, 0, 0, tag]);
        v
    }

    #[test]
    fn 解除安裝畫面的外觀_只認合格的_screen_json() {
        let t = TestEnv::new();
        let app_id = "0123456789abcdef0123456789abcdef";
        let roots =
            AllowedRoots::for_run(&t.env, &t.root.join("Programs").join("Foo"), app_id).unwrap();
        let udir = roots.uninstall_dir();
        std::fs::create_dir_all(&udir).unwrap();
        let path = udir.join(install::SCREEN_JSON);
        let none = UninstallScreen::default();

        assert_eq!(stored_screen(&roots), none, "沒有這個檔案");

        let want = UninstallScreen {
            aspect: Aspect::Portrait,
            background: Some(test_picture(1)),
            background_dark: Some(test_picture(2)),
            arrow_png: Some(test_picture(3)),
            arrow_hidden: false,
        };
        let mut json = want.to_json().unwrap();
        std::fs::write(&path, &json).unwrap();
        assert_eq!(stored_screen(&roots), want);

        // JSON 結尾的空白不影響內容，用來湊到剛好的大小
        json.resize(payload::MAX_SCREEN_LEN, b' ');
        std::fs::write(&path, &json).unwrap();
        assert_eq!(stored_screen(&roots), want, "剛好等於上限");

        json.push(b' ');
        std::fs::write(&path, &json).unwrap();
        assert_eq!(stored_screen(&roots), none, "超過上限");

        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(stored_screen(&roots), none, "不是 JSON");

        let bad = UninstallScreen {
            background: Some(b"not an image".to_vec()),
            ..want
        };
        std::fs::write(&path, bad.to_json().unwrap()).unwrap();
        assert_eq!(stored_screen(&roots), none, "背景不是圖片");

        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(stored_screen(&roots), none, "是資料夾");
    }

    #[test]
    fn 解除安裝畫面使用安裝時保存的背景() {
        let files: [(&str, &[u8]); 1] = [("app.exe", b"MZ-fake-main")];
        for with_background in [true, false] {
            let t = TestEnv::new();
            let exe = t.root.join("setup.exe");
            let mut m = manifest_for(&files);
            if with_background {
                m.aspect = Aspect::Portrait;
                m.background = Some(test_picture(1));
                m.background_dark = Some(test_picture(2));
                m.arrow_png = Some(test_picture(3));
            }
            write_installer(
                &exe,
                &fake_exe(),
                &m,
                &[b"MZ-fake-main"],
                payload::Codec::Xz,
            );
            install_default(&t.env, &exe);
            let journal = roots::uninstall_dir(&t.env, &m.app_id).join(journal::FILE_NAME);

            let s = uninstall_screen(&t.env, &journal, false, Lang::En).unwrap();

            if with_background {
                assert_eq!(s.aspect, Aspect::Portrait);
                let background = s.background.expect("背景圖");
                assert_eq!(background.image, test_picture(1));
                assert_eq!(background.dark, Some(test_picture(2)));
                assert!(matches!(&s.arrow, Arrow::Image(data) if *data == test_picture(3)));
            } else {
                assert_eq!(s.aspect, Aspect::Standard);
                assert!(s.background.is_none());
                assert!(matches!(s.arrow, Arrow::Builtin));
            }
        }
    }

    fn busy_app(name: &str) -> BusyApp {
        BusyApp {
            name: name.into(),
            kind: BusyKind::Window,
        }
    }

    #[test]
    fn 解除安裝畫面的圖示_只認合格的_icon_png() {
        use stub::env::testing::TestEnv;
        let t = TestEnv::new();
        let app_id = "0123456789abcdef0123456789abcdef";
        let roots =
            AllowedRoots::for_run(&t.env, &t.root.join("Programs").join("Foo"), app_id).unwrap();
        let udir = roots.uninstall_dir();
        std::fs::create_dir_all(&udir).unwrap();
        let icon = udir.join(install::ICON_PNG);
        let png = |n: usize| {
            let mut v = payload::PNG_SIGNATURE.to_vec();
            v.resize(n, 7);
            v
        };

        assert_eq!(stored_icon(&roots), None, "沒有這個檔");

        std::fs::write(&icon, png(100)).unwrap();
        assert_eq!(stored_icon(&roots), Some(png(100)));

        std::fs::write(&icon, png(payload::MAX_ICON_LEN)).unwrap();
        assert!(stored_icon(&roots).is_some(), "剛好上限可以");

        std::fs::write(&icon, png(payload::MAX_ICON_LEN + 1)).unwrap();
        assert_eq!(stored_icon(&roots), None, "太大");

        std::fs::write(&icon, b"GIF89a not a png").unwrap();
        assert_eq!(stored_icon(&roots), None, "不是 PNG 開頭");

        std::fs::remove_file(&icon).unwrap();
        std::fs::create_dir(&icon).unwrap();
        assert_eq!(stored_icon(&roots), None, "是資料夾");
    }

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn 有權限時_測試用的參數一律拒絕() {
        let cases: [&[&str]; 6] = [
            &["--test-env"],
            &["--log"],
            &["--no-ui"],
            &[
                "--worker",
                "pipe",
                "1",
                "--install-to",
                r"C:\t\Foo",
                "--log",
                r"C:\t\log.txt",
            ],
            &[
                "--worker",
                "pipe",
                "1",
                "--uninstall",
                "--test-env",
                r"C:\t",
                r"Software\DewTest\abc",
            ],
            &[
                "--uninstall-from",
                r"C:\t\journal",
                "--parent",
                "1",
                "--no-ui",
            ],
        ];
        for case in cases {
            assert!(refuses_test_args(&v(case), false, || Ok(true)), "{case:?}");
        }
    }

    #[test]
    fn 查不到權限時_測試用的參數一律拒絕() {
        let argv = v(&["--test-env", r"C:\t", r"Software\DewTest\abc"]);
        assert!(refuses_test_args(&argv, false, || Err(io::Error::other(
            "查不到"
        ))));
    }

    #[test]
    fn 沒有權限時_測試用的參數可以使用() {
        let argv = v(&[
            "--test-env",
            r"C:\t",
            r"Software\DewTest\abc",
            "--log",
            r"C:\t\log.txt",
        ]);
        assert!(!refuses_test_args(&argv, false, || Ok(false)));
    }

    #[test]
    fn 除錯版_不檢查權限() {
        let argv = v(&["--test-env", r"C:\t", r"Software\DewTest\abc"]);
        assert!(!refuses_test_args(&argv, true, || panic!("不應該查詢權限")));
    }

    #[test]
    fn 正式流程的參數_不檢查權限() {
        let strings = |args: Vec<OsString>| -> Vec<String> {
            args.iter()
                .map(|a| a.to_str().unwrap().to_string())
                .collect()
        };
        let cases = [
            Vec::new(),
            strings(worker_args("pipe", 1, Path::new(r"C:\t\Foo"), None)),
            strings(uninstall_worker_args("pipe", 1, None)),
            v(&["--uninstall-from", r"C:\t\journal", "--parent", "1"]),
        ];
        for argv in cases {
            assert!(
                !refuses_test_args(&argv, false, || panic!("不應該查詢權限")),
                "{argv:?}"
            );
        }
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
    fn 有_install_to_或_no_ui_是沒有畫面的那條() {
        let base = ["--test-env", r"C:\t", r"Software\DewTest\abc"];
        let mut a = v(&base);
        a.extend(v(&["--install-to", r"C:\t\Foo"]));
        assert!(matches!(launch(&a), Ok(Launch::Headless(_))));
        let mut a = v(&base);
        a.extend(v(&[ARG_FROM, r"C:\t\j", ARG_PARENT, "4", "--no-ui"]));
        assert!(matches!(launch(&a), Ok(Launch::Headless(_))));
        // 021：交棒參數本身不再代表沒有畫面，暫存那份預設開畫面
        let mut a = v(&base);
        a.extend(v(&[ARG_FROM, r"C:\t\j", ARG_PARENT, "4"]));
        assert!(matches!(launch(&a), Ok(Launch::TestUi(_))));
    }

    // ---------- 021：解除安裝的環境和交棒參數 ----------

    #[test]
    fn 剛好只有交棒參數是正式環境的暫存那份() {
        let l = launch(&v(&[ARG_FROM, r"C:\u\j.jsonl", ARG_PARENT, "4"])).unwrap();
        assert_eq!(
            l,
            Launch::ProductionCopy {
                from: PathBuf::from(r"C:\u\j.jsonl"),
                parent: "4".into()
            }
        );
        // 日誌不是乾淨的絕對路徑
        for bad in ["j", r"C:\u\..\j"] {
            assert!(
                launch(&v(&[ARG_FROM, bad, ARG_PARENT, "4"])).is_err(),
                "{bad}"
            );
        }
        // 順序不對、多了別的參數：照一般規則，沒有 --test-env 就拒絕
        assert!(launch(&v(&[ARG_PARENT, "4", ARG_FROM, r"C:\u\j"])).is_err());
        for extra in ["--no-ui", "--log", "--bogus"] {
            let a = v(&[ARG_FROM, r"C:\u\j", ARG_PARENT, "4", extra]);
            assert!(launch(&a).is_err(), "{extra}");
        }
    }

    #[test]
    fn no_ui_一定要跟_test_env_一起() {
        assert!(launch(&v(&["--no-ui"])).is_err());
        assert!(launch(&v(&["--no-ui", "--log", r"C:\t\l.txt"])).is_err());
        let a = launch(&v(&[
            "--test-env",
            r"C:\t",
            r"Software\DewTest\abc",
            "--no-ui",
        ]));
        let Ok(Launch::Headless(a)) = a else {
            panic!("應該是 Headless：{a:?}");
        };
        assert!(a.no_ui);
        assert!(check_shape(&a, Kind::Uninstall).is_ok());
    }

    /// 原檔收到什麼、交棒時怎麼組參數，暫存那份照同一套規則解析，要得到一樣的環境和模式。
    fn copy_launch(original: &[&str]) -> Launch {
        let test = match launch(&v(original)).unwrap() {
            Launch::Production => None,
            Launch::TestUi(a) | Launch::Headless(a) => Some(a),
            l => panic!("原檔不該是 {l:?}"),
        };
        // 跟 self_delete::hand_off 一樣：交棒參數在前，原樣傳的在後。
        let mut argv = v(&[ARG_FROM, r"C:\u\j.jsonl", ARG_PARENT, "4"]);
        for p in pass_down(test.as_ref()) {
            argv.push(p.into_string().unwrap());
        }
        launch(&argv).unwrap()
    }

    fn silent_launch(args: &[&str], test: bool) -> Launch {
        Launch::Silent {
            args: args.iter().map(|a| a.to_string()).collect(),
            test: test.then(|| (PathBuf::from(r"C:\t"), r"Software\DewTest\x".to_string())),
        }
    }

    const SILENT_ENV: [&str; 3] = ["--test-env", r"C:\t", r"Software\DewTest\x"];

    #[test]
    fn 無訊息模式() {
        assert_eq!(
            launch(&v(&["/quiet"])),
            Ok(silent_launch(&["/quiet"], false))
        );
        let [flag, root, reg] = SILENT_ENV;
        for argv in [
            ["/quiet", "/closeapps", flag, root, reg],
            [flag, root, reg, "/quiet", "/closeapps"],
            ["/quiet", flag, root, reg, "/closeapps"],
        ] {
            assert_eq!(
                launch(&v(&argv)),
                Ok(silent_launch(&["/quiet", "/closeapps"], true)),
                "{argv:?}"
            );
        }
    }

    #[test]
    fn 無訊息模式不接受其他參數() {
        let [flag, root, reg] = SILENT_ENV;
        for argv in [
            &["/quiet", "--log", r"C:\t\x.log"][..],
            &["/quiet", "--no-ui"],
            &["/quiet", "--install-to", r"C:\t\a"],
            &["/quiet", "--lang", "en"],
            &["/quiet", "quiet"],
            &["/quiet", flag, root],
            &["/quiet", flag, root, reg, flag, root, reg],
            &["/quiet", flag, root, r"Software\Other"],
            &["/quiet", flag, "relative", reg],
        ] {
            assert!(launch(&v(argv)).is_err(), "{argv:?}");
        }
        // 寫檔程式不接受無訊息模式的參數。
        let mut argv = worker_ok();
        argv.push("/quiet".to_string());
        assert!(launch(&argv).is_err());
    }

    #[test]
    fn 暫存那份收到的環境跟原檔一致() {
        // 正式環境：什麼都不傳，暫存那份也是正式環境
        assert!(pass_down(None).is_empty());
        assert!(matches!(copy_launch(&[]), Launch::ProductionCopy { .. }));

        // 測試環境開畫面：根目錄、機碼、log 都傳下去，暫存那份也開畫面
        let l = copy_launch(&[
            "--test-env",
            r"C:\t",
            r"Software\DewTest\abc",
            "--log",
            r"C:\t\l.txt",
        ]);
        let Launch::TestUi(a) = l else {
            panic!("應該是 TestUi：{l:?}");
        };
        assert_eq!(a.test_root, PathBuf::from(r"C:\t"));
        assert_eq!(a.reg_root, r"Software\DewTest\abc");
        assert_eq!(a.log, Some(PathBuf::from(r"C:\t\l.txt")));
        assert!(!a.no_ui);
        assert!(check_shape(&a, Kind::Copy).is_ok());

        // 測試環境不開畫面：--no-ui 也要傳下去
        let l = copy_launch(&["--test-env", r"C:\t", r"Software\DewTest\abc", "--no-ui"]);
        let Launch::Headless(a) = l else {
            panic!("應該是 Headless：{l:?}");
        };
        assert!(a.no_ui);
        assert_eq!(a.log, None);
        assert!(check_shape(&a, Kind::Copy).is_ok());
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

    // ---------- 095：寫檔程式的參數 ----------

    const PIPE: &str = r"\\.\pipe\Dew-0123456789abcdef0123456789abcdef";

    fn worker_ok() -> Vec<String> {
        v(&[
            "--worker",
            PIPE,
            "1234",
            "--install-to",
            r"C:\t\Machine\Programs\Foo",
            "--test-env",
            r"C:\t",
            r"Software\DewTest\abc",
            "--log",
            r"C:\t\l.txt",
        ])
    }

    #[test]
    fn parse_worker_正確的參數() {
        let Ok(Launch::Worker(a)) = launch(&worker_ok()) else {
            panic!("應該是 Worker");
        };
        assert_eq!(
            a,
            WorkerArgs {
                pipe: PIPE.into(),
                ui_pid: 1234,
                job: WorkerJob::Install {
                    install_to: PathBuf::from(r"C:\t\Machine\Programs\Foo"),
                },
                test: Some((PathBuf::from(r"C:\t"), r"Software\DewTest\abc".into())),
                log: Some(PathBuf::from(r"C:\t\l.txt")),
            }
        );
        // 正式環境：沒有 --test-env，也沒有 --log。
        let a = parse_worker(&v(&[PIPE, "7", "--install-to", r"C:\Program Files\Foo"])).unwrap();
        assert_eq!(a.test, None);
        assert_eq!(a.log, None);
        assert_eq!(
            a.job,
            WorkerJob::Install {
                install_to: PathBuf::from(r"C:\Program Files\Foo")
            }
        );
    }

    #[test]
    fn parse_worker_每一種錯誤() {
        let err = |a: &[&str]| parse_worker(&v(a)).unwrap_err();
        let missing = "--worker 後面要接管道名稱和畫面的 pid";
        assert_eq!(err(&[]), missing);
        assert_eq!(err(&[PIPE]), missing);
        for pid in ["0", "abc", "-1", "4294967296", ""] {
            assert_eq!(err(&[PIPE, pid]), "畫面的 pid 不正確", "{pid}");
        }
        assert_eq!(err(&[PIPE, "1"]), "缺 --install-to <資料夾>");
        let base = [PIPE, "1", "--install-to", r"C:\t\Foo"];
        let with = |extra: &[&str]| {
            let mut a: Vec<&str> = base.to_vec();
            a.extend(extra);
            err(&a)
        };
        for bad in ["--no-ui", "--uninstall-from", "--parent", "--worker", "x"] {
            assert_eq!(with(&[bad]), format!("不認得的參數：{bad}"));
        }
        assert_eq!(
            with(&["--install-to", r"C:\t\Bar"]),
            "--install-to 只能出現一次"
        );
        let test = ["--test-env", r"C:\t", r"Software\DewTest\abc"];
        assert_eq!(
            with(&[test[0], test[1], test[2], test[0], test[1], test[2]]),
            "--test-env 只能出現一次"
        );
        assert_eq!(with(&["--log", "a", "--log", "b"]), "--log 只能出現一次");
        assert_eq!(with(&["--log"]), "--log 後面要接檔案");
        assert_eq!(
            with(&["--test-env", r"C:\t"]),
            "--test-env 後面要接暫存根目錄和測試機碼"
        );
        assert_eq!(
            err(&[PIPE, "1", "--install-to"]),
            "--install-to 後面要接資料夾"
        );
        // 安裝資料夾要是乾淨的絕對路徑。
        for bad in ["Foo", r"C:\t\..\x"] {
            assert_eq!(
                err(&[PIPE, "1", "--install-to", bad]),
                "安裝資料夾要是絕對路徑，而且不能有 .."
            );
        }
        // 測試環境：機碼、根目錄、安裝資料夾的位置。
        let with_test = |reg: &str, root: &str, to: &str| {
            err(&[PIPE, "1", "--install-to", to, "--test-env", root, reg])
        };
        assert!(with_test(r"Software\Other", r"C:\t", r"C:\t\Foo").starts_with("測試機碼一定要在"));
        assert_eq!(
            with_test(r"Software\DewTest\abc", "t", r"C:\t\Foo"),
            "暫存根目錄要是絕對路徑，而且不能有 .."
        );
        assert_eq!(
            with_test(r"Software\DewTest\abc", r"C:\t", r"D:\x\Foo"),
            "安裝資料夾一定要在暫存根目錄底下"
        );
        assert_eq!(
            with_test(r"Software\DewTest\abc", r"C:\t", r"C:\t"),
            "安裝資料夾一定要在暫存根目錄底下"
        );
        // 只有 --worker 沒有任何值，也走同一條路。
        assert!(launch(&v(&["--worker"])).is_err());
        // --worker 不是第一個參數時，不當成寫檔程式。
        assert!(launch(&v(&["--no-ui", "--worker", PIPE, "1"])).is_err());
    }

    #[test]
    fn parse_worker_解除安裝() {
        let a = parse_worker(&v(&[PIPE, "7", "--uninstall"])).unwrap();
        assert_eq!(a.job, WorkerJob::Uninstall);
        assert_eq!((a.test, a.log), (None, None));
        let a = parse_worker(&v(&[
            PIPE,
            "7",
            "--uninstall",
            "--test-env",
            r"C:\t",
            r"Software\DewTest\abc",
            "--log",
            r"C:\t\log.txt",
        ]))
        .unwrap();
        assert_eq!(a.job, WorkerJob::Uninstall);
        assert_eq!(
            a.test,
            Some((PathBuf::from(r"C:\t"), r"Software\DewTest\abc".to_string()))
        );
        assert_eq!(a.log, Some(PathBuf::from(r"C:\t\log.txt")));
    }

    #[test]
    fn parse_worker_解除安裝的錯誤() {
        let err = |a: &[&str]| parse_worker(&v(a)).unwrap_err();
        let both = "--uninstall 和 --install-to 不能一起使用";
        assert_eq!(
            err(&[PIPE, "1", "--uninstall", "--install-to", r"C:\t\Foo"]),
            both
        );
        assert_eq!(
            err(&[PIPE, "1", "--install-to", r"C:\t\Foo", "--uninstall"]),
            both
        );
        assert_eq!(
            err(&[PIPE, "1", "--uninstall", "--uninstall"]),
            "--uninstall 只能出現一次"
        );
        assert_eq!(err(&[PIPE, "1"]), "缺 --install-to <資料夾>");
    }

    #[test]
    fn 解除安裝的四種結果對到畫面() {
        let list = vec![ListItem::Path("a".to_string())];
        let apps = vec![busy_app("a")];
        for (finished, outcome) in [
            (
                Finished::Uninstalled {
                    kept: list.clone(),
                    more: 2,
                    can_recycle: true,
                },
                UiOutcome::Uninstalled {
                    kept: list.clone(),
                    more: 2,
                    can_recycle: true,
                },
            ),
            (
                Finished::UninstallIncomplete { left: list.clone() },
                UiOutcome::UninstallIncomplete(list.clone()),
            ),
            (
                Finished::UninstallInUse { apps: apps.clone() },
                UiOutcome::UninstallInUse(apps.clone()),
            ),
            (
                Finished::UninstallFailed { removed: true },
                UiOutcome::UninstallFailed { removed: true },
            ),
            (
                Finished::UninstallFailed { removed: false },
                UiOutcome::UninstallFailed { removed: false },
            ),
        ] {
            assert_eq!(
                ui_outcome(finished.clone()),
                (outcome, None),
                "{finished:?}"
            );
        }
    }

    #[test]
    fn 搬不走時算沒有拆完() {
        let dir = PathBuf::from(r"C:\t\Foo");
        let result = Err(UninstallError::MoveAway(io::Error::from_raw_os_error(5)));
        let left = vec![ListItem::Path("uninstall.exe".to_string())];
        assert_eq!(
            uninstall_finished(&result, &dir, true),
            Finished::UninstallIncomplete { left: left.clone() }
        );
        assert_eq!(
            uninstall_outcome(&result, &dir),
            UiOutcome::UninstallIncomplete(left)
        );
    }

    #[test]
    fn 沒有細節時列出不明的項目() {
        assert_eq!(
            left_over(&Report::default(), Path::new(r"C:\t\Foo")),
            vec![ListItem::Unknown]
        );
    }

    fn long_items() -> Vec<ListItem> {
        vec![ListItem::Path(r"folder\".repeat(30)); 3000]
    }

    #[test]
    fn 項目太多時縮短到一則訊息放得下() {
        let long = long_items();
        let (cut, omitted) = fit_items(long.clone());
        assert!(!cut.is_empty() && cut.len() < long.len(), "{}", cut.len());
        assert_eq!(cut[..], long[..cut.len()]);
        assert_eq!(omitted, long.len() - cut.len());

        let result = fit_finished(Finished::Uninstalled {
            kept: long.clone(),
            more: 0,
            can_recycle: true,
        });
        assert!(matches!(&result, Finished::Uninstalled { kept, more, .. }
                if kept.len() == cut.len() && *more == omitted),);
        let line = elevated::encode(&ToUi::Finished { result }).unwrap();
        assert!(line.len() <= elevated::MAX_LINE);

        // 檔案和資料夾合計受同一個上限限制，檔案優先。
        let short = vec![ListItem::Path("d".into()); 3];
        let r = fit_recycled(ui::Recycled {
            moved: 1,
            files: long.clone(),
            dirs: short.clone(),
            more: 0,
        });
        assert_eq!(r.files, cut);
        assert!(r.dirs.is_empty());
        assert_eq!(r.more, omitted + short.len());
        let line = elevated::encode(&ToUi::Recycled {
            moved: r.moved,
            files: r.files,
            dirs: r.dirs,
            more: r.more,
        })
        .unwrap();
        assert!(line.len() <= elevated::MAX_LINE);

        let r = fit_recycled(ui::Recycled {
            moved: 1,
            files: short.clone(),
            dirs: long.clone(),
            more: 0,
        });
        assert_eq!(r.files, short);
        assert_eq!(r.more, long.len() - r.dirs.len());
    }

    #[test]
    fn 安裝結果的清單太長時也會縮短() {
        for result in [
            Finished::Installed {
                kept: long_items(),
                left_behind: true,
                main_exe: PathBuf::from(r"C:\t\Foo\a.exe"),
                desktop_shortcut: true,
            },
            Finished::Incomplete { left: long_items() },
        ] {
            let message = ToUi::Finished {
                result: fit_finished(result),
            };
            elevated::encode(&message).unwrap();
        }
    }

    #[test]
    fn 縮短清單() {
        assert_eq!(fit_list(vec![]), Vec::<BusyApp>::new());
        let short = vec![busy_app("a.txt"), busy_app(r"data\readme.txt")];
        assert_eq!(fit_list(short.clone()), short);
        // 名稱很短時，訊息的大小主要來自欄位名稱和種類。
        for (name, count) in [
            ("x".repeat(200), 2000),
            ("\\".repeat(200), 2000),
            ("x".to_string(), 8000),
        ] {
            let item = BusyApp {
                name,
                kind: BusyKind::NoWindow,
            };
            let long = vec![item; count];
            let cut = fit_list(long.clone());
            assert!(!cut.is_empty() && cut.len() < long.len(), "{}", cut.len());
            assert_eq!(cut[..], long[..cut.len()]);
            let message = ToUi::Finished {
                result: Finished::UninstallInUse { apps: cut },
            };
            elevated::encode(&message).unwrap();
        }
    }

    #[test]
    fn parse_的行為不變() {
        let err = |a: &[&str]| parse(&v(a)).unwrap_err();
        assert_eq!(
            err(&["--install-to", r"C:\t\Foo"]),
            "要加 --test-env <暫存根目錄> <測試機碼>（沒有任何參數才是正式環境）"
        );
        assert_eq!(
            err(&["--test-env", r"C:\t", r"Software\Other"]),
            r"測試機碼一定要在 Software\DewTest\ 底下：Software\Other"
        );
        assert_eq!(
            err(&["--test-env", "t", r"Software\DewTest\abc"]),
            "暫存根目錄要是絕對路徑，而且不能有 .."
        );
        let ok = ["--test-env", r"C:\t", r"Software\DewTest\abc"];
        let with = |to: &str| {
            let mut a = vec!["--install-to", to];
            a.extend(ok);
            err(&a)
        };
        assert_eq!(
            with("Foo"),
            "暫存根目錄和安裝資料夾都要是絕對路徑，而且不能有 .."
        );
        assert_eq!(with(r"D:\x"), "安裝資料夾一定要在暫存根目錄底下");
        assert_eq!(with(r"C:\t"), "安裝資料夾一定要在暫存根目錄底下");
        assert_eq!(err(&["--bogus"]), "不認得的參數：--bogus");
    }

    #[test]
    fn finished_與畫面結果一一對應() {
        let exe = PathBuf::from(r"C:\t\Foo\a.exe");
        let cases = [
            (
                Finished::Installed {
                    kept: vec![ListItem::Path("a.dll".into())],
                    left_behind: true,
                    main_exe: exe.clone(),
                    desktop_shortcut: true,
                },
                UiOutcome::Installed {
                    kept: vec![ListItem::Path("a.dll".into())],
                    left_behind: true,
                    desktop_shortcut: true,
                },
                Some(exe),
            ),
            (
                Finished::RolledBack {
                    cause: WireCause::DiskFull,
                },
                UiOutcome::InstallRolledBack(Cause::DiskFull),
                None,
            ),
            (
                Finished::RolledBack {
                    cause: WireCause::Blocked,
                },
                UiOutcome::InstallRolledBack(Cause::Blocked),
                None,
            ),
            (
                Finished::RolledBack {
                    cause: WireCause::Other,
                },
                UiOutcome::InstallRolledBack(Cause::Other),
                None,
            ),
            (
                Finished::Incomplete {
                    left: vec![ListItem::Path("x".into())],
                },
                UiOutcome::InstallIncomplete(vec![ListItem::Path("x".into())]),
                None,
            ),
            (
                Finished::AlreadyInstalled,
                UiOutcome::AlreadyInstalled,
                None,
            ),
            (Finished::Cancelled, UiOutcome::Cancelled, None),
            (
                Finished::InUse {
                    apps: vec![busy_app("Foo")],
                },
                UiOutcome::InstallInUse(vec![busy_app("Foo")]),
                None,
            ),
        ];
        for (finished, outcome, exe) in cases {
            assert_eq!(ui_outcome(finished.clone()), (outcome, exe), "{finished:?}");
        }
        for c in [Cause::DiskFull, Cause::Blocked, Cause::Other] {
            assert_eq!(ui_cause(wire_cause(c)), c);
        }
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
            desktop_shortcut: None,
            files: 1,
            bytes: 1,
            previous_cleanup: None,
            kept_beside: vec![],
            left_behind: vec![],
            warnings: vec![],
        };
        let (o, exe) = outcome_of(Ok(report), Path::new(r"C:\t\Foo"));
        assert_eq!(
            o,
            UiOutcome::Installed {
                kept: vec![],
                left_behind: false,
                desktop_shortcut: false
            }
        );
        assert_eq!(exe, Some(PathBuf::from(r"C:\t\Foo\a.exe")));
    }

    #[test]
    fn 成功回報保留的檔案和暫存檔() {
        let report = InstallReport {
            install_dir: PathBuf::from(r"C:\t\Foo"),
            main_exe: PathBuf::from(r"C:\t\Foo\a.exe"),
            shortcut: PathBuf::from(r"C:\t\s.lnk"),
            desktop_shortcut: None,
            files: 1,
            bytes: 1,
            previous_cleanup: None,
            kept_beside: vec![PathBuf::from(r"C:\t\Foo\sub\a (1.0).txt")],
            left_behind: vec![PathBuf::from(r"C:\t\Foo\backup\x")],
            warnings: vec![],
        };
        let (o, exe) = outcome_of(Ok(report), Path::new(r"C:\t\Foo"));
        assert_eq!(
            o,
            UiOutcome::Installed {
                kept: vec![ListItem::Path(r"sub\a (1.0).txt".into())],
                left_behind: true,
                desktop_shortcut: false
            }
        );
        assert_eq!(exe, Some(PathBuf::from(r"C:\t\Foo\a.exe")));
    }

    #[test]
    fn 種類對應_第一次安裝() {
        assert_eq!(
            ui_kind(&CheckKind::Fresh, None, "0.2.0"),
            (InstallKind::Fresh, false)
        );
    }

    #[test]
    fn 種類對應_升級() {
        assert_eq!(
            ui_kind(
                &CheckKind::Upgrade { from: "1.0".into() },
                Some(VersionOrder::Newer),
                "0.2.0"
            ),
            (InstallKind::Upgrade { from: "1.0".into() }, false)
        );
    }

    #[test]
    fn 種類對應_比不出新舊() {
        assert_eq!(
            ui_kind(
                &CheckKind::Upgrade { from: "1.0".into() },
                Some(VersionOrder::Unknown),
                "1.0"
            ),
            (InstallKind::Unordered { from: "1.0".into() }, false)
        );
    }

    #[test]
    fn 種類對應_重新安裝() {
        assert_eq!(
            ui_kind(&CheckKind::Reinstall, None, "0.2.0"),
            (
                InstallKind::Reinstall {
                    from: "0.2.0".into()
                },
                false
            )
        );
    }

    #[test]
    fn 種類對應_降版() {
        assert_eq!(
            ui_kind(
                &CheckKind::Downgrade { from: "1.1".into() },
                Some(VersionOrder::Older),
                "1.1"
            ),
            (InstallKind::Downgrade { from: "1.1".into() }, false)
        );
    }

    #[test]
    fn 種類對應_認不得的擋下來() {
        assert_eq!(
            ui_kind(&CheckKind::Unrecognized, None, "0.2.0"),
            (InstallKind::Fresh, true)
        );
    }

    #[test]
    fn 撞名資訊取資料夾名稱() {
        let c = Conflict {
            existing: PathBuf::from(r"C:\t\Programs\Haze"),
            proposed: Some(PathBuf::from(r"C:\t\Programs\Haze 2")),
        };
        let p = conflict_prompt(&c);
        assert_eq!(p.existing, "Haze");
        assert_eq!(p.proposed.as_deref(), Some("Haze 2"));
        assert_eq!(p.proposed_path.as_deref(), Some(r"C:\t\Programs\Haze 2"));
    }

    #[test]
    fn 撞名資訊_沒有名稱可用() {
        let c = Conflict {
            existing: PathBuf::from(r"C:\t\Programs\Haze"),
            proposed: None,
        };
        let p = conflict_prompt(&c);
        assert_eq!(p.existing, "Haze");
        assert_eq!(p.proposed, None);
        assert_eq!(p.proposed_path, None);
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
    fn 程式開著對到正在執行頁() {
        let dir = Path::new(r"C:\t\Foo");
        assert_eq!(
            outcome_of(
                Err(InstallError::InUse {
                    apps: vec![busy_app("Foo")]
                }),
                dir
            )
            .0,
            UiOutcome::InstallInUse(vec![busy_app("Foo")])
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
    fn 沒拆掉的桌面捷徑列在清單裡() {
        let dir = PathBuf::from(r"C:\t\Foo");
        let failed = || Outcome::Failed(io::Error::other("busy"));
        let target = dir.join("a.exe");
        let report = Report {
            items: vec![
                item(
                    Op::CreateDesktopShortcut {
                        name: "a.lnk".into(),
                        target: target.clone(),
                    },
                    failed(),
                ),
                item(
                    Op::RemoveDesktopShortcut {
                        name: "b.lnk".into(),
                        target,
                    },
                    failed(),
                ),
            ],
        };
        assert_eq!(left_over(&report, &dir), [ListItem::DesktopShortcut]);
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
                ListItem::Path(r"data\a.bin".into()),
                ListItem::InstallDir,
                ListItem::StartMenuShortcut,
                ListItem::Registry,
                ListItem::Path(r"D:\elsewhere\x".into()),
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

    // ---------- 021：解除安裝的結果對到畫面 ----------

    fn uninstalled(kept_files: Vec<PathBuf>, kept_dirs: Vec<PathBuf>) -> UninstallReport {
        UninstallReport {
            report: Report::default(),
            kept_files,
            kept_dirs,
            leftovers: None,
        }
    }

    #[test]
    fn 解除安裝成功_列出留下的檔案和有新東西的資料夾() {
        let dir = PathBuf::from(r"C:\t\Foo");
        let o = |r| uninstall_outcome(&Ok(r), &dir);
        assert_eq!(
            o(uninstalled(vec![], vec![])),
            UiOutcome::Uninstalled {
                kept: vec![],
                more: 0,
                can_recycle: false
            }
        );
        // 留下的檔案寫相對路徑；因為留下檔案才在的資料夾不重複列
        assert_eq!(
            o(uninstalled(
                vec![dir.join("conf").join("a.ini")],
                vec![dir.join("conf"), dir.clone()],
            )),
            UiOutcome::Uninstalled {
                kept: vec![ListItem::Path(r"conf\a.ini".into())],
                more: 0,
                can_recycle: false
            }
        );
        // 只有資料夾（裡面是程式後來自己寫的檔案）：列資料夾，安裝資料夾本身用白話
        assert_eq!(
            o(uninstalled(vec![], vec![dir.join("cache"), dir.clone()])),
            UiOutcome::Uninstalled {
                kept: vec![ListItem::Path("cache".into()), ListItem::InstallDir],
                more: 0,
                can_recycle: false
            }
        );
    }

    #[test]
    fn 解除安裝失敗_照有沒有動手選頁面() {
        let dir = PathBuf::from(r"C:\t\Foo");
        let o = |e| uninstall_outcome(&Err(e), &dir);
        let busy = Report {
            items: vec![item(
                Op::CreateFile {
                    path: dir.join("Foo.exe"),
                    size: 1,
                    crc32: 0,
                },
                Outcome::Failed(io::Error::other("busy")),
            )],
        };
        assert_eq!(
            o(UninstallError::Incomplete(UninstallReport {
                report: busy,
                kept_files: vec![],
                kept_dirs: vec![],
                leftovers: None,
            })),
            UiOutcome::UninstallIncomplete(vec![ListItem::Path("Foo.exe".into())])
        );
        assert_eq!(
            o(UninstallError::Cleanup("刪不掉".into())),
            UiOutcome::UninstallFailed { removed: true }
        );
        assert_eq!(
            o(UninstallError::InUse(vec![busy_app("Foo")])),
            UiOutcome::UninstallInUse(vec![busy_app("Foo")])
        );
        for e in [
            UninstallError::NoJournal(dir.join("j")),
            UninstallError::Mismatch("x".into()),
        ] {
            assert_eq!(o(e), UiOutcome::UninstallFailed { removed: false });
        }
    }

    // ---------- 100：安裝流程的兩種範圍 ----------

    use stub::env::testing::{TestEnv, fake_exe, manifest_for, write_installer};

    fn os(a: &[&str]) -> Vec<OsString> {
        a.iter().map(OsString::from).collect()
    }

    fn lossy(a: &[OsString]) -> String {
        a.iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("\u{0}")
    }

    #[test]
    fn 命令列_一般的參數原樣放入() {
        let line = join_args(&os(&["--worker", r"C:\t\Foo"]));
        assert_eq!(line, OsString::from(r"--worker C:\t\Foo"));
    }

    #[test]
    fn 命令列_空白和引號() {
        let line = join_args(&os(&["a b", "a\"b", ""]));
        assert_eq!(line, OsString::from(r#""a b" "a\"b" """#));
    }

    #[test]
    fn 命令列_結尾的反斜線加倍() {
        let line = join_args(&os(&[r"C:\a b\"]));
        assert_eq!(line, OsString::from(r#""C:\a b\\""#));
    }

    #[test]
    fn 命令列_和_commandlinetoargvw_讀回一致() {
        use windows::Win32::Foundation::{HLOCAL, LocalFree};
        use windows::Win32::UI::Shell::CommandLineToArgvW;

        let args = os(&[
            r"--worker",
            r"C:\t\Foo",
            "a b",
            "a\"b",
            "",
            r"C:\a b\",
            r"C:\x\\y z\\",
            r"C:\測試 資料夾\中文",
            r#"反斜線接引號\"這樣"#,
        ]);
        let mut cmd: Vec<u16> = "x ".encode_utf16().collect();
        cmd.extend(join_args(&args).encode_wide());
        cmd.push(0);
        let mut n = 0;
        // SAFETY: cmd 以 0 結尾；回傳的陣列用 LocalFree 釋放。
        let got: Vec<OsString> = unsafe {
            let argv = CommandLineToArgvW(PCWSTR(cmd.as_ptr()), &mut n);
            assert!(!argv.is_null());
            let out = (0..n as usize)
                .map(|i| OsString::from_wide((*argv.add(i)).as_wide()))
                .collect();
            let _ = LocalFree(Some(HLOCAL(argv as *mut _)));
            out
        };
        assert_eq!(got[0], OsString::from("x"));
        assert_eq!(lossy(&got[1..]), lossy(&args));
        assert_eq!(got.len(), args.len() + 1);
    }

    fn strings(a: &[OsString]) -> Vec<String> {
        a.iter().map(|s| s.to_str().unwrap().to_string()).collect()
    }

    #[test]
    fn 寫檔程式參數_正式環境() {
        let dir = PathBuf::from(r"C:\Program Files\Foo");
        let args = worker_args(PIPE, 1234, &dir, None);
        assert_eq!(args.len(), 5);
        assert_eq!(args[0], OsString::from("--worker"));
        let Ok(Launch::Worker(a)) = launch(&strings(&args)) else {
            panic!("應該是 Worker");
        };
        let b = parse_worker(&strings(&args[1..])).unwrap();
        assert_eq!(a, b);
        assert_eq!(b.pipe, PIPE);
        assert_eq!(b.ui_pid, 1234);
        assert_eq!(
            b.job,
            WorkerJob::Install {
                install_to: dir.clone()
            }
        );
        assert_eq!(b.test, None);
        assert_eq!(b.log, None);
    }

    #[test]
    fn 寫檔程式參數_測試環境() {
        let root = PathBuf::from(r"C:\t");
        let reg = r"Software\DewTest\abc".to_string();
        let log = PathBuf::from(r"C:\t\log.worker.txt");
        let dir = PathBuf::from(r"C:\t\Machine\Programs\Foo");
        let test = (root.clone(), reg.clone(), Some(log.clone()));
        let args = worker_args(PIPE, 77, &dir, Some(&test));
        let a = parse_worker(&strings(&args[1..])).unwrap();
        assert_eq!(a.test, Some((root.clone(), reg.clone())));
        assert_eq!(a.log, Some(log));
        assert_eq!(
            a.job,
            WorkerJob::Install {
                install_to: dir.clone()
            }
        );
        // 沒有記錄檔時不接 --log。
        let test = (root, reg, None);
        let args = worker_args(PIPE, 77, &dir, Some(&test));
        assert_eq!(args.len(), 8);
        assert_eq!(parse_worker(&strings(&args[1..])).unwrap().log, None);
    }

    /// 在 `t.root` 底下寫一個測試安裝檔。
    fn scoped_installer(
        t: &TestEnv,
        default: InstallScope,
        locked: bool,
        version: &str,
    ) -> PathBuf {
        let exe = t.root.join("setup.exe");
        let files: [(&str, &[u8]); 1] = [("app.exe", b"MZ-fake-main")];
        let mut m = manifest_for(&files);
        m.scope_default = default;
        m.scope_locked = locked;
        m.app_version = version.into();
        write_installer(
            &exe,
            &fake_exe(),
            &m,
            &[b"MZ-fake-main"],
            payload::Codec::Xz,
        );
        exe
    }

    fn scopes_of(t: &TestEnv, exe: &Path) -> ScopeCheck {
        install::check_scopes(&t.env, &t.env_all_users, exe).unwrap()
    }

    /// 以指定的環境用預設位置安裝一次。
    fn install_default(env: &Env, exe: &Path) {
        std::fs::create_dir_all(&env.start_menu_dir).unwrap();
        std::fs::create_dir_all(&env.programs_dir).unwrap();
        let dir = install::check(env, exe).unwrap().install_dir;
        install::install_watched(env, exe, &dir, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    }

    #[test]
    fn 畫面_可以切換時預設目前使用者() {
        let t = TestEnv::new();
        let exe = scoped_installer(&t, InstallScope::User, false, "1.2.3");
        let sc = scopes_of(&t, &exe);
        let s = screen_for(&sc, Lang::ZhTw);
        let opt = s.scope.unwrap();
        assert!(!opt.machine && opt.enabled);
        assert_eq!(s.install_path, sc.user.install_dir.display().to_string());
        let other = opt.other.unwrap();
        assert_eq!(
            other.install_path,
            sc.machine.install_dir.display().to_string()
        );
        assert_eq!(s.blocked, None);
    }

    #[test]
    fn 畫面_預設整台電腦時一開始勾選() {
        let t = TestEnv::new();
        let exe = scoped_installer(&t, InstallScope::Machine, false, "1.2.3");
        let sc = scopes_of(&t, &exe);
        let s = screen_for(&sc, Lang::ZhTw);
        let opt = s.scope.unwrap();
        assert!(opt.machine && opt.enabled);
        assert_eq!(s.install_path, sc.machine.install_dir.display().to_string());
        assert_eq!(
            opt.other.unwrap().install_path,
            sc.user.install_dir.display().to_string()
        );
        assert_eq!(s.blocked, None);
    }

    #[test]
    fn 畫面_鎖定時灰色() {
        let t = TestEnv::new();
        let exe = scoped_installer(&t, InstallScope::Machine, true, "1.2.3");
        let s = screen_for(&scopes_of(&t, &exe), Lang::ZhTw);
        let opt = s.scope.unwrap();
        assert!(opt.machine && !opt.enabled);
        assert_eq!(opt.other, None);
    }

    #[test]
    fn 畫面_上次裝在整台電腦時沿用() {
        let t = TestEnv::new();
        let old = scoped_installer(&t, InstallScope::User, false, "1.0.0");
        install_default(&t.env_all_users, &old);
        let exe = scoped_installer(&t, InstallScope::User, false, "1.2.3");
        let sc = scopes_of(&t, &exe);
        let s = screen_for(&sc, Lang::ZhTw);
        let opt = s.scope.unwrap();
        assert!(opt.machine && !opt.enabled);
        assert!(matches!(s.kind, InstallKind::Upgrade { .. }));
        assert_eq!(s.install_path, sc.machine.install_dir.display().to_string());
    }

    #[test]
    fn 畫面_三種不安裝() {
        // 已裝給目前使用者，此版本鎖定整台電腦。
        let t = TestEnv::new();
        let old = scoped_installer(&t, InstallScope::User, false, "1.0.0");
        install_default(&t.env, &old);
        let exe = scoped_installer(&t, InstallScope::Machine, true, "1.2.3");
        let s = screen_for(&scopes_of(&t, &exe), Lang::ZhTw);
        assert_eq!(s.blocked, Some(Blocked::LockedToMachine));
        assert_eq!(s.scope, None);

        // 已裝給整台電腦，此版本鎖定目前使用者。
        let t = TestEnv::new();
        let old = scoped_installer(&t, InstallScope::User, false, "1.0.0");
        install_default(&t.env_all_users, &old);
        let exe = scoped_installer(&t, InstallScope::User, true, "1.2.3");
        let s = screen_for(&scopes_of(&t, &exe), Lang::ZhTw);
        assert_eq!(s.blocked, Some(Blocked::LockedToUser));
        assert_eq!(s.scope, None);

        // 兩種範圍都裝過。
        let t = TestEnv::new();
        let old = scoped_installer(&t, InstallScope::User, false, "1.0.0");
        install_default(&t.env, &old);
        install_default(&t.env_all_users, &old);
        let exe = scoped_installer(&t, InstallScope::User, false, "1.2.3");
        let s = screen_for(&scopes_of(&t, &exe), Lang::ZhTw);
        assert_eq!(s.blocked, Some(Blocked::InstalledInBoth));
        assert_eq!(s.scope, None);
    }

    #[test]
    fn 畫面_背景比例和箭頭從清單填入() {
        let t = TestEnv::new();
        let exe = t.root.join("setup-appearance.exe");
        let files: [(&str, &[u8]); 1] = [("app.exe", b"MZ-fake-main")];
        let png = |width: u32, height: u32| {
            let mut v = payload::PNG_SIGNATURE.to_vec();
            v.extend_from_slice(&13u32.to_be_bytes());
            v.extend_from_slice(b"IHDR");
            v.extend_from_slice(&width.to_be_bytes());
            v.extend_from_slice(&height.to_be_bytes());
            v.extend_from_slice(&[8, 6, 0, 0, 0]);
            v
        };
        let screen_for = |m: &payload::Manifest| {
            write_installer(&exe, &fake_exe(), m, &[b"MZ-fake-main"], payload::Codec::Xz);
            let check = install::check(&t.env, &exe).unwrap();
            screen_from_check(&check, Lang::ZhTw)
        };

        let m = manifest_for(&files);
        let s = screen_for(&m);
        assert_eq!(s.aspect, Aspect::Standard);
        assert!(s.background.is_none());
        assert!(matches!(s.arrow, Arrow::Builtin));

        let background = png(800, 500);
        let dark = png(400, 300);
        let arrow = png(64, 64);
        let mut m = manifest_for(&files);
        m.aspect = Aspect::Portrait;
        m.background = Some(background.clone());
        m.background_dark = Some(dark.clone());
        m.arrow_png = Some(arrow.clone());
        let s = screen_for(&m);
        assert_eq!(s.aspect, Aspect::Portrait);
        let bg = s.background.unwrap();
        assert_eq!(bg.image, background);
        assert_eq!(bg.dark, Some(dark));
        match s.arrow {
            Arrow::Image(data) => assert_eq!(data, arrow),
            other => panic!("應該是自訂箭頭：{other:?}"),
        }

        let mut m = manifest_for(&files);
        m.background = Some(background);
        m.arrow_hidden = true;
        let s = screen_for(&m);
        assert_eq!(s.aspect, Aspect::Standard);
        assert!(s.background.is_some());
        assert!(matches!(s.arrow, Arrow::Hidden));
    }

    fn never_launch(_: &Path, _: &[OsString], _: Option<HWND>) -> io::Result<WorkerProcess> {
        panic!("測試不能啟動寫檔程式");
    }

    #[test]
    fn 寫檔工作_切換範圍換位置() {
        let t = TestEnv::new();
        let slot = |env: &Env, dir: &str, proposed: &str| ScopeSlot {
            env: env.clone(),
            install_dir: PathBuf::from(dir),
            proposed: Some(PathBuf::from(proposed)),
            conflicted: true,
            chosen: None,
            suggested: None,
        };
        let mut w = InstallWorker {
            folder_name: "Foo".into(),
            user: slot(&t.env, r"C:\t\u\Foo", r"C:\t\u\Foo 2"),
            machine: slot(&t.env_all_users, r"C:\t\m\Foo", r"C:\t\m\Foo 2"),
            is_machine: false,
            exe: PathBuf::from(r"C:\t\setup.exe"),
            test: None,
            launcher: never_launch,
            cancel: Arc::new(AtomicBool::new(false)),
            main_exe: Arc::new(Mutex::new(None)),
            log: Arc::new(Mutex::new(Vec::new())),
            desktop: Arc::new(Mutex::new(None)),
            desktop_threads: Arc::new(Mutex::new(Vec::new())),
        };
        w.set_scope(true);
        w.use_proposed();
        w.set_scope(false);
        assert_eq!(w.user.install_dir, PathBuf::from(r"C:\t\u\Foo"));
        assert_eq!(w.machine.install_dir, PathBuf::from(r"C:\t\m\Foo 2"));
        assert_eq!(w.slot().install_dir, PathBuf::from(r"C:\t\u\Foo"));
    }

    #[test]
    fn 提升_按否是_elevationdenied() {
        let mut progress = 0;
        let mut foreground = 0;
        let r = drive_install(
            &mut |_| Err(io::Error::from_raw_os_error(1223)),
            &mut |_| progress += 1,
            &mut || foreground += 1,
            &AtomicBool::new(false),
        );
        assert_eq!((r.0, r.1), (UiOutcome::ElevationDenied, None));
        assert!(r.2.is_none());
        assert_eq!((progress, foreground), (0, 0));
    }

    #[test]
    fn 提升_其他啟動錯誤() {
        let r = drive_install(
            &mut |_| Err(io::Error::from_raw_os_error(2)),
            &mut |_| {},
            &mut || {},
            &AtomicBool::new(false),
        );
        assert_eq!((r.0, r.1), (UiOutcome::InstallNotStarted, None));
        assert!(r.2.is_none());
    }

    #[test]
    fn 驅動結果_對應畫面() {
        let e = || io::Error::other("x");
        assert_eq!(
            drive_outcome(Err(DriveError::Pipe(e()))),
            (UiOutcome::InstallNotStarted, None)
        );
        assert_eq!(
            drive_outcome(Err(DriveError::NotConnected(e()))),
            (UiOutcome::InstallNotStarted, None)
        );
        assert_eq!(
            drive_outcome(Err(DriveError::Lost(e()))),
            (UiOutcome::InstallInterrupted, None)
        );
        let (o, exe) = drive_outcome(Ok(Finished::Installed {
            kept: vec![],
            left_behind: false,
            main_exe: PathBuf::from(r"C:\t\Foo\a.exe"),
            desktop_shortcut: false,
        }));
        assert_eq!(
            o,
            UiOutcome::Installed {
                kept: vec![],
                left_behind: false,
                desktop_shortcut: false
            }
        );
        assert_eq!(exe, Some(PathBuf::from(r"C:\t\Foo\a.exe")));
    }

    // ---------- 106：整台電腦範圍的解除安裝 ----------

    #[test]
    fn 解除安裝的環境_依日誌位置選擇() {
        let root = Path::new(r"C:\t");
        let user = Env::for_test(root, r"Software\DewTest\abc");
        let machine = Env::for_test_all_users(root, r"Software\DewTest\abc");
        let scope = |journal: PathBuf| uninstall_env(&user, &machine, &journal).scope;
        let name = journal::FILE_NAME;
        let m = &machine.data_dir;
        assert_eq!(scope(m.join("abc123").join(name)), Scope::AllUsers);
        assert_eq!(
            scope(user.data_dir.join("abc123").join(name)),
            Scope::CurrentUser
        );
        let upper = PathBuf::from(m.to_string_lossy().to_uppercase());
        assert_eq!(scope(upper.join("abc123").join(name)), Scope::AllUsers);
        assert_eq!(
            scope(m.join("abc123").join("sub").join(name)),
            Scope::CurrentUser
        );
        assert_eq!(scope(m.join(name)), Scope::CurrentUser);
        assert_eq!(
            scope(PathBuf::from(r"D:\other\abc123").join(name)),
            Scope::CurrentUser
        );
    }

    #[test]
    fn 解除安裝的寫檔程式參數讀得回來() {
        let parsed = |test: Option<&WorkerTest>| {
            let args = strings(&uninstall_worker_args(PIPE, 42, test));
            assert_eq!(args[0], "--worker");
            parse_worker(&args[1..]).unwrap()
        };
        let a = parsed(None);
        assert_eq!(a.job, WorkerJob::Uninstall);
        assert_eq!((a.pipe.as_str(), a.ui_pid), (PIPE, 42));
        assert_eq!((a.test, a.log), (None, None));

        let test: WorkerTest = (
            PathBuf::from(r"C:\t"),
            r"Software\DewTest\abc".to_string(),
            Some(PathBuf::from(r"C:\t\log.worker.txt")),
        );
        let a = parsed(Some(&test));
        assert_eq!(a.job, WorkerJob::Uninstall);
        assert_eq!(
            a.test,
            Some((PathBuf::from(r"C:\t"), r"Software\DewTest\abc".to_string()))
        );
        assert_eq!(a.log, Some(PathBuf::from(r"C:\t\log.worker.txt")));
    }

    #[test]
    fn 解除安裝的驅動結果_對應畫面() {
        let list = vec![ListItem::Path("a".to_string())];
        let apps = vec![busy_app("a")];
        let e = || io::Error::other("x");
        for (result, outcome) in [
            (
                Ok(Finished::Uninstalled {
                    kept: list.clone(),
                    more: 0,
                    can_recycle: false,
                }),
                UiOutcome::Uninstalled {
                    kept: list.clone(),
                    more: 0,
                    can_recycle: false,
                },
            ),
            (
                Ok(Finished::UninstallIncomplete { left: list.clone() }),
                UiOutcome::UninstallIncomplete(list.clone()),
            ),
            (
                Ok(Finished::UninstallInUse { apps: apps.clone() }),
                UiOutcome::UninstallInUse(apps.clone()),
            ),
            (
                Ok(Finished::UninstallFailed { removed: true }),
                UiOutcome::UninstallFailed { removed: true },
            ),
            (Ok(Finished::Cancelled), UiOutcome::UninstallInterrupted),
            (
                Err(DriveError::Launch(io::Error::from_raw_os_error(1223))),
                UiOutcome::ElevationDenied,
            ),
            (
                Err(DriveError::Launch(io::Error::from_raw_os_error(2))),
                UiOutcome::UninstallFailed { removed: false },
            ),
            (
                Err(DriveError::Pipe(e())),
                UiOutcome::UninstallFailed { removed: false },
            ),
            (
                Err(DriveError::NotConnected(e())),
                UiOutcome::UninstallFailed { removed: false },
            ),
            (Err(DriveError::Lost(e())), UiOutcome::UninstallInterrupted),
        ] {
            assert_eq!(drive_uninstall_outcome(result), outcome);
        }
    }

    #[test]
    fn 解除安裝畫面_只有整台電腦填範圍() {
        let t = TestEnv::new();
        let exe = scoped_installer(&t, InstallScope::User, false, "1.2.3");
        let app_id = manifest_for(&[("app.exe", b"MZ-fake-main")]).app_id;
        for env in [&t.env, &t.env_all_users] {
            install_default(env, &exe);
            let journal = roots::uninstall_dir(env, &app_id).join(journal::FILE_NAME);
            let expected = (env.scope == Scope::AllUsers).then_some(ScopeOption {
                machine: true,
                enabled: false,
                other: None,
            });
            for elevated in [false, true] {
                let s = uninstall_screen(env, &journal, elevated, Lang::En).unwrap();
                assert_eq!(s.scope, expected, "{:?}", env.scope);
                assert_eq!(s.elevated, elevated, "{:?}", env.scope);
                assert_eq!(s.lang, Lang::En);
            }
        }
    }

    #[test]
    fn 只有整台電腦範圍的畫面直接從原檔開啟() {
        let root = Path::new(r"C:\t");
        let user = Env::for_test(root, r"Software\DewTest\abc");
        let machine = Env::for_test_all_users(root, r"Software\DewTest\abc");
        assert!(opens_in_place(&machine, true));
        assert!(!opens_in_place(&machine, false));
        assert!(!opens_in_place(&user, true));
        assert!(!opens_in_place(&user, false));
    }

    #[test]
    fn 解除安裝工作_整台電腦啟動解除安裝資料夾裡的程式() {
        let t = TestEnv::new();
        let dir = t.env_all_users.data_dir.join("abc123");
        let journal = dir.join(journal::FILE_NAME);
        let worker = |env: &Env| {
            uninstall_worker(
                env,
                &journal,
                Path::new(r"C:\t\Foo"),
                None,
                Arc::new(Mutex::new(Vec::new())),
            )
        };
        let machine = worker(&t.env_all_users).machine.expect("整台電腦範圍");
        assert_eq!(machine.exe, dir.join("uninstall.exe"));
        assert_eq!(machine.test, None);
        assert!(worker(&t.env).machine.is_none());
    }

    // ---------- 185：移到資源回收筒 ----------

    thread_local! {
        /// 測試用的資源回收筒把檔案移到這裡。
        static TEST_BIN_DIR: std::cell::RefCell<PathBuf> = Default::default();
    }

    /// 測試用的資源回收筒：把檔案改名到測試暫存資料夾裡。不使用真正的資源回收筒。
    struct MoveBin {
        dir: PathBuf,
        count: std::cell::Cell<usize>,
    }

    impl Bin for MoveBin {
        fn capacity(&self, _path: &Path) -> Capacity {
            Capacity::Limit(1 << 30)
        }

        fn recycle(&self, path: &Path) -> Result<Recycled, BinError> {
            let at = self.dir.join(self.count.get().to_string());
            self.count.set(self.count.get() + 1);
            std::fs::rename(path, &at).map_err(BinError::Other)?;
            Ok(Recycled::At(at))
        }
    }

    fn move_bin() -> io::Result<Box<dyn Bin>> {
        Ok(Box::new(MoveBin {
            dir: TEST_BIN_DIR.with_borrow(Clone::clone),
            count: Default::default(),
        }))
    }

    fn broken_bin() -> io::Result<Box<dyn Bin>> {
        Err(io::Error::other("測試：建立失敗"))
    }

    /// 安裝到目前使用者範圍，傳回日誌和安裝資料夾。`modify` 為 `true` 時修改主程式，讓解除
    /// 安裝保留它。
    fn installed_for_recycle(t: &stub::env::testing::TestEnv, modify: bool) -> (PathBuf, PathBuf) {
        let exe = scoped_installer(t, InstallScope::User, false, "1.2.3");
        install_default(&t.env, &exe);
        let app_id = manifest_for(&[("app.exe", b"MZ-fake-main")]).app_id;
        let journal = roots::uninstall_dir(&t.env, &app_id).join(journal::FILE_NAME);
        let dir = install::check(&t.env, &exe).unwrap().install_dir;
        if modify {
            std::fs::write(dir.join("app.exe"), "使用者改過的內容").unwrap();
        }
        let bin = t.root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        TEST_BIN_DIR.set(bin);
        (journal, dir)
    }

    /// 執行目前使用者範圍的解除安裝，傳回畫面的結果，以及傳給畫面時可以使用的資料。
    fn uninstall_locally(
        t: &stub::env::testing::TestEnv,
        journal: &Path,
        dir: &Path,
    ) -> (UiOutcome, Option<RecycleControl>) {
        let recycle = Mutex::new(None);
        let mut seen = None;
        run_uninstall_local(
            &t.env,
            journal,
            dir,
            &Mutex::new(Vec::new()),
            &recycle,
            |outcome| seen = Some((outcome, recycle.lock().unwrap().take())),
        );
        seen.expect("要回報結果")
    }

    #[test]
    fn 目前使用者範圍_解除安裝之後可以移到資源回收筒() {
        let t = stub::env::testing::TestEnv::new();
        let (journal, dir) = installed_for_recycle(&t, true);
        let (outcome, control) = uninstall_locally(&t, &journal, &dir);
        assert_eq!(
            outcome,
            UiOutcome::Uninstalled {
                kept: vec![ListItem::Path("app.exe".into())],
                more: 0,
                can_recycle: true
            }
        );
        assert!(dir.join("app.exe").is_file(), "按下按鈕之前不移動");

        let mut lines = Vec::new();
        let result = run_recycle(control, &dir, move_bin, &mut |l| lines.push(l.to_string()));
        assert_eq!(
            result,
            Some(ui::Recycled {
                moved: 1,
                files: vec![],
                dirs: vec![],
                more: 0
            }),
            "{lines:?}"
        );
        assert!(!dir.join("app.exe").exists(), "{lines:?}");
        assert_eq!(
            std::fs::read_to_string(t.root.join("bin").join("0")).unwrap(),
            "使用者改過的內容"
        );
        // 資料已經用掉，之後沒有可以使用的。
        assert_eq!(run_recycle(None, &dir, move_bin, &mut |_| {}), None);
    }

    #[test]
    fn 資源回收筒建立失敗時不移動任何檔案() {
        let t = stub::env::testing::TestEnv::new();
        let (journal, dir) = installed_for_recycle(&t, true);
        let (_, control) = uninstall_locally(&t, &journal, &dir);
        let result = run_recycle(control, &dir, broken_bin, &mut |_| {});
        assert_eq!(
            result,
            Some(ui::Recycled {
                moved: 0,
                files: vec![ListItem::Path("app.exe".into())],
                dirs: vec![],
                more: 0
            })
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("app.exe")).unwrap(),
            "使用者改過的內容"
        );
    }

    #[test]
    fn 沒有保留檔案時不能移到資源回收筒() {
        let t = stub::env::testing::TestEnv::new();
        let (journal, dir) = installed_for_recycle(&t, false);
        let (outcome, control) = uninstall_locally(&t, &journal, &dir);
        assert_eq!(
            outcome,
            UiOutcome::Uninstalled {
                kept: vec![],
                more: 0,
                can_recycle: false
            }
        );
        assert!(control.is_none());
    }

    /// 同一個行程裡的管道。依序傳回安裝畫面端和寫檔程式端。
    fn pipe_pair() -> (elevated::Conn, elevated::Conn) {
        let server = elevated::PipeServer::create().unwrap();
        let name = server.name().to_string();
        let worker = elevated::connect(&name, std::process::id()).unwrap();
        let ui = server
            .accept(
                std::process::id(),
                std::time::Duration::from_secs(5),
                &|| false,
            )
            .unwrap();
        (ui, worker)
    }

    /// 比 `move_bin` 晚建立，讓安裝畫面有時間在移動之前關閉管道。
    fn slow_bin() -> io::Result<Box<dyn Bin>> {
        thread::sleep(std::time::Duration::from_millis(500));
        move_bin()
    }

    /// 解除安裝之後保留了修改過的主程式。`ui` 在另一條執行緒扮演安裝畫面，這條執行緒執行
    /// `serve_recycle`。傳回主程式是否仍在原本的位置、`ui` 的結果和寫檔程式的記錄。
    ///
    /// 安裝畫面端的管道在丟棄時，會等對方讀完已經送出的訊息。所以只有安裝畫面沒有送出任何
    /// 訊息時，才可以用 `close_first` 在執行 `serve_recycle` 之前等它結束。
    fn serve_with<T: Send + 'static>(
        ui: impl FnOnce(elevated::Conn) -> T + Send + 'static,
        close_first: bool,
        make: MakeBin,
    ) -> (bool, T, Vec<String>) {
        let t = stub::env::testing::TestEnv::new();
        let (journal, dir) = installed_for_recycle(&t, true);
        let Some(RecycleControl::Local { leftovers }) = uninstall_locally(&t, &journal, &dir).1
        else {
            panic!("應該有可以移動的檔案");
        };
        let (ui_conn, mut conn) = pipe_pair();
        let sender = conn.sender().unwrap();
        let mut running = Some(thread::spawn(move || ui(ui_conn)));
        let early = close_first.then(|| running.take().unwrap().join().unwrap());
        let mut lines = Vec::new();
        serve_recycle(&mut conn, &sender, *leftovers, &dir, make, &mut |l| {
            lines.push(l.to_string())
        });
        let kept = dir.join("app.exe");
        let stays = kept.is_file();
        let at = if stays {
            kept
        } else {
            t.root.join("bin").join("0")
        };
        assert_eq!(std::fs::read_to_string(at).unwrap(), "使用者改過的內容");
        let result = early.unwrap_or_else(|| running.take().unwrap().join().unwrap());
        (stays, result, lines)
    }

    #[test]
    fn 管道關閉時寫檔程式不移動檔案() {
        let (stays, (), _) = serve_with(drop, true, move_bin);
        assert!(stays);
    }

    #[test]
    fn 只收到其他訊息之後管道關閉時不移動檔案() {
        let (stays, (), _) = serve_with(
            |ui| {
                ui.send(&ToWorker::Cancel).unwrap();
                ui.send(&ToWorker::DesktopShortcut { present: false })
                    .unwrap();
            },
            false,
            move_bin,
        );
        assert!(stays);
    }

    #[test]
    fn 收到要求時移動檔案並回覆() {
        let (stays, reply, _) = serve_with(
            |mut ui| {
                ui.send(&ToWorker::RecycleKept).unwrap();
                ui.recv::<ToUi>().unwrap()
            },
            false,
            move_bin,
        );
        assert!(!stays);
        assert_eq!(
            reply,
            vec![ToUi::Recycled {
                moved: 1,
                files: vec![],
                dirs: vec![],
                more: 0
            }]
        );
    }

    #[test]
    fn 收到要求之後管道關閉時照樣做完() {
        let (stays, (), lines) = serve_with(
            |ui| ui.send(&ToWorker::RecycleKept).unwrap(),
            false,
            slow_bin,
        );
        assert!(!stays);
        assert!(
            lines.iter().any(|l| l.starts_with("送不出")),
            "回覆之前管道應該已經關閉：{lines:?}"
        );
    }

    // ---------- 138：結束正在使用檔案的程式 ----------

    /// 有這個環境變數時，這支測試程式是測試 App。值是 App 準備好之後建立的檔案。
    const APP_READY: &str = "DEW_138_APP_READY";

    /// 平常執行測試時立刻返回。只有測試開啟的複本設有 [`APP_READY`]。
    #[test]
    fn 擔任測試用的應用程式() {
        let Some(ready) = std::env::var_os(APP_READY) else {
            return;
        };
        std::fs::write(ready, b"").unwrap();
        // 測試程式異常結束時，測試 App 不會一直留著。
        thread::sleep(std::time::Duration::from_secs(60));
        std::process::exit(3);
    }

    /// 測試開啟的行程。丟棄時結束並等待它，測試失敗時也一樣。
    struct App(std::process::Child);

    impl Drop for App {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// 以這支測試程式的複本取代 `exe`，開啟它，並等到查詢得到它。
    /// `exe` 必須在測試的暫存資料夾裡。
    fn run_app_as(t: &stub::env::testing::TestEnv, exe: &Path) -> App {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};
        use windows::Win32::System::Threading::CREATE_NO_WINDOW;

        assert!(exe.starts_with(&t.root), "{}", exe.display());
        std::fs::copy(std::env::current_exe().unwrap(), exe).unwrap();
        let ready = t.root.join("app-ready");
        let mut cmd = Command::new(exe);
        cmd.args(["tests::擔任測試用的應用程式", "--exact", "--test-threads=1"])
            .env(APP_READY, &ready)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0);
        let wait = Duration::from_millis(100);
        // 剛寫好的檔案可能暫時被防毒軟體占用，所以失敗時重試。
        let mut tries = 0;
        let mut app = loop {
            match cmd.spawn() {
                Ok(child) => break App(child),
                Err(_) if tries < 50 => tries += 1,
                Err(e) => panic!("無法開啟測試 App：{e}"),
            }
            thread::sleep(wait);
        };
        let start = Instant::now();
        while !ready.exists() || end_apps::find(&[exe.to_path_buf()]).is_empty() {
            assert!(app.0.try_wait().unwrap().is_none(), "測試 App 提早結束");
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "測試 App 沒有準備好"
            );
            thread::sleep(wait);
        }
        app
    }

    /// 安裝舊版到整台電腦範圍的測試環境，傳回新版安裝檔的資料和舊版主程式的位置。
    fn machine_update(
        t: &stub::env::testing::TestEnv,
        launcher: Launcher,
    ) -> (MachineInstall, PathBuf) {
        let old = scoped_installer(t, InstallScope::Machine, false, "1.0.0");
        install_default(&t.env_all_users, &old);
        let exe = scoped_installer(t, InstallScope::Machine, false, "1.2.3");
        let install_dir = install::check(&t.env_all_users, &exe).unwrap().install_dir;
        let app = install_dir.join("app.exe");
        // 主程式的內容要和清單不同，更新時才會取代它。
        std::fs::write(&app, "舊版的主程式").unwrap();
        let machine = MachineInstall {
            env: t.env_all_users.clone(),
            exe,
            install_dir,
            test: None,
            launcher,
        };
        (machine, app)
    }

    /// 安裝到整台電腦範圍的測試環境，傳回日誌、啟動寫檔程式的資料和主程式的位置。
    fn machine_uninstall(
        t: &stub::env::testing::TestEnv,
        launcher: Launcher,
    ) -> (PathBuf, MachineUninstall, PathBuf) {
        let exe = scoped_installer(t, InstallScope::Machine, false, "1.2.3");
        install_default(&t.env_all_users, &exe);
        let app_id = manifest_for(&[("app.exe", b"MZ-fake-main")]).app_id;
        let journal = roots::uninstall_dir(&t.env_all_users, &app_id).join(journal::FILE_NAME);
        let app = install::check(&t.env_all_users, &exe)
            .unwrap()
            .install_dir
            .join("app.exe");
        let machine = MachineUninstall {
            exe: journal.with_file_name(self_delete::COPY_NAME),
            test: None,
            launcher,
        };
        (journal, machine, app)
    }

    #[test]
    fn 結束程式的結果對到畫面() {
        fn all(_: &[PathBuf], _: &[String]) -> Ended {
            Ended::All
        }
        fn changed(_: &[PathBuf], _: &[String]) -> Ended {
            Ended::Changed(vec![busy_app("Bar")])
        }
        fn left(_: &[PathBuf], _: &[String]) -> Ended {
            Ended::Left(vec![busy_app("Foo")])
        }
        fn never(_: &[PathBuf], _: &[String]) -> Ended {
            panic!("呼叫了另一個動作");
        }
        let shown = vec!["Foo".to_string()];
        for mode in [UiMode::Install, UiMode::Uninstall] {
            for force in [false, true] {
                let in_use = |apps| match mode {
                    UiMode::Install => UiOutcome::InstallInUse(apps),
                    UiMode::Uninstall => UiOutcome::UninstallInUse(apps),
                };
                let cases: [(EndAction, UiOutcome); 3] = [
                    (all, UiOutcome::AppsEnded),
                    (changed, in_use(vec![busy_app("Bar")])),
                    (
                        left,
                        UiOutcome::AppsLeft {
                            apps: vec![busy_app("Foo")],
                            forced: force,
                        },
                    ),
                ];
                for (action, expected) in cases {
                    let (ask, force_end): (EndAction, EndAction) = if force {
                        (never, action)
                    } else {
                        (action, never)
                    };
                    let mut lines = Vec::new();
                    let outcome =
                        end_apps_outcome(mode, force, &[], &shown, ask, force_end, &mut |l| {
                            lines.push(l.to_string())
                        });
                    assert_eq!(outcome, expected, "{mode:?} {force}");
                    assert_eq!(lines.len(), 1);
                    let name = if force {
                        "強制結束"
                    } else {
                        "要求結束"
                    };
                    assert!(
                        lines[0].starts_with(name) && lines[0].contains("Foo"),
                        "{lines:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn 更新前查到程式時不要求權限() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn launcher(_: &Path, _: &[OsString], _: Option<HWND>) -> io::Result<WorkerProcess> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::from_raw_os_error(1223))
        }
        let t = stub::env::testing::TestEnv::new();
        let (machine, app) = machine_update(&t, launcher);
        let _app = run_app_as(&t, &app);
        let (outcome, installed, _) = drive_machine_install(
            &machine,
            None,
            &mut |_| {},
            &mut || {},
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert!(
            matches!(&outcome, UiOutcome::InstallInUse(apps) if apps.len() == 1),
            "{outcome:?}"
        );
        assert_eq!(installed, None);
        assert_eq!(CALLS.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn 解除安裝前查到程式時不要求權限() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn launcher(_: &Path, _: &[OsString], _: Option<HWND>) -> io::Result<WorkerProcess> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::from_raw_os_error(1223))
        }
        let t = stub::env::testing::TestEnv::new();
        let (journal, machine, app) = machine_uninstall(&t, launcher);
        let _app = run_app_as(&t, &app);
        let (outcome, recycle) = drive_machine_uninstall(
            &journal,
            &machine,
            None,
            &mut |_| {},
            &mut || {},
            &mut |_| {},
        );
        assert!(recycle.is_none());
        assert!(
            matches!(&outcome, UiOutcome::UninstallInUse(apps) if apps.len() == 1),
            "{outcome:?}"
        );
        assert_eq!(CALLS.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn 沒有程式時照常要求權限() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn launcher(_: &Path, _: &[OsString], _: Option<HWND>) -> io::Result<WorkerProcess> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::from_raw_os_error(1223))
        }
        let t = stub::env::testing::TestEnv::new();
        let (machine, _) = machine_update(&t, launcher);
        let (outcome, _, _) = drive_machine_install(
            &machine,
            None,
            &mut |_| {},
            &mut || {},
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert_eq!(outcome, UiOutcome::ElevationDenied);
        assert_eq!(CALLS.swap(0, Ordering::SeqCst), 1);

        let t = stub::env::testing::TestEnv::new();
        let (journal, machine, _) = machine_uninstall(&t, launcher);
        let (outcome, recycle) = drive_machine_uninstall(
            &journal,
            &machine,
            None,
            &mut |_| {},
            &mut || {},
            &mut |_| {},
        );
        assert!(recycle.is_none());
        assert_eq!(outcome, UiOutcome::ElevationDenied);
        assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    }

    // ---------- 116：語言和訊息框 ----------

    const TEST_ENV: [&str; 3] = ["--test-env", r"C:\t", r"Software\DewTest\abc"];

    fn with_test_env(rest: &[&str]) -> Vec<String> {
        let mut a = v(&TEST_ENV);
        a.extend(v(rest));
        a
    }

    #[test]
    fn 語言參數_四種值() {
        for (name, lang) in [
            ("zh-TW", Lang::ZhTw),
            ("zh-CN", Lang::ZhCn),
            ("en", Lang::En),
            ("ja", Lang::Ja),
        ] {
            let a = parse(&with_test_env(&["--lang", name])).unwrap();
            assert_eq!(a.lang, Some(lang), "{name}");
            assert_eq!(ui_lang(Some(&a)), lang, "{name}");
        }
        let a = parse(&with_test_env(&[])).unwrap();
        assert_eq!(a.lang, None);
        assert_eq!(ui_lang(Some(&a)), Lang::system());
        assert_eq!(ui_lang(None), Lang::system());
    }

    #[test]
    fn 語言參數_不正確時拒絕() {
        let cases: [&[&str]; 5] = [
            &["--lang", "fr"],
            &["--lang", "zh-tw"],
            &["--lang", ""],
            &["--lang"],
            &["--lang", "en", "--lang", "en"],
        ];
        for case in cases {
            assert!(launch(&with_test_env(case)).is_err(), "{case:?}");
        }
        // 沒有 --test-env
        assert!(launch(&v(&["--lang", "en"])).is_err());
        assert!(launch(&v(&[ARG_FROM, r"C:\u\j", ARG_PARENT, "4", "--lang", "en"])).is_err());
    }

    #[test]
    fn 語言參數_傳給暫存那份() {
        for name in ["zh-TW", "zh-CN", "en", "ja"] {
            let mut original = TEST_ENV.to_vec();
            original.extend(["--lang", name]);
            let Launch::TestUi(a) = copy_launch(&original) else {
                panic!("應該是 TestUi");
            };
            let expected = parse(&v(&original)).unwrap().lang;
            assert!(expected.is_some());
            assert_eq!(a.lang, expected, "{name}");
        }
        let Launch::TestUi(a) = copy_launch(&TEST_ENV) else {
            panic!("應該是 TestUi");
        };
        assert_eq!(a.lang, None);
    }

    #[test]
    fn 語言參數_寫檔程式不接受() {
        let mut install = worker_ok();
        install.extend(v(&["--lang", "en"]));
        assert!(launch(&install).is_err());
        let uninstall = v(&["--worker", PIPE, "1234", "--uninstall", "--lang", "en"]);
        assert!(launch(&uninstall).is_err());
        // 畫面行程有 --lang 時，組出來的寫檔程式參數不含它
        let a = parse(&with_test_env(&["--lang", "en"])).unwrap();
        let test = worker_test(Some(&a));
        let args = uninstall_worker_args("pipe", 1, test.as_ref());
        assert!(!args.iter().any(|a| a == "--lang"));
    }

    #[test]
    fn 有權限時不接受語言參數() {
        for case in [&["--lang"][..], &["--lang", "en"]] {
            assert!(refuses_test_args(&v(case), false, || Ok(true)), "{case:?}");
        }
    }

    #[test]
    fn 錯誤碼_找到最裡面的系統錯誤() {
        let denied = rolled_back(step_err(io::Error::from_raw_os_error(5)));
        assert_eq!(error_code(&denied), Some(0x8007_0005));
        // 原始值是負數時直接使用它的位元
        let hresult = io::Error::from_raw_os_error(0x8007_0020_u32 as i32);
        assert_eq!(error_code(&step_err(hresult)), Some(0x8007_0020));
        let text_only = rolled_back(step_err(io::Error::other("沒有系統錯誤")));
        assert_eq!(error_code(&text_only), None);
        assert_eq!(error_code(&InstallError::NoPayload), None);
    }

    #[test]
    fn 檢查失敗的說明_每一種() {
        let reject = stub::roots::Reject {
            rule: stub::roots::Rule::NotDrivePath,
            target: "x".into(),
        };
        let cases = [
            (InstallError::NoPayload, texts::ERR_NO_PAYLOAD),
            (
                InstallError::Payload(payload::PayloadError::NotExe),
                texts::ERR_PAYLOAD,
            ),
            (
                InstallError::PendingCorrupt(stub::pending::PendingError::Corrupt("x".into())),
                texts::ERR_PENDING,
            ),
            (
                InstallError::PendingMismatch("x".into()),
                texts::ERR_PENDING,
            ),
            (InstallError::Roots(reject), texts::ERR_ROOTS),
            (InstallError::Cancelled, texts::ERR_START),
        ];
        for (error, text) in cases {
            for lang in Lang::ALL {
                assert_eq!(
                    check_error_text(&error).get(lang),
                    text.get(lang),
                    "{error}"
                );
            }
        }
    }

    // ---------- 162：完成畫面的桌面捷徑勾選框 ----------

    /// 建立桌面捷徑的安裝檔。
    fn shortcut_installer(t: &TestEnv, scope: InstallScope) -> PathBuf {
        let exe = t.root.join("setup.exe");
        let files: [(&str, &[u8]); 1] = [("app.exe", b"MZ-fake-main")];
        let mut m = manifest_for(&files);
        m.scope_default = scope;
        m.desktop_shortcut = true;
        write_installer(
            &exe,
            &fake_exe(),
            &m,
            &[b"MZ-fake-main"],
            payload::Codec::Xz,
        );
        exe
    }

    fn desktop_files(env: &Env) -> usize {
        let desktop = env.desktop_dir.clone().unwrap();
        std::fs::read_dir(desktop).map_or(0, |d| d.count())
    }

    #[test]
    fn 目前使用者安裝之後可以移除和建立桌面捷徑() {
        let t = TestEnv::new();
        let exe = shortcut_installer(&t, InstallScope::User);
        std::fs::create_dir_all(&t.env.start_menu_dir).unwrap();
        std::fs::create_dir_all(&t.env.programs_dir).unwrap();
        std::fs::create_dir_all(t.env.desktop_dir.as_ref().unwrap()).unwrap();
        let dir = install::check(&t.env, &exe).unwrap().install_dir;
        let desktop = Mutex::new(None);
        let log = Mutex::new(Vec::new());
        let (outcome, _) = install_local(
            &t.env,
            &exe,
            (&dir, false),
            &mut |_| {},
            &AtomicBool::new(false),
            &desktop,
            &log,
        );
        assert!(
            matches!(
                outcome,
                UiOutcome::Installed {
                    desktop_shortcut: true,
                    ..
                }
            ),
            "{outcome:?}"
        );
        assert_eq!(desktop_files(&t.env), 1);
        let mut say = |_: &str| {};
        assert_eq!(apply_desktop(&desktop, false, &mut say), Some(false));
        assert_eq!(desktop_files(&t.env), 0);
        assert_eq!(apply_desktop(&desktop, true, &mut say), Some(true));
        assert_eq!(desktop_files(&t.env), 1);
    }

    #[test]
    fn 沒有操作方式時回報無法得知() {
        let desktop = Mutex::new(None);
        assert_eq!(apply_desktop(&desktop, false, &mut |_| {}), None);
        assert_eq!(apply_desktop(&desktop, true, &mut |_| {}), None);
    }

    /// 目前行程的 handle，讓模擬的寫檔程式通過行程編號的核對。
    fn this_process() -> WorkerProcess {
        let mut h = HANDLE::default();
        // SAFETY: 來源與目標都是目前行程，h 是區域變數。
        unsafe {
            let me = GetCurrentProcess();
            DuplicateHandle(me, me, me, &mut h, 0, false, DUPLICATE_SAME_ACCESS).unwrap();
        }
        // SAFETY: h 是剛複製出來的 handle，之後只由這個 OwnedHandle 擁有。
        let owned = unsafe { OwnedHandle::from_raw_handle(h.0) };
        WorkerProcess::from_handle(owned).unwrap()
    }

    /// 以在同一個行程執行的模擬寫檔程式完成一次安裝。模擬的寫檔程式送出安裝結果之後執行
    /// `script`。`drive_install` 不可以等待它結束。
    fn drive_mock(
        script: impl FnOnce(elevated::Conn) + Send + 'static,
    ) -> (RemoteDesktop, thread::JoinHandle<()>) {
        let mut script = Some(script);
        let mut worker = None;
        let mut launch = |name: &str| {
            let name = name.to_string();
            let script = script.take().unwrap();
            worker = Some(thread::spawn(move || {
                let conn = elevated::connect(&name, std::process::id()).unwrap();
                conn.send(&ToUi::Finished {
                    result: Finished::Installed {
                        kept: Vec::new(),
                        left_behind: false,
                        main_exe: PathBuf::from(r"C:\t\Foo\a.exe"),
                        desktop_shortcut: true,
                    },
                })
                .unwrap();
                script(conn);
            }));
            Ok(this_process())
        };
        let (outcome, _, remote) = drive_install(
            &mut launch,
            &mut |_| {},
            &mut || {},
            &AtomicBool::new(false),
        );
        assert!(
            matches!(
                outcome,
                UiOutcome::Installed {
                    desktop_shortcut: true,
                    ..
                }
            ),
            "{outcome:?}"
        );
        (remote.unwrap(), worker.unwrap())
    }

    /// 模擬的寫檔程式必須在時限內結束。
    #[track_caller]
    fn joined(worker: thread::JoinHandle<()>) {
        let start = std::time::Instant::now();
        while !worker.is_finished() {
            assert!(start.elapsed().as_secs() < 5, "模擬的寫檔程式沒有結束");
            thread::sleep(std::time::Duration::from_millis(10));
        }
        worker.join().unwrap();
    }

    #[test]
    fn 所有使用者透過寫檔程式操作_丟棄之後寫檔程式結束() {
        let (remote, worker) = drive_mock(|mut conn| {
            for present in [false, true] {
                assert_eq!(
                    conn.recv::<ToWorker>().unwrap(),
                    vec![ToWorker::DesktopShortcut { present }]
                );
                conn.send(&ToUi::DesktopShortcut { present }).unwrap();
            }
            // 傳回空的清單代表安裝畫面關閉了管道。
            assert!(conn.recv::<ToWorker>().unwrap().is_empty());
        });
        let desktop = Mutex::new(None);
        keep_desktop(&desktop, DesktopControl::Remote(remote));
        assert_eq!(apply_desktop(&desktop, false, &mut |_| {}), Some(false));
        assert_eq!(apply_desktop(&desktop, true, &mut |_| {}), Some(true));
        let threads = Mutex::new(Vec::new());
        finish_desktop(&threads, &desktop);
        assert!(desktop.lock().unwrap().is_none());
        joined(worker);
    }

    #[test]
    fn 寫檔程式斷線之後回報無法得知並丟棄() {
        // 模擬的寫檔程式送出安裝結果之後立即關閉管道，和行程被結束的情況相同。
        let (remote, worker) = drive_mock(drop);
        joined(worker);
        let desktop = Mutex::new(None);
        keep_desktop(&desktop, DesktopControl::Remote(remote));
        let mut log = Vec::new();
        let mut say = |line: &str| log.push(line.to_string());
        assert_eq!(apply_desktop(&desktop, false, &mut say), None);
        assert!(desktop.lock().unwrap().is_none());
        assert_eq!(log.len(), 1, "{log:?}");
    }

    #[test]
    fn 關閉畫面之後等待操作執行緒() {
        let done = Arc::new(AtomicBool::new(false));
        let flag = done.clone();
        let threads = Mutex::new(vec![thread::spawn(move || {
            thread::sleep(std::time::Duration::from_millis(100));
            flag.store(true, Ordering::SeqCst);
        })]);
        finish_desktop(&threads, &Mutex::new(None));
        assert!(done.load(Ordering::SeqCst));
    }

    // ---------- 更換安裝位置（任務單 194） ----------

    #[test]
    fn 選擇的資料夾加上程式資料夾名稱() {
        let cases = [
            (r"D:\Apps", r"D:\Apps\Foo"),
            (r"D:\Apps\Foo", r"D:\Apps\Foo"),
            (r"D:\Apps\fOO", r"D:\Apps\fOO"),
            (r"D:\Apps\Foo 2", r"D:\Apps\Foo 2\Foo"),
            (r"D:\", r"D:\Foo"),
        ];
        for (picked, expected) in cases {
            assert_eq!(target_in(Path::new(picked), "Foo"), PathBuf::from(expected));
        }
    }

    #[test]
    fn 建議位置依磁碟機決定() {
        let programs = Path::new(r"C:\Program Files");
        let of = |picked: &str| suggestion_for(Path::new(picked), programs, "Foo");
        assert_eq!(of(r"c:\x"), Some(PathBuf::from(r"C:\Program Files\Foo")));
        assert_eq!(of(r"d:\x\y"), Some(PathBuf::from(r"D:\Program Files\Foo")));
        assert_eq!(of(r"E:\"), Some(PathBuf::from(r"E:\Program Files\Foo")));
        assert_eq!(of(r"\\server\share\x"), None);
    }

    fn chooser(t: &TestEnv, exe: &Path, machine: bool) -> InstallWorker {
        let slot = |env: &Env| {
            std::fs::create_dir_all(&env.programs_dir).unwrap();
            std::fs::create_dir_all(&env.start_menu_dir).unwrap();
            let check = install::check(env, exe).unwrap();
            ScopeSlot {
                env: env.clone(),
                install_dir: check.install_dir,
                proposed: None,
                conflicted: false,
                chosen: None,
                suggested: None,
            }
        };
        let manifest = install::check(&t.env, exe).unwrap().manifest;
        InstallWorker {
            folder_name: manifest.folder_name,
            user: slot(&t.env),
            machine: slot(&t.env_all_users),
            is_machine: machine,
            exe: exe.to_path_buf(),
            test: None,
            launcher: never_launch,
            cancel: Arc::new(AtomicBool::new(false)),
            main_exe: Arc::new(Mutex::new(None)),
            log: Arc::new(Mutex::new(Vec::new())),
            desktop: Arc::new(Mutex::new(None)),
            desktop_threads: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn ready(dir: &Path) -> Location {
        Location::Ready(dir.display().to_string())
    }

    fn folder(t: &TestEnv, name: &str) -> PathBuf {
        let dir = t.root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn 寫檔工作_選擇位置() {
        let t = TestEnv::new();
        let exe = scoped_installer(&t, InstallScope::User, false, "1.0.0");
        let mut w = chooser(&t, &exe, false);
        let name = w.folder_name.clone();
        let default = w.user.install_dir.clone();

        let a = folder(&t, "A");
        assert_eq!(w.choose_location(&a), ready(&a.join(&name)));
        assert_eq!(w.user.dir(), a.join(&name));
        assert!(!a.join(&name).exists());

        // 有內容：原因是資料夾名稱，之前的選擇保留
        let b = folder(&t, "B");
        std::fs::write(folder(&t, "B").join(&name), b"x").unwrap();
        assert_eq!(
            w.choose_location(&b),
            Location::Refused {
                reason: LocationReason::Occupied(name.clone()),
                suggested: None,
            }
        );
        assert_eq!(w.user.dir(), a.join(&name));

        // 選到預設位置，上層和本身兩種選法
        assert_eq!(w.choose_location(&t.env.programs_dir), ready(&default));
        assert_eq!(w.user.chosen, None);
        w.choose_location(&a);
        assert_eq!(w.choose_location(&default), ready(&default));
        assert_eq!(w.user.chosen, None);

        // 切換範圍清除兩邊的選擇
        w.choose_location(&a);
        w.set_scope(true);
        w.choose_location(&a);
        w.set_scope(false);
        assert_eq!((&w.user.chosen, &w.machine.chosen), (&None, &None));
        assert_eq!(w.slot().dir(), default);
    }

    #[test]
    fn 寫檔工作_網路路徑和磁碟機根目錄() {
        let t = TestEnv::new();
        let exe = scoped_installer(&t, InstallScope::User, false, "1.0.0");
        let root: PathBuf = t.root.ancestors().last().unwrap().to_path_buf();
        let mut w = chooser(&t, &exe, false);
        let refused = |reason, suggested: Option<&Path>| Location::Refused {
            reason,
            suggested: suggested.map(|p| p.display().to_string()),
        };
        assert_eq!(
            w.choose_location(Path::new(r"\\server\share\x")),
            refused(LocationReason::Drive, None)
        );
        assert_eq!(
            w.choose_location(&root),
            refused(LocationReason::DriveRoot, None)
        );
        assert_eq!(w.use_suggested(), refused(LocationReason::Other, None));

        // 所有使用者範圍建議預設位置
        w.set_scope(true);
        let default = w.machine.install_dir.clone();
        assert_eq!(
            w.choose_location(&root),
            refused(LocationReason::DriveRoot, Some(&default))
        );
        assert_eq!(w.use_suggested(), ready(&default));
        assert_eq!(w.machine.chosen, None);

        // 預設位置撞名或不能使用時沒有建議
        w.machine.conflicted = true;
        assert_eq!(
            w.choose_location(&root),
            refused(LocationReason::DriveRoot, None)
        );
        w.machine.conflicted = false;
        std::fs::create_dir_all(&default).unwrap();
        std::fs::write(default.join("a.txt"), b"a").unwrap();
        assert_eq!(
            w.choose_location(&root),
            refused(LocationReason::DriveRoot, None)
        );
    }

    #[test]
    fn 寫檔工作_測試環境不接受根目錄以外的位置() {
        let t = TestEnv::new();
        let other = TestEnv::new();
        let exe = scoped_installer(&t, InstallScope::User, false, "1.0.0");
        let mut w = chooser(&t, &exe, false);
        w.test = Some((t.root.clone(), t.reg_root.clone(), None));
        assert_eq!(
            w.choose_location(&other.root),
            Location::Refused {
                reason: LocationReason::Other,
                suggested: None,
            }
        );
    }

    #[test]
    fn 安裝到選擇的位置再解除安裝() {
        let t = TestEnv::new();
        let exe = scoped_installer(&t, InstallScope::User, false, "1.0.0");
        let mut w = chooser(&t, &exe, false);
        let parent = folder(&t, "Chosen");
        w.choose_location(&parent);
        let dir = w.user.dir().to_path_buf();
        let (outcome, main_exe) = install_local(
            &t.env,
            &exe,
            (&dir, true),
            &mut |_| {},
            &AtomicBool::new(false),
            &w.desktop,
            &w.log,
        );
        assert!(
            matches!(outcome, UiOutcome::Installed { .. }),
            "{outcome:?}"
        );
        assert!(main_exe.unwrap().starts_with(&dir));
        assert!(!w.user.install_dir.exists());

        let manifest = install::check(&t.env, &exe).unwrap().manifest;
        let journal = roots::uninstall_dir(&t.env, &manifest.app_id).join(stub::journal::FILE_NAME);
        uninstall::uninstall(&t.env, &journal).unwrap();
        assert!(!dir.exists());
        assert!(parent.is_dir());
        let key = format!(r"{}\{}", t.env.uninstall_key_parent, manifest.app_id);
        assert!(!stub::env::testing::hkcu_key_exists(&key));
    }
}
