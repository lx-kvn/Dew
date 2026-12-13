//! 打包工具的狀態、版面和畫畫。這裡不碰 Win32 視窗，視窗的事在 `window.rs`。
//!
//! 座標一律是 DIP（96 dpi 下的像素）。畫的時候用 `SetDpi` 讓 Direct2D 自己縮放，
//! 點擊判斷用的也是同一份 [`layout`]，不會兩邊各算一次。

use std::path::PathBuf;

use builder::{BuildConfig, Scan};
use ui::color::{DARK, LIGHT, Theme};
use ui::geom::{inside, rect, wide};
use ui::text::{self, Align};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::Result;

/// 視窗內容的大小（DIP），照實驗 07。
pub const W: f32 = 560.0;
pub const H: f32 = 460.0;

/// 可以點的東西。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    PickFolder,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    /// 還沒選東西，等使用者拖進來
    Empty,
    /// 背景在掃描
    Loading,
    /// 暫時的填資料頁，038 會換成真的表單
    Form,
}

/// 背景掃描的結果，用信箱交給視窗。
pub struct Loaded {
    /// 成功：掃描結果，加上（從設定檔來的話）設定檔路徑和內容。失敗：要給使用者看的訊息。
    pub result: std::result::Result<(Scan, Option<(PathBuf, BuildConfig)>), String>,
}

// ---------- 版面 ----------

/// 虛線框（也是整個內容區）。
pub fn zone() -> D2D_RECT_F {
    rect(32.0, 32.0, W - 32.0, H - 56.0)
}

pub fn title_rect() -> D2D_RECT_F {
    rect(48.0, 160.0, W - 48.0, 186.0)
}

pub fn sub_rect() -> D2D_RECT_F {
    rect(48.0, 192.0, W - 48.0, 212.0)
}

/// 錯誤訊息，在虛線框下面，最多兩行。
pub fn error_rect() -> D2D_RECT_F {
    rect(32.0, 412.0, W - 32.0, 452.0)
}

/// 這一頁上所有可以點的東西。
pub fn layout(page: Page) -> Vec<(Hit, D2D_RECT_F)> {
    match page {
        Page::Empty => vec![(
            Hit::PickFolder,
            rect(W / 2.0 - 64.0, 240.0, W / 2.0 + 64.0, 272.0),
        )],
        Page::Loading | Page::Form => Vec::new(),
    }
}

/// 檔案大小轉成人看的字（1024 進位）。
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64 / 1024.0;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    format!("{v:.1} {}", UNITS[unit])
}

// ---------- 狀態 ----------

pub struct App {
    pub dpi: f32,
    pub dark: bool,
    pub page: Page,
    /// 滑鼠停在哪個按鈕上、按下去的是哪個
    hover: Option<Hit>,
    pressed: Option<Hit>,
    /// 已經叫系統在滑鼠離開時通知
    pub tracking: bool,
    /// 紅字訊息；換頁或掃描成功就清掉
    pub error: Option<String>,
    /// 讀取中顯示的名字
    pub loading_name: String,
    /// 掃描結果（038 起用來填表單）
    pub source: Option<Scan>,
    /// 從設定檔來的才有
    pub config: Option<(PathBuf, BuildConfig)>,
}

impl App {
    pub fn new(dpi: f32, dark: bool) -> Self {
        Self {
            dpi,
            dark,
            page: Page::Empty,
            hover: None,
            pressed: None,
            tracking: false,
            error: None,
            loading_name: String::new(),
            source: None,
            config: None,
        }
    }

    /// 可不可以接新的拖放或選資料夾（讀取中不收）。
    pub fn accepts_input(&self) -> bool {
        self.page != Page::Loading
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        layout(self.page)
            .into_iter()
            .find(|(_, r)| inside(r, x, y))
            .map(|(h, _)| h)
    }

