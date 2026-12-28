//! 更新程式（ADR-0021 第 6 節）。
//!
//! 更新程式是 `Dew.exe` 在更新資料夾中的複本。它等待 Dew 結束，重新驗證下載的檔案，
//! 執行安裝檔，再重新開啟 Dew。這裡的程式不取得系統管理員權限，只有安裝檔可以要求權限。
//! 更新資料夾由下次開啟的 Dew 刪除。

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use windows::Win32::Foundation::{
    DUPLICATE_HANDLE_OPTIONS, DuplicateHandle, ERROR_CANCELLED, GetHandleInformation, HANDLE,
    HANDLE_FLAG_INHERIT, HANDLE_FLAGS, HWND, SetHandleInformation, WAIT_OBJECT_0, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, SYNCHRONIZE,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, INFINITE, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, SW_SHOWNORMAL};
use windows::core::{PCWSTR, w};

use super::folder::{Folder, MANIFEST, Place, SETUP, SIGNATURE, UPDATER, same_path};
use super::installed::{Scope, actual_folder};
use super::verify::{self, PublicKey};

const RUN_UPDATE: &str = "--run-update";
pub const UPDATE_RESULT: &str = "--update-result";
const APP_NAME: &str = "Dew.exe";
/// 等待 Dew 結束的時間，單位是毫秒。
const WAIT_DEW: u32 = 30_000;
/// 和任務單 173 的下載限制相同。
const MAX_MANIFEST: u64 = 4096;
const MAX_SIGNATURE: u64 = 256;

/// 更新的結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 安裝檔結束，內容是結束代碼。
    Exit(u32),
    /// 使用者沒有同意權限確認，或視窗逾時。
    Declined,
    /// 重新驗證沒有通過。
    Verify,
    /// 無法執行安裝檔，內容是 Windows 的錯誤代碼。
    Start(u32),
    /// 其他錯誤，例如無法開啟更新資料夾。
    Failed,
}

impl Outcome {
    /// `--update-result` 的值。
    pub fn to_arg(self) -> String {
        match self {
            Self::Exit(code) => format!("exit:{code}"),
            Self::Declined => "declined".into(),
            Self::Verify => "verify".into(),
            Self::Start(code) => format!("start:{code}"),
            Self::Failed => "failed".into(),
        }
    }

    /// 無法辨識時是 `None`。
    pub fn from_arg(text: &str) -> Option<Self> {
        match text {
            "declined" => Some(Self::Declined),
            "verify" => Some(Self::Verify),
            "failed" => Some(Self::Failed),
            _ => {
                let (kind, number) = text.split_once(':')?;
                let number = u32::try_from(decimal(number)?).ok()?;
                match kind {
                    "exit" => Some(Self::Exit(number)),
                    "start" => Some(Self::Start(number)),
                    _ => None,
                }
            }
        }
    }
}

/// 十進位的整數。不接受正負號、空格和多餘的 0。
fn decimal(text: &str) -> Option<u64> {
    if text.is_empty()
        || !text.bytes().all(|b| b.is_ascii_digit())
        || (text.len() > 1 && text.starts_with('0'))
    {
        return None;
    }
    text.parse().ok()
}

/// `--run-update` 的五個值。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunArgs {
    parent: isize,
    lock: isize,
    scope: Scope,
    version: String,
    app: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RunCommand {
    /// 命令列沒有 `--run-update`。
    Absent,
    Valid(RunArgs),
    /// 位置或內容不符合要求。
    Invalid,
}

/// `args` 不含程式本身的路徑。
pub fn run_command(args: &[OsString]) -> RunCommand {
    if !args.iter().any(|arg| arg == RUN_UPDATE) {
        return RunCommand::Absent;
    }
    match args {
        [first, values @ ..] if first == RUN_UPDATE => {
            parse_run(values).map_or(RunCommand::Invalid, RunCommand::Valid)
        }
        _ => RunCommand::Invalid,
    }
}

fn parse_run(values: &[OsString]) -> Option<RunArgs> {
    let [parent, lock, scope, version, app] = values else {
        return None;
    };
    let handle = |value: &OsString| {
        let number = isize::try_from(decimal(value.to_str()?)?).ok()?;
        (number > 0).then_some(number)
    };
    let (parent, lock) = (handle(parent)?, handle(lock)?);
    // 相同的數字會讓同一個 handle 關閉兩次。
    if parent == lock {
        return None;
    }
    let scope = [Scope::CurrentUser, Scope::AllUsers]
        .into_iter()
        .find(|known| scope == known.argument())?;
    let version = version.to_str()?.to_string();
    let app = PathBuf::from(app);
    let named = app
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(APP_NAME));
    (app.is_absolute() && named).then_some(RunArgs {
        parent,
        lock,
        scope,
        version,
        app,
    })
}

