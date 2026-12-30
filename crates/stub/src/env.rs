//! 環境（Env）：跟範圍有關的路徑和登錄表根位置，集中由這裡算出來（ADR-0006）。
//! 測試時可以整個換成暫存位置。

use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_ProgramFiles,
    FOLDERID_ProgramFilesCommon, FOLDERID_Programs, FOLDERID_PublicDesktop,
    FOLDERID_UserProgramFiles, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
};
use windows::core::GUID;

use crate::journal::{RegRoot, RunScope};
use crate::product::{DATA_DIR_NAME, PRODUCT_NAME};

/// 安裝範圍。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    CurrentUser,
    AllUsers,
}

/// 正式環境寫入和查詢檔案關聯的機碼。
const CLASSES_KEY: &str = r"Software\Classes";
/// 正式環境存放使用者選擇的 App 的機碼。
const FILE_EXTS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts";

fn system_classes_lookup() -> Vec<(RegRoot, String)> {
    vec![
        (RegRoot::Hkcu, CLASSES_KEY.to_string()),
        (RegRoot::Hklm, CLASSES_KEY.to_string()),
    ]
}

/// 測試環境的兩種範圍看到相同的兩個位置，和正式環境一樣。
fn test_classes_lookup(reg_root: &str) -> Vec<(RegRoot, String)> {
    vec![
        (RegRoot::Hkcu, format!(r"{reg_root}\Classes")),
        (RegRoot::Hkcu, format!(r"{reg_root}\Machine\Classes")),
    ]
}

/// 一次安裝會用到的系統位置。
#[derive(Clone, Debug)]
pub struct Env {
    pub scope: Scope,
    /// 這個環境的登錄表寫在哪個根底下。正式環境的目前使用者是 HKCU，整台電腦是 HKLM。
    /// 測試環境一律是 HKCU。
    pub reg_root: RegRoot,
    /// 預設安裝位置的上層，例如 %LOCALAPPDATA%\Programs
    pub programs_dir: PathBuf,
    /// 開始功能表的「程式集」資料夾，例如 %APPDATA%\Microsoft\Windows\Start Menu\Programs
    pub start_menu_dir: PathBuf,
    /// 桌面。查不到位置時是 `None`，這時不處理桌面捷徑（ADR-0020）。
    pub desktop_dir: Option<PathBuf>,
    /// 放未完成標記等本專案自己資料的地方，例如 %LOCALAPPDATA%\Installer Cache
    pub data_dir: PathBuf,
    /// 解除安裝資訊的上層機碼，是 `reg_root` 底下的相對路徑，
    /// 正式是 Software\Microsoft\Windows\CurrentVersion\Uninstall
    pub uninstall_key_parent: String,
    /// 存放 PATH 的機碼，是 `reg_root` 底下的相對路徑，值的名稱固定是 `Path`（ADR-0017）。
    pub path_key: String,
    /// 寫入檔案關聯的機碼，是 `reg_root` 底下的相對路徑，正式是 Software\Classes（ADR-0022）。
    pub classes_key: String,
    /// 判斷副檔名是否已經有其他 App 時要查看的位置。只讀取。
    pub classes_lookup: Vec<(RegRoot, String)>,
    /// 存放使用者選擇的 App 的機碼，根固定是 HKCU。只查看 `UserChoice` 是否存在。
    pub user_choice_key: String,
    /// 暫存資料夾：自我刪除時，解除安裝程式從這裡跑（任務單 015）。正式是 %TEMP%。
    /// 整台電腦範圍的自我刪除不能使用這個資料夾，見 ADR-0015。
    pub temp_dir: PathBuf,
    /// PATH 改變後要不要通知其他視窗。只有正式環境是 `true`，測試不能傳送真正的通知。
    pub notify_environment: bool,
}

