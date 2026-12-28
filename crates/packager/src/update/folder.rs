//! 建立、鎖定和刪除更新資料夾（ADR-0021）。
//!
//! 這裡的程式會刪除檔案和資料夾。刪除只在持有鎖定時進行，只刪除固定名稱的檔案和空的
//! 資料夾，不遞迴刪除。

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use ui::product::PRODUCT_NAME;
use windows::Win32::Foundation::{ERROR_SHARING_VIOLATION, HANDLE};
use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_FLAGS_AND_ATTRIBUTES, FILE_NAME_NORMALIZED, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GETFINALPATHNAMEBYHANDLE_FLAGS, GetFinalPathNameByHandleW, SetFileAttributesW, VOLUME_NAME_DOS,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath};
use windows::core::PCWSTR;

pub const MANIFEST: &str = "update.json";
pub const SIGNATURE: &str = "update.json.sig";
pub const SETUP: &str = "setup.exe";
pub const UPDATER: &str = "updater.exe";

/// 更新資料夾中可以出現的全部檔案名稱。
const NAMES: [&str; 4] = [MANIFEST, SIGNATURE, SETUP, UPDATER];
const FOLDER_NAME: &str = "Update";
const LOCK_NAME: &str = "update.lock";

/// 更新資料夾和鎖定檔的位置。
#[derive(Clone, Debug)]
pub struct Place {
    dir: PathBuf,
    lock: PathBuf,
}

/// 已經建立並鎖定的更新資料夾。
#[derive(Debug)]
pub struct Folder {
    place: Place,
    // 欄位依照宣告順序釋放，所以資料夾的 handle 要放在鎖定檔之前。
    handle: File,
    lock: File,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cleaned {
    /// 資料夾本來就不存在，或已經刪除。
    Gone,
    /// 有不認得的項目，所以保留資料夾。
    Kept,
    /// 其他程式正在使用更新資料夾，沒有修改任何東西。只有 `Place::clean` 會傳回。
    Busy,
}

#[derive(Debug)]
pub enum FolderError {
    /// 其他程式正在更新。
    Busy,
    /// 路徑是重新導向點、檔案，或實際位置不同。
    Unsafe,
    /// 保留了不認得的項目，所以不能建立空的資料夾。
    Kept,
    Io(io::Error),
}

impl From<io::Error> for FolderError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl Place {
    /// 目前使用者的位置。取不到系統資料夾時是 `None`。
    pub fn for_user() -> Option<Self> {
        // SAFETY: 回傳的字串由系統配置，讀完立刻用 CoTaskMemFree 釋放。
        let local = unsafe {
            let pwstr =
                SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DONT_VERIFY, None).ok()?;
            let local = OsString::from_wide(pwstr.as_wide());
            CoTaskMemFree(Some(pwstr.0 as *const _));
            PathBuf::from(local)
        };
        Some(Self::at(&local.join(PRODUCT_NAME)))
    }

    /// `base` 相當於 `%LOCALAPPDATA%\Dew`。這個模組以外只有測試可以直接指定位置。
    pub(super) fn at(base: &Path) -> Self {
        Self {
            dir: base.join(FOLDER_NAME),
            lock: base.join(LOCK_NAME),
        }
    }

    /// `%LOCALAPPDATA%\Dew`。
    fn base(&self) -> &Path {
        self.dir
            .parent()
            .expect("更新資料夾的路徑由上一層和固定名稱組成")
    }

    /// 取得鎖定，清除上次留下的檔案，再建立空的資料夾。
    pub fn create(&self) -> Result<Folder, FolderError> {
        fs::create_dir_all(self.base())?;
        let lock = self.acquire()?;
        if self.delete()? == Cleaned::Kept {
            return Err(FolderError::Kept);
        }
        fs::create_dir(&self.dir)?;
        let handle = self
            .open_checked()?
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        Ok(Folder {
            place: self.clone(),
            handle,
            lock,
        })
    }