#[derive(Debug)]
pub struct LaunchError {
    /// 失敗時交還資料夾，由呼叫的人刪除。
    pub folder: Folder,
    pub error: io::Error,
}

/// 把目前的程式複製到更新資料夾並啟動。成功之後，呼叫的人要立即結束 Dew。
pub fn launch(folder: Folder, version: &str, scope: Scope) -> Result<(), LaunchError> {
    let started =
        std::env::current_exe().and_then(|exe| start_updater(&folder, &exe, version, scope));
    match started {
        // `folder` 在這裡關閉 Dew 的 handle，但是不刪除檔案。更新程式繼承的鎖定檔
        // handle 指向同一個開啟的檔案，所以鎖定仍然有效。
        Ok(_) => Ok(()),
        Err(error) => Err(LaunchError { folder, error }),
    }
}

/// 把 `exe` 複製成更新程式並啟動。
fn start_updater(folder: &Folder, exe: &Path, version: &str, scope: Scope) -> io::Result<Child> {
    let content = fs::read(exe)?;
    {
        let mut file = folder.create_file(UPDATER)?;
        file.write_all(&content)?;
        file.sync_all()?;
        // 檔案開啟時無法執行，所以要在啟動之前關閉。
    }
    let directory = windows_directory().ok_or_else(io::Error::last_os_error)?;
    // SAFETY: 傳回目前行程的虛擬 handle，沒有參數，也不需要關閉。
    let current = unsafe { GetCurrentProcess() };
    // 兩個複本離開這個函式時關閉，包括任何一步失敗的情況。
    let process = duplicate(current, PROCESS_SYNCHRONIZE.0)?;
    let lock = duplicate_lock(folder)?;
    let child = Command::new(folder.path(UPDATER))
        .arg(RUN_UPDATE)
        .arg((process.as_raw_handle() as isize).to_string())
        .arg((lock.as_raw_handle() as isize).to_string())
        .arg(scope.argument())
        .arg(version)
        .arg(exe)
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    allow_foreground(&child);
    Ok(child)
}

/// 把移到前景的資格交給子行程。失敗時忽略，因為這只影響視窗的前後順序。
fn allow_foreground(child: &Child) {
    // SAFETY: 沒有指標參數，只是允許指定的行程呼叫 SetForegroundWindow。
    let _ = unsafe { AllowSetForegroundWindow(child.id()) };
}

/// 交給更新程式的鎖定檔 handle。接手的一方要讀取屬性，所以只有 `SYNCHRONIZE` 不夠。
fn duplicate_lock(folder: &Folder) -> io::Result<OwnedHandle> {
    duplicate(
        HANDLE(folder.lock().as_raw_handle()),
        SYNCHRONIZE.0 | FILE_READ_ATTRIBUTES.0,
    )
}

/// 複製目前行程的一個 handle。複本可以由子行程繼承。
fn duplicate(source: HANDLE, access: u32) -> io::Result<OwnedHandle> {
    let mut copy = HANDLE::default();
    // SAFETY: 來源 handle 在呼叫期間有效，`copy` 是有效的區域變數。
    unsafe {
        let current = GetCurrentProcess();
        DuplicateHandle(
            current,
            source,
            current,
            &mut copy,
            access,
            true,
            DUPLICATE_HANDLE_OPTIONS(0),
        )?;
    }
    // SAFETY: 複製成功，這個 handle 只由傳回的值持有。
    Ok(unsafe { OwnedHandle::from_raw_handle(copy.0) })
}

fn windows_directory() -> Option<PathBuf> {
    let mut buf = [0u16; 32768];
    // SAFETY: 緩衝區的長度由切片提供。
    let length = unsafe { GetWindowsDirectoryW(Some(&mut buf)) } as usize;
    (length != 0 && length < buf.len()).then(|| OsString::from_wide(&buf[..length]).into())
}

/// 接手繼承的兩個 handle，並取消繼承。任何一個無效時是 `None`。
fn take_handles(parent: isize, lock: isize) -> Option<(OwnedHandle, File)> {
    let handles = [parent, lock].map(|value| HANDLE(value as *mut _));
    // 兩個都確認之後才修改。
    for handle in handles {
        let mut flags = 0;
        // SAFETY: `flags` 是有效的區域變數。無效的 handle 只會讓呼叫失敗。
        unsafe { GetHandleInformation(handle, &mut flags) }.ok()?;
    }
    for handle in handles {
        // 之後啟動的程式不可以持有鎖定，否則更新資料夾無法刪除。
        // SAFETY: 上面已經確認這個 handle 有效。
        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) }.ok()?;
    }
    // SAFETY: 兩個 handle 有效而且不同，由啟動更新程式的行程交給這個行程，只由傳回的值持有。
    unsafe {
        Some((
            OwnedHandle::from_raw_handle(handles[0].0),
            File::from_raw_handle(handles[1].0),
        ))
    }
}

