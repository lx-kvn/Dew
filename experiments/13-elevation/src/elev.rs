//! 實驗 13：提升權限的三種流程所需的程式。
//!
//! 這個檔案不畫任何畫面，只負責下列事情：
//! - 事件紀錄（`--log`）。
//! - 讀取目前程序的權限資訊（是否已提升、完整性等級）。
//! - 以 `runas` 啟動自己（流程 a、c 的整支程式重新啟動，流程 b 的寫檔程式）。
//! - 流程 b 的具名管道（UI 端接收，寫檔程式端傳送）。
//! - 證明權限的記號（檔案與登錄值），以及 `--cleanup`。
//! - 「開啟」按鈕的兩種啟動方式（直接、透過檔案總管）。
//!
//! 所有會寫入或刪除的位置都只有 `DewTest13` 這個測試名稱底下的記號，見 `marker_dir` 和 `REG_KEY`。

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::ProcessPrng;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::WindowsProgramming::GetUserNameW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, HSTRING, Interface, PCWSTR, PWSTR, w};

// ---------- 基本型別 ----------

/// 三種流程，見任務單 089 第 4 節。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flow {
    A,
    B,
    C,
}

impl Flow {
    pub fn letter(self) -> &'static str {
        match self {
            Flow::A => "a",
            Flow::B => "b",
            Flow::C => "c",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    User,
    Machine,
}

impl Scope {
    pub fn arg(self) -> &'static str {
        match self {
            Scope::User => "user",
            Scope::Machine => "machine",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Launch {
    Auto,
    Direct,
    Explorer,
}

impl Launch {
    pub fn name(self) -> &'static str {
        match self {
            Launch::Auto => "自動",
            Launch::Direct => "直接",
            Launch::Explorer => "透過檔案總管",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Launch::Auto => Launch::Direct,
            Launch::Direct => Launch::Explorer,
            Launch::Explorer => Launch::Auto,
        }
    }
}

/// 流程 b 按「是」之後，把安裝畫面拉回最前面的兩種做法，見任務單 089 第 11 節。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FgMode {
    /// 寫檔程式呼叫 `AllowSetForegroundWindow`，再傳 `fg` 給 UI，由 UI 自己呼叫 `SetForegroundWindow`。
    Handover,
    /// UI 把主視窗代碼傳給寫檔程式，由寫檔程式直接呼叫 `SetForegroundWindow`。
    Pull,
}

impl FgMode {
    pub fn name(self) -> &'static str {
        match self {
            FgMode::Handover => "交還",
            FgMode::Pull => "代拉",
        }
    }

    pub fn next(self) -> Self {
        match self {
            FgMode::Handover => FgMode::Pull,
            FgMode::Pull => FgMode::Handover,
        }
    }
}

// ---------- 流程 b 暫時置頂 ----------

/// 計時器代號：置頂之後 10 秒仍未取消時，由 `WM_TIMER` 取消。
pub const TOPMOST_TIMER: usize = 0xD013;

/// 目前主視窗是不是被本實驗暫時置頂。只在 UI 執行緒讀寫。
static TOPMOST_ACTIVE: AtomicBool = AtomicBool::new(false);

/// 在呼叫 `runas` 之前把主視窗暫時置頂，並啟動 10 秒的保險計時器。
/// 必須在 UI 執行緒呼叫。已經置頂時不重複處理。
pub fn topmost_on(hwnd: HWND) {
    if TOPMOST_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: hwnd 是本程式的視窗
    let r = unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
    match r {
        Ok(()) => {
            TOPMOST_ACTIVE.store(true, Ordering::Relaxed);
            ev("topmost-on", "成功");
            // SAFETY: 計時器掛在本視窗上，視窗銷毀時由系統清掉
            unsafe {
                SetTimer(Some(hwnd), TOPMOST_TIMER, 10_000, None);
            }
        }
        Err(e) => ev("topmost-on", &format!("失敗 {}", win32(&e))),
    }
}