    /// 以繼承的鎖定檔接手已經建立的更新資料夾，不刪除任何東西。
    pub fn adopt(&self, lock: File) -> Result<Folder, FolderError> {
        if !plain(lock.metadata()?.file_attributes(), false)
            || !same_path(&self.expected(LOCK_NAME)?, &final_path(&lock)?)
        {
            return Err(FolderError::Unsafe);
        }
        let handle = self
            .open_checked()?
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        Ok(Folder {
            place: self.clone(),
            handle,
            lock,
        })
    }

    /// `name` 在上一層資料夾的實際位置之下應有的路徑。
    fn expected(&self, name: &str) -> io::Result<Vec<u16>> {
        // 上一層跟隨重新導向點，因為使用者可能把 `%LOCALAPPDATA%` 移到其他位置。
        let mut expected = final_path(&open_followed(self.base())?)?;
        if expected.last() != Some(&u16::from(b'\\')) {
            expected.push(u16::from(b'\\'));
        }
        expected.extend(OsString::from(name).encode_wide());
        Ok(expected)
    }

    /// 清除上次留下的資料夾。更新正在進行時不處理。
    pub fn clean(&self) -> Result<Cleaned, FolderError> {
        // 不跟隨重新導向點，只確認這個名稱是否存在。
        match fs::symlink_metadata(&self.dir) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Cleaned::Gone),
            Err(e) => return Err(e.into()),
        }
        let _lock = match self.acquire() {
            Ok(lock) => lock,
            Err(FolderError::Busy) => return Ok(Cleaned::Busy),
            Err(e) => return Err(e),
        };
        self.delete()
    }

    /// 取得鎖定。鎖定檔不截斷、不寫入，也不刪除。
    fn acquire(&self) -> Result<File, FolderError> {
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(&self.lock);
        let file = match opened {
            Ok(file) => file,
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32) => {
                return Err(FolderError::Busy);
            }
            Err(e) => {
                // 資料夾和 junction 在這裡就無法開啟，另外確認類型。
                let unsafe_kind = fs::symlink_metadata(&self.lock)
                    .is_ok_and(|m| !plain(m.file_attributes(), false));
                return Err(if unsafe_kind {
                    FolderError::Unsafe
                } else {
                    e.into()
                });
            }
        };
        if !plain(file.metadata()?.file_attributes(), false) {
            return Err(FolderError::Unsafe);
        }
        Ok(file)
    }

    /// 開啟更新資料夾並確認類型和實際位置。不存在時是 `None`。
    ///
    /// 傳回的 handle 開啟期間，資料夾不能改名和刪除。
    fn open_checked(&self) -> Result<Option<File>, FolderError> {
        // 要有讀取資料的權限，共用模式才會生效。只讀取屬性時不會阻止改名。
        let opened = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(&self.dir);
        let dir = match opened {
            Ok(dir) => dir,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if !plain(dir.metadata()?.file_attributes(), true) {
            return Err(FolderError::Unsafe);
        }
        if !same_path(&self.expected(FOLDER_NAME)?, &final_path(&dir)?) {
            return Err(FolderError::Unsafe);
        }
        Ok(Some(dir))
    }

    /// 刪除更新資料夾。呼叫端必須已經持有鎖定。
    fn delete(&self) -> Result<Cleaned, FolderError> {
        let Some(handle) = self.open_checked()? else {
            return Ok(Cleaned::Gone);
        };
        // 全部項目都確認之後才開始刪除。
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let known = NAMES.iter().any(|known| name.eq_ignore_ascii_case(known));
            // `DirEntry::metadata` 在 Windows 上不跟隨重新導向點。
            if !known || !plain(entry.metadata()?.file_attributes(), false) {
                return Ok(Cleaned::Kept);
            }
        }
        for name in NAMES {
            delete_file(&self.dir.join(name))?;
        }
        drop(handle);
        match fs::remove_dir(&self.dir) {
            Ok(()) => Ok(Cleaned::Gone),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Cleaned::Gone),
            Err(e) => Err(e.into()),
        }
    }
}

