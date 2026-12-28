//! 解除安裝之後，把修改過而保留下來的檔案移到資源回收筒（任務單 184、ADR-0024）。
//!
//! 任何情況都不可以永久刪除使用者的內容。實驗 23 確認，檔案超過資源回收筒的上限時，Windows
//! 會回報成功並永久刪除。因此移動之前先為檔案建立永久連結，確認檔案在資源回收筒之後才刪除
//! 連結。
//!
//! 這個模組只有兩種呼叫會移除內容。一種是 [`Bin::recycle`]，呼叫之前一定已經有一個確認過的
//! 永久連結。另一種是 [`delete_link`]，它在同一個函式裡確認另一個位置是同一個檔案。
//! 第 5 步刪除的只有空的資料夾。
//!
//! 同一批移動的總量不可以超過資源回收筒的上限。總量超過上限時，Windows 由舊到新清除項目，
//! 而且清除可能發生在移動之後的確認之後，所以確認和連結都擋不住這種遺失。可以使用的總量是
//! 上限的 90%，放不下的檔案保留在原本的位置。無法得知上限時不移動任何檔案。

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ,
    FILE_ID_INFO, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FILE_WRITE_ATTRIBUTES, FileBasicInfo, FileIdInfo, GetFileInformationByHandleEx,
    MOVE_FILE_FLAGS, MoveFileExW, SetFileInformationByHandle,
};
use windows::core::PCWSTR;

use crate::journal::RunBegin;
use crate::ops::remove::{Outcome, Why, delete_empty_dir, final_path, mark_delete, to_io};
use crate::roots::{AllowedRoots, eq_ci, opened_matches};
use crate::undo::{remove_install_dir_if_ours, remove_parents_if_ours};

#[cfg(test)]
mod tests;

/// 永久連結檔名的開頭。
const LINK_PREFIX: &str = ".dew-keep-";

/// 一個檔案最多嘗試幾個連結的檔名。
const LINK_ATTEMPTS: u32 = 100;

/// 資源回收筒以這個大小為單位計算檔案佔用的空間。每個檔案另外有一個記錄檔，也算一個單位。
const BIN_UNIT: u64 = 4096;

/// 檔案的識別。磁碟區序號和檔案索引相同時，兩個路徑指向同一個檔案。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileId {
    volume: u64,
    index: [u8; 16],
}

#[derive(Debug)]
struct LeftFile {
    path: PathBuf,
    id: FileId,
    size: u64,
    modified: u64,
}

/// 解除安裝結束時的保留檔案。只存在記憶體，不寫入磁碟。
#[derive(Debug)]
pub struct Leftovers {
    files: Vec<LeftFile>,
    dirs: Vec<PathBuf>,
    begin: RunBegin,
    roots: AllowedRoots,
}

/// 沒有移到資源回收筒的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptWhy {
    /// 解除安裝之後又有變更，或已經換成別的檔案。
    Changed,
    /// 沒有通過允許的根或重新導向點的檢查。
    Refused,
    /// 無法建立永久連結。
    NoLink,
    /// 這個位置無法使用資源回收筒，或檔案沒有進入資源回收筒，已經恢復。
    NoBin,
    /// 檔案正在使用，或沒有權限等其他錯誤。
    Failed,
}

/// 移動的結果。
#[derive(Debug)]
pub struct RecycleReport {
    /// 移到資源回收筒的檔案數。
    pub moved: usize,
    pub kept_files: Vec<(PathBuf, KeptWhy)>,
    /// 仍然存在、由 Dew 建立而且裡面還有內容的資料夾，包括安裝資料夾。
    pub kept_dirs: Vec<PathBuf>,
}

/// 將一個檔案移到資源回收筒。傳回它在資源回收筒裡的實際路徑。
pub trait Bin {
    /// `path` 所在的位置，資源回收筒的容量。
    fn capacity(&self, path: &Path) -> Capacity;
    fn recycle(&self, path: &Path) -> Result<Recycled, BinError>;
}

/// 資源回收筒的容量。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capacity {
    /// 上限，單位是 bytes。
    Limit(u64),
    /// 登錄值還不存在。Windows 會在第一次使用資源回收筒時寫入。
    Unset,
    /// 無法取得，或由群組原則決定。
    Unknown,
}

/// Windows 回報成功時的結果。
#[derive(Debug)]
pub enum Recycled {
    At(PathBuf),
    /// Windows 回報成功，但是沒有新項目。
    Vanished,
}

/// 移動失敗的原因。
#[derive(Debug)]
pub enum BinError {
    /// `PreDeleteItem` 得知會永久刪除，已經中止。
    WouldDelete,
    Other(io::Error),
}