/// 取消暫時置頂。只有目前是置頂狀態才會動作，所以先發生的原因會被記錄，之後的呼叫都不做事。
/// 必須在 UI 執行緒呼叫。
pub fn topmost_off(hwnd: HWND, reason: &str) {
    if !TOPMOST_ACTIVE.swap(false, Ordering::Relaxed) {
        return;
    }
    // SAFETY: hwnd 是本程式的視窗；視窗已經銷毀時 KillTimer 與 SetWindowPos 只會失敗
    let r = unsafe {
        let _ = KillTimer(Some(hwnd), TOPMOST_TIMER);
        SetWindowPos(
            hwnd,
            Some(HWND_NOTOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
    match r {
        Ok(()) => ev("topmost-off", &format!("{reason} 成功")),
        Err(e) => ev("topmost-off", &format!("{reason} 失敗 {}", win32(&e))),
    }
}

// ---------- 背景執行緒傳給視窗的訊息 ----------

/// 使用者在權限確認視窗按了「否」。
pub const WM_E_DENIED: u32 = WM_APP + 10;
/// 失敗。wParam 是錯誤碼，lParam 是種類：0 無法開始安裝、1 安裝未完成（管道提早關閉）、2 寫檔失敗或寫檔程式回報失敗。
pub const WM_E_FAIL: u32 = WM_APP + 11;
/// 流程 b：寫檔程式已連上管道，身分也核對過了。
pub const WM_E_STARTED: u32 = WM_APP + 12;
/// 流程 a、c：新的程式已經顯示視窗，原本的程式可以結束。
pub const WM_E_EXIT: u32 = WM_APP + 13;
/// 流程 b（交還）：寫檔程式送來 `fg`，UI 執行緒要呼叫 `SetForegroundWindow`。
pub const WM_E_FG: u32 = WM_APP + 14;

/// UI 執行緒收到 `WM_E_FG` 時呼叫：把主視窗拉回最前面，並記錄結果。
pub fn set_foreground_self(hwnd: HWND) {
    // SAFETY: hwnd 是本程式的視窗
    let ok = unsafe { SetForegroundWindow(hwnd) }.as_bool();
    log_set_fg("set-fg", ok);
    log_foreground_later(hwnd, "after-fix");
}

fn log_set_fg(event: &str, ok: bool) {
    if ok {
        ev(event, "成功");
    } else {
        // SAFETY: 沒有參數的系統呼叫
        let code = unsafe { GetLastError() }.0;
        ev(event, &format!("失敗 {code}"));
    }
}

fn post(hwnd: usize, msg: u32, wp: usize, lp: isize) {
    // SAFETY: 視窗已經關掉的話 PostMessage 只會失敗，不會出事
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as _)), msg, WPARAM(wp), LPARAM(lp));
    }
}

// ---------- 事件紀錄 ----------

static LOG: OnceLock<Option<PathBuf>> = OnceLock::new();
static ROLE: OnceLock<&'static str> = OnceLock::new();

pub fn init_log(path: Option<PathBuf>, role: &'static str) {
    let _ = LOG.set(path);
    let _ = ROLE.set(role);
}

fn unix_ms() -> u64 {
    // SAFETY: 沒有參數的系統呼叫
    let ft = unsafe { GetSystemTimePreciseAsFileTime() };
    let t = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    // FILETIME 從 1601 年起算，單位 100 ns；換成 1970 年起算的毫秒
    t.saturating_sub(116_444_736_000_000_000) / 10_000
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// 寫一行事件：`<系統毫秒> <自程式啟動起的毫秒> <pid> <角色> <事件> <細節>`。
pub fn ev(event: &str, detail: &str) {
    let Some(Some(path)) = LOG.get() else { return };
    let role = ROLE.get().copied().unwrap_or("ui");
    let line = format!(
        "{} {:.0} {} {role} {event} {detail}\n",
        unix_ms(),
        crate::ms_since_process_start(),
        std::process::id()
    );
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = f.write_all(line.as_bytes());
    }
}

fn result_text<T>(r: &Result<T, u32>) -> String {
    match r {
        Ok(_) => "成功".to_string(),
        Err(c) => c.to_string(),
    }
}

/// 把 `windows` 的錯誤轉回 Win32 錯誤碼；不是 Win32 格式的就原樣回傳 HRESULT 的數值。
fn win32(e: &windows::core::Error) -> u32 {
    let c = e.code().0 as u32;
    if c >> 16 == 0x8007 { c & 0xffff } else { c }
}

// ---------- 命令列中要傳給下一個程序的部分 ----------

pub struct Shared {
    pub flow: Flow,
    pub lock: bool,
    pub log: Option<PathBuf>,
    pub icon: Option<String>,
    pub dark: Option<bool>,
}

static SHARED: OnceLock<Shared> = OnceLock::new();

pub fn init_shared(s: Shared) {
    let _ = SHARED.set(s);
}

pub fn quote(s: &str) -> String {
    if !s.is_empty() && !s.contains([' ', '\t', '"']) {
        return s.to_string();
    }
    format!("\"{}\"", s.replace('"', "\\\""))
}

/// `--flow`、`--scope`、`--lock`、`--log`、`--icon`、`--dark` ／ `--light` 原樣傳下去。
pub fn child_args(scope: Scope) -> String {
    let Some(s) = SHARED.get() else {
        return String::new();
    };
    let mut v = vec![
        "--flow".to_string(),
        s.flow.letter().to_string(),
        "--scope".to_string(),
        scope.arg().to_string(),
    ];
    if s.lock {
        v.push("--lock".into());
    }
    if let Some(p) = &s.log {
        v.push("--log".into());
        v.push(quote(&p.to_string_lossy()));
    }
    if let Some(i) = &s.icon {
        v.push("--icon".into());
        v.push(quote(i));
    }
    match s.dark {
        Some(true) => v.push("--dark".into()),
        Some(false) => v.push("--light".into()),
        None => {}
    }
    v.join(" ")
}

