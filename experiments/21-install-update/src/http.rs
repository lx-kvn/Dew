use std::ffi::c_void;
use std::path::Path;
use std::time::Instant;

use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR, w};

/// 自行跟隨轉址，並列出每一次的狀態和主機。簽名的查詢字串不顯示。
pub fn download(url: &str, out: &Path) {
    let mut url = url.to_string();
    for hop in 0..6 {
        let rest = url.strip_prefix("https://").expect("不是 HTTPS");
        let (host, path) = rest.split_once('/').unwrap();
        let (host, path) = (host.to_string(), format!("/{path}"));
        let t = Instant::now();
        let (status, location, body) = get(&host, &path);
        let shown = path.split('?').next().unwrap();
        println!(
            "{hop} {status} {host}{shown} 查詢字串={} 位元組={} ms={}",
            path.len() - shown.len(),
            body.len(),
            t.elapsed().as_millis()
        );
        match location {
            Some(next) => url = next,
            None => {
                std::fs::write(out, &body).unwrap();
                println!("sha256={}", crate::crypto::sha256(&body));
                return;
            }
        }
    }
    println!("轉址次數太多");
}

fn get(host: &str, path: &str) -> (u32, Option<String>, Vec<u8>) {
    // SAFETY: 指標都指向區域變數。實驗結束時由系統關閉 handle。
    unsafe {
        let session = WinHttpOpen(
            w!("exp-21"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        let conn = WinHttpConnect(session, &HSTRING::from(host), 443, 0);
        let req = WinHttpOpenRequest(
            conn,
            w!("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        let off = WINHTTP_DISABLE_REDIRECTS.to_le_bytes();
        WinHttpSetOption(Some(req), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off)).unwrap();
        WinHttpSendRequest(req, None, None, 0, 0, 0).unwrap();
        WinHttpReceiveResponse(req, std::ptr::null_mut()).unwrap();
        let (mut status, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast::<c_void>()),
            &mut len,
            std::ptr::null_mut(),
        )
        .unwrap();
        let mut buf = vec![0u16; 8192];
        let mut len = (buf.len() * 2) as u32;
        let location = WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            Some(buf.as_mut_ptr().cast()),
            &mut len,
            std::ptr::null_mut(),
        )
        .ok()
        .map(|()| String::from_utf16_lossy(&buf[..len as usize / 2]));
        let mut body = Vec::new();
        let mut chunk = vec![0u8; 65536];
        loop {
            let mut n = 0;
            WinHttpReadData(req, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut n).unwrap();
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n as usize]);
        }
        (status, location, body)
    }
}