/// 一個檔案在資源回收筒裡佔用的空間。
fn cost(size: u64) -> u64 {
    size.div_ceil(BIN_UNIT)
        .saturating_mul(BIN_UNIT)
        .saturating_add(BIN_UNIT)
}

/// 已經送出 `sent` 之後，這個大小的檔案能不能再送進資源回收筒。不能時傳回原因。
fn room(capacity: Capacity, sent: u64, size: u64) -> Result<(), &'static str> {
    match capacity {
        Capacity::Limit(limit) => {
            // 可以使用的總量是上限的 90%。以 u128 計算，避免溢位。
            let usable = u128::from(limit) * 9 / 10;
            if u128::from(sent) + u128::from(cost(size)) <= usable {
                Ok(())
            } else {
                Err("資源回收筒的容量不足")
            }
        }
        Capacity::Unset if sent == 0 => Ok(()),
        Capacity::Unset => Err("資源回收筒的容量還沒有設定"),
        Capacity::Unknown => Err("無法得知資源回收筒的容量"),
    }
}

/// 開啟的檔案的資料。
struct Stat {
    id: FileId,
    size: u64,
    modified: u64,
    attrs: u32,
}

enum OpenError {
    /// 這個路徑上沒有任何項目。
    Missing,
    /// 是資料夾或重新導向點。
    NotFile,
    Io(io::Error),
}

impl From<OpenError> for io::Error {
    fn from(e: OpenError) -> io::Error {
        match e {
            OpenError::Missing => io::Error::from(io::ErrorKind::NotFound),
            OpenError::NotFile => io::Error::other("不是一般檔案"),
            OpenError::Io(e) => e,
        }
    }
}

/// 以不跟隨重新導向點的方式開啟一個一般檔案。
fn open_file(path: &Path, access: u32) -> Result<(File, Stat), OpenError> {
    let file = OpenOptions::new()
        .access_mode(access)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => OpenError::Missing,
            _ => OpenError::Io(e),
        })?;
    let meta = file.metadata().map_err(OpenError::Io)?;
    let attrs = meta.file_attributes();
    if attrs & (FILE_ATTRIBUTE_REPARSE_POINT.0 | FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
        return Err(OpenError::NotFile);
    }
    let stat = Stat {
        id: file_id(&file).map_err(OpenError::Io)?,
        size: meta.len(),
        modified: meta.last_write_time(),
        attrs,
    };
    Ok((file, stat))
}

fn handle_of(file: &File) -> HANDLE {
    HANDLE(file.as_raw_handle())
}

fn file_id(file: &File) -> io::Result<FileId> {
    let mut info = FILE_ID_INFO::default();
    // SAFETY: handle 是開著的；輸出的結構和傳入的大小一致。
    unsafe {
        GetFileInformationByHandleEx(
            handle_of(file),
            FileIdInfo,
            &mut info as *mut _ as *mut _,
            size_of::<FILE_ID_INFO>() as u32,
        )
    }
    .map_err(to_io)?;
    Ok(FileId {
        volume: info.VolumeSerialNumber,
        index: info.FileId.Identifier,
    })
}

/// 實際開啟的位置是不是 `path`。無法查詢時視為不是。
fn in_place(path: &Path, file: &File) -> bool {
    final_path(handle_of(file)).is_ok_and(|p| opened_matches(path, &p))
}

/// 原本路徑的狀態。
enum Original {
    /// 識別碼相同的檔案仍然在原本的路徑。
    Same,
    /// 原本的路徑上沒有任何項目。
    Missing,
    /// 原本的路徑上是另一個項目，或無法確認。
    Other,
}

fn original(path: &Path, id: FileId) -> Original {
    match open_file(path, FILE_READ_ATTRIBUTES.0) {
        Ok((f, s)) if s.id == id && in_place(path, &f) => Original::Same,
        Err(OpenError::Missing) => Original::Missing,
        _ => Original::Other,
    }
}

/// 資源回收筒傳回的 `at` 是不是識別碼相同的另一個位置。`at` 如果就是原本的路徑或連結，
/// 代表檔案沒有移走，不算。
fn in_bin(at: &Path, id: FileId, path: &Path, link: &Path) -> bool {
    let Ok((f, s)) = open_file(at, FILE_READ_ATTRIBUTES.0) else {
        return false;
    };
    s.id == id
        && final_path(handle_of(&f))
            .is_ok_and(|p| !opened_matches(path, &p) && !opened_matches(link, &p))
}

