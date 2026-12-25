//! 拆之前問 Windows「哪些程式開著這些檔案」（任務單 024、實驗 06）。
//!
//! 用 Restart Manager：執行中的 exe、載入中的 dll 沒有人用檔案 handle 開著，
//! 不分享開啟、改名這些土法都抓不到，只有它抓得到。它會多報「開著但允許刪除」的檔案，
//! 多報的方向是安全的（最多請使用者先結束程式）。
//!
//! 這裡只問，不碰檔案。

use std::io;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_MORE_DATA, WIN32_ERROR};
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources,
    RmStartSession,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use crate::busy::{BusyApp, BusyKind};

/// 清單含有系統服務時，最多等待的時間（ADR-0018 第 2 節）。
const SERVICE_LIMIT: Duration = Duration::from_secs(5);
/// 清單含有系統服務時，兩次查詢之間的間隔。
const SERVICE_INTERVAL: Duration = Duration::from_millis(200);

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
///
/// 清單含有系統服務時，會依照 [`processes`] 的說明等待，呼叫端必須在背景執行緒呼叫。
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
///
/// 清單含有系統服務時，會重新查詢，直到清單不含系統服務，或等待約 5 秒為止。
/// 這個函式會讓目前的執行緒暫停，呼叫端必須在背景執行緒呼叫。
pub fn processes(files: &[PathBuf]) -> io::Result<Vec<Using>> {
    settle(|| query(files), SERVICE_LIMIT, SERVICE_INTERVAL)
}

/// 重複呼叫 `query`，直到結果不含系統服務。第一次查詢完成後經過的時間達到 `limit` 時，
/// 傳回最後一次的結果。任何一次查詢失敗時傳回錯誤。
fn settle(
    mut query: impl FnMut() -> io::Result<Vec<Using>>,
    limit: Duration,
    interval: Duration,
) -> io::Result<Vec<Using>> {
    let mut start = None;
    loop {
        let list = query()?;
        if !list.iter().any(|u| u.app.kind == BusyKind::System) {
            return Ok(list);
        }
        if start.get_or_insert_with(Instant::now).elapsed() >= limit {
            return Ok(list);
        }
        thread::sleep(interval);
    }
}

/// 向 Restart Manager 查詢一次。
fn query(files: &[PathBuf]) -> io::Result<Vec<Using>> {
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
    fn 系統服務放開檔案後傳回空的清單() {
        let mut answers = vec![
            vec![using("S", BusyKind::System, 1)],
            vec![using("S", BusyKind::System, 1)],
            Vec::new(),
        ]
        .into_iter();
        let mut count = 0;
        let got = settle(
            || {
                count += 1;
                Ok(answers.next().unwrap())
            },
            Duration::from_secs(60),
            Duration::ZERO,
        )
        .unwrap();
        assert_eq!(got, Vec::new());
        assert_eq!(count, 3);
    }

    #[test]
    fn 系統服務一直使用時傳回最後的清單() {
        let run = |limit, interval| {
            let mut count = 0u32;
            let got = settle(
                || {
                    count += 1;
                    Ok(vec![using(&format!("S{count}"), BusyKind::System, count)])
                },
                limit,
                interval,
            )
            .unwrap();
            (got, count)
        };

        let (got, count) = run(Duration::ZERO, Duration::ZERO);
        assert_eq!(got, vec![using("S1", BusyKind::System, 1)]);
        assert_eq!(count, 1);

        let (got, count) = run(Duration::from_millis(20), Duration::from_millis(1));
        assert!(count > 1, "{count}");
        assert_eq!(
            got,
            vec![using(&format!("S{count}"), BusyKind::System, count)]
        );
    }

    #[test]
    fn 沒有系統服務時不等待() {
        let mut lists = vec![Vec::new()];
        for kind in [
            BusyKind::Window,
            BusyKind::NoWindow,
            BusyKind::Explorer,
            BusyKind::Protected,
        ] {
            lists.push(vec![using("A", kind, 1)]);
        }
        for list in lists {
            let mut count = 0;
            let got = settle(
                || {
                    count += 1;
                    Ok(list.clone())
                },
                Duration::from_secs(60),
                Duration::ZERO,
            )
            .unwrap();
            assert_eq!(got, list);
            assert_eq!(count, 1, "{list:?}");
        }
    }

    #[test]
    fn 使用者的程式和系統服務同時使用時等待() {
        let mut answers = vec![
            vec![
                using("A", BusyKind::Window, 1),
                using("S", BusyKind::System, 2),
            ],
            vec![using("A", BusyKind::Window, 1)],
        ]
        .into_iter();
        let mut count = 0;
        let got = settle(
            || {
                count += 1;
                Ok(answers.next().unwrap())
            },
            Duration::from_secs(60),
            Duration::ZERO,
        )
        .unwrap();
        assert_eq!(got, vec![using("A", BusyKind::Window, 1)]);
        assert_eq!(count, 2);
    }

    #[test]
    fn 查詢失敗時傳回錯誤() {
        for successes in [0, 1] {
            let mut count = 0;
            let got = settle(
                || {
                    count += 1;
                    if count > successes {
                        Err(io::Error::other("查詢失敗"))
                    } else {
                        Ok(vec![using("S", BusyKind::System, 1)])
                    }
                },
                Duration::from_secs(60),
                Duration::ZERO,
            );
            assert!(got.is_err(), "{got:?}");
            assert_eq!(count, successes + 1);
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
