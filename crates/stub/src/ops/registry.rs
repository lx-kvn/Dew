//! 登錄表操作（ADR-0002、ADR-0006、ADR-0015）：根由呼叫者指定（HKCU 或 HKLM），機碼一律是相對於該根的路徑。
//!
//! 這裡有 005 還原要用的低階函式（`restore_value`、`delete_key_if_empty`）和讀值，
//! 以及先記再做的寫入（`RegistryWriter`，007）。
//! 開機碼一律加 `KEY_WOW64_64KEY`，之後出 32 位元版也不會跑到 WOW6432Node 去。

use std::io;

use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE,
    KEY_WOW64_64KEY, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyExW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::HSTRING;

use crate::journal::{Op, RegRoot, RegValue};
use crate::ops::recorder::Recorder;
use crate::ops::remove::{Outcome, Why};

#[cfg(test)]
mod tests;

/// 開著的機碼，離開範圍時關掉。
pub(crate) struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: 只有開成功的控制代碼才會包成 Key。
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

impl Key {
    pub(crate) fn raw(&self) -> HKEY {
        self.0
    }
}

pub(crate) fn win_err(e: WIN32_ERROR) -> io::Error {
    io::Error::from_raw_os_error(e.0 as i32)
}

fn not_found(e: WIN32_ERROR) -> bool {
    e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND
}

/// 日誌裡的根對應到的登錄表根。整個程式只有這裡直接使用系統的根。
fn hive(root: RegRoot) -> HKEY {
    match root {
        RegRoot::Hkcu => HKEY_CURRENT_USER,
        RegRoot::Hklm => HKEY_LOCAL_MACHINE,
    }
}

/// 開 `root` 底下的機碼；不存在回傳 None。
pub(crate) fn open(root: RegRoot, key: &str, access: REG_SAM_FLAGS) -> io::Result<Option<Key>> {
    let name = HSTRING::from(key);
    let mut h = HKEY::default();
    // SAFETY: h 是我們自己的輸出變數，成功才包成 Key。
    let err = unsafe { RegOpenKeyExW(hive(root), &name, None, access | KEY_WOW64_64KEY, &mut h) };
    if err == ERROR_SUCCESS {
        Ok(Some(Key(h)))
    } else if not_found(err) {
        Ok(None)
    } else {
        Err(win_err(err))
    }
}

pub fn key_exists(root: RegRoot, key: &str) -> io::Result<bool> {
    Ok(open(root, key, KEY_READ)?.is_some())
}

/// 讀一個值的型別和原始資料；值或機碼不存在回傳 None。
pub fn read_value(root: RegRoot, key: &str, name: &str) -> io::Result<Option<RegValue>> {
    let Some(k) = open(root, key, KEY_QUERY_VALUE)? else {
        return Ok(None);
    };
    read_value_in(&k, name)
}

pub(crate) fn read_value_in(k: &Key, name: &str) -> io::Result<Option<RegValue>> {
    let name = HSTRING::from(name);
    let mut data: Vec<u8> = vec![0; 256];
    loop {
        let mut kind = REG_VALUE_TYPE(0);
        let mut len = data.len() as u32;
        // SAFETY: data 有 len bytes，函式只寫這麼多並回報實際長度。
        let err = unsafe {
            RegQueryValueExW(
                k.raw(),
                &name,
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut len),
            )
        };
        if err == ERROR_SUCCESS {
            data.truncate(len as usize);
            return Ok(Some(RegValue { kind: kind.0, data }));
        }
        if not_found(err) {
            return Ok(None);
        }
        if err == ERROR_MORE_DATA && (len as usize) > data.len() {
            data = vec![0; len as usize];
            continue;
        }
        return Err(win_err(err));
    }
}

/// 還原一個值：`prev` 是 None 代表原本沒有這個值 → 刪掉；有的話照原樣寫回去。
/// 機碼不見了（使用者自己刪的）→ Skipped。
pub fn restore_value(
    root: RegRoot,
    key: &str,
    name: &str,
    prev: Option<&RegValue>,
) -> io::Result<Outcome> {
    let Some(k) = open(root, key, KEY_QUERY_VALUE | KEY_SET_VALUE)? else {
        return Ok(Outcome::Skipped(Why::NotFound));
    };
    let hname = HSTRING::from(name);
    match prev {
        None => {
            // SAFETY: k 是開著的機碼。
            let err = unsafe { RegDeleteValueW(k.raw(), &hname) };
            if err == ERROR_SUCCESS {
                Ok(Outcome::Done)
            } else if not_found(err) {
                Ok(Outcome::Skipped(Why::NotFound))
            } else {
                Err(win_err(err))
            }
        }
        Some(v) => {
            // SAFETY: k 是開著的機碼；資料是我們自己的切片。
            let err = unsafe {
                RegSetValueExW(k.raw(), &hname, None, REG_VALUE_TYPE(v.kind), Some(&v.data))
            };
            if err == ERROR_SUCCESS {
                Ok(Outcome::Done)
            } else {
                Err(win_err(err))
            }
        }
    }
}

