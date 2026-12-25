//! 讀寫 PATH（ADR-0017）：只加入或移除一個項目，其他項目的文字、順序和空的項目都保持不變。
//!
//! 登錄表的位置由呼叫的人指定，安裝時取自 `Env`，還原時取自允許的根。
//! 值的名稱固定是 `Path`。這裡的函式不建立機碼。
//! 每一次寫回之前都重新讀取內容，避免蓋掉其他程式在寫日誌期間所做的修改。

use std::cell::Cell;
use std::io;
use std::path::Path;

use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, WPARAM};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{
    KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE, RegDeleteValueW,
    RegSetValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::env::Env;
use crate::journal::{Op, RegRoot};
use crate::ops::recorder::Recorder;
use crate::ops::registry::{self, Key, win_err};
use crate::ops::remove::{Outcome, Why};
use crate::roots::eq_ci;

#[cfg(test)]
mod tests;

/// 值的名稱。
const NAME: &str = "Path";
/// PATH 的長度上限，單位是 UTF-16，不含結尾的 NUL。
const MAX_UNITS: usize = 32_767;
/// 通知時每個視窗最多等待的毫秒數。
const NOTIFY_TIMEOUT_MS: u32 = 1000;

thread_local! {
    /// 這個執行緒修改過 PATH、而且還沒有通知其他視窗時是 `true`。
    ///
    /// 安裝和解除安裝都在同一個執行緒完成修改和通知，所以不需要跨執行緒的狀態。
    /// 同時執行的測試各在自己的執行緒，也不會互相影響。
    static CHANGED: Cell<bool> = const { Cell::new(false) };
}

/// 加入的結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    Added,
    AlreadyThere,
}

/// 解讀後的 PATH。
struct Content {
    kind: REG_VALUE_TYPE,
    entries: Vec<String>,
}

impl Content {
    /// 值不存在時使用的內容。
    fn new() -> Content {
        Content {
            kind: REG_EXPAND_SZ,
            entries: Vec::new(),
        }
    }

    /// 最後一個與 `dir` 相同的項目。
    fn rfind(&self, dir: &str) -> Option<usize> {
        self.entries
            .iter()
            .rposition(|e| same_entry(e, dir, self.kind))
    }

    fn text(&self) -> String {
        self.entries.join(";")
    }

    /// 寫回之後的長度，單位是 UTF-16，不含結尾的 NUL。
    fn units(&self) -> usize {
        self.text().encode_utf16().count()
    }
}

/// 值目前的狀態。
enum State {
    Missing,
    /// 類型或內容無法處理，不能修改。
    Invalid,
    Found(Content),
}

fn load(k: &Key) -> io::Result<State> {
    let Some(value) = registry::read_value_in(k, NAME)? else {
        return Ok(State::Missing);
    };
    let kind = REG_VALUE_TYPE(value.kind);
    if (kind != REG_SZ && kind != REG_EXPAND_SZ) || value.data.len() % 2 != 0 {
        return Ok(State::Invalid);
    }
    let mut units: Vec<u16> = value
        .data
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    while units.last() == Some(&0) {
        units.pop();
    }
    if units.contains(&0) {
        return Ok(State::Invalid);
    }
    let Ok(text) = String::from_utf16(&units) else {
        return Ok(State::Invalid);
    };
    let entries = if text.is_empty() {
        Vec::new()
    } else {
        text.split(';').map(str::to_string).collect()
    };
    Ok(State::Found(Content { kind, entries }))
}

fn unreadable() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "PATH 的類型或內容無法處理，沒有修改",
    )
}

fn too_long() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "加入項目後 PATH 超過長度上限，沒有修改",
    )
}

/// 讀取內容。值不存在時是 `None`，無法處理時是錯誤。
fn load_usable(k: &Key) -> io::Result<Option<Content>> {
    match load(k)? {
        State::Missing => Ok(None),
        State::Invalid => Err(unreadable()),
        State::Found(c) => Ok(Some(c)),
    }
}

/// 以原本的類型寫回，結尾是一個 NUL。
fn store(k: &Key, content: &Content) -> io::Result<()> {
    let data: Vec<u8> = content
        .text()
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    let name = HSTRING::from(NAME);
    // SAFETY: k 是開著的機碼；資料是我們自己的切片。
    let err = unsafe { RegSetValueExW(k.raw(), &name, None, content.kind, Some(&data)) };
    if err != ERROR_SUCCESS {
        return Err(win_err(err));
    }
    CHANGED.set(true);
    Ok(())
}

