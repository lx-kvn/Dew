//! 下載更新用的 `update.json`、簽章和安裝檔。

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::http::{Host, HttpError, Limits};
use super::verify::{self, PublicKey, Update, VerifyError};

const REPOSITORY_PATH: &str = "/lx-kvn/Dew/releases/download";
const MANIFEST_NAME: &str = "update.json";
const SIGNATURE_NAME: &str = "update.json.sig";
const MAX_MANIFEST: u64 = 4096;
const MAX_SIGNATURE: u64 = 256;
const MAX_REDIRECTS: u32 = 3;
const MAX_URL: usize = 8192;
const MANIFEST_LIMITS: Limits = Limits {
    step: Duration::from_secs(10),
    total: Duration::from_secs(20),
};
const SETUP_LIMITS: Limits = Limits {
    step: Duration::from_secs(20),
    total: Duration::from_secs(30 * 60),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadError {
    /// 無法連線、逾時或傳輸中斷。
    Network(u32),
    /// 200 和轉址以外的狀態。
    Status(u32),
    /// 轉址到不允許的位置，或轉址太多次。
    Redirect,
    /// 內容比限制大，或安裝檔的 `Content-Length` 和 `update.json` 不同。
    Size,
    TimedOut,
    Cancelled,
    /// 無法寫入檔案。
    Disk,
    /// 找不到簽章，或簽章和內容沒有通過驗證。
    Verify(VerifyError),
}

/// 下載 `update.json` 和簽章，並驗證。傳回驗證的結果和兩個檔案的原始內容。
pub fn manifest(
    version: &str,
    current: &str,
    cancel: &AtomicBool,
) -> Result<Manifest, DownloadError> {
    manifest_with(&Target::production(), version, current, cancel)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub update: Update,
    pub json: Vec<u8>,
    pub sig: Vec<u8>,
}

/// 把安裝檔寫入 `file`，然後驗證大小和 SHA-256。`progress` 收到已經寫入的位元組數。
pub fn setup(
    update: &Update,
    file: &mut File,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), DownloadError> {
    setup_with(&Target::production(), update, file, cancel, progress)
}

/// 連線的目標和時間限制。正式的程式只使用 [`Target::production`]。
struct Target {
    host: String,
    port: u16,
    tls: bool,
    keys: Vec<PublicKey>,
    manifest: Limits,
    setup: Limits,
    local_redirect: bool,
}

impl Target {
    fn production() -> Self {
        #[cfg(update_test)]
        let (host, port, tls, local_redirect) = (
            "127.0.0.1".to_string(),
            env!("DEW_UPDATE_TEST_PORT_VALUE")
                .parse::<u16>()
                .unwrap_or(0),
            false,
            true,
        );
        #[cfg(not(update_test))]
        let (host, port, tls, local_redirect) = ("github.com".to_string(), 443, true, false);
        Self {
            host,
            port,
            tls,
            keys: verify::keys(),
            manifest: MANIFEST_LIMITS,
            setup: SETUP_LIMITS,
            local_redirect,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Manifest,
    Setup,
}

fn manifest_with(
    target: &Target,
    version: &str,
    current: &str,
    cancel: &AtomicBool,
) -> Result<Manifest, DownloadError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(DownloadError::Cancelled);
    }
    if !valid_version(version) {
        return Err(DownloadError::Verify(VerifyError::Version));
    }
    let sig = download_bytes(
        target,
        version,
        SIGNATURE_NAME,
        Purpose::Manifest,
        MAX_SIGNATURE,
        target.manifest,
        cancel,
    )?;
    let json = download_bytes(
        target,
        version,
        MANIFEST_NAME,
        Purpose::Manifest,
        MAX_MANIFEST,
        target.manifest,
        cancel,
    )?;
    let update = match verify::manifest(&target.keys, &json, &sig, version, current) {
        Ok(update) => update,
        Err(error) => return Err(cancelled(cancel, DownloadError::Verify(error))),
    };
    if cancel.load(Ordering::Relaxed) {
        return Err(DownloadError::Cancelled);
    }
    Ok(Manifest { update, json, sig })
}

fn setup_with(
    target: &Target,
    update: &Update,
    file: &mut File,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), DownloadError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(DownloadError::Cancelled);
    }
    if !valid_version(&update.version) {
        return Err(DownloadError::Verify(VerifyError::Version));
    }
    file.set_len(0)
        .map_err(|_| cancelled(cancel, DownloadError::Disk))?;
    file.seek(SeekFrom::Start(0))
        .map_err(|_| cancelled(cancel, DownloadError::Disk))?;
    let mut written = 0u64;
    let request = Request {
        target,
        version: &update.version,
        name: &update.file,
        purpose: Purpose::Setup,
        max: update.size,
        limits: target.setup,
        cancel,
    };
    fetch(&request, &mut |chunk| {
        if cancel.load(Ordering::Relaxed) {
            return Err(DownloadError::Cancelled);
        }
        file.write_all(chunk)
            .map_err(|_| cancelled(cancel, DownloadError::Disk))?;
        written += chunk.len() as u64;
        progress(written);
        if cancel.load(Ordering::Relaxed) {
            return Err(DownloadError::Cancelled);
        }
        Ok(())
    })?;
    if cancel.load(Ordering::Relaxed) {
        return Err(DownloadError::Cancelled);
    }
    // 沒有 `Content-Length` 時，只能以寫入的大小判斷傳輸有沒有中斷。
    if written < update.size {
        return Err(DownloadError::Network(0));
    }
    file.sync_all()
        .map_err(|_| cancelled(cancel, DownloadError::Disk))?;
    if cancel.load(Ordering::Relaxed) {
        return Err(DownloadError::Cancelled);
    }
    match verify::setup(update, file) {
        Ok(()) => {
            if cancel.load(Ordering::Relaxed) {
                Err(DownloadError::Cancelled)
            } else {
                Ok(())
            }
        }
        Err(error) => Err(cancelled(cancel, DownloadError::Verify(error))),
    }
}

