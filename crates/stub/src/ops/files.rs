//! 檔案操作（ADR-0002）：把負載裡的檔案寫進安裝目錄。
//!
//! 每一批動作都先 `recorder.record(...)` 成功，才真的建資料夾、寫檔案（先記再做）。
//! 出錯直接回傳，不自己回滾；回滾是呼叫的人用 005 的 `undo` 做的。

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use payload::{FileEntry, FileReader, Manifest, PayloadError};
use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
use windows::core::HSTRING;

use crate::journal::{Op, Run};
use crate::ops::recorder::{RecordError, Recorder};
use crate::ops::remove::to_io;
use crate::roots::side_backup_name;

#[cfg(test)]
mod tests;

/// 預設一批最多幾個檔案。
pub const DEFAULT_BATCH_FILES: usize = 256;
/// 預設一批最多幾個 bytes（累計檔案大小）。
pub const DEFAULT_BATCH_BYTES: u64 = 64 << 20;

/// 寫完之後的統計。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// 這次新建的資料夾數（原本就存在的不算）。
    pub dirs: usize,
    pub files: usize,
    pub bytes: u64,
}

/// 出錯的是哪一步。
#[derive(Debug)]
pub enum InstallError {
    /// 記日誌失敗；這一批什麼都還沒做。
    Journal { source: io::Error },
    /// 清單的路徑不能用（理論上負載檢查過了，這裡再擋一次）。
    BadPath { path: String, why: &'static str },
    /// 目標檔案已經存在（不覆蓋不是我們的檔案）。
    AlreadyExists { path: PathBuf },
    /// 建資料夾失敗。
    CreateDir { path: PathBuf, source: io::Error },
    /// 開檔失敗。
    Open { path: PathBuf, source: io::Error },
    /// 寫入失敗。
    Write { path: PathBuf, source: io::Error },
    /// 讀負載失敗，或負載裡的檔案跟清單不符（CRC、大小、資料不夠）。
    Payload { path: String, source: PayloadError },
    /// 寫出去的內容核對不符。
    Verify { path: PathBuf, why: String },
    /// 呼叫的人要求停下來（例如使用者取消）；寫到一半的檔案已經記過日誌，回滾會刪掉。
    Stopped,
    /// 升級時，要取代的目標不是一般檔案（是資料夾或連結）：不取代。
    NotAFile { path: PathBuf },
    /// 升級時，要記進日誌的動作沒有通過允許的根檢查：什麼都不做。
    Refused { why: String },
    /// 升級時，把檔案改名搬到備份位置失敗（備份位置要跟原位置在同一顆磁碟）。
    Move {
        from: PathBuf,
        to: PathBuf,
        source: io::Error,
    },
    /// 呼叫的人在停靠點讓它失敗（只有測試會用到）。
    Interrupted { why: String },
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Journal { source } => write!(f, "記日誌失敗：{source}"),
            Self::BadPath { path, why } => write!(f, "清單裡的路徑不能用（{path}）：{why}"),
            Self::AlreadyExists { path } => {
                write!(f, "目標已經存在，不覆蓋：{}", path.display())
            }
            Self::CreateDir { path, source } => {
                write!(f, "建資料夾失敗（{}）：{source}", path.display())
            }
            Self::Open { path, source } => write!(f, "開檔失敗（{}）：{source}", path.display()),
            Self::Write { path, source } => {
                write!(f, "寫入失敗（{}）：{source}", path.display())
            }
            Self::Payload { path, source } => write!(f, "讀負載失敗（{path}）：{source}"),
            Self::Verify { path, why } => write!(f, "核對失敗（{}）：{why}", path.display()),
            Self::Stopped => f.write_str("被要求停下來"),
            Self::NotAFile { path } => write!(
                f,
                "要取代的目標不是一般檔案（是資料夾或連結），不取代：{}",
                path.display()
            ),
            Self::Refused { why } => write!(f, "動作沒有通過允許的根檢查：{why}"),
            Self::Move { from, to, source } => write!(
                f,
                "搬到備份位置失敗（{} → {}）：{source}",
                from.display(),
                to.display()
            ),
            Self::Interrupted { why } => write!(f, "中途停下來：{why}"),
        }
    }
}

