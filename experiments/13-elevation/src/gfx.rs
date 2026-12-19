//! 畫圖資源：顏色、字型、圖示（自己畫的資料夾和回收筒、exe 裡的 App 圖示）。

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows::core::{HSTRING, PCWSTR, Result};

// ---------- 顏色 ----------

pub fn rgba(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}

/// 淺色照舊專案（Apple 的系統色），深色用 Apple 深色模式的對應值。
#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub sub: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_hover: D2D1_COLOR_F,
    pub track: D2D1_COLOR_F,
    pub green: D2D1_COLOR_F,
    pub red: D2D1_COLOR_F,
    pub orange: D2D1_COLOR_F,
    pub hover: D2D1_COLOR_F,
    pub btn2: D2D1_COLOR_F,
    pub btn2_hover: D2D1_COLOR_F,
    pub box_bg: D2D1_COLOR_F,
    pub box_border: D2D1_COLOR_F,
    pub arrow: D2D1_COLOR_F,
    pub close: D2D1_COLOR_F,
}

pub const LIGHT: Theme = Theme {
    bg: c(0xf5f5f7, 1.0),
    text: c(0x1d1d1f, 1.0),
    sub: c(0x86868b, 1.0),
    accent: c(0x0071e3, 1.0),
    accent_hover: c(0x0077ed, 1.0),
    track: c(0xe5e5ea, 1.0),
    green: c(0x34c759, 1.0),
    red: c(0xff3b30, 1.0),
    orange: c(0xff9500, 1.0),
    hover: c(0x000000, 0.06),
    btn2: c(0xe5e5ea, 1.0),
    btn2_hover: c(0xd8d8dd, 1.0),
    box_bg: c(0xffffff, 1.0),
    box_border: c(0xe5e5ea, 1.0),
    arrow: c(0xa1a1a6, 1.0),
    close: c(0x8e8e93, 1.0),
};

pub const DARK: Theme = Theme {
    bg: c(0x1f1f1f, 1.0),
    text: c(0xf5f5f7, 1.0),
    sub: c(0x98989d, 1.0),
    accent: c(0x0a84ff, 1.0),
    accent_hover: c(0x409cff, 1.0),
    track: c(0x3a3a3c, 1.0),
    green: c(0x30d158, 1.0),
    red: c(0xff453a, 1.0),
    orange: c(0xff9f0a, 1.0),
    hover: c(0xffffff, 0.08),
    btn2: c(0x3a3a3c, 1.0),
    btn2_hover: c(0x48484a, 1.0),
    box_bg: c(0x2c2c2e, 1.0),
    box_border: c(0x3a3a3c, 1.0),
    arrow: c(0x6e6e73, 1.0),
    close: c(0x98989d, 1.0),
};

const fn c(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a,
    }
}

pub fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

// ---------- 字型 ----------

pub struct Fonts {
    pub label: IDWriteTextFormat,
    pub sub: IDWriteTextFormat,
    pub title: IDWriteTextFormat,
    pub msg: IDWriteTextFormat,
    pub button: IDWriteTextFormat,
    pub list: IDWriteTextFormat,
    pub toast: IDWriteTextFormat,
    /// 實際用到的字型（給 README 記錄）。
    pub family: String,
}

fn has_family(dw: &IDWriteFactory, name: &str) -> bool {
    // SAFETY: 一般 COM 呼叫，輸出參數是本函式擁有的
    unsafe {
        let mut coll = None;
        if dw.GetSystemFontCollection(&mut coll, false).is_err() {
            return false;
        }
        let Some(coll) = coll else { return false };
        let (mut idx, mut exists) = (0u32, windows::core::BOOL(0));
        coll.FindFamilyName(&HSTRING::from(name), &mut idx, &mut exists)
            .is_ok()
            && exists.as_bool()
    }
}

#[derive(Clone, Copy)]
enum Align {
    Center,
    Leading,
}

fn format(
    dw: &IDWriteFactory,
    family: &str,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: Align,
    wrap: bool,
    line: Option<(f32, f32)>,
) -> Result<IDWriteTextFormat> {
    // SAFETY: 一般 COM 呼叫
    unsafe {
        let f = dw.CreateTextFormat(
            &HSTRING::from(family),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            windows::core::w!("zh-tw"),
        )?;
        f.SetTextAlignment(match align {
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Leading => DWRITE_TEXT_ALIGNMENT_LEADING,
        })?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        if !wrap {
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let sign = dw.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&trim, &sign)?;
        }
        if let Some((spacing, baseline)) = line {
            f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, spacing, baseline)?;
        }
        Ok(f)
    }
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
        Ok(Self {
            label: format(dw, text, 13.0, n, Align::Center, false, None)?,
            sub: format(dw, text, 11.0, n, Align::Center, false, None)?,
            title: format(dw, display, 17.0, sb, Align::Center, false, None)?,
            msg: format(dw, text, 13.0, n, Align::Center, true, Some((21.0, 16.0)))?,
            button: format(dw, text, 13.0, n, Align::Center, false, None)?,
            list: format(dw, text, 12.0, n, Align::Leading, false, None)?,
            toast: format(dw, text, 12.0, n, Align::Center, false, None)?,
            family: text.to_string(),
        })
    }
}

