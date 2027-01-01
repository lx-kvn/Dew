//! 視窗和訊息迴圈：建視窗、DPI、深淺色、「減少動態」偵測、每格動畫的節奏、輸入轉給 `view::App`。

use std::cell::{Cell, RefCell};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, Result};

use super::clipboard;
use super::gfx::{BackgroundSources, Fonts, Gfx, IconSources, arrow_kind};
use super::texts;
use super::view::{Action, App, ICON, InUseSlot, RecycledSlot, ScrollKey};
use super::{Arrow, Mode, Outcome, Recycled, Screen, Worker, pick};
use crate::busy::BusyApp;
use crate::product::PRODUCT_NAME;
use ui::system::{
    disable_ime, ms_since_process_start, system_dark, system_high_contrast, system_reduced_motion,
};

const WM_PROGRESS: u32 = WM_APP + 1;
const WM_DONE: u32 = WM_APP + 2;
const WM_IN_USE: u32 = WM_APP + 3;
const WM_FOREGROUND: u32 = WM_APP + 4;
/// 桌面捷徑的操作結果，`WPARAM` 是 [`desktop_code`] 的值
const WM_DESKTOP: u32 = WM_APP + 5;
/// 暫時置頂的保險計時器：寫檔程式一直沒有回報時也要取消置頂
const TOPMOST_TIMER: usize = 1;
/// 安裝中讓進度條緩慢前進的計時器。
const CREEP_TIMER: usize = 2;
const CREEP_TIMER_MS: u32 = 100;
/// 等待顯示拖曳以外操作說明的計時器。
const HINT_TIMER: usize = 3;
const HINT_TIMER_MS: u32 = 500;
/// 移到資源回收筒做完了
const WM_RECYCLED: u32 = WM_APP + 6;

/// 給 `Worker` 的執行緒用的回報管道，可以複製、可以帶到別的執行緒。
/// 視窗已經關掉時回報不會出事，只是沒人收。
#[derive(Clone)]
pub struct Notifier {
    hwnd: usize,
    inbox: Arc<Mutex<Option<Outcome>>>,
    /// 倒數前檢查的結果放這裡：（第幾次倒數，程式名稱）
    busy: InUseSlot,
    /// 這個 Notifier 是給第幾次倒數的檢查用的（`Worker::start` 用不到）
    check: u32,
    /// 移到資源回收筒的結果放這裡
    recycled: RecycledSlot,
}

impl Notifier {
    /// 安裝畫面的視窗。給 `ShellExecuteExW` 當擁有者用，不要拿來直接操作視窗。
    pub fn hwnd(&self) -> HWND {
        HWND(self.hwnd as _)
    }

    /// 回報進度，`fraction` 是 0.0～1.0。進度條只會往前。
    pub fn progress(&self, fraction: f32) {
        let permille = (fraction.clamp(0.0, 1.0) * 1000.0).round() as usize;
        // SAFETY: 視窗關掉的話 PostMessage 只會失敗，不會出事
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as _)),
                WM_PROGRESS,
                WPARAM(permille),
                LPARAM(0),
            );
        }
    }

    /// 回報結果。整個流程只能呼叫一次。
    pub fn done(&self, outcome: Outcome) {
        if let Ok(mut slot) = self.inbox.lock() {
            *slot = Some(outcome);
        }
        // SAFETY: 同上
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as _)), WM_DONE, WPARAM(0), LPARAM(0));
        }
    }

    /// `Worker::recycle_kept` 做完時呼叫。`None` 代表無法得知結果。
    pub fn recycled(&self, result: Option<Recycled>) {
        if let Ok(mut slot) = self.recycled.lock() {
            *slot = Some(result);
        }
        // SAFETY: 視窗關掉的話 PostMessage 只會失敗，不會出事
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as _)),
                WM_RECYCLED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    /// 寫檔程式已經交還前景的權利（`AllowSetForegroundWindow`）。
    /// 畫面會把自己拉到前景並取消暫時置頂。
    pub fn foreground(&self) {
        // SAFETY: 視窗關掉的話 PostMessage 只會失敗，不會出事
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as _)),
                WM_FOREGROUND,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    /// `Worker::set_desktop_shortcut` 做完時呼叫。`Some` 是操作之後的實際狀態。
    /// `None` 表示無法得知狀態，而且之後也不能再操作。
    pub fn desktop_shortcut(&self, state: Option<bool>) {
        // SAFETY: 視窗關掉的話 PostMessage 只會失敗，不會出事
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as _)),
                WM_DESKTOP,
                WPARAM(desktop_code(state)),
                LPARAM(0),
            );
        }
    }

    /// `Worker::check` 查到有程式開著要刪的檔案時呼叫（沒有就不用呼叫）。
    /// 畫面還在同一次倒數裡才會停掉倒數、換到「正在執行」頁。
    pub fn in_use(&self, apps: Vec<BusyApp>) {
        if let Ok(mut slot) = self.busy.lock() {
            *slot = Some((self.check, apps));
        }
        // SAFETY: 同上
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as _)), WM_IN_USE, WPARAM(0), LPARAM(0));
        }
    }
}

