//! 實驗 17：比較請其他程式結束的幾種方法。
//!
//! `close17 <輸出資料夾>` 是測試程式。它把自己複製成各種測試 App，分別開啟，再用每一種方法結束。
//! 每個 App 都是獨立的檔案，只會結束由這支程式開啟的行程。
//! 檔名是 `app-<種類>-<方法>.exe` 時，這支程式就是測試 App。

use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RestartManager::*;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, TerminateProcess,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

/// (代號, 說明)
const KINDS: [(&str, &str); 10] = [
    ("window", "一般視窗"),
    ("slow", "一般視窗，收到關閉後花 3 秒存檔"),
    ("ask", "關閉時詢問是否儲存，不處理結束工作階段的訊息"),
    ("askend", "關閉時詢問是否儲存，也拒絕結束工作階段"),
    ("tray", "按關閉只會隱藏，不處理結束工作階段的訊息"),
    ("trayend", "按關閉只會隱藏，收到結束工作階段時結束"),
    ("hiddenwin", "只有隱藏的視窗"),
    ("nowin", "沒有視窗"),
    ("console", "主控台程式"),
    ("hung", "視窗沒有回應"),
];
const METHODS: [&str; 7] = ["close", "rm", "rm10", "rmforce", "kill", "rmpid", "rmtwice"];
/// `rm10` 等多久之後取消。
const CANCEL: Duration = Duration::from_secs(10);
/// 每個方法最多觀察多久。
const LIMIT: Duration = Duration::from_secs(45);

fn main() {
    let exe = std::env::current_exe().unwrap();
    let stem = exe.file_stem().unwrap().to_str().unwrap().to_string();
    let mut part = stem.split('-');
    if part.next() == Some("app") {
        app(part.next().unwrap());
        return;
    }
    let out = PathBuf::from(std::env::args().nth(1).expect("要指定輸出資料夾"));
    std::fs::create_dir_all(&out).unwrap();
    let only = std::env::args().nth(2);
    let picked = |m: &str| only.as_deref().is_none_or(|o| o == m);
    // 第三個參數只測試一種 App，`noconsole` 是主控台程式以外的全部。
    let only_kind = std::env::args().nth(3);
    let file = |kind: &str, method: &str| out.join(format!("app-{kind}-{method}.exe"));
    // 全部寫好之後才開始執行，避免寫入和執行互相影響。
    let kinds = || {
        KINDS.iter().filter(|k| match only_kind.as_deref() {
            Some("noconsole") => k.0 != "console",
            Some(o) => o == k.0,
            None => true,
        })
    };
    let all = || kinds().flat_map(|k| METHODS.iter().map(move |m| (k.0, k.1, *m)));
    for (kind, _, method) in all().filter(|j| picked(j.2)) {
        copy_app(&exe, &file(kind, method), kind);
    }
    let jobs: Vec<_> = all()
        .filter(|j| picked(j.2))
        .map(|(kind, about, method)| {
            let path = file(kind, method);
            let job = std::thread::spawn(move || run(&path, kind, method));
            (kind, about, method, job)
        })
        .collect();
    println!("| App | 說明 | 方法 | 結束的時間 | 備註 |\n|---|---|---|---|---|");
    for (kind, about, method, job) in jobs {
        let (time, note) = job.join().unwrap();
        let time = time.map_or("沒有結束".into(), |t| {
            format!("{:.2} 秒", t.as_secs_f32())
        });
        println!("| {kind} | {about} | {method} | {time} | {note} |");
    }
}

/// 複製成測試 App。主控台以外的種類改成視窗程式，否則 Restart Manager 會把它們當成主控台程式。
fn copy_app(exe: &Path, to: &Path, kind: &str) {
    let mut data = std::fs::read(exe).unwrap();
    let pe = u32::from_le_bytes(data[0x3c..0x40].try_into().unwrap()) as usize;
    if kind != "console" {
        data[pe + 0x5c] = 2; // IMAGE_SUBSYSTEM_WINDOWS_GUI
    }
    std::fs::write(to, data).unwrap();
}

