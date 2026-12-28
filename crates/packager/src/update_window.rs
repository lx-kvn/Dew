//! 安裝更新時顯示的小視窗（任務單 178）。
//!
//! 更新程式沒有其他畫面，這個視窗讓使用者知道安裝正在進行。視窗只顯示狀態，不能影響
//! 更新的流程。更新在背景執行緒執行，主執行緒只處理視窗訊息和動畫。任何一項視窗資源
//! 無法建立時，更新改在目前的執行緒執行，而且整個流程只執行一次。
//!
//! 發行版在 panic 時直接結束行程，所以畫面的程式不使用會 panic 的寫法。

use std::cell::RefCell;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ui::color::{DARK, LIGHT, Theme};
use ui::geom::rect;
use ui::i18n::Lang;
use ui::product::PRODUCT_NAME;
use ui::system::{system_dark, system_reduced_motion};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory, ID2D1Factory, ID2D1RenderTarget,
    ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmFlush, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, PAINTSTRUCT, ValidateRect,
};
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, IDC_ARROW,
    IsIconic, IsWindow, KillTimer, LoadCursorW, LoadIconW, MSG, MsgWaitForMultipleObjects,
    PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage, QS_ALLINPUT, RegisterClassW, SW_SHOW,
    SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow,
    TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_ENTERSIZEMOVE, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_PAINT, WM_QUIT, WM_SETTINGCHANGE, WM_SIZE,
    WM_TIMER, WNDCLASSW, WS_CAPTION, WS_EX_APPWINDOW, WS_OVERLAPPED,
};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR};

use crate::settings::Store;
use crate::texts;
use crate::update::{self, RunArgs};
use crate::update_panel::LOGO_D;
use crate::view::{Fonts, Gfx};
use crate::welcome::{self, Pen};
use crate::window::{make_gfx, make_round, set_dark_titlebar};

/// 背景工作結束的訊息。`wParam` 是結束代碼。
const WM_DONE: u32 = WM_APP + 1;
/// 移動視窗時系統使用自己的訊息迴圈，這段時間以計時器重畫。
const MOVE_TIMER: usize = 1;

/// 內容的大小，單位是 DIP。
const WIDTH: f32 = 360.0;
const HEIGHT: f32 = 122.0;
/// 說明最多幾行。
const BODY_LINES: usize = 2;

/// 色塊寬度和軌道寬度的比例。
const BLOCK: f32 = 0.3;
/// 色塊移動一次的秒數。
const PERIOD: f32 = 1.4;
/// 減少動態時，透明度變化一次的秒數。
const PULSE_PERIOD: f32 = 2.0;

/// 兩格之間最短的時間。等待垂直同步立即返回時，避免忙碌迴圈。
const MIN_FRAME: Duration = Duration::from_millis(5);
const FRAME: Duration = Duration::from_millis(15);

fn logo_rect() -> D2D_RECT_F {
    rect(24.0, 24.0, 24.0 + LOGO_D, 24.0 + LOGO_D)
}

fn title_rect() -> D2D_RECT_F {
    rect(82.0, 24.0, 336.0, 46.0)
}

fn body_rect() -> D2D_RECT_F {
    rect(82.0, 48.0, 336.0, 84.0)
}

fn bar_rect() -> D2D_RECT_F {
    rect(24.0, 92.0, 336.0, 98.0)
}

/// 開始動畫 `t` 秒後，色塊在軌道中的左右比例。超出軌道的部分已經裁掉。
pub fn segment(t: f32) -> (f32, f32) {
    let p = t.rem_euclid(PERIOD) / PERIOD;
    // 開始和結束的速度是 0。
    let eased = p * p * (3.0 - 2.0 * p);
    let left = -BLOCK + (1.0 + BLOCK) * eased;
    (left.clamp(0.0, 1.0), (left + BLOCK).clamp(0.0, 1.0))
}

/// 減少動態時，整條軌道的透明度。
fn pulse(t: f32) -> f32 {
    0.7 + 0.3 * (std::f32::consts::TAU * t / PULSE_PERIOD).cos()
}

/// 正常模式在安裝期間不可以關閉，截圖模式可以。
fn close_allowed(preview: bool) -> bool {
    preview
}

