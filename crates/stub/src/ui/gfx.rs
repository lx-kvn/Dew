//! 畫圖資源：顏色、字型、圖示（自己畫的資料夾和回收筒、安裝內容裡的 App 圖示）。

use std::cell::RefCell;

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::UI::Shell::*;
use windows::core::Result;
use windows_numerics::Vector2;

use ui::color::{
    HALO_MAX, STAGE_TEXT_DARK, STAGE_TEXT_LIGHT, halo_alpha, halo_color, rgba, stage_text,
};
use ui::geom::rect;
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
    /// 以下只用在有背景圖的畫面。圖片上的名稱
    pub name: IDWriteTextFormat,
    /// 資訊區的一般文字
    pub bar: IDWriteTextFormat,
    /// 資訊區會換行的說明
    pub bar_wrap: IDWriteTextFormat,
    /// 資訊區的安裝路徑
    pub bar_path: IDWriteTextFormat,
    /// 資訊區的標題
    pub bar_title: IDWriteTextFormat,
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
            name: format(dw, text, 14.0, n, Align::Center, false, fixed(14.0))?,
            bar: format(dw, text, 13.0, n, Align::Leading, false, fixed(13.0))?,
            bar_wrap: format(dw, text, 13.0, n, Align::Leading, true, Some((18.0, 14.0)))?,
            bar_path: format(dw, text, 11.0, n, Align::Leading, false, fixed(11.0))?,
            bar_title: format(dw, display, 14.0, sb, Align::Leading, false, fixed(14.0))?,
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

// ---------- 圖片區的文字（ADR-0023、任務單 192） ----------

/// 光暈遮罩的做法：筆畫向外擴張的距離和模糊的 sigma（DIP），以及最後乘上的倍率。
const HALO_DILATE: f32 = 0.7;
const HALO_SIGMA: f32 = 1.5;
const HALO_GAIN: f32 = 2.2;
/// 覆蓋率和對比只看距離筆畫這麼近以內的像素（DIP）。
const HALO_NEAR: f32 = 1.0;
/// 名稱要達到的對比值。
const NAME_RATIO: f32 = 4.5;
/// 箭頭和關閉按鈕要達到的對比值。
const MARK_RATIO: f32 = 3.0;

/// 決定圖片區怎麼畫需要的資料。座標是視窗的 DIP。
#[derive(Clone, Debug)]
pub struct StageSample {
    /// 名稱使用的字型
    pub font: IDWriteTextFormat,
    /// App 名稱和目的地名稱
    pub names: [StageName; 2],
    /// 內建的箭頭。自訂或不顯示箭頭時是 `None`
    pub arrow: Option<StageMark>,
    pub close: StageMark,
    /// 目的地是不是資源回收筒。是的時候 [`Gfx`] 才做回收筒的陰影
    pub trash: bool,
    /// 整張圖片是不是深色的。兩種文字顏色需要的光暈相同時用來決定
    pub dark_image: bool,
}

/// 圖片上的一個名稱。
#[derive(Clone, Debug)]
pub struct StageName {
    pub text: String,
    /// 繪製時使用的文字框
    pub rect: D2D_RECT_F,
    /// 筆畫中心
    pub center: (f32, f32),
}

/// 圖片上由線段組成的圖案，也就是箭頭和關閉按鈕。
#[derive(Clone, Debug)]
pub struct StageMark {
    pub center: (f32, f32),
    pub lines: Vec<[(f32, f32); 2]>,
    pub width: f32,
}

/// 圖片上的一個元素怎麼讓人看得清楚。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// 文字後方的光暈和它的不透明度，0 代表不需要
    Halo(f32),
    /// 名稱加上實色底色，箭頭和關閉按鈕加上外框
    Solid,
}

impl Look {
    fn from_alpha(alpha: f32) -> Self {
        if alpha > HALO_MAX {
            Self::Solid
        } else {
            Self::Halo(alpha)
        }
    }
}

/// 兩個名稱的處理方式。有任何一個超過上限時，兩個都改用實色底色。
pub fn name_looks(alphas: [f32; 2]) -> [Look; 2] {
    if alphas.iter().any(|&a| a > HALO_MAX) {
        [Look::Solid; 2]
    } else {
        alphas.map(Look::from_alpha)
    }
}