/// 機碼是空的（沒有子機碼、沒有值）才刪。不存在 → Skipped；不空 → Kept。
///
/// 這個函式用於本程式自己的解除安裝機碼，也用於和其他程式共用的 `Software\Classes`。
/// 呼叫的人只能在 Dew 剛移除自己的內容，或正在還原自己的項目時呼叫。
/// 檢查和刪除之間如果有其他程式寫入值，那個值會一起被刪除。這段時間很短。
pub fn delete_key_if_empty(root: RegRoot, key: &str) -> io::Result<Outcome> {
    let Some(k) = open(root, key, KEY_READ)? else {
        return Ok(Outcome::Skipped(Why::NotFound));
    };
    let (mut subkeys, mut values) = (0u32, 0u32);
    // SAFETY: k 是開著的機碼，兩個輸出變數是我們自己的。
    let err = unsafe {
        RegQueryInfoKeyW(
            k.raw(),
            None,
            None,
            None,
            Some(&mut subkeys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(win_err(err));
    }
    drop(k);
    if subkeys > 0 || values > 0 {
        return Ok(Outcome::Kept(Why::NotEmpty));
    }
    let name = HSTRING::from(key);
    // SAFETY: 刪的是 `root` 底下這一個機碼；RegDeleteKeyExW 有子機碼時會失敗，不會遞迴。
    let err = unsafe { RegDeleteKeyExW(hive(root), &name, KEY_WOW64_64KEY.0, None) };
    if err == ERROR_SUCCESS {
        Ok(Outcome::Done)
    } else if not_found(err) {
        Ok(Outcome::Skipped(Why::NotFound))
    } else {
        Err(win_err(err))
    }
}

/// 先記再做的登錄表寫入。出錯直接回傳，不自己回滾；回滾是呼叫的人用 005 的 `undo` 做的。
pub struct RegistryWriter<'a, 'j, 'r> {
    recorder: &'a mut Recorder<'j, 'r>,
    /// 日誌記的根和實際開機碼的根都用這個欄位。
    root: RegRoot,
    #[cfg(test)]
    fail: Option<tests::Fail>,
    #[cfg(test)]
    actions: usize,
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.to_string())
}

/// 機碼路徑要是相對、不含空的層、不含 NUL。
fn check_key(key: &str) -> io::Result<()> {
    if key.is_empty() || key.contains('\0') || key.split('\\').any(str::is_empty) {
        return Err(invalid(
            "機碼路徑要是不以 \\ 開頭或結尾、沒有空層的相對路徑",
        ));
    }
    Ok(())
}

impl<'a, 'j, 'r> RegistryWriter<'a, 'j, 'r> {
    pub fn new(recorder: &'a mut Recorder<'j, 'r>, root: RegRoot) -> Self {
        RegistryWriter {
            recorder,
            root,
            #[cfg(test)]
            fail: None,
            #[cfg(test)]
            actions: 0,
        }
    }

    /// 機碼不存在才建。缺的層從最上面那層開始，全部先記（由淺到深），再一層一層建。
    pub fn ensure_key(&mut self, key: &str) -> io::Result<()> {
        check_key(key)?;
        let parts: Vec<&str> = key.split('\\').collect();
        // 前面的層存在才有可能存在更深的層，所以找到第一個不存在的就夠了。
        let mut first_missing = parts.len();
        let mut prefix = String::new();
        for (i, part) in parts.iter().enumerate() {
            if i > 0 {
                prefix.push('\\');
            }
            prefix.push_str(part);
            if !key_exists(self.root, &prefix)? {
                first_missing = i;
                break;
            }
        }
        if first_missing == parts.len() {
            return Ok(());
        }
        let paths: Vec<String> = (first_missing..parts.len())
            .map(|i| parts[..=i].join("\\"))
            .collect();

        // 先記。
        let ops: Vec<Op> = paths
            .iter()
            .map(|p| Op::RegCreateKey {
                root: self.root,
                key: p.clone(),
            })
            .collect();
        self.recorder.record(&ops)?;

        // 再做。
        for p in &paths {
            #[cfg(test)]
            if self.inject(false) {
                return Err(io::Error::other("測試用的故意失敗"));
            }
            create_key(self.root, p)?;
            #[cfg(test)]
            if self.inject(true) {
                return Err(io::Error::other("測試用的故意失敗"));
            }
        }
        Ok(())
    }