fn forwarded_log_arg() -> String {
    match SHARED.get().and_then(|s| s.log.as_ref()) {
        Some(p) => format!(" --log {}", quote(&p.to_string_lossy())),
        None => String::new(),
    }
}

// ---------- 權限資訊 ----------

pub struct TokenInfo {
    pub elevated: bool,
    pub integrity: String,
}

pub fn token_info() -> TokenInfo {
    let mut info = TokenInfo {
        elevated: false,
        integrity: "未知".into(),
    };
    // SAFETY: 輸出參數都是本函式擁有的；權杖用完就關閉
    unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() {
            return info;
        }
        let mut el = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        if GetTokenInformation(
            tok,
            TokenElevation,
            Some(&mut el as *mut _ as _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok()
        {
            info.elevated = el.TokenIsElevated != 0;
        }
        let mut need = 0u32;
        let _ = GetTokenInformation(tok, TokenIntegrityLevel, None, 0, &mut need);
        if need > 0 {
            // 用 u64 配置，讓開頭的指標欄位有對齊
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            if GetTokenInformation(
                tok,
                TokenIntegrityLevel,
                Some(buf.as_mut_ptr() as _),
                need,
                &mut need,
            )
            .is_ok()
            {
                let tml = &*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
                let sid = tml.Label.Sid;
                let n = *GetSidSubAuthorityCount(sid) as u32;
                if n > 0 {
                    let rid = *GetSidSubAuthority(sid, n - 1);
                    info.integrity = match rid {
                        0x2000 => "Medium".into(),
                        0x3000 => "High".into(),
                        _ => format!("RID {rid}"),
                    };
                }
            }
        }
        let _ = CloseHandle(tok);
    }
    info
}

pub fn user_name() -> String {
    let mut buf = [0u16; 257];
    let mut n = buf.len() as u32;
    // SAFETY: 緩衝區和長度都是本函式擁有的
    let ok = unsafe { GetUserNameW(Some(PWSTR(buf.as_mut_ptr())), &mut n) }.is_ok();
    if ok {
        String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)])
    } else {
        "未知".into()
    }
}

pub fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    // SAFETY: 回傳的字串要用 CoTaskMemFree 釋放
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

pub fn local_app_data() -> String {
    known_folder(&FOLDERID_LocalAppData)
        .map_or("未知".into(), |p| p.to_string_lossy().into_owned())
}

pub fn exe_path() -> Option<String> {
    let mut buf = vec![0u16; 32768];
    // SAFETY: 緩衝區是本函式擁有的
    let n = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
    if n == 0 || n >= buf.len() {
        None
    } else {
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}

/// 啟動時記一行 `start`。
pub fn log_start(t: &TokenInfo) {
    ev(
        "start",
        &format!(
            "提升={} 完整性={} 使用者={} LocalAppData={}",
            if t.elevated { "是" } else { "否" },
            t.integrity,
            user_name(),
            local_app_data()
        ),
    );
}

pub fn message_box(text: &str) {
    // SAFETY: 一般 Win32 呼叫
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("Dew 實驗 13"),
            MB_OK | MB_SETFOREGROUND,
        );
    }
}

/// `--show-token`：顯示權限資訊就結束。
pub fn run_show_token() {
    let t = token_info();
    let text = format!(
        "是否已提升：{}\n完整性等級：{}\n使用者名稱：{}\nLocalAppData：{}",
        if t.elevated { "是" } else { "否" },
        t.integrity,
        user_name(),
        local_app_data()
    );
    message_box(&text);
}

// ---------- 以 runas 啟動 ----------

/// 以 `runas` 啟動自己。成功回傳處理程序的代碼（呼叫的人要關閉），失敗回傳錯誤碼。
/// `GetLastError` 為 0 或讀不到時，回傳的錯誤碼是 0，呼叫的人當成「其他啟動失敗」。
pub fn runas(hwnd: Option<HWND>, params: &str) -> Result<HANDLE, u32> {
    let Some(exe) = exe_path() else {
        return Err(ERROR_FILE_NOT_FOUND.0);
    };
    ev("shellexecute-call", &format!("runas {params}"));
    let file = HSTRING::from(exe.as_str());
    let params_w = HSTRING::from(params);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // NOASYNC：呼叫的執行緒會一直留著等待，不需要系統另開執行緒；
        // NO_UI：失敗時不要由系統跳出錯誤對話框，錯誤畫面由本程式自己畫
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: hwnd.unwrap_or_default(),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: info 與裡面的字串在呼叫期間都有效
    let r = unsafe { ShellExecuteExW(&mut info) };
    match r {
        Ok(()) => {
            ev("shellexecute-return", "成功");
            if let Some(h) = hwnd {
                log_foreground_later(h, "shellexecute-return");
            }
            Ok(info.hProcess)
        }
        Err(e) => {
            let code = win32(&e);
            ev("shellexecute-return", &code.to_string());
            Err(code)
        }
    }
}

