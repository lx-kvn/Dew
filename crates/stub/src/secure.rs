//! 整台電腦範圍的解除安裝資料夾自行設定存取權限（任務單 105，ADR-0015 第 3 節、ADR-0016）。
//!
//! 整台電腦範圍的解除安裝程式以系統管理員權限從這個資料夾啟動，所以一般權限的程式不能寫入它。
//! `Installer Cache` 是通用的名稱，可能由別的程式先建立，存取權限也可能比較寬鬆，
//! 因此這裡自行設定擁有者和 DACL，不依賴上層資料夾的設定。
//!
//! 解除安裝程式改名搬走時使用的暫存資料夾也用相同的方式處理（任務單 097，[`create_trash`]）。
//! 無訊息模式的記錄檔資料夾也是如此（任務單 155，[`create_logs`]）。
//! 自訂的安裝資料夾使用相同的權限建立，並檢查既有的上層是否受到保護（任務單 158，
//! [`create_protected`]、[`is_protected`]）。

use std::fs::{self, File};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_INVALID_ACL, ERROR_INVALID_OWNER, ERROR_SUCCESS,
    GENERIC_ALL, GENERIC_EXECUTE, GENERIC_READ, GetLastError, HANDLE, HLOCAL, LUID, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, GetSecurityInfo,
    SDDL_REVISION_1, SE_FILE_OBJECT, SetNamedSecurityInfoW,
};
use windows::Win32::Security::{
    ACE_HEADER, ACL, AdjustTokenPrivileges, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
    GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, GetTokenInformation, INHERIT_ONLY_ACE,
    IsValidSid, IsWellKnownSid, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW,
    OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SE_PRIVILEGE_ENABLED, SECURITY_ATTRIBUTES, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION,
    TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenUser,
    WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows::Win32::Storage::FileSystem::{
    CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DELETE_CHILD, FILE_GENERIC_EXECUTE,
    FILE_GENERIC_READ, WRITE_DAC, WRITE_OWNER,
};
use windows::Win32::System::SystemServices::{ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::core::{BOOL, HSTRING, PCWSTR};

use crate::env::{Env, Scope};
use crate::journal::RegRoot;
use crate::ops::remove::to_io;
use crate::product::{LOGS_DIR_NAME, TRASH_DIR_NAME};
use crate::roots;

/// 擁有者是 Administrators，不繼承上層。SYSTEM 和 Administrators 有完整權限，Users 只能讀取和執行。
const SDDL: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";

/// `NT SERVICE\TrustedInstaller` 的 SID。
const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

/// 安裝開始、讀取任何既有的標記或日誌之前呼叫。只處理已經存在的資料夾，不建立任何東西。
pub fn secure_existing(env: &Env, app_id: &str) -> io::Result<()> {
    if !applies(env) {
        return Ok(());
    }
    check_app_id(app_id)?;
    enable_privileges();
    let sd = Descriptor::parse(SDDL)?;
    secure_existing_with(&env.data_dir, &roots::uninstall_dir(env, app_id), &sd)
}

/// 寫未完成標記之前呼叫。資料夾不存在時建立並設定權限，存在時重新設定權限。
pub fn create(env: &Env, app_id: &str) -> io::Result<()> {
    if !applies(env) {
        return Ok(());
    }
    check_app_id(app_id)?;
    enable_privileges();
    let sd = Descriptor::parse(SDDL)?;
    create_with(&env.data_dir, &roots::uninstall_dir(env, app_id), &sd)
}

/// 把解除安裝程式搬進 `<data_dir>\_trash` 之前呼叫。資料夾不存在時建立並設定權限，存在時檢查
/// 擁有者之後重新設定權限。
///
/// 搬不完時，這個資料夾裡的檔案會搬回受保護的解除安裝資料夾，之後以系統管理員權限執行。
/// 一般權限的程式寫得進這個資料夾的話，可以先把檔案掉包。
pub fn create_trash(env: &Env) -> io::Result<()> {
    create_in_data_dir(env, TRASH_DIR_NAME)
}

/// 開啟 `<data_dir>\_logs` 裡的記錄檔之前呼叫。做法和 [`create_trash`] 相同。
///
/// 記錄檔由有系統管理員權限的行程寫入。一般權限的程式寫得進這個資料夾的話，
/// 可以先在記錄檔的位置放置連結。
pub fn create_logs(env: &Env) -> io::Result<()> {
    create_in_data_dir(env, LOGS_DIR_NAME)
}

/// 建立 `data_dir` 底下名稱是 `name` 的資料夾並設定權限。
fn create_in_data_dir(env: &Env, name: &str) -> io::Result<()> {
    if !applies(env) {
        return Ok(());
    }
    enable_privileges();
    let sd = Descriptor::parse(SDDL)?;
    create_with(&env.data_dir, &env.data_dir.join(name), &sd)
}

/// 以 `SDDL` 的權限建立資料夾，只建立最後一層。已經存在時傳回錯誤。
///
/// 不需要設定權限的環境（目前使用者範圍和測試環境）以一般方式建立。
pub fn create_protected(env: &Env, dir: &Path) -> io::Result<()> {
    if !applies(env) {
        return fs::create_dir(dir);
    }
    enable_privileges();
    Descriptor::parse(SDDL)?.create_dir(dir)
}

/// 資料夾在路徑中的位置，決定適用的規則。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// 磁碟機的根目錄。
    Root,
    /// 上層資料夾。
    Parent,
    /// 安裝資料夾本身。
    Target,
}

/// 一般使用者不能修改或替換這個資料夾時是 `true`。`dir` 是已經開啟的資料夾，需要 `READ_CONTROL`。
/// 只讀取，不改變任何東西。不需要設定權限的環境一律是 `true`。
///
/// 權限從呼叫的人確認過位置的同一個 handle 讀取。以路徑再開啟一次時，一般權限的程式可以在
/// 兩次開啟之間替換資料夾。
pub fn is_protected(env: &Env, dir: &File, level: Level) -> io::Result<bool> {
    if !applies(env) {
        return Ok(true);
    }
    let mut found = PSECURITY_DESCRIPTOR::default();
    // SAFETY: handle 在呼叫期間由 dir 持有；found 由系統配置，下面交給 Descriptor 釋放。
    let status = unsafe {
        GetSecurityInfo(
            HANDLE(dir.as_raw_handle()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            None,
            None,
            None,
            None,
            Some(&mut found),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status.0 as i32));
    }
    descriptor_is_protected(&Descriptor(found), level)
}

/// [`is_protected`] 的判斷規則（任務單 158）。
///
/// 擁有者必須可以信任，其他帳號的允許項目只能包含讀取和執行。磁碟機根目錄不能刪除也不能改名，
/// 所以只要求其他帳號不能刪除底下的項目，也不能修改權限和擁有者。安裝資料夾裡的檔案會繼承
/// 只套用到下層的項目，所以 [`Level::Target`] 也檢查這種項目。
fn descriptor_is_protected(sd: &Descriptor, level: Level) -> io::Result<bool> {
    let installer = Descriptor::parse(&format!("O:{TRUSTED_INSTALLER}"))?;
    let installer_sid = installer.owner()?;
    // 呼叫時 sid 必須指向完整而且有效的 SID。
    let trusted = |sid: PSID| {
        // SAFETY: sid 由下面兩處確認過有效；installer_sid 指向的描述元在函式結束前都存在。
        unsafe {
            IsWellKnownSid(sid, WinLocalSystemSid).as_bool()
                || IsWellKnownSid(sid, WinBuiltinAdministratorsSid).as_bool()
                || EqualSid(sid, installer_sid).is_ok()
        }
    };

    let mut owner = PSID::default();
    let mut defaulted = BOOL::default();
    // SAFETY: sd.0 是有效的描述元，其他是本地變數。
    unsafe { GetSecurityDescriptorOwner(sd.0, &mut owner, &mut defaulted) }.map_err(to_io)?;
    // 擁有者一定可以修改權限，所以也要可以信任。
    if owner.0.is_null() || !trusted(owner) {
        return Ok(false);
    }

    let mut present = BOOL::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    // SAFETY: sd.0 是有效的描述元，其他是本地變數。
    unsafe { GetSecurityDescriptorDacl(sd.0, &mut present, &mut dacl, &mut defaulted) }
        .map_err(to_io)?;
    // 沒有 DACL 代表任何人都有完整權限。
    if !present.as_bool() || dacl.is_null() {
        return Ok(false);
    }

    // 不是根目錄時，其他帳號只能有這些位元。
    let read_only =
        FILE_GENERIC_READ.0 | FILE_GENERIC_EXECUTE.0 | GENERIC_READ.0 | GENERIC_EXECUTE.0;
    // 根目錄上，其他帳號不能有這些位元。
    let root_denied = FILE_DELETE_CHILD.0 | WRITE_DAC.0 | WRITE_OWNER.0 | GENERIC_ALL.0;
    let malformed = || io::Error::from_raw_os_error(ERROR_INVALID_ACL.0 as i32);

    // SAFETY: dacl 指向描述元內部，sd 存活期間有效。
    let (count, size) = unsafe { ((*dacl).AceCount, (*dacl).AclSize) };
    let end = dacl as usize + usize::from(size);
    for index in 0..u32::from(count) {
        let mut ace = std::ptr::null_mut();
        // SAFETY: dacl 有效，index 小於項目數量，ace 是本地變數。
        unsafe { GetAce(dacl, index, &mut ace) }.map_err(to_io)?;
        let start = ace as usize;
        if start < dacl as usize + size_of::<ACL>() || start + size_of::<ACE_HEADER>() > end {
            return Err(malformed());
        }
        // SAFETY: 上面確認過項目的開頭在 DACL 的範圍裡。
        let header = unsafe { ace.cast::<ACE_HEADER>().read_unaligned() };
        let ace_size = usize::from(header.AceSize);
        if ace_size < size_of::<ACE_HEADER>() || start + ace_size > end {
            return Err(malformed());
        }
        // 只套用到下層的項目不影響這個資料夾，但是 App 的檔案會繼承安裝資料夾的項目。
        if level != Level::Target && u32::from(header.AceFlags) & INHERIT_ONLY_ACE.0 != 0 {
            continue;
        }
        match u32::from(header.AceType) {
            // 拒絕的項目不用來抵銷允許的項目。
            ACCESS_DENIED_ACE_TYPE => continue,
            ACCESS_ALLOWED_ACE_TYPE => {}
            _ => return Ok(false),
        }

        // 允許的項目依序是檔頭（4 bytes）、存取遮罩（4 bytes）、SID。
        // SID 依序是版本、子項數量、識別碼授權單位（6 bytes），之後每個子項 4 bytes。
        const SID_OFFSET: usize = 8;
        const SID_HEADER: usize = 8;
        if ace_size < SID_OFFSET + SID_HEADER {
            return Err(malformed());
        }
        let bytes = ace.cast::<u8>();
        // SAFETY: 項目至少有 16 bytes 而且整個在 DACL 的範圍裡，這三處都在項目內。
        let (mask, sub_count) = unsafe {
            (
                bytes
                    .add(size_of::<ACE_HEADER>())
                    .cast::<u32>()
                    .read_unaligned(),
                bytes.add(SID_OFFSET + 1).read(),
            )
        };
        if SID_OFFSET + SID_HEADER + 4 * usize::from(sub_count) > ace_size {
            return Err(malformed());
        }
        // SAFETY: 上面確認過整個 SID 都在項目的範圍裡。
        let sid = PSID(unsafe { bytes.add(SID_OFFSET) }.cast());
        // SAFETY: sid 指向的內容長度已經確認過。
        if !unsafe { IsValidSid(sid) }.as_bool() {
            return Err(malformed());
        }
        if trusted(sid) {
            continue;
        }
        let excess = if level == Level::Root {
            mask & root_denied
        } else {
            mask & !read_only
        };
        if excess != 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// 目前的行程是否已經有系統管理員權限（權杖已經提升）。查不到時回傳 `false`。
///
/// 只用來決定畫面要不要顯示盾牌，不可以用來決定要不要執行寫檔程式或跳過任何檢查。
/// 查詢結果要用來拒絕動作時，呼叫的人要使用 [`elevation`]，它能分辨查詢失敗的情況。
pub fn is_elevated() -> bool {
    elevation().unwrap_or(false)
}

/// 目前的行程是否已經有系統管理員權限（權杖已經提升）。查不到時回傳錯誤，由呼叫的人決定怎麼處理。
pub fn elevation() -> io::Result<bool> {
    let mut token = HANDLE::default();
    // SAFETY: token 是本地變數。
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.map_err(to_io)?;
    let mut elevation = TOKEN_ELEVATION::default();
    let mut len = 0u32;
    // SAFETY: 緩衝區是本地變數，大小一起傳入；token 在這裡用完就關閉。
    unsafe {
        let result = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        let _ = CloseHandle(token);
        result.map_err(to_io)?;
    }
    Ok(elevation.TokenIsElevated != 0)
}

/// 目前行程的帳號是不是 `SYSTEM`。查不到時回傳 `false`。
pub fn is_local_system() -> bool {
    // SAFETY: 取得的是目前行程的虛擬 handle，不需要關閉。
    let Some(buf) = token_user(unsafe { GetCurrentProcess() }) else {
        return false;
    };
    // SAFETY: 緩衝區的開頭是 TOKEN_USER，SID 指標指向同一個緩衝區，只在緩衝區存活期間使用。
    unsafe {
        let user = &*buf.as_ptr().cast::<TOKEN_USER>();
        IsWellKnownSid(user.User.Sid, WinLocalSystemSid).as_bool()
    }
}

/// 指定的行程是不是和目前的行程使用同一個帳號。無法確認時是 `false`。
pub fn same_user_as(pid: u32) -> bool {
    // SAFETY: 只要求查詢的權限；失敗時回傳錯誤。
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return false;
    };
    let theirs = token_user(process);
    // SAFETY: process 是上面開啟的 handle，之後不再使用。
    unsafe {
        let _ = CloseHandle(process);
    }
    // SAFETY: 取得的是目前行程的虛擬 handle，不需要關閉。
    let mine = token_user(unsafe { GetCurrentProcess() });
    let (Some(mine), Some(theirs)) = (mine, theirs) else {
        return false;
    };
    // SAFETY: 兩個緩衝區的開頭都是 TOKEN_USER，SID 指標指向各自的緩衝區，緩衝區都還存活。
    unsafe {
        let mine = &*mine.as_ptr().cast::<TOKEN_USER>();
        let theirs = &*theirs.as_ptr().cast::<TOKEN_USER>();
        EqualSid(mine.User.Sid, theirs.User.Sid).is_ok()
    }
}

/// 讀取行程帳號的 `TOKEN_USER`。查不到時回傳 `None`。
///
/// `TOKEN_USER` 後面接著 SID 的內容。SID 最長 68 bytes，這個大小足夠。用 u64 配置，讓緩衝區的
/// 對齊符合 `TOKEN_USER`。裡面的 SID 指標指向傳回的緩衝區本身，所以緩衝區放在堆積上，傳回時
/// 位址不會改變。
fn token_user(process: HANDLE) -> Option<Box<[u64; 32]>> {
    let mut token = HANDLE::default();
    // SAFETY: token 是本地變數。
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.ok()?;
    let mut buf = Box::new([0u64; 32]);
    let mut len = 0u32;
    // SAFETY: 緩衝區的大小一起傳入；token 在這裡用完就關閉。
    let result = unsafe {
        let result = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            size_of_val(&*buf) as u32,
            &mut len,
        );
        let _ = CloseHandle(token);
        result
    };
    result.ok().map(|()| buf)
}

/// 只有正式的整台電腦範圍需要設定權限。
///
/// 目前使用者範圍的資料夾本來就屬於使用者自己，不需要設定。測試環境的整台電腦範圍把登錄表
/// 寫在 HKCU，而且測試程式沒有系統管理員權限，所以也不設定。
fn applies(env: &Env) -> bool {
    env.scope == Scope::AllUsers && env.reg_root == RegRoot::Hklm
}

/// App ID 只能是英數字，避免組出解除安裝資料夾以外的路徑。
fn check_app_id(app_id: &str) -> io::Result<()> {
    if app_id.is_empty() || !app_id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "App ID 只能是英數字",
        ));
    }
    Ok(())
}