impl std::error::Error for InstallError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Journal { source }
            | Self::CreateDir { source, .. }
            | Self::Open { source, .. }
            | Self::Move { source, .. }
            | Self::Write { source, .. } => Some(source),
            Self::Payload { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// 寫檔案時的回報：參數是這次已經寫了幾 bytes（只增不減），回傳 `false` 就停下來
/// （[`InstallError::Stopped`]）。每一批開始前、每個檔案開始前、每寫完一塊資料都會叫一次，
/// 所以要很便宜；節流是呼叫的人的事。
pub type Watch<'w> = dyn FnMut(u64) -> bool + 'w;

/// 把負載的檔案寫進安裝目錄。
pub struct FileInstaller<'a, 'j, 'r> {
    recorder: &'a mut Recorder<'j, 'r>,
    /// 安裝目錄（絕對路徑，呼叫的人先建好）。
    dest: PathBuf,
    batch_files: usize,
    batch_bytes: u64,
    /// 已知存在的資料夾（原本就有，或這次記過、建過的）。
    known_dirs: HashSet<PathBuf>,
    watch: Option<&'a mut Watch<'a>>,
    /// 到目前為止寫了幾 bytes（給 `watch`）。
    written: u64,
    #[cfg(test)]
    fail: Option<tests::Fail>,
    #[cfg(test)]
    actions: usize,
}

/// 一批的計畫：要建的資料夾（由淺到深）和要寫的檔案。
struct Batch<'m> {
    dirs: Vec<PathBuf>,
    files: Vec<(&'m FileEntry, PathBuf)>,
}

/// 升級時每個檔案要怎麼處理。
enum Action {
    /// 磁碟上沒有：新建。
    Create,
    /// 跟新版一樣，日誌也記著一樣：不動。
    Skip,
    /// 搬到這個備份位置，再寫新的。
    Replace(PathBuf),
}

/// 升級時一批的計畫。
struct UpgradeBatch<'m> {
    dirs: Vec<PathBuf>,
    files: Vec<(&'m FileEntry, PathBuf, Action)>,
}

/// [`FileInstaller::upgrade_all`] 做完的統計。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpgradeStats {
    /// 這次新建的資料夾數。
    pub dirs: usize,
    /// 新建的檔案數（原本不存在）。
    pub created: usize,
    /// 取代的檔案數（舊檔已經搬到備份位置）。
    pub replaced: usize,
    /// 跳過的檔案數（內容一樣，沒有動）。
    pub skipped: usize,
    /// 清單裡所有檔案的大小加總（含跳過的）。
    pub bytes: u64,
}

/// [`FileInstaller::remove_obsolete`] 的結果。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Obsolete {
    /// 已經搬到備份位置的舊檔案。
    pub removed: Vec<PathBuf>,
    /// 日誌裡有、新版沒有，但內容跟日誌不一樣（使用者改過），所以留在原處的檔案。
    pub kept: Vec<PathBuf>,
}

/// 日誌裡每個檔案最後記的內容，路徑不分大小寫。升級時用它判斷磁碟上的檔案是不是我們寫的、有沒有被改過。
#[derive(Debug, Default)]
pub struct Recorded {
    /// 依第一次出現的順序。
    order: Vec<String>,
    map: HashMap<String, (PathBuf, Option<(u64, u32)>)>,
}

impl Recorded {
    /// 依日誌順序讀過每一段：`create_file`、`replace_file` 記下新的大小和 CRC32，
    /// `remove_file` 記成「已經不在了」。
    pub fn from_runs(runs: &[Run]) -> Recorded {
        let mut r = Recorded::default();
        for run in runs {
            for op in &run.ops {
                if let Some((path, content)) = op.file_content() {
                    r.set(path, content);
                }
            }
        }
        r
    }

    fn set(&mut self, path: &Path, v: Option<(u64, u32)>) {
        let key = path_key(path);
        match self.map.get_mut(&key) {
            Some(e) => e.1 = v,
            None => {
                self.order.push(key.clone());
                self.map.insert(key, (path.to_path_buf(), v));
            }
        }
    }

