//! 圖示：從系統、exe、PNG 取得點陣圖，縮成畫布用的圖。

use std::path::Path;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows::core::{HSTRING, PCWSTR, Result};

/// Windows 內建的「應用程式」圖示，App 沒給圖示（或圖示解不開）時用。
pub fn stock_icon(wic: &IWICImagingFactory, id: SHSTOCKICONID) -> Option<IWICBitmap> {
    let mut info = SHSTOCKICONINFO {
        cbSize: size_of::<SHSTOCKICONINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: info 是本函式擁有的，cbSize 已設好
    unsafe { SHGetStockIconInfo(id, SHGSI_ICONLOCATION, &mut info).ok()? };
    file_icon(wic, PCWSTR(info.szPath.as_ptr()), info.iIcon)
}

/// 從 exe（或 dll、ico）挖第 `index` 個圖示，256 px（檔案裡沒有那麼大的會被放大）。
pub fn exe_icon(wic: &IWICImagingFactory, exe: &Path) -> Option<IWICBitmap> {
    let path = HSTRING::from(exe.as_os_str());
    file_icon(wic, PCWSTR(path.as_ptr()), 0)
}

pub fn file_icon(wic: &IWICImagingFactory, path: PCWSTR, index: i32) -> Option<IWICBitmap> {
    let mut large = HICON::default();
    // SAFETY: path 是以 0 結尾的字串、活到呼叫結束（呼叫的人保證）；
    // 輸出參數是本函式擁有的；HICON 用完就 DestroyIcon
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

/// 解開一張 PNG。解完的像素是複製出來的，不再用到 `bytes`。
pub fn png(wic: &IWICImagingFactory, bytes: &[u8]) -> Option<IWICBitmap> {
    // SAFETY: bytes 在這次呼叫期間都在；CacheOnLoad 會把像素讀完才回來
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
/// 背景圖解碼之後的上限（像素數）。超過時當作解不開。
const MAX_PICTURE_PIXELS: u64 = 64_000_000;

/// 解碼完成、可以畫在視窗上的背景圖。
pub struct Picture {
    /// 不透明的 32bpp PBGRA。透明的部分已經墊上指定的顏色。
    pub bmp: IWICBitmap,
    /// 整張圖片的平均相對亮度（WCAG）。
    pub luminance: f32,
}

/// 解開 PNG 或 JPEG 的背景圖。透明的部分墊上 `matte`（`0xRRGGBB`）。解不開時是 `None`。
pub fn picture(wic: &IWICImagingFactory, bytes: &[u8], matte: u32) -> Option<Picture> {
    if bytes.is_empty() {
        return None;
    }
    let decoded = png(wic, bytes)?;
    // SAFETY: 一般 COM 呼叫。緩衝區的大小是 `stride * h`，和傳給 CopyPixels 的一致
    unsafe {
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(
            &decoded,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
        .ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        conv.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PICTURE_PIXELS {
            return None;
        }
        let stride = w * 4;
        let mut pixels = vec![0u8; stride as usize * h as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut pixels)
            .ok()?;
        let luminance = flatten(&mut pixels, matte);
        let bmp = wic
            .CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, stride, &pixels)
            .ok()?;
        Some(Picture { bmp, luminance })
    }
}

/// 把預乘透明度的 BGRA 像素墊上 `matte`，傳回墊好之後的平均相對亮度。
fn flatten(pixels: &mut [u8], matte: u32) -> f32 {
    let matte = [matte & 0xff, (matte >> 8) & 0xff, (matte >> 16) & 0xff];
    let table: [f32; 256] = std::array::from_fn(|i| crate::color::linear(i as f32 / 255.0));
    let mut count = 0u64;
    let mut total = 0.0f64;
    for p in pixels.chunks_exact_mut(4) {
        let rest = 255 - u32::from(p[3]);
        for c in 0..3 {
            p[c] = (u32::from(p[c]) + (matte[c] * rest + 127) / 255).min(255) as u8;
        }
        p[3] = 255;
        let l = 0.0722 * table[p[0] as usize]
            + 0.7152 * table[p[1] as usize]
            + 0.2126 * table[p[2] as usize];
        count += 1;
        total += f64::from(l);
    }
    (total / count.max(1) as f64) as f32
}

/// 解開箭頭的圖片並保留透明度。解不開時是 `None`。整張圖片在這裡解完，損壞的檔案
/// 不會等到畫的時候才失敗。
pub fn sprite(wic: &IWICImagingFactory, bytes: &[u8]) -> Option<IWICBitmap> {
    if bytes.is_empty() {
        return None;
    }
    let decoded = png(wic, bytes)?;
    // SAFETY: 一般 COM 呼叫
    unsafe {
        let (mut w, mut h) = (0u32, 0u32);
        decoded.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > MAX_PICTURE_PIXELS {
            return None;
        }
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(
            &decoded,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
        .ok()?;
        wic.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad).ok()
    }
}

/// 把圖片高品質縮放成 `w`×`h` 像素，變成這個畫布用的圖。
pub fn scaled_to_d2d(
    wic: &IWICImagingFactory,
    rt: &ID2D1RenderTarget,
    src: &IWICBitmap,
    (w, h): (u32, u32),
    dpi: f32,
) -> Result<ID2D1Bitmap> {
    // SAFETY: 一般 COM 呼叫
    unsafe {
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(src, w, h, WICBitmapInterpolationModeHighQualityCubic)?;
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

/// 等比例縮放並置中裁切時，要從 `sw`×`sh` 的圖片取哪一塊，才能剛好填滿 `dw`×`dh`。
/// 傳回 `(x, y, 寬, 高)`，寬和高至少是 1。
pub fn cover_rect(sw: u32, sh: u32, dw: u32, dh: u32) -> (u32, u32, u32, u32) {
    let (sw, sh) = (sw.max(1), sh.max(1));
    let (a, b) = (
        u64::from(sw) * u64::from(dh.max(1)),
        u64::from(sh) * u64::from(dw.max(1)),
    );
    let fit = |n: u64, d: u32, max: u32| {
        let d = u64::from(d.max(1));
        (((n + d / 2) / d) as u32).clamp(1, max)
    };
    let (w, h) = if a > b {
        (fit(b, dh, sw), sh)
    } else if a < b {
        (sw, fit(a, dw, sh))
    } else {
        (sw, sh)
    };
    ((sw - w) / 2, (sh - h) / 2, w, h)
}

/// 把背景圖置中裁切並縮放成 `dw`×`dh` 像素（高品質縮放）的影像來源。
fn scaled(
    wic: &IWICImagingFactory,
    src: &IWICBitmap,
    dw: u32,
    dh: u32,
) -> Result<IWICBitmapScaler> {
    // SAFETY: 一般 COM 呼叫。裁切範圍一定在來源圖片之內
    unsafe {
        let (mut sw, mut sh) = (0u32, 0u32);
        src.GetSize(&mut sw, &mut sh)?;
        let (x, y, w, h) = cover_rect(sw, sh, dw, dh);
        let clip = wic.CreateBitmapClipper()?;
        clip.Initialize(
            src,
            &WICRect {
                X: x as i32,
                Y: y as i32,
                Width: w as i32,
                Height: h as i32,
            },
        )?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&clip, dw, dh, WICBitmapInterpolationModeHighQualityCubic)?;
        Ok(scaler)
    }
}

/// [`cover`] 畫出來的圖裡 `(x, y, 寬, 高)` 這一塊的像素，32bpp BGRA。範圍要在 `dw`×`dh` 之內。
pub fn cover_pixels(
    wic: &IWICImagingFactory,
    src: &IWICBitmap,
    dw: u32,
    dh: u32,
    (x, y, w, h): (u32, u32, u32, u32),
) -> Result<Vec<u8>> {
    let mut pixels = vec![0u8; w as usize * h as usize * 4];
    let area = WICRect {
        X: x as i32,
        Y: y as i32,
        Width: w as i32,
        Height: h as i32,
    };
    // SAFETY: 緩衝區的大小是 `w * 4 * h`，和傳給 CopyPixels 的範圍一致
    unsafe { scaled(wic, src, dw, dh)?.CopyPixels(&area, w * 4, &mut pixels)? };
    Ok(pixels)
}

/// 把背景圖裁切並縮放成剛好 `dw`×`dh` 像素（高品質縮放），變成這個畫布用的圖。
pub fn cover(
    wic: &IWICImagingFactory,
    rt: &ID2D1RenderTarget,
    src: &IWICBitmap,
    dw: u32,
    dh: u32,
    dpi: f32,
) -> Result<ID2D1Bitmap> {
    let scaler = scaled(wic, src, dw, dh)?;
    // SAFETY: 一般 COM 呼叫
    unsafe {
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

/// 縮成剛好 `px` 像素（高品質縮圖），變成這個畫布用的圖。
pub fn to_d2d(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 裁切範圍() {
        // 圖片比視窗寬：裁左右
        assert_eq!(cover_rect(2000, 1000, 600, 420), (285, 0, 1429, 1000));
        // 圖片比視窗高：裁上下
        assert_eq!(cover_rect(1000, 2000, 600, 420), (0, 650, 1000, 700));
        // 比例相同：不裁
        assert_eq!(cover_rect(1200, 840, 600, 420), (0, 0, 1200, 840));
        // 很小和很扁的圖片，寬和高至少是 1
        assert_eq!(cover_rect(1, 1, 600, 420), (0, 0, 1, 1));
        assert_eq!(cover_rect(5000, 1, 600, 420), (2499, 0, 1, 1));
        assert_eq!(cover_rect(1, 5000, 600, 420), (0, 2499, 1, 1));
    }

    #[test]
    fn 墊色和平均亮度() {
        // 一個全透明像素和一個白色像素
        let mut p = [0, 0, 0, 0, 255, 255, 255, 255];
        let l = flatten(&mut p, 0x000000);
        assert_eq!(p, [0, 0, 0, 255, 255, 255, 255, 255]);
        assert!((l - 0.5).abs() < 0.001, "{l}");
        let mut p = [0, 0, 0, 0];
        flatten(&mut p, 0xf5f5f7);
        assert_eq!(p, [0xf7, 0xf5, 0xf5, 255]);
    }
}
