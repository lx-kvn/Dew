//! 打包核心（任務單 030）：把來源資料夾和空殼 exe 組成安裝檔。
//!
//! 命令列和畫面共用這一份。`build` 先把整包寫到輸出旁邊的暫存檔，全部成功才改名蓋過去，
//! 失敗時不留寫一半的 exe，也不動原本存在的同名輸出檔。

mod config;
mod error;
mod icon;
mod id;
mod messages;
mod name;
pub mod picture;
mod res;
mod round;
mod scan;
mod stub;
pub mod texts;

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use payload::{FileEntry, FileType, InstallScope, Manifest};

pub use config::{BuildConfig, ConfigError};
pub use error::BuildError;
pub use id::{
    IdError, MAX_LEN as ID_MAX_LEN, MIN_LEN as ID_MIN_LEN, app_id_from, normalize_readable_id,
    suggest_readable_id,
};
pub use messages::{
    build_details, build_message, config_details, config_message, id_message, io_reason,
};
pub use name::{NameError, check_folder_name};
pub use name::{default_folder_name, folder_from_id, folder_from_name};
pub use payload::Aspect;
pub use scan::{Scan, ScanFile, default_output_name, exe_product_name, exe_version, scan};
pub use stub::Stub;

/// 進度回報的間隔：大約每讀／寫這麼多位元組報一次（每個檔案結束也會報）。
const REPORT_EVERY: u64 = 1 << 20;

/// 版本號能不能用來比較新舊（ADR-0013 第 8 點）。空的版本號回傳 `true`，那是別的錯誤。
pub fn version_is_comparable(version: &str) -> bool {
    let v = version.trim();
    v.is_empty() || payload::version::is_comparable(v)
}

/// 打包要用的資料。
#[derive(Clone, Debug)]
pub struct Plan {
    /// 來源資料夾。
    pub source: PathBuf,
    /// 32 個小寫十六進位字元。
    pub app_id: String,
    pub app_name: String,
    pub app_version: String,
    /// 可以是空的。
    pub publisher: String,
    /// 寫進安裝檔「詳細資料」的著作權。空的就自動填「© 打包那年 發行者」，
    /// 發行者也空的就不寫（ADR-0012）。
    pub copyright: String,
    pub folder_name: String,
    /// 撞名時改用的安裝資料夾名，可以省略。
    pub conflict_folder_name: Option<String>,
    /// 用 `/` 分隔、相對 `source`。
    pub main_exe: String,
    /// 要加進 PATH 的執行檔，格式和 `main_exe` 相同。`None` 代表不加進 PATH（ADR-0017）。
    pub path_exe: Option<String>,
    /// 安裝時要不要建立桌面捷徑（ADR-0020）。
    pub desktop_shortcut: bool,
    /// App 可以開啟的檔案類型（ADR-0022）。
    pub file_types: Vec<FileType>,
    pub icon: IconSource,
    /// 圖示要不要切成 Apple 範本的 G3 圓角（任務單 035）。沒有圖示時不管它。
    pub round_icon: bool,
    /// 安裝畫面的視窗比例（ADR-0023）。
    pub aspect: Aspect,
    /// 安裝畫面的背景圖，PNG 或 JPEG。
    pub background: Option<PathBuf>,
    /// 深色模式使用的背景圖。
    pub background_dark: Option<PathBuf>,
    /// 解除安裝畫面的背景圖（ADR-0023）。沒有安裝畫面的背景圖時忽略。
    pub uninstall_background: UninstallBackground,
    /// 圖示之間的箭頭從哪裡來。
    pub arrow: ArrowSource,
    /// 預設的安裝範圍（ADR-0015）。
    pub scope_default: InstallScope,
    /// 是否鎖定範圍。
    pub scope_locked: bool,
}

/// 圖示之間的箭頭從哪裡來。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ArrowSource {
    #[default]
    Builtin,
    /// 不顯示箭頭。
    Hidden,
    Png(PathBuf),
}

