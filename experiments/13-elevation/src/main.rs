//! 實驗 13：比較三種提升權限的流程。以實驗 05 的安裝畫面雛形為基礎，
//! 安裝仍然是假的（背景執行緒睡覺），只有為了證明權限確實提升，才會寫下記號檔和登錄值，
//! 兩者都放在測試名稱 `DewTest13` 底下，`--cleanup` 可以清除。細節見 README。
//!
//! 實驗 05 原有的參數：
//!   --icon <exe 或 ico>   App 圖示從哪裡挖（沒給就用 Windows 內建的「應用程式」圖示）
//!   --uninstall           一開始就是解除安裝畫面
//!   --dark / --light      不跟系統，強制深色／淺色
//!   --timing-out <檔案>    寫下開啟時間
//!   --auto-exit           畫完第一格就結束（量開啟時間用）
//!   --shots <資料夾>       不開視窗，把每個畫面存成 PNG（2 倍大小）
//!
//! 實驗 13 新增的參數：
//!   --flow a|b|c           三種流程，預設 b
//!   --scope user|machine   啟動時的範圍，預設 user
//!   --lock                 鎖定範圍，不顯示切換範圍的選項
//!   --log <檔案>           事件紀錄（附加）
//!   --cleanup              清除本實驗寫過的記號，不開視窗
//!   --show-token           顯示本程式的權限資訊，不開視窗
//!   --ms <毫秒>            假安裝的時間（程式啟動自己時傳下去）
//!   --worker <管道> <pid>、--resume-installing、--ready-event <名稱>：程式啟動自己時用
//!
//! 開發用的鍵見 README。
#![windows_subsystem = "windows"]

mod elev;
mod gfx;
mod spring;
mod ui;

use std::cell::RefCell;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, Result, w};

use elev::{FgMode, Flow, Launch, Relaunch, Scope};
use gfx::{Fonts, Gfx, IconSources};
use ui::{App, Fail, H, Hit, ICON, Mode, Strings, W};

pub(crate) const WM_PROGRESS: u32 = WM_APP + 1;
pub(crate) const WM_DONE: u32 = WM_APP + 2;

// ---------- 開啟時間 ----------

pub(crate) fn ms_since_process_start() -> f64 {
    use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    let (mut c, mut e, mut k, mut u) = Default::default();
    // SAFETY: 輸出參數都是本函式擁有的，GetCurrentProcess 是不用關閉的假代碼
    let now = unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
        GetSystemTimePreciseAsFileTime()
    };
    ft(now).saturating_sub(ft(c)) as f64 / 10_000.0
}

#[derive(Default)]
struct Args {
    icon: Option<String>,
    uninstall: bool,
    dark: Option<bool>,
    timing_out: Option<PathBuf>,
    auto_exit: bool,
    shots: Option<PathBuf>,
    frame_log: Option<PathBuf>,
    flow: Option<Flow>,
    scope: Option<Scope>,
    lock: bool,
    log: Option<PathBuf>,
    cleanup: bool,
    show_token: bool,
    worker: Option<(String, u32)>,
    ui_hwnd: Option<usize>,
    resume: bool,
    ready_event: Option<String>,
    ms: Option<u32>,
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--icon" => a.icon = it.next(),
            "--uninstall" => a.uninstall = true,
            "--dark" => a.dark = Some(true),
            "--light" => a.dark = Some(false),
            "--timing-out" => a.timing_out = it.next().map(PathBuf::from),
            "--auto-exit" => a.auto_exit = true,
            "--shots" => a.shots = it.next().map(PathBuf::from),
            "--frame-log" => a.frame_log = it.next().map(PathBuf::from),
            "--flow" => {
                a.flow = match it.next().as_deref().map(str::to_ascii_lowercase).as_deref() {
                    Some("a") => Some(Flow::A),
                    Some("b") => Some(Flow::B),
                    Some("c") => Some(Flow::C),
                    _ => a.flow,
                }
            }
            "--scope" => {
                a.scope = match it.next().as_deref() {
                    Some("user") => Some(Scope::User),
                    Some("machine") => Some(Scope::Machine),
                    _ => a.scope,
                }
            }
            "--lock" => a.lock = true,
            "--log" => a.log = it.next().map(PathBuf::from),
            "--cleanup" => a.cleanup = true,
            "--show-token" => a.show_token = true,
            "--worker" => {
                let pipe = it.next();
                let pid = it.next().and_then(|s| s.parse::<u32>().ok());
                if let (Some(p), Some(i)) = (pipe, pid) {
                    a.worker = Some((p, i));
                }
            }
            "--ui-hwnd" => a.ui_hwnd = it.next().and_then(|s| s.parse().ok()),
            "--resume-installing" => a.resume = true,
            "--ready-event" => a.ready_event = it.next(),
            "--ms" => a.ms = it.next().and_then(|s| s.parse().ok()),
            _ => {}
        }
    }
    a
}

