//! 查詢 GitHub 的發布清單，檢查有沒有新版本。

mod download;
mod flow;
mod folder;
mod http;
mod installed;
mod updater;
mod verify;

use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use payload::version::{VersionOrder, compare};
use serde_json::Value;
#[cfg(test)]
use ui::product::PRODUCT_NAME;

pub use flow::{Control, Event, Failure, Remedy, start};
use folder::{Cleaned, FolderError, Place};
pub use installed::Scope;
pub use updater::{Outcome, RunArgs, RunCommand, UPDATE_RESULT, run, run_command};

const CLEAN_INTERVAL: Duration = Duration::from_millis(200);
const CLEAN_LIMIT: Duration = Duration::from_secs(10);

/// 目前的 Dew 可以直接安裝更新時傳回安裝範圍。沒有內嵌公鑰，或不是由安裝檔安裝時
/// 是 `None`。
pub fn can_install() -> Option<Scope> {
    if verify::keys().is_empty() {
        return None;
    }
    installed::scope()
}

/// 在背景執行緒清除上次的更新資料夾。`retry` 用於剛由更新程式重新開啟的情況，
/// 更新程式的檔案在它結束之前無法刪除。所有錯誤都忽略，下次開啟時會再處理。
pub fn clean_up(retry: bool) {
    // 無法建立執行緒時，同樣留到下次開啟時處理。
    let _ = thread::Builder::new().spawn(move || {
        if let Some(place) = Place::for_user() {
            clean_place(&place, retry);
        }
    });
}

fn clean_place(place: &Place, retry: bool) {
    let start = std::time::Instant::now();
    loop {
        let again = matches!(place.clean(), Ok(Cleaned::Busy) | Err(FolderError::Io(_)));
        if !(retry && again) || start.elapsed() >= CLEAN_LIMIT {
            return;
        }
        thread::sleep(CLEAN_INTERVAL);
    }
}

#[cfg(not(update_test))]
const HOST: &str = "api.github.com";
#[cfg(not(update_test))]
const PORT: u16 = 443;
const PATH: &str = "/repos/lx-kvn/Dew/releases?per_page=30";
const MAX_BODY: usize = 1024 * 1024;
const STEP: Duration = Duration::from_secs(5);
const TOTAL: Duration = Duration::from_secs(10);
const WAIT: Duration = Duration::from_secs(12);

/// 檢查的結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checked {
    /// 目前的版本已經是最新，或比發布的版本更新。
    Latest,
    /// 可以下載的新版本，內容不含開頭的 `v`。
    Newer(String),
}

/// 檢查失敗的原因。畫面不顯示細節，只用於測試和除錯。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckError {
    /// 無法連線、逾時或傳輸中斷，內容是 Windows 的錯誤代碼。
    Network(u32),
    /// 200 以外的狀態。
    Status(u32),
    TooLarge,
    /// 超過整體的時間限制。
    TimedOut,
    /// 內容不是預期的格式，或清單中沒有可以使用的版本。
    BadResponse,
}

/// 連線的目標和時間限制。正式的程式只使用 [`Target::github`]。
struct Target {
    host: String,
    port: u16,
    path: String,
    tls: bool,
    step: Duration,
    total: Duration,
}

impl Target {
    fn github() -> Self {
        #[cfg(update_test)]
        let (host, port, tls) = (
            "127.0.0.1".into(),
            env!("DEW_UPDATE_TEST_PORT_VALUE")
                .parse::<u16>()
                .unwrap_or(0),
            false,
        );
        #[cfg(not(update_test))]
        let (host, port, tls) = (HOST.into(), PORT, true);
        Self {
            host,
            port,
            path: PATH.into(),
            tls,
            step: STEP,
            total: TOTAL,
        }
    }
}

/// 查詢 GitHub，會等到有結果為止，最多約 12 秒。必須在背景執行緒呼叫。
pub fn check(current: &str) -> Result<Checked, CheckError> {
    let (tx, rx) = mpsc::channel();
    let target = Target::github();
    let current = current.to_string();
    let _worker = thread::Builder::new()
        .spawn(move || {
            let _ = tx.send(query(&target, &current));
        })
        .map_err(|_| CheckError::Network(0))?;
    match rx.recv_timeout(WAIT) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(CheckError::TimedOut),
        // 執行緒沒有送出結果就結束時，沒有 Windows 的錯誤代碼可以使用。
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(CheckError::Network(0)),
    }
}

/// 連線取得內容，再從內容中選出版本。
fn query(target: &Target, current: &str) -> Result<Checked, CheckError> {
    let body = fetch(target)?;
    pick(&body, current)
}

