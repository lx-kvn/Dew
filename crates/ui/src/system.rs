//! 讀系統狀態的小工具（只讀不寫），以及視窗的輸入法設定。

use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Input::Ime::{HIMC, ImmAssociateContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, w};

pub fn ms_since_process_start() -> f64 {
    use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    let (mut c, mut e, mut k, mut u) = Default::default();
    // SAFETY: 輸出參數都是本函式擁有的，GetCurrentProcess 是不用關閉的假代碼
    let now = unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
        GetSystemTimePreciseAsFileTime()
    };
    ft(now).saturating_sub(ft(c)) as f64 / 10_000.0
}

/// 系統是不是深色模式（「應用程式」那個設定）。
pub fn system_dark() -> bool {
    let mut v = 1u32;
    let mut n = size_of::<u32>() as u32;
    // SAFETY: 輸出參數是本函式擁有的，大小正確
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as _),
            Some(&mut n),
        )
    };
    r.is_ok() && v == 0
}

/// 系統的「顯示動畫」關掉時，當作要求減少動態。
pub fn system_reduced_motion() -> bool {
    let mut on = BOOL(1);
    // SAFETY: 輸出參數是本函式擁有的
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut BOOL as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && !on.as_bool()
}

/// 系統是不是開啟了高對比。讀不到時當作沒有開啟。
pub fn system_high_contrast() -> bool {
    let size = size_of::<HIGHCONTRASTW>() as u32;
    let mut info = HIGHCONTRASTW {
        cbSize: size,
        ..Default::default()
    };
    // SAFETY: 輸出參數是本函式擁有的，cbSize 已設好
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size,
            Some(&mut info as *mut HIGHCONTRASTW as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && (info.dwFlags.0 & HCF_HIGHCONTRASTON.0) != 0
}

/// 讓視窗不使用輸入法。輸入法在中文或日文模式會先處理空白鍵，視窗就收不到。
/// 只影響這個視窗，不影響子視窗。
pub fn disable_ime(hwnd: HWND) {
    // SAFETY: 只改變這個視窗和輸入法內容的對應。handle 無效時呼叫只會失敗。
    let _ = unsafe { ImmAssociateContext(hwnd, HIMC::default()) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::Ime::{ImmGetContext, ImmReleaseContext};

    #[test]
    fn 停用輸入法之後視窗沒有輸入法內容() {
        // SAFETY: 使用系統內建的視窗類別建立不顯示的視窗，用完就銷毀
        unsafe {
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WS_OVERLAPPED,
                0,
                0,
                10,
                10,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            disable_ime(hwnd);
            let context = ImmGetContext(hwnd);
            let empty = context.is_invalid();
            if !empty {
                let _ = ImmReleaseContext(hwnd, context);
            }
            DestroyWindow(hwnd).unwrap();
            assert!(empty);
        }
    }
}