/// 量一段字排好後的寬高。
pub fn measure(dw: &IDWriteFactory, s: &str, f: &IDWriteTextFormat, max_w: f32) -> (f32, f32) {
    // SAFETY: 一般 COM 呼叫，輸出參數是本函式擁有的
    unsafe {
        let Ok(layout) = dw.CreateTextLayout(&wide(s), f, max_w, 10_000.0) else {
            return (0.0, 0.0);
        };
        let mut m = DWRITE_TEXT_METRICS::default();
        if layout.GetMetrics(&mut m).is_err() {
            return (0.0, 0.0);
        }
        (m.widthIncludingTrailingWhitespace, m.height)
    }
}

// ---------- 圖示 ----------

/// 原始大小的圖示（App 256 px、其他 512 px），換 DPI 時再縮成需要的大小。
pub struct IconSources {
    pub app: Option<IWICBitmap>,
    pub folder: Option<IWICBitmap>,
    pub trash: Option<IWICBitmap>,
    pub trash_full: Option<IWICBitmap>,
    /// UAC 盾牌（小圖示），畫在需要提升權限的選項旁邊。
    pub shield: Option<IWICBitmap>,
}

fn icon_from_file(wic: &IWICImagingFactory, path: PCWSTR, index: i32) -> Option<IWICBitmap> {
    let mut large = HICON::default();
    // SAFETY: path 指向以 0 結尾的字串，輸出參數是本函式擁有的；HICON 用完就 DestroyIcon
    unsafe {
        let hr = SHDefExtractIconW(path, index, 0, Some(&mut large), None, 256);
        if hr != S_OK || large.is_invalid() {
            return None;
        }
        let bmp = wic.CreateBitmapFromHICON(large).ok();
        let _ = DestroyIcon(large);
        bmp
    }
}