/// 解除安裝畫面的背景圖從哪裡來（ADR-0023）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UninstallBackground {
    /// 和安裝畫面相同，包括深色模式的背景圖。
    #[default]
    Same,
    /// 不使用背景圖。
    Plain,
    /// 另外選擇的圖片，PNG 或 JPEG。
    Image(PathBuf),
}

/// 程式圖示從哪來。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IconSource {
    /// 不放圖示。
    None,
    /// 直接放這張 PNG。
    Png(PathBuf),
    /// 從主程式挖 256 px 的圖示轉成 PNG；挖不到就不放。
    FromMainExe,
}

/// 進度。`total_bytes` 是「算 CRC 讀一遍」加「寫負載讀一遍」，也就是來源檔案總大小的兩倍，
/// `done_bytes` 從 0 單調增加到 `total_bytes`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub done_bytes: u64,
    pub total_bytes: u64,
}

/// 打包結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// 打進去的檔案數。
    pub file_count: usize,
    /// 輸出檔的大小（bytes）。
    pub output_size: u64,
    /// 實際放進去的圖示 PNG 大小；沒放圖示是 `None`。
    pub icon_png_len: Option<usize>,
}

/// 打包。`stub` 是空殼的來源，`out` 是輸出的安裝檔。
pub fn build(
    plan: &Plan,
    stub: &Stub,
    out: &Path,
    progress: &mut dyn FnMut(Progress),
) -> Result<Summary, BuildError> {
    build_cancellable(plan, stub, out, progress, &AtomicBool::new(false))
}

