//! 畫圖資源：顏色、字型、圖示（自己畫的資料夾和回收筒、安裝內容裡的 App 圖示）。

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::UI::Shell::*;
use windows::core::Result;

use ui::color::rgba;
use ui::i18n::Lang;
use ui::image::{exe_icon, png, stock_icon, to_d2d};
use ui::shadow::IconShadows;
use ui::text::{Align, Face, format, has_family};

use super::AppIcon;

// ---------- 字型 ----------

#[derive(Clone)]
pub struct Fonts {
    pub label: IDWriteTextFormat,
    pub sub: IDWriteTextFormat,
    pub title: IDWriteTextFormat,
    pub msg: IDWriteTextFormat,
    pub button: IDWriteTextFormat,
    pub list: IDWriteTextFormat,
}

impl Fonts {
    pub fn new(dw: &IDWriteFactory) -> Result<Self> {
        // Windows 11 的新系統字型；沒有就退回 Segoe UI。中文由系統自動換成微軟正黑體。
        let (text, display) = if has_family(dw, "Segoe UI Variable Text") {
            ("Segoe UI Variable Text", "Segoe UI Variable Display")
        } else {
            ("Segoe UI", "Segoe UI")
        };
        // 內文和按鈕用一般粗細：微軟正黑體沒有中粗，用中粗的話英文變粗、中文沒變，混在一起很怪
        let n = DWRITE_FONT_WEIGHT_NORMAL;
        let sb = DWRITE_FONT_WEIGHT_SEMI_BOLD;
        let locale = Lang::ZhTw.locale();
        let face = |family| Face { family, locale };
        Ok(Self {
            label: format(dw, face(text), 13.0, n, Align::Center, false, None)?,
            sub: format(dw, face(text), 11.0, n, Align::Center, false, None)?,
            title: format(dw, face(display), 17.0, sb, Align::Center, false, None)?,
            msg: format(
                dw,
                face(text),
                13.0,
                n,
                Align::Center,
                true,
                Some((21.0, 16.0)),
            )?,
            button: format(dw, face(text), 13.0, n, Align::Center, false, None)?,
            list: format(dw, face(text), 12.0, n, Align::Leading, false, None)?,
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
    pub fn load(wic: &IWICImagingFactory, app: &AppIcon) -> Self {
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
        }
    }
}

// ---------- 一個畫布（視窗或截圖）用的資源 ----------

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
            Ok(Self {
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
