//! 把文字放進 Windows 的剪貼簿（任務單 213）。

use std::time::Duration;

use windows::Win32::Foundation::GlobalFree;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::core::{Error, Result};

/// `CF_UNICODETEXT` 的數值。`windows` crate 把這個常數放在 `Win32_System_Ole` 功能底下，
/// 只需要一個數值，所以直接寫出，不增加整個功能。
const CF_UNICODETEXT: u32 = 13;

/// 把 `text` 以 Unicode 文字放進剪貼簿。失敗時傳回錯誤，不顯示任何畫面。
pub fn set_text(hwnd: HWND, text: &str) -> Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: 以下的 Windows 呼叫都在這個執行緒內配對，失敗的路徑各自釋放記憶體。
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * size_of::<u16>())?;
        let ptr = GlobalLock(mem);
        if ptr.is_null() {
            let error = Error::from_thread();
            let _ = GlobalFree(Some(mem));
            return Err(error);
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr.cast::<u16>(), wide.len());
        // Windows 的 GlobalUnlock 在解鎖到計數 0 時傳回 FALSE，這是正常結果。
        let _ = GlobalUnlock(mem);

        let mut opened = OpenClipboard(Some(hwnd));
        if opened.is_err() {
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(10));
                opened = OpenClipboard(Some(hwnd));
                if opened.is_ok() {
                    break;
                }
            }
        }
        if let Err(error) = opened {
            let _ = GlobalFree(Some(mem));
            return Err(error);
        }

        let result = (|| {
            EmptyClipboard()?;
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0)))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = GlobalFree(Some(mem));
        }
        let closed = CloseClipboard();
        result.and(closed)
    }
}
