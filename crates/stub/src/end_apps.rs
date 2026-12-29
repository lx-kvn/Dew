//! 結束正在使用檔案的程式（ADR-0018 第 2、4、5 節）。
//!
//! 只結束畫面上列出的程式。清單和畫面不同，或含有檔案總管、沒有權限結束的 App、系統程式時，
//! 不結束任何程式。
//! 無訊息模式沒有畫面，清單由 [`crate::silent::apps`] 在同一個行程查詢（ADR-0019 第 8 節）。
//! [`ask`] 和 [`force`] 會等待，呼叫端必須在背景執行緒呼叫。

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_UNIQUE_PROCESS, RmEndSession, RmRegisterResources, RmShutdown,
    RmStartSession,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, IsProcessCritical, OpenProcess, PROCESS_ACCESS_RIGHTS,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
    WaitForSingleObject,
};
use windows::core::{BOOL, PWSTR};

use crate::busy::{BusyApp, BusyKind};
use crate::uninstall::in_use::{self, Using};

/// 要求程式自行結束時，最多等待的時間。
const ASK_LIMIT: Duration = Duration::from_secs(10);
/// `RmShutdown` 返回之後，再等待程式結束的時間。
const AFTER_SHUTDOWN: Duration = Duration::from_secs(1);
/// 檢查程式是否已經結束的間隔。
const POLL: Duration = Duration::from_millis(100);
/// 強制結束之後，最多等待的時間。
const FORCE_LIMIT: Duration = Duration::from_secs(5);

/// 要求結束或強制結束之後的情況。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// 沒有程式正在使用檔案。無法查詢時也是這個結果，之後由核心自行檢查。
    All,
    /// 清單和畫面不同，或含有 `Explorer`、`Protected`、`System`。沒有結束任何程式。
    Changed(Vec<BusyApp>),
    /// 已經要求或強制結束，仍有程式在執行。
    Left(Vec<BusyApp>),
}

/// 請程式自行結束，最多約 10 秒。`shown` 是畫面上列出的名稱。
/// 系統服務正在使用檔案時，前後兩次查詢各自最多再等待約 5 秒。
pub fn ask(files: &[PathBuf], shown: &[String]) -> Ended {
    let list = match allowed(files, shown) {
        Ok(list) => list,
        Err(ended) => return ended,
    };
    request(&list);
    remaining(files)
}

/// 強制結束，最多約 5 秒。系統服務正在使用檔案時的等待和 [`ask`] 相同。
pub fn force(files: &[PathBuf], shown: &[String]) -> Ended {
    let list = match allowed(files, shown) {
        Ok(list) => list,
        Err(ended) => return ended,
    };
    let killed: Vec<Process> = list
        .iter()
        .filter_map(|u| terminate(u.pid, u.started))
        .collect();
    let deadline = Instant::now() + FORCE_LIMIT;
    for process in &killed {
        let left = deadline.saturating_duration_since(Instant::now());
        // SAFETY: handle 由 process 持有，在它被丟棄之前一直有效。
        unsafe { WaitForSingleObject(process.0, left.as_millis() as u32) };
    }
    remaining(files)
}

/// 正在使用檔案的程式，不包含自己。無法查詢時是空的。只查詢，不結束任何程式。
pub fn find(files: &[PathBuf]) -> Vec<BusyApp> {
    others(files)
        .map(|list| in_use::merge(&list))
        .unwrap_or_default()
}

/// 正在使用檔案的行程，不包括自己。
fn others(files: &[PathBuf]) -> io::Result<Vec<Using>> {
    let mut list = in_use::processes(files)?;
    list.retain(|u| u.pid != std::process::id());
    Ok(list)
}

/// 動手之前的檢查。傳回 `Ok` 時，清單裡的行程才可以結束；傳回 `Err` 時，不可以採取任何動作。
fn allowed(files: &[PathBuf], shown: &[String]) -> Result<Vec<Using>, Ended> {
    match others(files) {
        Ok(list) => check(list, shown),
        Err(_) => Err(Ended::All),
    }
}

/// [`allowed`] 對查詢結果的判斷。這個函式不查詢 Windows。
fn check(list: Vec<Using>, shown: &[String]) -> Result<Vec<Using>, Ended> {
    if list.is_empty() {
        return Err(Ended::All);
    }
    let refused = list.iter().any(|u| {
        matches!(
            u.app.kind,
            BusyKind::Explorer | BusyKind::Protected | BusyKind::System
        ) || !shown.contains(&u.app.name)
    });
    if refused {
        return Err(Ended::Changed(in_use::merge(&list)));
    }
    Ok(list)
}

