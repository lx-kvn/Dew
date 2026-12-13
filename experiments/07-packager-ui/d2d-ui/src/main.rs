//! 雛形 A：沿用安裝檔那套自己畫的（Win32 + Direct2D + DirectWrite）。
//!
//! 打字的欄位**借用 Windows 內建的輸入框**（EDIT），自己畫外框和背景：自己寫輸入框
//! 要處理游標、選取、複製貼上、中文輸入法，是另一個大工程（ADR-0005 的待辦）。
//! 其他（按鈕、開關、下拉選單的框、進度條）都自己畫；下拉選單的選項用系統選單。
//!
//! `exp07-d2d [資料夾] [--timing-out 檔案] [--auto-exit] [--dark|--light]`。**假打包，不寫任何檔案。**

#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Result, w};
use windows_numerics::Vector2;

const W: f32 = 560.0;
const H: f32 = 460.0;
const WM_PROGRESS: u32 = WM_APP + 1;
const WM_DONE: u32 = WM_APP + 2;
const TIMER_ANIM: usize = 1;
const STAGES: [&str; 3] = ["正在整理檔案", "正在壓縮", "正在寫入安裝檔"];

// ---------- 顏色（照實驗 05：Apple 的系統色） ----------

#[derive(Clone, Copy)]
struct Theme {
    bg: u32,
    text: u32,
    sub: u32,
    accent: u32,
    accent_hover: u32,
    btn2: u32,
    btn2_hover: u32,
    box_bg: u32,
    box_border: u32,
    track: u32,
    knob: u32,
}

const LIGHT: Theme = Theme {
    bg: 0xf5f5f7,
    text: 0x1d1d1f,
    sub: 0x86868b,
    accent: 0x0071e3,
    accent_hover: 0x0077ed,
    btn2: 0xe5e5ea,
    btn2_hover: 0xd8d8dd,
    box_bg: 0xffffff,
    box_border: 0xd2d2d7,
    track: 0xe5e5ea,
    knob: 0xffffff,
};

const DARK: Theme = Theme {
    bg: 0x1f1f1f,
    text: 0xf5f5f7,
    sub: 0x98989d,
    accent: 0x0a84ff,
    accent_hover: 0x409cff,
    btn2: 0x3a3a3c,
    btn2_hover: 0x48484a,
    box_bg: 0x2c2c2e,
    box_border: 0x3a3a3c,
    track: 0x3a3a3c,
    knob: 0xf5f5f7,
};

fn col(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}

fn colorref(hex: u32) -> COLORREF {
    COLORREF(((hex & 0xff) << 16) | (hex & 0xff00) | ((hex >> 16) & 0xff))
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

// ---------- 版面 ----------

/// 可以點的東西。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    PickFolder,
    Round,
    IconButton,
    MainExe,
    Make,
    Cancel,
    Again,
    Reveal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Empty,
    Form,
    Working,
    Done,
}

/// 三個文字欄位：名稱、版本、發行者。
const FIELDS: [(&str, f32); 3] = [
    ("名稱", 32.0),
    ("版本", 96.0),
    ("發行者（可以不填）", 160.0),
];
const FIELD_X: f32 = 192.0;
const FIELD_R: f32 = 528.0;
const MAIN_Y: f32 = 224.0;

fn field_box(y: f32) -> D2D_RECT_F {
    rect(FIELD_X, y + 20.0, FIELD_R, y + 50.0)
}

fn layout(page: Page, custom_icon: bool) -> Vec<(Hit, D2D_RECT_F)> {
    match page {
        Page::Empty => vec![(
            Hit::PickFolder,
            rect(W / 2.0 - 64.0, 262.0, W / 2.0 + 64.0, 294.0),
        )],
        Page::Form => {
            let icon_btn_w = if custom_icon { 128.0 } else { 96.0 };
            vec![
                (Hit::Round, rect(32.0, 174.0, 160.0, 200.0)),
                (Hit::IconButton, rect(32.0, 212.0, 32.0 + icon_btn_w, 242.0)),
                (Hit::MainExe, field_box(MAIN_Y)),
                (Hit::PickFolder, rect(300.0, 398.0, 400.0, 430.0)),
                (Hit::Make, rect(412.0, 398.0, 528.0, 430.0)),
            ]
        }
        Page::Working => vec![(
            Hit::Cancel,
            rect(W / 2.0 - 48.0, 320.0, W / 2.0 + 48.0, 352.0),
        )],
        Page::Done => vec![
            (
                Hit::Again,
                rect(W / 2.0 - 128.0, 320.0, W / 2.0 - 28.0, 352.0),
            ),
            (
                Hit::Reveal,
                rect(W / 2.0 - 16.0, 320.0, W / 2.0 + 128.0, 352.0),
            ),
        ],
    }
}

