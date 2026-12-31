//! 歡迎頁和「設定」面板：版面、顯示的文字和畫畫（任務單 119）。
//!
//! 這裡只根據 [`Welcome`] 畫畫。狀態和點擊的處理在 `view.rs`。

use std::path::{Path, PathBuf};

use ui::color::{Theme, hex};
use ui::geom::{rect, wide};
use ui::i18n::{Lang, Text};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Imaging::*;
use windows::core::Result;

use crate::settings::LangChoice;
use crate::texts;
use crate::view::{Fonts, Gfx, H, Hit, UpdateState, W};

/// 最近使用的一個設定檔。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentItem {
    pub path: PathBuf,
    pub name: String,
    /// 會放進安裝檔的圖示。還沒讀到或讀取失敗時是 `None`。
    pub icon: Option<Vec<u8>>,
}

/// 下拉欄位和選單裡的語言，依顯示順序。
pub const LANG_CHOICES: [LangChoice; 5] = [
    LangChoice::System,
    LangChoice::Fixed(Lang::ZhTw),
    LangChoice::Fixed(Lang::ZhCn),
    LangChoice::Fixed(Lang::En),
    LangChoice::Fixed(Lang::Ja),
];

/// 語言選項顯示的字。四種語言固定使用自己的名稱，不隨介面語言改變。
pub fn choice_label(choice: LangChoice, lang: Lang) -> &'static str {
    match choice {
        LangChoice::System => texts::LANG_SYSTEM.get(lang),
        LangChoice::Fixed(Lang::ZhTw) => "繁體中文",
        LangChoice::Fixed(Lang::ZhCn) => "简体中文",
        LangChoice::Fixed(Lang::En) => "English",
        LangChoice::Fixed(Lang::Ja) => "日本語",
    }
}

/// 清單第二行的字：上層資料夾的名稱和檔名。上層是磁碟機根目錄時保留磁碟機代號。
pub fn location(path: &Path) -> String {
    let Some(file) = path.file_name() else {
        return path.display().to_string();
    };
    let file = file.to_string_lossy();
    let Some(parent) = path.parent() else {
        return file.into_owned();
    };
    let folder = parent
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| parent.to_string_lossy().trim_end_matches('\\').to_string());
    if folder.is_empty() {
        file.into_owned()
    } else {
        format!("{folder}\\{file}")
    }
}

// ---------- 版面 ----------

/// 左欄的寬度，也是右欄的左緣。
pub const SIDE_W: f32 = 250.0;
const BTN_L: f32 = 32.0;
const BTN_R: f32 = 218.0;
pub const ROW_H: f32 = 52.0;
const ROWS_TOP: f32 = 48.0;
/// 清單最多顯示的筆數。
pub const MAX_ROWS: usize = 6;
/// 列的圓角。
const ROW_RADIUS: f32 = 7.0;
/// 圖示的邊長。
pub const LOGO_D: f32 = 88.0;
pub const ICON_D: f32 = 32.0;
/// 錯誤訊息最多幾行。說明文字最多兩行。
const ERROR_LINES: usize = 4;

pub fn logo_rect() -> D2D_RECT_F {
    rect(81.0, 60.0, 81.0 + LOGO_D, 60.0 + LOGO_D)
}

pub fn name_rect() -> D2D_RECT_F {
    rect(0.0, 162.0, SIDE_W, 188.0)
}

pub fn folder_rect() -> D2D_RECT_F {
    rect(BTN_L, 232.0, BTN_R, 264.0)
}

pub fn config_rect() -> D2D_RECT_F {
    rect(BTN_L, 274.0, BTN_R, 306.0)
}

pub fn settings_rect() -> D2D_RECT_F {
    rect(BTN_L, 404.0, BTN_R, 436.0)
}

pub fn recent_label_rect() -> D2D_RECT_F {
    rect(272.0, 24.0, 548.0, 40.0)
}

pub fn row_rect(i: usize) -> D2D_RECT_F {
    let top = ROWS_TOP + ROW_H * i as f32;
    rect(262.0, top, 548.0, top + ROW_H)
}