/// 裁切縮放之後、和畫布的像素 1:1 對應的背景圖。
struct Canvas {
    /// 32bpp BGRA
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

impl Canvas {
    /// 遮罩放在像素 `(x, y)` 時，筆畫周圍後方的圖片像素（RGB）。超出畫布的部分不算。
    fn behind(&self, mask: &Mask, (x, y): (i32, i32)) -> Vec<[u8; 3]> {
        mask.near
            .iter()
            .filter_map(|&i| {
                let col = x + (i % mask.width) as i32;
                let row = y + (i / mask.width) as i32;
                let inside =
                    col >= 0 && row >= 0 && (col as u32) < self.width && (row as u32) < self.height;
                inside.then(|| {
                    let at = (row as usize * self.width as usize + col as usize) * 4;
                    let p = &self.bytes[at..at + 3];
                    [p[2], p[1], p[0]]
                })
            })
            .collect()
    }
}

/// 沿著筆畫形狀的光暈遮罩，還沒有變成點陣圖。
struct Mask {
    alpha: Vec<f32>,
    width: u32,
    height: u32,
    /// 距離筆畫 [`HALO_NEAR`] 以內的像素，值是在 `alpha` 裡的位置
    near: Vec<u32>,
    /// `near` 這些像素的遮罩值的第 10 百分位數
    coverage: f32,
    /// 遮罩左上角相對於元素中心的位置（DIP）
    offset: (f32, f32),
}

impl Mask {
    /// 中心移到 `(x, y)` 時遮罩左上角的像素位置。
    fn origin(&self, (x, y): (f32, f32), k: f32) -> (i32, i32) {
        (
            ((x + self.offset.0) * k).round() as i32,
            ((y + self.offset.1) * k).round() as i32,
        )
    }

    /// `coverage` 是灰階反鋸齒畫出來的筆畫。
    fn from_strokes(
        coverage: &[f32],
        width: usize,
        height: usize,
        offset: (f32, f32),
        k: f32,
    ) -> Self {
        // 向外擴張。距離超過半徑的像素依照超出的量遞減，邊緣才不會有鋸齒
        let grow = HALO_DILATE * k;
        let reach = (grow + 1.0).floor() as isize;
        let mut alpha = vec![0.0f32; width * height];
        for y in 0..height as isize {
            for x in 0..width as isize {
                let v = coverage[y as usize * width + x as usize];
                if v <= 0.0 {
                    continue;
                }
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        let (tx, ty) = (x + dx, y + dy);
                        if tx < 0 || ty < 0 || tx >= width as isize || ty >= height as isize {
                            continue;
                        }
                        let w = (grow - (dx as f32).hypot(dy as f32) + 1.0).clamp(0.0, 1.0);
                        let at = &mut alpha[ty as usize * width + tx as usize];
                        *at = at.max(v * w);
                    }
                }
            }
        }
        gaussian(&mut alpha, width, height, HALO_SIGMA * k);
        for v in &mut alpha {
            *v = (*v * HALO_GAIN).min(1.0);
        }

        let near_px = HALO_NEAR * k;
        let r = near_px.floor() as isize;
        let mut near = vec![false; width * height];
        for y in 0..height as isize {
            for x in 0..width as isize {
                if coverage[y as usize * width + x as usize] < 0.5 {
                    continue;
                }
                for dy in -r..=r {
                    for dx in -r..=r {
                        let (tx, ty) = (x + dx, y + dy);
                        if (dx as f32).hypot(dy as f32) <= near_px + 0.01
                            && tx >= 0
                            && ty >= 0
                            && tx < width as isize
                            && ty < height as isize
                        {
                            near[ty as usize * width + tx as usize] = true;
                        }
                    }
                }
            }
        }
        let near: Vec<u32> = (0..near.len())
            .filter(|&i| near[i])
            .map(|i| i as u32)
            .collect();
        let mut values: Vec<f32> = near.iter().map(|&i| alpha[i as usize]).collect();
        values.sort_by(f32::total_cmp);
        let coverage = values.get(values.len() / 10).copied().unwrap_or(1.0);
        Self {
            alpha,
            width: width as u32,
            height: height as u32,
            near,
            coverage,
            offset,
        }
    }
}

