//! 拆之前問 Windows「哪些程式開著這些檔案」（任務單 024、實驗 06）。
//!
//! 用 Restart Manager：執行中的 exe、載入中的 dll 沒有人用檔案 handle 開著，
//! 不分享開啟、改名這些土法都抓不到，只有它抓得到。它會多報「開著但允許刪除」的檔案，
//! 多報的方向是安全的（最多請使用者先結束程式）。
//!
//! 這裡只問，不碰檔案。

use std::io;
use std::path::PathBuf;

use windows::Win32::Foundation::{ERROR_MORE_DATA, WIN32_ERROR};
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources,
    RmStartSession,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// 開著 `files` 裡任何一個的程式名稱（去掉重複，照 Windows 回的順序）。沒有就是空的。
pub fn who_uses(files: &[PathBuf]) -> io::Result<Vec<String>> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let mut session = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: 輸出參數都是這裡的區域變數，key 的長度照文件要求（CCH_RM_SESSION_KEY + 1）。
    ok(unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) })?;
    let r = list(session, files);
    // SAFETY: session 是上面開成功的，只結束一次。
    let _ = unsafe { RmEndSession(session) };
    r
}

fn list(session: u32, files: &[PathBuf]) -> io::Result<Vec<String>> {
    let names: Vec<HSTRING> = files.iter().map(|p| HSTRING::from(p.as_path())).collect();
    let ptrs: Vec<PCWSTR> = names.iter().map(|h| PCWSTR(h.as_ptr())).collect();
    // SAFETY: ptrs 指到 names 裡的字串，兩個都活到這個函式結束。
    ok(unsafe { RmRegisterResources(session, Some(&ptrs), None, None) })?;

    let mut buf: Vec<RM_PROCESS_INFO> = Vec::new();
    let n = loop {
        let mut need = 0u32;
        let mut n = buf.len() as u32;
        let mut reasons = 0u32;
        let out = if buf.is_empty() {
            None
        } else {
            Some(buf.as_mut_ptr())
        };
        // SAFETY: out 是 None 或指到 buf，buf 至少有 n 筆。
        let e = unsafe { RmGetList(session, &mut need, &mut n, out, &mut reasons) };
        if e == ERROR_MORE_DATA {
            // 兩次呼叫之間又多了程式也沒關係：再繞一圈。
            buf = vec![RM_PROCESS_INFO::default(); need as usize + 4];
            continue;
        }
        ok(e)?;
        break n as usize;
    };

    let mut out: Vec<String> = Vec::new();
    for p in &buf[..n.min(buf.len())] {
        let end = p
            .strAppName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(p.strAppName.len());
        let mut name = String::from_utf16_lossy(&p.strAppName[..end])
            .trim()
            .to_string();
        if name.is_empty() {
            name = format!("程式 {}", p.Process.dwProcessId);
        }
        if !out.contains(&name) {
            out.push(name);
        }
    }
    Ok(out)
}

fn ok(e: WIN32_ERROR) -> io::Result<()> {
    if e.0 == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(e.0 as i32))
    }
}
