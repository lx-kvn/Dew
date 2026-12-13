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
