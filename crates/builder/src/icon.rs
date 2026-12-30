//! 圖示和 PNG（任務單 018、035）：從 exe 挖程式圖示、PNG 解碼和編碼。都用 WIC，只在打包端，
//! 空殼本體沒有。

use std::path::Path;

use windows::Win32::Foundation::S_OK;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppPBGRA, GUID_WICPixelFormat32bppRGBA, IWICBitmapSource,
    IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapInterpolationModeHighQualityCubic, WICBitmapPaletteTypeMedianCut,
    WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::{SHCreateMemStream, SHDefExtractIconW};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows::core::{HSTRING, Interface};

/// 一張圖：RGBA、沒有預乘透明度，一列接一列。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rgba {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

pub(crate) fn wic() -> windows::core::Result<IWICImagingFactory> {
    // SAFETY: 初始化呼叫端這條執行緒的 COM；已經初始化過會回 S_FALSE，模式不同會回
    // RPC_E_CHANGED_MODE，兩種都不影響後面用 WIC，所以不看回傳值；真的不能用的話後面的
    // CoCreateInstance 會失敗並回報。
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    // SAFETY: 標準的 WIC 工廠建立方式，回傳的介面由 windows crate 管理參考計數。
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// 從 exe 挖第一個圖示（256 px，exe 裡沒有那麼大的會被放大），用 WIC 轉成 PNG。
/// 挖不到回傳 `Ok(None)`；挖到了但轉不成 PNG 是錯誤。
pub(crate) fn from_exe(exe: &Path) -> windows::core::Result<Option<Vec<u8>>> {
    let wic = wic()?;
    let path = HSTRING::from(exe.as_os_str());
    let mut large = HICON::default();
    // SAFETY: path 是以 0 結尾的字串、活到函式結束；large 是本函式的輸出變數，用完就 DestroyIcon。
    let bitmap = unsafe {
        let hr = SHDefExtractIconW(&path, 0, 0, Some(&mut large), None, 256);
        if hr != S_OK || large.is_invalid() {
            return Ok(None);
        }
        let bmp = wic.CreateBitmapFromHICON(large);
        let _ = DestroyIcon(large);
        bmp?
    };
    encode(&wic, &bitmap.cast()?).map(Some)
}

/// 解碼 PNG（其實 WIC 認得的圖都可以）成 RGBA。
pub(crate) fn decode_png(bytes: &[u8]) -> windows::core::Result<Rgba> {
    let wic = wic()?;
    // SAFETY: 全部是 WIC／COM 介面呼叫；SHCreateMemStream 會複製 bytes；
    // px 的長度就是傳給 CopyPixels 的長度（寬 × 高 × 4，乘法先檢查過不會溢位）。
    unsafe {
        let stream =
            SHCreateMemStream(Some(bytes)).ok_or_else(windows::core::Error::from_thread)?;
        let dec =
            wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?;
        let frame = dec.GetFrame(0)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
        let (mut w, mut h) = (0u32, 0u32);
        conv.GetSize(&mut w, &mut h)?;
        let stride = w.checked_mul(4).ok_or_else(windows::core::Error::empty)?;
        let len = usize::try_from(u64::from(stride) * u64::from(h))
            .map_err(|_| windows::core::Error::empty())?;
        if w == 0 || h == 0 {
            return Err(windows::core::Error::empty());
        }
        let mut px = vec![0u8; len];
        conv.CopyPixels(std::ptr::null(), stride, &mut px)?;
        Ok(Rgba { w, h, px })
    }
}

/// 把 RGBA 編碼成 PNG。
pub(crate) fn encode_png(img: &Rgba) -> windows::core::Result<Vec<u8>> {
    let wic = wic()?;
    // WIC 的 PNG 編碼器吃 BGRA，先換順序。
    let mut bgra = img.px.clone();
    for p in bgra.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    // SAFETY: bgra 活到函式結束，寬 × 4 × 高 就是它的長度。
    let bmp = unsafe {
        wic.CreateBitmapFromMemory(
            img.w,
            img.h,
            &GUID_WICPixelFormat32bppBGRA,
            img.w * 4,
            &bgra,
        )?
    };
    encode(&wic, &bmp.cast()?)
}

/// 把 PNG 縮成 size × size 再編回 PNG（給圖示的各種尺寸用）。
pub(crate) fn scale_png(png: &[u8], size: u32) -> windows::core::Result<Vec<u8>> {
    let wic = wic()?;
    // SAFETY: 全部是 WIC／COM 介面呼叫；SHCreateMemStream 會複製 png；參數都是本函式的變數。
    unsafe {
        let stream = SHCreateMemStream(Some(png)).ok_or_else(windows::core::Error::from_thread)?;
        let dec =
            wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?;
        let frame = dec.GetFrame(0)?;
        // 預乘透明度再縮，邊緣才不會有黑邊。
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(
            &conv,
            size,
            size,
            WICBitmapInterpolationModeHighQualityCubic,
        )?;
        let back = wic.CreateFormatConverter()?;
        back.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
        encode(&wic, &back.cast()?)
    }
}

pub(crate) fn encode(
    wic: &IWICImagingFactory,
    bitmap: &IWICBitmapSource,
) -> windows::core::Result<Vec<u8>> {
    // SAFETY: 全部是 WIC／COM 介面呼叫，參數都是本函式擁有、活到呼叫結束的變數；
    // 讀回 stream 時 buf 的長度就是傳給 Read 的長度。
    unsafe {
        let stream = SHCreateMemStream(None).ok_or_else(windows::core::Error::from_thread)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        frame.Initialize(None)?;
        let (mut w, mut h) = (0, 0);
        bitmap.GetSize(&mut w, &mut h)?;
        frame.SetSize(w, h)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(bitmap, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;

        let mut len = 0u64;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut len))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut buf = vec![0u8; len as usize];
        let mut got = 0u32;
        stream
            .Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut got))
            .ok()?;
        buf.truncate(got as usize);
        Ok(buf)
    }
}
