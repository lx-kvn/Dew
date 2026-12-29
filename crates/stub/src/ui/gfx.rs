//! 畫圖資源：顏色、字型、圖示（自己畫的資料夾和回收筒、安裝內容裡的 App 圖示）。

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::UI::Shell::*;
use windows::core::Result;

use ui::color::{PATH_PLATE_MAX, path_plate_alpha, rgba};
use ui::i18n::{Lang, font_locale};
use ui::image::{
    Picture, cover, cover_pixels, exe_icon, picture, png, scaled_to_d2d, sprite, stock_icon, to_d2d,
};
use ui::shadow::IconShadows;
use ui::text::{Align, Face, format, has_family};

use super::{AppIcon, Arrow, Aspect, Background};

// ---------- 字型 ----------

#[derive(Clone)]
pub struct Fonts {
    pub label: IDWriteTextFormat,
    pub sub: IDWriteTextFormat,
    pub title: IDWriteTextFormat,
    pub msg: IDWriteTextFormat,
    pub button: IDWriteTextFormat,
    pub list: IDWriteTextFormat,
    /// 有背景圖時的安裝路徑
    pub path: IDWriteTextFormat,
}

impl Fonts {
    pub fn new(dw: &IDWriteFactory, lang: Lang) -> Result<Self> {
        // Windows 11 的新系統字型；沒有就退回 Segoe UI。中文由系統自動換成微軟正黑體。
        let (text_family, display_family) = if has_family(dw, "Segoe UI Variable Text") {
            ("Segoe UI Variable Text", "Segoe UI Variable Display")
        } else {
            ("Segoe UI", "Segoe UI")
        };
        // 內文和按鈕用一般粗細：微軟正黑體沒有中粗，用中粗的話英文變粗、中文沒變，混在一起很怪
        let n = DWRITE_FONT_WEIGHT_NORMAL;
        let sb = DWRITE_FONT_WEIGHT_SEMI_BOLD;
        let locale = font_locale(lang);
        let text = Face {
            family: text_family,
            locale,
        };
        let display = Face {
            family: display_family,
            locale,
        };
        // 單行格式固定行高和基線，不讓遞補字型改變文字的上下位置
        let fixed = |size: f32| Some((size * 1.27, size * 1.0156));
        // 按鈕高 32，文字框和按鈕相同。基線在距頂端 21 的位置時，大寫字母和漢字的筆畫中心
        // 與按鈕中心的差都在 0.5 DIP 以內。英文的小寫字母集中在下半部，使用相同的基線時
        // 看起來偏下，所以英文使用 20.5。這個位置是使用者比較對照圖之後選定的。
        let button_baseline = match lang {
            Lang::En => 20.5,
            Lang::ZhTw | Lang::ZhCn | Lang::Ja => 21.0,
        };
        let button_line = Some((32.0, button_baseline));
        Ok(Self {
            label: format(dw, text, 13.0, n, Align::Center, false, fixed(13.0))?,
            sub: format(dw, text, 11.0, n, Align::Center, false, fixed(11.0))?,
            title: format(dw, display, 17.0, sb, Align::Center, false, fixed(17.0))?,
            msg: format(dw, text, 13.0, n, Align::Center, true, Some((21.0, 16.0)))?,
            button: format(dw, text, 13.0, n, Align::Center, false, button_line)?,
            list: format(dw, text, 12.0, n, Align::Leading, false, fixed(12.0))?,
            path: format(dw, text, 10.0, n, Align::Center, false, fixed(10.0))?,
        })
    }
}

// ---------- 圖示 ----------

/// 原始大小的圖示（App 圖示依來源、其他 256 px），換 DPI 時再縮成需要的大小。
pub struct IconSources {
    pub app: Option<IWICBitmap>,
    pub folder: Option<IWICBitmap>,
    pub trash: Option<IWICBitmap>,
    pub trash_full: Option<IWICBitmap>,
    pub shield: Option<IWICBitmap>,
    /// 自訂的箭頭和它畫出來的大小（DIP）
    pub arrow: Option<(IWICBitmap, (f32, f32))>,
}