/// 和 [`build`] 相同。`cancel` 變成真之後盡快停止，並傳回 [`BuildError::Cancelled`]。
/// 輸出的位置原本有檔案時，取消之後內容不變。
pub fn build_cancellable(
    plan: &Plan,
    stub: &Stub,
    out: &Path,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<Summary, BuildError> {
    check_cancel(cancel)?;
    check_output_outside_source(&plan.source, out)?;

    // 與打包工具畫面上的清單一樣由 `scan` 列出：不跟著連結走，遇到就停止。
    let files: Vec<(String, PathBuf)> = scan(&plan.source)?
        .files
        .into_iter()
        .map(|f| {
            let mut p = plan.source.clone();
            p.extend(f.path.split('/'));
            (f.path, p)
        })
        .collect();
    check_cancel(cancel)?;

    if let Some(path_exe) = &plan.path_exe
        && !files.iter().any(|(rel, _)| rel == path_exe)
    {
        return Err(BuildError::PathExeNotFound {
            path: path_exe.clone(),
        });
    }

    // 第一遍：讀每個檔案算大小和 CRC。
    let mut sizes = Vec::with_capacity(files.len());
    for (rel, p) in &files {
        let len = fs::metadata(p).map_err(|e| read_err(rel, e))?.len();
        sizes.push(len);
    }
    let total_bytes = sizes
        .iter()
        .try_fold(0u64, |s, n| s.checked_add(*n))
        .and_then(|n| n.checked_mul(2))
        .ok_or(BuildError::TooLarge)?;
    let mut done = 0u64;
    let mut entries = Vec::with_capacity(files.len());
    for (rel, p) in &files {
        let (crc32, size) = crc_and_size(p, cancel, &mut |n| {
            done += n;
            progress(Progress {
                done_bytes: done,
                total_bytes,
            });
        })
        .map_err(|e| read_err(rel, e))?
        .ok_or(BuildError::Cancelled)?;
        entries.push(FileEntry {
            path: rel.clone(),
            size,
            crc32,
        });
    }

    // 圓角要切兩張：安裝畫面用的有留白（放清單），exe 外層用的滿版（寫進資源）。
    check_cancel(cancel)?;
    let raw = icon_png(&plan.source, &plan.main_exe, &plan.icon, false)?;
    let (icon_png, exe_icon) = match raw {
        Some(png) if plan.round_icon => (
            Some(round_png(&png, round::round)?),
            Some(round_png(&png, round::round_full)?),
        ),
        other => (other.clone(), other),
    };
    let icon_png_len = icon_png.as_ref().map(Vec::len);

    // 處理每一張圖片之前檢查有沒有取消。
    let picture_of = |path: &Path| {
        check_cancel(cancel)?;
        picture::background_image(path, plan.aspect)
    };
    let background = match &plan.background {
        Some(path) => Some(picture_of(path)?),
        None => None,
    };
    let background_dark = match (&plan.background_dark, &background) {
        (Some(path), Some(_)) => Some(picture_of(path)?),
        _ => None,
    };
    let (uninstall_background, uninstall_plain) = match (&plan.uninstall_background, &background) {
        (UninstallBackground::Plain, Some(_)) => (None, true),
        (UninstallBackground::Image(path), Some(_)) => (Some(picture_of(path)?), false),
        _ => (None, false),
    };
    let (arrow_png, arrow_hidden) = match &plan.arrow {
        ArrowSource::Builtin => (None, false),
        ArrowSource::Hidden => (None, true),
        ArrowSource::Png(path) => {
            check_cancel(cancel)?;
            (Some(picture::arrow_image(path)?), false)
        }
    };

    let manifest = Manifest {
        app_id: plan.app_id.clone(),
        app_name: plan.app_name.clone(),
        app_version: plan.app_version.clone(),
        publisher: plan.publisher.clone(),
        folder_name: plan.folder_name.clone(),
        conflict_folder_name: plan.conflict_folder_name.clone(),
        main_exe: plan.main_exe.clone(),
        path_exe: plan.path_exe.clone(),
        desktop_shortcut: plan.desktop_shortcut,
        file_types: plan.file_types.clone(),
        files: entries,
        icon_png,
        aspect: plan.aspect,
        background,
        background_dark,
        arrow_png,
        arrow_hidden,
        uninstall_background,
        uninstall_plain,
        scope_default: plan.scope_default,
        scope_locked: plan.scope_locked,
    };
    // 先檢查清單（含圖示），不合格就不建任何檔案。
    manifest.validate().map_err(BuildError::Manifest)?;

    check_cancel(cancel)?;
    let stub_bytes = stub.read()?;

    let info = res::ExeInfo {
        description: format!("{} Setup", manifest.app_name),
        product_name: manifest.app_name.clone(),
        version: manifest.app_version.clone(),
        publisher: manifest.publisher.clone(),
        copyright: copyright_or_auto(&plan.copyright, &plan.publisher, current_year()),
    };
    let tmp = temp_path(out);
    check_cancel(cancel)?;
    let result = write_stub(&tmp, &stub_bytes, &info, exe_icon.as_deref())
        .and_then(|()| {
            write_output(
                &tmp,
                &manifest,
                &files,
                &mut done,
                total_bytes,
                progress,
                cancel,
            )
            // 取消造成的失敗會以寫入或讀取錯誤的形式出現
            .map_err(|e| check_cancel(cancel).err().unwrap_or(e))
        })
        .and_then(|()| {
            // 改名之後安裝檔已經完成，之後不再檢查
            check_cancel(cancel)?;
            fs::rename(&tmp, out).map_err(|e| BuildError::WriteOutput {
                path: out.display().to_string(),
                source: e,
            })
        });
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    let output_size = fs::metadata(out)
        .map_err(|e| BuildError::WriteOutput {
            path: out.display().to_string(),
            source: e,
        })?
        .len();
    Ok(Summary {
        file_count: manifest.files.len(),
        output_size,
        icon_png_len,
    })
}

/// 決定安裝畫面要顯示的圖示 PNG（放進清單那張）：`build` 用它，打包畫面的預覽也用它，所以看到的就是會放進去的那張。
/// `source` 是來源資料夾，`main_exe` 是相對它、用 `/` 分隔的主程式。
/// 沒有圖示（`IconSource::None`，或從主程式挖不到）回 `Ok(None)`；`round` 是要不要套 G3 圓角。
pub fn icon_png(
    source: &Path,
    main_exe: &str,
    icon: &IconSource,
    round: bool,
) -> Result<Option<Vec<u8>>, BuildError> {
    let png = match icon {
        IconSource::None => None,
        IconSource::Png(p) => Some(fs::read(p).map_err(|e| BuildError::ReadIcon {
            path: p.display().to_string(),
            source: e,
        })?),
        IconSource::FromMainExe => {
            let mut main = source.to_path_buf();
            main.extend(main_exe.split('/'));
            icon::from_exe(&main).map_err(|e| BuildError::ExtractIcon(e.to_string()))?
        }
    };
    match png {
        Some(png) if round => Ok(Some(round_png(&png, round::round)?)),
        other => Ok(other),
    }
}

/// 解碼、切圓角、再編碼回 PNG。
fn round_png(png: &[u8], cut: fn(&icon::Rgba) -> icon::Rgba) -> Result<Vec<u8>, BuildError> {
    let err = |e: windows::core::Error| BuildError::RoundIcon(e.to_string());
    let img = icon::decode_png(png).map_err(err)?;
    icon::encode_png(&cut(&img)).map_err(err)
}

/// 著作權：有寫就照寫（前後空白去掉）；沒寫就「© 年份 發行者」；發行者也沒有就空的（不寫）。
fn copyright_or_auto(copyright: &str, publisher: &str, year: i64) -> String {
    let (c, p) = (copyright.trim(), publisher.trim());
    if !c.is_empty() {
        c.to_string()
    } else if !p.is_empty() {
        format!("© {year} {p}")
    } else {
        String::new()
    }
}

/// 現在是西元幾年（UTC）。時鐘早於 1970 就當 1970。
fn current_year() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    year_from_days((secs / 86_400) as i64)
}

