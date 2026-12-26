//! 無訊息模式的記錄檔（ADR-0019 第 9 節）。
//!
//! 記錄檔可能由有系統管理員權限的行程寫入，而且會取代既有的內容。因此開啟時不清空，
//! 以同一個 handle 確認開到的是預期路徑上的一般檔案之後才清空。
//!
//! 寫不出記錄檔時繼續執行，不影響結束代碼，所以這裡的函式都不傳回錯誤。

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
    GetFileInformationByHandle,
};

use super::args::Job;
use super::code::Code;
use crate::env::Env;
use crate::ops::remove::{final_path, to_io};
use crate::product::{LOGS_DIR_NAME, PRODUCT_NAME};
use crate::roots::opened_matches;
use crate::secure;

/// 一次執行的記錄檔。開啟或寫入失敗之後不再寫入任何內容。
pub struct Log {
    file: Option<File>,
}

impl Log {
    /// 開啟並清空記錄檔，寫入第一行。失敗時回傳不寫入任何內容的 `Log`。
    ///
    /// 所有使用者範圍但沒有系統管理員權限時，呼叫的人要傳入目前使用者的 `env`。
    pub fn open(env: &Env, app_id: &str, job: Job) -> Log {
        let mut log = Log {
            file: open_file(env, app_id, job).ok(),
        };
        let version = env!("CARGO_PKG_VERSION");
        let job = job_name(job);
        log.line(&format!("{PRODUCT_NAME} {version} {job} {app_id}"));
        log
    }

    /// 寫入一行，前面加上目前的 UTC 時間。`text` 裡的換行字元改成空格。
    pub fn line(&mut self, text: &str) {
        let Some(file) = self.file.as_mut() else {
            return;
        };
        // 系統時間早於 1970 年時當成 1970 年。
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let line = format!("{} {}\r\n", utc_text(secs), text.replace(['\r', '\n'], " "));
        if file
            .write_all(line.as_bytes())
            .and_then(|()| file.flush())
            .is_err()
        {
            self.file = None;
        }
    }

    /// 寫入最後一行。
    pub fn finish(mut self, code: Code) {
        self.line(&format!("Exit code: {}", code.value()));
    }
}

fn job_name(job: Job) -> &'static str {
    match job {
        Job::Install => "install",
        Job::Uninstall => "uninstall",
    }
}

/// 建立記錄檔的資料夾，開啟記錄檔並清空。
fn open_file(env: &Env, app_id: &str, job: Job) -> io::Result<File> {
    // App ID 只能是英數字，避免組出記錄檔資料夾以外的路徑。
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "App ID 只能是英數字",
        ));
    }
    let logs = env.data_dir.join(LOGS_DIR_NAME);
    // 正式的整台電腦範圍在這裡建立資料夾、檢查擁有者並設定權限。測試環境和目前使用者範圍
    // 不設定權限，資料夾由下面建立。
    secure::create_logs(env)?;
    fs::create_dir_all(&env.data_dir)?;
    check_dir(&env.data_dir)?;
    match fs::create_dir(&logs) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    check_dir(&logs)?;
    open_and_clear(&logs.join(format!("{app_id}-{}.log", job_name(job))))
}

/// `dir` 必須是資料夾，而且不是重新導向點。
fn check_dir(dir: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(dir)?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 || !meta.is_dir() {
        return Err(io::Error::other("記錄檔的資料夾不是一般的資料夾"));
    }
    Ok(())
}

/// 開啟記錄檔。確認開到的是只有一個硬連結的一般檔案，而且實際開啟的路徑就是 `path`，
/// 之後才清空。
///
/// 一般權限的程式可能先在這個位置建立指向其他檔案的硬連結或重新導向點，
/// 讓有系統管理員權限的行程清空那個檔案。資料夾也可能在檢查之後、開啟之前被換成 junction。
/// 以系統管理員權限安裝給目前使用者時，一般權限的程式可以修改這個資料夾。
///
/// 資料夾被換掉而且目的地沒有同名檔案時，開啟的動作會在那裡建立一個空檔案。
/// 這個函式不寫入也不刪除它。
fn open_and_clear(path: &Path) -> io::Result<File> {
    // 不存在時建立。開啟時不清空，也不跟隨重新導向點。其他程式只能讀取。
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: handle 在 file 存活期間有效；info 是本地變數。
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
        .map_err(to_io)?;
    let not_a_file =
        FILE_ATTRIBUTE_DIRECTORY.0 | FILE_ATTRIBUTE_DEVICE.0 | FILE_ATTRIBUTE_REPARSE_POINT.0;
    if info.dwFileAttributes & not_a_file != 0 || info.nNumberOfLinks != 1 {
        return Err(io::Error::other("記錄檔的位置不是一般的檔案"));
    }
    if !opened_matches(path, &final_path(HANDLE(file.as_raw_handle()))?) {
        return Err(io::Error::other("實際開啟的路徑不是記錄檔的路徑"));
    }
    file.set_len(0)?;
    Ok(file)
}