/// 整個清單的區域，清單是空的時候在這裡置中顯示說明。
pub fn list_rect() -> D2D_RECT_F {
    rect(262.0, ROWS_TOP, 548.0, ROWS_TOP + ROW_H * MAX_ROWS as f32)
}

/// 清單下方的說明文字，兩行。
pub fn hint_rect() -> D2D_RECT_F {
    rect(272.0, 382.0, 548.0, 422.0)
}

/// 錯誤訊息和說明文字在同一個位置，但是可以排比較多行。
pub fn error_rect() -> D2D_RECT_F {
    rect(272.0, 382.0, 548.0, 452.0)
}

pub fn panel_rect() -> D2D_RECT_F {
    rect(100.0, 108.0, 460.0, 372.0)
}

pub fn panel_title_rect() -> D2D_RECT_F {
    rect(124.0, 128.0, 436.0, 154.0)
}

pub fn language_label_rect() -> D2D_RECT_F {
    rect(124.0, 172.0, 220.0, 202.0)
}

pub fn language_rect() -> D2D_RECT_F {
    rect(228.0, 172.0, 436.0, 202.0)
}

pub fn auto_update_label_rect() -> D2D_RECT_F {
    rect(124.0, 214.0, 384.0, 238.0)
}

/// 「自動檢查更新」開關的軌道。
pub fn auto_update_track() -> D2D_RECT_F {
    rect(396.0, 214.0, 436.0, 238.0)
}

/// 「自動檢查更新」開關那一整列（點哪裡都算），也是焦點框的範圍。
pub fn auto_update_row() -> D2D_RECT_F {
    rect(124.0, 214.0, 436.0, 238.0)
}

pub fn version_rect() -> D2D_RECT_F {
    rect(124.0, 250.0, 270.0, 282.0)
}

/// 「檢查更新」：右緣固定，寬度跟著文字，最少 88。
pub fn check_update_rect(lang: Lang) -> D2D_RECT_F {
    button_rect(texts::CHECK_UPDATE.get(lang), 88.0, 250.0)
}

/// 有新版本時取代「檢查更新」的「開啟下載頁」，位置的算法相同。
pub fn open_download_rect(lang: Lang) -> D2D_RECT_F {
    button_rect(texts::OPEN_DOWNLOAD.get(lang), 88.0, 250.0)
}

/// 檢查結果那一列，只顯示文字，不能點。
pub fn update_result_rect() -> D2D_RECT_F {
    rect(124.0, 288.0, 436.0, 306.0)
}

/// 歡迎頁的新版本，在「設定」的上方。
pub fn download_rect() -> D2D_RECT_F {
    rect(BTN_L, 374.0, BTN_R, 398.0)
}

/// 「無法儲存設定」和「無法開啟瀏覽器」的位置，在「完成」的左邊。
pub fn save_failed_rect(lang: Lang) -> D2D_RECT_F {
    rect(124.0, 327.0, done_rect(lang).left - 12.0, 345.0)
}

/// 可以直接安裝更新時取代「開啟下載頁」的「更新」，位置的算法相同。
pub fn update_now_rect(lang: Lang) -> D2D_RECT_F {
    button_rect(texts::UPDATE_NOW.get(lang), 88.0, 250.0)
}

/// 「完成」：右緣固定，寬度跟著文字，最少 80。
pub fn done_rect(lang: Lang) -> D2D_RECT_F {
    button_rect(texts::DONE.get(lang), 80.0, 320.0)
}

/// 面板裡靠右的按鈕：右緣 436、高 32，寬度是估計的文字寬度加 32，最少 `min`。
fn button_rect(label: &str, min: f32, top: f32) -> D2D_RECT_F {
    rect(436.0 - button_width(label, min), top, 436.0, top + 32.0)
}

/// 面板裡按鈕的寬度。
pub fn button_width(label: &str, min: f32) -> f32 {
    let w: f32 = label
        .chars()
        .map(|c| if c.is_ascii() { 7.0 } else { 13.0 })
        .sum::<f32>()
        + 32.0;
    w.max(min)
}