/// 開啟測試 App，再用指定的方法結束。回傳結束花的時間和備註。
fn run(path: &Path, kind: &str, method: &str) -> (Option<Duration>, String) {
    let mut cmd = Command::new(path);
    if kind == "console" {
        // 設定 CLOSE17_SHARE 時，測試 App 和這支程式共用主控台。
        if std::env::var_os("CLOSE17_SHARE").is_none() {
            cmd.creation_flags(0x0800_0000);
        } // CREATE_NO_WINDOW：有主控台，但是不顯示視窗
    } else {
        cmd.creation_flags(0x0000_0008); // DETACHED_PROCESS
    }
    // 剛寫好的檔案可能還在被防毒軟體檢查，所以失敗時重試。
    let mut tries = 0;
    let mut child = loop {
        match cmd.spawn() {
            Ok(c) => break c,
            Err(_) if tries < 50 => tries += 1,
            Err(e) => panic!("{}：{e}", path.display()),
        }
        sleep(Duration::from_millis(100));
    };
    sleep(Duration::from_secs(2));
    let start = Instant::now();
    let (tx, rx) = mpsc::channel();
    match method {
        "close" => {
            let n = close_windows(child.id());
            let _ = tx.send(format!("傳給 {n} 個視窗"));
        }
        "rm" | "rm10" | "rmforce" => {
            let p = path.to_path_buf();
            let (force, cancel) = (method == "rmforce", method == "rm10");
            std::thread::spawn(move || {
                let r = restart_manager(&p, force, cancel);
                let _ = tx.send(format!(
                    "{r}，{:.2} 秒後返回",
                    start.elapsed().as_secs_f32()
                ));
            });
        }
        "rmpid" => {
            let pid = child.id();
            std::thread::spawn(move || {
                let r = by_process(pid);
                let _ = tx.send(format!(
                    "{r}，{:.2} 秒後返回",
                    start.elapsed().as_secs_f32()
                ));
            });
        }
        // 第一次還沒返回時，在 5 秒後再要求一次。
        "rmtwice" => {
            let pid = child.id();
            std::thread::spawn(move || {
                let first = std::thread::spawn(move || {
                    let r = by_process(pid);
                    format!("第一次：{r}，{:.2} 秒", start.elapsed().as_secs_f32())
                });
                sleep(Duration::from_secs(5));
                let r = by_process(pid);
                let second = format!("第二次：{r}，{:.2} 秒", start.elapsed().as_secs_f32());
                let _ = tx.send(format!("{}；{second}", first.join().unwrap()));
            });
        }
        _ => {
            // SAFETY: 行程由這支程式開啟，handle 在 child 存在期間有效。
            let r = unsafe { TerminateProcess(HANDLE(child.as_raw_handle()), 1) };
            let _ = tx.send(format!("{r:?}"));
        }
    }
    let time = wait(&mut child, start);
    let mut note = rx
        .recv_timeout(Duration::from_secs(5))
        .unwrap_or("方法沒有返回".into());
    if time.is_none() {
        let n = windows_of(child.id())
            .iter()
            .filter(|h| visible(**h))
            .count();
        note += &format!("，剩下 {n} 個看得見的視窗");
        let _ = child.kill();
    }
    let _ = child.wait();
    (time, note)
}

fn wait(child: &mut Child, start: Instant) -> Option<Duration> {
    while start.elapsed() < LIMIT {
        if child.try_wait().unwrap().is_some() {
            return Some(start.elapsed());
        }
        sleep(Duration::from_millis(10));
    }
    None
}

fn visible(h: isize) -> bool {
    // SAFETY: 視窗不存在時傳回 false。
    unsafe { IsWindowVisible(HWND(h as *mut _)).as_bool() }
}

/// 這個行程的所有最上層視窗，包括隱藏的視窗。
fn windows_of(pid: u32) -> Vec<isize> {
    extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: l 是呼叫端的 Vec，EnumWindows 返回之前一直有效。
        let v = unsafe { &mut *(l.0 as *mut (u32, Vec<isize>)) };
        let mut pid = 0;
        // SAFETY: pid 是區域變數。
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if pid == v.0 {
            v.1.push(h.0 as isize);
        }
        true.into()
    }
    let mut v = (pid, Vec::new());
    // SAFETY: each 只在這次呼叫期間使用 v。
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut v as isize)) };
    v.1
}