    /// 日誌最後記的內容：外層 `None` 是日誌沒提過這個路徑，內層 `None` 是最後被 `remove_file` 搬走了。
    pub fn last(&self, path: &Path) -> Option<Option<(u64, u32)>> {
        self.map.get(&path_key(path)).map(|e| e.1)
    }

    /// 依第一次出現的順序：(比對用的鍵, 日誌裡的路徑, 最後記的內容)。
    fn entries(&self) -> impl Iterator<Item = (&String, &PathBuf, Option<(u64, u32)>)> {
        self.order.iter().map(|k| {
            let (p, v) = &self.map[k];
            (k, p, *v)
        })
    }
}

/// 比對路徑用的鍵：`/` 當 `\`、不分大小寫、不管結尾的 `\`（跟允許的根的比對規則一致）。
pub(crate) fn path_key(p: &Path) -> String {
    p.to_string_lossy()
        .replace('/', "\\")
        .to_lowercase()
        .trim_end_matches('\\')
        .to_string()
}

/// 依序取備份的檔名。用數字當檔名，就不會遇到檔名太長或撞名。
/// 備份位置有兩種：`<安裝目錄>\.dew-<run>\` 底下的 `0`、`1`、`2`……，以及解除安裝資料夾
/// 直接一層的 `.dew-<run>-0`、`.dew-<run>-1`……（ADR-0019 第 6 節）。
#[derive(Debug)]
pub struct Backups {
    dir: PathBuf,
    next: u64,
    /// 解除安裝資料夾裡的備份才有：檔名要帶的 run 識別碼。
    side_run: Option<String>,
}

impl Backups {
    /// `dir` 是備份暫存資料夾。
    pub fn new(dir: PathBuf) -> Backups {
        Backups {
            dir,
            next: 0,
            side_run: None,
        }
    }

    /// `dir` 是解除安裝資料夾。備份直接放在這一層，不建立資料夾。
    pub fn in_uninstall_dir(dir: PathBuf, run: &str) -> Backups {
        Backups {
            dir,
            next: 0,
            side_run: Some(run.to_string()),
        }
    }

    /// 下一個備份路徑（還沒建出來）。
    pub fn take(&mut self) -> PathBuf {
        let name = match &self.side_run {
            Some(run) => side_backup_name(run, self.next),
            None => self.next.to_string(),
        };
        self.next += 1;
        self.dir.join(name)
    }
}

/// 升級時呼叫的人提供的東西。
pub struct Upgrade<'u> {
    /// 日誌裡已經裝好的檔案內容。
    pub recorded: &'u Recorded,
    pub backups: &'u mut Backups,
    /// 停靠點，參數是名稱和第幾個（從 0 數）：`before_replace`、`after_backup`、`after_replace`、
    /// `before_remove_file`、`after_remove_file`。回傳錯誤就停下來（測試用來故意失敗或取消）。
    pub gate: &'u mut dyn FnMut(&'static str, usize) -> Result<(), InstallError>,
}

/// 把 `from` 改名成 `to`，`to` 已經有東西就失敗（`AlreadyExists`），不會蓋掉。
/// `std::fs::rename` 在 Windows 上會取代已經存在的檔案，所以這裡直接呼叫 `MoveFileExW`。
/// 沒有 `MOVEFILE_COPY_ALLOWED`，跨磁碟機時失敗，不會複製。
/// 還原時要固定目標資料夾，改用 `undo` 裡以 handle 改名的做法，不使用這個函式。
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let from = HSTRING::from(from.as_os_str());
    let to = HSTRING::from(to.as_os_str());
    // SAFETY: 兩個字串都是 HSTRING，在呼叫期間有效而且以 0 結尾。
    unsafe { MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)) }.map_err(to_io)
}

/// 把 `from` 改名搬到 `to`（要在同一顆磁碟，改名失敗就是錯誤，不會複製）。
/// `to` 已經有東西就失敗，因為改名會蓋掉它。
/// 改名不會覆蓋，確認之後才出現在目標位置的東西也不會被蓋掉。
pub fn move_aside(from: &Path, to: &Path) -> Result<(), InstallError> {
    let fail = |source| InstallError::Move {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
        source,
    };
    match fs::symlink_metadata(to) {
        Ok(_) => {
            return Err(fail(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "備份位置已經有東西",
            )));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(fail(e)),
    }
    rename_new(from, to).map_err(fail)
}

