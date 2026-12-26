//! 實驗 20：以 WinHTTP 查詢 GitHub 的發布清單，確認斷線、逾時和 Proxy 時的行為。
//! 沒有 `net` 功能時是空的程式，只用來比較大小。

#[cfg(not(feature = "net"))]
fn main() {
    println!("空的程式");
}

#[cfg(feature = "net")]
fn main() {
    net::main();
}

#[cfg(feature = "net")]
mod net {
    use std::ffi::c_void;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    use windows::Win32::Networking::WinHttp::*;
    use windows::core::{Error, HSTRING, PCWSTR, w};

    const MAX_BODY: usize = 1024 * 1024;
    /// 整體的時間限制。每一個步驟另外有自己的限制。
    const TOTAL: Duration = Duration::from_secs(10);

    /// 離開範圍時關閉 WinHTTP 的 handle。
    struct H(*mut c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: handle 由 WinHTTP 傳回，而且只在這裡關閉一次。
                let _ = unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    fn h(p: *mut c_void) -> Result<H, String> {
        if p.is_null() { Err(os()) } else { Ok(H(p)) }
    }
    fn os() -> String {
        format!("錯誤 {}", Error::from_thread().code().0 & 0xffff)
    }

    struct Req {
        host: String,
        port: u16,
        path: String,
        tls: bool,
        proxy: Option<String>,
    }

    fn get(r: &Req) -> Result<(u32, usize, String), String> {
        let start = Instant::now();
        // SAFETY: 字串在呼叫期間都有效，handle 由 H 管理。
        unsafe {
            let proxy = r.proxy.as_ref().map(HSTRING::from);
            let session = h(WinHttpOpen(
                w!("Dew/0.2.0"),
                if proxy.is_some() {
                    WINHTTP_ACCESS_TYPE_NAMED_PROXY
                } else {
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
                },
                proxy
                    .as_ref()
                    .map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr())),
                PCWSTR::null(),
                0,
            ))?;
            WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 5000).map_err(|_| os())?;
            let conn = h(WinHttpConnect(
                session.0,
                &HSTRING::from(&r.host),
                r.port,
                0,
            ))?;
            let req = h(WinHttpOpenRequest(
                conn.0,
                w!("GET"),
                &HSTRING::from(&r.path),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                if r.tls {
                    WINHTTP_FLAG_SECURE
                } else {
                    WINHTTP_OPEN_REQUEST_FLAGS(0)
                },
            ))?;
            // 不跟隨轉址，也不傳送 cookie 和帳號。
            let off = (WINHTTP_DISABLE_REDIRECTS
                | WINHTTP_DISABLE_COOKIES
                | WINHTTP_DISABLE_AUTHENTICATION)
                .to_le_bytes();
            WinHttpSetOption(Some(req.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off))
                .map_err(|_| os())?;
            let head: Vec<u16> = "Accept: application/vnd.github+json\r\n"
                .encode_utf16()
                .collect();
            WinHttpSendRequest(req.0, Some(&head), None, 0, 0, 0).map_err(|_| os())?;
            WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|_| os())?;
            let (mut status, mut len) = (0u32, 4u32);
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&raw mut status).cast()),
                &mut len,
                std::ptr::null_mut(),
            )
            .map_err(|_| os())?;
            let mut body = Vec::new();
            let mut buf = vec![0u8; 16 * 1024];
            loop {
                if start.elapsed() > TOTAL {
                    return Err("超過整體的時間限制".into());
                }
                // 直接呼叫 `WinHttpReadData` 會等到緩衝區填滿。先查詢可以讀取的大小，
                // 有資料時立即讀取，才能檢查整體的時間。
                let mut n = 0;
                WinHttpQueryDataAvailable(req.0, &mut n).map_err(|_| os())?;
                let want = n.min(buf.len() as u32);
                if want > 0 {
                    WinHttpReadData(req.0, buf.as_mut_ptr().cast(), want, &mut n)
                        .map_err(|_| os())?;
                }
                if n == 0 {
                    break;
                }
                body.extend_from_slice(&buf[..n as usize]);
                if body.len() > MAX_BODY {
                    return Err("回應太大".into());
                }
            }
            let text = String::from_utf8_lossy(&body);
            Ok((status, body.len(), text.chars().take(60).collect()))
        }
    }

    /// 只接受一次連線的本機伺服器。
    fn serve(f: impl FnOnce(std::net::TcpStream) + Send + 'static) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0u8; 4096]);
            f(s);
        });
        port
    }

    pub fn main() {
        // SAFETY: 只設定這個行程的 DLL 搜尋位置。
        unsafe {
            windows::Win32::System::LibraryLoader::SetDefaultDllDirectories(
                windows::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        }
        .expect("無法設定 DLL 的搜尋位置");
        let local = |port| Req {
            host: "127.0.0.1".into(),
            port,
            path: "/".into(),
            tls: false,
            proxy: None,
        };
        let github = |host: &str| Req {
            host: host.into(),
            port: 443,
            path: "/repos/lx-kvn/Dew/releases?per_page=30".into(),
            tls: true,
            proxy: None,
        };
        let stall = serve(|s| thread::sleep(Duration::from_secs(60 + s.ttl().map_or(0, |_| 0))));
        let drip = serve(|mut s| {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n");
            while s.write_all(b"x").is_ok() {
                thread::sleep(Duration::from_secs(1));
            }
        });
        let big = serve(|mut s| {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
            while s.write_all(&[b'x'; 65536]).is_ok() {}
        });
        let redirect = serve(|mut s| {
            let _ = s.write_all(
                b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n",
            );
        });
        let cut = serve(|mut s| {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nhalf");
        });
        let mut dead_proxy = github("api.github.com");
        dead_proxy.proxy = Some("127.0.0.1:1".into());
        let mut stall_proxy = github("api.github.com");
        stall_proxy.proxy = Some(format!(
            "127.0.0.1:{}",
            serve(|s| {
                thread::sleep(Duration::from_secs(60));
                drop(s);
            })
        ));
        let cases = [
            ("GitHub 的發布清單", github("api.github.com")),
            ("找不到主機", github("dew-test.invalid")),
            ("連線被拒絕", local(1)),
            (
                "主機沒有回應",
                Req {
                    host: "192.0.2.1".into(),
                    ..local(80)
                },
            ),
            ("連線之後不回應", local(stall)),
            ("每秒只傳一個位元組", local(drip)),
            ("回應沒有結尾", local(big)),
            ("轉址", local(redirect)),
            ("傳到一半中斷", local(cut)),
            ("Proxy 無法連線", dead_proxy),
            ("Proxy 不回應", stall_proxy),
        ];
        // 各情況互不影響，所以同時執行。
        let (tx, rx) = mpsc::channel();
        let n = cases.len();
        for (i, (name, req)) in cases.into_iter().enumerate() {
            let tx = tx.clone();
            thread::spawn(move || {
                let t = Instant::now();
                let r = get(&req);
                tx.send((i, name, t.elapsed(), r)).unwrap();
            });
        }
        let mut all: Vec<_> = rx.iter().take(n).collect();
        all.sort_by_key(|x| x.0);
        println!("| 情況 | 時間 | 結果 |\n|---|---|---|");
        for (_, name, t, r) in all {
            let r = match r {
                Ok((code, len, head)) => format!(
                    "狀態 {code}，{len} 位元組，開頭 `{}`",
                    head.replace(['\n', '|'], " ")
                ),
                Err(e) => e,
            };
            println!("| {name} | {:.1} 秒 | {r} |", t.as_secs_f32());
        }
    }
}