// ---------- 執行的順序 ----------

/// 背景工作的通知方式。
type Notify = Box<dyn FnOnce(i32) + Send>;
/// 背景執行緒執行的內容。
type Task = Box<dyn FnOnce() -> i32 + Send>;

/// 顯示中的視窗。測試以其他實作替換。
trait Frame {
    /// 視窗代碼。
    fn owner(&self) -> isize;
    /// 背景工作結束時呼叫傳回的函式。
    fn notifier(&self) -> Notify;
    /// 處理視窗訊息，直到工作結束或視窗消失。傳回時視窗已經關閉。
    fn wait(self, finished: &dyn Fn() -> bool);
}

/// 更新程式的入口。傳回結束代碼。
pub fn run(args: &RunArgs) -> i32 {
    let args = args.clone();
    drive(
        || {
            let lang = Store::for_user()
                .map(|store| store.load())
                .unwrap_or_default()
                .language
                .lang();
            Window::open(lang, None, false)
        },
        |task| thread::Builder::new().spawn(task),
        move |owner| update::run(&args, owner),
    )
}

/// 有視窗時在背景執行緒執行 `job`，否則在目前的執行緒執行。`job` 只執行一次。
/// `job` 發生 panic 時結束代碼是 1。
fn drive<F: Frame>(
    open: impl FnOnce() -> Option<F>,
    spawn: impl FnOnce(Task) -> io::Result<JoinHandle<i32>>,
    job: impl FnOnce(Option<isize>) -> i32 + Send + 'static,
) -> i32 {
    // 無法建立執行緒時，傳給執行緒的內容會被丟棄，所以工作另外保存。
    let slot = Arc::new(Mutex::new(Some(job)));
    // 建立視窗時發生 panic，也當作無法建立。
    let Some(frame) = catch_unwind(AssertUnwindSafe(open)).ok().flatten() else {
        return take_and_run(&slot, None);
    };
    let owner = frame.owner();
    let notify = frame.notifier();
    let held = Arc::clone(&slot);
    let task: Task = Box::new(move || {
        let code = take_and_run(&held, Some(owner));
        notify(code);
        code
    });
    match spawn(task) {
        Ok(worker) => {
            frame.wait(&|| worker.is_finished());
            // 訊息迴圈意外結束時，也在這裡等待背景工作完成。
            worker.join().unwrap_or(1)
        }
        Err(_) => {
            // 沒有回應的視窗要先關閉。
            drop(frame);
            take_and_run(&slot, None)
        }
    }
}

fn take_and_run<J: FnOnce(Option<isize>) -> i32>(
    slot: &Mutex<Option<J>>,
    owner: Option<isize>,
) -> i32 {
    let job = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
    job.and_then(|job| catch_unwind(AssertUnwindSafe(|| job(owner))).ok())
        .unwrap_or(1)
}

/// 給截圖用：只顯示視窗，不執行更新。
#[cfg(update_test)]
pub fn preview(dark: Option<bool>, lang: Lang) -> i32 {
    let Some(window) = Window::open(lang, dark, true) else {
        return 1;
    };
    window.wait(&|| false);
    0
}

// ---------- 視窗 ----------

/// 畫畫需要的狀態。只在主執行緒使用。
struct State {
    d2d: ID2D1Factory,
    fonts: Fonts,
    round: ID2D1StrokeStyle,
    /// 無法建立時不畫圖示。
    wic: Option<IWICImagingFactory>,
    gfx: Option<Gfx>,
    dpi: f32,
    lang: Lang,
    dark: bool,
    forced_dark: Option<bool>,
    reduced: bool,
    preview: bool,
    started: Instant,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// 狀態正被使用時不做任何事。
fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

impl State {
    fn new(lang: Lang, forced_dark: Option<bool>, preview: bool) -> Option<Self> {
        // SAFETY: 一般 COM 呼叫
        let (d2d, dw) = unsafe {
            let d2d: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            (d2d, dw)
        };
        let fonts = Fonts::new(&dw, lang).ok()?;
        let round = make_round(&d2d).ok()?;
        // SAFETY: COM 已經在這個執行緒初始化
        let wic =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok();
        Some(Self {
            d2d,
            fonts,
            round,
            wic,
            gfx: None,
            dpi: 96.0,
            lang,
            dark: forced_dark.unwrap_or_else(system_dark),
            forced_dark,
            reduced: system_reduced_motion(),
            preview,
            started: Instant::now(),
        })
    }

