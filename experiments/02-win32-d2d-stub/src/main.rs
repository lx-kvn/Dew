//! 實驗 02 的空殼：不用 Slint，直接用 Win32 視窗 + Direct2D 畫圖 + DirectWrite 排字，
//! 做出跟實驗 01 一樣的拖曳安裝畫面，量體積和手感。
//!
//! 參數跟實驗 01 一樣：--timing-out <檔案>、--auto-exit、--extract-to <資料夾>
#![windows_subsystem = "windows"]

mod payload;

use std::cell::RefCell;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;
use windows_numerics::{Matrix3x2, Vector2};

const W: f32 = 640.0;
const H: f32 = 400.0;
const HOME: (f32, f32) = (160.0, 200.0);
const FOLDER: (f32, f32, f32, f32) = (420.0, 144.0, 548.0, 256.0);
const ICON: f32 = 112.0;
const WM_INSTALLED: u32 = WM_APP + 1;

// ---------- 啟動時間 ----------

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

// ---------- 參數與紀錄 ----------

#[derive(Default)]
struct Args {
    gpu: bool,
    timing_out: Option<PathBuf>,
    auto_exit: bool,
    extract_to: Option<PathBuf>,
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args_os().skip(1);
    while let Some(x) = it.next() {
        match x.to_str() {
            Some("--timing-out") => a.timing_out = it.next().map(PathBuf::from),
            Some("--auto-exit") => a.auto_exit = true,
            Some("--gpu") => a.gpu = true,
            Some("--extract-to") => a.extract_to = it.next().map(PathBuf::from),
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

// ---------- 彈簧與統計（跟實驗 01 一樣） ----------

#[derive(Clone, Copy)]
struct Spring {
    response: f32,
    damping: f32,
}

impl Spring {
    fn step(self, x: &mut f32, v: &mut f32, target: f32, dt: f32) {
        let w = std::f32::consts::TAU / self.response;
        let a = -w * w * (*x - target) - 2.0 * self.damping * w * *v;
        *v += a * dt;
        *x += *v * dt;
    }
}

#[derive(Default)]
struct FrameStats {
    last: Option<Instant>,
    gaps_ms: Vec<f32>,
}

impl FrameStats {
    fn tick(&mut self, now: Instant) {
        if let Some(l) = self.last {
            self.gaps_ms.push((now - l).as_secs_f32() * 1000.0);
        }
        self.last = Some(now);
    }
    fn summary(&mut self) -> String {
        let mut g = std::mem::take(&mut self.gaps_ms);
        self.last = None;
        if g.is_empty() {
            return "沒有畫面".into();
        }
        g.sort_by(f32::total_cmp);
        let avg = g.iter().sum::<f32>() / g.len() as f32;
        let p99 = g[((g.len() as f32 * 0.99) as usize).min(g.len() - 1)];
        format!(
            "{} 格，平均間隔 {:.1} ms（約每秒 {:.0} 格），99% {:.1} ms，最長 {:.1} ms",
            g.len(),
            avg,
            1000.0 / avg,
            p99,
            g[g.len() - 1]
        )
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Phase {
    Idle,
    Dragging,
    Returning,
    Dropping,
    Done,
}

fn in_folder(x: f32, y: f32) -> bool {
    x >= FOLDER.0 && x <= FOLDER.2 && y >= FOLDER.1 && y <= FOLDER.3
}

// ---------- 畫圖資源 ----------

struct Gfx {
    rt: ID2D1HwndRenderTarget,
    text: ID2D1SolidColorBrush,
    sub: ID2D1SolidColorBrush,
    folder: ID2D1SolidColorBrush,
    folder_hot: ID2D1SolidColorBrush,
    white: ID2D1SolidColorBrush,
    shadow: ID2D1SolidColorBrush,
    grad: ID2D1LinearGradientBrush,
}

struct Fonts {
    title: IDWriteTextFormat,
    small: IDWriteTextFormat,
    icon: IDWriteTextFormat,
    label: IDWriteTextFormat,
}

fn rgba(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

fn rrect(l: f32, t: f32, r: f32, b: f32, rad: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: rect(l, t, r, b),
        radiusX: rad,
        radiusY: rad,
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn text_format(
    dw: &IDWriteFactory,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
) -> windows::core::Result<IDWriteTextFormat> {
    // SAFETY: 一般 COM 呼叫，參數都是有效的字串常數
    unsafe {
        let f = dw.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("zh-tw"),
        )?;
        f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        Ok(f)
    }
}

// ---------- 程式狀態 ----------

struct App {
    hwnd: HWND,
    dpi: f32,
    d2d: ID2D1Factory,
    fonts: Fonts,
    gfx: Option<Gfx>,
    args: Args,
    payload: Option<Arc<payload::Payload>>,
    payload_info: Vec<u16>,
    status: Vec<u16>,
    first_frame: bool,
    stages: Vec<(&'static str, f64, f64)>,
    phase: Phase,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    scale: f32,
    vs: f32,
    opacity: f32,
    grab: (f32, f32),
    samples: Vec<(Instant, f32, f32)>,
    last_tick: Instant,
    drag_frames: FrameStats,
    anim_frames: FrameStats,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

impl App {
    fn animating(&self) -> bool {
        matches!(
            self.phase,
            Phase::Dragging | Phase::Returning | Phase::Dropping
        )
    }

    fn ensure_gfx(&mut self) -> windows::core::Result<()> {
        if self.gfx.is_some() {
            return Ok(());
        }
        let mut rc = RECT::default();
        // SAFETY: hwnd 是本程式建立、還活著的視窗
        unsafe { GetClientRect(self.hwnd, &mut rc)? };
        // 預設用 CPU 畫：建立顯示卡裝置要多花約 245 ms（實測），這個畫面又很簡單。--gpu 改用顯示卡。
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: if self.args.gpu {
                D2D1_RENDER_TARGET_TYPE_DEFAULT
            } else {
                D2D1_RENDER_TARGET_TYPE_SOFTWARE
            },
            ..Default::default()
        };
        let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: self.hwnd,
            pixelSize: D2D_SIZE_U {
                width: rc.right as u32,
                height: rc.bottom as u32,
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE, // 等垂直同步，一格一格對齊螢幕更新
        };
        // SAFETY: 一般 COM 呼叫
        unsafe {
            let rt = self.d2d.CreateHwndRenderTarget(&props, &hprops)?;
            rt.SetDpi(self.dpi, self.dpi);
            let brush = |hex, a| rt.CreateSolidColorBrush(&rgba(hex, a), None);
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: rgba(0xff9f0a, 1.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: rgba(0xff375f, 1.0),
                },
            ];
            let coll =
                rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let grad = rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 { X: 0.0, Y: 0.0 },
                    endPoint: Vector2 { X: ICON, Y: ICON },
                },
                None,
                &coll,
            )?;
            self.gfx = Some(Gfx {
                text: brush(0x1d1d1f, 1.0)?,
                sub: brush(0x6e6e73, 1.0)?,
                folder: brush(0x9cc8ff, 1.0)?,
                folder_hot: brush(0x3a8dff, 1.0)?,
                white: brush(0xffffff, 1.0)?,
                shadow: brush(0x000000, 0.045)?,
                grad,
                rt,
            });
        }
        Ok(())
    }

    fn render(&mut self) {
        let t0 = ms_since_process_start();
        if self.ensure_gfx().is_err() {
            return;
        }
        if self.first_frame {
            self.stages
                .push(("gfx_ready", t0, ms_since_process_start()));
        }
        let g = self.gfx.as_ref().unwrap();
        let f = &self.fonts;
        let hot =
            matches!(self.phase, Phase::Dragging | Phase::Dropping) && in_folder(self.x, self.y);
        // SAFETY: 一般 Direct2D 呼叫，BeginDraw/EndDraw 成對
        let result = unsafe {
            let rt = &g.rt;
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            rt.Clear(Some(&rgba(0xf5f5f7, 1.0)));
            rt.DrawText(
                &wide("把程式拖到右邊的資料夾"),
                &f.title,
                &rect(0.0, 20.0, W, 64.0),
                &g.text,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            // 安裝目錄
            let fb: &ID2D1SolidColorBrush = if hot { &g.folder_hot } else { &g.folder };
            rt.FillRoundedRectangle(
                &rrect(
                    FOLDER.0,
                    FOLDER.1 - 14.0,
                    FOLDER.0 + 56.0,
                    FOLDER.1 + 10.0,
                    8.0,
                ),
                fb,
            );
            rt.FillRoundedRectangle(&rrect(FOLDER.0, FOLDER.1, FOLDER.2, FOLDER.3, 14.0), fb);
            rt.DrawText(
                &wide("安裝目錄"),
                &f.label,
                &rect(FOLDER.0, FOLDER.3 + 6.0, FOLDER.2, FOLDER.3 + 30.0),
                &g.sub,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            // 程式圖示：以 1 倍大小畫，縮放交給變形矩陣
            let m = Matrix3x2::scale_around(
                self.scale,
                self.scale,
                Vector2 {
                    X: self.x,
                    Y: self.y,
                },
            );
            rt.SetTransform(&m);
            let (l, t) = (self.x - ICON / 2.0, self.y - ICON / 2.0);
            // 假陰影：幾層半透明圓角矩形疊起來
            g.shadow.SetOpacity(self.opacity);
            for i in 1..=6 {
                let s = i as f32 * 2.0;
                rt.FillRoundedRectangle(
                    &rrect(
                        l - s / 2.0,
                        t + 4.0 - s / 2.0 + 2.0,
                        l + ICON + s / 2.0,
                        t + ICON + 4.0 + s / 2.0,
                        24.0 + s / 2.0,
                    ),
                    &g.shadow,
                );
            }
            g.grad.SetStartPoint(Vector2 { X: l, Y: t });
            g.grad.SetEndPoint(Vector2 {
                X: l + ICON,
                Y: t + ICON,
            });
            g.grad.SetOpacity(self.opacity);
            rt.FillRoundedRectangle(&rrect(l, t, l + ICON, t + ICON, 24.0), &g.grad);
            g.white.SetOpacity(self.opacity);
            rt.DrawText(
                &wide("App"),
                &f.icon,
                &rect(l, t, l + ICON, t + ICON),
                &g.white,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            rt.SetTransform(&Matrix3x2::identity());

            rt.DrawText(
                &self.payload_info,
                &f.small,
                &rect(0.0, H - 72.0, W, H - 50.0),
                &g.sub,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            rt.DrawText(
                &self.status,
                &f.small,
                &rect(0.0, H - 48.0, W, H - 26.0),
                &g.text,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            rt.EndDraw(None, None)
        };
        if result.is_err() {
            self.gfx = None; // 顯示卡重設之類的情況，下一格重建
        }
        if !self.args.gpu && self.animating() {
            // 用 CPU 畫時 EndDraw 不會等螢幕更新，自己等，一格對齊一次螢幕更新
            // SAFETY: 單純等待 DWM 下一次合成
            unsafe {
                let _ = windows::Win32::Graphics::Dwm::DwmFlush();
            }
        }

        let now = Instant::now();
        match self.phase {
            Phase::Dragging => self.drag_frames.tick(now),
            Phase::Returning | Phase::Dropping => self.anim_frames.tick(now),
            _ => {}
        }
        if self.first_frame {
            self.first_frame = false;
            let stages: Vec<String> = self
                .stages
                .iter()
                .map(|(n, a, b)| format!("{n}={a:.0}->{b:.0}"))
                .collect();
            log_line(
                &self.args.timing_out,
                &format!(
                    "startup_ms={:.1} {}",
                    ms_since_process_start(),
                    stages.join(" ")
                ),
            );
            if self.args.auto_exit {
                // SAFETY: 結束訊息迴圈
                unsafe { PostQuitMessage(0) };
            }
        }
    }

    /// 每格推進一次動畫，用實際經過的時間算
    fn tick(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32().min(1.0 / 30.0);
        self.last_tick = now;
        let spring = Spring {
            response: 0.38,
            damping: 0.78,
        };
        let fold = Spring {
            response: 0.30,
            damping: 1.0,
        };
        match self.phase {
            Phase::Returning => {
                spring.step(&mut self.x, &mut self.vx, HOME.0, dt);
                spring.step(&mut self.y, &mut self.vy, HOME.1, dt);
                let still = (self.x - HOME.0).abs() < 0.3
                    && (self.y - HOME.1).abs() < 0.3
                    && self.vx.abs() < 5.0
                    && self.vy.abs() < 5.0;
                if still {
                    (self.x, self.y, self.vx, self.vy) = (HOME.0, HOME.1, 0.0, 0.0);
                    self.phase = Phase::Idle;
                    let s = self.anim_frames.summary();
                    log_line(&self.args.timing_out, &format!("spring-back: {s}"));
                    self.status = wide(&format!("回彈：{s}"));
                }
            }
            Phase::Dropping => {
                let (cx, cy) = ((FOLDER.0 + FOLDER.2) / 2.0, (FOLDER.1 + FOLDER.3) / 2.0);
                fold.step(&mut self.x, &mut self.vx, cx, dt);
                fold.step(&mut self.y, &mut self.vy, cy, dt);
                fold.step(&mut self.scale, &mut self.vs, 0.35, dt);
                self.opacity = ((self.scale - 0.35) / 0.65).clamp(0.0, 1.0);
                if self.scale < 0.37 && self.vs.abs() < 0.05 {
                    self.phase = Phase::Done;
                    let s = self.anim_frames.summary();
                    log_line(&self.args.timing_out, &format!("drop: {s}"));
                    self.status = wide("安裝中…");
                    self.start_install();
                }
            }
            _ => {}
        }
    }

    fn start_install(&mut self) {
        let Some(p) = self.payload.clone() else {
            self.status = wide("沒有負載可以裝");
            return;
        };
        let dest = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.join("exp02-install")))
            .unwrap_or_else(|| PathBuf::from("exp02-install"));
        let timing_out = self.args.timing_out.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let _ = std::fs::remove_dir_all(&dest);
            let msg = match payload::extract(&p, &dest) {
                Ok(r) => {
                    let line = format!(
                        "裝好了：{} 個檔案，{}，用了 {:.0} ms（{}）",
                        r.files,
                        payload::mb(r.bytes),
                        r.elapsed.as_secs_f64() * 1000.0,
                        dest.display()
                    );
                    log_line(&timing_out, &format!("install: {line}"));
                    line
                }
                Err(e) => format!("安裝失敗：{e}"),
            };
            let boxed = Box::into_raw(Box::new(msg)) as usize;
            // SAFETY: 把字串的所有權交給視窗程序，它收到 WM_INSTALLED 時會收回
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd as _)),
                    WM_INSTALLED,
                    WPARAM(boxed),
                    LPARAM(0),
                );
            }
        });
    }

    fn mouse(&self, lp: LPARAM) -> (f32, f32) {
        let x = (lp.0 & 0xffff) as i16 as f32;
        let y = ((lp.0 >> 16) & 0xffff) as i16 as f32;
        (x * 96.0 / self.dpi, y * 96.0 / self.dpi)
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: 標準的 WM_PAINT 處理
            unsafe { BeginPaint(hwnd, &mut ps) };
            with_app(|a| a.render());
            // SAFETY: 跟 BeginPaint 成對
            unsafe {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            with_app(|a| {
                let (mx, my) = a.mouse(lp);
                let half = ICON / 2.0;
                let over = (mx - a.x).abs() < half && (my - a.y).abs() < half;
                if over && matches!(a.phase, Phase::Idle | Phase::Returning) {
                    a.phase = Phase::Dragging;
                    a.grab = (mx - a.x, my - a.y);
                    a.samples.clear();
                    a.drag_frames = FrameStats::default();
                    // SAFETY: 本視窗
                    unsafe { SetCapture(hwnd) };
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_app(|a| {
                let (mx, my) = a.mouse(lp);
                if a.phase == Phase::Dragging {
                    a.x = mx - a.grab.0;
                    a.y = my - a.grab.1;
                    let now = Instant::now();
                    a.samples.push((now, a.x, a.y));
                    a.samples
                        .retain(|(t, _, _)| now - *t < Duration::from_millis(80));
                }
                let over = (mx - a.x).abs() < ICON / 2.0 && (my - a.y).abs() < ICON / 2.0;
                // SAFETY: 系統內建游標
                unsafe {
                    let id = if over || a.phase == Phase::Dragging {
                        IDC_HAND
                    } else {
                        IDC_ARROW
                    };
                    if let Ok(c) = LoadCursorW(None, id) {
                        SetCursor(Some(c));
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            with_app(|a| {
                if a.phase != Phase::Dragging {
                    return;
                }
                if let (Some(f), Some(l)) = (a.samples.first().copied(), a.samples.last().copied())
                {
                    let dt = (l.0 - f.0).as_secs_f32();
                    if dt > 0.005 {
                        a.vx = (l.1 - f.1) / dt;
                        a.vy = (l.2 - f.2) / dt;
                    }
                }
                let s = a.drag_frames.summary();
                log_line(&a.args.timing_out, &format!("drag: {s}"));
                a.status = wide(&format!("拖曳：{s}"));
                a.phase = if in_folder(a.x, a.y) {
                    Phase::Dropping
                } else {
                    Phase::Returning
                };
                a.anim_frames = FrameStats::default();
                a.last_tick = Instant::now();
            });
            if msg == WM_LBUTTONUP {
                // SAFETY: 放掉滑鼠
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => LRESULT(1),
        WM_INSTALLED => {
            // SAFETY: start_install 用 Box::into_raw 交過來的字串
            let msg = unsafe { Box::from_raw(wp.0 as *mut String) };
            with_app(|a| {
                a.status = wide(&msg);
                // SAFETY: 本視窗
                unsafe {
                    let _ = InvalidateRect(Some(a.hwnd), None, false);
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = (wp.0 & 0xffff) as f32;
            // SAFETY: lParam 指向系統建議的新視窗位置
            let r = unsafe { *(lp.0 as *const RECT) };
            with_app(|a| {
                a.dpi = dpi;
                a.gfx = None;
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
            with_app(|a| a.gfx = None);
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

fn main() -> windows::core::Result<()> {
    let args = parse_args();
    let payload = payload::find().ok().flatten();

    if let Some(dest) = &args.extract_to {
        let line = match &payload {
            None => "extract=沒有負載".to_string(),
            Some(p) => match payload::extract(p, dest) {
                Ok(r) => format!(
                    "extract codec={} files={} bytes={} ms={:.0}",
                    p.header.codec.name(),
                    r.files,
                    r.bytes,
                    r.elapsed.as_secs_f64() * 1000.0
                ),
                Err(e) => format!("extract 失敗：{e}"),
            },
        };
        log_line(&args.timing_out, &line);
        return Ok(());
    }

    let mut stages: Vec<(&'static str, f64, f64)> = Vec::new();
    let main_start = ms_since_process_start();
    // SAFETY: 以下都是建立視窗、Direct2D/DirectWrite 的一般呼叫
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let t = ms_since_process_start();
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        stages.push(("main", main_start, main_start));
        stages.push(("d2d_factory", t, ms_since_process_start()));
        let t = ms_since_process_start();
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let fonts = Fonts {
            title: text_format(&dw, 22.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            small: text_format(&dw, 13.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            icon: text_format(&dw, 28.0, DWRITE_FONT_WEIGHT_BOLD)?,
            label: text_format(&dw, 14.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        };
        stages.push(("dwrite", t, ms_since_process_start()));
        let t = ms_since_process_start();

        let instance = GetModuleHandleW(None)?;
        let class = w!("DragSetupExp02");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        // 先在主螢幕的 DPI 下算視窗大小
        let dpi = GetDpiForSystem();
        let mut r = RECT {
            left: 0,
            top: 0,
            right: (W * dpi as f32 / 96.0) as i32,
            bottom: (H * dpi as f32 / 96.0) as i32,
        };
        AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), dpi)?;
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("實驗 02：拖曳安裝（自己畫）"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let real_dpi = GetDpiForWindow(hwnd) as f32;
        stages.push(("window", t, ms_since_process_start()));

        let payload_info = match &payload {
            None => "沒有負載（純空殼）".to_string(),
            Some(p) => format!(
                "負載：{}，解壓後 {}，壓縮後 {}",
                p.header.codec.name(),
                payload::mb(p.header.raw_len),
                payload::mb(p.header.packed_len)
            ),
        };
        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                hwnd,
                dpi: real_dpi,
                d2d,
                fonts,
                gfx: None,
                args,
                payload: payload.map(Arc::new),
                payload_info: wide(&payload_info),
                status: Vec::new(),
                first_frame: true,
                stages: std::mem::take(&mut stages),
                phase: Phase::Idle,
                x: HOME.0,
                y: HOME.1,
                vx: 0.0,
                vy: 0.0,
                scale: 1.0,
                vs: 0.0,
                opacity: 1.0,
                grab: (0.0, 0.0),
                samples: Vec::new(),
                last_tick: Instant::now(),
                drag_frames: FrameStats::default(),
                anim_frames: FrameStats::default(),
            })
        });
        if (real_dpi as u32) != dpi {
            // 視窗開在不同 DPI 的螢幕上，照那個螢幕重算大小
            let mut r = RECT {
                left: 0,
                top: 0,
                right: (W * real_dpi / 96.0) as i32,
                bottom: (H * real_dpi / 96.0) as i32,
            };
            AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), real_dpi as u32)?;
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOMOVE | SWP_NOZORDER,
            );
        }
        let _ = ShowWindow(hwnd, SW_SHOW);

        // 訊息迴圈：有動畫或拖曳時每一格都畫（EndDraw 會等垂直同步），沒事時就睡著等訊息
        let mut msg = MSG::default();
        loop {
            let animating = with_app(|a| a.animating()).unwrap_or(false);
            if animating {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        return Ok(());
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                with_app(|a| {
                    a.tick();
                    a.render();
                });
            } else {
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    return Ok(());
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