/// 歡迎頁上可以點的東西。面板開啟時只有面板裡的項目。
pub fn layout(
    recent: usize,
    settings_open: bool,
    lang: Lang,
    update: &UpdateState,
) -> Vec<(Hit, D2D_RECT_F)> {
    let newer = matches!(update, UpdateState::Newer(_));
    if settings_open {
        // 有新版本時，「檢查更新」的位置換成「開啟下載頁」
        let action = if newer {
            (Hit::Download, open_download_rect(lang))
        } else {
            (Hit::CheckUpdate, check_update_rect(lang))
        };
        return vec![
            (Hit::Language, language_rect()),
            (Hit::AutoUpdate, auto_update_row()),
            action,
            (Hit::Done, done_rect(lang)),
        ];
    }
    let mut v = vec![
        (Hit::PickFolder, folder_rect()),
        (Hit::PickConfig, config_rect()),
        (Hit::Settings, settings_rect()),
    ];
    if newer {
        v.push((Hit::Download, download_rect()));
    }
    v.extend((0..recent.min(MAX_ROWS)).map(|i| (Hit::Recent(i), row_rect(i))));
    v
}

/// 檢查更新的結果要顯示的字。沒有檢查過時不顯示。
pub fn update_text(update: &UpdateState, lang: Lang) -> Option<String> {
    Some(match update {
        UpdateState::Idle => return None,
        UpdateState::Checking => texts::UPDATE_CHECKING.get(lang).to_string(),
        UpdateState::Latest => texts::UPDATE_LATEST.get(lang).to_string(),
        UpdateState::Failed => texts::UPDATE_FAILED.get(lang).to_string(),
        UpdateState::Newer(v) => texts::UPDATE_NEWER.fill(lang, &[("v", v)]),
    })
}

/// 畫面上實際顯示的字。可以直接安裝更新時，新版本使用另一段文字。
pub fn shown_update_text(update: &UpdateState, lang: Lang, installable: bool) -> Option<String> {
    match update {
        UpdateState::Newer(v) if installable => {
            Some(texts::UPDATE_AVAILABLE.fill(lang, &[("v", v)]))
        }
        _ => update_text(update, lang),
    }
}

// ---------- 圖示 ----------

/// `Dew` 的圖示：`assets/dew.ico` 裡最大的那一張。
pub fn logo(wic: &IWICImagingFactory) -> Option<IWICBitmap> {
    const ICO: &[u8] = include_bytes!("../assets/dew.ico");
    // SAFETY: ICO 是靜態資料；CacheOnLoad 讀完才回來
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(ICO).ok()?;
        let dec = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let largest = (0..dec.GetFrameCount().ok()?)
            .filter_map(|i| {
                let frame = dec.GetFrame(i).ok()?;
                let (mut w, mut h) = (0, 0);
                frame.GetSize(&mut w, &mut h).ok()?;
                Some((w, frame))
            })
            .max_by_key(|(w, _)| *w)?
            .1;
        wic.CreateBitmapFromSource(&largest, WICBitmapCacheOnLoad)
            .ok()
    }
}

// ---------- 畫 ----------

/// 畫歡迎頁需要的狀態。
pub struct Welcome<'a> {
    pub theme: Theme,
    pub lang: Lang,
    pub recent: &'a [RecentItem],
    pub error: Option<&'a str>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub kfocus: Option<Hit>,
    /// 目前選擇的語言
    pub choice: LangChoice,
    /// 設定面板內容的透明度。0 是沒有內容。
    pub panel: f32,
    /// 背景變暗和面板外框的透明度。0 是沒有面板。
    pub surface: f32,
    /// 面板外框目前的位置。設定面板和更新面板之間切換時會改變大小。
    pub frame: D2D_RECT_F,
    /// 可以直接安裝更新嗎。
    pub installable: bool,
    pub save_failed: bool,
    /// 下載頁沒有開啟成功
    pub open_failed: bool,
    /// 有面板開著嗎。開著時歡迎頁的新版本不畫滑過和焦點，因為面板裡也有同一個 `Hit`。
    pub covered: bool,
    pub update: &'a UpdateState,
}

/// 歡迎頁、設定面板和更新面板共用的畫筆。
pub struct Pen<'a> {
    pub g: &'a Gfx,
    /// 之後畫的東西都乘上這個透明度
    pub alpha: f32,
}