impl Folder {
    /// `name` 只能是固定的四個檔案名稱，否則 panic。
    pub fn path(&self, name: &str) -> PathBuf {
        assert!(NAMES.contains(&name), "不是更新資料夾的檔案名稱：{name}");
        self.place.dir.join(name)
    }

    /// 建立新的檔案。已經存在時傳回錯誤。可以讀取和寫入，開啟期間只允許其他程式讀取。
    pub fn create_file(&self, name: &str) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(self.path(name))
    }

    /// 鎖定檔的 handle，啟動更新程式時交給它。
    pub fn lock(&self) -> &File {
        &self.lock
    }

    /// 刪除資料夾和檔案，再釋放鎖定。
    pub fn remove(self) -> Result<Cleaned, FolderError> {
        let Folder {
            place,
            handle,
            lock,
        } = self;
        drop(handle);
        let result = place.delete();
        drop(lock);
        result
    }
}

/// 不是重新導向點，而且是不是資料夾和 `dir` 相同。
fn plain(attributes: u32, dir: bool) -> bool {
    attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
        && (attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0) == dir
}

/// 刪除一個檔案。不存在時略過。唯讀的檔案先取消唯讀。
fn delete_file(path: &Path) -> io::Result<()> {
    let attributes = match fs::symlink_metadata(path) {
        Ok(meta) => meta.file_attributes(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if attributes & FILE_ATTRIBUTE_READONLY.0 != 0 {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let rest = attributes & !FILE_ATTRIBUTE_READONLY.0;
        let rest = if rest == 0 {
            FILE_ATTRIBUTE_NORMAL
        } else {
            FILE_FLAGS_AND_ATTRIBUTES(rest)
        };
        // SAFETY: wide 以 0 結尾，而且在呼叫期間有效。
        unsafe { SetFileAttributesW(PCWSTR(wide.as_ptr()), rest) }?;
    }
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// 開啟資料夾以取得實際位置，跟隨重新導向點。
pub(super) fn open_followed(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
}

/// `GetFinalPathNameByHandleW` 的結果，不含結尾的 0。
pub(super) fn final_path(file: &File) -> io::Result<Vec<u16>> {
    let mut buf = vec![0u16; 300];
    loop {
        // SAFETY: handle 在 `file` 存在期間有效，緩衝區的長度由切片提供。
        let n = unsafe {
            GetFinalPathNameByHandleW(
                HANDLE(file.as_raw_handle()),
                &mut buf,
                GETFINALPATHNAMEBYHANDLE_FLAGS(FILE_NAME_NORMALIZED.0 | VOLUME_NAME_DOS.0),
            )
        } as usize;
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        if n < buf.len() {
            buf.truncate(n);
            return Ok(buf);
        }
        buf = vec![0u16; n + 1];
    }
}

/// 不分大小寫比對兩個路徑。
pub(super) fn same_path(a: &[u16], b: &[u16]) -> bool {
    // SAFETY: 兩個切片在呼叫期間有效，長度由切片提供。
    unsafe { CompareStringOrdinal(a, b, true) == CSTR_EQUAL }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// 暫存資料夾，離開範圍時清除。
    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("dew-update-folder-test-{}-{n}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        /// 相當於 `%LOCALAPPDATA%\Dew`，尚未建立。
        fn base(&self) -> PathBuf {
            self.0.join("Dew")
        }

        fn place(&self) -> Place {
            Place::at(&self.base())
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            // 標準函式庫的遞迴刪除不跟隨 junction。這裡只清除測試自己的資料夾。
            let _ = fs::remove_dir_all(&self.0);
        }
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

    /// 在 `dir` 放入四個固定名稱的檔案，內容是檔名。
    fn fill(dir: &Path) {
        for name in NAMES {
            fs::write(dir.join(name), name).unwrap();
        }
    }

    fn assert_filled(dir: &Path) {
        for name in NAMES {
            assert_eq!(fs::read(dir.join(name)).unwrap(), name.as_bytes(), "{name}");
        }
    }

    fn set_readonly(path: &Path) {
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).unwrap();
    }

    #[test]
    fn 沒有資料夾時清除不建立任何東西() {
        let temp = Temp::new();
        assert!(matches!(temp.place().clean(), Ok(Cleaned::Gone)));
        assert!(!temp.base().exists());

        fs::create_dir(temp.base()).unwrap();
        assert!(matches!(temp.place().clean(), Ok(Cleaned::Gone)));
        assert_eq!(fs::read_dir(temp.base()).unwrap().count(), 0);
    }

    #[test]
    fn 建立空的資料夾和四個檔案() {
        let temp = Temp::new();
        let folder = temp.place().create().unwrap();
        let dir = temp.base().join("Update");
        assert!(dir.is_dir());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        assert_eq!(folder.lock().metadata().unwrap().len(), 0);
        for name in NAMES {
            assert_eq!(folder.path(name), dir.join(name));
            let mut file = folder.create_file(name).unwrap();
            file.write_all(b"x").unwrap();
            assert_eq!(fs::read(folder.path(name)).unwrap(), b"x");
            assert!(OpenOptions::new().write(true).open(dir.join(name)).is_err());
            drop(file);
            let again = folder.create_file(name).unwrap_err();
            assert_eq!(again.kind(), io::ErrorKind::AlreadyExists);
        }
    }

    #[test]
    fn 其他名稱會_panic() {
        let temp = Temp::new();
        let folder = temp.place().create().unwrap();
        for name in ["../x", "x", "Setup.exe", ""] {
            assert!(catch_unwind(AssertUnwindSafe(|| folder.path(name))).is_err());
            assert!(catch_unwind(AssertUnwindSafe(|| folder.create_file(name))).is_err());
        }
        assert!(!temp.base().join("x").exists());
    }

    #[test]
    fn 移除資料夾時保留其他檔案() {
        let temp = Temp::new();
        let folder = temp.place().create().unwrap();
        fs::write(temp.base().join("settings.json"), "keep").unwrap();
        for name in NAMES {
            folder.create_file(name).unwrap();
        }
        assert!(matches!(folder.remove(), Ok(Cleaned::Gone)));
        assert!(!temp.base().join("Update").exists());
        assert!(temp.base().join("update.lock").is_file());
        assert_eq!(
            fs::read(temp.base().join("settings.json")).unwrap(),
            b"keep"
        );
    }

    #[test]
    fn 鎖定檔的內容不改變() {
        let temp = Temp::new();
        fs::create_dir(temp.base()).unwrap();
        fs::write(temp.base().join("update.lock"), "old").unwrap();
        let folder = temp.place().create().unwrap();
        assert!(matches!(folder.remove(), Ok(Cleaned::Gone)));
        assert_eq!(fs::read(temp.base().join("update.lock")).unwrap(), b"old");
    }

    #[test]
    fn 建立時清除上次留下的檔案() {
        let temp = Temp::new();
        let dir = temp.base().join("Update");
        fs::create_dir_all(&dir).unwrap();
        fill(&dir);
        // 名稱比對不分大小寫。
        fs::rename(dir.join(SETUP), dir.join("SETUP.EXE")).unwrap();
        set_readonly(&dir.join(UPDATER));
        let folder = temp.place().create().unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        drop(folder);

        fill(&dir);
        set_readonly(&dir.join(SETUP));
        assert!(matches!(temp.place().clean(), Ok(Cleaned::Gone)));
        assert!(!dir.exists());
    }

    #[test]
    fn 有不認得的項目時全部保留() {
        for extra in ["file", "folder", "setup-folder"] {
            let temp = Temp::new();
            let dir = temp.base().join("Update");
            fs::create_dir_all(&dir).unwrap();
            fill(&dir);
            match extra {
                "file" => fs::write(dir.join("other.txt"), "other").unwrap(),
                "folder" => fs::create_dir(dir.join("other")).unwrap(),
                _ => {
                    fs::remove_file(dir.join(SETUP)).unwrap();
                    fs::create_dir(dir.join(SETUP)).unwrap();
                }
            }
            let before = fs::read_dir(&dir).unwrap().count();
            assert!(matches!(temp.place().clean(), Ok(Cleaned::Kept)), "{extra}");
            assert!(
                matches!(temp.place().create(), Err(FolderError::Kept)),
                "{extra}"
            );
            assert_eq!(fs::read_dir(&dir).unwrap().count(), before, "{extra}");
            for name in NAMES {
                if extra != "setup-folder" || name != SETUP {
                    assert_eq!(fs::read(dir.join(name)).unwrap(), name.as_bytes());
                }
            }
        }
    }

    #[test]
    fn 更新資料夾是_junction_時不刪除() {
        let temp = Temp::new();
        let target = temp.0.join("target");
        fs::create_dir(&target).unwrap();
        fill(&target);
        fs::create_dir(temp.base()).unwrap();
        let dir = temp.base().join("Update");
        junction(&dir, &target);
        assert!(matches!(temp.place().clean(), Err(FolderError::Unsafe)));
        assert!(matches!(temp.place().create(), Err(FolderError::Unsafe)));
        assert_filled(&target);
        let meta = fs::symlink_metadata(&dir).unwrap();
        assert_ne!(meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0, 0);
    }

    #[test]
    fn 更新資料夾的位置是檔案時不刪除() {
        let temp = Temp::new();
        fs::create_dir(temp.base()).unwrap();
        let dir = temp.base().join("Update");
        fs::write(&dir, "file").unwrap();
        assert!(matches!(temp.place().clean(), Err(FolderError::Unsafe)));
        assert!(matches!(temp.place().create(), Err(FolderError::Unsafe)));
        assert_eq!(fs::read(&dir).unwrap(), b"file");
    }

    #[test]
    fn 鎖定檔的位置是資料夾或_junction_時拒絕() {
        for kind in ["folder", "junction"] {
            let temp = Temp::new();
            let dir = temp.base().join("Update");
            fs::create_dir_all(&dir).unwrap();
            fill(&dir);
            let lock = temp.base().join("update.lock");
            if kind == "folder" {
                fs::create_dir(&lock).unwrap();
            } else {
                let target = temp.0.join("target");
                fs::create_dir(&target).unwrap();
                junction(&lock, &target);
            }
            assert!(
                matches!(temp.place().clean(), Err(FolderError::Unsafe)),
                "{kind}"
            );
            assert_filled(&dir);
        }
    }

    #[test]
    fn hard_link_的另一個連結保留() {
        let temp = Temp::new();
        let dir = temp.base().join("Update");
        fs::create_dir_all(&dir).unwrap();
        let other = temp.0.join("other.exe");
        fs::write(&other, "linked").unwrap();
        fs::hard_link(&other, dir.join(SETUP)).unwrap();
        assert!(matches!(temp.place().clean(), Ok(Cleaned::Gone)));
        assert!(!dir.exists());
        assert_eq!(fs::read(&other).unwrap(), b"linked");
    }

    #[test]
    fn 鎖定期間其他呼叫不修改任何東西() {
        let temp = Temp::new();
        let place = temp.place();
        let folder = place.create().unwrap();
        let dir = temp.base().join("Update");
        fill(&dir);
        assert!(matches!(place.create(), Err(FolderError::Busy)));
        assert!(matches!(place.clean(), Ok(Cleaned::Busy)));
        assert_filled(&dir);
        drop(folder);
        // 沒有呼叫 `remove` 時檔案保留。
        assert_filled(&dir);
        let folder = place.create().unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        assert!(matches!(folder.remove(), Ok(Cleaned::Gone)));
    }

    #[test]
    fn 接手已經建立的資料夾時保留檔案() {
        let temp = Temp::new();
        let place = temp.place();
        let folder = place.create().unwrap();
        let dir = temp.base().join("Update");
        fill(&dir);
        let lock = folder.lock().try_clone().unwrap();
        drop(folder);
        let adopted = place.adopt(lock).unwrap();
        assert_filled(&dir);
        assert!(matches!(place.create(), Err(FolderError::Busy)));
        assert!(fs::rename(&dir, temp.base().join("Renamed")).is_err());
        drop(adopted);
        assert_filled(&dir);
        assert!(place.create().is_ok());
    }

    #[test]
    fn 鎖定檔不正確時不能接手() {
        let temp = Temp::new();
        let place = temp.place();
        drop(place.create().unwrap());
        let dir = temp.base().join("Update");
        fill(&dir);
        let other = temp.base().join("other.lock");
        fs::write(&other, "").unwrap();
        let elsewhere = temp.0.join("update.lock");
        fs::write(&elsewhere, "").unwrap();
        for path in [&other, &elsewhere] {
            let file = File::open(path).unwrap();
            assert!(
                matches!(place.adopt(file), Err(FolderError::Unsafe)),
                "{path:?}"
            );
        }
        // 資料夾的 handle 也不能當作鎖定檔。
        let folder_handle = open_followed(&temp.base()).unwrap();
        assert!(place.adopt(folder_handle).is_err());
        assert_filled(&dir);
    }

    #[test]
    fn 沒有更新資料夾時不能接手() {
        let temp = Temp::new();
        fs::create_dir(temp.base()).unwrap();
        fs::write(temp.base().join("update.lock"), "").unwrap();
        let lock = File::open(temp.base().join("update.lock")).unwrap();
        assert!(matches!(
            temp.place().adopt(lock),
            Err(FolderError::Io(e)) if e.kind() == io::ErrorKind::NotFound
        ));
        assert!(!temp.base().join("Update").exists());
    }

    #[test]
    fn 更新資料夾是_junction_時不能接手() {
        let temp = Temp::new();
        let target = temp.0.join("target");
        fs::create_dir(&target).unwrap();
        fill(&target);
        fs::create_dir(temp.base()).unwrap();
        fs::write(temp.base().join("update.lock"), "").unwrap();
        junction(&temp.base().join("Update"), &target);
        let lock = File::open(temp.base().join("update.lock")).unwrap();
        assert!(matches!(temp.place().adopt(lock), Err(FolderError::Unsafe)));
        assert_filled(&target);
    }

    #[test]
    fn 持有時資料夾不能改名() {
        let temp = Temp::new();
        let folder = temp.place().create().unwrap();
        let dir = temp.base().join("Update");
        let renamed = temp.base().join("Renamed");
        assert!(fs::rename(&dir, &renamed).is_err());
        assert!(dir.is_dir());
        drop(folder);
        fs::rename(&dir, &renamed).unwrap();
    }

    #[test]
    fn 檔案被其他程式開啟時傳回錯誤() {
        let temp = Temp::new();
        let dir = temp.base().join("Update");
        fs::create_dir_all(&dir).unwrap();
        fill(&dir);
        let held = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(dir.join(UPDATER))
            .unwrap();
        assert!(matches!(temp.place().clean(), Err(FolderError::Io(_))));
        assert!(dir.join(UPDATER).is_file());
        drop(held);
        assert!(matches!(temp.place().clean(), Ok(Cleaned::Gone)));
    }

    #[test]
    fn 上層是_junction_時可以建立和刪除() {
        let temp = Temp::new();
        let real = temp.0.join("real");
        fs::create_dir(&real).unwrap();
        let link = temp.0.join("link");
        junction(&link, &real);
        // `%LOCALAPPDATA%` 是 junction，以及 `Dew` 本身是 junction。
        let other = temp.0.join("other");
        fs::create_dir(&other).unwrap();
        let linked_base = temp.0.join("linked-base");
        junction(&linked_base, &other);
        for base in [link.join("Dew"), linked_base] {
            let place = Place::at(&base);
            let folder = place.create().unwrap();
            folder.create_file(SETUP).unwrap();
            assert!(matches!(folder.remove(), Ok(Cleaned::Gone)));
            drop(place.create().unwrap());
            assert!(matches!(place.clean(), Ok(Cleaned::Gone)));
            assert!(!base.join("Update").exists());
        }
    }
}