/// 可分離的高斯模糊。遮罩很小，sigma 也很小，所以不用箱型模糊近似。超出範圍的值是 0。
fn gaussian(a: &mut [f32], width: usize, height: usize, sigma: f32) {
    let r = (sigma * 3.0).ceil() as isize;
    let mut kernel: Vec<f32> = (-r..=r)
        .map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f32 = kernel.iter().sum();
    for v in &mut kernel {
        *v /= sum;
    }
    let pass = |src: &[f32], dst: &mut [f32], len: usize, step: usize, line: usize| {
        for n in 0..src.len() / len {
            let base = n * line;
            for i in 0..len {
                dst[base + i * step] = kernel
                    .iter()
                    .zip(i as isize - r..)
                    .filter(|&(_, j)| j >= 0 && (j as usize) < len)
                    .map(|(w, j)| w * src[base + j as usize * step])
                    .sum();
            }
        }
    };
    let mut tmp = vec![0.0f32; a.len()];
    pass(a, &mut tmp, width, 1, width);
    pass(&tmp, a, height, width, 1);
}

/// 把筆畫畫在離屏的畫布上做成遮罩。`bounds` 是筆畫可能出現的範圍。畫布的左上角對齊視窗的
/// 整數像素，`draw` 收到畫布左上角的座標（DIP），把筆畫的座標減掉它再畫，筆畫落在像素上的
/// 位置就和視窗裡相同。這裡不使用轉換矩陣，因為有轉換時文字的反鋸齒結果和視窗裡不同。
fn stroke_mask(
    d2d: &ID2D1Factory,
    wic: &IWICImagingFactory,
    dpi: f32,
    center: (f32, f32),
    bounds: D2D_RECT_F,
    draw: impl FnOnce(&ID2D1RenderTarget, &ID2D1SolidColorBrush, (f32, f32)),
) -> Result<Mask> {
    let k = dpi / 96.0;
    let pad = ((HALO_DILATE + HALO_SIGMA * 3.0) * k).ceil() as i32 + 1;
    let (x, y) = (
        (bounds.left * k).floor() as i32 - pad,
        (bounds.top * k).floor() as i32 - pad,
    );
    let width = ((bounds.right * k).ceil() as i32 + pad - x).max(1) as u32;
    let height = ((bounds.bottom * k).ceil() as i32 + pad - y).max(1) as u32;
    let mut bytes = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: 一般 COM 呼叫。`bytes` 的大小是 寬 × 高 × 4，和傳給 CopyPixels 的一致
    unsafe {
        let bmp = wic.CreateBitmap(
            width,
            height,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapCacheOnLoad,
        )?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            ..Default::default()
        };
        let rt = d2d.CreateWicBitmapRenderTarget(&bmp, &props)?;
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let white = rt.CreateSolidColorBrush(&rgba(0xffffff, 1.0), None)?;
        rt.BeginDraw();
        rt.Clear(None);
        draw(&rt, &white, (x as f32 / k, y as f32 / k));
        rt.EndDraw(None, None)?;
        bmp.CopyPixels(std::ptr::null(), width * 4, &mut bytes)?;
    }
    // 白色筆畫的透明度就是覆蓋的比例
    let coverage: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|p| f32::from(p[3]) / 255.0)
        .collect();
    let offset = (x as f32 / k - center.0, y as f32 / k - center.1);
    Ok(Mask::from_strokes(
        &coverage,
        width as usize,
        height as usize,
        offset,
        k,
    ))
}