fn delete_value(k: &Key) -> io::Result<()> {
    let name = HSTRING::from(NAME);
    // SAFETY: k 是開著的機碼。
    let err = unsafe { RegDeleteValueW(k.raw(), &name) };
    if err != ERROR_SUCCESS {
        return Err(win_err(err));
    }
    CHANGED.set(true);
    Ok(())
}

/// 取出目前執行緒有沒有修改過 PATH，並重設成 `false`。
fn take_changed() -> bool {
    CHANGED.replace(false)
}

/// 目前執行緒修改過 PATH 時，通知其他視窗環境變數已經改變（ADR-0017 第 5 節）。
///
/// 之後開啟的終端機才會使用新的 PATH。呼叫的人要在結果送出之後呼叫，而且要和修改 PATH
/// 在同一個執行緒。測試環境不傳送。傳送失敗只記錄一行訊息，不影響安裝或解除安裝的結果。
pub fn notify(env: &Env, log: &mut dyn FnMut(&str)) {
    if !take_changed() || !env.notify_environment {
        return;
    }
    let section = w!("Environment");
    // SAFETY: lParam 指向以 0 結尾的靜態字串，在呼叫期間一直有效。
    let sent = unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(section.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            NOTIFY_TIMEOUT_MS,
            None,
        )
    };
    if sent.0 == 0 {
        let e = io::Error::last_os_error();
        log(&format!("無法通知其他視窗 PATH 已經改變：{e}"));
    }
}

/// 比對用的寫法：去除前後的空白和引號，統一使用 `\`，再去除結尾的 `\`。
fn comparable(s: &str) -> Vec<u16> {
    s.trim_matches(|c: char| c.is_whitespace() || c == '"')
        .replace('/', "\\")
        .trim_end_matches('\\')
        .encode_utf16()
        .collect()
}

/// 展開環境變數。結果只用於比對，不寫回。失敗時是 `None`。
fn expand(s: &str) -> Option<String> {
    let src: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    let mut buf = vec![0u16; 300];
    loop {
        // SAFETY: src 以 0 結尾；緩衝區由本函式配置，長度一併傳入。
        let n = unsafe { ExpandEnvironmentStringsW(PCWSTR(src.as_ptr()), Some(&mut buf)) } as usize;
        if n == 0 {
            return None;
        }
        // 回傳值包含結尾的 NUL。
        if n <= buf.len() {
            return String::from_utf16(&buf[..n - 1]).ok();
        }
        buf = vec![0u16; n];
    }
}

/// 引號不成對的文字是被 `;` 切開的半段。
///
/// 例如 `"C:\a;x"` 是一個以引號包住、含有分號的項目，分割後的第一段是 `"C:\a`。
/// 去除引號後它看起來與資料夾 `C:\a` 相同，移除它會破壞別人的項目。
fn has_unpaired_quote(s: &str) -> bool {
    !s.matches('"').count().is_multiple_of(2)
}

/// PATH 的項目 `entry` 是不是資料夾 `dir`。引號不成對的項目一律視為不相同。
fn same_entry(entry: &str, dir: &str, kind: REG_VALUE_TYPE) -> bool {
    if has_unpaired_quote(entry) {
        return false;
    }
    let want = comparable(dir);
    // 展開環境變數後的文字也要檢查引號，因為變數的值可能含有引號。
    let matches = |s: &str| {
        if has_unpaired_quote(s) {
            return false;
        }
        let have = comparable(s);
        !have.is_empty() && !want.is_empty() && eq_ci(&have, &want)
    };
    matches(entry)
        || (kind == REG_EXPAND_SZ
            && entry.contains('%')
            && expand(entry).is_some_and(|e| matches(&e)))
}

fn dir_text(dir: &Path) -> io::Result<&str> {
    dir.to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "資料夾路徑不是正確的 UTF-16"))
}

/// PATH 裡有沒有 `dir`。機碼或值不存在時是 `false`。
pub fn contains(root: RegRoot, key: &str, dir: &Path) -> io::Result<bool> {
    let dir = dir_text(dir)?;
    let Some(k) = registry::open(root, key, KEY_QUERY_VALUE)? else {
        return Ok(false);
    };
    Ok(load_usable(&k)?.is_some_and(|c| c.rfind(dir).is_some()))
}

