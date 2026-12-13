//! 從 exe 挖程式圖示並轉成 PNG（任務單 018）。轉 PNG 的程式只在打包端，空殼本體沒有。

use std::path::Path;

use windows::Win32::Foundation::S_OK;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::{SHCreateMemStream, SHDefExtractIconW};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows::core::HSTRING;

/// 從 exe 挖第一個圖示（256 px，exe 裡沒有那麼大的會被放大），用 WIC 轉成 PNG。
/// 挖不到回傳 `Ok(None)`；挖到了但轉不成 PNG 是錯誤。
pub(crate) fn from_exe(exe: &Path) -> windows::core::Result<Option<Vec<u8>>> {
    // SAFETY: 初始化呼叫端這條執行緒的 COM；已經初始化過會回 S_FALSE，模式不同會回
    // RPC_E_CHANGED_MODE，兩種都不影響後面用 WIC，所以不看回傳值；真的不能用的話後面的
    // CoCreateInstance 會失敗並回報。
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    // SAFETY: 標準的 WIC 工廠建立方式，回傳的介面由 windows crate 管理參考計數。
    let wic: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };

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
        frame.WriteSource(&bitmap, std::ptr::null())?;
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
        Ok(Some(buf))
    }
}
