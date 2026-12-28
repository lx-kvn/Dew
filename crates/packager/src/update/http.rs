//! 共用的 WinHTTP 連線程式。

use std::ffi::c_void;
use std::time::{Duration, Instant};

use ui::product::PRODUCT_NAME;
use windows::Win32::Networking::WinHttp::*;
use windows::core::{Error, HSTRING, PCWSTR, w};

const MAX_LOCATION: u32 = 8 * 1024;
const MAX_LENGTH_HEADER: u32 = 8 * 1024;

/// 連線的目標。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    pub name: String,
    pub port: u16,
    pub tls: bool,
}

/// 時間的限制。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// 解析名稱、連線、傳送和每一次接收的限制。
    pub step: Duration,
    /// 整個要求的限制。
    pub total: Duration,
}

/// 回應的標頭。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub status: u32,
    /// `Location` 標頭。沒有時是 `None`。
    pub location: Option<String>,
    /// `Content-Length` 標頭。沒有或不是十進位整數時是 `None`。
    pub length: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpError {
    /// Windows 的錯誤代碼。
    Network(u32),
    TimedOut,
    /// `sink` 或 `head` 要求停止。
    Stopped,
}

/// 離開範圍時關閉 WinHTTP 的 handle。
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: handle 由 WinHTTP 傳回，而且只在這裡關閉一次。
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn handle(p: *mut c_void) -> Result<Handle, HttpError> {
    if p.is_null() {
        Err(HttpError::Network(win_error()))
    } else {
        Ok(Handle(p))
    }
}

/// 取得執行緒上最後一個 Windows 錯誤的代碼。
fn win_error() -> u32 {
    (Error::from_thread().code().0 & 0xffff) as u32
}

/// 讀取一個字串標頭。沒有、超過上限或無法讀取時傳回 `None`。
fn header(req: *mut c_void, which: u32, max: u32) -> Option<String> {
    let mut len = 0u32;
    // 第一次呼叫只取得需要的長度。
    // SAFETY: `req` 是呼叫的函式仍然持有的要求 handle。這次呼叫沒有提供緩衝區，
    // WinHTTP 只寫入區域變數 `len`。
    let _ = unsafe {
        WinHttpQueryHeaders(
            req,
            which,
            PCWSTR::null(),
            None,
            &mut len,
            std::ptr::null_mut(),
        )
    };
    if len == 0 || len > max {
        return None;
    }
    let mut buf = vec![0u16; (len as usize).div_ceil(2)];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: `req` 和上一次呼叫相同。`size` 是 `buf` 的位元組數，WinHTTP 不會寫到
    // 緩衝區以外的位置。`buf` 和 `size` 在呼叫期間都有效。
    unsafe {
        WinHttpQueryHeaders(
            req,
            which,
            PCWSTR::null(),
            Some(buf.as_mut_ptr().cast()),
            &mut size,
            std::ptr::null_mut(),
        )
    }
    .ok()?;
    if !size.is_multiple_of(2) {
        return None;
    }
    let mut chars = &buf[..size as usize / 2];
    while chars.last() == Some(&0) {
        chars = &chars[..chars.len() - 1];
    }
    Some(String::from_utf16_lossy(chars))
}

/// `Content-Length` 的內容轉成整數。不是十進位整數時傳回 `None`。
fn parse_length(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// 把時間限制換算成 `WinHttpSetTimeouts` 使用的毫秒數。這個函式的 0 代表沒有時間限制，
/// 而不滿 1 毫秒的時間換算後是 0，會讓要求一直等待。因此結果最小是 1。
/// 參數的型別是 `i32`，所以結果最大是 `i32::MAX`。
fn timeout_millis(limit: Duration) -> i32 {
    limit.as_millis().clamp(1, i32::MAX as u128) as i32
}

/// 送出 GET。先以標頭呼叫 `head`，傳回 `true` 時才讀取內容，並分段交給 `sink`。
/// `head` 傳回 `false` 時不讀取內容，並傳回 `Ok`。`sink` 傳回 `false` 時立即停止。
pub fn get(
    host: &Host,
    path: &str,
    accept: Option<&str>,
    limits: Limits,
    head: &mut dyn FnMut(&Head) -> bool,
    sink: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<(), HttpError> {
    let start = Instant::now();
    let agent = format!("{PRODUCT_NAME}/{}", env!("CARGO_PKG_VERSION"));
    let step = timeout_millis(limits.step);
    // 所有指標參數都指向這個函式內的區域變數。
    // SAFETY: 字串在每一次呼叫期間都有效，handle 由 Handle 管理。
    unsafe {
        let session = handle(WinHttpOpen(
            &HSTRING::from(&agent),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, step, step, step, step)
            .map_err(|_| HttpError::Network(win_error()))?;
        let conn = handle(WinHttpConnect(
            session.0,
            &HSTRING::from(&host.name),
            host.port,
            0,
        ))?;
        let req = handle(WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            if host.tls {
                WINHTTP_FLAG_SECURE
            } else {
                WINHTTP_OPEN_REQUEST_FLAGS(0)
            },
        ))?;
        // 不跟隨轉址，也不傳送 cookie 和帳號。
        let off =
            (WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION)
                .to_le_bytes();
        WinHttpSetOption(Some(req.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off))
            .map_err(|_| HttpError::Network(win_error()))?;
        let headers: Option<Vec<u16>> =
            accept.map(|value| format!("Accept: {value}\r\n").encode_utf16().collect());
        WinHttpSendRequest(req.0, headers.as_deref(), None, 0, 0, 0)
            .map_err(|_| HttpError::Network(win_error()))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut())
            .map_err(|_| HttpError::Network(win_error()))?;
        if start.elapsed() > limits.total {
            return Err(HttpError::TimedOut);
        }
        let (mut status, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut len,
            std::ptr::null_mut(),
        )
        .map_err(|_| HttpError::Network(win_error()))?;
        let location = header(req.0, WINHTTP_QUERY_LOCATION, MAX_LOCATION);
        let length = header(req.0, WINHTTP_QUERY_CONTENT_LENGTH, MAX_LENGTH_HEADER)
            .and_then(|text| parse_length(&text));
        let info = Head {
            status,
            location,
            length,
        };
        if !head(&info) {
            return Ok(());
        }
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            if start.elapsed() > limits.total {
                return Err(HttpError::TimedOut);
            }
            // 直接呼叫 `WinHttpReadData` 會等到緩衝區填滿。先查詢可以讀取的大小，
            // 有資料時立即讀取，才能檢查整體的時間。
            let mut n = 0u32;
            WinHttpQueryDataAvailable(req.0, &mut n)
                .map_err(|_| HttpError::Network(win_error()))?;
            let want = n.min(buf.len() as u32);
            if want > 0 {
                WinHttpReadData(req.0, buf.as_mut_ptr().cast(), want, &mut n)
                    .map_err(|_| HttpError::Network(win_error()))?;
            }
            if n == 0 {
                break;
            }
            if !sink(&buf[..n as usize]) {
                return Err(HttpError::Stopped);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 時間限制換算成毫秒() {
        for (limit, expected) in [
            (Duration::ZERO, 1),
            (Duration::from_micros(1), 1),
            (Duration::from_millis(1), 1),
            (Duration::from_secs(20), 20_000),
            (Duration::MAX, i32::MAX),
        ] {
            assert_eq!(timeout_millis(limit), expected, "{limit:?}");
        }
    }
}