/// 從 1970-01-01 起算第幾天，換成西元年（Howard Hinnant 的 civil_from_days）。
fn year_from_days(days: i64) -> i64 {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let year = yoe + era * 400;
    if mp >= 10 { year + 1 } else { year }
}

/// 暫存檔：跟輸出檔放同一個資料夾（改名才不會跨磁碟），檔名後面加 `.dew-tmp`。
fn temp_path(out: &Path) -> PathBuf {
    let mut name = out.file_name().unwrap_or_default().to_os_string();
    name.push(".dew-tmp");
    out.with_file_name(name)
}

/// 先寫空殼、把圖示和版本資訊寫進它的資源（ADR-0012）。負載之後才接。
fn write_stub(
    tmp: &Path,
    stub_bytes: &[u8],
    info: &res::ExeInfo,
    icon_png: Option<&[u8]>,
) -> Result<(), BuildError> {
    let werr = |e: io::Error| BuildError::WriteOutput {
        path: tmp.display().to_string(),
        source: e,
    };
    let mut f = File::create(tmp).map_err(werr)?;
    f.write_all(stub_bytes).map_err(werr)?;
    f.sync_all().map_err(werr)?;
    drop(f);
    res::stamp(tmp, info, icon_png)
}

/// 把負載接在 `write_stub` 寫好的空殼後面。
fn write_output(
    tmp: &Path,
    manifest: &Manifest,
    files: &[(String, PathBuf)],
    done: &mut u64,
    total_bytes: u64,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<(), BuildError> {
    let werr = |e: io::Error| BuildError::WriteOutput {
        path: tmp.display().to_string(),
        source: e,
    };
    // 不能用附加模式：write_payload 寫完要回頭補檔頭，附加模式的寫入一律跑到檔尾。
    let mut f = fs::OpenOptions::new().write(true).open(tmp).map_err(werr)?;
    f.seek(SeekFrom::End(0)).map_err(werr)?;

    // 寫負載要 Seek（回頭補檔頭），BufWriter 轉得過去。進度靠讀來源檔時的 Counting 回報。
    let state = RefCell::new((done, progress));
    let mut open_err: Option<BuildError> = None;
    let contents = files.iter().map_while(|(rel, p)| match File::open(p) {
        Ok(file) => Some(Counting {
            inner: file,
            state: &state,
            total_bytes,
            since_report: 0,
            cancel,
        }),
        Err(e) => {
            open_err = Some(read_err(rel, e));
            None
        }
    });
    let mut w = BufWriter::new(Cancelling {
        inner: &mut f,
        cancel,
    });
    let res = payload::write_payload(&mut w, manifest, contents);
    if let Some(e) = open_err {
        return Err(e);
    }
    res.map_err(BuildError::Payload)?;
    w.flush().map_err(werr)?;
    drop(w);
    f.sync_all().map_err(werr)?;
    Ok(())
}

/// 讀的時候順便回報進度。
struct Counting<'a, 'p> {
    inner: File,
    state: &'a RefCell<(&'a mut u64, &'p mut dyn FnMut(Progress))>,
    total_bytes: u64,
    since_report: u64,
    cancel: &'a AtomicBool,
}

impl Read for Counting<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        stop_if_cancelled(self.cancel)?;
        let n = self.inner.read(buf)?;
        let mut st = self.state.borrow_mut();
        *st.0 += n as u64;
        self.since_report += n as u64;
        // 每 1 MB 報一次，讀到檔尾（n == 0）也報一次。
        if self.since_report >= REPORT_EVERY || (n == 0 && self.since_report > 0) {
            self.since_report = 0;
            let done_bytes = *st.0;
            (st.1)(Progress {
                done_bytes,
                total_bytes: self.total_bytes,
            });
        }
        Ok(n)
    }
}

