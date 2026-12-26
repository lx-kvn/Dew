//! `Dew.exe` 帶著版本資訊（任務單 143）。

use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::core::HSTRING;

#[test]
fn 打包工具帶著版本資訊() {
    let path = HSTRING::from(env!("CARGO_BIN_EXE_Dew"));
    // SAFETY: 全部是版本資訊 API。buf 活到函式結束，查到的指標只在 buf 活著時讀取，
    // 長度用 VerQueryValueW 回報的值。固定欄位用 read_unaligned 讀取。
    let (name, version, fixed) = unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        assert!(size > 0, "讀不到版本資訊");
        let mut buf = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, buf.as_mut_ptr().cast()).unwrap();
        let query = |sub: &str| {
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            let sub = HSTRING::from(sub);
            assert!(VerQueryValueW(buf.as_ptr().cast(), &sub, &mut p, &mut n).as_bool());
            assert!(n > 0);
            (p, n as usize)
        };
        let string = |key: &str| {
            let (p, n) = query(&format!("\\StringFileInfo\\000004B0\\{key}"));
            let s = std::slice::from_raw_parts(p.cast::<u16>(), n);
            String::from_utf16_lossy(s.strip_suffix(&[0]).unwrap_or(s))
        };
        let (p, n) = query("\\");
        assert_eq!(n, size_of::<VS_FIXEDFILEINFO>());
        let fixed = p.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        (string("ProductName"), string("ProductVersion"), fixed)
    };

    assert_eq!(name, "Dew");
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
    let part = |s: &str| s.parse::<u32>().unwrap();
    let ms = (part(env!("CARGO_PKG_VERSION_MAJOR")) << 16) | part(env!("CARGO_PKG_VERSION_MINOR"));
    let ls = part(env!("CARGO_PKG_VERSION_PATCH")) << 16;
    assert_eq!((fixed.dwFileVersionMS, fixed.dwFileVersionLS), (ms, ls));
    assert_eq!(
        (fixed.dwProductVersionMS, fixed.dwProductVersionLS),
        (ms, ls)
    );
}