fn log_line(path: &Option<PathBuf>, line: &str) {
    if let Some(p) = path
        && let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
    {
        let _ = writeln!(f, "{line}");
    }
}

/// 系統是不是深色模式（「應用程式」那個設定）。
fn system_dark() -> bool {
    let mut v = 1u32;
    let mut n = size_of::<u32>() as u32;
    // SAFETY: 輸出參數是本函式擁有的，大小正確
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as _),
            Some(&mut n),
        )
    };
    r.is_ok() && v == 0
}

/// 系統的「顯示動畫」關掉時，當作要求減少動態。
fn system_reduced_motion() -> bool {
    let mut on = BOOL(1);
    // SAFETY: 輸出參數是本函式擁有的
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut BOOL as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && !on.as_bool()
}

// ---------- 共用資源 ----------

struct Res {
    d2d: ID2D1Factory,
    wic: IWICImagingFactory,
    icons: IconSources,
    gfx: Option<Gfx>,
    first_frame: bool,
    stages: Vec<String>,
    timing_out: Option<PathBuf>,
    auto_exit: bool,
    /// 流程 a、c 重新啟動後，第一次顯示視窗時要設定的事件名稱
    ready_event: Option<String>,
    /// 動畫中每一格：開始時間、處理了幾則訊息、處理訊息多久、畫多久、等螢幕多久（ms），攢一批再寫檔
    frame_log: Option<PathBuf>,
    frames: Vec<(f64, u32, f64, f64, f64)>,
    /// 這一格什麼時候開始畫、畫多久
    last_draw: (f64, f64),
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static RES: RefCell<Option<Res>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn with_res<R>(f: impl FnOnce(&mut Res) -> R) -> Option<R> {
    RES.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn render(hwnd: HWND, pace: bool) {
    let (dpi, animating) = with_app(|a| (a.dpi, a.animating())).unwrap_or((96.0, false));
    with_res(|r| {
        if r.gfx.is_none() {
            let mut rc = RECT::default();
            // SAFETY: hwnd 是本程式建立、還活著的視窗
            unsafe {
                let _ = GetClientRect(hwnd, &mut rc);
            }
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                // 用 CPU 畫（ADR-0005）
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                ..Default::default()
            };
            let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U {
                    width: rc.right as u32,
                    height: rc.bottom as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            // SAFETY: 一般 COM 呼叫
            let made = unsafe { r.d2d.CreateHwndRenderTarget(&props, &hprops) }.and_then(|h| {
                let rt: ID2D1RenderTarget = h.cast()?;
                Gfx::new(&r.d2d, &r.wic, rt, &r.icons, ICON, dpi)
            });
            match made {
                Ok(g) => r.gfx = Some(g),
                Err(_) => return,
            }
        }
        let t0 = ms_since_process_start();
        let g = r.gfx.as_ref().unwrap();
        // SAFETY: BeginDraw/EndDraw 成對
        let res = unsafe {
            g.rt.BeginDraw();
            with_app(|a| a.draw(g));
            g.rt.EndDraw(None, None)
        };
        if res.is_err() {
            r.gfx = None;
        }
        if pace && animating && r.frame_log.is_some() {
            r.last_draw = (t0, ms_since_process_start() - t0);
        }
        if r.first_frame {
            r.first_frame = false;
            r.stages.push(format!(
                "first_draw={t0:.0}->{:.0}",
                ms_since_process_start()
            ));
            // 第一格畫好才露臉，不會先閃一個白框
            let off = BOOL(0);
            // SAFETY: hwnd 是本程式的視窗，參數大小正確
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAK,
                    &off as *const BOOL as _,
                    size_of::<BOOL>() as u32,
                );
            }
            log_line(
                &r.timing_out,
                &format!(
                    "startup_ms={:.1} {}",
                    ms_since_process_start(),
                    r.stages.join(" ")
                ),
            );
            elev::on_first_shown(hwnd, r.ready_event.as_deref());
            if r.auto_exit {
                // SAFETY: 結束訊息迴圈
                unsafe { PostQuitMessage(0) };
            }
        }
    });
}

