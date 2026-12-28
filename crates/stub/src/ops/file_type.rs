//! 檔案關聯（ADR-0022）：判斷副檔名有沒有其他 App、登錄和移除檔案類型，以及它們的還原。
//!
//! `Software\Classes` 由所有程式共用，所以這裡遵守下列規則。
//!
//! - 寫入和刪除的位置只取自 [`AllowedRoots::classes_location`]，不取自日誌。
//! - 值只有在內容仍然和 Dew 寫入的相同時才刪除。`OpenWithProgids` 的值以名稱辨識，
//!   因為 ProgID 的名稱只屬於這個 App。
//! - 機碼只有在完全空白時才刪除（[`registry::delete_key_if_empty`]），不刪除整個樹狀結構。
//! - 不寫入 `.ext` 的預設值，也不修改 `UserChoice`。
//!
//! 每個修改的函式先讀取目前的狀態，再寫日誌，最後修改登錄表。只有寫日誌失敗時回傳 `Err`。

use std::cell::Cell;
use std::io;
use std::path::Path;

use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ, REG_NONE, REG_SZ, REG_VALUE_TYPE, RegEnumValueW,
    RegSetValueExW,
};
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::core::{HSTRING, PWSTR};

use crate::env::Env;
use crate::journal::{Op, RegRoot, RegValue, app_exe_ok, file_ext_ok, type_name_ok};
use crate::ops::recorder::{RecordError, Recorder};
use crate::ops::registry::{self, win_err};
use crate::ops::remove::{Outcome, Why};
use crate::roots::{AllowedRoots, eq_ci};

#[cfg(test)]
mod tests;

thread_local! {
    /// 這個執行緒修改過檔案關聯、而且還沒有通知 Windows 時是 `true`。
    ///
    /// 安裝和解除安裝都在同一個執行緒完成修改和通知，和 PATH 的通知相同。
    static CHANGED: Cell<bool> = const { Cell::new(false) };
}

/// 目前執行緒修改過檔案關聯時，通知 Windows 檔案關聯已經改變（ADR-0022 第 4 節）。
///
/// 呼叫的人要和修改登錄表在同一個執行緒。測試環境不傳送。
pub fn notify(env: &Env) {
    if !CHANGED.replace(false) || !env.notify_environment {
        return;
    }
    // SAFETY: SHCNE_ASSOCCHANGED 搭配 SHCNF_IDLIST 時，兩個項目參數必須是空的。
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

/// 刪除一個值，成功時記下需要通知。
fn delete_value(root: RegRoot, key: &str, name: &str) -> io::Result<bool> {
    let deleted = registry::delete_value(root, key, name)?;
    if deleted {
        CHANGED.set(true);
    }
    Ok(deleted)
}

/// 副檔名目前的使用情況。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handler {
    /// 沒有其他 App 使用。
    None,
    /// 已經有其他 App 使用。
    Other,
}

/// 登錄或移除的結果。
#[derive(Debug)]
pub enum Changed {
    Done,
    /// 不需要修改，沒有寫進日誌。
    NotThere,
    /// 目前的內容屬於別的程式，沒有修改，也沒有寫進日誌。
    Conflict,
    /// 讀寫登錄表失敗，或傳入的內容不正確。
    Failed(io::Error),
}

/// App 的機碼底下開啟命令的狀態。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Absent,
    Ours,
    Other,
}

fn ext_key(classes: &str, ext: &str) -> String {
    format!(r"{classes}\.{ext}")
}

fn list_key(classes: &str, ext: &str) -> String {
    format!(r"{classes}\.{ext}\OpenWithProgids")
}

fn command_key(base: &str) -> String {
    format!(r"{base}\shell\open\command")
}

fn icon_key(prog_key: &str) -> String {
    format!(r"{prog_key}\DefaultIcon")
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_string())
}

/// 檢查副檔名。不合格的內容不可以用來組成機碼路徑。
fn check_ext(ext: &str) -> io::Result<()> {
    if file_ext_ok(ext) {
        Ok(())
    } else {
        Err(invalid("副檔名不可以登錄成檔案類型"))
    }
}

/// 主程式路徑的文字。
fn exe_text(exe: &Path) -> io::Result<&str> {
    exe.to_str()
        .filter(|_| app_exe_ok(exe))
        .ok_or_else(|| invalid("主程式的路徑不可以用在開啟命令"))
}