/// 刪除永久連結。只有 `link` 仍然是 `id` 這個檔案，而且 `other` 這個另一個位置也是同一個
/// 檔案時才刪除。
fn delete_link(link: &Path, id: FileId, other: &Path, say: &mut dyn FnMut(&str)) -> io::Result<()> {
    let access = DELETE.0 | FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0;
    let (file, stat) = open_file(link, access)?;
    if stat.id != id || !in_place(link, &file) {
        return Err(io::Error::other("連結已經換成別的檔案"));
    }
    let (other_file, other_stat) = open_file(other, FILE_READ_ATTRIBUTES.0)?;
    let other_path = final_path(handle_of(&other_file))?;
    if other_stat.id != id || opened_matches(link, &other_path) {
        return Err(io::Error::other("無法確認另一個位置有同一個檔案"));
    }

    let result = mark_delete(handle_of(&file), stat.attrs);
    // 檔案系統不支援忽略唯讀屬性時，`mark_delete` 會清除屬性。屬性和另一個位置的檔案共用，
    // 所以要恢復。
    if stat.attrs & FILE_ATTRIBUTE_READONLY.0 != 0 {
        let cleared = file
            .metadata()
            .map(|m| m.file_attributes() & FILE_ATTRIBUTE_READONLY.0 == 0);
        if !matches!(cleared, Ok(false))
            && let Err(e) = set_attributes(&file, stat.attrs)
        {
            say(&format!("無法恢復唯讀屬性：{}：{e}", other.display()));
        }
    }
    result
}

fn set_attributes(file: &File, attrs: u32) -> io::Result<()> {
    // 時間欄位填 0 代表不改。
    let basic = FILE_BASIC_INFO {
        FileAttributes: attrs,
        ..Default::default()
    };
    // SAFETY: handle 是開著的，有 FILE_WRITE_ATTRIBUTES 權限；結構和大小一致。
    unsafe {
        SetFileInformationByHandle(
            handle_of(file),
            FileBasicInfo,
            &basic as *const _ as *const _,
            size_of::<FILE_BASIC_INFO>() as u32,
        )
    }
    .map_err(to_io)
}

/// 把 `from` 改名成 `to`。`to` 已經有項目時失敗，不覆寫。
fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    // 加上 `\\?\` 讓長路徑也能使用。兩個路徑都已經通過允許的根檢查。
    let wide = |p: &Path| -> Vec<u16> {
        let p: PathBuf = p.components().collect();
        r"\\?\"
            .encode_utf16()
            .chain(p.as_os_str().encode_wide())
            .chain([0])
            .collect()
    };
    let (from, to) = (wide(from), wide(to));
    // SAFETY: 兩個字串都以 0 結尾。旗標是 0，不會取代現有的項目，也不會改成複製。
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVE_FILE_FLAGS(0),
        )
    }
    .map_err(to_io)
}

/// 建立永久連結的函式，參數是原檔和連結。測試用它模擬無法建立連結。
type MakeLink<'a> = dyn Fn(&Path, &Path) -> io::Result<()> + 'a;

/// 移動過、還沒有決定結果的檔案。
struct Pending {
    file: LeftFile,
    link: PathBuf,
    result: Result<Recycled, BinError>,
}

impl Leftovers {
    /// 記錄解除安裝保留的檔案。沒有可以處理的檔案時是 `None`。
    pub(super) fn capture(
        kept_files: &[PathBuf],
        dirs: Vec<PathBuf>,
        begin: &RunBegin,
        roots: AllowedRoots,
    ) -> Option<Leftovers> {
        let same_path = |a: &Path, b: &Path| {
            let wide = |p: &Path| p.as_os_str().encode_wide().collect::<Vec<u16>>();
            eq_ci(&wide(a), &wide(b))
        };
        let mut files: Vec<LeftFile> = Vec::new();
        for path in kept_files {
            if roots.check_in_install_dir(path).is_err()
                || files.iter().any(|f| same_path(&f.path, path))
            {
                continue;
            }
            let Ok((handle, stat)) = open_file(path, FILE_READ_ATTRIBUTES.0) else {
                continue;
            };
            if !in_place(path, &handle) {
                continue;
            }
            files.push(LeftFile {
                path: path.clone(),
                id: stat.id,
                size: stat.size,
                modified: stat.modified,
            });
        }
        if files.is_empty() {
            return None;
        }
        let mut inside: Vec<PathBuf> = Vec::new();
        for dir in dirs {
            if roots.check_in_install_dir(&dir).is_ok()
                && !inside.iter().any(|d| same_path(d, &dir))
            {
                inside.push(dir);
            }
        }
        Some(Leftovers {
            files,
            dirs: inside,
            begin: begin.clone(),
            roots,
        })
    }