/// 動手之後重新查詢。
fn remaining(files: &[PathBuf]) -> Ended {
    match others(files) {
        Ok(list) if !list.is_empty() => Ended::Left(in_use::merge(&list)),
        _ => Ended::All,
    }
}

/// 要求有視窗的行程結束，並等待清單裡的行程結束。沒有這種行程時不等待。
fn request(list: &[Using]) {
    let windows: Vec<RM_UNIQUE_PROCESS> = list
        .iter()
        .filter(|u| u.app.kind == BusyKind::Window)
        .map(|u| RM_UNIQUE_PROCESS {
            dwProcessId: u.pid,
            ProcessStartTime: FILETIME {
                dwLowDateTime: u.started as u32,
                dwHighDateTime: (u.started >> 32) as u32,
            },
        })
        .collect();
    if windows.is_empty() {
        return;
    }
    // handle 要在送出要求之前開啟，行程結束後代碼被重複使用時才不會認錯。
    let watched: Vec<Watch> = list.iter().filter_map(watch).collect();
    let (tx, rx) = mpsc::channel();
    let spawned = thread::Builder::new().spawn(move || {
        shutdown(&windows);
        // 呼叫端可能已經停止等待，這時傳送失敗不需要處理。
        let _ = tx.send(());
    });
    if spawned.is_err() {
        return;
    }
    let mut deadline = Instant::now() + ASK_LIMIT;
    let mut returned = false;
    while watched.iter().any(Watch::running) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let step = left.min(POLL);
        if returned {
            thread::sleep(step);
        } else if rx.recv_timeout(step) != Err(RecvTimeoutError::Timeout) {
            returned = true;
            deadline = deadline.min(Instant::now() + AFTER_SHUTDOWN);
        }
    }
}

/// 以 Restart Manager 要求這些行程結束，不強制。最多約 30 秒才返回。
fn shutdown(processes: &[RM_UNIQUE_PROCESS]) {
    let mut session = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: 輸出參數都是這裡的區域變數，key 的長度照文件要求（CCH_RM_SESSION_KEY + 1）。
    let started = unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) };
    if started.0 != 0 {
        return;
    }
    // SAFETY: session 已經開啟成功，processes 在呼叫期間有效。
    let registered = unsafe { RmRegisterResources(session, None, Some(processes), None) };
    if registered.0 == 0 {
        // 結果不需要處理，呼叫端以行程是否仍在執行來判斷。
        // SAFETY: session 有效，沒有傳入回呼函式。
        let _ = unsafe { RmShutdown(session, 0, None) };
    }
    // SAFETY: session 是上面開啟成功的，只結束一次。
    let _ = unsafe { RmEndSession(session) };
}

/// 行程的 handle，丟棄時關閉。
struct Process(HANDLE);

impl Process {
    fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> windows::core::Result<Process> {
        // SAFETY: 不繼承 handle；傳回的 handle 交給 Process 關閉。
        unsafe { OpenProcess(access, false, pid) }.map(Process)
    }

