//! 判斷目前的 Dew 是否由安裝檔安裝，以及安裝的範圍（ADR-0021）。只讀取登錄表。

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use builder::app_id_from;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows::core::{HSTRING, w};

use super::folder::{final_path, open_followed, same_path};
use super::verify::PRODUCT_ID;

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
/// `InstallLocation` 最多幾個字元，不含結尾的 0。
const MAX_CHARS: usize = 32767;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    CurrentUser,
    AllUsers,
}

impl Scope {
    /// 安裝檔的參數，分別是 `/currentuser` 和 `/allusers`。
    pub fn argument(self) -> &'static str {
        match self {
            Self::CurrentUser => "/currentuser",
            Self::AllUsers => "/allusers",
        }
    }
}

/// 目前的程式由安裝檔安裝時傳回範圍。壓縮檔版本和無法確認時是 `None`。
pub fn scope() -> Option<Scope> {
    let exe = std::env::current_exe().ok()?;
    matching_scope(
        (HKEY_CURRENT_USER, UNINSTALL),
        (HKEY_LOCAL_MACHINE, UNINSTALL),
        &app_id_from(PRODUCT_ID),
        exe.parent()?,
    )
}

/// 只有一個範圍的 `InstallLocation` 是 `dir` 時傳回那個範圍。
/// `user` 和 `machine` 是登錄表的根和上層機碼。
fn matching_scope(
    user: (HKEY, &str),
    machine: (HKEY, &str),
    app_id: &str,
    dir: &Path,
) -> Option<Scope> {
    let dir = actual_folder(dir)?;
    let matches = |(root, parent): (HKEY, &str)| {
        install_location(root, &format!(r"{parent}\{app_id}"))
            .and_then(|location| actual_folder(&location))
            .is_some_and(|location| same_path(&location, &dir))
    };
    match (matches(user), matches(machine)) {
        (true, false) => Some(Scope::CurrentUser),
        (false, true) => Some(Scope::AllUsers),
        _ => None,
    }
}

/// 資料夾的實際位置。無法開啟或不是資料夾時是 `None`。
pub(super) fn actual_folder(path: &Path) -> Option<Vec<u16>> {
    let file = open_followed(path).ok()?;
    if !file.metadata().ok()?.is_dir() {
        return None;
    }
    final_path(&file).ok()
}

