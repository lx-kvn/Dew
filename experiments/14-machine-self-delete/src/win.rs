//! 實驗 14 用到的 Windows API 包裝。失敗時一律回傳 Windows 錯誤碼。

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_MULTI_SZ, RegGetValueW};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

/// 整台電腦範圍的 `Installer Cache` 要使用的安全性描述元。
pub const SDDL: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";

/// 等子行程結束的上限。權限確認視窗之後的工作很短，超過這個時間代表出了問題。
const CHILD_TIMEOUT_MS: u32 = 120_000;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// 把 `windows` crate 的錯誤換回 Windows 錯誤碼。
fn code(e: &windows::core::Error) -> u32 {
    let hr = e.code().0 as u32;
    if hr & 0xffff_0000 == 0x8007_0000 {
        hr & 0xffff
    } else {
        hr
    }
}

fn check(status: WIN32_ERROR) -> Result<(), u32> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(status.0)
    }
}

pub fn local_time() -> String {
    // SAFETY: 沒有參數的系統呼叫
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

pub fn temp_dir() -> Result<PathBuf, u32> {
    let mut buf = [0u16; 1024];
    // SAFETY: 緩衝區的長度由切片傳入
    let n = unsafe { GetTempPath2W(Some(&mut buf)) } as usize;
    if n == 0 || n >= buf.len() {
        // SAFETY: 沒有參數的系統呼叫
        return Err(unsafe { GetLastError() }.0);
    }
    Ok(PathBuf::from(OsString::from_wide(&buf[..n])))
}

pub fn module_path() -> Result<PathBuf, u32> {
    let mut buf = vec![0u16; 32768];
    // SAFETY: 緩衝區的長度由切片傳入
    let n = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
    if n == 0 || n >= buf.len() {
        // SAFETY: 沒有參數的系統呼叫
        return Err(unsafe { GetLastError() }.0);
    }
    Ok(PathBuf::from(OsString::from_wide(&buf[..n])))
}

fn process_token(access: TOKEN_ACCESS_MASK) -> Result<HANDLE, u32> {
    let mut token = HANDLE::default();
    // SAFETY: token 是本地變數
    unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut token) }.map_err(|e| code(&e))?;
    Ok(token)
}

/// 目前的行程是否已提升權限。
pub fn is_elevated() -> Result<bool, u32> {
    let token = process_token(TOKEN_QUERY)?;
    let mut el = TOKEN_ELEVATION::default();
    let mut len = 0u32;
    // SAFETY: 緩衝區是本地變數，大小正確；token 用完即關閉
    let r = unsafe {
        let r = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut el as *mut _ as _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        let _ = CloseHandle(token);
        r
    };
    r.map_err(|e| code(&e))?;
    Ok(el.TokenIsElevated != 0)
}

/// 啟用一項權限。權杖裡沒有這項權限時回傳 `ERROR_NOT_ALL_ASSIGNED`。
pub fn enable_privilege(name: &str) -> Result<(), u32> {
    let token = process_token(TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY)?;
    let mut tp = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: LUID::default(),
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    // SAFETY: 結構都是本地變數；token 用完即關閉
    unsafe {
        let r = LookupPrivilegeValueW(None, &HSTRING::from(name), &mut tp.Privileges[0].Luid)
            .and_then(|()| AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None));
        // AdjustTokenPrivileges 成功時也可能只啟用了一部分，要看 GetLastError
        let last = GetLastError();
        let _ = CloseHandle(token);
        r.map_err(|e| code(&e))?;
        check(last)
    }
}