    /// 寫字串值（`REG_SZ`）。機碼要已經存在。名稱 `""` 是預設值。
    pub fn set_string(&mut self, key: &str, name: &str, value: &str) -> io::Result<()> {
        let mut data = Vec::with_capacity((value.len() + 1) * 2);
        for u in value.encode_utf16().chain(std::iter::once(0)) {
            data.extend_from_slice(&u.to_le_bytes());
        }
        self.set_value(key, name, REG_SZ, data)
    }

    /// 寫 `REG_DWORD`。機碼要已經存在。
    pub fn set_dword(&mut self, key: &str, name: &str, value: u32) -> io::Result<()> {
        self.set_value(key, name, REG_DWORD, value.to_le_bytes().to_vec())
    }

    fn set_value(
        &mut self,
        key: &str,
        name: &str,
        kind: REG_VALUE_TYPE,
        data: Vec<u8>,
    ) -> io::Result<()> {
        check_key(key)?;
        if name.contains('\0') {
            return Err(invalid("值的名稱不能含 NUL"));
        }
        let Some(k) = open(self.root, key, KEY_QUERY_VALUE | KEY_SET_VALUE)? else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("機碼不存在：{key}"),
            ));
        };
        // 舊值要在寫之前讀，而且要先記起來。
        let prev = read_value_in(&k, name)?;
        self.recorder.record(&[Op::RegSetValue {
            root: self.root,
            key: key.to_string(),
            name: name.to_string(),
            prev,
        }])?;

        #[cfg(test)]
        if self.inject(false) {
            return Err(io::Error::other("測試用的故意失敗"));
        }
        let hname = HSTRING::from(name);
        // SAFETY: k 是開著的機碼；資料是我們自己的切片。
        let err = unsafe { RegSetValueExW(k.raw(), &hname, None, kind, Some(&data)) };
        if err != ERROR_SUCCESS {
            return Err(win_err(err));
        }
        #[cfg(test)]
        if self.inject(true) {
            return Err(io::Error::other("測試用的故意失敗"));
        }
        Ok(())
    }

    /// 測試用的故意失敗：第 `at` 個有副作用的動作。`midway` 為 false 是動作之前（日誌已記、事情沒做），
    /// 為 true 是動作做完之後。只有 `midway` 為 false 時才算一個新動作。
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

/// 建好 Uninstall 上層機碼（含所有不存在的上層），不記日誌。
/// 這一層在正式環境一般已經存在，也不在允許的根裡，所以不記、還原時也不刪。
pub fn ensure_parent_key(root: RegRoot, key: &str) -> io::Result<()> {
    check_key(key)?;
    create_key(root, key)
}

/// 刪除一個值。機碼或值本來就不存在時回傳 `false`。
pub(crate) fn delete_value(root: RegRoot, key: &str, name: &str) -> io::Result<bool> {
    let Some(k) = open(root, key, KEY_SET_VALUE)? else {
        return Ok(false);
    };
    let name = HSTRING::from(name);
    // SAFETY: k 是開著的機碼。
    let err = unsafe { RegDeleteValueW(k.raw(), &name) };
    if err == ERROR_SUCCESS {
        Ok(true)
    } else if not_found(err) {
        Ok(false)
    } else {
        Err(win_err(err))
    }
}

/// 建一個機碼（`RegCreateKeyExW` 會一併建出所有不存在的上層）。
pub(crate) fn create_key(root: RegRoot, key: &str) -> io::Result<()> {
    let name = HSTRING::from(key);
    let mut h = HKEY::default();
    // SAFETY: h 是我們自己的輸出變數，成功後立刻包成 Key 關掉。
    let err = unsafe {
        RegCreateKeyExW(
            hive(root),
            &name,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE | KEY_WOW64_64KEY,
            None,
            &mut h,
            None,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(win_err(err));
    }
    drop(Key(h));
    Ok(())
}