    /// 需要時建立畫圖資源。
    fn prepare(&mut self, hwnd: HWND) -> Option<()> {
        if self.gfx.is_none() {
            let mut g = make_gfx(&self.d2d, hwnd, self.dpi, &self.round).ok()?;
            g.logo_small = self.wic.as_ref().and_then(|wic| {
                let rt: ID2D1RenderTarget = g.rt.cast().ok()?;
                let source = welcome::logo(wic)?;
                welcome::scaled(wic, &rt, &source, LOGO_D, self.dpi).ok()
            });
            self.gfx = Some(g);
        }
        Some(())
    }

    /// 繪圖失敗時忽略這一次，下次重新建立畫圖資源。
    fn render(&mut self, hwnd: HWND) {
        if self.prepare(hwnd).is_none() {
            return;
        }
        let Some(g) = &self.gfx else {
            return;
        };
        let theme = if self.dark { DARK } else { LIGHT };
        let t = |period: f32| (self.started.elapsed().as_secs_f64() % f64::from(period)) as f32;
        // SAFETY: BeginDraw 和 EndDraw 成對
        let drawn = unsafe {
            g.rt.BeginDraw();
            g.rt.Clear(Some(&theme.box_bg));
            self.draw(g, &theme, t(PERIOD), t(PULSE_PERIOD));
            g.rt.EndDraw(None, None)
        };
        if drawn.is_err() {
            self.gfx = None;
        }
    }

    fn draw(&self, g: &Gfx, theme: &Theme, slide: f32, fade: f32) {
        let pen = Pen { g, alpha: 1.0 };
        pen.bitmap(g.logo_small.as_ref(), logo_rect());
        pen.text(
            texts::INSTALLING_TITLE.get(self.lang),
            &self.fonts.heading,
            title_rect(),
            theme.text,
        );
        let body = body_rect();
        let shown = self.fonts.fit(
            texts::INSTALLING_BODY.get(self.lang),
            &self.fonts.hint,
            body.right - body.left,
            BODY_LINES,
        );
        pen.text(&shown, &self.fonts.hint, body, theme.sub);
        let bar = bar_rect();
        pen.fill(bar, 3.0, theme.track);
        if self.reduced {
            let pen = Pen {
                g,
                alpha: pulse(fade),
            };
            pen.fill(bar, 3.0, theme.progress);
            return;
        }
        let (from, to) = segment(slide);
        let width = bar.right - bar.left;
        let block = rect(
            bar.left + width * from,
            bar.top,
            bar.left + width * to,
            bar.bottom,
        );
        let shown_width = block.right - block.left;
        if shown_width >= 0.5 {
            pen.fill(block, 3.0f32.min(shown_width / 2.0), theme.progress);
        }
    }
}

/// 這個執行緒的 COM。離開範圍時解除。
struct Com;

impl Com {
    fn new() -> Option<Self> {
        // SAFETY: 成功時由 `drop` 解除
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .is_ok()
            .then_some(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: 和 `new` 中成功的 CoInitializeEx 成對
        unsafe { CoUninitialize() };
    }
}

struct Window {
    hwnd: HWND,
    /// 欄位在 `Drop::drop` 之後釋放，所以畫圖的 COM 物件先釋放。
    _com: Com,
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: 這個視窗由目前的執行緒建立
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        STATE.with(|s| {
            if let Ok(mut s) = s.try_borrow_mut() {
                *s = None;
            }
        });
    }
}

impl Window {
    /// 建立視窗，畫好第一格之後顯示。任何一步失敗時是 `None`。
    fn open(lang: Lang, forced_dark: Option<bool>, preview: bool) -> Option<Self> {
        // SAFETY: 只設定目前行程的縮放方式。已經設定過時呼叫失敗，不影響之後的程式。
        let _ =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let com = Com::new()?;
        let state = State::new(lang, forced_dark, preview)?;
        let dark = state.dark;
        let style = WS_OVERLAPPED | WS_CAPTION;
        let ex_style = WS_EX_APPWINDOW;
        // SAFETY: 建立視窗的一般呼叫。字串和結構在呼叫期間有效。
        let (hwnd, area) = unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            let class_name = HSTRING::from(format!("{PRODUCT_NAME}Update"));
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                // 1 是 build.rs 放進 exe 的圖示群組。
                hIcon: LoadIconW(
                    Some(instance.into()),
                    PCWSTR(std::ptr::without_provenance(1)),
                )
                .unwrap_or_default(),
                ..Default::default()
            });
            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return None;
            }
            let area = info.rcWork;
            // 先建立在目標螢幕上，才能取得這個螢幕的縮放比例。
            let hwnd = CreateWindowExW(
                ex_style,
                PCWSTR(class_name.as_ptr()),
                &HSTRING::from(PRODUCT_NAME),
                style,
                area.left,
                area.top,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .ok()?;
            (hwnd, area)
        };
        let window = Self { hwnd, _com: com };
        // SAFETY: 這個視窗由上面建立
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let (width, height) = outer_size(style, ex_style, dpi);
        // SAFETY: 這個視窗由上面建立
        unsafe {
            SetWindowPos(
                hwnd,
                None,
                area.left + (area.right - area.left - width) / 2,
                area.top + (area.bottom - area.top - height) / 2,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
            .ok()?;
        }
        set_dark_titlebar(hwnd, dark);
        STATE.with(|s| {
            *s.try_borrow_mut().ok()? = Some(State {
                dpi: dpi as f32,
                ..state
            });
            Some(())
        })?;
        with_state(|s| s.prepare(hwnd))??;
        cloak(hwnd, true);
        // SAFETY: 這個視窗由上面建立
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        with_state(|s| s.render(hwnd));
        // SAFETY: 這個視窗由上面建立
        unsafe {
            let _ = ValidateRect(Some(hwnd), None);
        }
        cloak(hwnd, false);
        // SAFETY: 這個視窗由上面建立
        unsafe {
            let _ = SetForegroundWindow(hwnd);
        }
        Some(window)
    }
}