fn close_windows(pid: u32) -> usize {
    let v = windows_of(pid);
    for h in &v {
        // SAFETY: 只傳送訊息，不等待處理。
        let _ = unsafe { PostMessageW(Some(HWND(*h as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    v.len()
}

fn restart_manager(path: &Path, force: bool, cancel: bool) -> String {
    let mut session = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let file = HSTRING::from(path);
    // SAFETY: 輸出參數和字串都在呼叫期間有效；只登記這個測試 App 的執行檔。
    unsafe {
        let e = RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr()));
        if e.0 != 0 {
            return format!("RmStartSession {}", e.0);
        }
        let _ = RmRegisterResources(session, Some(&[PCWSTR(file.as_ptr())]), None, None);
        let mut buf = [RM_PROCESS_INFO::default(); 8];
        let (mut need, mut n, mut why) = (0, 8, 0);
        let _ = RmGetList(session, &mut need, &mut n, Some(buf.as_mut_ptr()), &mut why);
        let kind = buf[0].ApplicationType.0;
        let flag = if force { RmForceShutdown.0 as u32 } else { 0 };
        if cancel {
            // 另一個執行緒要求取消，RmShutdown 才會提早返回。
            std::thread::spawn(move || {
                sleep(CANCEL);
                let _ = RmCancelCurrentTask(session);
            });
        }
        let e = RmShutdown(session, flag, None);
        let _ = RmEndSession(session);
        format!("{n} 個行程，類型 {kind}，RmShutdown 回傳 {}", e.0)
    }
}

/// 只登記一個行程，不登記檔案。行程以代碼和啟動時間辨識。
fn by_process(pid: u32) -> String {
    let mut session = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: 輸出參數都是區域變數；行程的 handle 只用來讀取啟動時間，用完就關閉。
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return "行程已經結束".into();
        };
        let mut t = [FILETIME::default(); 4];
        let [a, b, c, d] = &mut t;
        let _ = GetProcessTimes(h, a, b, c, d);
        let _ = CloseHandle(h);
        let who = RM_UNIQUE_PROCESS {
            dwProcessId: pid,
            ProcessStartTime: t[0],
        };
        let e = RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr()));
        if e.0 != 0 {
            return format!("RmStartSession {}", e.0);
        }
        let _ = RmRegisterResources(session, None, Some(&[who]), None);
        let e = RmShutdown(session, 0, None);
        let _ = RmEndSession(session);
        format!("RmShutdown 回傳 {}", e.0)
    }
}

// ---------- 測試 App ----------

static KIND: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn kind() -> &'static str {
    KIND.get().unwrap()
}

fn app(k: &str) {
    KIND.set(k.to_string()).unwrap();
    // 測試程式異常結束時，測試 App 不會一直留著。
    std::thread::spawn(|| {
        sleep(Duration::from_secs(70));
        std::process::exit(3);
    });
    if k == "nowin" || k == "console" {
        loop {
            sleep(Duration::from_secs(1));
        }
    }
    make_window(k != "hiddenwin");
    if k == "hung" {
        loop {
            sleep(Duration::from_secs(1));
        }
    }
    let mut msg = MSG::default();
    // SAFETY: 標準的訊息迴圈。
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

fn make_window(show: bool) {
    // SAFETY: 類別名稱和標題是靜態字串，視窗程序一直有效。
    unsafe {
        let inst = HINSTANCE(GetModuleHandleW(None).unwrap().0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst,
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as *mut _),
            lpszClassName: w!("Dew17App"),
            ..Default::default()
        };
        RegisterClassW(&class);
        // 不取得焦點，避免干擾正在使用電腦的人。
        let h = CreateWindowExW(
            WS_EX_NOACTIVATE,
            w!("Dew17App"),
            w!("Dew 實驗 17"),
            WS_OVERLAPPEDWINDOW,
            40,
            40,
            260,
            120,
            None,
            None,
            Some(inst),
            None,
        )
        .unwrap();
        if show {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        }
    }
}

extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: 一般的視窗訊息處理。
    unsafe {
        match (msg, kind()) {
            // 用另一個視窗代表「是否儲存」的詢問。
            (WM_CLOSE, "ask" | "askend") => {
                make_window(true);
                return LRESULT(0);
            }
            (WM_QUERYENDSESSION, "askend") => return LRESULT(0),
            (WM_CLOSE, "tray" | "trayend") => {
                let _ = ShowWindow(h, SW_HIDE);
                return LRESULT(0);
            }
            (WM_ENDSESSION, "trayend") if wp.0 != 0 => std::process::exit(0),
            (WM_CLOSE, "slow") => {
                sleep(Duration::from_secs(3));
                std::process::exit(0);
            }
            (WM_DESTROY, _) => PostQuitMessage(0),
            _ => {}
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}