    /// 只能執行一次，所以取得自己的所有權。
    pub fn recycle(self, bin: &dyn Bin, say: &mut dyn FnMut(&str)) -> RecycleReport {
        self.run(bin, say, &|file, link| fs::hard_link(file, link))
    }

    fn run(
        mut self,
        bin: &dyn Bin,
        say: &mut dyn FnMut(&str),
        make_link: &MakeLink<'_>,
    ) -> RecycleReport {
        let mut report = RecycleReport {
            moved: 0,
            kept_files: Vec::new(),
            kept_dirs: Vec::new(),
        };

        // 第 1 到第 3 步：逐一建立連結並移動。
        let mut serial = 0u64;
        // 這一批已經送進資源回收筒的總量。
        let mut sent = 0u64;
        let mut pending = Vec::new();
        for file in std::mem::take(&mut self.files) {
            if !self.recheck(&file, &mut report, say) {
                continue;
            }
            // 放不下的檔案不建立連結，也不移動。後面較小的檔案仍然繼續處理。
            if let Err(text) = room(bin.capacity(&file.path), sent, file.size) {
                say(&format!("保留：{}：{text}", file.path.display()));
                report.kept_files.push((file.path, KeptWhy::NoBin));
                continue;
            }
            let Some(link) = link_file(&file, &mut serial, make_link, &mut report, say) else {
                continue;
            };
            let result = bin.recycle(&file.path);
            // 中止的操作沒有放進任何東西。其他結果無法確定，都算進總量。
            if !matches!(result, Err(BinError::WouldDelete)) {
                sent = sent.saturating_add(cost(file.size));
            }
            pending.push(Pending { file, link, result });
        }

        // 第 4 步：全部移動之後才決定結果，因為後面的檔案可能讓資源回收筒清除前面的檔案。
        for one in pending {
            settle(one, &mut report, say);
        }

        // 第 5、6 步。
        self.remove_dirs(&mut report, say);
        report
    }

    /// 第 1 步。傳回這個檔案是否要繼續處理。開啟的 handle 在傳回時關閉。
    fn recheck(
        &self,
        file: &LeftFile,
        report: &mut RecycleReport,
        say: &mut dyn FnMut(&str),
    ) -> bool {
        let path = &file.path;
        let mut keep = |why, text: &str| {
            say(&format!("保留：{}：{text}", path.display()));
            report.kept_files.push((path.clone(), why));
            false
        };
        if let Err(e) = self.roots.check_in_install_dir(path) {
            return keep(KeptWhy::Refused, &e.to_string());
        }
        // 要求刪除權限。別的程式不允許刪除時在這裡就失敗，不會建立之後刪不掉的連結。
        match open_file(path, DELETE.0 | FILE_GENERIC_READ.0) {
            Ok((handle, stat)) => {
                if !in_place(path, &handle) {
                    keep(KeptWhy::Refused, "實際開啟的位置不同")
                } else if stat.id != file.id
                    || stat.size != file.size
                    || stat.modified != file.modified
                {
                    keep(KeptWhy::Changed, "解除安裝之後又有變更")
                } else {
                    true
                }
            }
            Err(OpenError::Missing) => {
                say(&format!("已經不在了：{}", path.display()));
                false
            }
            Err(OpenError::NotFile) => keep(KeptWhy::Changed, "已經不是一般檔案"),
            Err(OpenError::Io(e)) => keep(KeptWhy::Failed, &e.to_string()),
        }
    }

    /// 第 5、6 步：清除空的資料夾，列出仍然有內容的資料夾。
    fn remove_dirs(&mut self, report: &mut RecycleReport, say: &mut dyn FnMut(&str)) {
        let mut kept = Vec::new();
        self.dirs
            .sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        for dir in &self.dirs {
            if let Err(e) = self.roots.check_in_install_dir(dir) {
                say(&format!("不處理資料夾：{}：{e}", dir.display()));
                continue;
            }
            match delete_empty_dir(dir) {
                Outcome::Kept(Why::NotEmpty) => kept.push(dir.clone()),
                o if o.is_problem() => say(&format!("資料夾 {}：{o}", dir.display())),
                _ => {}
            }
        }
        match remove_install_dir_if_ours(&self.begin, &self.roots) {
            Outcome::Done | Outcome::Skipped(_) => {
                kept.extend(remove_parents_if_ours(&self.begin, &self.roots));
            }
            Outcome::Kept(Why::NotEmpty) => kept.push(self.begin.install_dir.clone()),
            o if o.is_problem() => {
                say(&format!("資料夾 {}：{o}", self.begin.install_dir.display()))
            }
            _ => {}
        }
        // 因為保留的檔案而存在的資料夾不另外列出。
        kept.retain(|d| !report.kept_files.iter().any(|(f, _)| f.starts_with(d)));
        for dir in &kept {
            say(&format!("保留資料夾：{}", dir.display()));
        }
        report.kept_dirs = kept;
    }
}