impl Frame for Window {
    fn owner(&self) -> isize {
        self.hwnd.0 as isize
    }

    fn notifier(&self) -> Notify {
        let owner = self.owner();
        Box::new(move |code| {
            // SAFETY: 視窗已經不存在時呼叫只會失敗。
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(owner as *mut _)),
                    WM_DONE,
                    WPARAM(code as usize),
                    LPARAM(0),
                )
            };
        })
    }

    fn wait(self, finished: &dyn Fn() -> bool) {
        let hwnd = self.hwnd;
        let mut msg = MSG::default();
        // SAFETY: 這個執行緒的訊息迴圈，視窗由這個執行緒建立。
        unsafe {
            while !finished() && IsWindow(Some(hwnd)).as_bool() {
                let start = Instant::now();
                let visible = !IsIconic(hwnd).as_bool();
                if visible {
                    with_state(|s| s.render(hwnd));
                    let _ = ValidateRect(Some(hwnd), None);
                }
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        return;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if visible && DwmFlush().is_ok() {
                    let spent = start.elapsed();
                    if spent < MIN_FRAME {
                        thread::sleep(FRAME - spent);
                    }
                } else {
                    // 最小化或無法等待垂直同步時，等待訊息或時間到。
                    let wait = if visible { FRAME.as_millis() } else { 100 };
                    MsgWaitForMultipleObjects(None, false, wait as u32, QS_ALLINPUT);
                }
            }
        }
    }
}

/// 整個視窗（含標題列和邊框）在這個 DPI 下的像素大小。
fn outer_size(style: WINDOW_STYLE, ex_style: WINDOW_EX_STYLE, dpi: u32) -> (i32, i32) {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: (WIDTH * dpi as f32 / 96.0).round() as i32,
        bottom: (HEIGHT * dpi as f32 / 96.0).round() as i32,
    };
    // SAFETY: rc 是本函式擁有的
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, ex_style, dpi);
    }
    (rc.right - rc.left, rc.bottom - rc.top)
}