/// 500 ms 後記下最上層的視窗是不是自己的主視窗。
pub fn log_foreground_later(hwnd: HWND, why: &'static str) {
    let h = hwnd.0 as usize;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        // SAFETY: 一般 Win32 呼叫
        let fg = unsafe { GetForegroundWindow() };
        ev(
            "foreground",
            &format!("{} ({why})", if fg.0 as usize == h { "是" } else { "否" }),
        );
    });
}

pub enum Relaunch {
    Ready,
    Denied,
    Failed(u32),
}

/// ERROR_CANCELLED：使用者在權限確認視窗按了「否」。
const USER_CANCELLED: u32 = 1223;

/// 流程 a、c：以 `runas` 重新啟動自己，然後等新程式設定事件，最多 10 秒。
/// `resume` 為真時，新程式略過拖曳頁，直接進入安裝中的畫面（流程 a）。
pub fn relaunch_blocking(hwnd: Option<HWND>, resume: bool, scope: Scope, ms: u32) -> Relaunch {
    let name = format!("Local\\DewExp13Ready-{}", std::process::id());
    // SAFETY: 一般 Win32 呼叫
    let event = match unsafe { CreateEventW(None, true, false, &HSTRING::from(name.as_str())) } {
        Ok(e) => e,
        Err(e) => return Relaunch::Failed(win32(&e)),
    };
    let params = format!(
        "{}--ready-event {name} --ms {ms} {}",
        if resume { "--resume-installing " } else { "" },
        child_args(scope)
    );
    let out = match runas(hwnd, &params) {
        Err(USER_CANCELLED) => Relaunch::Denied,
        Err(c) => Relaunch::Failed(c),
        Ok(proc) => {
            // SAFETY: event、proc 都是本函式擁有的有效代碼
            let w = unsafe { WaitForSingleObject(event, 10_000) };
            unsafe {
                let _ = CloseHandle(proc);
            }
            let ok = w == WAIT_OBJECT_0;
            ev("ready-wait-done", if ok { "已設定" } else { "逾時" });
            if ok {
                Relaunch::Ready
            } else {
                Relaunch::Failed(ERROR_TIMEOUT.0)
            }
        }
    };
    // SAFETY: 同上
    unsafe {
        let _ = CloseHandle(event);
    }
    out
}

/// 在背景執行緒做 `relaunch_blocking`，結果以訊息送回視窗。
pub fn start_relaunch(hwnd: HWND, resume: bool, scope: Scope, ms: u32) {
    let h = hwnd.0 as usize;
    std::thread::spawn(move || {
        // ShellExecuteEx 要求呼叫的執行緒已初始化 COM
        // SAFETY: 本執行緒的第一次初始化
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        match relaunch_blocking(Some(HWND(h as _)), resume, scope, ms) {
            Relaunch::Ready => post(h, WM_E_EXIT, 0, 0),
            Relaunch::Denied => post(h, WM_E_DENIED, 0, 0),
            Relaunch::Failed(c) => post(h, WM_E_FAIL, c as usize, 0),
        }
    });
}

/// 新的程式第一次顯示視窗後呼叫：設定事件，並在 500 ms 後記錄視窗是不是在最上層。
pub fn on_first_shown(hwnd: HWND, ready_event: Option<&str>) {
    let Some(name) = ready_event else { return };
    // SAFETY: 一般 Win32 呼叫
    unsafe {
        match OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(name)) {
            Ok(e) => {
                let _ = SetEvent(e);
                let _ = CloseHandle(e);
                ev("ready-set", name);
            }
            Err(e) => ev("ready-set", &format!("失敗 {}", win32(&e))),
        }
    }
    log_foreground_later(hwnd, "first-shown");
}

// ---------- 流程 b：具名管道 ----------

fn random_hex() -> String {
    let mut b = [0u8; 8];
    // SAFETY: 緩衝區是本函式擁有的
    unsafe {
        let _ = ProcessPrng(&mut b);
    }
    format!("{:016x}", u64::from_le_bytes(b))
}

static FIRST_PROGRESS: AtomicBool = AtomicBool::new(false);

/// 收到進度時呼叫，第一次才記錄。
pub fn note_progress() {
    if !FIRST_PROGRESS.swap(true, Ordering::Relaxed) {
        ev("first-progress", "");
    }
}

fn io_pending(e: &windows::core::Error) -> bool {
    win32(e) == ERROR_IO_PENDING.0
}

