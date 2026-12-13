//! 讀系統狀態的小工具（只讀不寫）。

use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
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