    /// 啟動時間（`FILETIME` 的 64 位元值）。查詢失敗時是 `None`。
    fn started(&self) -> Option<u64> {
        let mut t = [FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut t;
        // SAFETY: handle 有效，四個輸出參數都是區域變數。
        unsafe { GetProcessTimes(self.0, created, exited, kernel, user) }.ok()?;
        Some((u64::from(t[0].dwHighDateTime) << 32) | u64::from(t[0].dwLowDateTime))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: handle 由這個值單獨持有，只關閉一次。
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// 等待中的行程。
enum Watch {
    Handle(Process),
    /// 無法確認是否已經結束，視為仍在執行。
    Unknown,
}

impl Watch {
    fn running(&self) -> bool {
        match self {
            // SAFETY: handle 由 p 持有；時間是 0，只查詢狀態，不等待。
            Watch::Handle(p) => unsafe { WaitForSingleObject(p.0, 0) != WAIT_OBJECT_0 },
            Watch::Unknown => true,
        }
    }
}

/// 開啟要等待的行程。原本的行程已經結束時是 `None`。
fn watch(u: &Using) -> Option<Watch> {
    match Process::open(
        u.pid,
        PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
    ) {
        Ok(p) => match p.started() {
            Some(t) if t == u.started => Some(Watch::Handle(p)),
            Some(_) => None,
            None => Some(Watch::Unknown),
        },
        Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => None,
        Err(_) => Some(Watch::Unknown),
    }
}

/// 強制結束一個行程。成功時傳回它的 handle，供呼叫端等待。
///
/// 啟動時間不同、查詢失敗或系統標記為重要的行程一律不結束。
/// 核對和結束使用同一個 handle。
fn terminate(pid: u32, started: u64) -> Option<Process> {
    let process = Process::open(
        pid,
        PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
    )
    .ok()?;
    if process.started()? != started {
        return None;
    }
    let mut critical = BOOL::default();
    // SAFETY: handle 有效，critical 是區域變數。
    unsafe { IsProcessCritical(process.0, &mut critical) }.ok()?;
    if critical.as_bool() {
        return None;
    }
    // SAFETY: handle 有 PROCESS_TERMINATE 權限，指向上面核對過的行程。
    unsafe { TerminateProcess(process.0, 1) }.ok()?;
    Some(process)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::sync::OnceLock;

    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{CREATE_NO_WINDOW, DETACHED_PROCESS};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostQuitMessage,
        RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow, WM_CLOSE, WM_DESTROY,
        WM_QUERYENDSESSION, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    use super::*;
    use crate::env::testing::TestEnv;

    /// 有這個環境變數時，這支測試程式是測試 App。值是 App 的行為。
    const ROLE: &str = "DEW_END_APPS_ROLE";
    /// 測試 App 準備好之後建立的檔案。
    const READY: &str = "DEW_END_APPS_READY";
    /// 擔任測試 App 的測試。
    const APP_TEST: &str = "end_apps::tests::擔任測試用的應用程式";

    /// 測試 App 的行為。
    #[derive(Clone, Copy)]
    pub(crate) enum Role {
        /// 一般視窗。
        Window,
        /// 拒絕關閉和結束工作階段。
        Refuse,
        /// 收到關閉的訊息後只隱藏視窗。
        Hide,
        /// 主控台程式，沒有視窗。
        Console,
    }

    impl Role {
        fn name(self) -> &'static str {
            match self {
                Role::Window => "window",
                Role::Refuse => "refuse",
                Role::Hide => "hide",
                Role::Console => "console",
            }
        }

        fn kind(self) -> BusyKind {
            match self {
                Role::Console => BusyKind::NoWindow,
                _ => BusyKind::Window,
            }
        }
    }

    /// 測試開啟的行程。丟棄時結束並等待它，測試失敗時也一樣。
    pub(crate) struct App(Child);

    impl App {
        pub(crate) fn running(&mut self) -> bool {
            self.0.try_wait().unwrap().is_none()
        }
    }

    impl Drop for App {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// 把這支測試程式複製成測試 App。有視窗的 App 要改成視窗子系統，
    /// 否則 Restart Manager 會把它當成主控台程式。
    fn copy_app(to: &Path, role: Role) {
        let mut data = fs::read(std::env::current_exe().unwrap()).unwrap();
        if role.kind() == BusyKind::Window {
            let pe = u32::from_le_bytes(data[0x3c..0x40].try_into().unwrap()) as usize;
            data[pe + 0x5c] = 2; // IMAGE_SUBSYSTEM_WINDOWS_GUI
        }
        fs::write(to, data).unwrap();
    }

    /// 開啟測試 App，等它準備好。
    fn spawn(exe: &Path, role: Role, ready: &Path) -> App {
        let mut cmd = Command::new(exe);
        cmd.args([APP_TEST, "--exact", "--test-threads=1"])
            .env(ROLE, role.name())
            .env(READY, ready)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(match role.kind() {
                BusyKind::Window => DETACHED_PROCESS.0,
                _ => CREATE_NO_WINDOW.0,
            });
        // 剛寫好的檔案可能暫時被防毒軟體占用，所以失敗時重試。
        let mut tries = 0;
        let mut app = loop {
            match cmd.spawn() {
                Ok(child) => break App(child),
                Err(_) if tries < 50 => tries += 1,
                Err(e) => panic!("無法開啟測試 App：{e}"),
            }
            thread::sleep(POLL);
        };
        let start = Instant::now();
        while !ready.exists() {
            assert!(app.running(), "測試 App 提早結束");
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "測試 App 沒有準備好"
            );
            thread::sleep(POLL);
        }
        app
    }

    /// 暫存資料夾裡的測試 App。欄位的順序讓行程在暫存資料夾刪除之前結束。
    pub(crate) struct Fixture {
        pub(crate) apps: Vec<App>,
        pub(crate) files: Vec<PathBuf>,
        /// 畫面上列出的名稱，只取自測試開啟的行程。
        shown: Vec<String>,
        _env: TestEnv,
    }

    pub(crate) fn fixture(role: Role, count: usize) -> Fixture {
        let env = TestEnv::new();
        let exe = env.root.join("dew136-app.exe");
        copy_app(&exe, role);
        let apps: Vec<App> = (0..count)
            .map(|i| spawn(&exe, role, &env.root.join(format!("ready-{i}"))))
            .collect();
        let files = vec![exe];
        let start = Instant::now();
        let shown = loop {
            let list = in_use::processes(&files).unwrap();
            let found: Vec<&Using> = apps
                .iter()
                .filter_map(|a| list.iter().find(|u| u.pid == a.0.id()))
                .filter(|u| u.app.kind == role.kind())
                .collect();
            if found.len() == apps.len() {
                break found.iter().map(|u| u.app.name.clone()).collect();
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "查不到測試 App：{list:?}"
            );
            thread::sleep(POLL);
        };
        Fixture {
            apps,
            files,
            shown,
            _env: env,
        }
    }

    fn timed(
        action: fn(&[PathBuf], &[String]) -> Ended,
        files: &[PathBuf],
        shown: &[String],
    ) -> (Ended, Duration) {
        let start = Instant::now();
        let ended = action(files, shown);
        (ended, start.elapsed())
    }

    #[test]
    fn 沒有程式使用檔案() {
        let env = TestEnv::new();
        let path = env.root.join("unused.bin");
        fs::write(&path, b"x").unwrap();
        let files = [path];
        assert_eq!(ask(&files, &[]), Ended::All);
        assert_eq!(force(&files, &[]), Ended::All);
    }

    #[test]
    fn 畫面沒有列出的程式不結束() {
        let mut f = fixture(Role::Window, 1);
        for action in [ask, force] {
            let ended = action(&f.files, &[]);
            assert!(matches!(ended, Ended::Changed(_)), "{ended:?}");
            assert!(f.apps[0].running());
        }
    }

    #[test]
    fn 只有可以結束的種類才會動手() {
        let using = |name: &str, kind| Using {
            app: BusyApp {
                name: name.into(),
                kind,
            },
            pid: 1,
            started: 1,
        };
        let shown: Vec<String> = vec!["甲".into(), "乙".into()];
        for kind in [BusyKind::Explorer, BusyKind::Protected, BusyKind::System] {
            let list = vec![using("甲", BusyKind::Window), using("乙", kind)];
            let want = Ended::Changed(in_use::merge(&list));
            assert_eq!(check(list, &shown), Err(want), "{kind:?}");
        }
        let list = vec![
            using("甲", BusyKind::Window),
            using("乙", BusyKind::NoWindow),
        ];
        assert_eq!(check(list.clone(), &shown), Ok(list));
    }

    #[test]
    fn 要求一般視窗結束() {
        let mut f = fixture(Role::Window, 1);
        let (ended, time) = timed(ask, &f.files, &f.shown);
        assert_eq!(ended, Ended::All);
        assert!(!f.apps[0].running());
        assert!(time < Duration::from_secs(5), "{time:?}");
    }

    #[test]
    fn 詢問是否儲存的程式不會被關閉() {
        let mut f = fixture(Role::Refuse, 1);
        let (ended, time) = timed(ask, &f.files, &f.shown);
        assert!(matches!(ended, Ended::Left(_)), "{ended:?}");
        assert!(f.apps[0].running());
        assert!(time < Duration::from_secs(5), "{time:?}");
    }

    #[test]
    fn 一直不回應時最多等待十秒() {
        let mut f = fixture(Role::Hide, 1);
        let (ended, time) = timed(ask, &f.files, &f.shown);
        assert!(matches!(ended, Ended::Left(_)), "{ended:?}");
        assert!(f.apps[0].running());
        assert!(
            time >= Duration::from_secs(9) && time <= Duration::from_secs(13),
            "{time:?}"
        );
    }

    #[test]
    fn 沒有視窗的程式不要求結束() {
        let mut f = fixture(Role::Console, 1);
        let (ended, time) = timed(ask, &f.files, &f.shown);
        assert!(matches!(ended, Ended::Left(_)), "{ended:?}");
        assert!(f.apps[0].running());
        assert!(time < Duration::from_secs(2), "{time:?}");
    }

    #[test]
    fn 強制結束沒有視窗的程式() {
        let mut f = fixture(Role::Console, 1);
        let (ended, time) = timed(force, &f.files, &f.shown);
        assert_eq!(ended, Ended::All);
        assert!(!f.apps[0].running());
        assert!(time < Duration::from_secs(5), "{time:?}");
    }

    #[test]
    fn 一次強制結束多個程式() {
        let mut f = fixture(Role::Console, 2);
        assert_eq!(force(&f.files, &f.shown), Ended::All);
        for app in &mut f.apps {
            assert!(!app.running());
        }
    }

    #[test]
    fn 不結束自己() {
        let env = TestEnv::new();
        let path = env.root.join("self.bin");
        let file = fs::File::create(&path).unwrap();
        let files = [path];
        // 把自己的名稱列在畫面上，確認略過自己的原因不是名稱不在清單裡。
        let shown: Vec<String> = in_use::processes(&files)
            .unwrap()
            .into_iter()
            .filter(|u| u.pid == std::process::id())
            .map(|u| u.app.name)
            .collect();
        assert_eq!(shown.len(), 1, "應該查到測試行程");
        assert_eq!(ask(&files, &shown), Ended::All);
        assert_eq!(force(&files, &shown), Ended::All);
        drop(file);
    }

    #[test]
    fn 找程式時不包含自己() {
        let env = TestEnv::new();
        let path = env.root.join("self.bin");
        let file = fs::File::create(&path).unwrap();
        let files = [path];
        let listed = in_use::processes(&files).unwrap();
        assert!(
            listed.iter().any(|u| u.pid == std::process::id()),
            "應該查到測試行程"
        );
        assert_eq!(find(&files), Vec::new());
        drop(file);
    }

    #[test]
    fn 啟動時間不同時不結束() {
        let mut f = fixture(Role::Console, 1);
        let pid = f.apps[0].0.id();
        let started = in_use::processes(&f.files)
            .unwrap()
            .iter()
            .find(|u| u.pid == pid)
            .unwrap()
            .started;
        assert!(terminate(pid, started + 1).is_none());
        // 給誤送的結束要求一點時間生效，再確認行程仍在執行。
        thread::sleep(Duration::from_millis(500));
        assert!(f.apps[0].running());
    }

    // ---------- 測試 App ----------

    static APP_ROLE: OnceLock<String> = OnceLock::new();

    /// 平常執行測試時立刻返回。只有測試開啟的複本設有 [`ROLE`]。
    #[test]
    fn 擔任測試用的應用程式() {
        let (Ok(role), Some(ready)) = (std::env::var(ROLE), std::env::var_os(READY)) else {
            return;
        };
        // 測試程式異常結束時，測試 App 不會一直留著。
        thread::spawn(|| {
            thread::sleep(Duration::from_secs(60));
            std::process::exit(3);
        });
        APP_ROLE.set(role.clone()).unwrap();
        if role == Role::Console.name() {
            fs::write(ready, b"").unwrap();
            loop {
                thread::sleep(Duration::from_secs(1));
            }
        }
        make_window();
        fs::write(ready, b"").unwrap();
        let mut msg = MSG::default();
        // SAFETY: 標準的訊息迴圈，msg 是區域變數。
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                DispatchMessageW(&msg);
            }
        }
    }