/// 送出要求並讀取回應內容。狀態不是 200 時不讀取內容。
fn fetch(target: &Target) -> Result<Vec<u8>, CheckError> {
    let host = http::Host {
        name: target.host.clone(),
        port: target.port,
        tls: target.tls,
    };
    let limits = http::Limits {
        step: target.step,
        total: target.total,
    };
    let mut status = None;
    let mut too_large = false;
    let mut body = Vec::new();
    let result = http::get(
        &host,
        &target.path,
        Some("application/vnd.github+json"),
        limits,
        &mut |head| {
            status = Some(head.status);
            head.status == 200
        },
        &mut |chunk| {
            if body.len().saturating_add(chunk.len()) > MAX_BODY {
                too_large = true;
                return false;
            }
            body.extend_from_slice(chunk);
            true
        },
    );
    match result {
        Ok(()) => {
            let Some(status) = status else {
                return Err(CheckError::Network(0));
            };
            if status != 200 {
                return Err(CheckError::Status(status));
            }
            Ok(body)
        }
        Err(http::HttpError::Network(code)) => Err(CheckError::Network(code)),
        Err(http::HttpError::TimedOut) => Err(CheckError::TimedOut),
        Err(http::HttpError::Stopped) if too_large => Err(CheckError::TooLarge),
        Err(http::HttpError::Stopped) => Err(CheckError::Network(0)),
    }
}

/// 從回應中選出最新的版本，再和 `current` 比較。不連線。
fn pick(body: &[u8], current: &str) -> Result<Checked, CheckError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| CheckError::BadResponse)?;
    let items = value.as_array().ok_or(CheckError::BadResponse)?;
    let mut latest: Option<&str> = None;
    for item in items {
        if item["draft"].as_bool() == Some(true) {
            continue;
        }
        let Some(tag) = item["tag_name"].as_str() else {
            continue;
        };
        let Some(version) = version_of(tag) else {
            continue;
        };
        match latest {
            None => latest = Some(version),
            Some(best) if compare(version, best) == VersionOrder::Newer => {
                latest = Some(version);
            }
            Some(_) => {}
        }
    }
    let Some(latest) = latest else {
        return Err(CheckError::BadResponse);
    };
    match compare(latest, current) {
        VersionOrder::Newer => Ok(Checked::Newer(latest.to_string())),
        _ => Ok(Checked::Latest),
    }
}