/// 第 2 步：建立永久連結並確認它是同一個檔案。`None` 表示不移動這個檔案，原因已經記在
/// `report` 裡。
fn link_file(
    file: &LeftFile,
    serial: &mut u64,
    make_link: &MakeLink<'_>,
    report: &mut RecycleReport,
    say: &mut dyn FnMut(&str),
) -> Option<PathBuf> {
    let path = &file.path;
    let mut made = Err(io::Error::from(io::ErrorKind::AlreadyExists));
    for _ in 0..LINK_ATTEMPTS {
        let link = path.with_file_name(format!("{LINK_PREFIX}{}-{serial}", std::process::id()));
        *serial += 1;
        match make_link(path, &link) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => made = Err(e),
            other => {
                made = other.map(|()| link);
                break;
            }
        }
    }
    let link = match made {
        Ok(link) => link,
        Err(e) => {
            say(&format!("保留：{}：無法建立永久連結：{e}", path.display()));
            report.kept_files.push((path.clone(), KeptWhy::NoLink));
            return None;
        }
    };

    let why = match open_file(&link, FILE_READ_ATTRIBUTES.0) {
        Ok((_, stat)) if stat.id == file.id => return Some(link),
        // 建立連結之前路徑上的檔案被換掉了。原本的路徑仍然是連結指向的檔案時才刪除連結，
        // 否則連結可能是那個檔案唯一的位置。
        Ok((_, stat)) => {
            if let Err(e) = delete_link(&link, stat.id, path, say) {
                say(&format!("保留連結：{}：{e}", link.display()));
                report.kept_files.push((link, KeptWhy::Failed));
            }
            KeptWhy::Changed
        }
        Err(e) => {
            let e = io::Error::from(e);
            say(&format!("保留連結：{}：無法確認：{e}", link.display()));
            report.kept_files.push((link, KeptWhy::NoLink));
            KeptWhy::NoLink
        }
    };
    say(&format!("保留：{}：連結不是同一個檔案", path.display()));
    report.kept_files.push((path.clone(), why));
    None
}

/// 第 4 步：決定一個檔案的結果。
fn settle(one: Pending, report: &mut RecycleReport, say: &mut dyn FnMut(&str)) {
    let Pending { file, link, result } = one;
    let path = &file.path;

    if let Ok(Recycled::At(at)) = &result
        && in_bin(at, file.id, path, &link)
    {
        report.moved += 1;
        say(&format!("已移到資源回收筒：{}", path.display()));
        if let Err(e) = delete_link(&link, file.id, at, say) {
            say(&format!("無法刪除連結：{}：{e}", link.display()));
            report.kept_files.push((link, KeptWhy::Failed));
        }
        return;
    }

    let cause = match &result {
        Ok(Recycled::At(at)) => format!("無法確認資源回收筒裡的檔案 {}", at.display()),
        Ok(Recycled::Vanished) => "資源回收筒沒有新項目".to_string(),
        Err(BinError::WouldDelete) => "會永久刪除，已經中止".to_string(),
        Err(BinError::Other(e)) => e.to_string(),
    };
    match original(path, file.id) {
        Original::Same => {
            let why = match result {
                Err(BinError::WouldDelete) => KeptWhy::NoBin,
                _ => KeptWhy::Failed,
            };
            say(&format!("保留：{}：{cause}", path.display()));
            report.kept_files.push((path.clone(), why));
            if let Err(e) = delete_link(&link, file.id, path, say) {
                say(&format!("無法刪除連結：{}：{e}", link.display()));
                report.kept_files.push((link, KeptWhy::Failed));
            }
        }
        Original::Missing => match rename_no_replace(&link, path) {
            Ok(()) => {
                say(&format!("已用連結恢復：{}：{cause}", path.display()));
                report.kept_files.push((path.clone(), KeptWhy::NoBin));
            }
            Err(e) => {
                say(&format!(
                    "無法恢復 {}，內容在 {}：{cause}；{e}",
                    path.display(),
                    link.display()
                ));
                report.kept_files.push((link, KeptWhy::NoBin));
            }
        },
        Original::Other => {
            say(&format!(
                "{} 已經是另一個項目，內容在 {}：{cause}",
                path.display(),
                link.display()
            ));
            report.kept_files.push((link, KeptWhy::NoBin));
        }
    }
}