/// 啟用取得擁有權和設定擁有者需要的權限。
///
/// 啟用失敗時不停下來，因為資料夾原本就屬於 Administrators 時不需要這兩項權限。
/// 真的需要時，後面的設定會失敗並回傳錯誤。
fn enable_privileges() {
    for name in ["SeTakeOwnershipPrivilege", "SeRestorePrivilege"] {
        let _ = enable_privilege(name);
    }
}

/// 啟用目前行程權杖裡的一項權限。
fn enable_privilege(name: &str) -> io::Result<()> {
    let mut token = HANDLE::default();
    // SAFETY: token 是本地變數。
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
    }
    .map_err(to_io)?;
    let mut tp = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: LUID::default(),
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    // SAFETY: 結構都是本地變數；token 在這裡用完就關閉。
    unsafe {
        let result = LookupPrivilegeValueW(None, &HSTRING::from(name), &mut tp.Privileges[0].Luid)
            .and_then(|()| AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None));
        // AdjustTokenPrivileges 成功時也可能沒有啟用權限，要看 GetLastError。
        let last = GetLastError();
        let _ = CloseHandle(token);
        result.map_err(to_io)?;
        if last != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(last.0 as i32));
        }
    }
    Ok(())
}

/// 由 SDDL 轉換出來的安全性描述元。Drop 時以 LocalFree 釋放。
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    fn parse(sddl: &str) -> io::Result<Descriptor> {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: sd 是本地變數；系統配置的記憶體由 Drop 釋放。
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(sddl),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
        }
        .map_err(to_io)?;
        Ok(Descriptor(sd))
    }

    /// 擁有者。回傳的指標指向描述元內部，只能在 `self` 存活期間使用。
    fn owner(&self) -> io::Result<PSID> {
        let mut owner = PSID::default();
        let mut defaulted = BOOL::default();
        // SAFETY: self.0 是有效的描述元，其他是本地變數。
        unsafe { GetSecurityDescriptorOwner(self.0, &mut owner, &mut defaulted) }.map_err(to_io)?;
        if owner.0.is_null() {
            return Err(io::Error::from_raw_os_error(ERROR_INVALID_OWNER.0 as i32));
        }
        Ok(owner)
    }

    /// DACL。回傳的指標指向描述元內部，只能在 `self` 存活期間使用。
    fn dacl(&self) -> io::Result<*const ACL> {
        let mut present = BOOL::default();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut defaulted = BOOL::default();
        // SAFETY: self.0 是有效的描述元，其他是本地變數。
        unsafe { GetSecurityDescriptorDacl(self.0, &mut present, &mut dacl, &mut defaulted) }
            .map_err(to_io)?;
        // 空指標的 DACL 代表任何人都有完整權限，不能套用。
        if !present.as_bool() || dacl.is_null() {
            return Err(io::Error::from_raw_os_error(ERROR_INVALID_ACL.0 as i32));
        }
        Ok(dacl)
    }

    /// 把擁有者和不繼承上層的 DACL 套用到已經存在的資料夾。
    fn apply(&self, dir: &Path) -> io::Result<()> {
        let owner = self.owner()?;
        let dacl = self.dacl()?;
        let name = wide(dir);
        // SAFETY: name 以 0 結尾；owner 和 dacl 指向 self 內部，呼叫期間有效。
        let status = unsafe {
            SetNamedSecurityInfoW(
                PCWSTR(name.as_ptr()),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION
                    | DACL_SECURITY_INFORMATION
                    | PROTECTED_DACL_SECURITY_INFORMATION,
                Some(owner),
                None,
                Some(dacl),
                None,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status.0 as i32));
        }
        Ok(())
    }

    /// 建立資料夾，一建立就使用這個描述元。只建最後一層。
    fn create_dir(&self, dir: &Path) -> io::Result<()> {
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        };
        let name = wide(dir);
        // SAFETY: name 以 0 結尾；attributes 和描述元活到呼叫結束。
        unsafe { CreateDirectoryW(PCWSTR(name.as_ptr()), Some(&attributes)) }.map_err(to_io)
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: 記憶體由系統配置（轉換 SDDL 或讀取安全性資訊），只在這裡釋放一次。
        unsafe {
            LocalFree(Some(HLOCAL(self.0.0)));
        }
    }
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// `dir` 是否存在。存在但不是資料夾，或是重新導向點時回傳錯誤。
fn dir_exists(dir: &Path) -> io::Result<bool> {
    let meta = match fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(io::Error::other(format!(
            "資料夾的路徑是重新導向點：{}",
            dir.display()
        )));
    }
    if !meta.is_dir() {
        return Err(io::Error::other(format!(
            "此路徑不是資料夾：{}",
            dir.display()
        )));
    }
    Ok(true)
}