/// 更新流程中實際的系統操作。測試以其他實作替換。
trait System {
    /// Dew 在時間內結束時傳回 `true`。
    fn wait(&mut self, parent: &OwnedHandle) -> bool;
    /// 執行安裝檔並等待它結束。
    fn install(&mut self, setup: &Path, scope: Scope) -> Outcome;
    /// 重新開啟 Dew。成功時傳回 `true`。
    fn reopen(&mut self, app: &Path, outcome: Outcome) -> bool;
}

/// 更新流程的環境。
struct Context {
    place: Option<Place>,
    /// 目前的程式。
    exe: Option<PathBuf>,
    keys: Vec<PublicKey>,
    /// 目前的版本。
    current: String,
}

/// 更新程式的主要流程。傳回結束代碼。`owner` 是進度視窗的代碼，權限確認視窗會顯示在
/// 它的前方。沒有視窗時是 `None`。
pub fn run(args: &RunArgs, owner: Option<isize>) -> i32 {
    let Some((parent, lock)) = take_handles(args.parent, args.lock) else {
        return 2;
    };
    let context = Context {
        place: Place::for_user(),
        exe: std::env::current_exe().ok(),
        keys: verify::keys(),
        current: env!("CARGO_PKG_VERSION").into(),
    };
    execute(&mut Windows { owner }, &context, args, parent, lock)
}

fn execute(
    system: &mut impl System,
    context: &Context,
    args: &RunArgs,
    parent: OwnedHandle,
    lock: File,
) -> i32 {
    // Dew 仍然開啟時不安裝，也不重新開啟。
    if !system.wait(&parent) {
        return 1;
    }
    drop(parent);
    let outcome = match &context.place {
        Some(place) => match place.adopt(lock) {
            // `folder` 在這個分支結束時關閉資料夾的 handle，並釋放鎖定。
            Ok(folder) => verify_and_install(system, context, args, &folder),
            Err(_) => Outcome::Failed,
        },
        None => {
            drop(lock);
            Outcome::Failed
        }
    };
    if system.reopen(&args.app, outcome) {
        0
    } else {
        1
    }
}

/// 傳回時，這裡開啟的檔案都已經關閉。
fn verify_and_install(
    system: &mut impl System,
    context: &Context,
    args: &RunArgs,
    folder: &Folder,
) -> Outcome {
    if !runs_in(context.exe.as_deref(), folder) {
        return Outcome::Failed;
    }
    let (Ok(json), Ok(sig), Ok(mut setup)) = (
        open_held(&folder.path(MANIFEST)),
        open_held(&folder.path(SIGNATURE)),
        open_held(&folder.path(SETUP)),
    ) else {
        return Outcome::Failed;
    };
    let json_bytes = match read_limited(&json, MAX_MANIFEST) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Outcome::Verify,
        Err(_) => return Outcome::Failed,
    };
    let sig_bytes = match read_limited(&sig, MAX_SIGNATURE) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Outcome::Verify,
        Err(_) => return Outcome::Failed,
    };
    let verified = verify::manifest(
        &context.keys,
        &json_bytes,
        &sig_bytes,
        &args.version,
        &context.current,
    )
    .and_then(|update| verify::setup(&update, &mut setup));
    if verified.is_err() {
        return Outcome::Verify;
    }
    // `setup` 在安裝檔結束之前保持開啟，避免驗證之後的內容被替換。
    let outcome = system.install(&folder.path(SETUP), args.scope);
    drop(setup);
    outcome
}

/// 目前的程式是否位於更新資料夾。
fn runs_in(exe: Option<&Path>, folder: &Folder) -> bool {
    let own = exe.and_then(Path::parent).and_then(actual_folder);
    let update = folder.path(UPDATER).parent().and_then(actual_folder);
    matches!((own, update), (Some(a), Some(b)) if same_path(&a, &b))
}