fn dip(lp: LPARAM, dpi: f32) -> (f32, f32) {
    let x = (lp.0 & 0xffff) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xffff) as i16 as f32;
    (x * 96.0 / dpi, y * 96.0 / dpi)
}

fn invalidate(hwnd: HWND) {
    // 動畫中訊息迴圈每格都會畫，不用再要求重畫。不然每個滑鼠移動都會多一次 WM_PAINT，
    // 一格裡的 BeginPaint/EndPaint 加起來可以到幾 ms，讓那一格趕不上螢幕更新（實測真人拖曳會偶爾掉幀）
    if with_app(|a| a.animating()).unwrap_or(false) {
        return;
    }
    // SAFETY: 本視窗
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// 動畫中一格從開始算起，最多花多久處理訊息（ms，含算位置和畫的時間）。
/// 144 Hz 一格 6.94 ms，但 DwmFlush 回來時已經過了更新點一小段，實際能用的比一格少：
/// 實測設 4.5 時，訊息加上畫到 5.5～6.5 ms 的那幾格還是會晚一格，所以留寬一點。
const MSG_BUDGET_MS: f64 = 2.5;

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // 游標一律用一般箭頭，自己設比交給系統預設處理快（放手後游標在空白處移動時，每動一下都會來一次）
        WM_SETCURSOR if matches!((lp.0 & 0xffff) as u32, HTCLIENT | HTCAPTION) => {
            // 滑到切換範圍的選項上時改成手形
            let hand = with_app(|a| a.hover == Hit::Scope).unwrap_or(false);
            // SAFETY: 系統內建游標，不用釋放
            unsafe {
                if let Ok(c) = LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }) {
                    SetCursor(Some(c));
                }
            }
            LRESULT(1)
        }
        // 整個視窗都是畫面，沒有系統畫的標題列（跟舊專案一樣沒有邊框）
        WM_NCCALCSIZE if wp.0 != 0 => LRESULT(0),
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: (lp.0 & 0xffff) as i16 as i32,
                y: ((lp.0 >> 16) & 0xffff) as i16 as i32,
            };
            // SAFETY: 本視窗
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let h = with_app(|a| a.hit(pt.x as f32 * 96.0 / a.dpi, pt.y as f32 * 96.0 / a.dpi))
                .unwrap_or(Hit::None);
            // 按在空白的地方就是拖動視窗（交給系統，會吸附螢幕邊緣）
            LRESULT(if h == Hit::None { HTCAPTION } else { HTCLIENT } as isize)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: 標準的 WM_PAINT 處理
            unsafe { BeginPaint(hwnd, &mut ps) };
            // 動畫中由訊息迴圈每格畫，這裡不重複畫
            if !with_app(|a| a.animating()).unwrap_or(false) {
                render(hwnd, false);
            }
            // SAFETY: 跟 BeginPaint 成對
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let grab = with_app(|a| {
                let (x, y) = dip(lp, a.dpi);
                a.mouse_down(x, y);
                true
            });
            if grab.is_some() {
                // SAFETY: 本視窗
                unsafe { SetCapture(hwnd) };
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let need_track = with_app(|a| {
                let (x, y) = dip(lp, a.dpi);
                a.mouse_move(x, y);
                let t = !a.tracking;
                a.tracking = true;
                t
            })
            .unwrap_or(false);
            if need_track {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: t 是本函式擁有的
                unsafe {
                    let _ = TrackMouseEvent(&mut t);
                }
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.mouse_leave());
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with_app(|a| {
                let (x, y) = dip(lp, a.dpi);
                a.mouse_up(x, y, false);
            });
            // 放掉滑鼠要在 with_app 外面：它會同步送 WM_CAPTURECHANGED 進來
            // SAFETY: 放掉本視窗抓著的滑鼠
            unsafe {
                let _ = ReleaseCapture();
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            // 滑鼠被搶走（例如跳出別的視窗）：當作放手、彈回原位
            with_app(|a| a.mouse_up(-1.0, -1.0, true));
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xffff) as i16 as f32;
            let mut pt = POINT {
                x: (lp.0 & 0xffff) as i16 as i32,
                y: ((lp.0 >> 16) & 0xffff) as i16 as i32,
            };
            // SAFETY: 本視窗
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            with_app(|a| {
                a.wheel(
                    pt.x as f32 * 96.0 / a.dpi,
                    pt.y as f32 * 96.0 / a.dpi,
                    delta,
                )
            });
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wp.0 as u16;
            with_app(|a| match VIRTUAL_KEY(vk) {
                VK_ESCAPE => a.quit = true,
                VK_RETURN => a.enter(),
                VK_TAB => a.tab(),
                VK_SPACE => a.space(),
                _ => {
                    if let Some(ch) = char::from_u32(vk as u32)
                        && ch.is_ascii_alphanumeric()
                    {
                        a.dev_key(ch);
                    }
                }
            });
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_PROGRESS => {
            // 代拉：第一個進度表示寫檔程式已經拉過前景，可以取消暫時置頂
            if with_app(|a| a.fg == FgMode::Pull).unwrap_or(false) {
                elev::topmost_off(hwnd, "progress");
            }
            with_app(|a| a.work_progress(wp.0 as f32 / 1000.0));
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DONE => {
            elev::topmost_off(hwnd, "done");
            let f = match wp.0 {
                1 => Fail::RolledBack,
                2 => Fail::Incomplete,
                _ => Fail::None,
            };
            with_app(|a| a.work_done(f));
            invalidate(hwnd);
            LRESULT(0)
        }
        elev::WM_E_DENIED => {
            elev::topmost_off(hwnd, "denied");
            with_app(|a| a.elev_denied());
            invalidate(hwnd);
            LRESULT(0)
        }
        elev::WM_E_FAIL => {
            elev::topmost_off(hwnd, "fail");
            with_app(|a| a.elev_fail(wp.0 as u32, lp.0 as u32));
            invalidate(hwnd);
            LRESULT(0)
        }
        elev::WM_E_FG => {
            elev::set_foreground_self(hwnd);
            elev::topmost_off(hwnd, "fg");
            LRESULT(0)
        }
        elev::WM_E_STARTED => {
            with_app(|a| a.waiting = false);
            invalidate(hwnd);
            LRESULT(0)
        }
        elev::WM_E_EXIT => {
            // 新的程式已經顯示視窗，這個程式的任務結束
            with_app(|a| a.quit = true);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let dark = system_dark();
            let reduced = system_reduced_motion();
            with_app(|a| {
                a.dark = dark;
                a.reduced = reduced;
            });
            invalidate(hwnd);
            // SAFETY: 其他處理交給系統
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_DPICHANGED => {
            let dpi = (wp.0 & 0xffff) as f32;
            // SAFETY: lParam 指向系統建議的新視窗位置
            let r = unsafe { *(lp.0 as *const RECT) };
            with_app(|a| a.dpi = dpi);
            with_res(|r| r.gfx = None);
            // SAFETY: 本視窗
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_SIZE => {
            with_res(|r| r.gfx = None);
            LRESULT(0)
        }
        // 置頂之後 10 秒仍未取消時，由保險計時器取消
        WM_TIMER if wp.0 == elev::TOPMOST_TIMER => {
            elev::topmost_off(hwnd, "timeout");
            LRESULT(0)
        }
        WM_DESTROY => {
            // 視窗關閉前一定要取消置頂（已取消時不做事，也不記錄）
            elev::topmost_off(hwnd, "close");
            // SAFETY: 結束訊息迴圈
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: 其他訊息交給系統預設處理
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// 假安裝：背景執行緒先寫下記號（安裝模式才寫），再睡覺並回報進度。
fn spawn_work(hwnd: HWND, fail: Fail, ms: u32, scope: Scope, install: bool) {
    let h = hwnd.0 as usize;
    std::thread::spawn(move || {
        if install && let Err(code) = elev::write_marker(scope) {
            // SAFETY: 視窗關掉的話 PostMessage 只會失敗，不會出事
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(h as _)),
                    elev::WM_E_FAIL,
                    WPARAM(code as usize),
                    LPARAM(2),
                );
            }
            return;
        }
        let steps = (ms / 30).max(1);
        for i in 1..=steps {
            std::thread::sleep(std::time::Duration::from_millis((ms / steps) as u64));
            elev::note_progress();
            // SAFETY: 同上
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(h as _)),
                    WM_PROGRESS,
                    WPARAM((i * 1000 / steps) as usize),
                    LPARAM(0),
                );
            }
        }
        let code = match fail {
            Fail::None => 0,
            Fail::RolledBack => 1,
            Fail::Incomplete => 2,
        };
        elev::ev("done", "");
        // SAFETY: 同上
        unsafe {
            let _ = PostMessageW(Some(HWND(h as _)), WM_DONE, WPARAM(code), LPARAM(0));
        }
    });
}

