//! 檔案操作（ADR-0002）：把負載裡的檔案寫進安裝目錄。
//!
//! 每一批動作都先 `journal.record(...)` 成功，才真的建資料夾、寫檔案（先記再做）。
//! 出錯直接回傳，不自己回滾；回滾是呼叫的人用 005 的 `undo` 做的。

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use payload::{FileEntry, FileReader, Manifest, PayloadError};

use crate::journal::{JournalWriter, Op};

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
        }
    }
}

impl std::error::Error for InstallError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Journal { source }
            | Self::CreateDir { source, .. }
            | Self::Open { source, .. }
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
pub struct FileInstaller<'a> {
    journal: &'a mut JournalWriter,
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

impl<'a> FileInstaller<'a> {
    /// `dest` 要是已經存在的絕對路徑。批次大小用預設值。
    pub fn new(journal: &'a mut JournalWriter, dest: PathBuf) -> Self {
        let mut known_dirs = HashSet::new();
        known_dirs.insert(dest.clone());
        FileInstaller {
            journal,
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
            self.journal
                .record(&ops)
                .map_err(|source| InstallError::Journal { source })?;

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

    /// 算出這批要建的新資料夾和要寫的檔案；順便擋掉已經存在的目標。這裡不做任何寫入。
    fn plan<'m>(&mut self, entries: &'m [FileEntry]) -> Result<Batch<'m>, InstallError> {
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        let mut planned: HashSet<PathBuf> = HashSet::new();
        for entry in entries {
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
            let path = cur.join(name);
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