fn valid_version(version: &str) -> bool {
    let tag = format!("v{version}");
    super::version_of(&tag) == Some(version)
}

fn cancelled(cancel: &AtomicBool, error: DownloadError) -> DownloadError {
    if cancel.load(Ordering::Relaxed) {
        DownloadError::Cancelled
    } else {
        error
    }
}

fn download_bytes(
    target: &Target,
    version: &str,
    name: &str,
    purpose: Purpose,
    max: u64,
    limits: Limits,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, DownloadError> {
    let mut bytes = Vec::new();
    let request = Request {
        target,
        version,
        name,
        purpose,
        max,
        limits,
        cancel,
    };
    fetch(&request, &mut |chunk| {
        bytes.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(bytes)
}

struct Request<'a> {
    target: &'a Target,
    version: &'a str,
    name: &'a str,
    purpose: Purpose,
    max: u64,
    limits: Limits,
    cancel: &'a AtomicBool,
}

fn fetch(
    request: &Request<'_>,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), DownloadError>,
) -> Result<(), DownloadError> {
    let Request {
        target,
        version,
        name,
        purpose,
        max,
        limits,
        cancel,
    } = *request;
    let start = Instant::now();
    let mut host = Host {
        name: target.host.clone(),
        port: target.port,
        tls: target.tls,
    };
    let mut path = format!("{REPOSITORY_PATH}/v{version}/{name}");
    let mut redirects = 0u32;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(DownloadError::Cancelled);
        }
        let remaining = limits.total.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return Err(DownloadError::TimedOut);
        }
        let step_capped = limits.step > remaining;
        let request_limits = Limits {
            step: limits.step.min(remaining),
            total: remaining,
        };
        struct State {
            outcome: Option<DownloadError>,
            redirect: Option<Option<String>>,
            /// 狀態是 200 的回應宣告的 `Content-Length`。
            length: Option<u64>,
            received: u64,
        }
        let state = std::cell::RefCell::new(State {
            outcome: None,
            redirect: None,
            length: None,
            received: 0,
        });
        let result = super::http::get(
            &host,
            &path,
            None,
            request_limits,
            &mut |head| {
                let mut state = state.borrow_mut();
                if cancel.load(Ordering::Relaxed) {
                    state.outcome = Some(DownloadError::Cancelled);
                    return false;
                }
                if is_redirect(head.status) {
                    state.redirect = Some(head.location.clone());
                    return false;
                }
                if head.status != 200 {
                    let error = if head.status == 404 && purpose == Purpose::Manifest {
                        DownloadError::Verify(VerifyError::Signature)
                    } else {
                        DownloadError::Status(head.status)
                    };
                    state.outcome = Some(error);
                    return false;
                }
                if let Some(length) = head.length
                    && (length > max || (purpose == Purpose::Setup && length != max))
                {
                    state.outcome = Some(DownloadError::Size);
                    return false;
                }
                state.length = head.length;
                true
            },
            &mut |chunk| {
                let mut state = state.borrow_mut();
                if cancel.load(Ordering::Relaxed) {
                    state.outcome = Some(DownloadError::Cancelled);
                    return false;
                }
                let Some(total) = state.received.checked_add(chunk.len() as u64) else {
                    state.outcome = Some(DownloadError::Size);
                    return false;
                };
                if total > max {
                    state.outcome = Some(DownloadError::Size);
                    return false;
                }
                match sink(chunk) {
                    Ok(()) => {
                        state.received = total;
                        if cancel.load(Ordering::Relaxed) {
                            state.outcome = Some(DownloadError::Cancelled);
                            return false;
                        }
                        true
                    }
                    Err(error) => {
                        state.outcome = Some(cancelled(cancel, error));
                        false
                    }
                }
            },
        );
        if cancel.load(Ordering::Relaxed) {
            return Err(DownloadError::Cancelled);
        }
        let state = state.into_inner();
        if let Some(error) = state.outcome {
            return Err(error);
        }
        let redirect = state.redirect;
        match result {
            Ok(()) => {
                if let Some(location) = redirect {
                    let Some(location) = location else {
                        return Err(DownloadError::Redirect);
                    };
                    if redirects >= MAX_REDIRECTS {
                        return Err(DownloadError::Redirect);
                    }
                    if target.local_redirect {
                        let Some(next) = local_redirect(&location, target) else {
                            return Err(DownloadError::Redirect);
                        };
                        path = next;
                    } else {
                        let Some((name, next)) = github_redirect(&location) else {
                            return Err(DownloadError::Redirect);
                        };
                        host = Host {
                            name,
                            port: 443,
                            tls: true,
                        };
                        path = next;
                    }
                    redirects += 1;
                    continue;
                }
                // 伺服器提早關閉連線時，WinHTTP 不一定傳回錯誤。
                if state.length.is_some_and(|length| state.received < length) {
                    return Err(DownloadError::Network(0));
                }
                return Ok(());
            }
            Err(HttpError::Stopped) => return Err(DownloadError::Network(0)),
            Err(HttpError::TimedOut) => {
                return Err(cancelled(cancel, DownloadError::TimedOut));
            }
            Err(HttpError::Network(code)) => {
                if cancel.load(Ordering::Relaxed) {
                    return Err(DownloadError::Cancelled);
                }
                if start.elapsed() >= limits.total || (step_capped && code == 12002) {
                    return Err(DownloadError::TimedOut);
                }
                return Err(DownloadError::Network(code));
            }
        }
    }
}