/// [`WM_DESKTOP`] 的 `WPARAM`：0 是沒有捷徑，1 是有捷徑，2 是無法得知。
fn desktop_code(state: Option<bool>) -> usize {
    match state {
        Some(false) => 0,
        Some(true) => 1,
        None => 2,
    }
}

/// [`desktop_code`] 的反向轉換。其他數值傳回 `None`，視窗忽略這則訊息。
fn desktop_state(code: usize) -> Option<Option<bool>> {
    match code {
        0 => Some(Some(false)),
        1 => Some(Some(true)),
        2 => Some(None),
        _ => None,
    }
}

/// 開發和量測用的選項，正式流程用 [`run`] 就好。
#[derive(Default)]
pub struct RunOptions {
    /// 不跟系統，強制深色（`Some(true)`）或淺色（`Some(false)`）
    pub dark: Option<bool>,
    /// 動畫中每一格寫一行：開始時間、畫多久、等螢幕多久、處理幾則訊息（ms），每 60 格寫一次
    pub frame_log: Option<PathBuf>,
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

// ---------- 共用資源 ----------

struct Res {
    d2d: ID2D1Factory,
    wic: IWICImagingFactory,
    icons: IconSources,
    background: BackgroundSources,
    /// 安裝畫面指定的箭頭和有沒有設定背景圖，決定畫哪一種箭頭
    arrow: Arrow,
    background_set: bool,
    /// [`RunOptions::dark`] 指定的深淺色。`None` 是跟系統
    forced_dark: Option<bool>,
    /// 系統的高對比。開啟時不畫背景圖
    high_contrast: bool,
    gfx: Option<Gfx>,
    first_frame: bool,
    /// 動畫中每一格：開始時間、處理了幾則訊息、處理訊息多久、畫多久、等螢幕多久（ms），攢一批再寫檔
    frame_log: Option<PathBuf>,
    frames: Vec<(f64, u32, f64, f64, f64)>,
    /// 這一格什麼時候開始畫、畫多久
    last_draw: (f64, f64),
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static RES: RefCell<Option<Res>> = const { RefCell::new(None) };
    /// 視窗現在是不是暫時設成最上層
    static TOPMOST: Cell<bool> = const { Cell::new(false) };
    /// [`CREEP_TIMER`] 上次處理的時間。`None` 代表計時器沒有啟動。
    static CREEP_LAST: Cell<Option<Instant>> = const { Cell::new(None) };
    /// [`HINT_TIMER`] 上次處理的時間。`None` 代表計時器沒有啟動。
    static HINT_LAST: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// 取消暫時置頂。沒有置頂時什麼都不做。
fn release_topmost(hwnd: HWND) {
    if !TOPMOST.with(|t| t.replace(false)) {
        return;
    }
    // SAFETY: hwnd 是本程式建立、還活著的視窗
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_NOTOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let _ = KillTimer(Some(hwnd), TOPMOST_TIMER);
    }
}

/// 計時器上次處理的時間。`None` 代表沒有啟動。
type TimerLast = std::thread::LocalKey<Cell<Option<Instant>>>;

/// 依照畫面的狀態啟動或停止需要計算經過時間的計時器。
fn sync_timers(hwnd: HWND) {
    let (creeping, waiting) =
        with_app(|a| (a.creeping(), a.hint_waiting())).unwrap_or((false, false));
    sync_timer(hwnd, CREEP_TIMER, CREEP_TIMER_MS, &CREEP_LAST, creeping);
    sync_timer(hwnd, HINT_TIMER, HINT_TIMER_MS, &HINT_LAST, waiting);
}

/// 狀態沒有改變時不呼叫 `SetTimer`，否則計時會一直重新開始。
fn sync_timer(hwnd: HWND, id: usize, ms: u32, last: &'static TimerLast, wanted: bool) {
    if wanted == last.with(Cell::get).is_some() {
        return;
    }
    if wanted {
        // SAFETY: 本視窗的計時器
        unsafe { SetTimer(Some(hwnd), id, ms, None) };
        last.with(|c| c.set(Some(Instant::now())));
    } else {
        stop_timer(hwnd, id, last);
    }
}

fn stop_timer(hwnd: HWND, id: usize, last: &'static TimerLast) {
    if last.with(Cell::take).is_some() {
        // SAFETY: 本視窗的計時器
        unsafe {
            let _ = KillTimer(Some(hwnd), id);
        }
    }
}

/// 距離上次處理這個計時器經過的秒數。計時器已經停止時是 `None`。
fn timer_elapsed(last: &'static TimerLast) -> Option<f32> {
    let then = last.with(Cell::get)?;
    let now = Instant::now();
    last.with(|c| c.set(Some(now)));
    Some((now - then).as_secs_f32())
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn with_res<R>(f: impl FnOnce(&mut Res) -> R) -> Option<R> {
    RES.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

/// 依系統的深淺色和高對比決定要不要畫背景圖、畫哪一張，並同步視窗邊框的深淺色。
/// 同時丟掉畫圖資源，讓下一格依新的圖片重建。
fn apply_backdrop(hwnd: HWND) {
    let Some(dark) = with_app(|a| a.dark) else {
        return;
    };
    let Some((luminance, arrow)) = with_res(|r| {
        r.gfx = None;
        let luminance = if r.high_contrast {
            None
        } else {
            r.background.pick(dark).map(|p| p.luminance)
        };
        let arrow = arrow_kind(
            &r.arrow,
            r.icons.arrow.is_some(),
            r.high_contrast,
            r.background_set,
            r.background.pick(dark).is_some(),
        );
        (luminance, arrow)
    }) else {
        return;
    };
    let effective = with_app(|a| {
        a.set_backdrop(luminance);
        a.set_arrow(arrow);
        a.is_dark()
    });
    if let Some(dark) = effective {
        set_dark_frame(hwnd, dark);
    }
}

fn set_dark_frame(hwnd: HWND, dark: bool) {
    let dark_bool = BOOL(dark as i32);
    // SAFETY: hwnd 是本程式的視窗，參數大小正確
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_bool as *const BOOL as _,
            size_of::<BOOL>() as u32,
        );
    }
}

fn render(hwnd: HWND, pace: bool) {
    let (dpi, animating, dark) =
        with_app(|a| (a.dpi, a.animating(), a.dark)).unwrap_or((96.0, false, false));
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
                let picture = (!r.high_contrast)
                    .then(|| r.background.pick(dark))
                    .flatten();
                let sample = with_app(|a| a.stage_sample()).flatten();
                let background = picture.map(|p| (p, sample.as_ref()));
                Gfx::new(&r.d2d, &r.wic, rt, &r.icons, ICON, dpi, background)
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
        }
    });
}