    fn make_window() {
        // SAFETY: 類別名稱和標題是靜態字串，視窗程序在行程結束之前一直有效。
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None).unwrap().0);
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: w!("DewEndAppsTest"),
                ..Default::default()
            };
            RegisterClassW(&class);
            // 為了不干擾正在使用電腦的人，視窗不取得焦點、放在所有螢幕以外，也不出現在
            // 工作列。視窗仍然是可見的，因為正式程式依照可見的視窗判斷程式的種類。
            let window = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("DewEndAppsTest"),
                w!("Dew 測試 App"),
                WS_OVERLAPPEDWINDOW,
                -32000,
                -32000,
                260,
                120,
                None,
                None,
                Some(instance),
                None,
            )
            .unwrap();
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        }
    }

    extern "system" fn window_proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let role = APP_ROLE.get().map(String::as_str).unwrap_or_default();
        // SAFETY: 參數由系統傳入，只做一般的視窗訊息處理。
        unsafe {
            match msg {
                WM_CLOSE | WM_QUERYENDSESSION if role == Role::Refuse.name() => LRESULT(0),
                WM_CLOSE if role == Role::Hide.name() => {
                    let _ = ShowWindow(window, SW_HIDE);
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(window, msg, wp, lp),
            }
        }
    }
}