/// 以重疊 I/O 讀一次。EOF 或錯誤回傳 `None`。
fn read_some(pipe: HANDLE, event: HANDLE, buf: &mut [u8]) -> Option<usize> {
    let mut ov = OVERLAPPED {
        hEvent: event,
        ..Default::default()
    };
    let mut n = 0u32;
    // SAFETY: ov、buf、n 在 I/O 完成前都不會被移動或釋放（pending 時在下面等到完成）
    unsafe {
        let _ = ResetEvent(event);
        match ReadFile(pipe, Some(buf), Some(&mut n), Some(&mut ov)) {
            Ok(()) => {}
            Err(e) if io_pending(&e) => {
                GetOverlappedResult(pipe, &ov, &mut n, true).ok()?;
            }
            Err(_) => return None,
        }
    }
    if n == 0 { None } else { Some(n as usize) }
}

/// 流程 b：建立管道，以 `runas` 啟動寫檔程式，核對身分後接收進度。
pub fn start_worker(hwnd: HWND, scope: Scope, ms: u32, fg: FgMode) {
    let h = hwnd.0 as usize;
    std::thread::spawn(move || {
        // SAFETY: 本執行緒的第一次初始化
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        worker_session(h, scope, ms, fg);
    });
}

fn worker_session(h: usize, scope: Scope, ms: u32, fg: FgMode) {
    let my_pid = std::process::id();
    let name = format!("\\\\.\\pipe\\DewExp13-{my_pid}-{}", random_hex());
    // SAFETY: 一般 Win32 呼叫；管道只允許一個執行個體，而且只收不送
    let pipe = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(name.as_str()),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            4096,
            0,
            None,
        )
    };
    if pipe.is_invalid() {
        let code = windows::core::Error::from_thread();
        post(h, WM_E_FAIL, win32(&code) as usize, 0);
        return;
    }
    // SAFETY: 事件是本執行緒擁有的
    let event = match unsafe { CreateEventW(None, true, false, None) } {
        Ok(e) => e,
        Err(e) => {
            post(h, WM_E_FAIL, win32(&e) as usize, 0);
            unsafe {
                let _ = CloseHandle(pipe);
            }
            return;
        }
    };
    // 代拉：把主視窗代碼（十進位）傳給寫檔程式
    let hwnd_arg = match fg {
        FgMode::Pull => format!("--ui-hwnd {h} "),
        FgMode::Handover => String::new(),
    };
    let params = format!(
        "--worker {} {my_pid} {hwnd_arg}--ms {ms} {}",
        quote(&name),
        child_args(scope)
    );
    let proc = match runas(Some(HWND(h as _)), &params) {
        Ok(p) => p,
        Err(USER_CANCELLED) => {
            post(h, WM_E_DENIED, 0, 0);
            close_all(&[pipe, event]);
            return;
        }
        Err(c) => {
            post(h, WM_E_FAIL, c as usize, 0);
            close_all(&[pipe, event]);
            return;
        }
    };
    // SAFETY: proc 是剛拿到的有效代碼
    let proc_pid = unsafe { GetProcessId(proc) };
    unsafe {
        let _ = CloseHandle(proc);
    }

    match accept(pipe, event) {
        Ok(()) => {}
        Err(c) => {
            post(h, WM_E_FAIL, c as usize, 0);
            close_all(&[pipe, event]);
            return;
        }
    }
    let mut client = 0u32;
    // SAFETY: client 是本函式擁有的
    let got = unsafe { GetNamedPipeClientProcessId(pipe, &mut client) };
    ev("pipe-connected", &client.to_string());
    let matched = got.is_ok() && client == proc_pid;
    ev("pid-match", if matched { "是" } else { "否" });
    if !matched {
        // SAFETY: 中斷這個連線
        unsafe {
            let _ = DisconnectNamedPipe(pipe);
        }
        post(h, WM_E_FAIL, ERROR_ACCESS_DENIED.0 as usize, 0);
        close_all(&[pipe, event]);
        return;
    }
    post(h, WM_E_STARTED, 0, 0);

    let mut pending = Vec::<u8>::new();
    let mut buf = [0u8; 512];
    let mut seen_progress = false;
    loop {
        let Some(n) = read_some(pipe, event, &mut buf) else {
            // 在收到 ok 或 err 之前管道就關閉了
            post(h, WM_E_FAIL, 0, 1);
            break;
        };
        pending.extend_from_slice(&buf[..n]);
        let mut finished = false;
        while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = pending.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line).trim().to_string();
            if let Some(p) = line.strip_prefix("p ") {
                note_progress();
                // 代拉：第一個 p 表示寫檔程式已經拉過了，500 ms 後再看一次前景
                if fg == FgMode::Pull && !seen_progress {
                    log_foreground_later(HWND(h as _), "after-fix");
                }
                seen_progress = true;
                let v = p.trim().parse::<usize>().unwrap_or(0).min(1000);
                post(h, crate::WM_PROGRESS, v, 0);
            } else if line == "fg" {
                // 不能在這個背景執行緒呼叫 SetForegroundWindow，交給 UI 執行緒
                post(h, WM_E_FG, 0, 0);
            } else if line == "ok" {
                ev("done", "");
                post(h, crate::WM_DONE, 0, 0);
                finished = true;
            } else if let Some(rest) = line.strip_prefix("err ") {
                let code = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0);
                ev("worker-err", rest);
                post(h, WM_E_FAIL, code, 2);
                finished = true;
            }
        }
        if finished {
            break;
        }
    }
    close_all(&[pipe, event]);
}