    /// 回傳畫面要不要重畫。
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let h = self.hit(x, y);
        let changed = h != self.hover;
        self.hover = h;
        changed
    }

    pub fn mouse_leave(&mut self) {
        self.hover = None;
        self.tracking = false;
    }

    /// 按下：按在按鈕上才記住，按下去的當下就會變色。
    pub fn mouse_down(&mut self, x: f32, y: f32) {
        self.pressed = self.hit(x, y);
        self.hover = self.pressed;
    }

    /// 放開：還在同一個按鈕上才算點下去。
    pub fn mouse_up(&mut self, x: f32, y: f32) -> Option<Hit> {
        let down = self.pressed.take();
        let up = self.hit(x, y);
        self.hover = up;
        if down.is_some() && down == up {
            down
        } else {
            None
        }
    }

    /// 滑鼠被搶走（跳出別的視窗）：當作取消。
    pub fn mouse_cancel(&mut self) {
        self.pressed = None;
    }

    /// 開始背景掃描，畫面換成「正在讀取…」。
    pub fn start_loading(&mut self, name: String) {
        self.page = Page::Loading;
        self.loading_name = name;
        self.error = None;
        self.hover = None;
        self.pressed = None;
    }

    /// 背景掃描做完了。失敗回空白頁、顯示錯誤；成功進暫時的填資料頁。
    pub fn finish_loading(&mut self, loaded: Loaded) {
        match loaded.result {
            Ok((scan, config)) => {
                self.source = Some(scan);
                self.config = config;
                self.page = Page::Form;
                self.error = None;
            }
            Err(msg) => {
                self.source = None;
                self.config = None;
                self.page = Page::Empty;
                self.error = Some(msg);
            }
        }
    }

    /// 拖進來的東西不能用：不換頁，只顯示紅字。
    pub fn reject(&mut self, msg: &str) {
        self.error = Some(msg.to_string());
    }

    fn theme(&self) -> Theme {
        if self.dark { DARK } else { LIGHT }
    }

    /// 暫時的填資料頁要顯示的三行字：資料夾名稱、檔案數和大小、主程式。
    fn form_lines(&self) -> (String, String, String) {
        let Some(scan) = &self.source else {
            return Default::default();
        };
        let folder = scan
            .source
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| scan.source.display().to_string());
        let stats = format!(
            "{} 個檔案，共 {}",
            scan.files.len(),
            format_size(scan.total_bytes)
        );
        let main = match scan.guess_main() {
            Some(m) => format!("主程式：{m}"),
            None => "資料夾裡沒有 .exe".to_string(),
        };
        (folder, stats, main)
    }

    // ---------- 畫 ----------

    pub fn draw(&self, g: &Gfx, fonts: &Fonts) {
        let t = self.theme();
        let rt = &g.rt;
        let brush = &g.brush;
        let color = |c: D2D1_COLOR_F| {
            // SAFETY: 一般 COM 呼叫
            unsafe { brush.SetColor(&c) };
            brush
        };
        let draw_text = |s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F| {
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.DrawText(
                    &wide(s),
                    f,
                    &r,
                    color(c),
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        };
        let rounded = |r: D2D_RECT_F, radius: f32| D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        let alpha = |c: D2D1_COLOR_F, a: f32| D2D1_COLOR_F { a, ..c };

        // SAFETY: 以下都是一般 COM 呼叫（BeginDraw/EndDraw 由呼叫的人成對處理）
        unsafe {
            rt.Clear(Some(&t.bg));
            match self.page {
                Page::Empty => {
                    let z = rounded(zone(), 12.0);
                    rt.FillRoundedRectangle(&z, color(alpha(t.box_bg, 0.6)));
                    rt.DrawRoundedRectangle(&z, color(alpha(t.sub, 0.6)), 1.5, &g.dash);
                    draw_text("拖進程式的資料夾", &fonts.title, title_rect(), t.text);
                    draw_text("或之前存的 .dew.json", &fonts.body, sub_rect(), t.sub);
                    for (hit, r) in layout(self.page) {
                        let label = match hit {
                            Hit::PickFolder => "選擇資料夾…",
                        };
                        // 按下去的當下就變：顏色加上往內縮一點（回饋在按下時，不是放開時）
                        let hot = self.hover == Some(hit);
                        let down = hot && self.pressed == Some(hit);
                        let bg = if hot { t.accent_hover } else { t.accent };
                        let r2 = if down {
                            rect(r.left + 1.0, r.top + 0.5, r.right - 1.0, r.bottom - 0.5)
                        } else {
                            r
                        };
                        rt.FillRoundedRectangle(&rounded(r2, 8.0), color(bg));
                        draw_text(label, &fonts.button, r2, rgb_white());
                    }
                }
                Page::Loading => {
                    let z = rounded(zone(), 12.0);
                    rt.FillRoundedRectangle(&z, color(alpha(t.box_bg, 0.6)));
                    rt.DrawRoundedRectangle(&z, color(t.box_border), 1.0, None);
                    draw_text("正在讀取…", &fonts.title, title_rect(), t.text);
                    draw_text(&self.loading_name, &fonts.body, sub_rect(), t.sub);
                }
                Page::Form => {
                    let z = rounded(zone(), 12.0);
                    rt.FillRoundedRectangle(&z, color(t.box_bg));
                    rt.DrawRoundedRectangle(&z, color(t.box_border), 1.0, None);
                    let (folder, stats, main) = self.form_lines();
                    draw_text(&folder, &fonts.title, title_rect(), t.text);
                    draw_text(&stats, &fonts.body, sub_rect(), t.sub);
                    draw_text(
                        &main,
                        &fonts.body,
                        rect(48.0, 216.0, W - 48.0, 236.0),
                        t.sub,
                    );
                }
            }
            if let Some(e) = &self.error {
                draw_text(e, &fonts.error, error_rect(), t.red);
            }
        }
    }
}

