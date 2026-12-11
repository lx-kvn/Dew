//! 環境（Env）：跟範圍有關的路徑和登錄表根位置，集中由這裡算出來（ADR-0006）。
//! 測試時可以整個換成暫存位置。

use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Programs, FOLDERID_UserProgramFiles, KF_FLAG_DEFAULT,
    SHGetKnownFolderPath,
};
use windows::core::GUID;

use crate::product::PRODUCT_NAME;

/// 安裝範圍。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    CurrentUser, // 之後加 AllUsers
}

/// 一次安裝會用到的系統位置。
#[derive(Clone, Debug)]
pub struct Env {
    pub scope: Scope,
    /// 預設安裝位置的上層，例如 %LOCALAPPDATA%\Programs
    pub programs_dir: PathBuf,
    /// 開始功能表的「程式集」資料夾，例如 %APPDATA%\Microsoft\Windows\Start Menu\Programs
    pub start_menu_dir: PathBuf,
    /// 放未完成標記等本專案自己資料的地方，例如 %LOCALAPPDATA%\<PRODUCT_NAME>
    pub data_dir: PathBuf,
    /// 解除安裝資訊的上層機碼（HKCU 底下的路徑），
    /// 正式是 Software\Microsoft\Windows\CurrentVersion\Uninstall
    pub uninstall_key_parent: String,
}

/// 用 SHGetKnownFolderPath 取得系統資料夾。
pub(crate) fn known_folder(id: &GUID) -> io::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;

    // SAFETY: 回傳的字串由系統配置，讀完立刻用 CoTaskMemFree 釋放。
    unsafe {
        let pwstr = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(io::Error::from)?;
        let path = std::ffi::OsString::from_wide(pwstr.as_wide());
        CoTaskMemFree(Some(pwstr.0 as *const _));
        Ok(PathBuf::from(path))
    }
}

impl Env {
    /// 正式環境：用 SHGetKnownFolderPath 取得資料夾，不自己讀環境變數拼。
    pub fn current_user() -> io::Result<Env> {
        Ok(Env {
            scope: Scope::CurrentUser,
            programs_dir: known_folder(&FOLDERID_UserProgramFiles)?,
            start_menu_dir: known_folder(&FOLDERID_Programs)?,
            data_dir: known_folder(&FOLDERID_LocalAppData)?.join(PRODUCT_NAME),
            uninstall_key_parent: r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
                .to_string(),
        })
    }

    /// 測試環境：全部放在 root 底下，登錄表放在 reg_root（HKCU 底下的路徑）底下。
    pub fn for_test(root: &Path, reg_root: &str) -> Env {
        Env {
            scope: Scope::CurrentUser,
            programs_dir: root.join("Programs"),
            start_menu_dir: root.join("StartMenu").join("Programs"),
            data_dir: root.join("Data").join(PRODUCT_NAME),
            uninstall_key_parent: format!(r"{reg_root}\Uninstall"),
        }
    }
}

/// 測試小工具，後面的單子都會用。
pub mod testing {
    use super::*;
    use std::fs;
    use windows::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, RegCloseKey,
        RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW,
    };
    use windows::core::HSTRING;

    /// 測試機碼一律放在這個前綴底下，刪除時只認這個前綴。
    const TEST_REG_PREFIX: &str = r"Software\DewTest\";

    /// 暫存資料夾加上 HKCU\Software\DewTest\<隨機名稱> 機碼，Drop 時兩個都刪掉。
    pub struct TestEnv {
        pub env: Env,
        pub root: PathBuf,
        pub reg_root: String,
    }

    fn random_name() -> String {
        let mut bytes = [0u8; 8];
        // SAFETY: 緩衝區是我們自己的 8 bytes；用系統預設亂數器，不需要演算法控制代碼。
        let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        assert!(status.is_ok(), "BCryptGenRandom 失敗：{status:?}");
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// 開啟 HKCU 底下的機碼；存在回傳 true。
    pub fn hkcu_key_exists(subkey: &str) -> bool {
        let name = HSTRING::from(subkey);
        let mut key = HKEY::default();
        // SAFETY: key 是我們自己的輸出變數，成功才關閉。
        let err = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &name, None, KEY_READ, &mut key) };
        if err.is_ok() {
            // SAFETY: 剛開成功的控制代碼。
            unsafe {
                let _ = RegCloseKey(key);
            }
            true
        } else {
            false
        }
    }

    impl TestEnv {
        pub fn new() -> TestEnv {
            let name = random_name();
            let root = std::env::temp_dir().join(format!("{PRODUCT_NAME}Test-{name}"));
            fs::create_dir_all(&root).expect("建立暫存資料夾失敗");

            let reg_root = format!("{TEST_REG_PREFIX}{name}");
            let sub = HSTRING::from(reg_root.as_str());
            let mut key = HKEY::default();
            // SAFETY: key 是我們自己的輸出變數，建立成功後立刻關閉。
            unsafe {
                let err = RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    &sub,
                    None,
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_WRITE,
                    None,
                    &mut key,
                    None,
                );
                assert!(err.is_ok(), "建立測試機碼失敗：{err:?}");
                let _ = RegCloseKey(key);
            }

            // 正式環境的 Uninstall 機碼一定存在，測試環境也先建好，
            // 不然寫解除安裝資訊時會連 Uninstall 都記成「這次建的」，還原時被允許的根擋下。
            let env = Env::for_test(&root, &reg_root);
            let sub = HSTRING::from(env.uninstall_key_parent.as_str());
            // SAFETY: 同上，建在剛剛建的測試機碼底下。
            unsafe {
                let err = RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    &sub,
                    None,
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_WRITE,
                    None,
                    &mut key,
                    None,
                );
                assert!(err.is_ok(), "建立測試機碼失敗：{err:?}");
                let _ = RegCloseKey(key);
            }

            TestEnv {
                env,
                root,
                reg_root,
            }
        }
    }

    impl Default for TestEnv {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Drop for TestEnv {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
            // 只能刪測試前綴底下的機碼，而且前綴後面一定要有名字。
            assert!(
                self.reg_root.starts_with(TEST_REG_PREFIX)
                    && self.reg_root.len() > TEST_REG_PREFIX.len()
                    && !self.reg_root.contains(".."),
                "拒絕刪除不在測試前綴底下的機碼：{}",
                self.reg_root
            );
            let sub = HSTRING::from(self.reg_root.as_str());
            // SAFETY: 已確認路徑在 Software\DewTest\ 底下。
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &sub);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{TestEnv, hkcu_key_exists};
    use super::*;

    #[test]
    fn test_env_建立後存在_drop_後消失() {
        let (root, reg_root) = {
            let t = TestEnv::new();
            assert!(t.root.is_dir());
            assert!(hkcu_key_exists(&t.reg_root));
            assert!(t.env.uninstall_key_parent.starts_with(&t.reg_root));
            (t.root.clone(), t.reg_root.clone())
        };
        assert!(!root.exists());
        assert!(!hkcu_key_exists(&reg_root));
    }

    #[test]
    fn current_user_三個資料夾是絕對路徑而且存在() {
        let env = Env::current_user().expect("取得系統資料夾失敗");
        assert!(env.programs_dir.is_absolute() && env.programs_dir.is_dir());
        assert!(env.start_menu_dir.is_absolute() && env.start_menu_dir.is_dir());
        // data_dir 是 LocalAppData\Dew，不一定已經建立，所以檢查它的上層。
        assert!(env.data_dir.is_absolute());
        assert!(env.data_dir.parent().is_some_and(|p| p.is_dir()));
    }
}