/// 由 `SDDL` 轉換出來的安全性描述元。
pub struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    pub fn parse(sddl: &str) -> Result<Self, u32> {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: sd 是本地變數；配置的記憶體由 Drop 釋放
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(sddl),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
        }
        .map_err(|e| code(&e))?;
        Ok(Self(sd))
    }

    pub fn create_dir(&self, path: &Path) -> Result<(), u32> {
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: false.into(),
        };
        let w = wide(path.as_os_str());
        // SAFETY: w 以 0 結尾；sa 和描述元活到呼叫結束
        unsafe { CreateDirectoryW(PCWSTR(w.as_ptr()), Some(&sa)) }.map_err(|e| code(&e))
    }

    /// 把擁有者和不繼承上層的 DACL 套用到已經存在的資料夾。
    pub fn apply_protected(&self, path: &Path) -> Result<(), u32> {
        let mut owner = PSID::default();
        let mut owner_defaulted = windows::core::BOOL::default();
        let mut present = windows::core::BOOL::default();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut dacl_defaulted = windows::core::BOOL::default();
        // SAFETY: self.0 是有效的描述元，取出的指標在 self 存活期間有效
        unsafe {
            GetSecurityDescriptorOwner(self.0, &mut owner, &mut owner_defaulted)
                .map_err(|e| code(&e))?;
            GetSecurityDescriptorDacl(self.0, &mut present, &mut dacl, &mut dacl_defaulted)
                .map_err(|e| code(&e))?;
        }
        // 空指標的 DACL 代表任何人都有完整權限，不能套用
        if !present.as_bool() || dacl.is_null() {
            return Err(ERROR_INVALID_ACL.0);
        }
        set_security(
            path,
            OWNER_SECURITY_INFORMATION
                | DACL_SECURITY_INFORMATION
                | PROTECTED_DACL_SECURITY_INFORMATION,
            owner,
            dacl,
        )
    }

    /// 把擁有者設成描述元的擁有者，DACL 改成空的 DACL 加上繼承上層。
    pub fn apply_inherited(&self, path: &Path) -> Result<(), u32> {
        let mut owner = PSID::default();
        let mut owner_defaulted = windows::core::BOOL::default();
        // SAFETY: self.0 是有效的描述元
        unsafe { GetSecurityDescriptorOwner(self.0, &mut owner, &mut owner_defaulted) }
            .map_err(|e| code(&e))?;
        let mut acl = ACL::default();
        // SAFETY: acl 的大小剛好是一個沒有任何項目的 ACL
        unsafe { InitializeAcl(&mut acl, size_of::<ACL>() as u32, ACL_REVISION) }
            .map_err(|e| code(&e))?;
        set_security(
            path,
            OWNER_SECURITY_INFORMATION
                | DACL_SECURITY_INFORMATION
                | UNPROTECTED_DACL_SECURITY_INFORMATION,
            owner,
            &acl,
        )
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: 由 ConvertStringSecurityDescriptorToSecurityDescriptorW 配置
        unsafe {
            LocalFree(Some(HLOCAL(self.0.0)));
        }
    }
}

fn set_security(
    path: &Path,
    info: OBJECT_SECURITY_INFORMATION,
    owner: PSID,
    dacl: *const ACL,
) -> Result<(), u32> {
    let w = wide(path.as_os_str());
    // SAFETY: w 以 0 結尾；owner 和 dacl 在呼叫期間有效
    check(unsafe {
        SetNamedSecurityInfoW(
            PCWSTR(w.as_ptr()),
            SE_FILE_OBJECT,
            info,
            Some(owner),
            None,
            Some(dacl),
            None,
        )
    })
}

/// 讀取檔案或資料夾的擁有者和 DACL，轉成 SDDL 字串。
pub fn security_string(path: &Path) -> Result<String, u32> {
    let info = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let w = wide(path.as_os_str());
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: w 以 0 結尾；sd 由系統配置，下面釋放
    check(unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(w.as_ptr()),
            SE_FILE_OBJECT,
            info,
            None,
            None,
            None,
            None,
            &mut sd,
        )
    })?;
    let sd = Descriptor(sd);
    let mut s = PWSTR::null();
    // SAFETY: sd 有效；s 由系統配置，複製後釋放
    unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            sd.0,
            SDDL_REVISION_1,
            info,
            &mut s,
            None,
        )
        .map_err(|e| code(&e))?;
        let out = String::from_utf16_lossy(s.as_wide());
        LocalFree(Some(HLOCAL(s.0 as _)));
        Ok(out)
    }
}

pub fn delete_file(path: &Path) -> Result<(), u32> {
    let w = wide(path.as_os_str());
    // SAFETY: w 以 0 結尾
    unsafe { DeleteFileW(PCWSTR(w.as_ptr())) }.map_err(|e| code(&e))
}

pub fn remove_dir(path: &Path) -> Result<(), u32> {
    let w = wide(path.as_os_str());
    // SAFETY: w 以 0 結尾
    unsafe { RemoveDirectoryW(PCWSTR(w.as_ptr())) }.map_err(|e| code(&e))
}

/// 在同一顆磁碟裡改名。不加任何旗標，所以不會跨磁碟複製，也不會覆蓋既有的檔案。
pub fn rename(from: &Path, to: &Path) -> Result<(), u32> {
    let f = wide(from.as_os_str());
    let t = wide(to.as_os_str());
    // SAFETY: 兩個字串都以 0 結尾
    unsafe { MoveFileExW(PCWSTR(f.as_ptr()), PCWSTR(t.as_ptr()), MOVE_FILE_FLAGS(0)) }
        .map_err(|e| code(&e))
}