/// 放進資料夾的那一刻：依範圍和流程決定要在自己的程序裡裝，還是先提升權限。
fn start_install(hwnd: HWND, mode: Mode, fail: Fail, ms: u32) {
    let (flow, scope, elevated, fg) = with_app(|a| (a.flow, a.scope, a.elevated, a.fg))
        .unwrap_or((Flow::B, Scope::User, false, FgMode::Handover));
    elev::ev(
        "drop",
        &format!(
            "flow={} scope={} elevated={}",
            flow.letter(),
            scope.arg(),
            if elevated { "是" } else { "否" }
        ),
    );
    let install = mode == Mode::Install;
    if install && scope == Scope::Machine && !elevated {
        match flow {
            Flow::A => {
                with_app(|a| a.waiting = true);
                elev::start_relaunch(hwnd, true, scope, ms);
                return;
            }
            Flow::B => {
                with_app(|a| a.waiting = true);
                // 在背景執行緒呼叫 runas 之前先置頂，避免權限確認視窗結束時安裝畫面被其他視窗蓋住
                if with_app(|a| a.topmost).unwrap_or(false) {
                    elev::topmost_on(hwnd);
                }
                elev::start_worker(hwnd, scope, ms, fg);
                return;
            }
            // 流程 c 的未提升程式不會停在整台電腦的範圍；真的走到這裡就照一般流程寫，讓寫入失敗顯示出來
            Flow::C => {}
        }
    }
    spawn_work(hwnd, fail, ms, scope, install);
}

