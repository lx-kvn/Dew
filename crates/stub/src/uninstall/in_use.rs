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

use crate::busy::{BusyApp, BusyKind};

/// 正在使用檔案的一個行程。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Using {
    pub app: BusyApp,
    pub pid: u32,
    /// 行程的啟動時間（`FILETIME` 的 64 位元值）。Windows 會重複使用行程代碼，
    /// 所以辨識行程時要一併比對啟動時間（ADR-0018 第 4 節）。
    pub started: u64,
}

/// 開著 `files` 裡任何一個的程式（名稱相同的合併成一筆）。沒有就是空的。
pub fn who_uses(files: &[PathBuf]) -> io::Result<Vec<BusyApp>> {
    processes(files).map(|list| merge(&list))
}

/// 合併名稱相同的行程。順序是每個名稱第一次出現的順序。
/// 種類不同時依序採用 `System`、`Explorer`、`Protected`、`Window`、`NoWindow`。
pub fn merge(list: &[Using]) -> Vec<BusyApp> {
    let rank = |kind| match kind {
        BusyKind::System => 4,
        BusyKind::Explorer => 3,
        BusyKind::Protected => 2,
        BusyKind::Window => 1,
        BusyKind::NoWindow => 0,
    };
    let mut out: Vec<BusyApp> = Vec::new();
    for u in list {
        match out.iter_mut().find(|a| a.name == u.app.name) {
            Some(a) if rank(u.app.kind) > rank(a.kind) => a.kind = u.app.kind,
            Some(_) => {}
            None => out.push(u.app.clone()),
        }
    }
    out
}

/// Restart Manager 的種類（`RM_APP_TYPE`）對應到 [`BusyKind`]。不認得的值當作系統程式。
///
/// `session` 是行程所在的工作階段。畫面行程的權限不足時，以系統管理員權限執行的 App
/// 也回報成 1000（重要行程），所以要以工作階段分辨。0 是系統服務使用的工作階段，
/// `u32::MAX` 代表無法取得。
fn kind_of(rm_type: i32, session: u32) -> BusyKind {
    match rm_type {
        1 | 2 => BusyKind::Window,
        0 | 5 => BusyKind::NoWindow,
        4 => BusyKind::Explorer,
        1000 if session != 0 && session != u32::MAX => BusyKind::Protected,
        _ => BusyKind::System,
    }
}

/// 開著 `files` 裡任何一個的行程。每個行程一筆，不合併，順序與 Windows 傳回的相同。
pub fn processes(files: &[PathBuf]) -> io::Result<Vec<Using>> {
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

fn list(session: u32, files: &[PathBuf]) -> io::Result<Vec<Using>> {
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

    let mut out: Vec<Using> = Vec::new();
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
        let t = p.Process.ProcessStartTime;
        out.push(Using {
            app: BusyApp {
                name,
                kind: kind_of(p.ApplicationType.0, p.TSSessionId),
            },
            pid: p.Process.dwProcessId,
            started: (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime),
        });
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::testing::TestEnv;

    fn using(name: &str, kind: BusyKind, pid: u32) -> Using {
        Using {
            app: app(name, kind),
            pid,
            started: 1,
        }
    }

    fn app(name: &str, kind: BusyKind) -> BusyApp {
        BusyApp {
            name: name.into(),
            kind,
        }
    }

    #[test]
    fn 種類的對應() {
        for (rm_type, kind) in [
            (0, BusyKind::NoWindow),
            (1, BusyKind::Window),
            (2, BusyKind::Window),
            (3, BusyKind::System),
            (4, BusyKind::Explorer),
            (5, BusyKind::NoWindow),
            (77, BusyKind::System),
            (-1, BusyKind::System),
        ] {
            assert_eq!(kind_of(rm_type, 1), kind, "{rm_type}");
        }
        for (session, kind) in [
            (0, BusyKind::System),
            (1, BusyKind::Protected),
            (2, BusyKind::Protected),
            (u32::MAX, BusyKind::System),
        ] {
            assert_eq!(kind_of(1000, session), kind, "工作階段 {session}");
        }
        for session in [0, 1] {
            assert_eq!(kind_of(3, session), BusyKind::System, "工作階段 {session}");
        }
    }

    #[test]
    fn 合併名稱相同的行程() {
        let got = merge(&[
            using("A", BusyKind::NoWindow, 1),
            using("B", BusyKind::NoWindow, 2),
            using("A", BusyKind::Window, 3),
        ]);
        assert_eq!(
            got,
            vec![app("A", BusyKind::Window), app("B", BusyKind::NoWindow)]
        );
    }

    #[test]
    fn 合併時系統的種類優先() {
        for (first, second, kind) in [
            (BusyKind::Window, BusyKind::System, BusyKind::System),
            (BusyKind::System, BusyKind::Window, BusyKind::System),
            (BusyKind::Window, BusyKind::Explorer, BusyKind::Explorer),
            (BusyKind::Explorer, BusyKind::Window, BusyKind::Explorer),
            (BusyKind::Protected, BusyKind::Window, BusyKind::Protected),
            (BusyKind::Window, BusyKind::Protected, BusyKind::Protected),
            (BusyKind::Protected, BusyKind::Explorer, BusyKind::Explorer),
            (BusyKind::Explorer, BusyKind::Protected, BusyKind::Explorer),
        ] {
            let got = merge(&[using("A", first, 1), using("A", second, 2)]);
            assert_eq!(got, vec![app("A", kind)], "{first:?}、{second:?}");
        }
    }

    #[test]
    fn 查到自己開著的檔案() {
        let t = TestEnv::new();
        let path = t.root.join("open.bin");
        let file = std::fs::File::create(&path).unwrap();
        let got = processes(std::slice::from_ref(&path)).unwrap();
        drop(file);
        let own = got
            .iter()
            .find(|u| u.pid == std::process::id())
            .unwrap_or_else(|| panic!("應該查到測試行程：{got:?}"));
        assert_ne!(own.started, 0);
    }
}