pub fn delete_on_reboot(path: &Path) -> Result<(), u32> {
    let w = wide(path.as_os_str());
    // SAFETY: w 以 0 結尾
    unsafe {
        MoveFileExW(
            PCWSTR(w.as_ptr()),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
    }
    .map_err(|e| code(&e))
}

/// 32 個小寫十六進位字元的亂數。
pub fn random_hex() -> Result<String, u32> {
    let mut bytes = [0u8; 16];
    // SAFETY: 緩衝區的長度由切片傳入
    let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status.is_err() {
        return Err(status.0 as u32);
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// 讀取 `PendingFileRenameOperations`，回傳（來源，目標）的清單。值不存在時回傳 `None`。
/// 本函式只讀取登錄表。
pub fn pending_renames() -> Result<Option<Vec<(String, String)>>, u32> {
    let key = w!(r"SYSTEM\CurrentControlSet\Control\Session Manager");
    let value = w!("PendingFileRenameOperations");
    let mut size = 0u32;
    // SAFETY: 第一次呼叫只取得大小
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            value,
            RRF_RT_REG_MULTI_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    check(status)?;
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    // SAFETY: buf 至少有 size 個位元組
    check(unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            value,
            RRF_RT_REG_MULTI_SZ,
            None,
            Some(buf.as_mut_ptr() as _),
            Some(&mut size),
        )
    })?;
    buf.truncate(size as usize / 2);
    // 目標是空字串代表刪除，所以清單裡會有連續的 0，不能在第一個空字串就停下來。
    // 資料是「來源 0 目標 0」一組一組排列，來源一定不是空字串。
    let parts: Vec<String> = buf
        .split(|&c| c == 0)
        .map(String::from_utf16_lossy)
        .collect();
    Ok(Some(
        parts
            .chunks(2)
            .take_while(|c| !c[0].is_empty())
            .map(|c| (c[0].clone(), c.get(1).cloned().unwrap_or_default()))
            .collect(),
    ))
}

fn wait_exit_code(process: HANDLE) -> Result<u32, u32> {
    // SAFETY: process 是呼叫端交給本函式的行程 handle，本函式負責關閉
    unsafe {
        let wait = WaitForSingleObject(process, CHILD_TIMEOUT_MS);
        let result = if wait == WAIT_OBJECT_0 {
            let mut exit = 0u32;
            GetExitCodeProcess(process, &mut exit)
                .map(|()| exit)
                .map_err(|e| code(&e))
        } else if wait == WAIT_TIMEOUT {
            Err(WAIT_TIMEOUT.0)
        } else {
            Err(GetLastError().0)
        };
        let _ = CloseHandle(process);
        result
    }
}

/// 以 `runas` 啟動 `exe`，等它結束，回傳結束碼。使用者按「否」時回傳 `ERROR_CANCELLED`。
pub fn run_as_admin(exe: &Path, args: &str) -> Result<u32, u32> {
    let file = wide(exe.as_os_str());
    let params = wide(OsStr::new(args));
    // SAFETY: 本執行緒的 COM 初始化，ShellExecuteExW 需要
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: 字串都以 0 結尾，活到呼叫結束
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| code(&e))?;
    wait_exit_code(info.hProcess)
}

/// 以 `CreateProcessW` 啟動 `exe`（子行程沿用目前的權限），等它結束，回傳結束碼。
pub fn run_child(exe: &Path, args: &str, cwd: &Path) -> Result<u32, u32> {
    let app = wide(exe.as_os_str());
    let dir = wide(cwd.as_os_str());
    let mut cmd = wide(OsStr::new(&format!("\"{}\" {args}", exe.display())));
    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: 字串都以 0 結尾，活到呼叫結束；si、pi 是本地變數
    unsafe {
        CreateProcessW(
            PCWSTR(app.as_ptr()),
            Some(PWSTR(cmd.as_mut_ptr())),
            None,
            None,
            false,
            PROCESS_CREATION_FLAGS(0),
            None,
            PCWSTR(dir.as_ptr()),
            &si,
            &mut pi,
        )
        .map_err(|e| code(&e))?;
        let _ = CloseHandle(pi.hThread);
    }
    wait_exit_code(pi.hProcess)
}