/// 讀整個檔案算 CRC32。
pub(crate) fn crc_of(path: &Path) -> Result<u32, InstallError> {
    let fail = |source| InstallError::Open {
        path: path.to_path_buf(),
        source,
    };
    let mut f = File::open(path).map_err(fail)?;
    let mut hasher = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(fail)?;
        if n == 0 {
            return Ok(hasher.finalize());
        }
        hasher.update(&buf[..n]);
    }
}

/// 日誌最後記為存在、位於 `dest` 底下、新版清單沒有的檔案：(路徑, 大小, CRC32)，依日誌第一次出現的順序。
/// `remove_obsolete` 與 `upgrade_targets` 共用這個選法，兩邊才不會選出不同的檔案。
fn obsolete_candidates(
    dest: &Path,
    manifest: &Manifest,
    recorded: &Recorded,
) -> Vec<(PathBuf, u64, u32)> {
    let wanted: HashSet<String> = manifest
        .files
        .iter()
        .map(|e| path_key(&dest.join(&e.path)))
        .collect();
    let mut prefix = path_key(dest);
    prefix.push('\\');

    let mut out = Vec::new();
    for (key, path, last) in recorded.entries() {
        let Some((size, crc)) = last else { continue };
        if !key.starts_with(&prefix) || wanted.contains(key) {
            continue;
        }
        out.push((path.clone(), size, crc));
    }
    out
}

/// 升級時會被取代或搬走、而且現在存在的檔案，依清單順序，再接舊版有、新版沒有的檔案。
/// 只讀磁碟，不寫任何東西，也不會失敗。判斷方式與 `plan_upgrade`、`remove_obsolete` 相同，
/// 只是遇到錯誤時一律多列一個檔案，因為多查一個檔案的代價只是多問一次。
pub fn upgrade_targets(dest: &Path, manifest: &Manifest, recorded: &Recorded) -> Vec<PathBuf> {
    let mut out = Vec::new();
    'entries: for entry in &manifest.files {
        let mut path = dest.to_path_buf();
        for part in entry.path.split('/') {
            if check_component(&entry.path, part).is_err() {
                continue 'entries;
            }
            path.push(part);
        }
        let meta = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => {
                out.push(path);
                continue;
            }
            Ok(m) => m,
        };
        if !meta.is_file() {
            continue;
        }
        let journal_same = recorded.last(&path) == Some(Some((entry.size, entry.crc32)));
        if journal_same
            && meta.len() == entry.size
            && crc_of(&path).is_ok_and(|crc| crc == entry.crc32)
        {
            continue;
        }
        out.push(path);
    }
    for (path, size, crc) in obsolete_candidates(dest, manifest, recorded) {
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => out.push(path),
            Ok(m) if !m.is_file() || m.len() != size => {}
            Ok(_) => match crc_of(&path) {
                Ok(actual) if actual != crc => {}
                _ => out.push(path),
            },
        }
    }
    out
}

fn record_err(e: RecordError) -> InstallError {
    match e {
        RecordError::Refused(r) => InstallError::Refused { why: r.to_string() },
        RecordError::Journal(source) => InstallError::Journal { source },
    }
}

impl<'a, 'j, 'r> FileInstaller<'a, 'j, 'r> {
    /// `dest` 要是已經存在的絕對路徑。批次大小用預設值。
    pub fn new(recorder: &'a mut Recorder<'j, 'r>, dest: PathBuf) -> Self {
        let mut known_dirs = HashSet::new();
        known_dirs.insert(dest.clone());
        FileInstaller {
            recorder,
            dest,
            batch_files: DEFAULT_BATCH_FILES,
            batch_bytes: DEFAULT_BATCH_BYTES,
            known_dirs,
            watch: None,
            written: 0,
            #[cfg(test)]
            fail: None,
            #[cfg(test)]
            actions: 0,
        }
    }