fn command_text(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}

fn icon_text(exe: &str) -> String {
    format!("\"{exe}\",0")
}

/// App 的機碼：`<classes_key>\Applications\<exe 的檔名>`。
fn app_key(classes: &str, exe: &Path) -> io::Result<String> {
    let name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("主程式的路徑沒有檔名"))?;
    Ok(format!(r"{classes}\Applications\{name}"))
}

/// ProgID 的三個預設值：機碼和內容。
fn prog_defaults(prog_key: &str, name: &str, exe: &str) -> [(String, String); 3] {
    [
        (prog_key.to_string(), name.to_string()),
        (icon_key(prog_key), icon_text(exe)),
        (command_key(prog_key), command_text(exe)),
    ]
}

/// 去除結尾 NUL 之後的 UTF-16 內容。長度是奇數時不是字串。
fn units(value: &RegValue) -> Option<Vec<u16>> {
    if !value.data.len().is_multiple_of(2) {
        return None;
    }
    let mut units: Vec<u16> = value
        .data
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    while units.last() == Some(&0) {
        units.pop();
    }
    Some(units)
}

/// 值是不是 `REG_SZ`，而且內容和 `text` 完全相同。
fn is_text(value: &RegValue, text: &str) -> bool {
    value.kind == REG_SZ.0 && units(value).is_some_and(|u| u.into_iter().eq(text.encode_utf16()))
}

/// 預設值是否存在而且和 `text` 相同。
fn default_is(root: RegRoot, key: &str, text: &str) -> io::Result<bool> {
    Ok(registry::read_value(root, key, "")?.is_some_and(|v| is_text(&v, text)))
}

/// 寫一個值。機碼不存在時一起建立。
fn write_value(
    root: RegRoot,
    key: &str,
    name: &str,
    kind: REG_VALUE_TYPE,
    data: &[u8],
) -> io::Result<()> {
    registry::create_key(root, key)?;
    let Some(k) = registry::open(root, key, KEY_SET_VALUE)? else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("機碼不存在：{key}"),
        ));
    };
    let name = HSTRING::from(name);
    // SAFETY: k 是開著的機碼；資料是呼叫者的切片。
    let err = unsafe { RegSetValueExW(k.raw(), &name, None, kind, Some(data)) };
    if err != ERROR_SUCCESS {
        return Err(win_err(err));
    }
    CHANGED.set(true);
    Ok(())
}

/// 寫 `REG_SZ`，結尾是一個 NUL。
fn write_text(root: RegRoot, key: &str, name: &str, text: &str) -> io::Result<()> {
    let data: Vec<u8> = text
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    write_value(root, key, name, REG_SZ, &data)
}