/// 按鈕的狀態。
#[derive(Clone, Copy, Default)]
pub struct ButtonState {
    pub primary: bool,
    pub hot: bool,
    pub down: bool,
    pub disabled: bool,
    pub focus: bool,
}

impl Pen<'_> {
    fn brush(&self, c: D2D1_COLOR_F) -> &ID2D1SolidColorBrush {
        // SAFETY: 一般 COM 呼叫
        unsafe {
            self.g.brush.SetColor(&D2D1_COLOR_F {
                a: c.a * self.alpha,
                ..c
            })
        };
        &self.g.brush
    }

    pub fn fill(&self, r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F) {
        // SAFETY: 一般 COM 呼叫
        unsafe {
            self.g
                .rt
                .FillRoundedRectangle(&rounded(r, radius), self.brush(c))
        };
    }

    fn stroke(&self, r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F, width: f32) {
        // SAFETY: 一般 COM 呼叫
        unsafe {
            self.g
                .rt
                .DrawRoundedRectangle(&rounded(r, radius), self.brush(c), width, None)
        };
    }

    /// 鍵盤焦點框，畫法和其他頁的按鈕相同。
    fn ring(&self, r: D2D_RECT_F, radius: f32, accent: D2D1_COLOR_F) {
        let o = 3.0;
        let rr = rect(r.left - o, r.top - o, r.right + o, r.bottom + o);
        self.stroke(rr, radius + o, accent, 2.0);
    }

    pub fn text(&self, s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F) {
        // SAFETY: 一般 COM 呼叫
        unsafe {
            self.g.rt.DrawText(
                &wide(s),
                f,
                &r,
                self.brush(c),
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            )
        };
    }

    /// 面板後面的變暗背景，以及面板的底色和外框。`height` 是要變暗的視窗高度。
    /// 捨棄變更的警示也使用這個畫法。
    pub(crate) fn surface(&self, p: D2D_RECT_F, t: &Theme, height: f32) {
        self.fill(rect(0.0, 0.0, W, height), 0.0, hex(0x000000, 0.35));
        self.fill(p, 10.0, t.box_bg);
        self.stroke(p, 10.0, t.box_border, 1.0);
    }

    pub fn button(&self, t: &Theme, fonts: &Fonts, r: D2D_RECT_F, label: &str, state: ButtonState) {
        let (bg, fg) = if state.primary {
            (
                if state.hot { t.accent_hover } else { t.accent },
                hex(0xffffff, 1.0),
            )
        } else {
            (
                if state.hot { t.btn2_hover } else { t.btn2 },
                if state.disabled { t.sub } else { t.text },
            )
        };
        let shown = if state.down {
            rect(r.left + 1.0, r.top + 0.5, r.right - 1.0, r.bottom - 0.5)
        } else {
            r
        };
        self.fill(shown, 8.0, bg);
        self.text(label, &fonts.button, shown, fg);
        if state.focus {
            self.ring(r, 8.0, t.accent);
        }
    }

    pub fn bitmap(&self, bmp: Option<&ID2D1Bitmap>, r: D2D_RECT_F) {
        if let Some(bmp) = bmp {
            // SAFETY: 一般 COM 呼叫
            unsafe {
                self.g.rt.DrawBitmap(
                    bmp,
                    Some(&r),
                    self.alpha,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                )
            };
        }
    }
}

fn rounded(r: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: r,
        radiusX: radius,
        radiusY: radius,
    }
}

