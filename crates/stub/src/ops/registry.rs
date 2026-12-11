//! 登錄表操作（ADR-0002、ADR-0006）：根固定是 HKCU，機碼一律是相對 HKCU 的路徑。
//!
//! 這裡先放 005 還原要用的低階函式（`restore_value`、`delete_key_if_empty`）和讀值；
//! 寫入那一半（先記再做的 `RegistryWriter`）是 007。
//! 開機碼一律加 `KEY_WOW64_64KEY`，之後出 32 位元版也不會跑到 WOW6432Node 去。

use std::io;

use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE, KEY_WOW64_64KEY,
    REG_SAM_FLAGS, REG_VALUE_TYPE, RegCloseKey, RegDeleteKeyExW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::HSTRING;

use crate::journal::RegValue;
use crate::undo::{Outcome, Why};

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

/// 開 HKCU 底下的機碼；不存在回傳 None。
pub(crate) fn open(key: &str, access: REG_SAM_FLAGS) -> io::Result<Option<Key>> {
    let name = HSTRING::from(key);
    let mut h = HKEY::default();
    // SAFETY: h 是我們自己的輸出變數，成功才包成 Key。
    let err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &name,
            None,
            access | KEY_WOW64_64KEY,
            &mut h,
        )
    };
    if err == ERROR_SUCCESS {
        Ok(Some(Key(h)))
    } else if not_found(err) {
        Ok(None)
    } else {
        Err(win_err(err))
    }
}

pub fn key_exists(key: &str) -> io::Result<bool> {
    Ok(open(key, KEY_READ)?.is_some())
}

/// 讀一個值的型別和原始資料；值或機碼不存在回傳 None。
pub fn read_value(key: &str, name: &str) -> io::Result<Option<RegValue>> {
    let Some(k) = open(key, KEY_QUERY_VALUE)? else {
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
pub fn restore_value(key: &str, name: &str, prev: Option<&RegValue>) -> io::Result<Outcome> {
    let Some(k) = open(key, KEY_QUERY_VALUE | KEY_SET_VALUE)? else {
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
/// 檢查和刪除之間如果剛好有人寫了一個值進去，那個值會一起被刪掉；
/// 這個空檔很短，而且機碼本來就是本程式自己的解除安裝機碼底下。
pub fn delete_key_if_empty(key: &str) -> io::Result<Outcome> {
    let Some(k) = open(key, KEY_READ)? else {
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
    // SAFETY: 刪的是 HKCU 底下這一個機碼；RegDeleteKeyExW 有子機碼時會失敗，不會遞迴。
    let err = unsafe { RegDeleteKeyExW(HKEY_CURRENT_USER, &name, KEY_WOW64_64KEY.0, None) };
    if err == ERROR_SUCCESS {
        Ok(Outcome::Done)
    } else if not_found(err) {
        Ok(Outcome::Skipped(Why::NotFound))
    } else {
        Err(win_err(err))
    }
}