/// 先記日誌，再把 `dir` 加到 PATH 的最後面。
pub fn add(rec: &mut Recorder, root: RegRoot, key: &str, dir: &Path) -> io::Result<Added> {
    let text = dir_text(dir)?;
    let Some(k) = registry::open(root, key, KEY_QUERY_VALUE | KEY_SET_VALUE)? else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("機碼不存在：{key}"),
        ));
    };
    let old = load_usable(&k)?;
    let created_value = old.is_none();
    let mut planned = old.unwrap_or_else(Content::new);
    if planned.rfind(text).is_some() {
        return Ok(Added::AlreadyThere);
    }
    planned.entries.push(text.to_string());
    if planned.units() > MAX_UNITS {
        return Err(too_long());
    }

    rec.record(&[Op::AddPathEntry {
        dir: dir.to_path_buf(),
        created_value,
    }])?;
    after_record();

    // 寫日誌期間其他程式可能修改了 PATH，所以重新讀取。
    let mut now = load_usable(&k)?.unwrap_or_else(Content::new);
    if now.rfind(text).is_some() {
        return Ok(Added::Added);
    }
    now.entries.push(text.to_string());
    if now.units() > MAX_UNITS {
        return Err(too_long());
    }
    store(&k, &now)?;
    Ok(Added::Added)
}

/// 先記日誌，再移除最後一個與 `dir` 相同的項目。回傳是否移除了項目。
pub fn remove(rec: &mut Recorder, root: RegRoot, key: &str, dir: &Path) -> io::Result<bool> {
    let text = dir_text(dir)?;
    let Some(k) = registry::open(root, key, KEY_QUERY_VALUE | KEY_SET_VALUE)? else {
        return Ok(false);
    };
    let Some(index) = load_usable(&k)?.and_then(|c| c.rfind(text)) else {
        return Ok(false);
    };

    rec.record(&[Op::RemovePathEntry {
        dir: dir.to_path_buf(),
        // 內容不超過登錄表值的大小，項目數不會超出 u32。
        index: u32::try_from(index).map_err(|_| unreadable())?,
    }])?;
    after_record();

    let Some(mut now) = load_usable(&k)? else {
        return Ok(true);
    };
    if let Some(i) = now.rfind(text) {
        now.entries.remove(i);
        store(&k, &now)?;
    }
    Ok(true)
}

/// 還原 `add_path_entry`：移除最後一個相同的項目。`Path` 是安裝時建立的而且內容是空的時候刪除它。
pub(crate) fn undo_add(
    root: RegRoot,
    key: &str,
    dir: &Path,
    created_value: bool,
) -> io::Result<Outcome> {
    let text = dir_text(dir)?;
    let Some(k) = registry::open(root, key, KEY_QUERY_VALUE | KEY_SET_VALUE)? else {
        return Ok(Outcome::Skipped(Why::NotFound));
    };
    let mut content = match load(&k)? {
        State::Missing => return Ok(Outcome::Skipped(Why::NotFound)),
        State::Invalid => return Ok(Outcome::Kept(Why::Modified)),
        State::Found(c) => c,
    };
    let found = content.rfind(text);
    if let Some(i) = found {
        content.entries.remove(i);
    }
    if created_value && content.text().is_empty() {
        delete_value(&k)?;
        return Ok(Outcome::Done);
    }
    if found.is_none() {
        return Ok(Outcome::Skipped(Why::NotFound));
    }
    store(&k, &content)?;
    Ok(Outcome::Done)
}

/// 還原 `remove_path_entry`：目前沒有相同的項目時，放回原本的位置。
pub(crate) fn undo_remove(root: RegRoot, key: &str, dir: &Path, index: u32) -> io::Result<Outcome> {
    let text = dir_text(dir)?;
    let Some(k) = registry::open(root, key, KEY_QUERY_VALUE | KEY_SET_VALUE)? else {
        return Ok(Outcome::Skipped(Why::NotFound));
    };
    let mut content = match load(&k)? {
        State::Missing => Content::new(),
        State::Invalid => return Ok(Outcome::Kept(Why::Modified)),
        State::Found(c) => c,
    };
    if content.rfind(text).is_some() {
        return Ok(Outcome::Skipped(Why::NotFound));
    }
    let at = (index as usize).min(content.entries.len());
    content.entries.insert(at, text.to_string());
    if content.units() > MAX_UNITS {
        return Err(too_long());
    }
    store(&k, &content)?;
    Ok(Outcome::Done)
}

/// 測試用的停靠點：日誌記好之後、重新讀取之前執行一次。正式版沒有任何動作。
fn after_record() {
    #[cfg(test)]
    if let Some(f) = tests::AFTER_RECORD.take() {
        f();
    }
}