/// 完成頁的「開啟」：啟動自己並加上 `--show-token`，方式依 `L` 鍵的設定。
fn open_app(hwnd: HWND) {
    let (launch, elevated) = with_app(|a| (a.launch, a.elevated)).unwrap_or((Launch::Auto, false));
    let explorer = match launch {
        Launch::Explorer => true,
        Launch::Direct => false,
        Launch::Auto => elevated,
    };
    let r = if explorer {
        elev::launch_via_explorer()
    } else {
        elev::launch_direct()
    };
    let how = if explorer {
        "透過檔案總管"
    } else {
        "直接"
    };
    match r {
        Ok(()) => elev::ev("launch", &format!("{how} 成功")),
        Err(c) => {
            elev::ev("launch", &format!("{how} 0x{c:08x}"));
            with_app(|a| a.set_info_msg(&format!("無法開啟。錯誤代碼 0x{c:08x}")));
            invalidate(hwnd);
        }
    }
}

fn strings() -> Strings {
    Strings {
        name: "Haze".into(),
        version: "0.2.0".into(),
    }
}

fn main() -> Result<()> {
    let mut args = parse_args();
    // 提升後的新程序不一定在同一個工作資料夾，所以要傳下去的路徑先換成絕對路徑
    if let Some(p) = &args.log {
        args.log = Some(std::path::absolute(p).unwrap_or_else(|_| p.clone()));
    }
    if let Some(i) = &args.icon {
        args.icon = Some(
            std::path::absolute(i)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| i.clone()),
        );
    }
    let tok = elev::token_info();
    let role = if args.cleanup {
        "cleanup"
    } else if args.show_token {
        "show-token"
    } else if args.worker.is_some() {
        "worker"
    } else if tok.elevated {
        "ui-elevated"
    } else {
        "ui"
    };
    elev::init_log(args.log.clone(), role);
    elev::init_shared(elev::Shared {
        flow: args.flow.unwrap_or(Flow::B),
        lock: args.lock,
        log: args.log.clone(),
        icon: args.icon.clone(),
        dark: args.dark,
    });
    elev::log_start(&tok);
    let r = if args.cleanup {
        elev::run_cleanup();
        Ok(())
    } else if args.show_token {
        elev::run_show_token();
        Ok(())
    } else if let Some((pipe, pid)) = &args.worker {
        elev::run_worker(
            pipe,
            *pid,
            args.ui_hwnd,
            args.scope.unwrap_or(Scope::User),
            args.ms.unwrap_or(1500),
        );
        Ok(())
    } else {
        run_ui(args, tok.elevated)
    };
    elev::ev("exit", "");
    r
}