// ---------- 狀態 ----------

struct App {
    hwnd: HWND,
    dpi: f32,
    theme: Theme,
    page: Page,
    scan: Option<common::Scan>,
    main: usize,
    exe_icon: Option<common::Rgba>,
    custom: Option<common::Rgba>,
    round: bool,
    /// 開關的圓鈕位置 0～1，用彈簧追 `round`
    knob: f32,
    knob_v: f32,
    progress: f32,
    shown_progress: f32,
    stage: usize,
    out: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    focus_field: Option<usize>,
    edits: [HWND; 3],
    edit_brush: HBRUSH,
    // 畫圖資源
    d2d: ID2D1Factory,
    rt: Option<ID2D1HwndRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    dash: ID2D1StrokeStyle,
    icon_bmp: Option<ID2D1Bitmap>,
    icon_dirty: bool,
    f_label: IDWriteTextFormat,
    f_small: IDWriteTextFormat,
    f_body: IDWriteTextFormat,
    f_center: IDWriteTextFormat,
    f_title: IDWriteTextFormat,
    f_button: IDWriteTextFormat,
    // 量時間
    first_frame: bool,
    timing_out: Option<PathBuf>,
    auto_exit: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// 借一下狀態。**裡面不能開對話框或送會回到 wndproc 的訊息**，不然會重複借用。
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

fn invalidate(hwnd: HWND) {
    // SAFETY: 本視窗
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn start_anim(hwnd: HWND) {
    // SAFETY: 本視窗；重複設定同一個計時器只會重設間隔
    unsafe {
        SetTimer(Some(hwnd), TIMER_ANIM, 16, None);
    }
}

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

fn text_format(
    dw: &IDWriteFactory,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    center: bool,
) -> Result<IDWriteTextFormat> {
    // SAFETY: 一般 COM 呼叫
    unsafe {
        let f = dw.CreateTextFormat(
            w!("Segoe UI Variable Text"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("zh-tw"),
        )?;
        f.SetTextAlignment(if center {
            DWRITE_TEXT_ALIGNMENT_CENTER
        } else {
            DWRITE_TEXT_ALIGNMENT_LEADING
        })?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let trim = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        let sign = dw.CreateEllipsisTrimmingSign(&f)?;
        f.SetTrimming(&trim, &sign)?;
        Ok(f)
    }
}

impl App {
    fn icon_src(&self) -> Option<&common::Rgba> {
        self.custom.as_ref().or(self.exe_icon.as_ref())
    }

    fn field_text(&self, i: usize) -> String {
        // SAFETY: edits 是本視窗的子視窗；buf 的長度就是傳進去的長度
        unsafe {
            let n = GetWindowTextLengthW(self.edits[i]);
            let mut buf = vec![0u16; n as usize + 1];
            let got = GetWindowTextW(self.edits[i], &mut buf);
            String::from_utf16_lossy(&buf[..got as usize])
        }
    }

    fn can_make(&self) -> bool {
        !self.field_text(0).trim().is_empty() && !self.field_text(1).trim().is_empty()
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.dpi / 96.0).round() as i32
    }

    /// 文字欄位只在「填資料」頁出現，位置對齊自己畫的框。
    fn place_edits(&self) {
        let show = self.page == Page::Form;
        for (i, (_, y)) in FIELDS.iter().enumerate() {
            let b = field_box(*y);
            // SAFETY: edits 是本視窗的子視窗
            unsafe {
                let _ = SetWindowPos(
                    self.edits[i],
                    None,
                    self.px(b.left + 10.0),
                    self.px(b.top + 6.0),
                    self.px(b.right - b.left - 20.0),
                    self.px(18.0),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let _ = ShowWindow(self.edits[i], if show { SW_SHOW } else { SW_HIDE });
            }
        }
    }

    fn set_field(&self, i: usize, s: &str) {
        // SAFETY: edits 是本視窗的子視窗；字串活到呼叫結束
        unsafe {
            let _ = SetWindowTextW(self.edits[i], &HSTRING::from(s));
        }
    }

    fn load_folder(&mut self, dir: PathBuf) {
        let Ok(scan) = common::scan(&dir) else { return };
        if scan.exes.is_empty() {
            return;
        }
        let main = scan.guess_main().unwrap_or(0);
        let exe = scan.main_path(main);
        self.set_field(0, &scan.guess_name(main));
        self.set_field(1, &common::exe_version(&exe).unwrap_or_default());
        self.exe_icon = common::icon_from_exe(&exe);
        self.custom = None;
        self.icon_dirty = true;
        self.main = main;
        self.scan = Some(scan);
        self.page = Page::Form;
        self.place_edits();
    }

    fn ensure_target(&mut self) -> Option<()> {
        if self.rt.is_none() {
            let mut rc = RECT::default();
            // SAFETY: 本視窗
            unsafe {
                let _ = GetClientRect(self.hwnd, &mut rc);
            }
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                // 用 CPU 畫（ADR-0005）：交給顯示卡的話開啟要多等 200 ms 以上（本實驗量的）
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                dpiX: self.dpi,
                dpiY: self.dpi,
                ..Default::default()
            };
            let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: D2D_SIZE_U {
                    width: rc.right as u32,
                    height: rc.bottom as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            // SAFETY: 一般 COM 呼叫
            let rt = unsafe { self.d2d.CreateHwndRenderTarget(&props, &hprops).ok()? };
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.brush = rt.CreateSolidColorBrush(&col(0, 1.0), None).ok();
            }
            self.rt = Some(rt);
            self.icon_dirty = true;
        }
        if self.icon_dirty {
            self.icon_dirty = false;
            self.icon_bmp = None;
            let rt = self.rt.as_ref()?;
            if let Some(src) = self.icon_src() {
                let img = if self.round {
                    common::round_g3(src)
                } else {
                    src.clone()
                };
                // RGBA → 預乘透明度的 BGRA
                let mut px = img.px.clone();
                for p in px.chunks_exact_mut(4) {
                    let a = p[3] as u32;
                    let (r, g, b) = (p[0] as u32, p[1] as u32, p[2] as u32);
                    p[0] = ((b * a + 127) / 255) as u8;
                    p[1] = ((g * a + 127) / 255) as u8;
                    p[2] = ((r * a + 127) / 255) as u8;
                }
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                // SAFETY: px 的長度是 w*h*4，pitch 是 w*4
                self.icon_bmp = unsafe {
                    rt.CreateBitmap(
                        D2D_SIZE_U {
                            width: img.w,
                            height: img.h,
                        },
                        Some(px.as_ptr().cast()),
                        img.w * 4,
                        &props,
                    )
                    .ok()
                };
            }
        }
        Some(())
    }

    fn draw(&mut self) {
        if self.ensure_target().is_none() {
            return;
        }
        let rt = self.rt.clone().unwrap();
        let brush = self.brush.clone().unwrap();
        let t = self.theme;
        let b = |c: u32, a: f32| {
            // SAFETY: 一般 COM 呼叫
            unsafe { brush.SetColor(&col(c, a)) };
            &brush
        };
        let text = |s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: u32| {
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.DrawText(
                    &wide(s),
                    f,
                    &r,
                    b(c, 1.0),
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        };
        let rr = |r: D2D_RECT_F, radius: f32| D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        let hits = layout(self.page, self.custom.is_some());
        let at = |h: Hit| hits.iter().find(|x| x.0 == h).map(|x| x.1);
        let can_make = self.page == Page::Form && self.can_make();
        // 按鈕：按下去的當下就變（Apple：回饋在按下時，不是放開時）
        let button = |h: Hit, label: &str, primary: bool, enabled: bool| {
            let Some(r) = at(h) else { return };
            let hot = enabled && self.hover == Some(h);
            let down = enabled && self.pressed == Some(h) && hot;
            let (bg, fg) = if primary {
                (if hot { t.accent_hover } else { t.accent }, 0xffffff)
            } else {
                (if hot { t.btn2_hover } else { t.btn2 }, t.text)
            };
            let alpha = if enabled { 1.0 } else { 0.4 };
            let r2 = if down {
                rect(r.left + 1.0, r.top + 0.5, r.right - 1.0, r.bottom - 0.5)
            } else {
                r
            };
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.FillRoundedRectangle(&rr(r2, 8.0), b(bg, alpha));
                brush.SetColor(&col(fg, alpha));
                rt.DrawText(
                    &wide(label),
                    &self.f_button,
                    &r2,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        };
        let icon = |r: D2D_RECT_F| {
            if let Some(bmp) = &self.icon_bmp {
                // SAFETY: 一般 COM 呼叫
                unsafe {
                    rt.DrawBitmap(
                        bmp,
                        Some(&r),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                }
            }
        };

        // SAFETY: BeginDraw/EndDraw 成對；以下都是一般 COM 呼叫
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&col(t.bg, 1.0)));
            match self.page {
                Page::Empty => {
                    let zone = rect(32.0, 32.0, W - 32.0, H - 32.0);
                    rt.FillRoundedRectangle(&rr(zone, 12.0), b(t.box_bg, 0.6));
                    rt.DrawRoundedRectangle(&rr(zone, 12.0), b(t.sub, 0.6), 1.5, &self.dash);
                    text(
                        "把程式的資料夾拖進來",
                        &self.f_title,
                        rect(32.0, 180.0, W - 32.0, 206.0),
                        t.text,
                    );
                    text(
                        "資料夾裡要有程式的 .exe，整個資料夾會被打包進安裝檔",
                        &self.f_center,
                        rect(32.0, 212.0, W - 32.0, 232.0),
                        t.sub,
                    );
                    button(Hit::PickFolder, "選擇資料夾…", false, true);
                }
                Page::Form => {
                    icon(rect(32.0, 32.0, 160.0, 160.0));
                    // 開關
                    let sw = rect(32.0, 176.0, 72.0, 200.0);
                    let on = self.knob;
                    let mix = |a: u32, c: u32| {
                        let (x, y) = (col(a, 1.0), col(c, 1.0));
                        D2D1_COLOR_F {
                            r: x.r + (y.r - x.r) * on,
                            g: x.g + (y.g - x.g) * on,
                            b: x.b + (y.b - x.b) * on,
                            a: 1.0,
                        }
                    };
                    brush.SetColor(&mix(t.track, t.accent));
                    rt.FillRoundedRectangle(&rr(sw, 12.0), &brush);
                    let kx = sw.left + 12.0 + on * 16.0;
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 { X: kx, Y: 188.0 },
                            radiusX: 10.0,
                            radiusY: 10.0,
                        },
                        b(t.knob, 1.0),
                    );
                    text(
                        "套用圓角",
                        &self.f_body,
                        rect(82.0, 176.0, 170.0, 200.0),
                        t.text,
                    );
                    let label = if self.custom.is_some() {
                        "改用主程式的圖示"
                    } else {
                        "換一張圖…"
                    };
                    button(Hit::IconButton, label, false, true);

                    // 文字欄位：框自己畫，字由系統輸入框處理
                    for (i, (label, y)) in FIELDS.iter().enumerate() {
                        text(
                            label,
                            &self.f_label,
                            rect(FIELD_X, *y, FIELD_R, y + 16.0),
                            t.sub,
                        );
                        let bx = field_box(*y);
                        rt.FillRoundedRectangle(&rr(bx, 6.0), b(t.box_bg, 1.0));
                        let focus = self.focus_field == Some(i);
                        rt.DrawRoundedRectangle(
                            &rr(bx, 6.0),
                            b(if focus { t.accent } else { t.box_border }, 1.0),
                            if focus { 2.0 } else { 1.0 },
                            None,
                        );
                    }
                    // 主程式（下拉）
                    text(
                        "主程式",
                        &self.f_label,
                        rect(FIELD_X, MAIN_Y, FIELD_R, MAIN_Y + 16.0),
                        t.sub,
                    );
                    let bx = field_box(MAIN_Y);
                    let hot = self.hover == Some(Hit::MainExe);
                    rt.FillRoundedRectangle(
                        &rr(bx, 6.0),
                        b(if hot { t.btn2 } else { t.box_bg }, 1.0),
                    );
                    rt.DrawRoundedRectangle(&rr(bx, 6.0), b(t.box_border, 1.0), 1.0, None);
                    if let Some(s) = &self.scan {
                        text(
                            &s.exes[self.main],
                            &self.f_body,
                            rect(bx.left + 10.0, bx.top, bx.right - 32.0, bx.bottom),
                            t.text,
                        );
                    }
                    // 箭頭
                    let (cx, cy) = (bx.right - 18.0, (bx.top + bx.bottom) / 2.0);
                    let arrow = b(t.sub, 1.0);
                    rt.DrawLine(
                        Vector2 {
                            X: cx - 4.0,
                            Y: cy - 2.0,
                        },
                        Vector2 { X: cx, Y: cy + 2.0 },
                        arrow,
                        1.5,
                        None,
                    );
                    rt.DrawLine(
                        Vector2 { X: cx, Y: cy + 2.0 },
                        Vector2 {
                            X: cx + 4.0,
                            Y: cy - 2.0,
                        },
                        arrow,
                        1.5,
                        None,
                    );

                    // 底部：來源、按鈕
                    if let Some(s) = &self.scan {
                        let name = s
                            .dir
                            .file_name()
                            .map(|x| x.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        text(&name, &self.f_body, rect(32.0, 396.0, 290.0, 414.0), t.text);
                        text(
                            &format!("{} 個檔案，{}", s.files, common::fmt_size(s.bytes)),
                            &self.f_small,
                            rect(32.0, 414.0, 290.0, 432.0),
                            t.sub,
                        );
                    }
                    button(Hit::PickFolder, "換資料夾…", false, true);
                    button(Hit::Make, "製作安裝檔…", true, can_make);
                }
                Page::Working | Page::Done => {
                    icon(rect(W / 2.0 - 48.0, 88.0, W / 2.0 + 48.0, 184.0));
                    let name = self.field_text(0).trim().to_string();
                    let title = if self.page == Page::Working {
                        format!("正在製作「{name}」的安裝檔")
                    } else {
                        format!("已製作「{name}」的安裝檔")
                    };
                    text(
                        &title,
                        &self.f_title,
                        rect(32.0, 204.0, W - 32.0, 230.0),
                        t.text,
                    );
                    if self.page == Page::Working {
                        let bar = rect(140.0, 248.0, W - 140.0, 254.0);
                        rt.FillRoundedRectangle(&rr(bar, 3.0), b(t.track, 1.0));
                        let fill = rect(
                            bar.left,
                            bar.top,
                            bar.left + (bar.right - bar.left) * self.shown_progress,
                            bar.bottom,
                        );
                        rt.FillRoundedRectangle(&rr(fill, 3.0), b(t.accent, 1.0));
                        text(
                            STAGES[self.stage],
                            &self.f_center,
                            rect(32.0, 264.0, W - 32.0, 284.0),
                            t.sub,
                        );
                        button(Hit::Cancel, "取消", false, true);
                    } else {
                        let file = self
                            .out
                            .as_ref()
                            .and_then(|o| o.file_name())
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        text(
                            &file,
                            &self.f_center,
                            rect(32.0, 240.0, W - 32.0, 260.0),
                            t.sub,
                        );
                        button(Hit::Again, "再做一個", false, true);
                        button(Hit::Reveal, "在檔案總管中顯示", true, true);
                    }
                }
            }
            if rt.EndDraw(None, None).is_err() {
                self.rt = None;
            }
        }
        if self.first_frame {
            self.first_frame = false;
            let ms = common::ms_since_process_start();
            if let Some(p) = &self.timing_out {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(p)
                {
                    let _ = writeln!(f, "startup_ms={ms:.1}");
                }
            }
            if self.auto_exit {
                // SAFETY: 結束訊息迴圈
                unsafe { PostQuitMessage(0) };
            }
        }
    }

    /// 動畫一格：開關的彈簧、進度條追上回報的進度。回傳還要不要繼續。
    fn step(&mut self) -> bool {
        let dt = 1.0 / 60.0;
        // 臨界阻尼彈簧（不過頭），response 0.25 秒
        let omega = 2.0 * std::f32::consts::PI / 0.25;
        let target = if self.round { 1.0 } else { 0.0 };
        let a = -omega * omega * (self.knob - target) - 2.0 * omega * self.knob_v;
        self.knob_v += a * dt;
        self.knob += self.knob_v * dt;
        let knob_done = (self.knob - target).abs() < 0.002 && self.knob_v.abs() < 0.01;
        if knob_done {
            self.knob = target;
            self.knob_v = 0.0;
        }
        // 進度條：每格追 25% 的差距
        self.shown_progress += (self.progress - self.shown_progress) * 0.25;
        let bar_done = (self.progress - self.shown_progress).abs() < 0.001;
        if bar_done {
            self.shown_progress = self.progress;
        }
        !(knob_done && bar_done)
    }
}

// ---------- 動作（會開對話框，所以不在借用狀態時做） ----------

fn act(hwnd: HWND, h: Hit) {
    match h {
        Hit::PickFolder => {
            if let Some(d) = common::pick_folder(Some(hwnd)) {
                with_app(|a| a.load_folder(d));
            }
        }
        Hit::Round => {
            with_app(|a| {
                a.round = !a.round;
                a.icon_dirty = true;
            });
            start_anim(hwnd);
        }
        Hit::IconButton => {
            let has_custom = with_app(|a| a.custom.is_some()).unwrap_or(false);
            if has_custom {
                with_app(|a| {
                    a.custom = None;
                    a.icon_dirty = true;
                });
            } else if let Some(p) = common::pick_png(Some(hwnd)) {
                let img = common::icon_from_png(&p);
                with_app(|a| {
                    a.custom = img;
                    a.icon_dirty = true;
                });
            }
        }
        Hit::MainExe => {
            let Some((exes, cur, r, px)) = with_app(|a| {
                (
                    a.scan.as_ref().map(|s| s.exes.clone()).unwrap_or_default(),
                    a.main,
                    field_box(MAIN_Y),
                    a.dpi / 96.0,
                )
            }) else {
                return;
            };
            // SAFETY: 選單是本函式建立、用完就刪；字串活到 AppendMenuW 結束
            let picked = unsafe {
                let Ok(menu) = CreatePopupMenu() else { return };
                for (i, e) in exes.iter().enumerate() {
                    let flags = if i == cur {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING
                    };
                    let _ = AppendMenuW(menu, flags, i + 1, &HSTRING::from(e.as_str()));
                }
                let mut pt = POINT {
                    x: (r.left * px) as i32,
                    y: (r.bottom * px) as i32 + 2,
                };
                let _ = ClientToScreen(hwnd, &mut pt);
                let id = TrackPopupMenuEx(
                    menu,
                    (TPM_RETURNCMD | TPM_LEFTALIGN).0,
                    pt.x,
                    pt.y,
                    hwnd,
                    None,
                );
                let _ = DestroyMenu(menu);
                id.0 as usize
            };
            if picked > 0 {
                with_app(|a| {
                    a.main = picked - 1;
                    if let Some(s) = &a.scan {
                        a.exe_icon = common::icon_from_exe(&s.main_path(a.main));
                        a.icon_dirty = true;
                    }
                });
            }
        }
        Hit::Make => {
            let Some((ok, name)) = with_app(|a| {
                (
                    a.can_make(),
                    common::default_output_name(&a.field_text(0), &a.field_text(1)),
                )
            }) else {
                return;
            };
            if !ok {
                return;
            }
            let Some(out) = common::pick_save(Some(hwnd), &name) else {
                return;
            };
            let Some((scan, cancel)) = with_app(|a| {
                let cancel = Arc::new(AtomicBool::new(false));
                a.cancel = cancel.clone();
                a.out = Some(out);
                a.progress = 0.0;
                a.shown_progress = 0.0;
                a.stage = 0;
                a.page = Page::Working;
                // 藏起輸入框時系統送來的「失去焦點」借不到狀態，這裡自己清
                a.focus_field = None;
                a.place_edits();
                (a.scan.clone(), cancel)
            }) else {
                return;
            };
            let Some(scan) = scan else { return };
            let target = hwnd.0 as usize;
            std::thread::spawn(move || {
                let hwnd = HWND(target as _);
                let r = common::fake_pack(&scan, |p, label| {
                    let stage = STAGES.iter().position(|s| *s == label).unwrap_or(0);
                    // SAFETY: 送到本程式的視窗；視窗關了就送不到，不影響
                    unsafe {
                        let _ = PostMessageW(
                            Some(hwnd),
                            WM_PROGRESS,
                            WPARAM((p * 1000.0) as usize),
                            LPARAM(stage as isize),
                        );
                    }
                    !cancel.load(Ordering::Relaxed)
                });
                // SAFETY: 同上
                unsafe {
                    let _ =
                        PostMessageW(Some(hwnd), WM_DONE, WPARAM(r.is_ok() as usize), LPARAM(0));
                }
            });
        }
        Hit::Cancel => {
            with_app(|a| a.cancel.store(true, Ordering::Relaxed));
        }
        Hit::Again => {
            with_app(|a| {
                a.page = Page::Empty;
                a.scan = None;
                a.place_edits();
            });
        }
        Hit::Reveal => {
            if let Some(o) = with_app(|a| a.out.clone()).flatten() {
                common::reveal(&o);
            }
        }
    }
    invalidate(hwnd);
}

fn dip(lp: LPARAM, dpi: f32) -> (f32, f32) {
    let x = (lp.0 & 0xffff) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xffff) as i16 as f32;
    (x * 96.0 / dpi, y * 96.0 / dpi)
}