fn stock_icon(wic: &IWICImagingFactory, id: SHSTOCKICONID) -> Option<IWICBitmap> {
    let mut info = SHSTOCKICONINFO {
        cbSize: size_of::<SHSTOCKICONINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: info 是本函式擁有的，cbSize 已設好
    unsafe { SHGetStockIconInfo(id, SHGSI_ICONLOCATION, &mut info).ok()? };
    icon_from_file(wic, PCWSTR(info.szPath.as_ptr()), info.iIcon)
}

/// 取得系統的 UAC 盾牌（小圖示），轉成 WIC 點陣圖的方式和 `stock_icon` 相同。
fn shield_icon(wic: &IWICImagingFactory) -> Option<IWICBitmap> {
    let mut info = SHSTOCKICONINFO {
        cbSize: size_of::<SHSTOCKICONINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: info 是本函式擁有的，cbSize 已設好；HICON 用完就 DestroyIcon
    unsafe {
        SHGetStockIconInfo(SIID_SHIELD, SHGSI_ICON | SHGSI_SMALLICON, &mut info).ok()?;
        if info.hIcon.is_invalid() {
            return None;
        }
        let bmp = wic.CreateBitmapFromHICON(info.hIcon).ok();
        let _ = DestroyIcon(info.hIcon);
        bmp
    }
}

/// 用 Affinity 畫好、匯出成 sRGB 的 PNG，直接編進 exe。
const FOLDER_PLAIN: &[u8] = include_bytes!("../assets/folder_plain.png");
const TRASH_EMPTY: &[u8] = include_bytes!("../assets/trash_empty.png");
const TRASH_FULL: &[u8] = include_bytes!("../assets/trash_full.png");

fn png(wic: &IWICImagingFactory, bytes: &'static [u8]) -> Option<IWICBitmap> {
    // SAFETY: bytes 是編進 exe 的靜態資料，整個程式執行期間都在
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let dec = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        wic.CreateBitmapFromSource(&frame, WICBitmapCacheOnLoad)
            .ok()
    }
}

impl IconSources {
    pub fn load(wic: &IWICImagingFactory, app_icon: Option<&str>) -> Self {
        let app = app_icon
            .and_then(|p| icon_from_file(wic, PCWSTR(HSTRING::from(p).as_ptr()), 0))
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

/// 縮成剛好 `px` 像素（高品質縮圖），變成這個畫布用的圖。
fn to_d2d(
    wic: &IWICImagingFactory,
    rt: &ID2D1RenderTarget,
    src: &IWICBitmap,
    px: u32,
    dpi: f32,
) -> Result<ID2D1Bitmap> {
    // SAFETY: 一般 COM 呼叫
    unsafe {
        // 先轉成「預乘透明度」再縮，邊緣才不會有白邊
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(
            src,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&conv, px, px, WICBitmapInterpolationModeHighQualityCubic)?;
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
        };
        rt.CreateBitmapFromWicBitmap(&scaler, Some(&props))
    }
}

/// 兩層影子的模糊程度（DIP）。
const SHADOW_NEAR_BLUR: f32 = 2.5;
const SHADOW_FAR_BLUR: f32 = 9.0;

/// 拖曳時墊在圖示底下的影子：照圖示的形狀（透明度）模糊，畫成黑色。
/// 畫布沒有模糊特效（用的是最基本的那種），所以開視窗時在 CPU 上先模糊好一次。
pub struct Shadow {
    pub bmp: ID2D1Bitmap,
    /// 影子圖比圖示多出來的邊（DIP）
    pub pad: f32,
}

/// 三次方框模糊，接近高斯模糊（`sigma` 是像素）。
fn blur(a: &mut [f32], w: usize, h: usize, sigma: f32) {
    let r = ((((12.0 * sigma * sigma / 3.0) + 1.0).sqrt() - 1.0) / 2.0)
        .round()
        .max(1.0) as usize;
    let mut tmp = vec![0.0f32; a.len()];
    let pass =
        |src: &[f32], dst: &mut [f32], len: usize, count: usize, stride: usize, step: usize| {
            let k = 1.0 / (2 * r + 1) as f32;
            for line in 0..count {
                let base = line * stride;
                let at = |i: isize| -> f32 {
                    if i < 0 || i as usize >= len {
                        0.0
                    } else {
                        src[base + i as usize * step]
                    }
                };
                let mut sum: f32 = (-(r as isize)..=r as isize).map(at).sum();
                for i in 0..len {
                    dst[base + i * step] = sum * k;
                    sum += at(i as isize + r as isize + 1) - at(i as isize - r as isize);
                }
            }
        };
    for _ in 0..3 {
        pass(a, &mut tmp, w, h, w, 1);
        pass(&tmp, a, h, w, 1, w);
    }
}

fn shadow(
    wic: &IWICImagingFactory,
    rt: &ID2D1RenderTarget,
    src: &IWICBitmap,
    px: u32,
    dpi: f32,
    sigma_dip: f32,
) -> Result<Shadow> {
    let k = dpi / 96.0;
    let sigma = sigma_dip * k;
    let pad = (sigma * 3.0).ceil() as u32;
    let (n, size) = (px as usize, (px + pad * 2) as usize);
    let mut rgba = vec![0u8; n * n * 4];
    // SAFETY: 一般 COM 呼叫，緩衝區大小剛好是 px × px × 4
    unsafe {
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(
            src,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&conv, px, px, WICBitmapInterpolationModeHighQualityCubic)?;
        scaler.CopyPixels(std::ptr::null(), px * 4, &mut rgba)?;
    }
    let mut a = vec![0.0f32; size * size];
    let p = pad as usize;
    for y in 0..n {
        for x in 0..n {
            a[(y + p) * size + x + p] = rgba[(y * n + x) * 4 + 3] as f32 / 255.0;
        }
    }
    blur(&mut a, size, size, sigma);
    // 黑色、預乘透明度：B、G、R 都是 0，只有透明度
    let out: Vec<u8> = a
        .iter()
        .flat_map(|v| [0, 0, 0, (v.clamp(0.0, 1.0) * 255.0).round() as u8])
        .collect();
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
    };
    // SAFETY: out 在這次呼叫期間都在，大小是 size × size × 4
    let bmp = unsafe {
        rt.CreateBitmap(
            D2D_SIZE_U {
                width: size as u32,
                height: size as u32,
            },
            Some(out.as_ptr() as *const _),
            size as u32 * 4,
            &props,
        )?
    };
    Ok(Shadow {
        bmp,
        pad: pad as f32 / k,
    })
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
    /// 16 DIP 見方的 UAC 盾牌
    pub shield: Option<ID2D1Bitmap>,
    /// 拖曳影子分兩層：貼近的一層小而深、遠的一層大而淡（像真的東西被拿起來）
    pub shadow_near: Option<Shadow>,
    pub shadow_far: Option<Shadow>,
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
            let sh = |sigma: f32| {
                icons
                    .app
                    .as_ref()
                    .and_then(|s| shadow(wic, &rt, s, px, dpi, sigma).ok())
            };
            Ok(Self {
                shadow_near: sh(SHADOW_NEAR_BLUR),
                shadow_far: sh(SHADOW_FAR_BLUR),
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