/// `app_dir` 的擁有者必須是描述元的擁有者或 SYSTEM。這個函式只讀取，不改變任何東西。
///
/// 本程式建立的解除安裝資料夾，擁有者一定是 Administrators。擁有者是一般使用者時，
/// 資料夾裡的日誌和標記也可能是那個使用者放的，所以不能採用。
fn check_owner(app_dir: &Path, sd: &Descriptor) -> io::Result<()> {
    let expected = sd.owner()?;
    let name = wide(app_dir);
    let mut owner = PSID::default();
    let mut found = PSECURITY_DESCRIPTOR::default();
    // SAFETY: name 以 0 結尾；found 由系統配置，下面交給 Descriptor 釋放。
    let status = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            &mut found,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status.0 as i32));
    }
    // owner 指向 found 內部，所以 found 要活到比較完。
    let _found = Descriptor(found);
    // SAFETY: owner 和 expected 指向的描述元都還沒釋放。
    let trusted = !owner.0.is_null()
        && unsafe {
            EqualSid(owner, expected).is_ok() || IsWellKnownSid(owner, WinLocalSystemSid).as_bool()
        };
    if !trusted {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("資料夾不是由系統管理員建立的：{}", app_dir.display()),
        ));
    }
    Ok(())
}

/// 先設定 `data_dir`，再檢查和設定 `app_dir`。上層先設定好之後，
/// 一般權限的程式就不能再替換下層的資料夾。
fn secure_existing_with(data_dir: &Path, app_dir: &Path, sd: &Descriptor) -> io::Result<()> {
    if !dir_exists(data_dir)? {
        return Ok(());
    }
    sd.apply(data_dir)?;
    if !dir_exists(app_dir)? {
        return Ok(());
    }
    check_owner(app_dir, sd)?;
    sd.apply(app_dir)
}