fn name_mask(
    d2d: &ID2D1Factory,
    wic: &IWICImagingFactory,
    dpi: f32,
    font: &IDWriteTextFormat,
    name: &StageName,
) -> Result<Mask> {
    let text: Vec<u16> = name.text.encode_utf16().collect();
    stroke_mask(
        d2d,
        wic,
        dpi,
        name.center,
        name.rect,
        |rt, brush, (x, y)| {
            let r = name.rect;
            let r = rect(r.left - x, r.top - y, r.right - x, r.bottom - y);
            // SAFETY: 一般 Direct2D 呼叫
            unsafe {
                rt.DrawText(
                    &text,
                    font,
                    &r,
                    brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        },
    )
}

fn mark_mask(
    d2d: &ID2D1Factory,
    wic: &IWICImagingFactory,
    dpi: f32,
    style: &ID2D1StrokeStyle,
    mark: &StageMark,
) -> Result<Mask> {
    let (cx, cy) = mark.center;
    let mut bounds = rect(cx, cy, cx, cy);
    let half = mark.width / 2.0;
    for &(x, y) in mark.lines.iter().flatten() {
        bounds.left = bounds.left.min(x - half);
        bounds.top = bounds.top.min(y - half);
        bounds.right = bounds.right.max(x + half);
        bounds.bottom = bounds.bottom.max(y + half);
    }
    stroke_mask(
        d2d,
        wic,
        dpi,
        mark.center,
        bounds,
        |rt, brush, (left, top)| {
            for [a, b] in &mark.lines {
                let p = |&(x, y): &(f32, f32)| Vector2 {
                    X: x - left,
                    Y: y - top,
                };
                // SAFETY: 一般 Direct2D 呼叫
                unsafe { rt.DrawLine(p(a), p(b), brush, mark.width, style) };
            }
        },
    )
}

/// 一個元素的光暈點陣圖。
pub struct Halo {
    pub bmp: ID2D1Bitmap,
    /// 左上角相對於元素中心的位置（DIP）
    offset: (f32, f32),
    size: (f32, f32),
}

impl Halo {
    fn new(rt: &ID2D1RenderTarget, mask: &Mask, color: D2D1_COLOR_F, dpi: f32) -> Result<Self> {
        let out: Vec<u8> = mask
            .alpha
            .iter()
            .flat_map(|v| {
                let v = v.clamp(0.0, 1.0);
                let a = (v * 255.0).round() as u8;
                // 預乘透明度。光暈的顏色只有黑和白
                let c = (v * color.r * 255.0).round() as u8;
                [c, c, c, a]
            })
            .collect();
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
        };
        // SAFETY: `out` 在這次呼叫期間都在，大小是 寬 × 高 × 4，和傳入的大小一致
        let bmp = unsafe {
            rt.CreateBitmap(
                D2D_SIZE_U {
                    width: mask.width,
                    height: mask.height,
                },
                Some(out.as_ptr() as *const _),
                mask.width * 4,
                &props,
            )?
        };
        let k = dpi / 96.0;
        Ok(Self {
            bmp,
            offset: mask.offset,
            size: (mask.width as f32 / k, mask.height as f32 / k),
        })
    }

    /// 元素中心在 `(x, y)` 時要畫的範圍。
    pub fn rect(&self, (x, y): (f32, f32)) -> D2D_RECT_F {
        let (l, t) = (x + self.offset.0, y + self.offset.1);
        rect(l, t, l + self.size.0, t + self.size.1)
    }
}

/// 圖片區的畫法。建立 [`Gfx`] 時計算一次，繪製時只讀取。
pub struct StageStyle {
    /// 整個圖片區的文字顏色
    pub text: D2D1_COLOR_F,
    pub names: [Look; 2],
    pub arrow: Look,
    pub close: Look,
    /// App 名稱、目的地名稱、箭頭、關閉按鈕的光暈
    pub name_halos: [Option<Halo>; 2],
    pub arrow_halo: Option<Halo>,
    pub close_halo: Option<Halo>,
    canvas: Option<Canvas>,
    /// App 名稱的遮罩，結果頁的名稱也使用它
    name_mask: Option<Mask>,
    k: f32,
    /// 結果頁的名稱在不同位置的處理方式，以遮罩左上角的像素位置當作鍵。
    info_names: RefCell<Vec<((i32, i32), Look)>>,
}

impl StageStyle {
    fn new(
        rt: &ID2D1RenderTarget,
        (d2d, wic, style): (&ID2D1Factory, &IWICImagingFactory, &ID2D1StrokeStyle),
        bytes: Option<Vec<u8>>,
        (width, height): (u32, u32),
        sample: &StageSample,
        dpi: f32,
    ) -> Self {
        let k = dpi / 96.0;
        let by_luminance = if sample.dark_image {
            STAGE_TEXT_LIGHT
        } else {
            STAGE_TEXT_DARK
        };
        // `stage_text` 只用平均亮度分辨深淺
        let average = if sample.dark_image { 0.0 } else { 1.0 };
        let canvas = bytes.map(|bytes| Canvas {
            bytes,
            width,
            height,
        });
        let names = sample
            .names
            .each_ref()
            .map(|n| name_mask(d2d, wic, dpi, &sample.font, n).ok());
        let arrow = sample
            .arrow
            .as_ref()
            .map(|m| mark_mask(d2d, wic, dpi, style, m).ok());
        let close = mark_mask(d2d, wic, dpi, style, &sample.close).ok();
        // 讀不到像素或做不出遮罩時全部使用實色底色和外框
        let solid = Self {
            text: by_luminance,
            names: [Look::Solid; 2],
            arrow: Look::Solid,
            close: Look::Solid,
            name_halos: [None, None],
            arrow_halo: None,
            close_halo: None,
            canvas: None,
            name_mask: None,
            k,
            info_names: RefCell::new(Vec::new()),
        };
        let (Some(c), [Some(first), Some(second)], Some(close)) = (canvas, names, close) else {
            return solid;
        };
        if matches!(arrow, Some(None)) {
            return solid;
        }
        let arrow = arrow.flatten();
        let behind = |m: &Mask, center| c.behind(m, m.origin(center, k));
        let name_pixels = [
            behind(&first, sample.names[0].center),
            behind(&second, sample.names[1].center),
        ];
        let close_pixels = behind(&close, sample.close.center);
        let arrow_pixels = arrow
            .as_ref()
            .zip(sample.arrow.as_ref())
            .map(|(m, a)| behind(m, a.center));
        let mut regions: Vec<(&[[u8; 3]], f32, f32)> = vec![
            (&name_pixels[0], NAME_RATIO, first.coverage),
            (&name_pixels[1], NAME_RATIO, second.coverage),
            (&close_pixels, MARK_RATIO, close.coverage),
        ];
        if let (Some(p), Some(m)) = (&arrow_pixels, &arrow) {
            regions.push((p, MARK_RATIO, m.coverage));
        }
        let text = stage_text(&regions, average);
        let alpha = |pixels: &[[u8; 3]], ratio, mask: &Mask| {
            halo_alpha(text, pixels.iter().copied(), ratio, mask.coverage)
        };
        let names = name_looks([
            alpha(&name_pixels[0], NAME_RATIO, &first),
            alpha(&name_pixels[1], NAME_RATIO, &second),
        ]);
        let arrow_look = match (&arrow, &arrow_pixels) {
            (Some(m), Some(p)) => Look::from_alpha(alpha(p, MARK_RATIO, m)),
            _ => Look::Halo(0.0),
        };
        let close_look = Look::from_alpha(alpha(&close_pixels, MARK_RATIO, &close));
        let color = halo_color(text);
        let make = |m: &Mask| Halo::new(rt, m, color, dpi).ok();
        Self {
            text,
            names,
            arrow: arrow_look,
            close: close_look,
            name_halos: [make(&first), make(&second)],
            arrow_halo: arrow.as_ref().and_then(make),
            close_halo: make(&close),
            canvas: Some(c),
            name_mask: Some(first),
            ..solid
        }
    }

    /// 結果頁的 App 名稱位置隨資訊區的高度改變。使用同一份名稱遮罩，在新的位置判斷。
    pub fn info_name(&self, center: (f32, f32)) -> Look {
        let (Some(c), Some(mask)) = (&self.canvas, &self.name_mask) else {
            return Look::Solid;
        };
        let key = mask.origin(center, self.k);
        if let Some(&(_, look)) = self.info_names.borrow().iter().find(|(k, _)| *k == key) {
            return look;
        }
        let look = Look::from_alpha(halo_alpha(
            self.text,
            c.behind(mask, key).into_iter(),
            NAME_RATIO,
            mask.coverage,
        ));
        self.info_names.borrow_mut().push((key, look));
        look
    }
}

pub struct Gfx {
    pub d2d: ID2D1Factory,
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
    /// 有背景圖時圖片區的畫法
    pub stage: Option<StageStyle>,
    /// App 圖示和資料夾各自的影子（照各自的形狀算）
    pub app_shadow: IconShadows,
    pub folder_shadow: IconShadows,
    /// 資源回收筒的陰影，只有解除安裝的背景圖畫面才有。空的和裝滿的回收筒共用空的那一張的
    /// 輪廓，所以換圖時陰影不改變。
    pub trash_shadow: Option<IconShadows>,
}

impl Gfx {
    pub fn new(
        d2d: &ID2D1Factory,
        wic: &IWICImagingFactory,
        rt: ID2D1RenderTarget,
        icons: &IconSources,
        icon_dip: f32,
        dpi: f32,
        // 背景圖，以及決定圖片區怎麼畫需要的資料
        background: Option<(&Picture, Option<&StageSample>)>,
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
            let trash_shadow = background
                .and_then(|(_, s)| s)
                .filter(|s| s.trash)
                .map(|_| IconShadows::new(wic, &rt, icons.trash.as_ref(), px, dpi));
            let stage = match background {
                Some((p, Some(s))) => {
                    let (w, h) = (size.width, size.height);
                    let bytes = cover_pixels(wic, &p.bmp, w, h, (0, 0, w, h)).ok();
                    let tools = (d2d, wic, &round);
                    Some(StageStyle::new(&rt, tools, bytes, (w, h), s, dpi))
                }
                _ => None,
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
                stage,
                d2d: d2d.clone(),
                app_shadow: IconShadows::new(wic, &rt, icons.app.as_ref(), px, dpi),
                folder_shadow: IconShadows::new(wic, &rt, icons.folder.as_ref(), px, dpi),
                trash_shadow,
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
    use windows::Win32::System::Com::*;

    #[test]
    fn 兩個名稱一定使用相同的處理方式() {
        assert_eq!(name_looks([0.0, 0.2]), [Look::Halo(0.0), Look::Halo(0.2)]);
        assert_eq!(name_looks([0.0, 0.51]), [Look::Solid; 2]);
        assert_eq!(name_looks([1.01, 0.0]), [Look::Solid; 2]);
        assert_eq!(name_looks([0.5, 0.5]), [Look::Halo(0.5); 2]);
    }

    const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

    fn factories() -> (ID2D1Factory, IWICImagingFactory, IDWriteFactory) {
        // SAFETY: 一般 COM 呼叫。同一個執行緒重複初始化只會回傳 S_FALSE
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            (
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap(),
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap(),
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap(),
            )
        }
    }

    /// 在整個視窗大小的畫布上畫出筆畫，回傳覆蓋超過一半的像素，座標是視窗的像素。
    fn ink(
        (d2d, wic): (&ID2D1Factory, &IWICImagingFactory),
        dpi: f32,
        draw: impl FnOnce(&ID2D1RenderTarget, &ID2D1SolidColorBrush),
    ) -> Vec<(i32, i32)> {
        let k = dpi / 96.0;
        let (w, h) = ((600.0 * k) as u32, (420.0 * k) as u32);
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        // SAFETY: 一般 COM 呼叫，緩衝區大小和畫布一致
        unsafe {
            let bmp = wic
                .CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)
                .unwrap();
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            };
            let rt = d2d.CreateWicBitmapRenderTarget(&bmp, &props).unwrap();
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let white = rt
                .CreateSolidColorBrush(&rgba(0xffffff, 1.0), None)
                .unwrap();
            rt.BeginDraw();
            rt.Clear(None);
            draw(&rt, &white);
            rt.EndDraw(None, None).unwrap();
            bmp.CopyPixels(std::ptr::null(), w * 4, &mut bytes).unwrap();
        }
        (0..w * h)
            .filter(|&i| bytes[i as usize * 4 + 3] >= 128)
            .map(|i| ((i % w) as i32, (i / w) as i32))
            .collect()
    }

    /// 像素的外框 `(左, 上, 右, 下)`。
    fn bounds(pixels: impl Iterator<Item = (i32, i32)>) -> (i32, i32, i32, i32) {
        pixels.fold((i32::MAX, i32::MAX, i32::MIN, i32::MIN), |b, (x, y)| {
            (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y))
        })
    }

    /// 視窗裡畫出來的每一個筆畫像素，在遮罩裡都是接近不透明的，而且兩者的位置相同。
    fn check_mask(mask: &Mask, ink: &[(i32, i32)], center: (f32, f32), k: f32, what: &str) {
        assert!(!ink.is_empty(), "{what}");
        let (ox, oy) = mask.origin(center, k);
        let value = |(x, y): (i32, i32)| {
            let (x, y) = (x - ox, y - oy);
            if x < 0 || y < 0 || x >= mask.width as i32 || y >= mask.height as i32 {
                return 0.0;
            }
            mask.alpha[(y as u32 * mask.width + x as u32) as usize]
        };
        for &p in ink {
            assert!(value(p) > 0.7, "{what} {p:?} {}", value(p));
        }
        // `near` 是筆畫向四周擴大 `HALO_NEAR` 的範圍，所以它的外框和視窗裡筆畫的外框
        // 在四邊都相差相同的像素數
        let near = mask
            .near
            .iter()
            .map(|&i| (ox + (i % mask.width) as i32, oy + (i / mask.width) as i32));
        let (l, t, r, b) = bounds(ink.iter().copied());
        let g = (HALO_NEAR * k + 0.01).floor() as i32;
        assert_eq!(bounds(near), (l - g, t - g, r + g, b + g), "{what}");
        // 覆蓋率在合理的範圍，邊緣淡到看不見
        assert!(
            (0.5..=1.0).contains(&mask.coverage),
            "{what} {}",
            mask.coverage
        );
        let w = mask.width as usize;
        assert!(
            mask.alpha[..w]
                .iter()
                .chain(mask.alpha.iter().step_by(w))
                .all(|&v| v < 0.02),
            "{what}"
        );
    }

    #[test]
    fn 名稱的遮罩和文字的位置相同() {
        let (d2d, wic, dw) = factories();
        let font = Fonts::new(&dw, Lang::ZhTw).unwrap().name;
        for k in SCALES {
            let dpi = 96.0 * k;
            for (text, center) in [("安裝位置", (450.0, 268.0)), ("Haze", (150.0, 211.0))] {
                let name = StageName {
                    text: text.into(),
                    rect: rect(
                        center.0 - 80.0,
                        center.1 - 9.2,
                        center.0 + 80.0,
                        center.1 + 8.6,
                    ),
                    center,
                };
                let mask = name_mask(&d2d, &wic, dpi, &font, &name).unwrap();
                let chars: Vec<u16> = text.encode_utf16().collect();
                let ink = ink((&d2d, &wic), dpi, |rt, brush| {
                    // SAFETY: 一般 Direct2D 呼叫
                    unsafe {
                        rt.DrawText(
                            &chars,
                            &font,
                            &name.rect,
                            brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                });
                check_mask(&mask, &ink, center, k, &format!("{text} {k}"));
            }
        }
    }

    #[test]
    fn 線段圖案的遮罩和線條的位置相同() {
        let (d2d, wic, _) = factories();
        // SAFETY: 一般 COM 呼叫
        let style = unsafe {
            d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    ..Default::default()
                },
                None,
            )
        }
        .unwrap();
        for k in SCALES {
            let dpi = 96.0 * k;
            let mark = StageMark {
                center: (572.0, 28.0),
                lines: vec![
                    [(567.5, 23.5), (576.5, 32.5)],
                    [(567.5, 32.5), (576.5, 23.5)],
                ],
                width: 1.5,
            };
            let mask = mark_mask(&d2d, &wic, dpi, &style, &mark).unwrap();
            let ink = ink((&d2d, &wic), dpi, |rt, brush| {
                for [a, b] in &mark.lines {
                    let p = |&(x, y): &(f32, f32)| Vector2 { X: x, Y: y };
                    // SAFETY: 一般 Direct2D 呼叫
                    unsafe { rt.DrawLine(p(a), p(b), brush, mark.width, &style) };
                }
            });
            check_mask(&mask, &ink, mark.center, k, &format!("關閉 {k}"));
        }
    }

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
