//! 假 DLL：被載入時（DllMain 的 DLL_PROCESS_ATTACH）在自己旁邊的 `loaded.txt` 附加一行（寫下自己的檔名），
//! 然後回傳 FALSE（載入失敗，不會留在目標程式裡）。除了寫這個檔案什麼都不做。
//!
//! 不用 windows crate，直接宣告需要的幾個 kernel32 函式，保持最小。

use std::ffi::c_void;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

unsafe extern "system" {
    fn GetModuleFileNameW(module: *mut c_void, buf: *mut u16, size: u32) -> u32;
    fn GetModuleHandleExW(flags: u32, addr: *const c_void, out: *mut *mut c_void) -> i32;
}

const FROM_ADDRESS_UNCHANGED_REFCOUNT: u32 = 0x4 | 0x2;

/// 回傳（本 DLL 的路徑，旁邊的 loaded.txt 路徑）。
fn paths() -> Option<(PathBuf, PathBuf)> {
    let mut module: *mut c_void = std::ptr::null_mut();
    // SAFETY: 傳入本函式自己的位址，用 FROM_ADDRESS 旗標取得本 DLL 的 HMODULE；
    // out 指向有效的區域變數。UNCHANGED_REFCOUNT 不改引用計數。
    let ok = unsafe {
        GetModuleHandleExW(
            FROM_ADDRESS_UNCHANGED_REFCOUNT,
            paths as *const c_void,
            &mut module,
        )
    };
    if ok == 0 {
        return None;
    }
    let mut buf = [0u16; 1024];
    // SAFETY: buf 是有效的 1024 個 u16 的緩衝區，長度如實傳入。
    let n = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let dll = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    let marker = dll.with_file_name("loaded.txt");
    Some((dll, marker))
}

/// 系統載入／卸載 DLL 時呼叫。這是 DLL 規定的進入點，名稱和簽章都固定。
#[unsafe(no_mangle)]
pub extern "system" fn DllMain(_module: *mut c_void, reason: u32, _reserved: *mut c_void) -> i32 {
    const DLL_PROCESS_ATTACH: u32 = 1;
    if reason == DLL_PROCESS_ATTACH
        && let Some((dll, marker)) = paths()
        && let Ok(mut f) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(marker)
    {
        // 附加寫入，同一個資料夾放好幾個假 DLL 時，看得出是哪幾個被載入。
        let name = dll.file_name().map(|n| n.to_string_lossy().into_owned());
        let _ = writeln!(f, "假 DLL 被載入了：{}", name.unwrap_or_default());
    }
    0 // FALSE：載入失敗
}

// stub 匯入表裡有 bcrypt.dll 的 BCryptGenRandom。載入器要先把匯入的函式都解析出來，才會呼叫
// DllMain；少了它會直接以 0xC0000139 失敗，DllMain 根本不會跑，就看不出「有沒有被載入」。
// 所以假 DLL 要匯出它（改名成 bcrypt.dll 用）；這個函式從來不會真的被呼叫。

/// 假的 `BCryptGenRandom`：不會被呼叫，只是讓匯入解析得過。
#[unsafe(no_mangle)]
pub extern "system" fn BCryptGenRandom(
    _alg: *mut c_void,
    _buf: *mut u8,
    _len: u32,
    _flags: u32,
) -> i32 {
    -1
}