/// 以唯讀和只允許其他程式讀取的方式開啟。重新導向點和資料夾視為錯誤，
/// 因為開啟中的 handle 不能阻止重新導向點指向其他檔案。
fn open_held(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    let other = FILE_ATTRIBUTE_REPARSE_POINT.0 | FILE_ATTRIBUTE_DIRECTORY.0;
    if file.metadata()?.file_attributes() & other != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// 超過 `limit` 個位元組時是 `Ok(None)`。
fn read_limited(file: &File, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= limit).then_some(bytes))
}

struct Windows {
    owner: Option<isize>,
}

impl System for Windows {
    fn wait(&mut self, parent: &OwnedHandle) -> bool {
        wait_for(parent, WAIT_DEW)
    }

    fn install(&mut self, setup: &Path, scope: Scope) -> Outcome {
        let Some(directory) = windows_directory() else {
            return Outcome::Failed;
        };
        match scope {
            Scope::CurrentUser => run_setup(setup, &["/quiet", scope.argument()], &directory),
            Scope::AllUsers => run_elevated(setup, scope, &directory, self.owner),
        }
    }

    fn reopen(&mut self, app: &Path, outcome: Outcome) -> bool {
        reopen_app(app, outcome)
    }
}

fn wait_for(process: &OwnedHandle, milliseconds: u32) -> bool {
    // SAFETY: handle 在 `process` 存在期間有效。
    let waited = unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), milliseconds) };
    waited == WAIT_OBJECT_0
}

/// 無法啟動安裝檔的結果。
fn start_failure(code: u32) -> Outcome {
    if code == ERROR_CANCELLED.0 {
        Outcome::Declined
    } else {
        Outcome::Start(code)
    }
}

/// 以目前使用者的權限執行安裝檔。等待不限制時間，因為中途停止安裝檔可能留下
/// 沒有完成的安裝。
fn run_setup(setup: &Path, args: &[&str], directory: &Path) -> Outcome {
    let mut child = match Command::new(setup)
        .args(args)
        .current_dir(directory)
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return error
                .raw_os_error()
                .map_or(Outcome::Failed, |code| start_failure(code as u32));
        }
    };
    match child.wait().ok().and_then(|status| status.code()) {
        Some(code) => Outcome::Exit(code as u32),
        None => Outcome::Failed,
    }
}

/// 要求系統管理員權限執行安裝檔。這個函式只在虛擬機測試。
fn run_elevated(setup: &Path, scope: Scope, directory: &Path, owner: Option<isize>) -> Outcome {
    let wide = |text: &std::ffi::OsStr| -> Vec<u16> { text.encode_wide().chain([0]).collect() };
    let file = wide(setup.as_os_str());
    let parameters = wide(format!("/quiet {}", scope.argument()).as_ref());
    let directory = wide(directory.as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: HWND(owner.unwrap_or(0) as *mut _),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        lpDirectory: PCWSTR(directory.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: 這個執行緒之前沒有初始化 COM，成功時在下面解除。
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    // SAFETY: 結構中的字串以 0 結尾，而且在呼叫期間有效。
    let started = unsafe { ShellExecuteExW(&mut info) };
    if com.is_ok() {
        // SAFETY: 和上面成功的 CoInitializeEx 成對。
        unsafe { CoUninitialize() };
    }
    if let Err(error) = started {
        return WIN32_ERROR::from_error(&error)
            .map_or(Outcome::Failed, |code| start_failure(code.0));
    }
    if info.hProcess.is_invalid() {
        return Outcome::Failed;
    }
    // SAFETY: SEE_MASK_NOCLOSEPROCESS 傳回的 handle 由這裡持有並關閉。
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) };
    if !wait_for(&process, INFINITE) {
        return Outcome::Failed;
    }
    let mut code = 0;
    // SAFETY: handle 有效，`code` 是有效的區域變數。
    match unsafe { GetExitCodeProcess(HANDLE(process.as_raw_handle()), &mut code) } {
        Ok(()) => Outcome::Exit(code),
        Err(_) => Outcome::Failed,
    }
}

/// 以 `--update-result` 啟動 Dew。目前資料夾是 Dew 所在的資料夾。
fn reopen_app(app: &Path, outcome: Outcome) -> bool {
    let Some(directory) = app.parent() else {
        return false;
    };
    let Ok(child) = Command::new(app)
        .arg(UPDATE_RESULT)
        .arg(outcome.to_arg())
        .current_dir(directory)
        .spawn()
    else {
        return false;
    };
    allow_foreground(&child);
    true
}

#[cfg(test)]
mod tests {
    use super::super::folder::{Cleaned, FolderError};
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    const TESTDATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/update");
    /// 子行程的角色。沒有這個環境變數時，子行程的測試不做任何事。
    const ROLE: &str = "DEW_UPDATER_TEST_ROLE";
    const CHILD_TEST: &str = "update::updater::tests::繼承測試的子行程";