fn close_all(hs: &[HANDLE]) {
    for h in hs {
        // SAFETY: 都是呼叫端擁有的有效代碼
        unsafe {
            let _ = CloseHandle(*h);
        }
    }
}

/// 等寫檔程式連上管道，最多 30 秒。
fn accept(pipe: HANDLE, event: HANDLE) -> Result<(), u32> {
    let mut ov = OVERLAPPED {
        hEvent: event,
        ..Default::default()
    };
    // SAFETY: ov 在連線完成或取消之前都有效
    unsafe {
        let _ = ResetEvent(event);
        match ConnectNamedPipe(pipe, Some(&mut ov)) {
            Ok(()) => Ok(()),
            Err(e) if win32(&e) == ERROR_PIPE_CONNECTED.0 => Ok(()),
            Err(e) if io_pending(&e) => {
                if WaitForSingleObject(event, 30_000) == WAIT_OBJECT_0 {
                    Ok(())
                } else {
                    let _ = CancelIoEx(pipe, Some(&ov));
                    // 等取消完成，ov 才能放掉
                    let mut n = 0u32;
                    let _ = GetOverlappedResult(pipe, &ov, &mut n, true);
                    Err(ERROR_TIMEOUT.0)
                }
            }
            Err(e) => Err(win32(&e)),
        }
    }
}

fn send_line(pipe: HANDLE, line: &str) -> bool {
    let mut n = 0u32;
    // SAFETY: 同步寫入，緩衝區在呼叫期間有效
    unsafe { WriteFile(pipe, Some(line.as_bytes()), Some(&mut n), None) }.is_ok()
}