fn hit_at(a: &App, x: f32, y: f32) -> Option<Hit> {
    layout(a.page, a.custom.is_some())
        .into_iter()
        .find(|(_, r)| inside(r, x, y))
        .map(|(h, _)| h)
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: BeginPaint/EndPaint 成對
            unsafe {
                BeginPaint(hwnd, &mut ps);
                with_app(|a| a.draw());
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let changed = with_app(|a| {
                let (x, y) = dip(lp, a.dpi);
                let h = hit_at(a, x, y);
                let c = h != a.hover;
                a.hover = h;
                c
            })
            .unwrap_or(false);
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: tme 是本函式的變數
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
                let cursor = if with_app(|a| a.hover.is_some()).unwrap_or(false) {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                if let Ok(c) = LoadCursorW(None, cursor) {
                    SetCursor(Some(c));
                }
            }
            if changed {
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            // 游標由 WM_MOUSEMOVE 設；子視窗（輸入框）自己處理
            if wp.0 == hwnd.0 as usize {
                LRESULT(1)
            } else {
                // SAFETY: 交給預設處理
                unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
            }
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.hover = None);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            with_app(|a| {
                let (x, y) = dip(lp, a.dpi);
                a.pressed = hit_at(a, x, y);
            });
            // SAFETY: 本視窗；點空白處把焦點從輸入框拿回來
            unsafe {
                SetCapture(hwnd);
                let _ = SetFocus(Some(hwnd));
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            // SAFETY: 放開滑鼠擷取
            unsafe {
                let _ = ReleaseCapture();
            }
            let fire = with_app(|a| {
                let (x, y) = dip(lp, a.dpi);
                let p = a.pressed.take();
                p.filter(|&p| Some(p) == hit_at(a, x, y))
            })
            .flatten();
            invalidate(hwnd);
            if let Some(h) = fire {
                act(hwnd, h);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ANIM => {
            let more = with_app(|a| a.step()).unwrap_or(false);
            if !more {
                // SAFETY: 本視窗的計時器
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_ANIM);
                }
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_PROGRESS => {
            with_app(|a| {
                a.progress = wp.0 as f32 / 1000.0;
                a.stage = lp.0 as usize;
            });
            start_anim(hwnd);
            LRESULT(0)
        }
        WM_DONE => {
            with_app(|a| {
                if wp.0 == 1 {
                    a.page = Page::Done;
                } else {
                    a.page = Page::Form;
                }
                a.place_edits();
            });
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DROPFILES => {
            let drop = HDROP(wp.0 as _);
            let mut buf = [0u16; 1024];
            // SAFETY: drop 是系統給的；buf 的長度就是傳進去的長度；用完 DragFinish
            let n = unsafe {
                let n = DragQueryFileW(drop, 0, Some(&mut buf));
                DragFinish(drop);
                n
            };
            let p = PathBuf::from(String::from_utf16_lossy(&buf[..n as usize]));
            if p.is_dir()
                && with_app(|a| matches!(a.page, Page::Empty | Page::Form)).unwrap_or(false)
            {
                with_app(|a| a.load_folder(p));
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wp.0 & 0xffff;
            let code = ((wp.0 >> 16) & 0xffff) as u32;
            if id == IDOK.0 as usize {
                // 在輸入框按 Enter
                act(hwnd, Hit::Make);
            } else if (100..103).contains(&id) {
                let i = id - 100;
                match code {
                    EN_SETFOCUS => {
                        with_app(|a| a.focus_field = Some(i));
                    }
                    EN_KILLFOCUS => {
                        with_app(|a| {
                            if a.focus_field == Some(i) {
                                a.focus_field = None;
                            }
                        });
                    }
                    _ => {}
                }
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wp.0 as _);
            let (t, br) =
                with_app(|a| (a.theme, a.edit_brush)).unwrap_or((LIGHT, HBRUSH::default()));
            // SAFETY: hdc 是系統給的
            unsafe {
                SetTextColor(hdc, colorref(t.text));
                SetBkColor(hdc, colorref(t.box_bg));
            }
            LRESULT(br.0 as isize)
        }
        WM_DESTROY => {
            // SAFETY: 結束訊息迴圈
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: 交給預設處理
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut start_dir, mut timing_out, mut auto_exit, mut dark, mut round) =
        (None, None, false, None, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--timing-out" => timing_out = args.next().map(PathBuf::from),
            "--auto-exit" => auto_exit = true,
            "--dark" => dark = Some(true),
            "--light" => dark = Some(false),
            "--round" => round = true,
            _ => start_dir = Some(PathBuf::from(a)),
        }
    }
    let dark = dark.unwrap_or_else(system_dark);
    let theme = if dark { DARK } else { LIGHT };

    // SAFETY: 以下都是建立視窗、COM 物件的一般呼叫
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let dash = d2d.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_DASH,
                dashCap: D2D1_CAP_STYLE_ROUND,
                ..Default::default()
            },
            None,
        )?;

        let instance = GetModuleHandleW(None)?;
        let class = w!("DewPackExp07");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let dpi = GetDpiForSystem();
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: (W * dpi as f32 / 96.0).round() as i32,
            bottom: (H * dpi as f32 / 96.0).round() as i32,
        };
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, WS_EX_ACCEPTFILES, dpi);
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            class,
            w!("Dew 打包工具"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rc.right - rc.left,
            rc.bottom - rc.top,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let real_dpi = GetDpiForWindow(hwnd) as f32;
        let dark_bool = BOOL(dark as i32);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_bool as *const BOOL as _,
            size_of::<BOOL>() as u32,
        );
        // 標題列跟內容同色
        let cap = colorref(theme.bg);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            &cap as *const COLORREF as _,
            size_of::<COLORREF>() as u32,
        );

        // 系統輸入框：沒有框，字型跟畫面一樣
        let mut lf = LOGFONTW {
            lfHeight: -((13.0 * real_dpi / 96.0).round() as i32),
            lfWeight: 400,
            lfQuality: CLEARTYPE_QUALITY,
            ..Default::default()
        };
        for (d, s) in lf.lfFaceName.iter_mut().zip(wide("Segoe UI Variable Text")) {
            *d = s;
        }
        let font = CreateFontIndirectW(&lf);
        let mut edits = [HWND::default(); 3];
        for (i, e) in edits.iter_mut().enumerate() {
            *e = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                None,
                WS_CHILD | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                10,
                10,
                Some(hwnd),
                Some(HMENU((100 + i) as _)),
                Some(instance.into()),
                None,
            )?;
            SendMessageW(
                *e,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
        }

        let app = App {
            hwnd,
            dpi: real_dpi,
            theme,
            page: Page::Empty,
            scan: None,
            main: 0,
            exe_icon: None,
            custom: None,
            round,
            knob: if round { 1.0 } else { 0.0 },
            knob_v: 0.0,
            progress: 0.0,
            shown_progress: 0.0,
            stage: 0,
            out: None,
            cancel: Arc::new(AtomicBool::new(false)),
            hover: None,
            pressed: None,
            focus_field: None,
            edits,
            edit_brush: CreateSolidBrush(colorref(theme.box_bg)),
            d2d,
            rt: None,
            brush: None,
            dash,
            icon_bmp: None,
            icon_dirty: true,
            f_label: text_format(&dw, 12.0, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            f_small: text_format(&dw, 12.0, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            f_body: text_format(&dw, 13.0, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            f_center: text_format(&dw, 13.0, DWRITE_FONT_WEIGHT_NORMAL, true)?,
            f_title: text_format(&dw, 17.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, true)?,
            f_button: text_format(&dw, 13.0, DWRITE_FONT_WEIGHT_NORMAL, true)?,
            first_frame: true,
            timing_out,
            auto_exit,
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        if let Some(d) = start_dir {
            with_app(|a| a.load_folder(d));
        }
        with_app(|a| a.place_edits());
        let _ = ShowWindow(hwnd, SW_SHOW);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            // Tab 在輸入框之間跳、Enter 送出（IDOK）
            if IsDialogMessageW(hwnd, &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