/// 取得系統的 UAC 盾牌。`SHGetStockIconInfo` 直接帶 `SHGSI_ICON` 在本機回傳
/// E_OUTOFMEMORY（0x8007000E），只有 `SHGSI_ICONLOCATION` 能取得檔案和資源編號，
/// 所以改用 `stock_icon`，和「應用程式」圖示走同一條路。
fn shield_icon(wic: &IWICImagingFactory) -> Option<IWICBitmap> {
    stock_icon(wic, SIID_SHIELD)
}

/// 用 Affinity 畫好、匯出成 sRGB 的 PNG（縮成 256 px），直接編進 exe。
const FOLDER_PLAIN: &[u8] = include_bytes!("../../assets/folder_plain.png");
const TRASH_EMPTY: &[u8] = include_bytes!("../../assets/trash_empty.png");
const TRASH_FULL: &[u8] = include_bytes!("../../assets/trash_full.png");

impl IconSources {
    /// App 圖示拿不到或解不開就用 Windows 一般的程式圖示。
    pub fn load(wic: &IWICImagingFactory, app: &AppIcon, arrow: &Arrow, aspect: Aspect) -> Self {
        let arrow = match arrow {
            Arrow::Image(bytes) => sprite(wic, bytes).and_then(|b| {
                let (mut w, mut h) = (0u32, 0u32);
                // SAFETY: 一般 COM 呼叫
                unsafe { b.GetSize(&mut w, &mut h) }.ok()?;
                Some((b, arrow_size(w, h, aspect == Aspect::Portrait)))
            }),
            Arrow::Builtin | Arrow::Hidden => None,
        };
        let app = match app {
            AppIcon::Stock => None,
            AppIcon::Png(b) => png(wic, b),
            AppIcon::Exe(p) => exe_icon(wic, p),
        }
        .or_else(|| stock_icon(wic, SIID_APPLICATION));
        Self {
            app,
            folder: png(wic, FOLDER_PLAIN),
            trash: png(wic, TRASH_EMPTY),
            trash_full: png(wic, TRASH_FULL),
            shield: shield_icon(wic),
            arrow,
        }
    }
}

// ---------- 箭頭 ----------

/// 自訂箭頭畫出來的大小（DIP）。圖片的一個像素對應一個 DIP，放不進範圍時等比例縮小，
/// 不放大。左右排列的範圍是 64×64，上下排列是 64×56。
pub fn arrow_size(w: u32, h: u32, vertical: bool) -> (f32, f32) {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let max_h = if vertical { 56.0 } else { 64.0 };
    let k = (64.0 / w).min(max_h / h).min(1.0);
    (w * k, h * k)
}

/// 這次要畫哪一種箭頭。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowKind {
    Builtin,
    Image,
    Hidden,
}

/// `decoded` 是自訂的圖片解得開，`background_set` 是有設定背景圖，`background_shown` 是
/// 背景圖解得開。高對比不顯示背景圖，畫在背景圖上的箭頭也看不到，所以一律用內建的。
pub fn arrow_kind(
    arrow: &Arrow,
    decoded: bool,
    high_contrast: bool,
    background_set: bool,
    background_shown: bool,
) -> ArrowKind {
    if high_contrast {
        return ArrowKind::Builtin;
    }
    match arrow {
        Arrow::Image(_) if decoded => ArrowKind::Image,
        // 原本靠背景圖指示拖曳方向，背景圖解不開時不能什麼都沒有
        Arrow::Hidden if !background_set || background_shown => ArrowKind::Hidden,
        _ => ArrowKind::Builtin,
    }
}

// ---------- 背景圖 ----------

/// 解碼完成的背景圖。解不開的那一張是 `None`。
pub struct BackgroundSources {
    light: Option<Picture>,
    dark: Option<Picture>,
}

impl BackgroundSources {
    pub fn load(wic: &IWICImagingFactory, background: Option<&Background>) -> Self {
        let decode = |bytes: &[u8]| picture(wic, bytes, ui::color::LIGHT_BG);
        Self {
            light: background.and_then(|b| decode(&b.image)),
            dark: background.and_then(|b| b.dark.as_deref()).and_then(decode),
        }
    }