/// 讀取 `InstallLocation`。內容不符合要求時視為沒有這筆紀錄。
fn install_location(root: HKEY, key: &str) -> Option<PathBuf> {
    let mut handle = HKEY::default();
    // SAFETY: handle 是本地的輸出變數。
    let opened = unsafe {
        RegOpenKeyExW(
            root,
            &HSTRING::from(key),
            None,
            KEY_READ | KEY_WOW64_64KEY,
            &mut handle,
        )
    };
    if opened != ERROR_SUCCESS {
        return None;
    }
    // 多留一個字元給結尾的 0。內容更長時查詢會失敗。
    let mut buf = vec![0u16; MAX_CHARS + 1];
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: handle 已經開啟。size 是緩衝區的位元組數。
    let read = unsafe {
        RegQueryValueExW(
            handle,
            w!("InstallLocation"),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    // SAFETY: handle 由上面開啟，只關閉一次。關閉失敗不影響已經讀到的內容。
    let _ = unsafe { RegCloseKey(handle) };
    if read != ERROR_SUCCESS || kind != REG_SZ || !size.is_multiple_of(2) {
        return None;
    }
    let mut value = &buf[..size as usize / 2];
    while let Some(rest) = value.strip_suffix(&[0]) {
        value = rest;
    }
    if value.is_empty() || value.len() > MAX_CHARS || value.contains(&0) {
        return None;
    }
    let path = PathBuf::from(OsString::from_wide(value));
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Registry::{
        KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, RegCreateKeyExW, RegDeleteTreeW,
        RegSetValueExW,
    };

    const APP: &str = "app-id";

    /// 測試用的登錄表機碼和暫存資料夾，離開範圍時清除。
    struct Fixture {
        key: String,
        user: String,
        machine: String,
        temp: PathBuf,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let pid = std::process::id();
            let key = format!(r"Software\Dew-Test-{pid}-{name}");
            let temp = std::env::temp_dir().join(format!("dew-update-installed-test-{pid}-{name}"));
            fs::create_dir(&temp).unwrap();
            Self {
                user: format!(r"{key}\User"),
                machine: format!(r"{key}\Machine"),
                key,
                temp,
            }
        }

        fn folder(&self, name: &str) -> PathBuf {
            let path = self.temp.join(name);
            fs::create_dir_all(&path).unwrap();
            path
        }

        fn scope(&self, dir: &Path) -> Option<Scope> {
            matching_scope(
                (HKEY_CURRENT_USER, &self.user),
                (HKEY_CURRENT_USER, &self.machine),
                APP,
                dir,
            )
        }

        fn set_bytes(&self, parent: &str, kind: REG_VALUE_TYPE, data: &[u8]) {
            let mut handle = HKEY::default();
            // SAFETY: handle 是本地的輸出變數，機碼位於測試自己的名稱底下。
            let created = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    &HSTRING::from(format!(r"{parent}\{APP}")),
                    None,
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_WRITE | KEY_WOW64_64KEY,
                    None,
                    &mut handle,
                    None,
                )
            };
            assert_eq!(created, ERROR_SUCCESS);
            // SAFETY: handle 已經開啟。
            let set =
                unsafe { RegSetValueExW(handle, w!("InstallLocation"), None, kind, Some(data)) };
            // SAFETY: handle 只關閉一次。
            let _ = unsafe { RegCloseKey(handle) };
            assert_eq!(set, ERROR_SUCCESS);
        }

        fn set(&self, parent: &str, value: impl AsRef<std::ffi::OsStr>) {
            let data: Vec<u8> = value
                .as_ref()
                .encode_wide()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect();
            self.set_bytes(parent, REG_SZ, &data);
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            // SAFETY: 只刪除測試自己建立的機碼。
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.key)) };
            let _ = fs::remove_dir_all(&self.temp);
        }
    }

    #[test]
    fn 兩個範圍的組合() {
        let fixture = Fixture::new("scopes");
        let app = fixture.folder("App");
        let other = fixture.folder("Other");
        // 兩個機碼都不存在。
        assert_eq!(fixture.scope(&app), None);
        for (user, machine, expected) in [
            (&app, &other, Some(Scope::CurrentUser)),
            (&other, &app, Some(Scope::AllUsers)),
            (&app, &app, None),
            (&other, &other, None),
        ] {
            fixture.set(&fixture.user, user);
            fixture.set(&fixture.machine, machine);
            assert_eq!(fixture.scope(&app), expected, "{user:?} {machine:?}");
        }
    }

    #[test]
    fn 路徑的比對() {
        let fixture = Fixture::new("paths");
        let app = fixture.folder(r"Parent\App");
        let longer = fixture.folder(r"Parent\App2");
        let shorter = fixture.folder(r"Parent\Ap");
        let upper = app.to_str().unwrap().to_uppercase();
        let slash = format!(r"{}\", app.to_str().unwrap());
        for value in [upper, slash] {
            fixture.set(&fixture.user, &value);
            assert_eq!(fixture.scope(&app), Some(Scope::CurrentUser), "{value}");
        }
        for value in [
            app.parent().unwrap().to_path_buf(),
            longer,
            shorter,
            fixture.temp.join("missing"),
        ] {
            fixture.set(&fixture.user, &value);
            assert_eq!(fixture.scope(&app), None, "{value:?}");
        }
    }

    #[test]
    fn 不符合要求的_install_location() {
        let fixture = Fixture::new("values");
        let app = fixture.folder("App");
        // 先寫入正確的值再刪除，讓機碼存在但沒有這個值。
        fixture.set(&fixture.user, &app);
        // SAFETY: 只刪除測試自己建立的值。
        let deleted = unsafe {
            windows::Win32::System::Registry::RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(format!(r"{}\{APP}", fixture.user)),
                w!("InstallLocation"),
            )
        };
        assert_eq!(deleted, ERROR_SUCCESS);
        assert_eq!(fixture.scope(&app), None);

        fixture.set_bytes(&fixture.user, REG_DWORD, &1u32.to_le_bytes());
        assert_eq!(fixture.scope(&app), None);
        fixture.set_bytes(&fixture.user, REG_SZ, &[]);
        assert_eq!(fixture.scope(&app), None);
        for value in ["", "App", r".\App", r"\App"] {
            fixture.set(&fixture.user, value);
            assert_eq!(fixture.scope(&app), None, "{value:?}");
        }
        fixture.set(&fixture.user, format!(r"C:\{}", "a".repeat(MAX_CHARS)));
        assert_eq!(fixture.scope(&app), None);
    }

    #[test]
    fn 安裝檔的參數() {
        assert_eq!(Scope::CurrentUser.argument(), "/currentuser");
        assert_eq!(Scope::AllUsers.argument(), "/allusers");
    }

    #[test]
    fn app_id_固定() {
        assert_eq!(app_id_from(PRODUCT_ID), "3e4ad92cad5dfcae06fcd5c638483bff");
    }
}