fn rgb_white() -> D2D1_COLOR_F {
    ui::color::hex(0xffffff, 1.0)
}

// ---------- 畫圖資源 ----------

/// 跟視窗綁在一起的畫圖資源，視窗大小或 DPI 變了就整個重建。
pub struct Gfx {
    pub rt: ID2D1HwndRenderTarget,
    pub brush: ID2D1SolidColorBrush,
    pub dash: ID2D1StrokeStyle,
}

pub struct Fonts {
    pub title: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub button: IDWriteTextFormat,
    pub error: IDWriteTextFormat,
}

impl Fonts {
    pub fn new(dw: &IDWriteFactory) -> Result<Self> {
        let family = if text::has_family(dw, "Segoe UI Variable Text") {
            "Segoe UI Variable Text"
        } else {
            "Segoe UI"
        };
        let make = |size: f32, weight: DWRITE_FONT_WEIGHT, wrap: bool| -> Result<_> {
            let f = text::format(dw, family, size, weight, Align::Center, wrap, None)?;
            // SAFETY: 一般 COM 呼叫
            unsafe { f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)? };
            Ok(f)
        };
        Ok(Self {
            title: make(20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?,
            body: make(13.0, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            button: make(13.0, DWRITE_FONT_WEIGHT_MEDIUM, false)?,
            error: make(13.0, DWRITE_FONT_WEIGHT_NORMAL, true)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlap(a: &D2D_RECT_F, b: &D2D_RECT_F) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    #[test]
    fn 空白頁的按鈕在視窗內且在框內() {
        let window = rect(0.0, 0.0, W, H);
        let btns = layout(Page::Empty);
        assert_eq!(btns.len(), 1);
        for (_, r) in &btns {
            assert!(r.left >= window.left && r.right <= window.right);
            assert!(r.top >= window.top && r.bottom <= window.bottom);
            let z = zone();
            assert!(r.left >= z.left && r.right <= z.right);
            assert!(r.top >= z.top && r.bottom <= z.bottom);
        }
    }

    #[test]
    fn 空白頁的按鈕不壓到字和錯誤訊息() {
        for (_, r) in layout(Page::Empty) {
            assert!(!overlap(&r, &title_rect()));
            assert!(!overlap(&r, &sub_rect()));
            assert!(!overlap(&r, &error_rect()));
        }
        // 錯誤訊息在框外面、視窗裡面
        assert!(!overlap(&error_rect(), &zone()));
        assert!(error_rect().bottom <= H);
    }

    #[test]
    fn 點擊判斷跟版面同一份() {
        let app = App::new(96.0, false);
        let (hit, r) = layout(Page::Empty)[0];
        assert_eq!(
            app.hit((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0),
            Some(hit)
        );
        assert_eq!(app.hit(1.0, 1.0), None);
    }

    #[test]
    fn 按下後在別處放開不算點擊() {
        let mut app = App::new(96.0, false);
        let (hit, r) = layout(Page::Empty)[0];
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        app.mouse_down(cx, cy);
        assert_eq!(app.mouse_up(1.0, 1.0), None);
        app.mouse_down(cx, cy);
        assert_eq!(app.mouse_up(cx, cy), Some(hit));
    }

    #[test]
    fn 檔案大小的字() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1536 * 1024), "1.5 MB");
        assert_eq!(format_size(5 * 1024 * 1024 * 1024), "5.0 GB");
    }

    #[test]
    fn 失敗回空白頁並留下訊息() {
        let mut app = App::new(96.0, false);
        app.start_loading("x".into());
        assert_eq!(app.page, Page::Loading);
        assert!(!app.accepts_input());
        app.finish_loading(Loaded {
            result: Err("壞了".into()),
        });
        assert_eq!(app.page, Page::Empty);
        assert_eq!(app.error.as_deref(), Some("壞了"));
    }
}