/// 標籤是 `v` 加上版本時傳回版本。
fn version_of(tag: &str) -> Option<&str> {
    let version = tag.strip_prefix('v')?;
    let (core, suffix) = match version.split_once('-') {
        Some((core, suffix)) => (core, Some(suffix)),
        None => (version, None),
    };
    let mut parts = core.split('.');
    for _ in 0..3 {
        let part = parts.next()?;
        if !(1..=6).contains(&part.len()) || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    if parts.next().is_some() {
        return None;
    }
    if let Some(suffix) = suffix
        && (!(1..=20).contains(&suffix.len())
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.'))
    {
        return None;
    }
    Some(version)
}

/// 給截圖和手測用：從檔案讀取發布清單，不連線。
pub fn check_file(path: &Path, current: &str) -> Result<Checked, CheckError> {
    let body = std::fs::read(path).map_err(|_| CheckError::Network(0))?;
    if body.len() > MAX_BODY {
        return Err(CheckError::TooLarge);
    }
    pick(&body, current)
}

/// 下載頁的網址。`version` 不符合 `version_of` 的格式時是 `None`。
pub fn download_url(version: &str) -> Option<String> {
    let tag = format!("v{version}");
    version_of(&tag)?;
    Some(format!(
        "https://github.com/lx-kvn/Dew/releases/tag/v{version}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread::JoinHandle;

    /// 暫存資料夾，離開範圍時清除。
    struct Temp(std::path::PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "dew-update-clean-test-{}-{name}",
                std::process::id()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn 清除時忙碌會重試到成功() {
        let temp = Temp::new("retry");
        let place = Place::at(&temp.0.join("Dew"));
        let folder = place.create().unwrap();
        let dir = temp.0.join("Dew").join("Update");
        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(600));
            drop(folder);
        });
        clean_place(&place, true);
        release.join().unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn 沒有要求重試時只嘗試一次() {
        let temp = Temp::new("once");
        let place = Place::at(&temp.0.join("Dew"));
        let folder = place.create().unwrap();
        let dir = temp.0.join("Dew").join("Update");
        let start = std::time::Instant::now();
        clean_place(&place, false);
        assert!(start.elapsed() < CLEAN_INTERVAL);
        drop(folder);
        assert!(dir.is_dir());
    }

    fn local(port: u16) -> Target {
        Target {
            host: "127.0.0.1".into(),
            port,
            path: "/".into(),
            tls: false,
            step: Duration::from_secs(5),
            total: Duration::from_secs(10),
        }
    }

    /// 讀出要求的標頭。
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

    /// 確認要求帶著預期的 User-Agent，而且沒有傳送 cookie 和帳號。
    fn check_request(head: &str) {
        let lower = head.to_ascii_lowercase();
        let expected = format!("user-agent: {PRODUCT_NAME}/{}", env!("CARGO_PKG_VERSION"))
            .to_ascii_lowercase();
        let lines: Vec<&str> = lower.lines().map(str::trim).collect();
        assert!(
            lines.iter().any(|line| *line == expected),
            "User-Agent 不正確：{head}"
        );
        assert!(
            !lines.iter().any(|line| line.starts_with("cookie:")),
            "送出了 Cookie：{head}"
        );
        assert!(
            !lines.iter().any(|line| line.starts_with("authorization:")),
            "送出了 Authorization：{head}"
        );
    }

    /// 只接受一次連線的本機伺服器。每一個測試都經由這裡確認要求內容。
    struct Server {
        port: u16,
        handle: JoinHandle<()>,
    }

    impl Server {
        fn start(handler: impl FnOnce(TcpStream) + Send + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let handle = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let head = read_head(&mut stream);
                check_request(&head);
                handler(stream);
            });
            Self { port, handle }
        }

        fn wait(self) {
            self.handle.join().unwrap();
        }
    }

    fn respond(mut stream: TcpStream, status: &str, body: &str) {
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body.as_bytes());
    }

    #[test]
    fn 版本標籤的格式() {
        for tag in [
            "v0.2.0",
            "v10.20.30",
            "v0.2.0-beta.1",
            "v999999.999999.999999",
            "v1.2.3-abcdefghij1234567890",
        ] {
            assert_eq!(version_of(tag), Some(&tag[1..]), "{tag}");
        }
        for tag in [
            "0.2.0",
            "v0.2",
            "v0.2.0.1",
            "v0.2.0-",
            "v0.2.0/../x",
            "v0.2.0 ",
            "v0.2.0-a_b",
            "V0.2.0",
            "v1234567.0.0",
            "v1.2.3-abcdefghij12345678901",
            "v０.２.０",
            "",
        ] {
            assert_eq!(version_of(tag), None, "{tag:?}");
        }
    }

    #[test]
    fn 選出最新的版本_不看順序() {
        let body = r#"[
            {"tag_name":"v0.9.0"},
            {"tag_name":"v0.10.0"},
            {"tag_name":"v0.2.0"},
            {"tag_name":"v0.10.0-beta.1"}
        ]"#;
        assert_eq!(
            pick(body.as_bytes(), "0.1.0"),
            Ok(Checked::Newer("0.10.0".into()))
        );
        let reversed = r#"[
            {"tag_name":"v0.2.0"},
            {"tag_name":"v0.10.0"},
            {"tag_name":"v0.9.0"}
        ]"#;
        assert_eq!(
            pick(reversed.as_bytes(), "0.1.0"),
            Ok(Checked::Newer("0.10.0".into()))
        );
    }

    #[test]
    fn 預先發布的版本也算() {
        let body = r#"[
            {"tag_name":"v0.1.0"},
            {"tag_name":"v0.2.0-beta.1","prerelease":true}
        ]"#;
        assert_eq!(
            pick(body.as_bytes(), "0.1.0"),
            Ok(Checked::Newer("0.2.0-beta.1".into()))
        );
    }

    #[test]
    fn 草稿和格式不符的標籤略過() {
        let body = r#"[
            {"tag_name":"v0.9.0","draft":true},
            {"tag_name":"nightly"},
            {"tag_name":"v0.2"},
            {"tag_name":5},
            {"draft":false},
            {"tag_name":"v0.2.0"}
        ]"#;
        assert_eq!(
            pick(body.as_bytes(), "0.1.0"),
            Ok(Checked::Newer("0.2.0".into()))
        );
    }

    #[test]
    fn 比較結果不明時略過後面的版本() {
        let body = r#"[
            {"tag_name":"v0.2.0-beta.1"},
            {"tag_name":"v0.2.0-beta.2"}
        ]"#;
        assert_eq!(
            pick(body.as_bytes(), "0.1.0"),
            Ok(Checked::Newer("0.2.0-beta.1".into()))
        );
    }

    #[test]
    fn 目前版本相同或較新時是最新() {
        let body = r#"[{"tag_name":"v0.2.0"}]"#;
        assert_eq!(pick(body.as_bytes(), "0.2.0"), Ok(Checked::Latest));
        assert_eq!(pick(body.as_bytes(), "0.3.0"), Ok(Checked::Latest));
        let pre = r#"[{"tag_name":"v0.2.0-beta.1"}]"#;
        assert_eq!(pick(pre.as_bytes(), "0.2.0"), Ok(Checked::Latest));
    }

    #[test]
    fn 沒有可以使用的版本是壞回應() {
        for body in [
            "[]",
            "{}",
            r#"[{"tag_name":"v0.2.0""#,
            r#"[{"tag_name":"nightly"},{"draft":true,"tag_name":"v0.9.0"}]"#,
        ] {
            assert_eq!(
                pick(body.as_bytes(), "0.1.0"),
                Err(CheckError::BadResponse),
                "{body}"
            );
        }
    }

    fn temp_path(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "dew-update-test-{}-{tag}-{n}.json",
            std::process::id()
        ))
    }

    #[test]
    fn 從檔案讀取發布清單() {
        let path = temp_path("ok");
        std::fs::write(&path, r#"[{"tag_name":"v0.2.0"}]"#).unwrap();
        assert_eq!(
            check_file(&path, "0.1.0"),
            Ok(Checked::Newer("0.2.0".into()))
        );
        assert_eq!(check_file(&path, "0.2.0"), Ok(Checked::Latest));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn 從檔案讀取時檔案不存在() {
        let path = temp_path("missing");
        let _ = std::fs::remove_file(&path);
        assert_eq!(check_file(&path, "0.1.0"), Err(CheckError::Network(0)));
    }

    #[test]
    fn 從檔案讀取時檔案太大() {
        let path = temp_path("large");
        std::fs::write(&path, vec![b'x'; MAX_BODY + 1]).unwrap();
        assert_eq!(check_file(&path, "0.1.0"), Err(CheckError::TooLarge));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn 下載頁的網址() {
        assert_eq!(
            download_url("0.2.0"),
            Some("https://github.com/lx-kvn/Dew/releases/tag/v0.2.0".into())
        );
        assert_eq!(
            download_url("0.2.0-beta.1"),
            Some("https://github.com/lx-kvn/Dew/releases/tag/v0.2.0-beta.1".into())
        );
        assert_eq!(download_url("../x"), None);
        assert_eq!(download_url("v0.2.0"), None);
    }

    #[test]
    fn 連線_狀態_200() {
        let server = Server::start(|stream| {
            respond(stream, "200 OK", r#"[{"tag_name":"v0.2.0","draft":false}]"#);
        });
        let result = query(&local(server.port), "0.1.0");
        server.wait();
        assert_eq!(result, Ok(Checked::Newer("0.2.0".into())));
    }

    #[test]
    fn 連線_狀態_404() {
        let server = Server::start(|stream| respond(stream, "404 Not Found", "not json"));
        let result = query(&local(server.port), "0.1.0");
        server.wait();
        assert_eq!(result, Err(CheckError::Status(404)));
    }

    #[test]
    fn 連線_狀態_302_不跟隨轉址() {
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        let target_port = target.local_addr().unwrap().port();
        target.set_nonblocking(true).unwrap();
        let server = Server::start(move |mut stream| {
            let head = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{target_port}/\r\nContent-Length: 0\r\n\r\n"
            );
            let _ = stream.write_all(head.as_bytes());
        });
        let result = query(&local(server.port), "0.1.0");
        server.wait();
        assert_eq!(result, Err(CheckError::Status(302)));
        match target.accept() {
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            other => panic!("有連線到轉址的目標：{other:?}"),
        }
    }

    #[test]
    fn 連線_回應超過上限() {
        let server = Server::start(|mut stream| {
            if stream
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
                .is_err()
            {
                return;
            }
            let chunk = [b'x'; 65536];
            for _ in 0..64 {
                if stream.write_all(&chunk).is_err() {
                    break;
                }
            }
        });
        let result = query(&local(server.port), "0.1.0");
        server.wait();
        assert_eq!(result, Err(CheckError::TooLarge));
    }

    #[test]
    fn 連線_傳到一半中斷() {
        let server = Server::start(|mut stream| {
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\nhalf",
            );
        });
        let result = query(&local(server.port), "0.1.0");
        server.wait();
        assert_eq!(result, Err(CheckError::BadResponse));
    }

    #[test]
    fn 連線_連線之後不回應() {
        let server = Server::start(|mut stream| {
            let mut buf = [0u8; 64];
            while matches!(stream.read(&mut buf), Ok(n) if n > 0) {}
        });
        let mut target = local(server.port);
        target.step = Duration::from_millis(500);
        target.total = Duration::from_millis(1000);
        let result = query(&target, "0.1.0");
        server.wait();
        assert_eq!(result, Err(CheckError::Network(12002)));
    }

    #[test]
    fn 連線_每次只傳少量資料超過整體限制() {
        let server = Server::start(|mut stream| {
            if stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n")
                .is_err()
            {
                return;
            }
            for _ in 0..20 {
                if stream.write_all(b"x").is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
        });
        let mut target = local(server.port);
        target.step = Duration::from_millis(500);
        target.total = Duration::from_millis(1000);
        let result = query(&target, "0.1.0");
        server.wait();
        assert_eq!(result, Err(CheckError::TimedOut));
    }
}
