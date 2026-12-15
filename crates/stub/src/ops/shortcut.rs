//! 開始功能表捷徑（ADR-0002）：先記日誌，才建 `.lnk`。
//!
//! 「已經存在」的擋法：記日誌之前先檢查；記完之後用 `create_new` 先佔住檔名，
//! 再交給 `IPersistFile::Save`（Save 本身會直接蓋掉舊檔，所以不能只靠它）。
//! 出錯直接回傳，不自己回滾。

use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
#[cfg(test)]
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
#[cfg(test)]
use windows::Win32::System::Com::STGM_READ;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};

use crate::journal::{JournalWriter, Op};

#[cfg(test)]
mod tests;

/// 離開範圍時，如果是自己初始化的 COM 就收掉。
struct ComGuard {
    owned: bool,
}

/// 測試版才有：整個行程期間讓 COM 一直開著。
///
/// 測試是很多執行緒同時建捷徑，最後一個 `CoUninitialize` 會讓 COM 把外殼的 DLL 卸掉、
/// 下一個人又載回來；反覆幾次後 `Windows.FileExplorer.Common.dll` 會自己 `abort`，
/// 整支測試程式以 0xc0000409 結束（任務單 008 後記）。安裝檔本身不會這樣：畫面那條執行緒
/// 從頭到尾都開著 COM，一次執行也只建一個捷徑。
#[cfg(test)]
fn keep_com_loaded() {
    use windows::Win32::System::Com::CoIncrementMTAUsage;
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: 只是把 COM 的使用次數加一；故意不配對，行程結束時一起收掉。
        unsafe { CoIncrementMTAUsage() }.expect("CoIncrementMTAUsage");
    });
}

impl ComGuard {
    fn init() -> io::Result<ComGuard> {
        #[cfg(test)]
        keep_com_loaded();
        // SAFETY: 單純初始化目前執行緒的 COM；成功（含 S_FALSE）就要配一次 CoUninitialize。
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Ok(ComGuard { owned: true })
        } else if hr == RPC_E_CHANGED_MODE {
            // 這個執行緒已經用別的模式初始化過，直接用現成的，不用也不能收。
            Ok(ComGuard { owned: false })
        } else {
            Err(com_err(hr.into()))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: 只有 CoInitializeEx 成功才會有 owned 的 guard。
            unsafe { CoUninitialize() };
        }
    }
}

fn com_err(e: windows::core::Error) -> io::Error {
    io::Error::other(format!("COM 錯誤：{e}"))
}

/// 把名稱變成能當檔名的字串：`\ / : * ? " < > |` 和控制字元換成 `_`，
/// 結尾的空白和 `.` 拿掉，頭尾空白也拿掉，Windows 保留名稱在第一個 `.` 前面加 `_`。結果可能是空字串。
pub fn sanitize_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut out = replaced.trim().trim_end_matches(['.', ' ']).to_string();
    if is_reserved(&out) {
        // 加在第一個 `.` 前面：`LPT9.app` → `LPT9_.app`（裝置名稱看的是第一個點之前）。
        let at = out.find('.').unwrap_or(out.len());
        out.insert(at, '_');
    }
    out
}

/// Windows 保留的裝置名稱（CON、NUL、COM1、LPT1……，不分大小寫、不管副檔名）。
/// 程式名稱剛好是這些的話，後面加 `_`，不然建出來的檔名會被當成裝置。
fn is_reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let mut c = stem.chars();
    let prefix: String = c.by_ref().take(3).collect();
    let rest: String = c.collect();
    matches!(prefix.as_str(), "COM" | "LPT")
        && rest.chars().count() == 1
        && rest
            .chars()
            .all(|d| d.is_ascii_digit() || matches!(d, '¹' | '²' | '³'))
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// `create_shortcut` 會建在哪裡：`dir` 底下的 `<名稱>.lnk`。
///
/// 名稱的處理規則見 [`create_shortcut`]。升級時要先知道這個位置，才能看捷徑是不是已經存在。
pub fn shortcut_path(dir: &Path, name: &str, target: &Path) -> PathBuf {
    let mut stem = sanitize_name(name);
    if stem.is_empty() {
        let fallback = target
            .parent()
            .and_then(|p| p.file_name())
            .or_else(|| target.file_stem())
            .map(|s| sanitize_name(&s.to_string_lossy()))
            .unwrap_or_default();
        stem = if fallback.is_empty() {
            "App".to_string()
        } else {
            fallback
        };
    }
    dir.join(format!("{stem}.lnk"))
}

/// 在 `dir` 底下建 `<name>.lnk`，指向 `target`，工作目錄是 `target` 所在資料夾。
///
/// 先 `record(CreateShortcut { path })`，成功後才建。檔案已經存在 → `AlreadyExists`，
/// 原本的檔案不動。`name` 會先換掉不能用的字元；整個變空字串時改用 `target`
/// 所在資料夾的名字（也就是安裝資料夾名），再不行用 `target` 的檔名。
/// `dir` 要是已經存在的資料夾，`target` 要是絕對路徑（不必真的存在）。
pub fn create_shortcut(
    journal: &mut JournalWriter,
    dir: &Path,
    name: &str,
    target: &Path,
) -> io::Result<PathBuf> {
    let path = shortcut_path(dir, name, target);

    // 記日誌之前先擋：不然日誌會記著一個不是我們建的檔案，回滾時就刪到別人的東西。
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("捷徑已經存在，不覆蓋：{}", path.display()),
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }

    // 先記。
    journal.record(&[Op::CreateShortcut { path: path.clone() }])?;

    // 再做：先用 create_new 佔住檔名，Save 才會寫進這個空檔。
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("捷徑已經存在，不覆蓋：{}", path.display()),
                )
            } else {
                e
            }
        })?;

    save_link(&path, target)?;
    Ok(path)
}

fn save_link(path: &Path, target: &Path) -> io::Result<()> {
    let _com = ComGuard::init()?;
    let target_w = wide(target);
    let workdir_w = target.parent().map(wide);
    let path_w = wide(path);
    // SAFETY: 三個寬字串都以 0 結尾，並且活到呼叫結束；COM 已在本執行緒初始化。
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(com_err)?;
        link.SetPath(PCWSTR(target_w.as_ptr())).map_err(com_err)?;
        if let Some(w) = &workdir_w {
            link.SetWorkingDirectory(PCWSTR(w.as_ptr()))
                .map_err(com_err)?;
        }
        let file: IPersistFile = link.cast().map_err(com_err)?;
        file.Save(PCWSTR(path_w.as_ptr()), true).map_err(com_err)?;
    }
    Ok(())
}

/// 讀出捷徑指向的路徑（測試用）。
#[cfg(test)]
pub fn link_target(path: &Path) -> io::Result<PathBuf> {
    let _com = ComGuard::init()?;
    let path_w = wide(path);
    let mut buf = [0u16; 260];
    // SAFETY: 寬字串以 0 結尾，並且活到呼叫結束；緩衝區是長度 MAX_PATH 的 u16 陣列；
    // COM 已在本執行緒初始化。
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(com_err)?;
        let file: IPersistFile = link.cast().map_err(com_err)?;
        file.Load(PCWSTR(path_w.as_ptr()), STGM_READ)
            .map_err(com_err)?;
        link.GetPath(&mut buf, std::ptr::null_mut(), 0)
            .map_err(com_err)?;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..len])))
}