/// `--worker <管道名稱> <UI 的 pid>`：寫記號，透過管道回報進度。沒有視窗。
///
/// `ui_hwnd` 有值表示「代拉」：核對完 UI 的 pid 之後，在寫記號之前直接把 UI 的主視窗拉到最前面。
/// 沒有值表示「交還」：改為允許 UI 設定前景，並傳 `fg` 給 UI。
pub fn run_worker(pipe_name: &str, ui_pid: u32, ui_hwnd: Option<usize>, scope: Scope, ms: u32) {
    let name = HSTRING::from(pipe_name);
    let mut pipe = None;
    for _ in 0..50 {
        // SAFETY: 一般 Win32 呼叫
        let r = unsafe {
            CreateFileW(
                &name,
                GENERIC_WRITE.0,
                FILE_SHARE_MODE(0),
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        match r {
            Ok(h) => {
                pipe = Some(h);
                break;
            }
            Err(e) => {
                ev("pipe-open", &format!("失敗 {}", win32(&e)));
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
    let Some(pipe) = pipe else { return };
    // 管道另一端必須是啟動自己的那個 UI，不是別的程式搶先建立的同名管道
    let mut server = 0u32;
    // SAFETY: server 是本函式擁有的
    let ok = unsafe { GetNamedPipeServerProcessId(pipe, &mut server) }.is_ok() && server == ui_pid;
    if !ok {
        ev("server-pid", &format!("不符 {server}"));
        close_all(&[pipe]);
        return;
    }
    match ui_hwnd {
        Some(h) => {
            // SAFETY: 視窗代碼無效時只會失敗
            let ok = unsafe { SetForegroundWindow(HWND(h as _)) }.as_bool();
            log_set_fg("set-fg-remote", ok);
        }
        None => {
            // SAFETY: 一般 Win32 呼叫
            match unsafe { AllowSetForegroundWindow(ui_pid) } {
                Ok(()) => ev("allow-fg", "成功"),
                Err(e) => ev("allow-fg", &win32(&e).to_string()),
            }
            let _ = send_line(pipe, "fg\n");
        }
    }
    if let Err(code) = write_marker(scope) {
        let _ = send_line(pipe, &format!("err {code} marker\n"));
        close_all(&[pipe]);
        return;
    }
    let steps = (ms / 30).max(1);
    for i in 1..=steps {
        std::thread::sleep(std::time::Duration::from_millis((ms / steps) as u64));
        if !send_line(pipe, &format!("p {}\n", i * 1000 / steps)) {
            close_all(&[pipe]);
            return;
        }
    }
    let _ = send_line(pipe, "ok\n");
    close_all(&[pipe]);
}

// ---------- 記號 ----------

const MARKER_DIR: &str = "DewTest13";
const MARKER_FILE: &str = "marker.txt";
const REG_KEY: &str = "Software\\DewTest13";

fn scope_tag(scope: Scope) -> &'static str {
    match scope {
        Scope::User => "user",
        Scope::Machine => "machine",
    }
}

/// 記號所在的資料夾。取不到系統資料夾時回傳 `None`，不退回相對路徑。
fn marker_dir(scope: Scope) -> Option<PathBuf> {
    match scope {
        Scope::Machine => known_folder(&FOLDERID_ProgramFiles).map(|p| p.join(MARKER_DIR)),
        Scope::User => {
            known_folder(&FOLDERID_LocalAppData).map(|p| p.join("Programs").join(MARKER_DIR))
        }
    }
}

fn reg_root(scope: Scope) -> HKEY {
    match scope {
        Scope::Machine => HKEY_LOCAL_MACHINE,
        Scope::User => HKEY_CURRENT_USER,
    }
}

fn io_code(e: &std::io::Error) -> u32 {
    e.raw_os_error().map_or(1, |c| c as u32)
}

fn write_file_marker(scope: Scope, value: &str) -> Result<(), u32> {
    let dir = marker_dir(scope).ok_or(ERROR_PATH_NOT_FOUND.0)?;
    std::fs::create_dir_all(&dir).map_err(|e| io_code(&e))?;
    std::fs::write(dir.join(MARKER_FILE), format!("{value}\n")).map_err(|e| io_code(&e))
}

fn write_reg_marker(scope: Scope, value: &str) -> Result<(), u32> {
    let mut key = HKEY::default();
    // SAFETY: key 是本函式擁有的；機碼用完就關閉
    unsafe {
        let r = RegCreateKeyExW(
            reg_root(scope),
            &HSTRING::from(REG_KEY),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            None,
            &mut key,
            None,
        );
        if r != ERROR_SUCCESS {
            return Err(r.0);
        }
        let data: Vec<u8> = value
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let r = RegSetValueExW(key, w!("Marker"), None, REG_SZ, Some(&data));
        let _ = RegCloseKey(key);
        if r != ERROR_SUCCESS {
            return Err(r.0);
        }
    }
    Ok(())
}

/// 寫下證明權限的記號（檔案與登錄值）。兩個位置都成功才算成功。
pub fn write_marker(scope: Scope) -> Result<(), u32> {
    let value = now_secs().to_string();
    let tag = scope_tag(scope);
    let f = write_file_marker(scope, &value);
    ev("marker", &format!("file-{tag} {}", result_text(&f)));
    f?;
    let r = write_reg_marker(scope, &value);
    ev("marker", &format!("registry-{tag} {}", result_text(&r)));
    r
}

// ---------- --cleanup ----------

enum Outcome {
    Deleted,
    Missing,
    Failed(u32),
}

fn outcome_line(o: Outcome, label: &str) -> String {
    match o {
        Outcome::Deleted => format!("已刪除 {label}"),
        Outcome::Missing => format!("不存在 {label}"),
        Outcome::Failed(c) => format!("失敗 {label} {c}"),
    }
}

fn delete_marker_file(scope: Scope) -> Outcome {
    let Some(dir) = marker_dir(scope) else {
        return Outcome::Failed(ERROR_PATH_NOT_FOUND.0);
    };
    // 只刪 marker.txt 這個檔名
    match std::fs::remove_file(dir.join(MARKER_FILE)) {
        Ok(()) => Outcome::Deleted,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Outcome::Missing,
        Err(e) => Outcome::Failed(io_code(&e)),
    }
}

fn delete_marker_dir(scope: Scope) -> Outcome {
    let Some(dir) = marker_dir(scope) else {
        return Outcome::Failed(ERROR_PATH_NOT_FOUND.0);
    };
    // RemoveDirectoryW 只會刪空資料夾，裡面還有東西時會失敗，不改用遞迴刪除
    // SAFETY: 一般 Win32 呼叫
    match unsafe { RemoveDirectoryW(&HSTRING::from(dir.as_os_str())) } {
        Ok(()) => Outcome::Deleted,
        Err(e) => match win32(&e) {
            c if c == ERROR_FILE_NOT_FOUND.0 || c == ERROR_PATH_NOT_FOUND.0 => Outcome::Missing,
            c => Outcome::Failed(c),
        },
    }
}

fn delete_marker_key(scope: Scope) -> Outcome {
    // SAFETY: 一般 Win32 呼叫；機碼裡有子機碼時會失敗，不改用遞迴刪除
    let r = unsafe {
        RegDeleteKeyExW(
            reg_root(scope),
            &HSTRING::from(REG_KEY),
            KEY_WOW64_64KEY.0,
            None,
        )
    };
    match r {
        ERROR_SUCCESS => Outcome::Deleted,
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Outcome::Missing,
        e => Outcome::Failed(e.0),
    }
}

/// 整台電腦的記號（檔案、資料夾或機碼）是不是有任何一個還在。
fn machine_marker_exists() -> bool {
    let dir = marker_dir(Scope::Machine).is_some_and(|d| d.exists());
    let mut key = HKEY::default();
    // SAFETY: key 是本函式擁有的
    let reg = unsafe {
        let r = RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(REG_KEY),
            None,
            KEY_READ | KEY_WOW64_64KEY,
            &mut key,
        );
        if r == ERROR_SUCCESS {
            let _ = RegCloseKey(key);
        }
        r == ERROR_SUCCESS
    };
    dir || reg
}

fn report(lines: &mut Vec<String>, line: String) {
    // 視窗程式沒有主控台，寫不出去也沒關係
    let _ = writeln!(std::io::stdout(), "{line}");
    ev("result", &line);
    lines.push(line);
}

/// `--cleanup`：刪除本實驗寫過的記號，不開視窗。
pub fn run_cleanup() {
    let t = token_info();
    let mut lines = Vec::new();
    // 自己沒有提升而且整台電腦的記號還在：整台電腦那一半交給提升後的新程序處理
    let elevate = !t.elevated && machine_marker_exists();
    let label = |scope: Scope, what: &str| match (scope, what) {
        (Scope::User, "file") => "%LOCALAPPDATA%\\Programs\\DewTest13\\marker.txt",
        (Scope::Machine, "file") => "%ProgramFiles%\\DewTest13\\marker.txt",
        (Scope::User, "dir") => "%LOCALAPPDATA%\\Programs\\DewTest13",
        (Scope::Machine, "dir") => "%ProgramFiles%\\DewTest13",
        (Scope::User, _) => "HKCU\\Software\\DewTest13",
        (Scope::Machine, _) => "HKLM\\Software\\DewTest13",
    };
    for what in ["file", "dir", "key"] {
        for scope in [Scope::User, Scope::Machine] {
            if scope == Scope::Machine && elevate {
                continue;
            }
            let o = match what {
                "file" => delete_marker_file(scope),
                "dir" => delete_marker_dir(scope),
                _ => delete_marker_key(scope),
            };
            report(&mut lines, outcome_line(o, label(scope, what)));
        }
    }
    if elevate {
        let params = format!("--cleanup{}", forwarded_log_arg());
        match runas(None, &params) {
            Ok(proc) => {
                // SAFETY: proc 是剛拿到的有效代碼
                unsafe {
                    let _ = WaitForSingleObject(proc, 120_000);
                    let _ = CloseHandle(proc);
                }
                report(
                    &mut lines,
                    "Program Files 與 HKLM 的記號由系統管理員身分的程序處理".into(),
                );
            }
            Err(USER_CANCELLED) => {
                report(&mut lines, "未清除 Program Files 與 HKLM 的記號".into());
            }
            Err(c) => {
                report(
                    &mut lines,
                    format!("未清除 Program Files 與 HKLM 的記號，錯誤代碼 {c}"),
                );
            }
        }
    }
    message_box(&lines.join("\n"));
}

// ---------- 「開啟」按鈕 ----------

/// 直接以目前的權限啟動自己並加上 `--show-token`。回傳 HRESULT 或 Win32 錯誤碼。
pub fn launch_direct() -> Result<(), u32> {
    let exe = exe_path().ok_or(ERROR_FILE_NOT_FOUND.0)?;
    let file = HSTRING::from(exe.as_str());
    let params = HSTRING::from(format!("--show-token{}", forwarded_log_arg()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: info 與裡面的字串在呼叫期間都有效
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| win32(&e))
}

/// 透過檔案總管啟動，新程式會以檔案總管的權限（未提升）執行。回傳 HRESULT 的數值。
pub fn launch_via_explorer() -> Result<(), u32> {
    let exe = exe_path().ok_or(0x8007_0002u32)?;
    let args = format!("--show-token{}", forwarded_log_arg());
    inner_explorer(&exe, &args).map_err(|e| e.code().0 as u32)
}

fn inner_explorer(exe: &str, args: &str) -> windows::core::Result<()> {
    // SAFETY: 一般 COM 呼叫，物件都是本函式取得、離開時自動釋放
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let loc = VARIANT::from(0i32); // CSIDL_DESKTOP
        let empty = VARIANT::default();
        let mut hwnd = 0i32;
        let disp = windows.FindWindowSW(&loc, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
        let sp: IServiceProvider = disp.cast()?;
        let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser)?;
        let view = browser.QueryActiveShellView()?;
        let bg: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
        let folder_view: IShellFolderViewDual = bg.cast()?;
        let app = folder_view.Application()?;
        let shell: IShellDispatch2 = app.cast()?;
        shell.ShellExecute(
            &BSTR::from(exe),
            &VARIANT::from(args),
            &VARIANT::default(),
            &VARIANT::default(),
            &VARIANT::from(SW_SHOWNORMAL.0),
        )
    }
}