fn is_redirect(status: u32) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn check_url(url: &str) -> Option<&str> {
    if url.is_empty() || url.len() > MAX_URL {
        return None;
    }
    if !url.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return None;
    }
    if url.bytes().any(|b| b == b'\\' || b == b'#') {
        return None;
    }
    Some(url)
}

fn strip_scheme<'a>(url: &'a str, scheme: &str) -> Option<&'a str> {
    let prefix = url.get(..scheme.len())?;
    if !prefix.eq_ignore_ascii_case(scheme) {
        return None;
    }
    url.get(scheme.len()..)
}

/// 解析 GitHub 的轉址網址，傳回小寫的主機和保留查詢字串的路徑。
fn github_redirect(url: &str) -> Option<(String, String)> {
    let url = check_url(url)?;
    let rest = strip_scheme(url, "https://")?;
    let slash = rest.find('/')?;
    let authority = &rest[..slash];
    if authority.is_empty()
        || authority.contains(':')
        || authority.contains('@')
        || !authority
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        || authority.split('.').any(str::is_empty)
    {
        return None;
    }
    let host = authority.to_ascii_lowercase();
    let prefix = host.strip_suffix(".githubusercontent.com")?;
    if prefix.is_empty() {
        return None;
    }
    Some((host, rest[slash..].to_string()))
}