/// 視窗在 `dpi` 下的實體像素大小。
fn pixels((w, h): (f32, f32), dpi: f32) -> (i32, i32) {
    (
        (w * dpi / 96.0).round() as i32,
        (h * dpi / 96.0).round() as i32,
    )
}

/// 大小為 `size`（DIP）的視窗要放進 `work`（實體像素的寬和高）時使用的 DPI。放得下時就是
/// `dpi`，放不下時降低到剛好放得下，版面的 DIP 座標不改變。
pub(super) fn fit_dpi(size: (f32, f32), dpi: f32, work: (i32, i32)) -> f32 {
    let (w, h) = pixels(size, dpi);
    if (w <= work.0 && h <= work.1) || work.0 <= 0 || work.1 <= 0 {
        return dpi;
    }
    96.0 * (work.0 as f32 / size.0).min(work.1 as f32 / size.1)
}

fn extent(r: &RECT) -> (i32, i32) {
    (r.right - r.left, r.bottom - r.top)
}

fn centered(area: &RECT, w: i32, h: i32) -> (i32, i32) {
    let (aw, ah) = extent(area);
    (area.left + (aw - w) / 2, area.top + (ah - h) / 2)
}

fn work_area(monitor: HMONITOR) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: info 是本函式擁有的，cbSize 已經設定
    unsafe { GetMonitorInfoW(monitor, &mut info) }
        .as_bool()
        .then_some(info.rcWork)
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
            let drag = with_app(|a| {
                a.drags_window(pt.x as f32 * 96.0 / a.dpi, pt.y as f32 * 96.0 / a.dpi)
            })
            .unwrap_or(false);
            // 按在最上面那條的空白處就是拖動視窗（交給系統，會吸附螢幕邊緣）；其他地方不能拖
            LRESULT(if drag { HTCAPTION } else { HTCLIENT } as isize)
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
            stop_timer(hwnd, HINT_TIMER, &HINT_LAST);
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
        // 這些按下的訊息不會走到 `mouse_down`，在這裡清掉鍵盤焦點
        WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            stop_timer(hwnd, HINT_TIMER, &HINT_LAST);
            with_app(|a| a.clear_focus());
            invalidate(hwnd);
            // SAFETY: 原樣交給系統處理
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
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
            // 停掉之後由訊息迴圈重新啟動，從這次按鍵開始計時
            stop_timer(hwnd, HINT_TIMER, &HINT_LAST);
            with_app(|a| a.restart_hint_wait());
            with_app(|a| match VIRTUAL_KEY(wp.0 as u16) {
                // 按住不放時不可以先回到拖曳頁，又接著關閉視窗
                VK_ESCAPE if is_repeat(lp) => {}
                VK_ESCAPE => a.escape(),
                // 按住不放可以連續捲動清單
                VK_UP => a.scroll_key(ScrollKey::LineUp),
                VK_DOWN => a.scroll_key(ScrollKey::LineDown),
                VK_PRIOR => a.scroll_key(ScrollKey::PageUp),
                VK_NEXT => a.scroll_key(ScrollKey::PageDown),
                VK_HOME => a.scroll_key(ScrollKey::Start),
                VK_END => a.scroll_key(ScrollKey::End),
                // 按住不放不可以連續按下按鈕，否則下一個畫面的按鈕在使用者看到之前就被按下
                VK_RETURN | VK_SPACE if is_repeat(lp) => {}
                VK_RETURN => a.enter(),
                VK_TAB => {
                    // SAFETY: 只讀取目前執行緒的按鍵狀態
                    let shift = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) };
                    a.tab(shift < 0);
                }
                VK_SPACE => a.space(),
                VK_C if !is_repeat(lp) => {
                    // SAFETY: 只讀取目前執行緒的按鍵狀態
                    let (ctrl, alt) = unsafe {
                        (
                            GetKeyState(i32::from(VK_CONTROL.0)) < 0,
                            GetKeyState(i32::from(VK_MENU.0)) < 0,
                        )
                    };
                    if ctrl && !alt {
                        a.copy();
                    }
                }
                _ => {}
            });
            invalidate(hwnd);
            LRESULT(0)
        }
        // Alt+F4、工作列的關閉：跟關閉鈕一樣處理（安裝中是取消並還原，不會直接把視窗關掉）
        WM_CLOSE => {
            with_app(|a| a.request_close());
            // 安裝中會變成「正在取消…」，要重畫
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_PROGRESS => {
            with_app(|a| a.work_progress(wp.0 as f32 / 1000.0));
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DONE => {
            release_topmost(hwnd);
            with_app(|a| {
                let outcome = a.inbox.lock().ok().and_then(|mut slot| slot.take());
                if let Some(o) = outcome {
                    a.work_done(o);
                }
            });
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_FOREGROUND => {
            // SAFETY: hwnd 是本程式建立、還活著的視窗
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
            release_topmost(hwnd);
            with_app(|a| a.elevation_ready());
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DESKTOP => {
            if let Some(state) = desktop_state(wp.0) {
                with_app(|a| a.desktop_shortcut_done(state));
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_RECYCLED => {
            with_app(|a| {
                let found = a.recycled.lock().ok().and_then(|mut slot| slot.take());
                if let Some(result) = found {
                    a.recycle_done(result);
                }
            });
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == CREEP_TIMER => {
            if let Some(elapsed) = timer_elapsed(&CREEP_LAST) {
                with_app(|a| a.creep(elapsed));
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == HINT_TIMER => {
            if let Some(elapsed) = timer_elapsed(&HINT_LAST) {
                let shown = with_app(|a| {
                    a.hint_tick(elapsed);
                    !a.hint_waiting()
                });
                // 還在等待時畫面沒有改變，不重畫
                if shown == Some(true) {
                    invalidate(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TOPMOST_TIMER => {
            release_topmost(hwnd);
            LRESULT(0)
        }
        WM_IN_USE => {
            with_app(|a| {
                let found = a.busy.lock().ok().and_then(|mut slot| slot.take());
                if let Some((check, apps)) = found {
                    a.in_use_found(check, apps);
                }
            });
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let forced = with_res(|r| r.forced_dark).flatten();
            let dark = forced.unwrap_or_else(system_dark);
            let reduced = system_reduced_motion();
            let high_contrast = system_high_contrast();
            let dark_changed = with_app(|a| {
                let changed = a.dark != dark;
                a.dark = dark;
                a.reduced = reduced;
                changed
            })
            .unwrap_or(false);
            let changed = with_res(|r| {
                let changed = dark_changed || r.high_contrast != high_contrast;
                r.high_contrast = high_contrast;
                // 沒有背景圖、箭頭也是內建的時候，不用重建畫圖資源
                changed && (!r.background.is_empty() || !matches!(r.arrow, Arrow::Builtin))
            })
            .unwrap_or(false);
            // 邊框的深淺色和背景圖要一起更新
            if changed {
                apply_backdrop(hwnd);
            }
            invalidate(hwnd);
            // SAFETY: 其他處理交給系統
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_DPICHANGED => {
            let dpi = (wp.0 & 0xffff) as f32;
            // SAFETY: lParam 指向系統建議的新視窗位置
            let mut r = unsafe { *(lp.0 as *const RECT) };
            let size = with_app(|a| (a.layout.w, a.layout.h));
            // SAFETY: r 是本函式擁有的
            let work = work_area(unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) });
            let mut used = dpi;
            if let (Some(size), Some(work)) = (size, work) {
                used = fit_dpi(size, dpi, extent(&work));
                if used < dpi {
                    let (w, h) = pixels(size, used);
                    // 以建議位置的中心為準，不超出工作區
                    let x = ((r.left + r.right - w) / 2)
                        .min(work.right - w)
                        .max(work.left);
                    let y = ((r.top + r.bottom - h) / 2)
                        .min(work.bottom - h)
                        .max(work.top);
                    r = RECT {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    };
                }
            }
            with_app(|a| a.dpi = used);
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
            stop_timer(hwnd, CREEP_TIMER, &CREEP_LAST);
            stop_timer(hwnd, HINT_TIMER, &HINT_LAST);
            // SAFETY: 結束訊息迴圈
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: 其他訊息交給系統預設處理
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// 開視窗、跑到使用者關掉為止。傳回 `Worker` 最後回報的結果；使用者在做事之前就關掉則是 `None`。
pub fn run(screen: Screen, work: impl Worker) -> Result<Option<Outcome>> {
    run_with(screen, work, RunOptions::default())
}

/// 同 [`run`]，多一些開發和量測用的選項。
pub fn run_with(screen: Screen, work: impl Worker, options: RunOptions) -> Result<Option<Outcome>> {
    // SAFETY: 一般的行程設定和 COM 初始化
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let ran = run_inner(screen, work, options);
    // 先放掉所有 COM 物件，再收掉 COM
    let result = APP
        .with(|a| a.borrow_mut().take())
        .and_then(|app| app.result);
    RES.with(|r| r.borrow_mut().take());
    // SAFETY: 跟上面成功的 CoInitializeEx 成對，畫面用的 COM 物件都已放掉
    unsafe { CoUninitialize() };
    ran.map(|()| result)
}

fn run_inner(screen: Screen, mut work: impl Worker, options: RunOptions) -> Result<()> {
    let install = screen.mode == Mode::Install;
    let title = if install {
        texts::WINDOW_INSTALL.fill(screen.lang, &[("n", &screen.name)])
    } else {
        texts::WINDOW_UNINSTALL.fill(screen.lang, &[("n", &screen.name)])
    };
    // SAFETY: 以下都是建立視窗、COM 物件的一般呼叫
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let fonts = Fonts::new(&dw, screen.lang)?;
        let icons = IconSources::load(&wic, &screen.icon, &screen.arrow, screen.aspect);
        let (arrow, background_set) = (screen.arrow.clone(), screen.background.is_some());
        let background = BackgroundSources::load(&wic, screen.background.as_ref());
        let (width, height) = screen.aspect.size();
        let (width, height) = (width as f32, height as f32);

        let dark = options.dark.unwrap_or_else(system_dark);
        let reduced = system_reduced_motion();

        let instance = GetModuleHandleW(None)?;
        let class_name = HSTRING::from(format!("{PRODUCT_NAME}Setup"));
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        // 有 WS_CAPTION 系統才會給陰影和圓角；標題列由 WM_NCCALCSIZE 拿掉
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let size = (width, height);
        let system_dpi = GetDpiForSystem() as f32;
        let mut area = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut area as *mut RECT as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        // 視窗超過工作區時整個畫面等比例縮小
        let dpi = fit_dpi(size, system_dpi, extent(&area));
        let (w, h) = pixels(size, dpi);
        let (x, y) = centered(&area, w, h);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            &HSTRING::from(title),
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
        disable_ime(hwnd);
        let window_dpi = GetDpiForWindow(hwnd) as f32;
        let monitor = work_area(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)).unwrap_or(area);
        let real_dpi = fit_dpi(size, window_dpi, extent(&monitor));
        // 圓角、深色邊框、第一格畫好前先藏著
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const _ as _,
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        set_dark_frame(hwnd, dark);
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

        let (inbox, busy, recycled) = {
            let app = App::new(real_dpi, dw, fonts, screen, dark, reduced);
            let slots = (app.inbox.clone(), app.busy.clone(), app.recycled.clone());
            APP.with(|a| *a.borrow_mut() = Some(app));
            slots
        };
        RES.with(|r| {
            *r.borrow_mut() = Some(Res {
                d2d,
                wic,
                icons,
                background,
                arrow,
                background_set,
                forced_dark: options.dark,
                high_contrast: system_high_contrast(),
                gfx: None,
                first_frame: true,
                frame_log: options.frame_log.clone(),
                frames: Vec::new(),
                last_draw: (0.0, 0.0),
            })
        });
        apply_backdrop(hwnd);
        if real_dpi != dpi {
            let (w, h) = pixels(size, real_dpi);
            // 縮小過的視窗重新置中，避免有一部分在螢幕外。其他情況不改變位置
            let ((x, y), flags) = if real_dpi < window_dpi {
                (centered(&monitor, w, h), SWP_NOZORDER)
            } else {
                ((0, 0), SWP_NOMOVE | SWP_NOZORDER)
            };
            let _ = SetWindowPos(hwnd, None, x, y, w, h, flags);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);

        // `check` 只有倒數前的檢查使用，其他情況是 0。
        let notifier = |check: u32| Notifier {
            hwnd: hwnd.0 as usize,
            inbox: inbox.clone(),
            busy: busy.clone(),
            check,
            recycled: recycled.clone(),
        };

        let mut msg = MSG::default();
        // 沒有任何訊息時也要開始計時
        sync_timers(hwnd);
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
            let (actions, quit) =
                with_app(|a| (std::mem::take(&mut a.actions), std::mem::take(&mut a.quit)))
                    .unwrap_or_default();
            // Worker 的方法會在這裡（不在視窗訊息處理裡面）被呼叫，它們動到什麼都不會卡住畫面的狀態
            for action in actions {
                match action {
                    Action::Start => {
                        if with_app(|a| a.waiting).unwrap_or(false) {
                            // `start` 開的執行緒會馬上呼叫 `runas`，所以置頂一定在 `start` 之前。
                            // hwnd 是本程式建立、還活著的視窗
                            let _ = SetWindowPos(
                                hwnd,
                                Some(HWND_TOPMOST),
                                0,
                                0,
                                0,
                                0,
                                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                            SetTimer(Some(hwnd), TOPMOST_TIMER, 10_000, None);
                            TOPMOST.with(|t| t.set(true));
                        }
                        work.start(notifier(0));
                    }
                    Action::Check(n) => work.check(notifier(n)),
                    Action::EndApps { force, shown } => work.end_apps(force, shown, notifier(0)),
                    Action::Cancel => work.cancel(),
                    Action::OpenApp => work.open_app(),
                    Action::ShowFolder => work.show_folder(),
                    Action::UseProposed => work.use_proposed(),
                    Action::PickLocation => {
                        // 對話方塊開啟期間會處理視窗訊息，所以這裡取完資料就放掉借用
                        if let Some((lang, path)) =
                            with_app(|a| (a.s.lang, a.s.install_path.clone()))
                        {
                            let start = pick::start_folder(Path::new(&path));
                            let picked = pick::pick_folder(hwnd, lang, &start);
                            let found = picked.map(|p| work.choose_location(&p));
                            with_app(|a| match found {
                                Some(location) => a.location_result(location),
                                None => a.location_cancelled(),
                            });
                            invalidate(hwnd);
                        }
                    }
                    Action::UseSuggested => {
                        let location = work.use_suggested();
                        with_app(|a| a.location_result(location));
                        invalidate(hwnd);
                    }
                    Action::SetScope(m) => work.set_scope(m),
                    Action::SetDesktopShortcut(present) => {
                        work.set_desktop_shortcut(present, notifier(0))
                    }
                    Action::RecycleKept => work.recycle_kept(notifier(0)),
                    Action::Copy(text) => {
                        let _ = clipboard::set_text(hwnd, &text);
                    }
                }
            }
            if quit {
                let _ = DestroyWindow(hwnd);
            } else {
                sync_timers(hwnd);
            }
        }
    }
}

/// 這次的按鍵訊息是不是按住不放產生的重複訊息。
fn is_repeat(lp: LPARAM) -> bool {
    // 第 30 位元是 1 代表送出這個訊息之前按鍵已經是按下的
    lp.0 & (1 << 30) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 按住按鍵的重複訊息() {
        assert!(!is_repeat(LPARAM(0x001C_0001)));
        assert!(is_repeat(LPARAM(0x401C_0001)));
    }

    #[test]
    fn 放不下工作區時降低_dpi() {
        let size = (480.0, 640.0);
        // 放得下、剛好相等
        assert_eq!(fit_dpi(size, 96.0, (1920, 1040)), 96.0);
        assert_eq!(fit_dpi(size, 144.0, (720, 960)), 144.0);
        for (dpi, work) in [
            (168.0, (1920, 1040)),
            (144.0, (600, 2000)),
            (192.0, (200, 100)),
            (96.0, (1, 1)),
        ] {
            let used = fit_dpi(size, dpi, work);
            assert!(used < dpi && used > 0.0, "{dpi} {work:?} {used}");
            let (w, h) = pixels(size, used);
            assert!(w <= work.0 && h <= work.1, "{dpi} {work:?} {w}×{h}");
            // 至少有一邊貼齊工作區
            assert!(work.0 - w <= 1 || work.1 - h <= 1, "{dpi} {work:?} {w}×{h}");
        }
        assert_eq!(fit_dpi(size, 96.0, (0, 0)), 96.0);
    }
}