/// 隱藏或顯示已經呼叫 `ShowWindow` 的視窗內容。
fn cloak(hwnd: HWND, on: bool) {
    let value = BOOL(on as i32);
    // SAFETY: 參數大小正確
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            &value as *const BOOL as _,
            size_of::<BOOL>() as u32,
        );
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: 標準的 WM_PAINT 處理
            unsafe { BeginPaint(hwnd, &mut ps) };
            with_state(|s| s.render(hwnd));
            // SAFETY: 和 BeginPaint 成對
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if with_state(|s| close_allowed(s.preview)).unwrap_or(false) {
                // SAFETY: 本視窗
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_DONE => {
            // SAFETY: 本視窗
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_ENTERSIZEMOVE => {
            // SAFETY: 本視窗
            unsafe { SetTimer(Some(hwnd), MOVE_TIMER, FRAME.as_millis() as u32, None) };
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => {
            // SAFETY: 本視窗
            unsafe {
                let _ = KillTimer(Some(hwnd), MOVE_TIMER);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            with_state(|s| s.render(hwnd));
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let dark = with_state(|s| {
                s.reduced = system_reduced_motion();
                s.dark = s.forced_dark.unwrap_or_else(system_dark);
                s.dark
            });
            if let Some(dark) = dark {
                set_dark_titlebar(hwnd, dark);
            }
            // SAFETY: 本視窗；其他處理交給系統
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_DPICHANGED => {
            let dpi = (wp.0 & 0xffff) as f32;
            // SAFETY: lParam 指向系統建議的新視窗位置
            let r = unsafe { *(lp.0 as *const RECT) };
            with_state(|s| {
                s.dpi = dpi;
                s.gfx = None;
            });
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
            with_state(|s| s.gfx = None);
            LRESULT(0)
        }
        WM_DESTROY => {
            // 正常模式不送出結束訊息迴圈的訊息。無法建立執行緒時，更新在這個執行緒執行，
            // 佇列中不可以留下 `WM_QUIT`。
            if with_state(|s| s.preview).unwrap_or(false) {
                // SAFETY: 結束訊息迴圈
                unsafe { PostQuitMessage(0) };
            }
            LRESULT(0)
        }
        // SAFETY: 其他訊息交給系統預設處理
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use ui::text;

    const LANGS: [Lang; 4] = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
    }

    #[test]
    fn 色塊的位置() {
        assert_eq!(segment(0.0), (0.0, 0.0));
        assert!(close(segment(PERIOD / 2.0), (0.35, 0.65)));
        assert!(close(segment(PERIOD - 0.001), (1.0, 1.0)));
        assert!(close(segment(PERIOD), (0.0, 0.0)));
        assert!(close(segment(PERIOD * 1.5), segment(PERIOD * 0.5)));
        for i in 0..1000 {
            let (left, right) = segment(i as f32 * 0.01);
            assert!(0.0 <= left && left <= right && right <= 1.0, "{i}");
        }
    }

    #[test]
    fn 減少動態時的透明度() {
        assert!((pulse(0.0) - 1.0).abs() < 1e-6);
        assert!((pulse(1.0) - 0.4).abs() < 1e-6);
        assert!((pulse(2.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn 正常模式忽略關閉_截圖模式可以關閉() {
        assert!(!close_allowed(false));
        assert!(close_allowed(true));
    }

    #[test]
    fn 版面在視窗內而且不重疊() {
        let items = [logo_rect(), title_rect(), body_rect(), bar_rect()];
        for (i, a) in items.iter().enumerate() {
            assert!(
                a.left >= 0.0 && a.top >= 0.0 && a.right <= WIDTH && a.bottom <= HEIGHT,
                "第 {i} 項超出視窗"
            );
            for (j, b) in items.iter().enumerate().skip(i + 1) {
                let overlap =
                    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
                assert!(!overlap, "第 {i} 和第 {j} 項重疊");
            }
        }
    }

    #[test]
    fn 四種語言的文字符合行數() {
        // SAFETY: 一般 COM 呼叫
        let dw: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap();
        for lang in LANGS {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let title = texts::INSTALLING_TITLE.get(lang);
            let width = title_rect().right - title_rect().left;
            let (measured, _) = text::measure(&dw, title, &fonts.heading, 1000.0);
            assert!(measured <= width, "{lang:?} 標題放不下一行：{measured}");
            let body = body_rect();
            let width = body.right - body.left;
            let (_, line) = text::measure(&dw, "Ag字", &fonts.hint, width);
            let (_, height) =
                text::measure(&dw, texts::INSTALLING_BODY.get(lang), &fonts.hint, width);
            assert!(
                height <= line * BODY_LINES as f32 + 0.5,
                "{lang:?} 超過兩行"
            );
            assert!(height <= body.bottom - body.top, "{lang:?} 太高");
        }
    }

    /// 不建立視窗的替代品。`wait` 等待通知，確認通知確實送出。
    struct Fake {
        sender: mpsc::Sender<i32>,
        receiver: mpsc::Receiver<i32>,
        notified: Arc<Mutex<Option<i32>>>,
    }

    impl Fake {
        fn new() -> (Self, Arc<Mutex<Option<i32>>>) {
            let (sender, receiver) = mpsc::channel();
            let notified = Arc::new(Mutex::new(None));
            let fake = Self {
                sender,
                receiver,
                notified: Arc::clone(&notified),
            };
            (fake, notified)
        }
    }

    impl Frame for Fake {
        fn owner(&self) -> isize {
            1234
        }

        fn notifier(&self) -> Notify {
            let sender = self.sender.clone();
            Box::new(move |code| {
                let _ = sender.send(code);
            })
        }

        fn wait(self, _: &dyn Fn() -> bool) {
            let code = self.receiver.recv_timeout(Duration::from_secs(10)).ok();
            *self.notified.lock().unwrap() = code;
        }
    }

    fn spawn(task: Task) -> io::Result<JoinHandle<i32>> {
        thread::Builder::new().spawn(task)
    }

    /// 記錄執行次數和收到的視窗代碼的工作。
    fn job(
        count: &Arc<AtomicUsize>,
        owner: &Arc<Mutex<Vec<Option<isize>>>>,
    ) -> impl FnOnce(Option<isize>) -> i32 + Send + 'static {
        let (count, owner) = (Arc::clone(count), Arc::clone(owner));
        move |value| {
            count.fetch_add(1, Ordering::SeqCst);
            owner.lock().unwrap().push(value);
            7
        }
    }

    #[test]
    fn 有視窗時工作執行一次並通知視窗() {
        let (count, owner) = Default::default();
        let (fake, notified) = Fake::new();
        assert_eq!(drive(|| Some(fake), spawn, job(&count, &owner)), 7);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(*owner.lock().unwrap(), [Some(1234)]);
        assert_eq!(*notified.lock().unwrap(), Some(7));
    }

    #[test]
    fn 視窗無法建立時工作執行一次() {
        let (count, owner) = Default::default();
        let code = drive(
            || None::<Fake>,
            |_| panic!("沒有視窗時不建立執行緒"),
            job(&count, &owner),
        );
        assert_eq!(code, 7);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(*owner.lock().unwrap(), [None]);
    }

    #[test]
    fn 建立視窗時_panic_工作執行一次() {
        let (count, owner) = Default::default();
        let code = drive(
            || -> Option<Fake> { panic!("測試") },
            spawn,
            job(&count, &owner),
        );
        assert_eq!(code, 7);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(*owner.lock().unwrap(), [None]);
    }

    #[test]
    fn 執行緒無法建立時工作執行一次() {
        let (count, owner) = Default::default();
        let (fake, notified) = Fake::new();
        let code = drive(
            || Some(fake),
            |task| {
                drop(task);
                Err(io::Error::other("無法建立執行緒"))
            },
            job(&count, &owner),
        );
        assert_eq!(code, 7);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(*owner.lock().unwrap(), [None]);
        assert_eq!(*notified.lock().unwrap(), None);
    }

    // 只在測試版有效。發行版的設定是 `panic = "abort"`。
    #[test]
    fn 工作發生_panic_時傳回_1() {
        let (fake, notified) = Fake::new();
        assert_eq!(drive(|| Some(fake), spawn, |_| panic!("測試")), 1);
        assert_eq!(*notified.lock().unwrap(), Some(1));
        assert_eq!(drive(|| None::<Fake>, spawn, |_| panic!("測試")), 1);
    }
}