    /// 改批次大小。`batch_files` 至少當 1。
    pub fn with_batch(mut self, batch_files: usize, batch_bytes: u64) -> Self {
        self.batch_files = batch_files.max(1);
        self.batch_bytes = batch_bytes;
        self
    }

    /// 寫的時候回報進度、問要不要停，見 [`Watch`]。
    pub fn with_watch(mut self, watch: &'a mut Watch<'a>) -> Self {
        self.watch = Some(watch);
        self
    }

    /// 問 `watch` 要不要停。沒有 `watch` 就一直做下去。
    fn tick(&mut self) -> Result<(), InstallError> {
        if let Some(w) = self.watch.as_mut()
            && !w(self.written)
        {
            return Err(InstallError::Stopped);
        }
        Ok(())
    }

    /// 依清單順序寫出所有檔案。`files` 是 `Payload::files()`。
    pub fn install_all(
        &mut self,
        manifest: &Manifest,
        mut files: FileReader<'_>,
    ) -> Result<Stats, InstallError> {
        let mut stats = Stats::default();
        let mut idx = 0;
        while idx < manifest.files.len() {
            // 停在批次之間：這一批還沒記日誌。
            self.tick()?;
            let end = self.batch_end(&manifest.files, idx);
            let batch = self.plan(&manifest.files[idx..end])?;

            // 先記：這一批所有動作一次記完，成功才往下。
            let mut ops: Vec<Op> = Vec::with_capacity(batch.dirs.len() + batch.files.len());
            ops.extend(batch.dirs.iter().map(|p| Op::CreateDir { path: p.clone() }));
            ops.extend(batch.files.iter().map(|(e, p)| Op::CreateFile {
                path: p.clone(),
                size: e.size,
                crc32: e.crc32,
            }));
            self.recorder.record(&ops).map_err(record_err)?;

            // 再做。
            for dir in &batch.dirs {
                self.make_dir(dir)?;
                stats.dirs += 1;
            }
            for (entry, path) in &batch.files {
                self.tick()?;
                let Some(next) = files.next_file() else {
                    return Err(payload_err(
                        &entry.path,
                        PayloadError::Decompress("負載的檔案比清單少".into()),
                    ));
                };
                let (got, reader) = next.map_err(|e| payload_err(&entry.path, e))?;
                debug_assert_eq!(got.path, entry.path);
                self.write_file(entry, path, reader)?;
                stats.files += 1;
                stats.bytes += entry.size;
            }
            idx = end;
        }
        // 要一直叫到 None，整份才算驗證完（資料不能比清單多）。
        if let Some(r) = files.next_file() {
            match r {
                Err(e) => return Err(payload_err("(負載結尾)", e)),
                Ok(_) => {
                    return Err(payload_err(
                        "(負載結尾)",
                        PayloadError::Decompress("負載的檔案比清單多".into()),
                    ));
                }
            }
        }
        Ok(stats)
    }

    /// 這一批到哪裡為止（不含）：到 `batch_files` 個，或累計大小再加就超過 `batch_bytes`；至少 1 個。
    fn batch_end(&self, entries: &[FileEntry], start: usize) -> usize {
        let mut end = start;
        let mut bytes = 0u64;
        while end < entries.len() && end - start < self.batch_files {
            let size = entries[end].size;
            if end > start && bytes.saturating_add(size) > self.batch_bytes {
                break;
            }
            bytes = bytes.saturating_add(size);
            end += 1;
        }
        end
    }

