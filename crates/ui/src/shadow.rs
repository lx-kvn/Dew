//! 圖示底下的影子。

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::core::Result;

/// 兩層影子的模糊程度（DIP）。
const SHADOW_NEAR_BLUR: f32 = 2.5;
const SHADOW_FAR_BLUR: f32 = 9.0;

/// 墊在圖示底下的影子：照圖示的形狀（透明度）模糊，畫成黑色。
/// 畫布沒有模糊特效（用的是最基本的那種），所以開視窗時在 CPU 上先模糊好一次。
pub struct Shadow {
    pub bmp: ID2D1Bitmap,
    /// 影子圖比圖示多出來的邊（DIP）
    pub pad: f32,
}

/// 三次方框模糊，接近高斯模糊（`sigma` 是像素）。
pub fn blur(a: &mut [f32], w: usize, h: usize, sigma: f32) {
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

pub fn shadow(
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

/// 一個圖示的影子分兩層：貼近的一層小而深、遠的一層大而淡（像真的東西放在桌上或被拿起來）
pub struct IconShadows {
    pub near: Option<Shadow>,
    pub far: Option<Shadow>,
}

impl IconShadows {
    pub fn new(
        wic: &IWICImagingFactory,
        rt: &ID2D1RenderTarget,
        src: Option<&IWICBitmap>,
        px: u32,
        dpi: f32,
    ) -> Self {
        let sh = |sigma: f32| src.and_then(|s| shadow(wic, rt, s, px, dpi, sigma).ok());
        Self {
            near: sh(SHADOW_NEAR_BLUR),
            far: sh(SHADOW_FAR_BLUR),
        }
    }
}