/// 取消之後讓寫入失敗。壓縮程式在釋放時會嘗試完成剩下的壓縮，寫入失敗才能讓它盡快停止。
struct Cancelling<'a> {
    inner: &'a mut File,
    cancel: &'a AtomicBool,
}

impl Write for Cancelling<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        stop_if_cancelled(self.cancel)?;
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        // `write_payload` 在壓縮途中定期呼叫 `flush`，沒有產生資料時也能停止
        stop_if_cancelled(self.cancel)?;
        self.inner.flush()
    }
}

impl Seek for Cancelling<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), BuildError> {
    if cancel.load(Ordering::Relaxed) {
        Err(BuildError::Cancelled)
    } else {
        Ok(())
    }
}

/// 讀寫途中使用的檢查。種類不可以是 `Interrupted`，標準程式庫遇到它會自動重試。
fn stop_if_cancelled(cancel: &AtomicBool) -> io::Result<()> {
    check_cancel(cancel).map_err(io::Error::other)
}

fn read_err(rel: &str, e: io::Error) -> BuildError {
    BuildError::ReadSource {
        path: rel.to_string(),
        source: e,
    }
}

/// 輸出檔不能在來源資料夾裡面（會把自己打進去）。兩邊都轉成絕對路徑再比。
fn check_output_outside_source(source: &Path, out: &Path) -> Result<(), BuildError> {
    let src = fs::canonicalize(source).map_err(|e| BuildError::ReadSource {
        path: source.display().to_string(),
        source: e,
    })?;
    // 輸出檔可能還不存在，所以轉換它所在的資料夾，再接上檔名。
    let file_name = out.file_name().ok_or_else(|| BuildError::WriteOutput {
        path: out.display().to_string(),
        source: io::Error::new(io::ErrorKind::InvalidInput, "輸出路徑沒有檔名"),
    })?;
    let parent = match out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let parent = fs::canonicalize(parent).map_err(|e| BuildError::WriteOutput {
        path: out.display().to_string(),
        source: e,
    })?;
    if parent.join(file_name).starts_with(&src) {
        return Err(BuildError::OutputInsideSource {
            out: out.display().to_string(),
            source: source.display().to_string(),
        });
    }
    Ok(())
}

/// 讀完一個檔案算 CRC32 和大小；每讀一塊就呼叫 `on_read`，但至少隔 1 MB 或到檔尾才呼叫。
/// 每讀一塊之前檢查 `cancel`，取消時傳回 `Ok(None)`。
fn crc_and_size(
    p: &Path,
    cancel: &AtomicBool,
    on_read: &mut dyn FnMut(u64),
) -> io::Result<Option<(u32, u64)>> {
    let mut f = File::open(p)?;
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    let (mut total, mut pending) = (0u64, 0u64);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        total += n as u64;
        pending += n as u64;
        if pending >= REPORT_EVERY {
            on_read(pending);
            pending = 0;
        }
    }
    if pending > 0 {
        on_read(pending);
    }
    Ok(Some((h.finalize(), total)))
}

#[cfg(test)]
mod tests;