    /// 算出 `entry` 的目標路徑，並把還不存在的上層資料夾（由淺到深）加進 `dirs`。
    /// 上層是檔案或連結就是錯誤。這裡不做任何寫入。
    fn plan_path(
        &mut self,
        entry: &FileEntry,
        planned: &mut HashSet<PathBuf>,
        dirs: &mut Vec<PathBuf>,
    ) -> Result<PathBuf, InstallError> {
        let mut parts: Vec<&str> = entry.path.split('/').collect();
        let Some(_name) = parts.pop() else {
            return Err(bad_path(&entry.path, "路徑是空的"));
        };
        let mut cur = self.dest.clone();
        for part in parts {
            check_component(&entry.path, part)?;
            cur.push(part);
            if self.known_dirs.contains(&cur) || planned.contains(&cur) {
                continue;
            }
            match fs::symlink_metadata(&cur) {
                Ok(m) if m.is_dir() => {
                    self.known_dirs.insert(cur.clone());
                }
                Ok(_) => return Err(InstallError::AlreadyExists { path: cur }),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    planned.insert(cur.clone());
                    dirs.push(cur.clone());
                }
                Err(source) => {
                    return Err(InstallError::CreateDir { path: cur, source });
                }
            }
        }
        let name = entry.path.rsplit('/').next().unwrap_or_default();
        check_component(&entry.path, name)?;
        Ok(cur.join(name))
    }

    /// 算出這批要建的新資料夾和要寫的檔案；順便擋掉已經存在的目標。這裡不做任何寫入。
    fn plan<'m>(&mut self, entries: &'m [FileEntry]) -> Result<Batch<'m>, InstallError> {
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        let mut planned: HashSet<PathBuf> = HashSet::new();
        for entry in entries {
            let path = self.plan_path(entry, &mut planned, &mut dirs)?;
            match fs::symlink_metadata(&path) {
                Ok(_) => return Err(InstallError::AlreadyExists { path }),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(InstallError::Open { path, source }),
            }
            files.push((entry, path));
        }
        // 記過、馬上要建的資料夾，之後的批次當作已經存在。
        self.known_dirs.extend(dirs.iter().cloned());
        Ok(Batch { dirs, files })
    }

    /// 升級、重新安裝、降版時依清單順序處理所有檔案（任務單 058，ADR-0013 第 2 點）。
    ///
    /// 每個檔案依磁碟上的現況分三種：
    /// 1. 不存在：記 `create_file` 後新建。
    /// 2. 內容跟新版一樣，而且日誌最後記的也是這個內容：什麼都不記、不寫，只讀過負載裡的資料（壓縮串流無法跳過）。
    /// 3. 其他：記 `replace_file`，把舊檔改名搬到備份位置，再寫新檔。
    ///
    /// 目標是資料夾或連結時回 [`InstallError::NotAFile`]，這一批什麼都還沒做。
    /// 每一批的動作都由 `Recorder` 先檢查允許的根才記日誌。
    /// 停靠點的名稱見 [`Upgrade::gate`]。
    pub fn upgrade_all(
        &mut self,
        manifest: &Manifest,
        mut files: FileReader<'_>,
        up: &mut Upgrade<'_>,
    ) -> Result<UpgradeStats, InstallError> {
        let mut stats = UpgradeStats::default();
        let mut replace_n = 0usize;
        let mut idx = 0;
        while idx < manifest.files.len() {
            self.tick()?;
            let end = self.batch_end(&manifest.files, idx);
            let batch = self.plan_upgrade(&manifest.files[idx..end], up)?;

            let mut ops: Vec<Op> = Vec::with_capacity(batch.dirs.len() + batch.files.len());
            ops.extend(batch.dirs.iter().map(|p| Op::CreateDir { path: p.clone() }));
            for (entry, path, action) in &batch.files {
                match action {
                    Action::Skip => {}
                    Action::Create => ops.push(Op::CreateFile {
                        path: path.clone(),
                        size: entry.size,
                        crc32: entry.crc32,
                    }),
                    Action::Replace(backup) => ops.push(Op::ReplaceFile {
                        path: path.clone(),
                        backup: backup.clone(),
                        size: entry.size,
                        crc32: entry.crc32,
                    }),
                }
            }
            // `Recorder` 先檢查再記：不通過的動作不會進日誌，也就不會被還原時才發現。
            // 空的批次不檢查也不寫。
            self.recorder.record(&ops).map_err(record_err)?;

            for dir in &batch.dirs {
                self.make_dir(dir)?;
                stats.dirs += 1;
            }
            for (entry, path, action) in &batch.files {
                self.tick()?;
                let Some(next) = files.next_file() else {
                    return Err(payload_err(
                        &entry.path,
                        PayloadError::Decompress("負載的檔案比清單少".into()),
                    ));
                };
                let (got, reader) = next.map_err(|e| payload_err(&entry.path, e))?;
                debug_assert_eq!(got.path, entry.path);
                match action {
                    Action::Skip => {
                        self.drain(entry, reader)?;
                        stats.skipped += 1;
                    }
                    Action::Create => {
                        self.write_file(entry, path, reader)?;
                        stats.created += 1;
                    }
                    Action::Replace(backup) => {
                        let n = replace_n;
                        replace_n += 1;
                        (up.gate)("before_replace", n)?;
                        move_aside(path, backup)?;
                        (up.gate)("after_backup", n)?;
                        self.write_file(entry, path, reader)?;
                        (up.gate)("after_replace", n)?;
                        stats.replaced += 1;
                    }
                }
                stats.bytes += entry.size;
            }
            idx = end;
        }
        if let Some(r) = files.next_file() {
            match r {
                Err(e) => return Err(payload_err("(負載結尾)", e)),
                Ok(_) => {
                    return Err(payload_err(
                        "(負載結尾)",
                        PayloadError::Decompress("負載的檔案比清單多".into()),
                    ));
                }
            }
        }
        Ok(stats)
    }

    /// 舊版有、新版沒有的檔案（ADR-0013 第 2 點）：日誌最後記的內容跟磁碟上一樣（使用者沒改過），
    /// 才記 `remove_file` 並改名搬到備份位置。改過的留在原處，不存在的什麼都不做。
    /// 只處理安裝目錄底下的檔案，解除安裝資料夾裡的不在這裡處理。
    pub fn remove_obsolete(
        &mut self,
        manifest: &Manifest,
        up: &mut Upgrade<'_>,
    ) -> Result<Obsolete, InstallError> {
        let mut out = Obsolete::default();
        let mut n = 0usize;
        for (path, size, crc) in obsolete_candidates(&self.dest, manifest, up.recorded) {
            let path = &path;
            self.tick()?;
            match fs::symlink_metadata(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(source) => {
                    return Err(InstallError::Open {
                        path: path.clone(),
                        source,
                    });
                }
                Ok(m) if !m.is_file() || m.len() != size => {
                    out.kept.push(path.clone());
                    continue;
                }
                Ok(_) => {}
            }
            if crc_of(path)? != crc {
                out.kept.push(path.clone());
                continue;
            }
            let backup = up.backups.take();
            let op = Op::RemoveFile {
                path: path.clone(),
                backup: backup.clone(),
            };
            self.recorder.record(&[op]).map_err(record_err)?;
            (up.gate)("before_remove_file", n)?;
            move_aside(path, &backup)?;
            (up.gate)("after_remove_file", n)?;
            n += 1;
            out.removed.push(path.clone());
        }
        Ok(out)
    }

    /// 算出這批要建的新資料夾，和每個檔案要新建、跳過還是取代。這裡不做任何寫入。
    fn plan_upgrade<'m>(
        &mut self,
        entries: &'m [FileEntry],
        up: &mut Upgrade<'_>,
    ) -> Result<UpgradeBatch<'m>, InstallError> {
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        let mut planned: HashSet<PathBuf> = HashSet::new();
        for entry in entries {
            let path = self.plan_path(entry, &mut planned, &mut dirs)?;
            let action = match fs::symlink_metadata(&path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Action::Create,
                Err(source) => return Err(InstallError::Open { path, source }),
                Ok(m) if !m.is_file() => return Err(InstallError::NotAFile { path }),
                Ok(m) => {
                    // 兩個條件都要成立才跳過：日誌最後記的就是新版的內容，磁碟上也是。
                    // 大小不同就不必讀檔。
                    let journal_same =
                        up.recorded.last(&path) == Some(Some((entry.size, entry.crc32)));
                    if journal_same && m.len() == entry.size && crc_of(&path)? == entry.crc32 {
                        Action::Skip
                    } else {
                        Action::Replace(up.backups.take())
                    }
                }
            };
            files.push((entry, path, action));
        }
        self.known_dirs.extend(dirs.iter().cloned());
        Ok(UpgradeBatch { dirs, files })
    }

    /// 把負載裡這個檔案的資料讀完（驗證大小和 CRC32）但不寫出去，進度照算。
    fn drain(&mut self, entry: &FileEntry, mut reader: impl Read) -> Result<(), InstallError> {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => return Ok(()),
                Ok(n) => {
                    self.written += n as u64;
                    self.tick()?;
                }
                Err(e) => return Err(payload_err(&entry.path, PayloadError::from(e))),
            }
        }
    }

    /// 建一個資料夾（上層已經在前面建好，所以不用 `create_dir_all`）。
    fn make_dir(&mut self, dir: &Path) -> Result<(), InstallError> {
        #[cfg(test)]
        if self.inject(false) {
            return Err(InstallError::CreateDir {
                path: dir.to_path_buf(),
                source: io::Error::other("測試用的故意失敗"),
            });
        }
        fs::create_dir(dir).map_err(|source| InstallError::CreateDir {
            path: dir.to_path_buf(),
            source,
        })
    }

    /// 寫一個檔案：`create_new` 開、一邊寫一邊算 CRC32，寫完核對大小和 CRC32。
    fn write_file(
        &mut self,
        entry: &FileEntry,
        path: &Path,
        mut reader: impl Read,
    ) -> Result<(), InstallError> {
        #[cfg(test)]
        if self.inject(false) {
            return Err(InstallError::Open {
                path: path.to_path_buf(),
                source: io::Error::other("測試用的故意失敗"),
            });
        }
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|source| {
                if source.kind() == io::ErrorKind::AlreadyExists {
                    InstallError::AlreadyExists {
                        path: path.to_path_buf(),
                    }
                } else {
                    InstallError::Open {
                        path: path.to_path_buf(),
                        source,
                    }
                }
            })?;
        #[cfg(test)]
        if self.inject(true) {
            return Err(InstallError::Write {
                path: path.to_path_buf(),
                source: io::Error::other("測試用的故意失敗"),
            });
        }

        let mut hasher = crc32fast::Hasher::new();
        let mut total = 0u64;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) => return Err(payload_err(&entry.path, PayloadError::from(e))),
            };
            out.write_all(&buf[..n])
                .map_err(|source| InstallError::Write {
                    path: path.to_path_buf(),
                    source,
                })?;
            hasher.update(&buf[..n]);
            total += n as u64;
            self.written += n as u64;
            self.tick()?;
        }
        let crc = hasher.finalize();
        if total != entry.size || crc != entry.crc32 {
            return Err(InstallError::Verify {
                path: path.to_path_buf(),
                why: format!(
                    "大小 {total}（應為 {}）、CRC32 {crc:08x}（應為 {:08x}）",
                    entry.size, entry.crc32
                ),
            });
        }
        Ok(())
    }

    /// 測試用的故意失敗點：第 N 個有副作用的動作失敗。
    /// `midway` 為 true 表示檔案已經開出來之後才失敗；為 false 表示動作之前就失敗。
    /// 每個動作只會在其中一個階段被數到一次（檔案的 `midway` 階段不再重數）。
    #[cfg(test)]
    fn inject(&mut self, midway: bool) -> bool {
        if !midway {
            self.actions += 1;
        }
        let Some(f) = self.fail else {
            return false;
        };
        self.actions - 1 == f.at && midway == f.midway
    }
}

fn payload_err(path: &str, source: PayloadError) -> InstallError {
    InstallError::Payload {
        path: path.to_string(),
        source,
    }
}

fn bad_path(path: &str, why: &'static str) -> InstallError {
    InstallError::BadPath {
        path: path.to_string(),
        why,
    }
}

/// 清單已經檢查過；這裡再擋最危險的幾種，免得之後有人改壞檢查就直接寫到外面去。
fn check_component(path: &str, part: &str) -> Result<(), InstallError> {
    if part.is_empty() {
        return Err(bad_path(path, "有空的路徑元件"));
    }
    if part == "." || part == ".." {
        return Err(bad_path(path, "不能有 . 或 .."));
    }
    if part.contains(['\\', ':', '\0']) {
        return Err(bad_path(path, "元件裡有不能用的字元"));
    }
    Ok(())
}