/// 把 1970-01-01T00:00:00Z 起算的秒數轉成 `2026-12-27T08:30:05Z` 這樣的文字。
fn utc_text(secs: u64) -> String {
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // 把起點移到 0000-03-01，閏日就落在每一年的最後一天。格里曆每 400 年重複一次，共 146097 天。
    let shifted = days + 719_468;
    let (era, day_of_era) = (shifted / 146_097, shifted % 146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // 以 3 月為第 0 個月。
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::process::Command;

    use super::*;
    use crate::env::testing::TestEnv;

    const APP: &str = "0123456789abcdef0123456789abcdef";

    fn log_path(env: &Env, job: Job) -> PathBuf {
        env.data_dir
            .join(LOGS_DIR_NAME)
            .join(format!("{APP}-{}.log", job_name(job)))
    }

    /// 檢查每一行的時間格式和結尾，回傳時間之後的內容。
    fn contents(path: &Path) -> Vec<String> {
        let text = fs::read_to_string(path).unwrap();
        let body = text.strip_suffix("\r\n").expect("結尾不是 CRLF");
        body.split("\r\n")
            .map(|line| {
                assert!(!line.contains(['\r', '\n']), "{line:?}");
                let (time, rest) = line.split_once(' ').unwrap();
                let shape: String = time
                    .chars()
                    .map(|c| if c.is_ascii_digit() { '0' } else { c })
                    .collect();
                assert_eq!(shape, "0000-00-00T00:00:00Z", "{line:?}");
                rest.to_string()
            })
            .collect()
    }

    fn first_line(job: &str) -> String {
        format!("{PRODUCT_NAME} {} {job} {APP}", env!("CARGO_PKG_VERSION"))
    }

    /// 用 `mklink /J` 建 junction，只指向測試自己的暫存資料夾。
    fn junction(link: &Path, target: &Path) {
        let out = Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(link)
            .arg(target)
            .output()
            .expect("執行 mklink 失敗");
        assert!(out.status.success(), "mklink 失敗：{out:?}");
    }

    #[test]
    fn 時間轉換() {
        for (secs, expected) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_399, "2000-02-28T23:59:59Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_709_209_805, "2024-02-29T12:30:05Z"),
            (1_709_251_200, "2024-03-01T00:00:00Z"),
            (1_798_761_599, "2026-12-31T23:59:59Z"),
            (1_798_761_600, "2027-01-01T00:00:00Z"),
            // 2100 年不是閏年。
            (4_107_542_400, "2100-03-01T00:00:00Z"),
        ] {
            assert_eq!(utc_text(secs), expected, "{secs}");
        }
    }

    #[test]
    fn 第一行_內容和最後一行() {
        let t = TestEnv::new();
        let mut log = Log::open(&t.env, APP, Job::Install);
        log.line("hello");
        log.finish(Code::NewerInstalled);
        assert_eq!(
            contents(&log_path(&t.env, Job::Install)),
            [
                first_line("install"),
                "hello".into(),
                "Exit code: 12".into()
            ]
        );
    }

    #[test]
    fn 第二次開啟取代前一次的內容() {
        let t = TestEnv::new();
        let mut log = Log::open(&t.env, APP, Job::Install);
        log.line(&"x".repeat(1000));
        log.finish(Code::Failed);
        Log::open(&t.env, APP, Job::Install).finish(Code::Done);
        assert_eq!(
            contents(&log_path(&t.env, Job::Install)),
            [first_line("install"), "Exit code: 0".into()]
        );
    }

    #[test]
    fn 安裝和解除安裝使用不同的檔案() {
        let t = TestEnv::new();
        Log::open(&t.env, APP, Job::Install).finish(Code::Done);
        Log::open(&t.env, APP, Job::Uninstall).finish(Code::Incomplete);
        assert_eq!(
            contents(&log_path(&t.env, Job::Install)),
            [first_line("install"), "Exit code: 0".into()]
        );
        assert_eq!(
            contents(&log_path(&t.env, Job::Uninstall)),
            [first_line("uninstall"), "Exit code: 20".into()]
        );
    }

    #[test]
    fn data_dir_不存在時建立() {
        let t = TestEnv::new();
        assert!(!t.env.data_dir.exists());
        Log::open(&t.env, APP, Job::Install).finish(Code::Done);
        assert!(log_path(&t.env, Job::Install).is_file());
    }

    #[test]
    fn 開啟期間其他程式只能讀取() {
        let t = TestEnv::new();
        let path = log_path(&t.env, Job::Install);
        let log = Log::open(&t.env, APP, Job::Install);
        assert_eq!(contents(&path), [first_line("install")]);
        assert!(OpenOptions::new().append(true).open(&path).is_err());
        assert!(fs::remove_file(&path).is_err());
        log.finish(Code::Done);
    }

    #[test]
    fn 硬連結不寫入() {
        let t = TestEnv::new();
        let other = t.root.join("other.txt");
        fs::write(&other, b"keep").unwrap();
        fs::create_dir_all(t.env.data_dir.join(LOGS_DIR_NAME)).unwrap();
        let path = log_path(&t.env, Job::Install);
        fs::hard_link(&other, &path).unwrap();
        let mut log = Log::open(&t.env, APP, Job::Install);
        assert!(log.file.is_none());
        log.line("x");
        log.finish(Code::Done);
        assert_eq!(fs::read(&other).unwrap(), b"keep");
        assert_eq!(fs::read(&path).unwrap(), b"keep");
    }

    #[test]
    fn logs_是_junction_不寫入() {
        let t = TestEnv::new();
        let target = t.root.join("elsewhere");
        fs::create_dir(&target).unwrap();
        fs::create_dir_all(&t.env.data_dir).unwrap();
        let logs = t.env.data_dir.join(LOGS_DIR_NAME);
        junction(&logs, &target);
        Log::open(&t.env, APP, Job::Install).finish(Code::Done);
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        fs::remove_dir(&logs).unwrap();
    }

    #[test]
    fn 路徑經過_junction_不清空() {
        let t = TestEnv::new();
        let target = t.root.join("elsewhere");
        fs::create_dir(&target).unwrap();
        let victim = target.join("a.log");
        fs::write(&victim, b"keep").unwrap();
        let link = t.root.join("link");
        junction(&link, &target);
        assert!(open_and_clear(&link.join("a.log")).is_err());
        assert_eq!(fs::read(&victim).unwrap(), b"keep");
        // 不經過 junction 時可以開啟，確認上面的錯誤來自路徑不符。
        assert!(open_and_clear(&victim).is_ok());
        fs::remove_dir(&link).unwrap();
    }

    #[test]
    fn data_dir_是_junction_不建立任何東西() {
        let t = TestEnv::new();
        let target = t.root.join("elsewhere");
        fs::create_dir(&target).unwrap();
        fs::create_dir_all(t.env.data_dir.parent().unwrap()).unwrap();
        junction(&t.env.data_dir, &target);
        Log::open(&t.env, APP, Job::Install).finish(Code::Done);
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        fs::remove_dir(&t.env.data_dir).unwrap();
    }

    #[test]
    fn 記錄檔的位置是資料夾() {
        let t = TestEnv::new();
        let path = log_path(&t.env, Job::Install);
        fs::create_dir_all(&path).unwrap();
        let mut log = Log::open(&t.env, APP, Job::Install);
        assert!(log.file.is_none());
        log.line("x");
        log.finish(Code::Done);
        assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
    }

    #[test]
    fn 內容含有換行只產生一行() {
        let t = TestEnv::new();
        let mut log = Log::open(&t.env, APP, Job::Install);
        log.line("a\r\nb\nc\rd");
        drop(log);
        assert_eq!(
            contents(&log_path(&t.env, Job::Install)),
            [first_line("install"), "a  b c d".into()]
        );
    }

    #[test]
    fn app_id_不合法時不建立任何東西() {
        let t = TestEnv::new();
        for bad in ["", r"..\x", r"a\b", "a.b", "a/b"] {
            let log = Log::open(&t.env, bad, Job::Install);
            assert!(log.file.is_none(), "{bad:?}");
            log.finish(Code::Done);
        }
        assert!(!t.env.data_dir.exists());
    }
}