fn run_ui(args: Args, elevated: bool) -> Result<()> {
    let mut stages = vec![format!("main={:.0}", ms_since_process_start())];
    // SAFETY: 以下都是建立視窗、COM 物件的一般呼叫
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let t = ms_since_process_start();
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        stages.push(format!("factories={t:.0}->{:.0}", ms_since_process_start()));
        let t = ms_since_process_start();
        let fonts = Fonts::new(&dw)?;
        stages.push(format!(
            "fonts={t:.0}->{:.0}({})",
            ms_since_process_start(),
            fonts.family
        ));
        let t = ms_since_process_start();
        let icons = IconSources::load(&wic, args.icon.as_deref());
        stages.push(format!("icons={t:.0}->{:.0}", ms_since_process_start()));

        let flow = args.flow.unwrap_or(Flow::B);
        let work_ms = args.ms.unwrap_or(1500);
        let mut scope = args.scope.unwrap_or(Scope::User);
        let mut denied = false;
        let mut startup_fail = None;
        // 流程 c：範圍是整台電腦而且自己沒有提升，建立視窗之前就以 runas 重新啟動。
        // 新程式帶著 --ready-event，所以它自己不會再重新啟動，避免提升沒成功時一直循環
        if flow == Flow::C
            && scope == Scope::Machine
            && !elevated
            && !args.uninstall
            && args.shots.is_none()
            && args.ready_event.is_none()
        {
            match elev::relaunch_blocking(None, false, Scope::Machine, work_ms) {
                Relaunch::Ready => return Ok(()),
                Relaunch::Denied => {
                    scope = Scope::User;
                    denied = true;
                }
                Relaunch::Failed(c) => {
                    scope = Scope::User;
                    startup_fail = Some(c);
                }
            }
        }

        let dark = args.dark.unwrap_or_else(system_dark);
        let reduced = system_reduced_motion();
        let mode = if args.uninstall {
            Mode::Uninstall
        } else {
            Mode::Install
        };

        if let Some(dir) = &args.shots {
            let app = App::new(192.0, dw, fonts, strings(), mode, dark, reduced);
            return shots(dir, app, &d2d, &wic, &icons);
        }

        let t = ms_since_process_start();
        let instance = GetModuleHandleW(None)?;
        let class = w!("DewSetupExp05");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        // 有 WS_CAPTION 系統才會給陰影和圓角；標題列由 WM_NCCALCSIZE 拿掉
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let dpi = GetDpiForSystem() as f32;
        let (w, h) = (
            (W * dpi / 96.0).round() as i32,
            (H * dpi / 96.0).round() as i32,
        );
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let (x, y) = (
            work.left + (work.right - work.left - w) / 2,
            work.top + (work.bottom - work.top - h) / 2,
        );
        let title = HSTRING::from(if args.uninstall {
            "解除安裝「Haze」"
        } else {
            "安裝「Haze」"
        });
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            &title,
            style,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let real_dpi = GetDpiForWindow(hwnd) as f32;
        // 圓角、深色邊框、第一格畫好前先藏著
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const _ as _,
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let dark_bool = BOOL(dark as i32);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_bool as *const BOOL as _,
            size_of::<BOOL>() as u32,
        );
        let cloak = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            &cloak as *const BOOL as _,
            size_of::<BOOL>() as u32,
        );
        // 改了樣式要叫系統重算邊框
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        );
        stages.push(format!("window={t:.0}->{:.0}", ms_since_process_start()));

        let mut app = App::new(real_dpi, dw, fonts, strings(), mode, dark, reduced);
        app.flow = flow;
        app.scope = scope;
        app.lock = args.lock;
        app.elevated = elevated;
        app.denied = denied;
        app.work_ms = work_ms;
        if args.resume && mode == Mode::Install {
            app.resume_installing();
        }
        if let Some(c) = startup_fail {
            app.show_failure("無法開始安裝", &format!("錯誤代碼 {c}"));
        }
        APP.with(|a| *a.borrow_mut() = Some(app));
        RES.with(|r| {
            *r.borrow_mut() = Some(Res {
                d2d,
                wic,
                icons,
                gfx: None,
                first_frame: true,
                stages,
                timing_out: args.timing_out.clone(),
                auto_exit: args.auto_exit,
                ready_event: args.ready_event.clone(),
                frame_log: args.frame_log.clone(),
                frames: Vec::new(),
                last_draw: (0.0, 0.0),
            })
        });
        if real_dpi != dpi {
            let (w, h) = (
                (W * real_dpi / 96.0).round() as i32,
                (H * real_dpi / 96.0).round() as i32,
            );
            let _ = SetWindowPos(hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);

        let mut msg = MSG::default();
        loop {
            let animating = with_app(|a| a.animating()).unwrap_or(false);
            if animating {
                // 一格的順序：螢幕剛更新完就馬上算、馬上畫好送出，再利用等下一次更新的空檔處理訊息。
                // 原本是先處理訊息再畫：放手後游標在空白處移動時，每動一下 Windows 都要問一次游標在哪、
                // 設一次游標，真滑鼠回報很勤時一格會堆 3～5 輪、每輪約 1 ms，畫的時間就被擠到趕不上更新
                let tf = ms_since_process_start();
                with_app(|a| a.tick());
                render(hwnd, true);
                let tq = ms_since_process_start();
                let mut n = 0;
                // 處理訊息最多到這一格開始後 MSG_BUDGET_MS，剩下的留到下一格（滑鼠位置只看最新的，晚一格不會跑掉）
                while (n == 0 || ms_since_process_start() - tf < MSG_BUDGET_MS)
                    && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool()
                {
                    if msg.message == WM_QUIT {
                        return Ok(());
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    n += 1;
                }
                let msg_ms = ms_since_process_start() - tq;
                // 用 CPU 畫時 EndDraw 不等螢幕更新，自己等，一格對齊一次
                let tw = ms_since_process_start();
                let _ = DwmFlush();
                let wait = ms_since_process_start() - tw;
                with_res(|r| {
                    if r.frame_log.is_some() {
                        let (t0, d) = r.last_draw;
                        r.frames.push((t0, n, msg_ms, d, wait));
                        if r.frames.len() >= 60 {
                            let lines: Vec<String> = r
                                .frames
                                .drain(..)
                                .map(|(t, n, m, d, f)| {
                                    format!("{t:.1} draw={d:.2} wait={f:.2} msgs={n} msg_ms={m:.2}")
                                })
                                .collect();
                            log_line(&r.frame_log, &lines.join("\n"));
                        }
                    }
                });
            } else {
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    return Ok(());
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                // 剛從靜止進入動畫：把計時歸零，第一格不要跳
                if with_app(|a| a.animating()).unwrap_or(false) {
                    with_app(|a| a.tick());
                }
            }
            let (work, quit) = with_app(|a| (a.start_work.take(), std::mem::take(&mut a.quit)))
                .unwrap_or((None, false));
            if let Some((mode, fail, ms)) = work {
                start_install(hwnd, mode, fail, ms);
            }
            let (relaunch, open) = with_app(|a| {
                (
                    std::mem::take(&mut a.request_relaunch),
                    std::mem::take(&mut a.request_open),
                )
            })
            .unwrap_or((false, false));
            if relaunch {
                // 流程 c：執行中勾選了整台電腦，立刻以 runas 重新啟動
                elev::start_relaunch(hwnd, false, Scope::Machine, work_ms);
            }
            if open {
                open_app(hwnd);
            }
            if quit {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

// ---------- 截圖模式 ----------

fn shots(
    dir: &Path,
    mut app: App,
    d2d: &ID2D1Factory,
    wic: &IWICImagingFactory,
    icons: &IconSources,
) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let scale = 2.0;
    let (pw, ph) = ((W * scale) as u32, (H * scale) as u32);
    // SAFETY: 一般 COM 呼叫
    unsafe {
        let bmp = wic.CreateBitmap(pw, ph, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        };
        let rt = d2d.CreateWicBitmapRenderTarget(&bmp, &props)?;
        let g = Gfx::new(d2d, wic, rt, icons, ICON, 96.0 * scale)?;
        type Setup = fn(&mut App);
        let list: [(&str, Setup); 14] = [
            ("01-install", |a| a.scenario(1)),
            ("02-install-dragging", |a| a.shot_dragging(Mode::Install)),
            ("03-install-progress", |a| a.shot_working(Mode::Install)),
            ("04-install-done", |a| a.scenario(4)),
            ("05-install-failed", |a| a.scenario(5)),
            ("06-install-done-keyboard", |a| {
                a.scenario(4);
                a.shot_focus();
            }),
            ("07-install-incomplete", |a| a.scenario(6)),
            ("08-already-installed", |a| a.scenario(2)),
            ("09-uninstall", |a| a.scenario(3)),
            ("10-uninstall-dragging", |a| {
                a.shot_dragging(Mode::Uninstall)
            }),
            ("11-uninstall-done-kept", |a| a.scenario(7)),
            ("12-uninstall-done-clean", |a| a.scenario(8)),
            ("13-uninstall-incomplete", |a| a.scenario(9)),
            ("14-uninstall-progress", |a| a.shot_working(Mode::Uninstall)),
        ];
        for dark in [false, true] {
            app.dark = dark;
            for (name, setup) in &list {
                setup(&mut app);
                g.rt.BeginDraw();
                app.draw(&g);
                g.rt.EndDraw(None, None)?;
                let suffix = if dark { "-dark" } else { "" };
                save_png(wic, &bmp, &dir.join(format!("{name}{suffix}.png")))?;
            }
        }
    }
    Ok(())
}

fn save_png(wic: &IWICImagingFactory, bmp: &IWICBitmap, path: &Path) -> Result<()> {
    // SAFETY: 一般 COM 呼叫
    unsafe {
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        frame.Initialize(None)?;
        frame.WriteSource(bmp, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
    }
    Ok(())
}