/// 用 SHGetKnownFolderPath 取得系統資料夾。
///
/// 使用 `KF_FLAG_DONT_VERIFY`，資料夾不存在時也回傳路徑。例如使用者從來沒有安裝過
/// 只給自己使用的程式時，`%LOCALAPPDATA%\Programs` 不存在，安裝流程會在安裝時建立它。
/// 這個函式不會建立任何資料夾。
pub(crate) fn known_folder(id: &GUID) -> io::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;

    // SAFETY: 回傳的字串由系統配置，讀完立刻用 CoTaskMemFree 釋放。
    unsafe {
        let pwstr = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).map_err(io::Error::from)?;
        let path = std::ffi::OsString::from_wide(pwstr.as_wide());
        CoTaskMemFree(Some(pwstr.0 as *const _));
        Ok(PathBuf::from(path))
    }
}

impl Env {
    /// 日誌和未完成標記裡記的範圍。
    pub fn run_scope(&self) -> RunScope {
        match self.scope {
            Scope::CurrentUser => RunScope::User,
            Scope::AllUsers => RunScope::Machine,
        }
    }

    /// 正式環境：用 SHGetKnownFolderPath 取得資料夾，不自己讀環境變數拼。
    pub fn current_user() -> io::Result<Env> {
        Ok(Env {
            scope: Scope::CurrentUser,
            reg_root: RegRoot::Hkcu,
            programs_dir: known_folder(&FOLDERID_UserProgramFiles)?,
            start_menu_dir: known_folder(&FOLDERID_Programs)?,
            desktop_dir: known_folder(&FOLDERID_Desktop).ok(),
            data_dir: known_folder(&FOLDERID_LocalAppData)?.join(DATA_DIR_NAME),
            uninstall_key_parent: r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
                .to_string(),
            path_key: "Environment".to_string(),
            classes_key: CLASSES_KEY.to_string(),
            classes_lookup: system_classes_lookup(),
            user_choice_key: FILE_EXTS_KEY.to_string(),
            // std 用的是 GetTempPath2W（Windows 自己的 API），不是自己讀環境變數拼。
            temp_dir: std::env::temp_dir(),
            notify_environment: true,
        })
    }

    /// 正式環境的整台電腦範圍：登錄表寫在 HKLM 底下，資料夾取自系統共用的位置。
    pub fn all_users() -> io::Result<Env> {
        Ok(Env {
            scope: Scope::AllUsers,
            reg_root: RegRoot::Hklm,
            programs_dir: known_folder(&FOLDERID_ProgramFiles)?,
            start_menu_dir: known_folder(&FOLDERID_CommonPrograms)?,
            desktop_dir: known_folder(&FOLDERID_PublicDesktop).ok(),
            data_dir: known_folder(&FOLDERID_ProgramFilesCommon)?.join(DATA_DIR_NAME),
            uninstall_key_parent: r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
                .to_string(),
            path_key: r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment".to_string(),
            classes_key: CLASSES_KEY.to_string(),
            classes_lookup: system_classes_lookup(),
            user_choice_key: FILE_EXTS_KEY.to_string(),
            temp_dir: std::env::temp_dir(),
            notify_environment: true,
        })
    }

    /// 測試環境：全部放在 root 底下，登錄表放在 reg_root（HKCU 底下的路徑）底下。
    pub fn for_test(root: &Path, reg_root: &str) -> Env {
        Env {
            scope: Scope::CurrentUser,
            reg_root: RegRoot::Hkcu,
            programs_dir: root.join("Programs"),
            start_menu_dir: root.join("StartMenu").join("Programs"),
            desktop_dir: Some(root.join("Desktop")),
            data_dir: root.join("Data").join(DATA_DIR_NAME),
            uninstall_key_parent: format!(r"{reg_root}\Uninstall"),
            path_key: format!(r"{reg_root}\Environment"),
            classes_key: format!(r"{reg_root}\Classes"),
            classes_lookup: test_classes_lookup(reg_root),
            user_choice_key: format!(r"{reg_root}\FileExts"),
            temp_dir: root.join("Temp"),
            notify_environment: false,
        }
    }

