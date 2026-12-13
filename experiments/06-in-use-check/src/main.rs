//! 實驗 06：解除安裝前怎麼知道「有檔案正在使用」（任務單 024）。
//!
//! 對每個檔案用三種方法查，最後真的刪一次當標準答案（只能拿測試用的副本跑）：
//! - rm：Restart Manager 的 RmGetList，列出開著它的程式
//! - excl：用不分享的方式開（別人有開就會失敗）
//! - rename：改名再改回來
//! - delete：真的刪（DeleteFileW），看會不會失敗
//!
//! 用法：inuse06 [--no-delete] <檔案>...

use std::path::Path;

use windows::Win32::Foundation::{ERROR_MORE_DATA, GENERIC_READ, WIN32_ERROR};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, DeleteFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE, MoveFileW, OPEN_EXISTING,
};
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources,
    RmStartSession,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

fn rm(path: &Path) -> Result<Vec<String>, String> {
    let mut session = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: 輸出參數都是自己的
    let e = unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) };
    if e != WIN32_ERROR(0) {
        return Err(format!("RmStartSession {}", e.0));
    }
    let h = HSTRING::from(path);
    let files = [PCWSTR(h.as_ptr())];
    let r = (|| {
        // SAFETY: files 在這個區塊內都活著
        let e = unsafe { RmRegisterResources(session, Some(&files), None, None) };
        if e != WIN32_ERROR(0) {
            return Err(format!("RmRegisterResources {}", e.0));
        }
        let mut need = 0u32;
        let mut n;
        let mut reasons = 0u32;
        let mut buf: Vec<RM_PROCESS_INFO> = Vec::new();
        loop {
            n = buf.len() as u32;
            // SAFETY: buf 至少 n 個
            let e = unsafe {
                RmGetList(
                    session,
                    &mut need,
                    &mut n,
                    Some(if buf.is_empty() { std::ptr::null_mut() } else { buf.as_mut_ptr() }),
                    &mut reasons,
                )
            };
            if e == ERROR_MORE_DATA {
                buf = vec![RM_PROCESS_INFO::default(); need as usize];
                continue;
            }
            if e != WIN32_ERROR(0) {
                return Err(format!("RmGetList {}", e.0));
            }
            break;
        }
        Ok(buf[..n as usize]
            .iter()
            .map(|p| {
                let name = String::from_utf16_lossy(&p.strAppName)
                    .trim_end_matches('\0')
                    .to_string();
                format!("{}(pid {}, type {})", name, p.Process.dwProcessId, p.ApplicationType.0)
            })
            .collect())
    })();
    // SAFETY: session 是上面開的
    unsafe {
        let _ = RmEndSession(session);
    }
    r
}

fn excl(path: &Path) -> String {
    let h = HSTRING::from(path);
    // SAFETY: 一般開檔
    match unsafe {
        CreateFileW(&h, GENERIC_READ.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None)
    } {
        Ok(f) => {
            // SAFETY: 剛開的
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(f);
            }
            "ok".into()
        }
        Err(e) => format!("失敗 {:#x}", e.code().0),
    }
}

fn rename(path: &Path) -> String {
    let a = HSTRING::from(path);
    let mut other = path.as_os_str().to_owned();
    other.push(".probe");
    let b = HSTRING::from(Path::new(&other));
    // SAFETY: 兩個路徑字串都活著
    match unsafe { MoveFileW(&a, &b) } {
        Ok(()) => match unsafe { MoveFileW(&b, &a) } {
            Ok(()) => "ok（改得動，也改得回來）".into(),
            Err(e) => format!("改得動但改不回來 {:#x}！", e.code().0),
        },
        Err(e) => format!("失敗 {:#x}", e.code().0),
    }
}

fn delete(path: &Path) -> String {
    let h = HSTRING::from(path);
    // SAFETY: 一般刪檔（只拿測試副本跑）
    match unsafe { DeleteFileW(&h) } {
        Ok(()) => "刪掉了".into(),
        Err(e) => format!("失敗 {:#x}", e.code().0),
    }
}

/// 一次問很多檔案要多久（全部放進同一個 session）。
fn rm_many(dir: &Path) {
    fn walk(d: &Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() { walk(&p, out) } else { out.push(p) }
        }
    }
    let mut files = Vec::new();
    walk(dir, &mut files);
    let hs: Vec<HSTRING> = files.iter().map(|p| HSTRING::from(p.as_path())).collect();
    let ps: Vec<PCWSTR> = hs.iter().map(|h| PCWSTR(h.as_ptr())).collect();
    let t = std::time::Instant::now();
    let mut session = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: 同 rm()
    unsafe {
        let _ = RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr()));
        let e = RmRegisterResources(session, Some(&ps), None, None);
        let (mut need, mut n, mut r) = (0u32, 0u32, 0u32);
        let e2 = RmGetList(session, &mut need, &mut n, None, &mut r);
        let _ = RmEndSession(session);
        println!("{} 個檔案：register {} getlist {}（需要 {} 筆），{:?}", files.len(), e.0, e2.0, need, t.elapsed());
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--many") {
        rm_many(Path::new(&args[2]));
        return;
    }
    let mut del = true;
    for a in std::env::args().skip(1) {
        if a == "--no-delete" {
            del = false;
            continue;
        }
        let p = Path::new(&a);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        println!("== {name}");
        match rm(p) {
            Ok(v) if v.is_empty() => println!("  rm     : 沒有程式開著"),
            Ok(v) => println!("  rm     : {}", v.join("、")),
            Err(e) => println!("  rm     : 錯誤 {e}"),
        }
        println!("  excl   : {}", excl(p));
        println!("  rename : {}", rename(p));
        if del {
            println!("  delete : {}", delete(p));
        }
    }
}