/// 測試時允許轉到和目標相同的主機和連接埠。
fn local_redirect(url: &str, target: &Target) -> Option<String> {
    let url = check_url(url)?;
    let scheme = if target.tls { "https://" } else { "http://" };
    let rest = strip_scheme(url, scheme)?;
    let slash = rest.find('/')?;
    let authority = &rest[..slash];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = authority.rsplit_once(':')?;
    if host.contains(':') || !host.eq_ignore_ascii_case(&target.host) {
        return None;
    }
    if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port: u16 = port.parse().ok()?;
    if port != target.port {
        return None;
    }
    Some(rest[slash..].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Read;
    use std::net::{TcpListener, TcpStream};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};

    const TESTDATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/update");

    fn test_file(name: &str) -> Vec<u8> {
        fs::read(format!("{TESTDATA}/{name}")).unwrap()
    }

    fn test_update() -> Update {
        Update {
            version: "9.8.7".to_string(),
            file: "Dew-9.8.7-setup.exe".to_string(),
            size: 10,
            sha256: [
                0xb3, 0x50, 0x6f, 0xfc, 0xe8, 0x8b, 0x0e, 0x3f, 0x33, 0x78, 0x3b, 0x93, 0x4e, 0xdf,
                0xf5, 0x73, 0xfa, 0xd8, 0x72, 0xdd, 0xaf, 0xf7, 0xae, 0x1a, 0x3d, 0xd0, 0xfe, 0x66,
                0x6c, 0x50, 0x23, 0xbe,
            ],
        }
    }

    fn local(port: u16) -> Target {
        Target {
            host: "127.0.0.1".to_string(),
            port,
            tls: false,
            // 測試資料的簽章只能用測試公鑰驗證。一般的 `cargo test` 內嵌的是正式公鑰，
            // 所以直接讀取測試用的公鑰清單。
            keys: verify::parse_keys(&String::from_utf8(test_file("keys.txt")).unwrap()).unwrap(),
            manifest: Limits {
                step: Duration::from_secs(1),
                total: Duration::from_secs(5),
            },
            setup: Limits {
                step: Duration::from_secs(1),
                total: Duration::from_secs(5),
            },
            local_redirect: true,
        }
    }

    fn read_head(stream: &mut TcpStream) -> String {
        let mut bytes = Vec::new();
        let mut buf = [0u8; 1024];
        loop {
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&buf[..n]);
            if bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn path_of(head: &str) -> String {
        head.lines()
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .unwrap_or_default()
            .to_string()
    }

    fn check_no_cookie_or_auth(head: &str) {
        let lower = head.to_ascii_lowercase();
        let lines: Vec<&str> = lower.lines().map(str::trim).collect();
        assert!(
            !lines.iter().any(|line| line.starts_with("cookie:")),
            "送出了 Cookie：{head}"
        );
        assert!(
            !lines.iter().any(|line| line.starts_with("authorization:")),
            "送出了 Authorization：{head}"
        );
    }

    struct Server {
        port: u16,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<Vec<String>>>,
    }

    impl Server {
        fn start<F>(mut handler: F) -> Self
        where
            F: FnMut(usize, &str, TcpStream, u16) + Send + 'static,
        {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            listener.set_nonblocking(true).unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let stop_thread = stop.clone();
            let handle = thread::spawn(move || {
                let mut heads = Vec::new();
                let mut index = 0usize;
                while !stop_thread.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            stream.set_nonblocking(false).unwrap();
                            let head = read_head(&mut stream);
                            handler(index, &head, stream, port);
                            heads.push(head);
                            index += 1;
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(1));
                        }
                        Err(_) => break,
                    }
                }
                heads
            });
            Self {
                port,
                stop,
                handle: Some(handle),
            }
        }

        fn finish(mut self) -> Vec<String> {
            self.stop.store(true, Ordering::Relaxed);
            self.handle.take().unwrap().join().unwrap()
        }
    }

    fn send_with_length(
        stream: &mut TcpStream,
        status: &str,
        headers: &[(&str, &str)],
        length: usize,
        body: &[u8],
    ) {
        let mut text =
            format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n");
        for (name, value) in headers {
            text.push_str(&format!("{name}: {value}\r\n"));
        }
        text.push_str("\r\n");
        let _ = stream.write_all(text.as_bytes());
        let _ = stream.write_all(body);
    }

    fn send(stream: &mut TcpStream, status: &str, headers: &[(&str, &str)], body: &[u8]) {
        send_with_length(stream, status, headers, body.len(), body);
    }

    fn send_no_length(stream: &mut TcpStream, status: &str, body: &[u8]) {
        let text = format!("HTTP/1.1 {status}\r\nConnection: close\r\n\r\n");
        let _ = stream.write_all(text.as_bytes());
        let _ = stream.write_all(body);
    }

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    fn temp_path(tag: &str, data: &[u8]) -> PathBuf {
        let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "dew-download-test-{}-{tag}-{n}.bin",
            std::process::id()
        ));
        fs::write(&path, data).unwrap();
        path
    }

    fn silent_listener() -> (TcpListener, u16) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        (listener, port)
    }

    fn assert_no_connection(listener: &TcpListener) {
        match listener.accept() {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            other => panic!("有連線：{other:?}"),
        }
    }

    fn test_sig() -> Vec<u8> {
        test_file("main/update.json.sig")
    }

    fn test_json() -> Vec<u8> {
        test_file("main/update.json")
    }

    #[test]
    fn 完整下載_先轉址再取得內容() {
        let setup_bytes = test_file("Dew-9.8.7-setup.exe");
        let json_bytes = test_json();
        let sig_bytes = test_sig();
        let server = Server::start(move |_index, head, mut stream, port| {
            let path = path_of(head);
            if let Some(rest) = path.strip_prefix("/r/") {
                let body = if rest.ends_with("update.json.sig") {
                    sig_bytes.clone()
                } else if rest.ends_with("update.json") {
                    json_bytes.clone()
                } else {
                    setup_bytes.clone()
                };
                send(&mut stream, "200 OK", &[], &body);
            } else {
                let location = format!("http://127.0.0.1:{port}/r{path}");
                send(&mut stream, "302 Found", &[("Location", &location)], b"");
            }
        });
        let port = server.port;
        let cancel = AtomicBool::new(false);
        let result = manifest_with(&local(port), "9.8.7", "9.8.6", &cancel).unwrap();
        assert_eq!(result.update.version, "9.8.7");
        assert_eq!(result.json, test_json());
        assert_eq!(result.sig, test_sig());

        let path = temp_path("complete", b"old");
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let mut last = None;
        setup_with(&local(port), &result.update, &mut file, &cancel, &mut |n| {
            last = Some(n);
        })
        .unwrap();
        drop(file);
        assert_eq!(last, Some(10));
        assert_eq!(fs::read(&path).unwrap(), test_file("Dew-9.8.7-setup.exe"));
        let _ = fs::remove_file(&path);
        let heads = server.finish();
        assert_eq!(heads.len(), 6);
    }

    #[test]
    fn 要求的路徑和標頭() {
        let setup_bytes = test_file("Dew-9.8.7-setup.exe");
        let json_bytes = test_json();
        let sig_bytes = test_sig();
        let server = Server::start(move |_index, head, mut stream, _port| {
            let path = path_of(head);
            let body = if path.ends_with("update.json.sig") {
                sig_bytes.clone()
            } else if path.ends_with("update.json") {
                json_bytes.clone()
            } else {
                setup_bytes.clone()
            };
            send(&mut stream, "200 OK", &[], &body);
        });
        let port = server.port;
        let cancel = AtomicBool::new(false);
        let result = manifest_with(&local(port), "9.8.7", "9.8.6", &cancel).unwrap();
        let path = temp_path("paths", b"");
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        setup_with(
            &local(port),
            &result.update,
            &mut file,
            &cancel,
            &mut |_| {},
        )
        .unwrap();
        drop(file);
        let _ = fs::remove_file(&path);
        let heads = server.finish();
        let paths: Vec<String> = heads.iter().map(|head| path_of(head)).collect();
        assert_eq!(
            paths,
            vec![
                "/lx-kvn/Dew/releases/download/v9.8.7/update.json.sig".to_string(),
                "/lx-kvn/Dew/releases/download/v9.8.7/update.json".to_string(),
                "/lx-kvn/Dew/releases/download/v9.8.7/Dew-9.8.7-setup.exe".to_string(),
            ]
        );
        for head in &heads {
            check_no_cookie_or_auth(head);
        }
    }

    #[test]
    fn 轉址網址的規則() {
        for (url, host, path) in [
            (
                "https://release-assets.githubusercontent.com/a/b?x=1&y=%2F",
                "release-assets.githubusercontent.com",
                "/a/b?x=1&y=%2F",
            ),
            (
                "https://A.GitHubUserContent.COM/a",
                "a.githubusercontent.com",
                "/a",
            ),
            (
                "HTTPS://a.githubusercontent.com/a",
                "a.githubusercontent.com",
                "/a",
            ),
        ] {
            assert_eq!(
                github_redirect(url),
                Some((host.to_string(), path.to_string())),
                "{url}"
            );
        }
        let base = "https://a.githubusercontent.com/";
        let longest = format!("{base}{}", "a".repeat(8192 - base.len()));
        assert_eq!(longest.len(), 8192);
        assert!(github_redirect(&longest).is_some());
        let too_long = format!("{longest}a");
        let bad = [
            "http://a.githubusercontent.com/a".to_string(),
            "https://githubusercontent.com/a".to_string(),
            "https://evilgithubusercontent.com/a".to_string(),
            "https://a.githubusercontent.com.evil.test/a".to_string(),
            "https://a.githubusercontent.com@evil.test/a".to_string(),
            "https://a.githubusercontent.com:8443/a".to_string(),
            "https://evil.test/a.githubusercontent.com/".to_string(),
            "https://a..githubusercontent.com/a".to_string(),
            "https://.githubusercontent.com/a".to_string(),
            "//a.githubusercontent.com/a".to_string(),
            "/a".to_string(),
            "https://a.githubusercontent.com/a b".to_string(),
            "https://a.githubusercontent.com/a\nb".to_string(),
            "https://a.githubusercontent.com/a\x01b".to_string(),
            "https://a.githubusercontent.com/a\\b".to_string(),
            "https://a.githubusercontent.com/a#b".to_string(),
            "https://a.githubusercontent.com/é".to_string(),
            "https://a.githubusercontent.com".to_string(),
            too_long,
        ];
        for url in &bad {
            assert_eq!(github_redirect(url), None, "{url:?}");
        }
    }

    #[test]
    fn 本機轉址的規則() {
        let target = local(18080);
        assert_eq!(
            local_redirect("http://127.0.0.1:18080/a?x=1", &target),
            Some("/a?x=1".to_string())
        );
        for url in [
            "https://127.0.0.1:18080/a",
            "http://127.0.0.1:18081/a",
            "http://localhost:18080/a",
            "http://user@127.0.0.1:18080/a",
            "http://127.0.0.1:18080",
            "http://127.0.0.1/a",
            "//127.0.0.1:18080/a",
            "/a",
        ] {
            assert_eq!(local_redirect(url, &target), None, "{url}");
        }
    }

    #[test]
    fn 轉址到不允許的位置不連線() {
        let (other, other_port) = silent_listener();
        let server = Server::start(move |_index, _head, mut stream, _port| {
            let location = format!("http://127.0.0.1:{other_port}/evil");
            send(&mut stream, "302 Found", &[("Location", &location)], b"");
        });
        let path = temp_path("bad-redirect", b"old");
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let cancel = AtomicBool::new(false);
        let result = setup_with(
            &local(server.port),
            &test_update(),
            &mut file,
            &cancel,
            &mut |_| {},
        );
        drop(file);
        let _ = fs::remove_file(&path);
        assert_eq!(result, Err(DownloadError::Redirect));
        assert_no_connection(&other);
        let _ = server.finish();
    }

    fn run_redirect_chain(
        count: usize,
        status: &str,
    ) -> (Result<(), DownloadError>, usize, Vec<u8>) {
        let setup_bytes = test_file("Dew-9.8.7-setup.exe");
        let status = status.to_string();
        let server = Server::start(move |index, _head, mut stream, port| {
            if index < count {
                let location = format!("http://127.0.0.1:{port}/hop{}", index + 1);
                send(&mut stream, &status, &[("Location", &location)], b"");
            } else {
                send(&mut stream, "200 OK", &[], &setup_bytes);
            }
        });
        let path = temp_path("chain", b"old");
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let cancel = AtomicBool::new(false);
        let result = setup_with(
            &local(server.port),
            &test_update(),
            &mut file,
            &cancel,
            &mut |_| {},
        );
        drop(file);
        let content = fs::read(&path).unwrap();
        let _ = fs::remove_file(&path);
        let heads = server.finish();
        (result, heads.len(), content)
    }

    #[test]
    fn 轉址三次之後成功() {
        let (result, count, content) = run_redirect_chain(3, "302 Found");
        assert_eq!(result, Ok(()));
        assert_eq!(count, 4);
        assert_eq!(content, test_file("Dew-9.8.7-setup.exe"));
    }

    #[test]
    fn 轉址四次傳回_redirect() {
        let (result, count, _) = run_redirect_chain(4, "302 Found");
        assert_eq!(result, Err(DownloadError::Redirect));
        assert_eq!(count, 4);
    }

    #[test]
    fn 各種轉址狀態() {
        for status in [
            "301 Moved Permanently",
            "302 Found",
            "303 See Other",
            "307 Temporary Redirect",
            "308 Permanent Redirect",
        ] {
            let (result, count, _) = run_redirect_chain(1, status);
            assert_eq!(result, Ok(()), "{status}");
            assert_eq!(count, 2, "{status}");
        }
    }

    #[test]
    fn 轉址沒有_location() {
        let server = Server::start(|_index, _head, mut stream, _port| {
            send(&mut stream, "302 Found", &[], b"");
        });
        let path = temp_path("no-location", b"old");
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let result = setup_with(
            &local(server.port),
            &test_update(),
            &mut file,
            &AtomicBool::new(false),
            &mut |_| {},
        );
        drop(file);
        let _ = fs::remove_file(&path);
        assert_eq!(result, Err(DownloadError::Redirect));
        let heads = server.finish();
        assert_eq!(heads.len(), 1);
    }

    #[test]
    fn 簽章_404_是_signature() {
        let server = Server::start(|_index, _head, mut stream, _port| {
            send(&mut stream, "404 Not Found", &[], b"not found");
        });
        let cancel = AtomicBool::new(false);
        let result = manifest_with(&local(server.port), "9.8.7", "9.8.6", &cancel);
        assert_eq!(result, Err(DownloadError::Verify(VerifyError::Signature)));
        let heads = server.finish();
        assert_eq!(heads.len(), 1);
        assert!(path_of(&heads[0]).ends_with("/update.json.sig"));
    }

    #[test]
    fn update_json_404_是_signature() {
        let sig = test_sig();
        let server = Server::start(move |_index, head, mut stream, _port| {
            if path_of(head).ends_with("update.json.sig") {
                send(&mut stream, "200 OK", &[], &sig);
            } else {
                send(&mut stream, "404 Not Found", &[], b"not found");
            }
        });
        let cancel = AtomicBool::new(false);
        let result = manifest_with(&local(server.port), "9.8.7", "9.8.6", &cancel);
        assert_eq!(result, Err(DownloadError::Verify(VerifyError::Signature)));
        let heads = server.finish();
        assert_eq!(heads.len(), 2);
        assert!(path_of(&heads[1]).ends_with("/update.json"));
    }

    #[test]
    fn 安裝檔的狀態錯誤() {
        for (status, expected) in [
            ("404 Not Found", DownloadError::Status(404)),
            ("500 Internal Server Error", DownloadError::Status(500)),
        ] {
            let server = Server::start(move |_index, _head, mut stream, _port| {
                send(&mut stream, status, &[], b"error");
            });
            let path = temp_path("setup-status", b"old");
            let mut file = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .unwrap();
            let result = setup_with(
                &local(server.port),
                &test_update(),
                &mut file,
                &AtomicBool::new(false),
                &mut |_| {},
            );
            drop(file);
            let _ = fs::remove_file(&path);
            assert_eq!(result, Err(expected), "{status}");
            let _ = server.finish();
        }
    }

    fn manifest_size_result(
        sig_len: usize,
        json_len: usize,
        with_length: bool,
    ) -> Result<Manifest, DownloadError> {
        let sig = vec![b'x'; sig_len];
        let json = vec![b'y'; json_len];
        let server = Server::start(move |index, _head, mut stream, _port| {
            let body = if index == 0 { &sig } else { &json };
            if with_length {
                send(&mut stream, "200 OK", &[], body);
            } else {
                send_no_length(&mut stream, "200 OK", body);
            }
        });
        let cancel = AtomicBool::new(false);
        let result = manifest_with(&local(server.port), "9.8.7", "9.8.6", &cancel);
        let _ = server.finish();
        result
    }

    #[test]
    fn 簽章和_update_json_的大小限制() {
        let sig_normal = test_sig().len();
        for with_length in [true, false] {
            let result = manifest_size_result(256, 2, with_length);
            assert_eq!(
                result,
                Err(DownloadError::Verify(VerifyError::Signature)),
                "簽章剛好 256，Content-Length 存在：{with_length}"
            );
            let result = manifest_size_result(257, 2, with_length);
            assert_eq!(
                result,
                Err(DownloadError::Size),
                "簽章 257，Content-Length 存在：{with_length}"
            );
            let result = manifest_size_result(sig_normal, 4096, with_length);
            assert_eq!(
                result,
                Err(DownloadError::Verify(VerifyError::Signature)),
                "update.json 剛好 4096，Content-Length 存在：{with_length}"
            );
            let result = manifest_size_result(sig_normal, 4097, with_length);
            assert_eq!(
                result,
                Err(DownloadError::Size),
                "update.json 4097，Content-Length 存在：{with_length}"
            );
        }
    }

    fn setup_result(body: &[u8], content_length: Option<usize>) -> Result<(), DownloadError> {
        let body = body.to_vec();
        let server = Server::start(
            move |_index, _head, mut stream, _port| match content_length {
                Some(length) => send_with_length(&mut stream, "200 OK", &[], length, &body),
                None => send_no_length(&mut stream, "200 OK", &body),
            },
        );
        let path = temp_path("setup-body", b"old data");
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let result = setup_with(
            &local(server.port),
            &test_update(),
            &mut file,
            &AtomicBool::new(false),
            &mut |_| {},
        );
        drop(file);
        let _ = fs::remove_file(&path);
        let _ = server.finish();
        result
    }

    #[test]
    fn 安裝檔的內容長度和大小() {
        let original = test_file("Dew-9.8.7-setup.exe");
        for length in [9, 11] {
            let result = setup_result(&original[..original.len().min(length)], Some(length));
            assert_eq!(
                result,
                Err(DownloadError::Size),
                "Content-Length 是 {length}"
            );
        }
        let mut more = original.clone();
        more.push(b'x');
        assert_eq!(setup_result(&more, None), Err(DownloadError::Size));
        assert_eq!(
            setup_result(&original[..5], Some(10)),
            Err(DownloadError::Network(0))
        );
        assert_eq!(
            setup_result(&original[..5], None),
            Err(DownloadError::Network(0))
        );
        let mut changed = original.clone();
        changed[0] ^= 1;
        assert_eq!(
            setup_result(&changed, Some(10)),
            Err(DownloadError::Verify(VerifyError::File))
        );
    }

    #[test]
    fn 簽章和_update_json_提早中斷是_network() {
        for short in ["update.json.sig", "update.json"] {
            let server = Server::start(move |_index, head, mut stream, _port| {
                let path = path_of(head);
                let body = if path.ends_with("update.json.sig") {
                    test_sig()
                } else {
                    test_json()
                };
                let sent = if path.ends_with(short) {
                    body.len() / 2
                } else {
                    body.len()
                };
                send_with_length(&mut stream, "200 OK", &[], body.len(), &body[..sent]);
            });
            let cancel = AtomicBool::new(false);
            let result = manifest_with(&local(server.port), "9.8.7", "9.8.6", &cancel);
            let _ = server.finish();
            assert_eq!(result, Err(DownloadError::Network(0)), "{short}");
        }
    }

    #[test]
    fn 中斷時已經取消是_cancelled() {
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_server = cancel.clone();
        let server = Server::start(move |_index, _head, mut stream, _port| {
            cancel_server.store(true, Ordering::Relaxed);
            send_with_length(&mut stream, "200 OK", &[], 10, b"01234");
        });
        let path = temp_path("short-cancel", b"old");
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let result = setup_with(
            &local(server.port),
            &test_update(),
            &mut file,
            &cancel,
            &mut |_| {},
        );
        drop(file);
        let _ = fs::remove_file(&path);
        let _ = server.finish();
        assert_eq!(result, Err(DownloadError::Cancelled));
    }

    #[test]
    fn 簽章不符合時不繼續下載安裝檔() {
        let run = |sig: Vec<u8>| {
            let json = test_json();
            let server = Server::start(move |_index, head, mut stream, _port| {
                let path = path_of(head);
                if path.ends_with("update.json.sig") {
                    send(&mut stream, "200 OK", &[], &sig);
                } else if path.ends_with("update.json") {
                    send(&mut stream, "200 OK", &[], &json);
                } else {
                    send(&mut stream, "500 Internal Server Error", &[], b"");
                }
            });
            let cancel = AtomicBool::new(false);
            let result = manifest_with(&local(server.port), "9.8.7", "9.8.6", &cancel);
            (result, server.finish())
        };
        // 先確認沒有修改的簽章可以通過，下面的失敗才能確定是簽章造成的。
        let mut sig = test_sig();
        let (result, _) = run(sig.clone());
        assert!(result.is_ok(), "{result:?}");
        let pos = sig.iter().position(|b| *b == b' ').unwrap() + 2;
        sig[pos] = if sig[pos] == b'A' { b'B' } else { b'A' };
        let (result, heads) = run(sig);
        assert_eq!(result, Err(DownloadError::Verify(VerifyError::Signature)));
        assert_eq!(heads.len(), 2);
        assert!(path_of(&heads[0]).ends_with("/update.json.sig"));
        assert!(path_of(&heads[1]).ends_with("/update.json"));
        assert!(
            heads
                .iter()
                .all(|head| !path_of(head).ends_with("Dew-9.8.7-setup.exe"))
        );
    }

    #[test]
    fn 開始之前已經取消時沒有連線() {
        let (listener, port) = silent_listener();
        let cancel = AtomicBool::new(true);
        let target = local(port);
        assert_eq!(
            manifest_with(&target, "9.8.7", "9.8.6", &cancel),
            Err(DownloadError::Cancelled)
        );
        assert_no_connection(&listener);
        let path = temp_path("cancelled", b"old");
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        assert_eq!(
            setup_with(&target, &test_update(), &mut file, &cancel, &mut |_| {}),
            Err(DownloadError::Cancelled)
        );
        drop(file);
        let _ = fs::remove_file(&path);
        assert_no_connection(&listener);
    }

    #[test]
    fn 下載到一半取消時很快傳回() {
        let (started_tx, started_rx) = mpsc::channel();
        let server = Server::start(move |_index, _head, mut stream, _port| {
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\n");
            for _ in 0..200 {
                if stream.write_all(b"x").is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_thread = cancel.clone();
        let waiter = thread::spawn(move || {
            let _ = started_rx.recv_timeout(Duration::from_secs(2));
            cancel_thread.store(true, Ordering::Relaxed);
        });
        let update = Update {
            size: 1000,
            sha256: [0; 32],
            ..test_update()
        };
        let path = temp_path("mid-cancel", b"old");
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let start = Instant::now();
        let result = setup_with(
            &local(server.port),
            &update,
            &mut file,
            cancel.as_ref(),
            &mut |n| {
                if n > 0 {
                    let _ = started_tx.send(());
                }
            },
        );
        let elapsed = start.elapsed();
        drop(file);
        let _ = fs::remove_file(&path);
        waiter.join().unwrap();
        assert_eq!(result, Err(DownloadError::Cancelled));
        assert!(elapsed < Duration::from_secs(2), "花了 {elapsed:?}");
        let _ = server.finish();
    }

    #[test]
    fn 每次只傳少量資料超過整體限制時傳回_timedout() {
        let server = Server::start(|_index, _head, mut stream, _port| {
            if stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 256\r\nConnection: close\r\n\r\n")
                .is_err()
            {
                return;
            }
            for _ in 0..30 {
                if stream.write_all(b"x").is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        });
        let mut target = local(server.port);
        target.manifest = Limits {
            step: Duration::from_millis(200),
            total: Duration::from_millis(300),
        };
        let cancel = AtomicBool::new(false);
        let result = manifest_with(&target, "9.8.7", "9.8.6", &cancel);
        assert_eq!(result, Err(DownloadError::TimedOut));
        let _ = server.finish();
    }

    #[test]
    fn 轉址用掉的時間算在整體限制內() {
        let server = Server::start(|index, _head, mut stream, port| {
            if index == 0 {
                thread::sleep(Duration::from_millis(220));
                let location = format!("http://127.0.0.1:{port}/next");
                send(&mut stream, "302 Found", &[("Location", &location)], b"");
            } else {
                thread::sleep(Duration::from_millis(350));
                send(&mut stream, "200 OK", &[], b"body");
            }
        });
        let mut target = local(server.port);
        target.manifest = Limits {
            step: Duration::from_millis(1000),
            total: Duration::from_millis(400),
        };
        let cancel = AtomicBool::new(false);
        let result = manifest_with(&target, "9.8.7", "9.8.6", &cancel);
        assert_eq!(result, Err(DownloadError::TimedOut));
        let _ = server.finish();
    }

    #[test]
    fn 唯讀的檔案傳回_disk() {
        let path = temp_path("readonly", b"old");
        let mut file = fs::File::open(&path).unwrap();
        let result = setup_with(
            &local(1),
            &test_update(),
            &mut file,
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert_eq!(result, Err(DownloadError::Disk));
        drop(file);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn 不正確的版本不連線() {
        let (listener, port) = silent_listener();
        let target = local(port);
        let cancel = AtomicBool::new(false);
        for version in ["9.8", "../x", "v9.8.7", "9.8.7 ", ""] {
            assert_eq!(
                manifest_with(&target, version, "9.8.6", &cancel),
                Err(DownloadError::Verify(VerifyError::Version)),
                "{version:?}"
            );
            assert_no_connection(&listener);
        }
        let update = Update {
            version: "9.8".to_string(),
            ..test_update()
        };
        let path = temp_path("bad-version", b"old");
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        assert_eq!(
            setup_with(&target, &update, &mut file, &cancel, &mut |_| {}),
            Err(DownloadError::Verify(VerifyError::Version))
        );
        drop(file);
        let _ = fs::remove_file(&path);
        assert_no_connection(&listener);
    }
}