/// 機碼裡所有值的名稱。機碼不存在時是空的。
fn value_names(root: RegRoot, key: &str) -> io::Result<Vec<String>> {
    let Some(k) = registry::open(root, key, KEY_QUERY_VALUE)? else {
        return Ok(Vec::new());
    };
    // 值的名稱最多 16383 個字元，再加上結尾的 NUL。
    let mut buf = vec![0u16; 16_384];
    let mut names = Vec::new();
    for index in 0.. {
        let mut len = buf.len() as u32;
        // SAFETY: k 是開著的機碼；buf 有 len 個 u16，函式只寫這麼多並回報名稱長度。
        let err = unsafe {
            RegEnumValueW(
                k.raw(),
                index,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if err == ERROR_NO_MORE_ITEMS {
            break;
        }
        if err != ERROR_SUCCESS {
            return Err(win_err(err));
        }
        names.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    Ok(names)
}

/// `name` 是不是其他 App 的 ProgID：不是自己的名稱，而且它的機碼存在於任何一個位置。
/// 含有 `\` 或 NUL 的名稱不是正確的 ProgID，也不可以用來組成機碼路徑。
fn is_other_prog_id(env: &Env, own: &str, name: &str) -> io::Result<bool> {
    let own: Vec<u16> = own.encode_utf16().collect();
    let other: Vec<u16> = name.encode_utf16().collect();
    if name.trim().is_empty() || name.contains(['\\', '\0']) || eq_ci(&own, &other) {
        return Ok(false);
    }
    for (root, classes) in &env.classes_lookup {
        if registry::key_exists(*root, &format!(r"{classes}\{name}"))? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 機碼裡名稱是 `ProgId` 的字串值。不存在、不是字串或是空白時是 `None`。
fn chosen_prog_id(key: &str) -> io::Result<Option<String>> {
    let Some(value) = registry::read_value(RegRoot::Hkcu, key, "ProgId")? else {
        return Ok(None);
    };
    if value.kind != REG_SZ.0 && value.kind != REG_EXPAND_SZ.0 {
        return Ok(None);
    }
    Ok(units(&value)
        .map(|u| String::from_utf16_lossy(&u))
        .filter(|s| !s.trim().is_empty()))
}

/// 判斷副檔名是否已經有其他 App。只讀取，不修改。
///
/// 使用者選擇的是這個 App 的 ProgID 時一律傳回 [`Handler::None`]，重新安裝才會登錄同一個
/// ProgID，使用者的選擇才會繼續有效。
pub fn handler(env: &Env, roots: &AllowedRoots, ext: &str) -> io::Result<Handler> {
    check_ext(ext)?;
    let own = roots.prog_id(ext);
    let file_ext = format!(r"{}\.{ext}", env.user_choice_key);
    let latest = format!(r"{file_ext}\UserChoiceLatest");
    let previous = format!(r"{file_ext}\UserChoice");
    // Windows 11 的新版使用 `UserChoiceLatest`，它的 ProgID 在子機碼 `ProgId` 裡。
    let chosen = match chosen_prog_id(&format!(r"{latest}\ProgId"))? {
        Some(id) => Some(id),
        None => chosen_prog_id(&previous)?,
    };
    if let Some(id) = chosen
        && eq_ci(
            &id.encode_utf16().collect::<Vec<_>>(),
            &own.encode_utf16().collect::<Vec<_>>(),
        )
    {
        return Ok(Handler::None);
    }
    if registry::key_exists(RegRoot::Hkcu, &latest)?
        || registry::key_exists(RegRoot::Hkcu, &previous)?
    {
        return Ok(Handler::Other);
    }
    for (root, classes) in &env.classes_lookup {
        if let Some(value) = registry::read_value(*root, &ext_key(classes, ext), "")?
            && (value.kind == REG_SZ.0 || value.kind == REG_EXPAND_SZ.0)
            && let Some(text) = units(&value)
            && is_other_prog_id(env, &own, &String::from_utf16_lossy(&text))?
        {
            return Ok(Handler::Other);
        }
        for name in value_names(*root, &list_key(classes, ext))? {
            if is_other_prog_id(env, &own, &name)? {
                return Ok(Handler::Other);
            }
        }
    }
    Ok(Handler::None)
}

/// 讀取目前的狀態失敗，或傳入的內容不正確時，回傳 `Ok(Changed::Failed)`。
macro_rules! attempt {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => return Ok(Changed::Failed(e)),
        }
    };
}

fn finished(result: io::Result<()>) -> Changed {
    match result {
        Ok(()) => Changed::Done,
        Err(e) => Changed::Failed(e),
    }
}

/// ProgID 的三個預設值和 `OpenWithProgids` 的值是否都和 Dew 寫入的相同。只讀取。
pub fn is_registered(roots: &AllowedRoots, ext: &str, name: &str, exe: &Path) -> io::Result<bool> {
    check_ext(ext)?;
    let text = exe_text(exe)?;
    let (root, classes) = roots.classes_location();
    let prog_id = roots.prog_id(ext);
    if registry::read_value(root, &list_key(classes, ext), &prog_id)?.is_none() {
        return Ok(false);
    }
    for (key, content) in prog_defaults(&format!(r"{classes}\{prog_id}"), name, text) {
        if !default_is(root, &key, &content)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// 先記日誌，再登錄 ProgID，並加入副檔名的 `OpenWithProgids`。
pub fn add_type(
    rec: &mut Recorder,
    roots: &AllowedRoots,
    ext: &str,
    name: &str,
    exe: &Path,
) -> Result<Changed, RecordError> {
    attempt!(check_ext(ext));
    let text = attempt!(exe_text(exe));
    if !type_name_ok(name) {
        return Ok(Changed::Failed(invalid("類型名稱不正確")));
    }
    let (root, classes) = roots.classes_location();
    let prog_id = roots.prog_id(ext);
    let list = list_key(classes, ext);
    let defaults = prog_defaults(&format!(r"{classes}\{prog_id}"), name, text);

    if attempt!(is_registered(roots, ext, name, exe)) {
        return Ok(Changed::NotThere);
    }
    let created_ext = !attempt!(registry::key_exists(root, &ext_key(classes, ext)));
    let created_list = !attempt!(registry::key_exists(root, &list));

    rec.record(&[Op::AddFileType {
        ext: ext.to_string(),
        name: name.to_string(),
        exe: exe.to_path_buf(),
        created_ext,
        created_list,
    }])?;

    Ok(finished((|| {
        for (key, content) in &defaults {
            write_text(root, key, "", content)?;
        }
        // 最後才加入清單，Windows 就不會看到還沒有命令的項目。
        write_value(root, &list, &prog_id, REG_NONE, &[])
    })()))
}

/// 先記日誌，再移除由舊版登錄的檔案類型。`name` 和 `exe` 是舊版寫入的內容。
pub fn remove_type(
    rec: &mut Recorder,
    roots: &AllowedRoots,
    ext: &str,
    name: &str,
    exe: &Path,
) -> Result<Changed, RecordError> {
    attempt!(check_ext(ext));
    let text = attempt!(exe_text(exe));
    let (root, classes) = roots.classes_location();
    let prog_id = roots.prog_id(ext);
    let prog_key = format!(r"{classes}\{prog_id}");

    let listed = attempt!(registry::read_value(
        root,
        &list_key(classes, ext),
        &prog_id
    ))
    .is_some();
    if !listed && !attempt!(registry::key_exists(root, &prog_key)) {
        return Ok(Changed::NotThere);
    }

    rec.record(&[Op::RemoveFileType {
        ext: ext.to_string(),
        name: name.to_string(),
        exe: exe.to_path_buf(),
        listed,
    }])?;

    let mut tally = Tally::default();
    tally.value(delete_value(root, &list_key(classes, ext), &prog_id));
    delete_prog_id(&mut tally, root, &prog_key, name, text);
    Ok(match tally.error {
        Some(e) => Changed::Failed(e),
        None => Changed::Done,
    })
}

/// App 的機碼的開啟命令是不存在、屬於 `exe`，還是屬於別的程式。
fn command_state(root: RegRoot, app: &str, exe: &str) -> io::Result<Command> {
    Ok(match registry::read_value(root, &command_key(app), "")? {
        None => Command::Absent,
        Some(v) if is_text(&v, &command_text(exe)) => Command::Ours,
        Some(_) => Command::Other,
    })
}

/// 先記日誌，再在 App 的機碼寫入開啟的命令。
///
/// 寫入之前也查看 `classes_lookup` 的其他位置。其他位置的同名機碼有不同的命令時不寫入，
/// 否則目前使用者的命令會蓋過所有使用者的其他 App。
pub fn add_command(
    rec: &mut Recorder,
    env: &Env,
    roots: &AllowedRoots,
    exe: &Path,
) -> Result<Changed, RecordError> {
    let text = attempt!(exe_text(exe));
    let (root, classes) = roots.classes_location();
    let app = attempt!(app_key(classes, exe));
    match attempt!(command_state(root, &app, text)) {
        Command::Absent => {}
        Command::Ours => return Ok(Changed::NotThere),
        Command::Other => return Ok(Changed::Conflict),
    }
    for (other_root, other_classes) in &env.classes_lookup {
        if *other_root == root && other_classes == classes {
            continue;
        }
        let other = attempt!(app_key(other_classes, exe));
        if attempt!(command_state(*other_root, &other, text)) == Command::Other {
            return Ok(Changed::Conflict);
        }
    }

    rec.record(&[Op::AddAppCommand {
        exe: exe.to_path_buf(),
    }])?;

    Ok(finished(write_text(
        root,
        &command_key(&app),
        "",
        &command_text(text),
    )))
}

/// 先記日誌，再移除 App 的機碼的開啟命令。命令不屬於 `exe` 時不修改。
pub fn remove_command(
    rec: &mut Recorder,
    roots: &AllowedRoots,
    exe: &Path,
) -> Result<Changed, RecordError> {
    let text = attempt!(exe_text(exe));
    let (root, classes) = roots.classes_location();
    let app = attempt!(app_key(classes, exe));
    if attempt!(command_state(root, &app, text)) != Command::Ours {
        return Ok(Changed::NotThere);
    }

    rec.record(&[Op::RemoveAppCommand {
        exe: exe.to_path_buf(),
    }])?;

    let mut tally = Tally::default();
    delete_command(&mut tally, root, &app);
    Ok(match tally.error {
        Some(e) => Changed::Failed(e),
        None => Changed::Done,
    })
}

/// `SupportedTypes` 裡 `.ext` 這個值的狀態：`None` 是不存在，`Some(true)` 是內容和 Dew
/// 寫入的相同（空字串）。
fn supported_value(root: RegRoot, app: &str, ext: &str) -> io::Result<Option<bool>> {
    Ok(
        registry::read_value(root, &format!(r"{app}\SupportedTypes"), &format!(".{ext}"))?
            .map(|v| is_text(&v, "")),
    )
}

/// 先記日誌，再在 App 的機碼的 `SupportedTypes` 加入副檔名。
pub fn add_supported(
    rec: &mut Recorder,
    roots: &AllowedRoots,
    ext: &str,
    exe: &Path,
) -> Result<Changed, RecordError> {
    attempt!(check_ext(ext));
    let text = attempt!(exe_text(exe));
    let (root, classes) = roots.classes_location();
    let app = attempt!(app_key(classes, exe));
    if attempt!(command_state(root, &app, text)) != Command::Ours {
        return Ok(Changed::Conflict);
    }
    if attempt!(supported_value(root, &app, ext)).is_some() {
        return Ok(Changed::NotThere);
    }

    rec.record(&[Op::AddSupportedType {
        ext: ext.to_string(),
        exe: exe.to_path_buf(),
    }])?;

    Ok(finished(write_text(
        root,
        &format!(r"{app}\SupportedTypes"),
        &format!(".{ext}"),
        "",
    )))
}

/// 先記日誌，再移除 `SupportedTypes` 的副檔名。命令屬於別的程式，或值的內容改變時不修改。
pub fn remove_supported(
    rec: &mut Recorder,
    roots: &AllowedRoots,
    ext: &str,
    exe: &Path,
) -> Result<Changed, RecordError> {
    attempt!(check_ext(ext));
    let text = attempt!(exe_text(exe));
    let (root, classes) = roots.classes_location();
    let app = attempt!(app_key(classes, exe));
    if attempt!(supported_value(root, &app, ext)) != Some(true)
        || attempt!(command_state(root, &app, text)) == Command::Other
    {
        return Ok(Changed::NotThere);
    }

    rec.record(&[Op::RemoveSupportedType {
        ext: ext.to_string(),
        exe: exe.to_path_buf(),
    }])?;

    let mut tally = Tally::default();
    delete_supported(&mut tally, root, &app, ext);
    Ok(match tally.error {
        Some(e) => Changed::Failed(e),
        None => Changed::Done,
    })
}

/// 累計多個步驟的結果。其中一步失敗時仍然繼續，最後回傳第一個錯誤。
#[derive(Default)]
struct Tally {
    done: bool,
    kept: Option<Why>,
    error: Option<io::Error>,
}

impl Tally {
    fn fail(&mut self, e: io::Error) {
        self.error.get_or_insert(e);
    }

    /// 刪除或寫入一個值的結果，`true` 表示有修改。
    fn value(&mut self, result: io::Result<bool>) {
        match result {
            Ok(changed) => self.done |= changed,
            Err(e) => self.fail(e),
        }
    }

    /// 預設值和 `text` 相同時刪除，不同時保留。
    fn default_value(&mut self, root: RegRoot, key: &str, text: &str) {
        match registry::read_value(root, key, "") {
            Ok(None) => {}
            Ok(Some(v)) if is_text(&v, text) => self.value(delete_value(root, key, "")),
            Ok(Some(_)) => self.kept = Some(Why::Modified),
            Err(e) => self.fail(e),
        }
    }

    /// 只屬於這個 App 的機碼：空白時刪除，不空白時算作保留。
    fn own_key(&mut self, root: RegRoot, key: &str) {
        match registry::delete_key_if_empty(root, key) {
            Ok(Outcome::Done) => self.done = true,
            Ok(Outcome::Kept(why)) => {
                self.kept.get_or_insert(why);
            }
            Ok(_) => {}
            Err(e) => self.fail(e),
        }
    }

    /// 和其他程式共用的機碼：空白時刪除。裡面還有其他內容是正常情況，不算作保留。
    fn shared_key(&mut self, root: RegRoot, key: &str) {
        match registry::delete_key_if_empty(root, key) {
            Ok(Outcome::Done) => self.done = true,
            Ok(_) => {}
            Err(e) => self.fail(e),
        }
    }

    fn outcome(self) -> Outcome {
        if let Some(e) = self.error {
            Outcome::Failed(e)
        } else if let Some(why) = self.kept {
            Outcome::Kept(why)
        } else if self.done {
            Outcome::Done
        } else {
            Outcome::Skipped(Why::NotFound)
        }
    }
}

/// 刪除 ProgID：只處理 Dew 寫入的三個預設值和五個機碼，由內到外。
fn delete_prog_id(tally: &mut Tally, root: RegRoot, prog_key: &str, name: &str, exe: &str) {
    tally.default_value(root, &command_key(prog_key), &command_text(exe));
    tally.own_key(root, &command_key(prog_key));
    tally.own_key(root, &format!(r"{prog_key}\shell\open"));
    tally.own_key(root, &format!(r"{prog_key}\shell"));
    tally.default_value(root, &icon_key(prog_key), &icon_text(exe));
    tally.own_key(root, &icon_key(prog_key));
    tally.default_value(root, prog_key, name);
    tally.own_key(root, prog_key);
}

/// 刪除 App 的機碼的開啟命令，再由內到外刪除空的機碼。呼叫的人要先確認命令屬於自己。
fn delete_command(tally: &mut Tally, root: RegRoot, app: &str) {
    tally.value(delete_value(root, &command_key(app), ""));
    delete_empty_command_keys(tally, root, app);
}

/// 由內到外刪除 App 的機碼底下空的命令機碼和 App 的機碼。
fn delete_empty_command_keys(tally: &mut Tally, root: RegRoot, app: &str) {
    tally.shared_key(root, &command_key(app));
    tally.shared_key(root, &format!(r"{app}\shell\open"));
    tally.shared_key(root, &format!(r"{app}\shell"));
    tally.shared_key(root, app);
}

/// 刪除 `SupportedTypes` 的值，再刪除空的機碼。呼叫的人要先確認值可以刪除。
fn delete_supported(tally: &mut Tally, root: RegRoot, app: &str, ext: &str) {
    let key = format!(r"{app}\SupportedTypes");
    tally.value(delete_value(root, &key, &format!(".{ext}")));
    delete_empty_supported_keys(tally, root, app);
}

/// 刪除空的 `SupportedTypes` 和 App 的機碼。
fn delete_empty_supported_keys(tally: &mut Tally, root: RegRoot, app: &str) {
    tally.shared_key(root, &format!(r"{app}\SupportedTypes"));
    tally.shared_key(root, app);
}

/// 還原用：把錯誤變成 [`Outcome::Failed`]。
fn outcome_of(result: io::Result<Outcome>) -> Outcome {
    result.unwrap_or_else(Outcome::Failed)
}

/// 還原 `add_file_type`。不論 ProgID 是否存在，都依照 `created_list` 和 `created_ext`
/// 檢查並刪除空的機碼。
pub(crate) fn undo_add_type(
    roots: &AllowedRoots,
    ext: &str,
    name: &str,
    exe: &Path,
    created_ext: bool,
    created_list: bool,
) -> Outcome {
    outcome_of((|| {
        check_ext(ext)?;
        let text = exe_text(exe)?;
        let (root, classes) = roots.classes_location();
        let prog_id = roots.prog_id(ext);
        let list = list_key(classes, ext);
        let mut tally = Tally::default();
        tally.value(delete_value(root, &list, &prog_id));
        delete_prog_id(
            &mut tally,
            root,
            &format!(r"{classes}\{prog_id}"),
            name,
            text,
        );
        if created_list {
            tally.shared_key(root, &list);
        }
        if created_ext {
            tally.shared_key(root, &ext_key(classes, ext));
        }
        Ok(tally.outcome())
    })())
}

/// 還原 `remove_file_type`（只在回滾時使用）：寫回不存在的預設值，已經存在的不論內容都不修改。
pub(crate) fn undo_remove_type(
    roots: &AllowedRoots,
    ext: &str,
    name: &str,
    exe: &Path,
    listed: bool,
) -> Outcome {
    outcome_of((|| {
        check_ext(ext)?;
        let text = exe_text(exe)?;
        let (root, classes) = roots.classes_location();
        let prog_id = roots.prog_id(ext);
        let mut tally = Tally::default();
        for (key, content) in prog_defaults(&format!(r"{classes}\{prog_id}"), name, text) {
            tally.value((|| {
                if registry::read_value(root, &key, "")?.is_some() {
                    return Ok(false);
                }
                write_text(root, &key, "", &content)?;
                Ok(true)
            })());
        }
        if listed {
            let list = list_key(classes, ext);
            tally.value((|| {
                if registry::read_value(root, &list, &prog_id)?.is_some() {
                    return Ok(false);
                }
                write_value(root, &list, &prog_id, REG_NONE, &[])?;
                Ok(true)
            })());
        }
        Ok(tally.outcome())
    })())
}

/// 還原 `add_app_command`：和 [`remove_command`] 相同，但是不寫日誌。命令不存在時仍然刪除
/// 空的機碼，因為安裝可能在建立機碼和寫入值之間中斷。
pub(crate) fn undo_add_command(roots: &AllowedRoots, exe: &Path) -> Outcome {
    outcome_of((|| {
        let text = exe_text(exe)?;
        let (root, classes) = roots.classes_location();
        let app = app_key(classes, exe)?;
        Ok(match command_state(root, &app, text)? {
            Command::Absent => {
                let mut tally = Tally::default();
                delete_empty_command_keys(&mut tally, root, &app);
                tally.outcome()
            }
            Command::Other => Outcome::Kept(Why::Modified),
            Command::Ours => {
                let mut tally = Tally::default();
                delete_command(&mut tally, root, &app);
                tally.outcome()
            }
        })
    })())
}

/// 還原 `remove_app_command`（只在回滾時使用）：命令不存在時寫回。
pub(crate) fn undo_remove_command(roots: &AllowedRoots, exe: &Path) -> Outcome {
    outcome_of((|| {
        let text = exe_text(exe)?;
        let (root, classes) = roots.classes_location();
        let app = app_key(classes, exe)?;
        if command_state(root, &app, text)? != Command::Absent {
            return Ok(Outcome::Skipped(Why::NotFound));
        }
        write_text(root, &command_key(&app), "", &command_text(text))?;
        Ok(Outcome::Done)
    })())
}

/// 還原 `add_supported_type`：和 [`remove_supported`] 相同，但是不寫日誌。值不存在時仍然刪除
/// 空的機碼，因為安裝可能在建立機碼和寫入值之間中斷。命令屬於其他程式時完全不修改。
pub(crate) fn undo_add_supported(roots: &AllowedRoots, ext: &str, exe: &Path) -> Outcome {
    outcome_of((|| {
        check_ext(ext)?;
        let text = exe_text(exe)?;
        let (root, classes) = roots.classes_location();
        let app = app_key(classes, exe)?;
        let value = supported_value(root, &app, ext)?;
        if command_state(root, &app, text)? == Command::Other {
            return Ok(match value {
                Some(_) => Outcome::Kept(Why::Modified),
                None => Outcome::Skipped(Why::NotFound),
            });
        }
        let mut tally = Tally::default();
        match value {
            Some(true) => delete_supported(&mut tally, root, &app, ext),
            Some(false) => return Ok(Outcome::Kept(Why::Modified)),
            None => delete_empty_supported_keys(&mut tally, root, &app),
        }
        Ok(tally.outcome())
    })())
}

/// 還原 `remove_supported_type`（只在回滾時使用）：命令屬於這個 `exe` 而且值不存在時重新加入。
pub(crate) fn undo_remove_supported(roots: &AllowedRoots, ext: &str, exe: &Path) -> Outcome {
    outcome_of((|| {
        check_ext(ext)?;
        let text = exe_text(exe)?;
        let (root, classes) = roots.classes_location();
        let app = app_key(classes, exe)?;
        if command_state(root, &app, text)? != Command::Ours
            || supported_value(root, &app, ext)?.is_some()
        {
            return Ok(Outcome::Skipped(Why::NotFound));
        }
        write_text(
            root,
            &format!(r"{app}\SupportedTypes"),
            &format!(".{ext}"),
            "",
        )?;
        Ok(Outcome::Done)
    })())
}