impl Welcome<'_> {
    pub fn draw(&self, g: &Gfx, fonts: &Fonts) {
        let pen = Pen { g, alpha: 1.0 };
        self.draw_page(&pen, fonts);
        if self.surface > 0.0 {
            let pen = Pen {
                g,
                alpha: self.surface.clamp(0.0, 1.0),
            };
            pen.surface(self.frame, &self.theme, H);
        }
        if self.panel > 0.0 {
            let pen = Pen {
                g,
                alpha: self.panel.clamp(0.0, 1.0),
            };
            self.draw_panel(&pen, fonts);
        }
    }

    /// 面板開啟時，後面的東西不畫滑過、按下和焦點。
    fn state(&self, hit: Hit) -> (bool, bool) {
        let hot = self.hover == Some(hit);
        (hot, hot && self.pressed == Some(hit))
    }

    fn button(
        &self,
        pen: &Pen,
        fonts: &Fonts,
        hit: Hit,
        r: D2D_RECT_F,
        label: Text,
        primary: bool,
    ) {
        // 檢查中的「檢查更新」是停用的
        let disabled = hit == Hit::CheckUpdate && *self.update == UpdateState::Checking;
        let (hot, down) = if disabled {
            (false, false)
        } else {
            self.state(hit)
        };
        let state = ButtonState {
            primary,
            hot,
            down,
            disabled,
            focus: self.kfocus == Some(hit),
        };
        pen.button(&self.theme, fonts, r, label.get(self.lang), state);
    }

    fn draw_page(&self, pen: &Pen, fonts: &Fonts) {
        let t = &self.theme;
        // 右欄的底色和分隔線
        pen.fill(rect(SIDE_W, 0.0, W, H), 0.0, t.box_bg);
        pen.fill(rect(SIDE_W, 0.0, SIDE_W + 1.0, H), 0.0, t.box_border);

        pen.bitmap(pen.g.logo.as_ref(), logo_rect());
        pen.text(ui::product::PRODUCT_NAME, &fonts.title, name_rect(), t.text);
        self.button(
            pen,
            fonts,
            Hit::PickFolder,
            folder_rect(),
            texts::WELCOME_FOLDER,
            true,
        );
        self.button(
            pen,
            fonts,
            Hit::PickConfig,
            config_rect(),
            texts::PICK_CONFIG,
            false,
        );
        // 「設定」平常沒有底色
        let (hot, down) = self.state(Hit::Settings);
        if hot {
            let bg = if down { t.btn2_hover } else { t.btn2 };
            pen.fill(settings_rect(), 8.0, bg);
        }
        pen.text(
            texts::SETTINGS.get(self.lang),
            &fonts.button,
            settings_rect(),
            t.text,
        );
        if self.kfocus == Some(Hit::Settings) {
            pen.ring(settings_rect(), 8.0, t.accent);
        }
        self.draw_download(pen, fonts);

        pen.text(
            texts::RECENT.get(self.lang),
            &fonts.label,
            recent_label_rect(),
            t.sub,
        );
        if self.recent.is_empty() {
            pen.text(
                texts::RECENT_EMPTY.get(self.lang),
                &fonts.body,
                list_rect(),
                t.sub,
            );
        }
        for (i, item) in self.recent.iter().take(MAX_ROWS).enumerate() {
            let r = row_rect(i);
            let (hot, down) = self.state(Hit::Recent(i));
            if hot {
                pen.fill(r, ROW_RADIUS, if down { t.btn2_hover } else { t.btn2 });
            }
            let icon = rect(
                r.left + 10.0,
                r.top + 10.0,
                r.left + 10.0 + ICON_D,
                r.top + 10.0 + ICON_D,
            );
            let bmp = pen.g.recent.get(i).and_then(Option::as_ref);
            pen.bitmap(bmp.or(pen.g.stock.as_ref()), icon);
            let (left, right) = (icon.right + 10.0, r.right - 8.0);
            pen.text(
                &item.name,
                &fonts.field,
                rect(left, r.top + 8.0, right, r.top + 26.0),
                t.text,
            );
            // 滑過時的底色比較深，第二行改用主要文字色才看得清楚
            pen.text(
                &location(&item.path),
                &fonts.label,
                rect(left, r.top + 27.0, right, r.top + 43.0),
                if hot { t.text } else { t.sub },
            );
        }
        if let Some(Hit::Recent(i)) = self.kfocus
            && i < self.recent.len().min(MAX_ROWS)
        {
            pen.ring(row_rect(i), ROW_RADIUS, t.accent);
        }

        match self.error {
            Some(e) => {
                let r = error_rect();
                let shown = fonts.fit(e, &fonts.hint, r.right - r.left, ERROR_LINES);
                pen.text(&shown, &fonts.hint, r, t.danger_text);
            }
            None => pen.text(
                texts::WELCOME_DROP_HINT.get(self.lang),
                &fonts.hint,
                hint_rect(),
                t.sub,
            ),
        }
    }

    /// 歡迎頁的新版本。沒有新版本時什麼都不畫。
    fn draw_download(&self, pen: &Pen, fonts: &Fonts) {
        if !matches!(self.update, UpdateState::Newer(_)) {
            return;
        }
        let Some(label) = shown_update_text(self.update, self.lang, self.installable) else {
            return;
        };
        let t = &self.theme;
        let r = download_rect();
        let (hot, down) = if self.covered {
            (false, false)
        } else {
            self.state(Hit::Download)
        };
        if hot {
            pen.fill(r, 8.0, if down { t.btn2_hover } else { t.btn2 });
        }
        pen.text(&label, &fonts.button, r, t.accent_text);
        if !self.covered && self.kfocus == Some(Hit::Download) {
            pen.ring(r, 8.0, t.accent);
        }
    }

    fn draw_panel(&self, pen: &Pen, fonts: &Fonts) {
        let t = &self.theme;
        pen.text(
            texts::SETTINGS.get(self.lang),
            &fonts.title,
            panel_title_rect(),
            t.text,
        );
        pen.text(
            texts::LANGUAGE.get(self.lang),
            &fonts.field,
            language_label_rect(),
            t.text,
        );

        // 下拉欄位，外觀和「主程式」相同
        let b = language_rect();
        let (hot, down) = self.state(Hit::Language);
        let fill = if down {
            t.btn2_hover
        } else if hot {
            t.btn2
        } else {
            t.box_bg
        };
        pen.fill(b, 6.0, fill);
        pen.stroke(b, 6.0, t.box_border, 1.0);
        if self.kfocus == Some(Hit::Language) {
            pen.ring(b, 6.0, t.accent);
        }
        pen.text(
            choice_label(self.choice, self.lang),
            &fonts.field,
            rect(b.left + 10.0, b.top, b.right - 32.0, b.bottom),
            t.text,
        );
        pen.text(
            "▾",
            &fonts.arrow,
            rect(b.right - 30.0, b.top, b.right - 6.0, b.bottom),
            t.sub,
        );

        // 開關本身由 `App` 在面板畫完之後畫
        pen.text(
            texts::AUTO_UPDATE.get(self.lang),
            &fonts.field,
            auto_update_label_rect(),
            t.text,
        );
        pen.text(
            &texts::VERSION_LABEL.fill(self.lang, &[("v", env!("CARGO_PKG_VERSION"))]),
            &fonts.field,
            version_rect(),
            t.sub,
        );
        // 條件和 `layout` 相同，兩個按鈕只畫其中一個
        let newer = matches!(self.update, UpdateState::Newer(_));
        let (hit, r, label) = if newer && self.installable {
            (
                Hit::UpdateNow,
                update_now_rect(self.lang),
                texts::UPDATE_NOW,
            )
        } else if newer {
            (
                Hit::Download,
                open_download_rect(self.lang),
                texts::OPEN_DOWNLOAD,
            )
        } else {
            (
                Hit::CheckUpdate,
                check_update_rect(self.lang),
                texts::CHECK_UPDATE,
            )
        };
        self.button(pen, fonts, hit, r, label, false);
        if let Some(result) = shown_update_text(self.update, self.lang, self.installable) {
            let color = match self.update {
                UpdateState::Failed => t.danger_text,
                _ => t.sub,
            };
            pen.text(&result, &fonts.label, update_result_rect(), color);
        }

        let failed = if self.open_failed {
            Some(texts::UPDATE_OPEN_FAILED)
        } else {
            self.save_failed.then_some(texts::SETTINGS_SAVE_FAILED)
        };
        if let Some(message) = failed {
            pen.text(
                message.get(self.lang),
                &fonts.label,
                save_failed_rect(self.lang),
                t.danger_text,
            );
        }
        self.button(
            pen,
            fonts,
            Hit::Done,
            done_rect(self.lang),
            texts::DONE,
            true,
        );
    }
}

/// 把圖示縮成 `side` DIP 見方的畫布圖。
pub fn scaled(
    wic: &IWICImagingFactory,
    rt: &ID2D1RenderTarget,
    src: &IWICBitmap,
    side: f32,
    dpi: f32,
) -> Result<ID2D1Bitmap> {
    ui::image::to_d2d(wic, rt, src, (side * dpi / 96.0).round() as u32, dpi)
}