    /// 測試環境裡的整台電腦範圍。與 `for_test` 使用同一個暫存根目錄和測試機碼，
    /// 但放在 `Machine` 子資料夾和子機碼底下，讓兩種範圍可以同時存在於一個測試裡。
    /// 登錄表仍然寫在 HKCU 底下，因為測試不能寫入 HKLM。
    pub fn for_test_all_users(root: &Path, reg_root: &str) -> Env {
        let m = root.join("Machine");
        Env {
            scope: Scope::AllUsers,
            reg_root: RegRoot::Hkcu,
            programs_dir: m.join("Programs"),
            start_menu_dir: m.join("StartMenu").join("Programs"),
            desktop_dir: Some(m.join("Desktop")),
            data_dir: m.join("Data").join(DATA_DIR_NAME),
            uninstall_key_parent: format!(r"{reg_root}\Machine\Uninstall"),
            path_key: format!(r"{reg_root}\Machine\Environment"),
            classes_key: format!(r"{reg_root}\Machine\Classes"),
            classes_lookup: test_classes_lookup(reg_root),
            user_choice_key: format!(r"{reg_root}\FileExts"),
            temp_dir: m.join("Temp"),
            notify_environment: false,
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
        /// 測試環境裡的整台電腦範圍（登錄表仍在 HKCU 底下）。
        pub env_all_users: Env,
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

    /// 把已經存在的路徑轉成長檔名。
    ///
    /// 有些電腦的暫存資料夾是 8.3 短檔名（例如 `C:\Users\RUNNER~1\...`）。Windows 存捷徑時會把
    /// 目標轉成長檔名，測試比較路徑時就會不一致，所以測試的根目錄一律先轉成長檔名。
    fn long_path_name(p: &Path) -> PathBuf {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        use windows::Win32::Storage::FileSystem::GetLongPathNameW;
        use windows::core::PCWSTR;

        let wide: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut buf = vec![0u16; 300];
        loop {
            // SAFETY: wide 以 0 結尾；緩衝區由本函式配置，並把它的長度一起傳入。
            let n = unsafe { GetLongPathNameW(PCWSTR(wide.as_ptr()), Some(&mut buf)) } as usize;
            if n == 0 {
                panic!("轉換長檔名失敗：{}", p.display());
            }
            if n < buf.len() {
                return PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
            }
            buf = vec![0u16; n + 1];
        }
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

    /// 在 HKCU 底下建立測試機碼（含上層）。機碼一定要在 `TEST_REG_PREFIX` 底下。
    fn create_test_key(sub: &str) {
        assert!(
            sub.starts_with(TEST_REG_PREFIX) && !sub.contains(".."),
            "拒絕建立不在測試前綴底下的機碼：{sub}"
        );
        let sub = HSTRING::from(sub);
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
    }

    impl TestEnv {
        pub fn new() -> TestEnv {
            let name = random_name();
            let root = std::env::temp_dir().join(format!("{PRODUCT_NAME}Test-{name}"));
            fs::create_dir_all(&root).expect("建立暫存資料夾失敗");
            let root = long_path_name(&root);

            let reg_root = format!("{TEST_REG_PREFIX}{name}");
            create_test_key(&reg_root);

            // 正式環境的 Uninstall 機碼一定存在，測試環境也先建好，
            // 不然寫解除安裝資訊時會連 Uninstall 都記成「這次建的」，還原時被允許的根擋下。
            let env = Env::for_test(&root, &reg_root);
            create_test_key(&env.uninstall_key_parent);
            let env_all_users = Env::for_test_all_users(&root, &reg_root);
            create_test_key(&env_all_users.uninstall_key_parent);

            TestEnv {
                env,
                env_all_users,
                root,
                reg_root,
            }
        }
    }

    /// 測試用的假 exe（PE32+、一個區段、0x400 bytes），後面可以直接接負載。
    pub fn fake_exe() -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        b[0..2].copy_from_slice(b"MZ");
        b[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        b[0x40..0x44].copy_from_slice(b"PE\0\0");
        let coff = 0x44;
        b[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
        b[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
        b[coff + 16..coff + 18].copy_from_slice(&240u16.to_le_bytes());
        let opt = coff + 20;
        b[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        b[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
        let sec = opt + 240;
        b[sec + 16..sec + 20].copy_from_slice(&0x200u32.to_le_bytes());
        b[sec + 20..sec + 24].copy_from_slice(&0x200u32.to_le_bytes());
        b
    }

    /// 測試用的清單：App ID 固定，第一個檔案當主程式（要是 .exe）。路徑用 `/` 分隔。
    pub fn manifest_for(files: &[(&str, &[u8])]) -> payload::Manifest {
        payload::Manifest {
            app_id: "0123456789abcdef0123456789abcdef".into(),
            app_name: "測試程式".into(),
            app_version: "1.2.3".into(),
            publisher: "Dew 測試".into(),
            folder_name: "TestApp".into(),
            conflict_folder_name: None,
            main_exe: files.first().map(|f| f.0).unwrap_or("app.exe").into(),
            path_exe: None,
            desktop_shortcut: false,
            file_types: Vec::new(),
            files: files
                .iter()
                .map(|(p, d)| payload::FileEntry {
                    path: (*p).into(),
                    size: d.len() as u64,
                    crc32: crc32fast::hash(d),
                })
                .collect(),
            icon_png: None,
            aspect: payload::Aspect::Standard,
            background: None,
            background_dark: None,
            arrow_png: None,
            arrow_hidden: false,
            uninstall_background: None,
            uninstall_plain: false,
            scope_default: payload::InstallScope::User,
            scope_locked: false,
        }
    }

    /// 在 `path` 寫一個安裝檔：`stub` 當空殼，後面接上負載。
    /// `codec` 用 `Codec::None` 時資料不壓縮，測試可以直接改 byte 做出壞掉的負載。
    pub fn write_installer(
        path: &Path,
        stub: &[u8],
        manifest: &payload::Manifest,
        contents: &[&[u8]],
        codec: payload::Codec,
    ) {
        use std::io::Write;
        let mut f = fs::File::create(path).expect("建立測試安裝檔失敗");
        f.write_all(stub).unwrap();
        payload::write_payload_with(
            &mut f,
            manifest,
            contents.iter().copied(),
            &payload::WriteOptions {
                codec,
                xz_preset: 1,
                xz_threads: 0,
            },
        )
        .expect("寫負載失敗");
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
    fn 測試安裝檔讀得回來() {
        use super::testing::{fake_exe, manifest_for, write_installer};
        let t = TestEnv::new();
        let exe = t.root.join("setup.exe");
        let files: [(&str, &[u8]); 2] = [("app.exe", b"exe"), ("sub/a.txt", b"aaa")];
        let m = manifest_for(&files);
        for codec in [payload::Codec::Xz, payload::Codec::None] {
            write_installer(&exe, &fake_exe(), &m, &[b"exe", b"aaa"], codec);
            let p = payload::open(&exe).unwrap().unwrap();
            assert_eq!(p.manifest(), &m);
            assert_eq!(p.stub_len(), 0x400);
        }
    }

    #[test]
    fn current_user_三個資料夾是絕對路徑而且上層存在() {
        let env = Env::current_user().expect("取得系統資料夾失敗");
        // programs_dir 是 LocalAppData\Programs，使用者從來沒有安裝過只給自己使用的程式時不存在，
        // 所以檢查它的上層。
        assert!(env.programs_dir.is_absolute());
        assert!(env.programs_dir.parent().is_some_and(|p| p.is_dir()));
        assert!(env.start_menu_dir.is_absolute() && env.start_menu_dir.is_dir());
        assert!(env.desktop_dir.as_ref().is_some_and(|d| d.is_absolute()));
        // data_dir 是 LocalAppData\Installer Cache，不一定已經建立，所以檢查它的上層。
        assert!(env.data_dir.is_absolute());
        assert_eq!(
            env.data_dir.file_name(),
            Some(std::ffi::OsStr::new(DATA_DIR_NAME))
        );
        assert!(env.data_dir.parent().is_some_and(|p| p.is_dir()));
    }

    #[test]
    fn all_users_資料夾是絕對路徑而且上層存在() {
        let env = Env::all_users().expect("取得系統資料夾失敗");
        assert_eq!(env.scope, Scope::AllUsers);
        assert_eq!(env.reg_root, RegRoot::Hklm);
        assert_eq!(env.run_scope(), RunScope::Machine);
        assert!(env.programs_dir.is_absolute() && env.programs_dir.is_dir());
        assert!(env.start_menu_dir.is_absolute() && env.start_menu_dir.is_dir());
        assert!(env.desktop_dir.as_ref().is_some_and(|d| d.is_absolute()));
        // data_dir 是 Common Files\Installer Cache，不一定已經建立，所以檢查它的上層。
        assert!(env.data_dir.is_absolute());
        assert_eq!(
            env.data_dir.file_name(),
            Some(std::ffi::OsStr::new(DATA_DIR_NAME))
        );
        assert!(env.data_dir.parent().is_some_and(|p| p.is_dir()));
    }

    #[test]
    fn test_env_兩種範圍的_path_key_都在測試機碼底下() {
        let t = TestEnv::new();
        let prefix = format!(r"{}\", t.reg_root);
        assert!(t.env.path_key.starts_with(&prefix));
        assert!(t.env_all_users.path_key.starts_with(&prefix));
        assert_ne!(t.env.path_key, t.env_all_users.path_key);
    }

    #[test]
    fn test_env_兩種範圍的檔案關聯位置都在測試機碼底下() {
        let t = TestEnv::new();
        let prefix = format!(r"{}\", t.reg_root);
        for env in [&t.env, &t.env_all_users] {
            assert_eq!(env.reg_root, RegRoot::Hkcu);
            assert!(env.classes_key.starts_with(&prefix));
            assert!(env.user_choice_key.starts_with(&prefix));
            assert_eq!(env.classes_lookup.len(), 2);
            for (root, key) in &env.classes_lookup {
                assert_eq!(*root, RegRoot::Hkcu);
                assert!(key.starts_with(&prefix));
            }
        }
        assert_ne!(t.env.classes_key, t.env_all_users.classes_key);
        let lookup = &t.env.classes_lookup;
        assert_eq!(*lookup, t.env_all_users.classes_lookup);
        assert_eq!(lookup[0].1, t.env.classes_key);
        assert_eq!(lookup[1].1, t.env_all_users.classes_key);
    }

    #[test]
    fn test_env_兩種範圍的位置不重疊() {
        let t = TestEnv::new();
        assert_eq!(t.env.run_scope(), RunScope::User);
        assert_eq!(t.env_all_users.run_scope(), RunScope::Machine);
        let paths = |e: &Env| {
            [
                e.programs_dir.clone(),
                e.start_menu_dir.clone(),
                e.data_dir.clone(),
            ]
        };
        for a in paths(&t.env) {
            for b in paths(&t.env_all_users) {
                assert_ne!(a, b);
                assert!(!a.starts_with(&b) && !b.starts_with(&a), "{a:?} 與 {b:?}");
            }
        }
        let (ka, kb) = (
            t.env.uninstall_key_parent.to_lowercase(),
            t.env_all_users.uninstall_key_parent.to_lowercase(),
        );
        assert_ne!(ka, kb);
        assert!(!ka.starts_with(&kb) && !kb.starts_with(&ka));
        assert!(hkcu_key_exists(&t.env.uninstall_key_parent));
        assert!(hkcu_key_exists(&t.env_all_users.uninstall_key_parent));
    }
}