    /// 沒有任何可以畫的圖片。
    pub fn is_empty(&self) -> bool {
        self.light.is_none() && self.dark.is_none()
    }

    /// 目前要使用的圖片。深色模式而且有深色的圖片時用深色的，其他情況用一般的。
    pub fn pick(&self, system_dark: bool) -> Option<&Picture> {
        match &self.dark {
            Some(d) if system_dark => Some(d),
            _ => self.light.as_ref(),
        }
    }
}

// ---------- 一個畫布（視窗或截圖）用的資源 ----------

/// 決定安裝路徑底色的不透明度需要的資料。
pub struct PathSample {
    /// 路徑底色在視窗中可能出現的位置（DIP）
    pub areas: Vec<D2D_RECT_F>,
    pub text: D2D1_COLOR_F,
    pub plate: D2D1_COLOR_F,
}

impl PathSample {
    /// 取裁切縮放之後、底色後方的像素計算。取不到像素時用上限。
    fn alpha(
        &self,
        wic: &IWICImagingFactory,
        src: &IWICBitmap,
        (dw, dh): (u32, u32),
        dpi: f32,
    ) -> f32 {
        let k = dpi / 96.0;
        let mut pixels = Vec::new();
        for r in &self.areas {
            let x = ((r.left * k).floor().max(0.0) as u32).min(dw);
            let y = ((r.top * k).floor().max(0.0) as u32).min(dh);
            let w = ((r.right * k).ceil().max(0.0) as u32).min(dw) - x;
            let h = ((r.bottom * k).ceil().max(0.0) as u32).min(dh) - y;
            if w == 0 || h == 0 {
                continue;
            }
            match cover_pixels(wic, src, dw, dh, (x, y, w, h)) {
                Ok(p) => pixels.extend(p),
                Err(_) => return PATH_PLATE_MAX,
            }
        }
        let rgb = pixels.chunks_exact(4).map(|p| [p[2], p[1], p[0]]);
        path_plate_alpha(self.text, self.plate, rgb)
    }
}

pub struct Gfx {
    pub rt: ID2D1RenderTarget,
    pub brush: ID2D1SolidColorBrush,
    pub round: ID2D1StrokeStyle,
    pub layer: ID2D1Layer,
    pub app: Option<ID2D1Bitmap>,
    pub folder: Option<ID2D1Bitmap>,
    pub trash: Option<ID2D1Bitmap>,
    pub trash_full: Option<ID2D1Bitmap>,
    pub shield: Option<ID2D1Bitmap>,
    /// 裁切縮放成剛好填滿畫布實體像素的背景圖
    pub background: Option<ID2D1Bitmap>,
    /// 自訂的箭頭（已經縮放成實體像素）和它的大小（DIP）
    pub arrow: Option<(ID2D1Bitmap, (f32, f32))>,
    /// 安裝路徑底色的不透明度，建立背景圖時算一次
    pub path_alpha: f32,
    /// App 圖示和資料夾各自的影子（照各自的形狀算）
    pub app_shadow: IconShadows,
    pub folder_shadow: IconShadows,
}