    /// 暫存資料夾，離開範圍時清除。
    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("dew-updater-test-{}-{n}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        /// 相當於 `%LOCALAPPDATA%\Dew`。
        fn base(&self) -> PathBuf {
            self.0.join("Dew")
        }

        fn place(&self) -> Place {
            Place::at(&self.base())
        }

        fn update_dir(&self) -> PathBuf {
            self.base().join("Update")
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            // 剛結束的程式可能還沒釋放自己的檔案，所以重試。
            for _ in 0..50 {
                if fs::remove_dir_all(&self.0).is_ok() {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
    }

    fn os(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    fn valid() -> Vec<OsString> {
        os(&[
            "--run-update",
            "100",
            "104",
            "/currentuser",
            "9.8.7",
            r"C:\Users\x\Programs\Dew\Dew.exe",
        ])
    }

    #[test]
    fn 結果的文字可以來回轉換() {
        for outcome in [
            Outcome::Exit(0),
            Outcome::Exit(11),
            Outcome::Exit(u32::MAX),
            Outcome::Declined,
            Outcome::Verify,
            Outcome::Start(5),
            Outcome::Failed,
        ] {
            assert_eq!(Outcome::from_arg(&outcome.to_arg()), Some(outcome));
        }
        assert_eq!(Outcome::Exit(11).to_arg(), "exit:11");
        assert_eq!(Outcome::Start(5).to_arg(), "start:5");
        for text in [
            "exit:",
            "exit:-1",
            "exit:+1",
            "exit:01",
            "exit:4294967296",
            "exit: 1",
            "Exit:0",
            "",
            "other",
            "start:",
            "declined:1",
            "exit:1 ",
        ] {
            assert_eq!(Outcome::from_arg(text), None, "{text:?}");
        }
    }

    #[test]
    fn 解析正確的更新參數() {
        let expected = RunArgs {
            parent: 100,
            lock: 104,
            scope: Scope::CurrentUser,
            version: "9.8.7".into(),
            app: r"C:\Users\x\Programs\Dew\Dew.exe".into(),
        };
        assert_eq!(run_command(&valid()), RunCommand::Valid(expected.clone()));
        let mut args = valid();
        args[3] = "/allusers".into();
        args[5] = r"D:\測試 資料夾\dew.EXE".into();
        assert_eq!(
            run_command(&args),
            RunCommand::Valid(RunArgs {
                scope: Scope::AllUsers,
                app: r"D:\測試 資料夾\dew.EXE".into(),
                ..expected.clone()
            })
        );
        // 路徑可以包含不能轉成 UTF-8 的字元。
        let mut wide: Vec<u16> = r"C:\x".encode_utf16().collect();
        wide.push(0xd800);
        wide.extend(r"\Dew.exe".encode_utf16());
        let mut args = valid();
        args[5] = OsString::from_wide(&wide);
        assert!(matches!(run_command(&args), RunCommand::Valid(_)));
    }

    #[test]
    fn 不正確的更新參數無效() {
        let mut fewer = valid();
        fewer.pop();
        assert_eq!(run_command(&fewer), RunCommand::Invalid);
        let mut more = valid();
        more.push("x".into());
        assert_eq!(run_command(&more), RunCommand::Invalid);
        let mut not_first = vec![OsString::from("--dark")];
        not_first.extend(valid());
        assert_eq!(run_command(&not_first), RunCommand::Invalid);
        assert_eq!(run_command(&os(&["--run-update"])), RunCommand::Invalid);
        for (index, value) in [
            (1, "abc"),
            (1, "0"),
            (1, "-1"),
            (1, "+100"),
            (1, "0100"),
            (1, " 100"),
            (1, "104"),
            (2, "0x68"),
            (2, "99999999999999999999"),
            (2, "18446744073709551615"),
            (3, "/CurrentUser"),
            (3, "currentuser"),
            (5, "Dew.exe"),
            (5, r"Programs\Dew\Dew.exe"),
            (5, r"\Dew\Dew.exe"),
            (5, r"C:\Users\x\setup.exe"),
            (5, r"C:\Users\x\Dew.exe.bak"),
        ] {
            let mut args = valid();
            args[index] = value.into();
            assert_eq!(run_command(&args), RunCommand::Invalid, "{index} {value}");
        }
        assert_eq!(run_command(&os(&["--dark"])), RunCommand::Absent);
        assert_eq!(run_command(&[]), RunCommand::Absent);
    }

    /// 替換三項系統操作，並記錄呼叫。
    struct Fake {
        place: Place,
        waits: bool,
        result: Outcome,
        installed: Vec<(PathBuf, Scope)>,
        reopened: Vec<(PathBuf, Outcome)>,
    }

    impl System for Fake {
        fn wait(&mut self, _: &OwnedHandle) -> bool {
            self.waits
        }

        fn install(&mut self, setup: &Path, scope: Scope) -> Outcome {
            self.installed.push((setup.to_path_buf(), scope));
            let dir = setup.parent().unwrap();
            assert!(OpenOptions::new().write(true).open(setup).is_err());
            assert!(fs::rename(setup, dir.join("other.exe")).is_err());
            assert!(fs::remove_file(setup).is_err());
            assert!(fs::rename(dir, dir.with_extension("moved")).is_err());
            assert!(matches!(self.place.create(), Err(FolderError::Busy)));
            self.result
        }

        fn reopen(&mut self, app: &Path, outcome: Outcome) -> bool {
            self.reopened.push((app.to_path_buf(), outcome));
            // 鎖定已經釋放。
            assert!(self.place.create().is_ok());
            true
        }
    }

    /// 一次更新的環境。更新資料夾裡有通過驗證的檔案。
    struct Scene {
        temp: Temp,
        lock: File,
        context: Context,
        args: RunArgs,
        fake: Fake,
    }

    impl Scene {
        fn new() -> Self {
            let temp = Temp::new();
            let folder = temp.place().create().unwrap();
            let dir = temp.update_dir();
            for (from, to) in [
                ("main/update.json", MANIFEST),
                ("main/update.json.sig", SIGNATURE),
                ("Dew-9.8.7-setup.exe", SETUP),
            ] {
                fs::copy(format!("{TESTDATA}/{from}"), dir.join(to)).unwrap();
            }
            fs::write(dir.join(UPDATER), "updater").unwrap();
            // 複本和原本的 handle 指向同一個開啟的檔案，所以鎖定仍然有效。
            let lock = folder.lock().try_clone().unwrap();
            drop(folder);
            let keys = fs::read_to_string(format!("{TESTDATA}/keys.txt")).unwrap();
            let context = Context {
                place: Some(temp.place()),
                exe: Some(dir.join(UPDATER)),
                keys: verify::parse_keys(&keys).unwrap(),
                current: "9.8.6".into(),
            };
            let args = RunArgs {
                parent: 100,
                lock: 104,
                scope: Scope::CurrentUser,
                version: "9.8.7".into(),
                app: r"C:\Users\x\Dew\Dew.exe".into(),
            };
            let fake = Fake {
                place: temp.place(),
                waits: true,
                result: Outcome::Exit(0),
                installed: Vec::new(),
                reopened: Vec::new(),
            };
            Self {
                temp,
                lock,
                context,
                args,
                fake,
            }
        }

        /// 傳回結束代碼和操作的紀錄。暫存資料夾要在檢查完之後才清除。
        fn run(self) -> (i32, Fake, Temp) {
            let Scene {
                temp,
                lock,
                context,
                args,
                mut fake,
            } = self;
            let parent: OwnedHandle = File::open(format!("{TESTDATA}/keys.txt")).unwrap().into();
            let code = execute(&mut fake, &context, &args, parent, lock);
            (code, fake, temp)
        }

        fn rejected(self, expected: Outcome, case: &str) {
            let app = self.args.app.clone();
            let (code, fake, _temp) = self.run();
            assert_eq!(code, 0, "{case}");
            assert!(fake.installed.is_empty(), "{case}");
            assert_eq!(fake.reopened, [(app, expected)], "{case}");
        }
    }

    #[test]
    fn 驗證通過時執行一次安裝檔() {
        for scope in [Scope::CurrentUser, Scope::AllUsers] {
            let mut scene = Scene::new();
            scene.args.scope = scope;
            let (code, fake, temp) = scene.run();
            assert_eq!(code, 0);
            assert_eq!(fake.installed, [(temp.update_dir().join(SETUP), scope)]);
            assert_eq!(fake.reopened.len(), 1);
            assert_eq!(fake.reopened[0].1, Outcome::Exit(0));
        }
    }

    #[test]
    fn 安裝檔的結果傳給重新開啟的操作() {
        for result in [
            Outcome::Exit(0),
            Outcome::Exit(11),
            Outcome::Declined,
            Outcome::Start(5),
        ] {
            let mut scene = Scene::new();
            scene.fake.result = result;
            let (code, fake, _temp) = scene.run();
            assert_eq!(code, 0);
            assert_eq!(fake.installed.len(), 1);
            assert_eq!(fake.reopened[0].1, result);
        }
    }

    #[test]
    fn 檔案改變一個位元組時不安裝() {
        for name in [MANIFEST, SIGNATURE, SETUP] {
            let scene = Scene::new();
            let path = scene.temp.update_dir().join(name);
            let mut bytes = fs::read(&path).unwrap();
            // 簽章檔改變 Base64 的一個字元。
            let index = if name == SIGNATURE { 20 } else { 0 };
            bytes[index] ^= 1;
            fs::write(&path, bytes).unwrap();
            scene.rejected(Outcome::Verify, name);
        }
    }

    #[test]
    fn 檔案超過大小限制時不安裝() {
        for (name, limit) in [(MANIFEST, MAX_MANIFEST), (SIGNATURE, MAX_SIGNATURE)] {
            let scene = Scene::new();
            let path = scene.temp.update_dir().join(name);
            fs::write(path, vec![b'a'; limit as usize + 1]).unwrap();
            scene.rejected(Outcome::Verify, name);
        }
    }

    #[test]
    fn 缺少檔案時不安裝() {
        for name in [MANIFEST, SIGNATURE, SETUP] {
            let scene = Scene::new();
            fs::remove_file(scene.temp.update_dir().join(name)).unwrap();
            scene.rejected(Outcome::Failed, name);
        }
    }

    #[test]
    fn 版本不符合時不安裝() {
        let mut scene = Scene::new();
        scene.args.version = "9.8.8".into();
        scene.rejected(Outcome::Verify, "要求的版本不同");
        for current in ["9.8.7", "9.9.0"] {
            let mut scene = Scene::new();
            scene.context.current = current.into();
            scene.rejected(Outcome::Verify, current);
        }
    }

    #[test]
    fn 程式不在更新資料夾時不安裝() {
        let mut scene = Scene::new();
        scene.context.exe = Some(scene.temp.base().join(UPDATER));
        scene.rejected(Outcome::Failed, "上一層資料夾");
        let mut scene = Scene::new();
        scene.context.exe = None;
        scene.rejected(Outcome::Failed, "不知道目前的程式");
    }

    #[test]
    fn 無法接手資料夾時不安裝() {
        let mut scene = Scene::new();
        scene.lock = File::open(format!("{TESTDATA}/keys.txt")).unwrap();
        // 原本的鎖定在替換時已經釋放。
        scene.rejected(Outcome::Failed, "其他檔案");

        let mut scene = Scene::new();
        scene.context.place = None;
        scene.rejected(Outcome::Failed, "沒有系統資料夾");
    }

    #[test]
    fn 等待逾時時不安裝也不重新開啟() {
        let mut scene = Scene::new();
        scene.fake.waits = false;
        let (code, fake, temp) = scene.run();
        assert_eq!(code, 1);
        assert!(fake.installed.is_empty());
        assert!(fake.reopened.is_empty());
        for name in [MANIFEST, SIGNATURE, SETUP, UPDATER] {
            assert!(temp.update_dir().join(name).is_file(), "{name}");
        }
        assert!(matches!(temp.place().clean(), Ok(Cleaned::Gone)));
    }

    #[test]
    fn 可以取得安裝檔的結束代碼() {
        let directory = windows_directory().unwrap();
        let whoami = directory.join("System32").join("whoami.exe");
        assert_eq!(run_setup(&whoami, &[], &directory), Outcome::Exit(0));
        assert!(matches!(
            run_setup(&whoami, &["/不存在的參數"], &directory),
            Outcome::Exit(code) if code != 0
        ));
        let temp = Temp::new();
        assert_eq!(
            run_setup(&temp.0.join("setup.exe"), &[], &directory),
            Outcome::Start(2)
        );
        assert_eq!(start_failure(1223), Outcome::Declined);
        assert_eq!(start_failure(5), Outcome::Start(5));
    }

    #[test]
    fn 無法重新開啟時傳回_false() {
        let temp = Temp::new();
        assert!(!reopen_app(&temp.0.join(APP_NAME), Outcome::Failed));
    }

    #[test]
    fn 複製更新程式並啟動() {
        let temp = Temp::new();
        let folder = temp.place().create().unwrap();
        // 以立即結束的系統程式代替 `Dew.exe`。它不認得參數，不會做任何事。
        let source = windows_directory()
            .unwrap()
            .join("System32")
            .join("whoami.exe");
        let mut child = start_updater(&folder, &source, "9.8.7", Scope::CurrentUser).unwrap();
        child.wait().unwrap();
        assert_eq!(
            fs::read(folder.path(UPDATER)).unwrap(),
            fs::read(&source).unwrap()
        );
        // 更新程式已經存在時失敗，資料夾交還給呼叫的人。
        let error = launch(folder, "9.8.7", Scope::CurrentUser).unwrap_err();
        assert_eq!(error.error.kind(), io::ErrorKind::AlreadyExists);
        assert!(temp.update_dir().join(UPDATER).is_file());
        drop(error);
    }

    /// 以目前的測試程式啟動子行程，只執行子行程的測試。
    fn test_child(role: &str, base: &Path) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", CHILD_TEST, "--test-threads=1"])
            .env(ROLE, role)
            .env("DEW_UPDATER_TEST_BASE", base)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    fn wait_until(mut done: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30) {
            if done() {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[test]
    // 下一層的子行程要在這個子行程結束之後繼續執行，所以不能等待它。它以檔案回報結束。
    #[allow(clippy::zombie_processes)]
    fn 繼承測試的子行程() {
        let Ok(role) = std::env::var(ROLE) else {
            return;
        };
        let base = PathBuf::from(std::env::var_os("DEW_UPDATER_TEST_BASE").unwrap());
        let flag = |name: &str| base.with_file_name(name);
        if let Some(handles) = role.strip_prefix("updater ") {
            let (parent, lock) = handles.split_once(' ').unwrap();
            let held = take_handles(parent.parse().unwrap(), lock.parse().unwrap()).unwrap();
            let (parent_process, lock) = held;
            // 正式流程以同一個 handle 接手資料夾。
            let adopted = Place::at(&base).adopt(lock).unwrap();
            fs::write(flag("taken"), "").unwrap();
            assert!(wait_until(|| flag("continue").exists()));
            // 取消繼承之後啟動的下一層子行程。
            test_child("grandchild", &base).spawn().unwrap();
            assert!(wait_until(|| flag("grandchild-ready").exists()));
            drop((parent_process, adopted));
        } else {
            fs::write(flag("grandchild-ready"), "").unwrap();
            assert!(wait_until(|| flag("stop").exists()));
            fs::write(flag("grandchild-done"), "").unwrap();
        }
    }

    #[test]
    fn 繼承的鎖定維持到子行程結束_而且不再往下繼承() {
        let temp = Temp::new();
        let place = temp.place();
        let folder = place.create().unwrap();
        let flag = |name: &str| temp.0.join(name);
        // SAFETY: 沒有參數。
        let current = unsafe { GetCurrentProcess() };
        let process = duplicate(current, PROCESS_SYNCHRONIZE.0).unwrap();
        let lock = duplicate_lock(&folder).unwrap();
        let role = format!(
            "updater {} {}",
            process.as_raw_handle() as isize,
            lock.as_raw_handle() as isize
        );
        let mut child = test_child(&role, &temp.base()).spawn().unwrap();
        drop((process, lock, folder));

        let taken = wait_until(|| flag("taken").exists());
        let busy = matches!(place.create(), Err(FolderError::Busy));
        fs::write(flag("continue"), "").unwrap();
        let status = child.wait().unwrap();
        // 下一層的子行程還在執行。其他測試同時啟動的程式可能短暫繼承複本，所以重試。
        let running = !flag("grandchild-done").exists();
        let released = wait_until(|| place.create().is_ok());
        fs::write(flag("stop"), "").unwrap();
        let stopped = wait_until(|| flag("grandchild-done").exists());

        assert!(taken && busy, "taken={taken} busy={busy}");
        assert!(status.success());
        assert!(
            running && released && stopped,
            "{running} {released} {stopped}"
        );
    }

    #[test]
    fn 無效的_handle_不接手() {
        let file = File::open(format!("{TESTDATA}/keys.txt")).unwrap();
        let valid = file.as_raw_handle() as isize;
        assert!(take_handles(0x7fff_fff0, valid).is_none());
        assert!(take_handles(valid, 0x7fff_fff0).is_none());
    }

    #[test]
    fn 等待行程結束() {
        // SAFETY: 沒有參數。
        let current = unsafe { GetCurrentProcess() };
        let own = duplicate(current, PROCESS_SYNCHRONIZE.0).unwrap();
        assert!(!wait_for(&own, 0));
        let directory = windows_directory().unwrap();
        let mut child = Command::new(directory.join("System32").join("whoami.exe"))
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let handle = duplicate(HANDLE(child.as_raw_handle()), PROCESS_SYNCHRONIZE.0).unwrap();
        assert!(wait_for(&handle, WAIT_DEW));
        child.wait().unwrap();
    }
}