fn create_with(data_dir: &Path, app_dir: &Path, sd: &Descriptor) -> io::Result<()> {
    create_if_missing(data_dir, sd)?;
    secure_existing_with(data_dir, app_dir, sd)?;
    if create_if_missing(app_dir, sd)? {
        // 檢查之後才有人建立：再跑一次，讓它檢查擁有者。
        secure_existing_with(data_dir, app_dir, sd)?;
    }
    Ok(())
}

/// `dir` 不存在時建立它。建立時發現它剛被別人建立就回傳 `true`，其他情況回傳 `false`。
fn create_if_missing(dir: &Path, sd: &Descriptor) -> io::Result<bool> {
    match fs::symlink_metadata(dir) {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => match sd.create_dir(dir) {
            Ok(()) => Ok(false),
            Err(e) if e.raw_os_error() == Some(ERROR_ALREADY_EXISTS.0 as i32) => Ok(true),
            Err(e) => Err(e),
        },
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::PathBuf;
    use std::process::Command;

    use windows::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
    };
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, READ_CONTROL,
    };
    use windows::core::PWSTR;

    use super::*;
    use crate::env::testing::TestEnv;

    const APP: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn 自己的行程是同一個帳號_編號_0_和_4_不是() {
        assert!(same_user_as(std::process::id()));
        assert!(!same_user_as(0));
        assert!(!same_user_as(4));
    }

    /// 目前使用者的 SID 字串。
    fn user_sid() -> String {
        let mut token = HANDLE::default();
        // SAFETY: token 是本地變數。
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.unwrap();
        // 用 u64 配置，讓緩衝區的對齊符合 TOKEN_USER。
        let mut buf = [0u64; 32];
        let mut len = 0u32;
        let mut text = PWSTR::null();
        // SAFETY: 緩衝區的大小一起傳入；token 用完就關閉；字串由系統配置，複製後釋放。
        unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr().cast()),
                size_of_val(&buf) as u32,
                &mut len,
            )
            .unwrap();
            CloseHandle(token).unwrap();
            let user = &*buf.as_ptr().cast::<TOKEN_USER>();
            ConvertSidToStringSidW(user.User.Sid, &mut text).unwrap();
            let sid = text.to_string().unwrap();
            LocalFree(Some(HLOCAL(text.0.cast())));
            sid
        }
    }

    /// 擁有者是目前使用者的描述元。
    fn user_descriptor() -> Descriptor {
        let sid = user_sid();
        Descriptor::parse(&format!(
            "O:{sid}D:P(A;OICI;FA;;;{sid})(A;OICI;0x1200a9;;;BU)"
        ))
        .unwrap()
    }

    /// 把描述元的 DACL 轉成 SDDL 字串。
    fn dacl_text(sd: &Descriptor) -> String {
        let mut text = PWSTR::null();
        // SAFETY: sd 有效；字串由系統配置，複製後釋放。
        unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                sd.0,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &mut text,
                None,
            )
            .unwrap();
            let s = text.to_string().unwrap();
            LocalFree(Some(HLOCAL(text.0.cast())));
            s
        }
    }

    /// 讀取檔案或資料夾目前的 DACL。
    fn read_dacl(path: &Path) -> String {
        let name = wide(path);
        let mut found = PSECURITY_DESCRIPTOR::default();
        // SAFETY: name 以 0 結尾；found 由系統配置，交給 Descriptor 釋放。
        let status = unsafe {
            GetNamedSecurityInfoW(
                PCWSTR(name.as_ptr()),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                None,
                None,
                &mut found,
            )
        };
        assert_eq!(status, ERROR_SUCCESS, "{}", path.display());
        dacl_text(&Descriptor(found))
    }

    /// DACL 字串裡的項目部分。
    fn aces(dacl: &str) -> &str {
        &dacl[dacl.find('(').expect("DACL 沒有任何項目")..]
    }

    fn assert_applied(dir: &Path, sd: &Descriptor) {
        let got = read_dacl(dir);
        assert!(got.starts_with("D:P"), "沒有保護旗標：{got}");
        assert_eq!(aces(&got), aces(&dacl_text(sd)));
    }

    /// 以一般方式建立資料夾，再把擁有者設成目前使用者，並給 Everyone 完整權限。
    ///
    /// 提升權限的行程建立的資料夾，擁有者可能是 Administrators，所以要明確指定擁有者。
    fn loose_dir(dir: &Path) {
        fs::create_dir(dir).unwrap();
        let sid = user_sid();
        Descriptor::parse(&format!("O:{sid}D:(A;OICI;FA;;;WD)"))
            .unwrap()
            .apply(dir)
            .unwrap();
    }

    /// 暫存根目錄底下的兩層資料夾路徑，兩個都還沒建立。
    fn paths(t: &TestEnv) -> (PathBuf, PathBuf) {
        let data = t.root.join("Cache");
        let app = data.join(APP);
        (data, app)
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

    fn hklm_env(t: &TestEnv) -> Env {
        let mut env = t.env_all_users.clone();
        env.reg_root = RegRoot::Hklm;
        env
    }

    #[test]
    fn 一般的測試行程不是_system() {
        assert!(!is_local_system());
    }

    #[test]
    fn 查詢系統管理員權限不會失敗() {
        assert_eq!(is_elevated(), is_elevated());
    }

    #[test]
    fn 正式的描述元解析得出來() {
        let sd = Descriptor::parse(SDDL).unwrap();
        assert!(sd.owner().is_ok());
        assert!(sd.dacl().is_ok());
    }

    #[test]
    fn 測試環境和目前使用者範圍不設定() {
        let t = TestEnv::new();
        for env in [&t.env, &t.env_all_users] {
            assert!(!applies(env));
            create(env, APP).unwrap();
            secure_existing(env, APP).unwrap();
            create_trash(env).unwrap();
            create_logs(env).unwrap();
            assert!(!env.data_dir.exists());
        }
    }

    #[test]
    fn 正式的整台電腦範圍要設定() {
        let t = TestEnv::new();
        assert!(applies(&hklm_env(&t)));
    }

    #[test]
    fn app_id_不合法_不動() {
        let t = TestEnv::new();
        let env = hklm_env(&t);
        for bad in ["", r"..\x"] {
            for f in [create, secure_existing] {
                let err = f(&env, bad).unwrap_err();
                assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad:?}：{err}");
            }
        }
        assert!(!env.data_dir.exists());
    }

    #[test]
    fn 不存在_create_建立兩層而且不繼承() {
        let t = TestEnv::new();
        let (data, app) = paths(&t);
        let sd = user_descriptor();
        create_with(&data, &app, &sd).unwrap();
        assert!(data.is_dir() && app.is_dir());
        assert_applied(&data, &sd);
        assert_applied(&app, &sd);
    }

    #[test]
    fn 不存在_secure_existing_什麼都不建立() {
        let t = TestEnv::new();
        let (data, app) = paths(&t);
        secure_existing_with(&data, &app, &user_descriptor()).unwrap();
        assert!(!data.exists() && !app.exists());
    }

    #[test]
    fn 原本寬鬆的資料夾_重新設定() {
        let t = TestEnv::new();
        let (data, app) = paths(&t);
        loose_dir(&data);
        loose_dir(&app);
        assert!(read_dacl(&app).contains(";WD)"));
        let sd = user_descriptor();
        create_with(&data, &app, &sd).unwrap();
        for dir in [&data, &app] {
            assert!(!read_dacl(dir).contains(";WD)"));
            assert_applied(dir, &sd);
        }
    }

    #[test]
    fn 暫存資料夾原本寬鬆_重新設定() {
        let t = TestEnv::new();
        let data = t.root.join("Cache");
        let trash = data.join(TRASH_DIR_NAME);
        loose_dir(&data);
        loose_dir(&trash);
        assert!(read_dacl(&trash).contains(";WD)"));
        let sd = user_descriptor();
        create_with(&data, &trash, &sd).unwrap();
        assert!(!read_dacl(&trash).contains(";WD)"));
        assert_applied(&trash, &sd);
    }

    #[test]
    fn 記錄檔資料夾原本寬鬆_重新設定() {
        let t = TestEnv::new();
        let data = t.root.join("Cache");
        let logs = data.join(LOGS_DIR_NAME);
        loose_dir(&data);
        loose_dir(&logs);
        assert!(read_dacl(&logs).contains(";WD)"));
        let sd = user_descriptor();
        create_with(&data, &logs, &sd).unwrap();
        assert!(!read_dacl(&logs).contains(";WD)"));
        assert_applied(&logs, &sd);
    }

    #[test]
    fn 擁有者不符_不採用() {
        let t = TestEnv::new();
        let (data, app) = paths(&t);
        fs::create_dir_all(&app).unwrap();
        assert!(data.is_dir());
        let before = read_dacl(&app);
        // 新建的資料夾，擁有者不會是 Users 群組。
        let other = Descriptor::parse("O:BUD:P(A;OICI;FA;;;BU)").unwrap();
        let err = check_owner(&app, &other).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{err}");
        assert_eq!(read_dacl(&app), before);
    }

    #[test]
    fn 資料夾是重新導向點_不動() {
        let t = TestEnv::new();
        let (data, app) = paths(&t);
        let target = t.root.join("elsewhere");
        fs::create_dir(&target).unwrap();
        fs::create_dir(&data).unwrap();
        junction(&app, &target);
        let before = read_dacl(&target);
        let sd = user_descriptor();
        assert!(secure_existing_with(&data, &app, &sd).is_err());
        assert!(create_with(&data, &app, &sd).is_err());
        assert_eq!(read_dacl(&target), before);
        fs::remove_dir(&app).unwrap();
    }

    #[test]
    fn 同名的是檔案_不動() {
        let t = TestEnv::new();
        let (data, app) = paths(&t);
        fs::write(&data, b"x").unwrap();
        let before = read_dacl(&data);
        let sd = user_descriptor();
        assert!(secure_existing_with(&data, &app, &sd).is_err());
        assert!(create_with(&data, &app, &sd).is_err());
        assert_eq!(read_dacl(&data), before);
        assert_eq!(fs::read(&data).unwrap(), b"x");
    }

    #[test]
    fn elevation_查得到結果() {
        let got = elevation();
        assert!(got.is_ok(), "{got:?}");
        assert_eq!(got.unwrap(), is_elevated());
    }

    #[test]
    fn 上層不存在_create_失敗() {
        let t = TestEnv::new();
        let parent = t.root.join("missing");
        let data = parent.join("Cache");
        assert!(create_with(&data, &data.join(APP), &user_descriptor()).is_err());
        assert!(!parent.exists());
    }

    /// 以 SDDL 測試 [`descriptor_is_protected`]。
    fn protected(sddl: &str, level: Level) -> bool {
        descriptor_is_protected(&Descriptor::parse(sddl).unwrap(), level)
            .unwrap_or_else(|e| panic!("{sddl}：{e}"))
    }

    /// 一般使用者帳號的 SID，只用在 SDDL 字串裡。
    const SOMEONE: &str = "S-1-5-21-1-2-3-1001";

    #[test]
    fn 正式的權限受到保護() {
        assert!(protected(SDDL, Level::Parent));
        assert!(protected(SDDL, Level::Root));
        assert!(protected(SDDL, Level::Target));
    }

    #[test]
    fn program_files_的權限受到保護() {
        // 實驗 19 的 results/raw.txt 裡，Program Files 底下以預設方式建立的資料夾。
        let ti = TRUSTED_INSTALLER;
        let sddl = format!(
            "O:{ti}D:AI(A;;FA;;;{ti})(A;CIIO;GA;;;{ti})(A;;FA;;;SY)(A;OICIIO;GA;;;SY)\
             (A;;FA;;;BA)(A;OICIIO;GA;;;BA)(A;;0x1200a9;;;BU)(A;OICIIO;GRGX;;;BU)\
             (A;OICIIO;GA;;;CO)(A;;0x1200a9;;;AC)(A;OICIIO;GRGX;;;AC)\
             (A;;0x1200a9;;;S-1-15-2-2)(A;OICIIO;GRGX;;;S-1-15-2-2)"
        );
        assert!(protected(&sddl, Level::Parent));
    }

    #[test]
    fn 新磁碟機的根目錄只有當成根目錄時受到保護() {
        let sddl = "O:SYD:(A;;FA;;;BA)(A;OICIIO;GA;;;BA)(A;;FA;;;SY)(A;OICIIO;GA;;;SY)\
                    (A;;0x1301bf;;;AU)(A;OICIIO;SDGXGWGR;;;AU)(A;;0x1200a9;;;BU)\
                    (A;OICIIO;GXGR;;;BU)";
        assert!(protected(sddl, Level::Root));
        assert!(!protected(sddl, Level::Parent));
    }

    #[test]
    fn 磁碟機底下預設的資料夾不受保護() {
        let sddl = "O:BAD:AI(A;ID;FA;;;BA)(A;OICIIOID;GA;;;BA)(A;ID;FA;;;SY)\
                    (A;OICIIOID;GA;;;SY)(A;ID;0x1301bf;;;AU)(A;OICIIOID;SDGXGWGR;;;AU)\
                    (A;ID;0x1200a9;;;BU)(A;OICIIOID;GXGR;;;BU)";
        assert!(!protected(sddl, Level::Parent));
    }

    #[test]
    fn 系統磁碟機的根目錄受到保護() {
        let ti = TRUSTED_INSTALLER;
        let sddl = format!(
            "O:{ti}D:PAI(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;BU)\
             (A;OICIIO;SDGXGWGR;;;AU)(A;;LC;;;AU)\
             (A;;0x1000a1;;;S-1-15-3-65536-1888954469-739942743-1668119174-2468466756-\
             4239452838-1296943325-355587736-700089176)"
        );
        assert!(protected(&sddl, Level::Root));
    }

    #[test]
    fn 根目錄允許某個使用者完整控制_不受保護() {
        for rights in ["FA", "GA"] {
            let sddl = format!("O:BAD:(A;;FA;;;BA)(A;;{rights};;;{SOMEONE})");
            assert!(!protected(&sddl, Level::Root), "{rights}");
        }
    }

    #[test]
    fn 根目錄不允許刪除下層和修改權限() {
        for mask in ["0x40", "0x40000", "0x80000"] {
            let sddl = format!("O:BAD:(A;;{mask};;;BU)");
            assert!(!protected(&sddl, Level::Root), "{mask}");
        }
    }

    #[test]
    fn 擁有者是一般使用者_不受保護() {
        let sddl = SDDL.replacen("O:BA", &format!("O:{SOMEONE}"), 1);
        assert!(!protected(&sddl, Level::Parent));
        assert!(!protected(&sddl, Level::Root));
        // 沒有擁有者。
        assert!(!protected("D:P(A;;FA;;;BA)", Level::Parent));
    }

    #[test]
    fn 沒有_dacl_不受保護_空的_dacl_受到保護() {
        for level in [Level::Root, Level::Parent, Level::Target] {
            assert!(!protected("O:BA", level));
            assert!(!protected("O:BAD:NO_ACCESS_CONTROL", level));
            assert!(protected("O:BAD:P", level));
        }
    }

    #[test]
    fn users_有任何一項多餘的權限_不受保護() {
        // 寫入檔案、新增資料夾、寫入屬性、刪除、刪除下層、修改權限、修改擁有者。
        for mask in [
            "0x2", "0x4", "0x100", "0x10000", "0x40", "0x40000", "0x80000",
        ] {
            let sddl = format!("O:BAD:P(A;;FA;;;BA)(A;;0x1200a9;;;BU)(A;;{mask};;;BU)");
            assert!(!protected(&sddl, Level::Parent), "{mask}");
        }
    }

    #[test]
    fn 只套用到下層的完整控制_只有安裝資料夾不受保護() {
        // 一般使用者群組和 CREATOR OWNER。
        for sid in ["BU", "CO"] {
            let sddl = format!("O:BAD:P(A;;FA;;;BA)(A;OICIIO;FA;;;{sid})");
            assert!(protected(&sddl, Level::Parent), "{sid}");
            assert!(protected(&sddl, Level::Root), "{sid}");
            assert!(!protected(&sddl, Level::Target), "{sid}");
        }
        // 只能讀取和執行，或是 SID 可以信任時，安裝資料夾也受到保護。
        let sddl = "O:BAD:P(A;OICIIO;GRGX;;;BU)(A;OICIIO;FA;;;BA)";
        assert!(protected(sddl, Level::Target));
    }

    #[test]
    fn 拒絕的項目不抵銷允許的項目() {
        let sddl = format!("O:BAD:P(D;;0x2;;;{SOMEONE})(A;;0x2;;;{SOMEONE})");
        assert!(!protected(&sddl, Level::Parent));
    }

    #[test]
    fn 含有條件的允許項目_不受保護() {
        let sddl = r#"O:BAD:P(XA;;FA;;;BU;(@User.Title=="PM"))"#;
        assert!(!protected(sddl, Level::Parent));
        assert!(!protected(sddl, Level::Root));
    }

    /// 以指定的存取權開啟資料夾。
    fn open_dir(path: &Path, access: u32) -> File {
        fs::OpenOptions::new()
            .access_mode(access)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(path)
            .unwrap()
    }

    /// 使用正式的所有使用者環境讀取真的資料夾。這裡只讀取，不需要系統管理員權限。
    #[test]
    fn 讀取真的資料夾() {
        let env = Env::all_users().unwrap();
        assert!(applies(&env));
        let access = FILE_READ_ATTRIBUTES.0 | READ_CONTROL.0;
        let programs = open_dir(&env.programs_dir, access);
        assert!(is_protected(&env, &programs, Level::Parent).unwrap());
        let t = TestEnv::new();
        let temp = open_dir(&t.root, access);
        assert!(!is_protected(&env, &temp, Level::Parent).unwrap());
        // 沒有 READ_CONTROL 時讀不到權限，要當成錯誤。
        let blind = open_dir(&env.programs_dir, FILE_READ_ATTRIBUTES.0);
        assert!(is_protected(&env, &blind, Level::Parent).is_err());
    }

    #[test]
    fn 設定後裡面的新檔案沿用權限() {
        let t = TestEnv::new();
        let (data, app) = paths(&t);
        let sd = user_descriptor();
        create_with(&data, &app, &sd).unwrap();
        let file = app.join("a.txt");
        fs::write(&file, b"a").unwrap();
        let got = read_dacl(&file);
        assert!(!got.starts_with("D:P"), "{got}");
        // 資料夾上的 `OICI` 項目，到了檔案上只剩繼承來的旗標 `ID`。
        let expected = aces(&dacl_text(&sd)).replace(";OICI;", ";ID;");
        assert_eq!(aces(&got), expected);
    }
}
