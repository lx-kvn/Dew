//! 實驗 05：安裝畫面雛形。照舊專案的畫面用 Win32 + Direct2D + DirectWrite 自己畫，
//! 所有狀態都做出來（安裝、進度、完成、失敗、已經裝過、解除安裝、留下的檔案），
//! 安裝是假的（背景執行緒睡覺），不會動到任何檔案。
//!
//! 參數：
//!   --icon <exe 或 ico>   App 圖示從哪裡挖（沒給就用 Windows 內建的「應用程式」圖示）
//!   --uninstall           一開始就是解除安裝畫面
//!   --dark / --light      不跟系統，強制深色／淺色
//!   --timing-out <檔案>    寫下開啟時間
//!   --auto-exit           畫完第一格就結束（量開啟時間用）
//!   --shots <資料夾>       不開視窗，把每個畫面存成 PNG（2 倍大小）
//!
//! 開發用的鍵見 README。
#![windows_subsystem = "windows"]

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

use gfx::{Fonts, Gfx, IconSources};
use ui::{App, Fail, H, Hit, ICON, Mode, Strings, W};

const WM_PROGRESS: u32 = WM_APP + 1;
const WM_DONE: u32 = WM_APP + 2;

// ---------- 開啟時間 ----------

fn ms_since_process_start() -> f64 {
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
            // SAFETY: 系統內建游標，不用釋放
            unsafe {
                if let Ok(c) = LoadCursorW(None, IDC_ARROW) {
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
            with_app(|a| a.work_progress(wp.0 as f32 / 1000.0));
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DONE => {
            let f = match wp.0 {
                1 => Fail::RolledBack,
                2 => Fail::Incomplete,
                _ => Fail::None,
            };
            with_app(|a| a.work_done(f));
            invalidate(hwnd);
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
        WM_DESTROY => {
            // SAFETY: 結束訊息迴圈
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: 其他訊息交給系統預設處理
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// 假安裝：背景執行緒睡覺，一邊回報進度。
fn spawn_work(hwnd: HWND, fail: Fail, ms: u32) {
    let h = hwnd.0 as usize;
    std::thread::spawn(move || {
        let steps = (ms / 30).max(1);
        for i in 1..=steps {
            std::thread::sleep(std::time::Duration::from_millis((ms / steps) as u64));
            // SAFETY: 視窗關掉的話 PostMessage 只會失敗，不會出事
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
        // SAFETY: 同上
        unsafe {
            let _ = PostMessageW(Some(HWND(h as _)), WM_DONE, WPARAM(code), LPARAM(0));
        }
    });
}

fn strings() -> Strings {
    Strings {
        name: "Haze".into(),
        version: "0.2.0".into(),
    }
}

fn main() -> Result<()> {
    let args = parse_args();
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

        APP.with(|a| {
            *a.borrow_mut() = Some(App::new(
                real_dpi,
                dw,
                fonts,
                strings(),
                mode,
                dark,
                reduced,
            ))
        });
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
            if let Some((_, fail, ms)) = work {
                spawn_work(hwnd, fail, ms);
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