impl Gfx {
    pub fn new(
        d2d: &ID2D1Factory,
        wic: &IWICImagingFactory,
        rt: ID2D1RenderTarget,
        icons: &IconSources,
        icon_dip: f32,
        dpi: f32,
        // 背景圖，以及決定安裝路徑底色不透明度需要的資料
        background: Option<(&Picture, Option<&PathSample>)>,
    ) -> Result<Self> {
        // SAFETY: 一般 COM 呼叫
        unsafe {
            rt.SetDpi(dpi, dpi);
            // Windows 11 自己的介面（WinUI）用灰階反鋸齒；換頁淡入淡出時也不會變來變去
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = rt.CreateSolidColorBrush(&rgba(0, 1.0), None)?;
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            let layer = rt.CreateLayer(None)?;
            let px = (icon_dip * dpi / 96.0).round() as u32;
            let mk =
                |s: &Option<IWICBitmap>| s.as_ref().and_then(|s| to_d2d(wic, &rt, s, px, dpi).ok());
            let size = rt.GetPixelSize();
            let path_alpha = match background {
                Some((p, Some(s))) => s.alpha(wic, &p.bmp, (size.width, size.height), dpi),
                _ => PATH_PLATE_MAX,
            };
            let background = background
                .and_then(|(p, _)| cover(wic, &rt, &p.bmp, size.width, size.height, dpi).ok());
            let arrow = icons.arrow.as_ref().and_then(|(src, (w, h))| {
                let k = dpi / 96.0;
                let px = (
                    ((w * k).round() as u32).max(1),
                    ((h * k).round() as u32).max(1),
                );
                let bmp = scaled_to_d2d(wic, &rt, src, px, dpi).ok()?;
                Some((bmp, (px.0 as f32 / k, px.1 as f32 / k)))
            });
            Ok(Self {
                arrow,
                background,
                path_alpha,
                app_shadow: IconShadows::new(wic, &rt, icons.app.as_ref(), px, dpi),
                folder_shadow: IconShadows::new(wic, &rt, icons.folder.as_ref(), px, dpi),
                app: mk(&icons.app),
                folder: mk(&icons.folder),
                trash: mk(&icons.trash),
                trash_full: mk(&icons.trash_full),
                shield: icons.shield.as_ref().and_then(|s| {
                    to_d2d(wic, &rt, s, (16.0 * dpi / 96.0).round() as u32, dpi).ok()
                }),
                brush,
                round,
                layer,
                rt,
            })
        }
    }

    pub fn color(&self, c: D2D1_COLOR_F, alpha: f32) -> &ID2D1SolidColorBrush {
        // SAFETY: 一般 COM 呼叫
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F {
                a: c.a * alpha,
                ..c
            });
        }
        &self.brush
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 箭頭的選擇() {
        let image = Arrow::Image(Vec::new());
        // (設定, 圖片解得開, 高對比, 有設定背景, 背景解得開, 結果)
        for (arrow, decoded, contrast, set, shown, expected) in [
            (
                &Arrow::Builtin,
                false,
                false,
                true,
                true,
                ArrowKind::Builtin,
            ),
            (&image, true, false, true, true, ArrowKind::Image),
            (&image, true, false, false, false, ArrowKind::Image),
            (&image, true, false, true, false, ArrowKind::Image),
            (&image, false, false, true, true, ArrowKind::Builtin),
            (&Arrow::Hidden, false, false, true, true, ArrowKind::Hidden),
            (
                &Arrow::Hidden,
                false,
                false,
                false,
                false,
                ArrowKind::Hidden,
            ),
            (
                &Arrow::Hidden,
                false,
                false,
                true,
                false,
                ArrowKind::Builtin,
            ),
            (&Arrow::Builtin, false, true, true, true, ArrowKind::Builtin),
            (&image, true, true, true, true, ArrowKind::Builtin),
            (&Arrow::Hidden, false, true, true, true, ArrowKind::Builtin),
            (
                &Arrow::Hidden,
                false,
                true,
                false,
                false,
                ArrowKind::Builtin,
            ),
        ] {
            assert_eq!(
                arrow_kind(arrow, decoded, contrast, set, shown),
                expected,
                "{arrow:?} {decoded} {contrast} {set} {shown}"
            );
        }
    }

    #[test]
    fn 箭頭圖片只縮小不放大() {
        for vertical in [false, true] {
            assert_eq!(arrow_size(1, 1, vertical), (1.0, 1.0));
            assert_eq!(arrow_size(30, 20, vertical), (30.0, 20.0));
            // 寬圖
            assert_eq!(arrow_size(640, 100, vertical), (64.0, 10.0));
        }
        // 高圖
        assert_eq!(arrow_size(100, 640, false), (10.0, 64.0));
        assert_eq!(arrow_size(100, 560, true), (10.0, 56.0));
        assert_eq!(arrow_size(64, 64, false), (64.0, 64.0));
        assert_eq!(arrow_size(64, 64, true), (56.0, 56.0));
    }
}
