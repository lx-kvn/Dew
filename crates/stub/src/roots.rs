//! 允許的根（ADR-0002、ADR-0006）：還原時每一個目標都要先問這裡能不能動。
//!
//! 日誌是使用者改得到的檔案。不檢查的話，改一行日誌就能讓解除安裝刪掉系統檔，
//! 所以這裡是「改日誌就能刪系統檔」的最後一道門：寧可多擋，不要少擋。
//!
//! 路徑的做法：先用字串規則把奇怪的寫法全部擋掉（UNC、`\\?\`、`..`、替代資料流……），
//! 再用 `GetFullPathNameW` 確認系統看到的路徑跟字面上一模一樣，最後把 8.3 短檔名轉成長檔名，
//! 一個元件一個元件不分大小寫比對。不用 `std::fs::canonicalize`：它會跟著 junction 走。
//!
//! 已知的限制：檢查和真正動手之間如果有人把資料夾換成 junction，這裡擋不到（檢查時間和使用時間的落差）。
//! 這要靠 005 動手時用不跟隨重新導向點的方式開檔來補，見任務單 004 的紀錄。

use std::fmt;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, GetLastError};
use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FindClose, FindFirstFileW, GetFileAttributesW, GetFullPathNameW,
    GetLongPathNameW, INVALID_FILE_ATTRIBUTES, WIN32_FIND_DATAW,
};
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_CommonStartMenu, FOLDERID_Desktop, FOLDERID_Documents,
    FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_ProgramData,
    FOLDERID_ProgramFiles, FOLDERID_ProgramFilesCommon, FOLDERID_ProgramFilesX86, FOLDERID_Public,
    FOLDERID_RoamingAppData, FOLDERID_StartMenu, FOLDERID_Startup, FOLDERID_System,
    FOLDERID_UserProfiles, FOLDERID_UserProgramFiles, FOLDERID_Windows,
};
use windows::core::{GUID, PCWSTR};

use crate::env::{Env, Scope, known_folder};
use crate::journal::{self, Op, RegRoot, desktop_name_ok};
use crate::pending;
use crate::product::{BACKUP_PREFIX, PRODUCT_NAME};

/// 被擋下來的原因：哪一條規則、擋的是什麼。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reject {
    pub rule: Rule,
    /// 被擋的路徑或機碼（給人看的）。
    pub target: String,
}

/// 擋下來的規則。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    /// 不是 `X:\` 開頭的絕對路徑（UNC、`\\?\`、`\\.\`、`\??\`、相對路徑都算）。
    NotDrivePath,
    /// 磁碟機代號以外出現 `:`（替代資料流）。
    Colon,
    /// 含有檔名不能用的字元（控制字元、`* ? " < > |`）。
    BadChar,
    /// 有 `.`、`..` 元件，或元件結尾是 `.` 或空白（系統會偷偷改掉，等於另一個路徑）。
    DotComponent,
    /// 系統正規化後的路徑跟字面上不一樣。
    NotNormalized,
    /// 不在任何允許的根底下（含元件邊界：`C:\App` 不放行 `C:\AppData`）。
    OutsideRoots,
    /// 目標就是允許的根本身。
    IsRoot,
    /// 從根往下某一層是重新導向點（junction、symlink）。
    ReparsePoint,
    /// 捷徑只能是捷徑資料夾底下直接一層的 `.lnk`。
    NotShortcut,
    /// 實際打開的位置跟寫的不一樣（檢查之後中間某層被換掉了）。
    PathChanged,
    /// 查詢檔案屬性失敗（不是「不存在」），看不清楚就不放行。
    Io(String),
    /// 允許的根本身不合規則：是系統資料夾、在 Windows 資料夾底下、或是它們的上層。
    ForbiddenRoot(&'static str),
    /// 安裝目錄離磁碟機根目錄太近（至少要兩層）。
    TooShallow,
    /// App ID 不能當機碼名稱。
    BadAppId,
    /// 登錄表的根不是 HKCU。
    BadRegRoot,
    /// 取代、移除檔案的備份不在這一段自己的備份位置（ADR-0013 第 3 點）。
    NotBackup,
    /// 機碼寫法不對（空元件、開頭或結尾是 `\`）。
    BadKey,
    /// 機碼不在本程式自己的解除安裝機碼底下。
    KeyOutsideRoots,
    /// 副檔名不可以登錄成檔案類型（ADR-0022）。
    BadExt,
}

impl fmt::Display for Reject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let why = match &self.rule {
            Rule::NotDrivePath => "不是磁碟機代號開頭的絕對路徑".to_string(),
            Rule::Colon => "含有替代資料流的「:」".to_string(),
            Rule::BadChar => "含有檔名不能用的字元".to_string(),
            Rule::DotComponent => "含有「.」「..」或結尾是點、空白的名稱".to_string(),
            Rule::NotNormalized => "系統解讀出來的路徑跟寫的不一樣".to_string(),
            Rule::OutsideRoots => "不在允許的位置底下".to_string(),
            Rule::IsRoot => "就是允許的位置本身".to_string(),
            Rule::ReparsePoint => "路徑中間有重新導向點（junction 或 symlink）".to_string(),
            Rule::NotShortcut => "不是捷徑資料夾裡的 .lnk".to_string(),
            Rule::PathChanged => "實際打開的位置跟紀錄的不一樣".to_string(),
            Rule::Io(e) => format!("查詢檔案屬性失敗：{e}"),
            Rule::ForbiddenRoot(what) => format!("不能用這個位置：{what}"),
            Rule::TooShallow => "離磁碟機根目錄太近，至少要兩層".to_string(),
            Rule::BadAppId => "App ID 不能當機碼名稱".to_string(),
            Rule::BadRegRoot => "登錄表的根與安裝範圍不符".to_string(),
            Rule::NotBackup => "不在這次安裝自己的備份位置".to_string(),
            Rule::BadKey => "機碼寫法不對".to_string(),
            Rule::KeyOutsideRoots => "不在本程式自己的解除安裝機碼底下".to_string(),
            Rule::BadExt => "副檔名不可以登錄成檔案類型".to_string(),
        };
        write!(f, "拒絕「{}」：{why}", self.target)
    }
}

impl std::error::Error for Reject {}

/// 正規化過的路徑：第一個元件是磁碟機（例如 `C:`），後面每個元件一個。
type Comps = Vec<Vec<u16>>;

/// 檔案關聯的機碼路徑。包成自己的型別，才能以一個指標的大小放進 [`AllowedRoots`]。
#[derive(Clone, Debug)]
struct ClassesKey(String);

/// 一次 run 允許碰的地方。
#[derive(Clone, Debug)]
pub struct AllowedRoots {
    /// 安裝目錄。
    install_dir: Comps,
    /// 開始功能表的程式集資料夾（捷徑只能直接放在這層）。
    shortcut_dir: Comps,
    /// `uninstall_key_parent\<App ID>`，一個元件一個。
    reg_key: Vec<String>,
    /// 環境的登錄表根；日誌裡的根要與它相同。
    reg_root: RegRoot,
    /// 存放 PATH 的機碼（`Env::path_key`）。
    path_key: String,
    /// 本程式自己的資料夾（`data_dir`）。重新導向點從這層開始查。
    data_dir: Comps,
    /// 解除安裝資料夾 `<data_dir>\<App ID>`（ADR-0009、ADR-0016）：只允許它直接底下的檔案。
    uninstall_dir: Comps,
    /// 桌面（ADR-0020）。沒有可以使用的桌面時是 `None`。只有桌面捷徑的兩種項目使用它。
    /// 用 `Box` 是為了讓這個結構維持小的大小，含有它的列舉才不會讓 clippy 回報各變體大小差距過大。
    desktop_dir: Option<Box<Comps>>,
    /// 寫入檔案關聯的機碼（`Env::classes_key`，ADR-0022）。
    /// 用 `Box` 的原因和 `desktop_dir` 相同。
    classes_key: Box<ClassesKey>,
}

/// 這一段（`run`）的備份暫存資料夾名：`.dew-<run>`（ADR-0013 第 3 點）。
pub fn backup_dir_name(run: &str) -> String {
    format!("{BACKUP_PREFIX}{run}")
}

/// 解除安裝資料夾裡第 `n` 個備份的檔名：`.dew-<run>-<n>`（ADR-0019 第 6 節）。
pub fn side_backup_name(run: &str, n: u64) -> String {
    format!("{}-{n}", backup_dir_name(run))
}

/// 備份檔名裡的編號最多幾個數字（`u64` 最大值的位數）。
const MAX_BACKUP_DIGITS: usize = 20;

/// 解除安裝資料夾：`<data_dir>\<App ID>`（ADR-0009、ADR-0016），放 uninstall.exe、日誌和未完成標記。
/// 這裡不檢查 App ID；要動裡面的東西前一律先過 `AllowedRoots`。
pub fn uninstall_dir(env: &Env, app_id: &str) -> PathBuf {
    env.data_dir.join(app_id)
}

const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const COLON: u16 = b':' as u16;
const DOT: u16 = b'.' as u16;
const SPACE: u16 = b' ' as u16;

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().collect()
}

fn display(comps: &[Vec<u16>]) -> String {
    PathBuf::from(std::ffi::OsString::from_wide(&join(comps)))
        .display()
        .to_string()
}

/// 把元件接回 `C:\a\b`（只有磁碟機時是 `C:\`）。
fn join(comps: &[Vec<u16>]) -> Vec<u16> {
    let mut out = Vec::new();
    for (i, c) in comps.iter().enumerate() {
        if i > 0 {
            out.push(BACKSLASH);
        }
        out.extend_from_slice(c);
    }
    if comps.len() == 1 {
        out.push(BACKSLASH);
    }
    out
}

/// 給 Windows API 用的路徑：已經正規化過，所以加上 `\\?\` 讓長路徑也能用。
fn api_path(comps: &[Vec<u16>]) -> Vec<u16> {
    let mut out: Vec<u16> = r"\\?\".encode_utf16().collect();
    out.extend(join(comps));
    out.push(0);
    out
}

/// 呼叫「給緩衝區、回傳需要長度」這種 API，回傳結果字串；失敗回傳 None。
fn call_with_buf(f: impl Fn(Option<&mut [u16]>) -> u32) -> Option<Vec<u16>> {
    let mut buf = vec![0u16; 300];
    loop {
        let n = f(Some(&mut buf)) as usize;
        if n == 0 {
            return None;
        }
        if n < buf.len() {
            buf.truncate(n);
            return Some(buf);
        }
        if n > 32_768 + 8 {
            return None;
        }
        buf = vec![0u16; n + 1];
    }
}

pub(crate) fn eq_ci(a: &[u16], b: &[u16]) -> bool {
    // SAFETY: 兩個都是有效的切片，函式只讀。
    unsafe { CompareStringOrdinal(a, b, true) == CSTR_EQUAL }
}

/// `prefix` 是 `p` 的開頭（含相等），元件邊界、不分大小寫。
fn starts_with(p: &[Vec<u16>], prefix: &[Vec<u16>]) -> bool {
    p.len() >= prefix.len() && prefix.iter().zip(p).all(|(a, b)| eq_ci(a, b))
}

fn same(a: &[Vec<u16>], b: &[Vec<u16>]) -> bool {
    a.len() == b.len() && starts_with(a, b)
}

/// 規則 1～3 和 7：字面檢查、系統正規化必須不變、轉成長檔名。
fn normalize(p: &Path) -> Result<Comps, Rule> {
    let w = wide(p);

    // 1. X:\ 開頭。UNC（\\server）、\\?\、\\.\、\??\、C:foo、相對路徑都不是這個樣子。
    if w.len() < 3
        || !(w[0] < 128 && (w[0] as u8).is_ascii_alphabetic())
        || w[1] != COLON
        || !(w[2] == BACKSLASH || w[2] == SLASH)
    {
        return Err(Rule::NotDrivePath);
    }
    // 2. 磁碟機代號以外不能有 :（替代資料流）。
    if w[2..].contains(&COLON) {
        return Err(Rule::Colon);
    }
    if w.iter().any(|&c| {
        c < 32
            || [b'*', b'?', b'"', b'<', b'>', b'|']
                .iter()
                .any(|&b| c == b as u16)
    }) {
        return Err(Rule::BadChar);
    }

    let drive = vec![(w[0] as u8).to_ascii_uppercase() as u16, COLON];
    let mut comps: Comps = vec![drive];
    for piece in w[3..].split(|&c| c == BACKSLASH || c == SLASH) {
        if piece.is_empty() {
            continue; // 多餘的 \ 系統也會吃掉，不影響意思
        }
        // 3. . 和 .. 一律擋：日誌裡根本不該出現。結尾是點或空白，系統會偷偷砍掉，也擋。
        if piece == [DOT] || piece == [DOT, DOT] || matches!(piece.last(), Some(&DOT | &SPACE)) {
            return Err(Rule::DotComponent);
        }
        comps.push(piece.to_vec());
    }

    // 3. 系統正規化的結果要跟字面一模一樣（只差磁碟機代號大小寫）。
    let mut input = w.clone();
    input.push(0);
    // SAFETY: input 以 0 結尾；緩衝區由 call_with_buf 配置，長度一併傳入。
    let mut full =
        call_with_buf(|buf| unsafe { GetFullPathNameW(PCWSTR(input.as_ptr()), buf, None) })
            .ok_or(Rule::NotNormalized)?;
    // 結尾的 \ 系統會留著，不影響意思。
    while full.len() > 3 && full.last() == Some(&BACKSLASH) {
        full.pop();
    }
    let expect = join(&comps);
    if full.len() != expect.len()
        || !(full[0] < 128 && (full[0] as u8).to_ascii_uppercase() as u16 == expect[0])
        || full[1..] != expect[1..]
    {
        return Err(Rule::NotNormalized);
    }

    // 7. 8.3 短檔名轉成長檔名。目標可能不存在：從最深的、存在的那層開始轉，剩下的照原樣接上。
    Ok(long_path(comps))
}

fn long_path(comps: Comps) -> Comps {
    for keep in (1..=comps.len()).rev() {
        let p = api_path(&comps[..keep]);
        // SAFETY: p 以 0 結尾；緩衝區由 call_with_buf 配置。
        let Some(long) = call_with_buf(|buf| unsafe { GetLongPathNameW(PCWSTR(p.as_ptr()), buf) })
        else {
            continue;
        };
        let Some(rest) = long.strip_prefix(&r"\\?\".encode_utf16().collect::<Vec<_>>()[..]) else {
            continue;
        };
        let mut out: Comps = rest
            .split(|&c| c == BACKSLASH)
            .filter(|s| !s.is_empty())
            .map(<[u16]>::to_vec)
            .collect();
        // 轉出來的東西要合理：同一個磁碟機、一樣多層。不然就用原本的。
        if out.len() != keep || !eq_ci(&out[0], &comps[0]) {
            return comps;
        }
        out[0] = comps[0].clone();
        out.extend_from_slice(&comps[keep..]);
        return out;
    }
    comps
}

/// 規則 6：從根（含）往下到目標（含），已經存在的每一層都不能是重新導向點。
fn check_no_reparse(root_len: usize, target: &[Vec<u16>]) -> Result<(), Rule> {
    for depth in root_len..=target.len() {
        let p = api_path(&target[..depth]);
        // SAFETY: p 以 0 結尾。GetFileAttributesW 不跟隨最後一層的重新導向點。
        let attr = unsafe { GetFileAttributesW(PCWSTR(p.as_ptr())) };
        if attr == INVALID_FILE_ATTRIBUTES {
            // SAFETY: 緊接在失敗的呼叫之後讀錯誤碼。
            let err = unsafe { GetLastError() };
            if err == ERROR_FILE_NOT_FOUND || err == ERROR_PATH_NOT_FOUND {
                return Ok(()); // 這層不存在，底下更不會存在
            }
            return Err(Rule::Io(windows::core::Error::from(err).message()));
        }
        if attr & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(Rule::ReparsePoint);
        }
    }
    Ok(())
}

/// 重新導向點的種類是不是雲端檔案（ADR-0020 第 6 節）：`IO_REPARSE_TAG_CLOUD`（0x9000001A）
/// 和 `IO_REPARSE_TAG_CLOUD_1` 到 `_F`（0x9000101A 到 0x9000F01A）。只有桌面捷徑的檢查使用。
pub(crate) fn is_cloud_tag(tag: u32) -> bool {
    tag & 0xFFFF_0FFF == 0x9000_001A
}

/// 讀出 `path` 這一項的重新導向點種類。`path` 是 [`api_path`] 的結果，而且不是磁碟機根目錄。
fn reparse_tag(path: &[u16]) -> windows::core::Result<u32> {
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: path 以 0 結尾；data 是自己的輸出變數。名稱不含萬用字元，所以只會找到這一項。
    let find = unsafe { FindFirstFileW(PCWSTR(path.as_ptr()), &mut data) }?;
    // SAFETY: 剛開成功的搜尋控制代碼。
    let _ = unsafe { FindClose(find) };
    Ok(data.dwReserved0)
}

/// 桌面捷徑用的規則 6：從桌面資料夾到目標，已經存在的每一層如果是重新導向點，
/// 種類必須是雲端檔案。其他位置仍然使用 [`check_no_reparse`]。
fn check_only_cloud_reparse(root_len: usize, target: &[Vec<u16>]) -> Result<(), Rule> {
    for depth in root_len..=target.len() {
        let p = api_path(&target[..depth]);
        // SAFETY: p 以 0 結尾。GetFileAttributesW 不跟隨最後一層的重新導向點。
        let attr = unsafe { GetFileAttributesW(PCWSTR(p.as_ptr())) };
        if attr == INVALID_FILE_ATTRIBUTES {
            // SAFETY: 緊接在失敗的呼叫之後讀錯誤碼。
            let err = unsafe { GetLastError() };
            if err == ERROR_FILE_NOT_FOUND || err == ERROR_PATH_NOT_FOUND {
                return Ok(());
            }
            return Err(Rule::Io(windows::core::Error::from(err).message()));
        }
        if attr & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            let tag = reparse_tag(&p).map_err(|e| Rule::Io(e.message()))?;
            if !is_cloud_tag(tag) {
                return Err(Rule::ReparsePoint);
            }
        }
    }
    Ok(())
}

/// `SYSTEM_DIRS` 裡所有人的程式集那一項的名稱。`for_run` 靠它辨認這一項。
const COMMON_PROGRAMS: &str = "所有人的程式集";

/// 系統資料夾：不能當允許的根，安裝目錄也不能是它們的上層。
/// 開始功能表的程式集資料夾（FOLDERID_Programs）不在這裡：它就是捷徑的根。
/// 正式的整台電腦範圍以所有人的程式集作為捷徑的根，所以只有檢查捷徑資料夾時略過這一項，
/// 檢查安裝目錄時仍然拒絕。
const SYSTEM_DIRS: &[(&GUID, &str)] = &[
    (&FOLDERID_Profile, "使用者資料夾"),
    (&FOLDERID_UserProfiles, "所有使用者的資料夾"),
    (&FOLDERID_LocalAppData, "LocalAppData"),
    (&FOLDERID_RoamingAppData, "AppData"),
    (&FOLDERID_UserProgramFiles, "使用者的 Programs 資料夾"),
    (&FOLDERID_Desktop, "桌面"),
    (&FOLDERID_Documents, "文件"),
    (&FOLDERID_Downloads, "下載"),
    (&FOLDERID_StartMenu, "開始功能表"),
    (&FOLDERID_Startup, "啟動資料夾"),
    (&FOLDERID_CommonStartMenu, "所有人的開始功能表"),
    (&FOLDERID_CommonPrograms, COMMON_PROGRAMS),
    (&FOLDERID_ProgramData, "ProgramData"),
    (&FOLDERID_Public, "公用資料夾"),
    (&FOLDERID_ProgramFiles, "Program Files"),
    (&FOLDERID_ProgramFilesX86, "Program Files (x86)"),
    (&FOLDERID_ProgramFilesCommon, "Common Files"),
    (&FOLDERID_System, "System32"),
];

fn known(id: &GUID) -> Option<Comps> {
    known_folder(id).ok().and_then(|p| normalize(&p).ok())
}

fn forbid(what: &'static str, target: &[Vec<u16>]) -> Reject {
    Reject {
        rule: Rule::ForbiddenRoot(what),
        target: display(target),
    }
}

impl AllowedRoots {
    /// 目前使用者範圍（ADR-0006）：安裝目錄、開始功能表程式集資料夾、
    /// `uninstall_key_parent\<App ID>`。安裝目錄不需要已經存在。
    pub fn for_run(env: &Env, install_dir: &Path, app_id: &str) -> Result<AllowedRoots, Reject> {
        let norm = |p: &Path| {
            normalize(p).map_err(|rule| Reject {
                rule,
                target: p.display().to_string(),
            })
        };
        // App ID：要能當機碼名稱，也要能當資料夾名稱（解除安裝資料夾）。
        let bad_app_id = app_id.is_empty()
            || app_id == "."
            || app_id == ".."
            || app_id.contains(['\\', '/', '\0'])
            || app_id.trim() != app_id;
        if bad_app_id {
            return Err(Reject {
                rule: Rule::BadAppId,
                target: app_id.to_string(),
            });
        }

        let install = norm(install_dir)?;
        let shortcut = norm(&env.start_menu_dir)?;
        let data = norm(&env.data_dir)?;
        let uninstall = norm(&uninstall_dir(env, app_id))?;
        // App ID 經過正規化後必須還是剛好多一層（App ID），不然就是寫法有問題。
        if uninstall.len() != data.len() + 1 || !starts_with(&uninstall, &data) {
            return Err(Reject {
                rule: Rule::BadAppId,
                target: app_id.to_string(),
            });
        }

        // 系統資料夾（拿不到的就略過），加上這個環境自己的幾個資料夾。
        let windows = known(&FOLDERID_Windows);
        let mut system: Vec<(Comps, &'static str)> = SYSTEM_DIRS
            .iter()
            .filter_map(|(id, what)| known(id).map(|c| (c, *what)))
            .collect();
        for (p, what) in [
            (&env.programs_dir, "Programs 資料夾"),
            (&env.data_dir, "本程式自己的資料夾"),
        ] {
            if let Ok(c) = normalize(p) {
                system.push((c, what));
            }
        }

        // 安裝目錄：至少在磁碟機底下兩層，不在 Windows 底下，
        // 不能是系統資料夾或它們的上層，也不能是捷徑資料夾、在它底下或是它的上層。
        if install.len() < 3 {
            return Err(Reject {
                rule: Rule::TooShallow,
                target: display(&install),
            });
        }
        if windows.as_ref().is_some_and(|w| starts_with(&install, w)) {
            return Err(forbid("Windows 資料夾", &install));
        }
        for (dir, what) in &system {
            if starts_with(dir, &install) {
                return Err(forbid(what, &install));
            }
        }
        if starts_with(&install, &shortcut) || starts_with(&shortcut, &install) {
            return Err(forbid("開始功能表程式集", &install));
        }
        // 也不能在本程式自己的資料夾底下（含解除安裝資料夾）；它的上層上面已經擋了。
        if starts_with(&install, &data) {
            return Err(forbid("本程式自己的資料夾", &install));
        }

        // 本程式自己的資料夾：不在 Windows 底下、不是系統資料夾本身、至少兩層。
        if data.len() < 3 {
            return Err(Reject {
                rule: Rule::TooShallow,
                target: display(&data),
            });
        }
        if windows.as_ref().is_some_and(|w| starts_with(&data, w)) {
            return Err(forbid("Windows 資料夾", &data));
        }
        for (dir, what) in &system {
            if *what != "本程式自己的資料夾" && same(dir, &data) {
                return Err(forbid(what, &data));
            }
        }

        // 捷徑資料夾：不在 Windows 底下、不是系統資料夾本身、不是磁碟機根目錄附近。
        if shortcut.len() < 3 {
            return Err(Reject {
                rule: Rule::TooShallow,
                target: display(&shortcut),
            });
        }
        if windows.as_ref().is_some_and(|w| starts_with(&shortcut, w)) {
            return Err(forbid("Windows 資料夾", &shortcut));
        }
        // 正式的整台電腦範圍（不是測試環境）的捷徑資料夾就是所有人的程式集。
        let machine = env.scope == Scope::AllUsers && env.reg_root == RegRoot::Hklm;
        for (dir, what) in &system {
            if machine && *what == COMMON_PROGRAMS {
                continue;
            }
            if same(dir, &shortcut) {
                return Err(forbid(what, &shortcut));
            }
        }

        // 桌面（ADR-0020）：不符合規則時視為沒有桌面，不讓 `for_run` 失敗。
        // 不能是磁碟機根目錄、在 Windows 底下，也不能是安裝目錄、捷徑資料夾、
        // 本程式自己的資料夾或在它們底下。
        let desktop = env
            .desktop_dir
            .as_deref()
            .and_then(|p| normalize(p).ok())
            .filter(|d| {
                d.len() >= 2
                    && !windows.as_ref().is_some_and(|w| starts_with(d, w))
                    && ![&install, &shortcut, &data]
                        .iter()
                        .any(|root| starts_with(d, root))
            })
            .map(Box::new);

        // 登錄表：uninstall_key_parent\<App ID>。
        let mut reg_key = split_key(&env.uninstall_key_parent).ok_or_else(|| Reject {
            rule: Rule::BadKey,
            target: env.uninstall_key_parent.clone(),
        })?;
        reg_key.push(app_id.to_string());

        Ok(AllowedRoots {
            install_dir: install,
            shortcut_dir: shortcut,
            reg_key,
            reg_root: env.reg_root,
            path_key: env.path_key.clone(),
            data_dir: data,
            uninstall_dir: uninstall,
            desktop_dir: desktop,
            classes_key: Box::new(ClassesKey(env.classes_key.clone())),
        })
    }

    /// 寫入和還原檔案關聯時使用的登錄表位置。位置只取自 `Env`，不取自日誌。
    pub(crate) fn classes_location(&self) -> (RegRoot, &str) {
        (self.reg_root, &self.classes_key.0)
    }

    /// 這個 App 的某個副檔名使用的 ProgID：`Dew.<App ID>.<ext>`。
    pub(crate) fn prog_id(&self, ext: &str) -> String {
        // `reg_key` 的最後一個元件是 `for_run` 檢查過的 App ID。
        let app_id = self.reg_key.last().map_or("", String::as_str);
        format!("{PRODUCT_NAME}.{app_id}.{ext}")
    }

    /// 檔案關聯項目的副檔名。不合格的內容不可以用來組成機碼路徑。
    fn check_ext(&self, ext: &str) -> Result<(), Reject> {
        if !journal::file_ext_ok(ext) {
            return Err(Reject {
                rule: Rule::BadExt,
                target: ext.to_string(),
            });
        }
        Ok(())
    }

    /// 檔案關聯項目的主程式：在安裝目錄底下而且不是安裝目錄本身，路徑可以放進開啟命令。
    /// 這裡只比對文字。
    fn check_app_exe(&self, exe: &Path) -> Result<(), Reject> {
        let reject = |rule| Reject {
            rule,
            target: exe.display().to_string(),
        };
        let c = normalize(exe).map_err(reject)?;
        if !starts_with(&c, &self.install_dir) {
            return Err(reject(Rule::OutsideRoots));
        }
        if c.len() == self.install_dir.len() {
            return Err(reject(Rule::IsRoot));
        }
        if !journal::app_exe_ok(exe) {
            return Err(reject(Rule::BadChar));
        }
        Ok(())
    }

    /// 還原 PATH 時使用的登錄表位置。位置只取自 `Env`，不取自日誌。
    pub(crate) fn path_location(&self) -> (RegRoot, &str) {
        (self.reg_root, &self.path_key)
    }

    /// PATH 項目：`dir` 要等於安裝目錄或在它底下，而且文字可以安全地放進 PATH。
    /// 這裡只會修改 PATH 的文字，不會開啟資料夾，所以不查資料夾是否存在和重新導向點。
    fn check_path_entry(&self, dir: &Path) -> Result<(), Reject> {
        let reject = |rule| Reject {
            rule,
            target: dir.display().to_string(),
        };
        let c = normalize(dir).map_err(reject)?;
        if !starts_with(&c, &self.install_dir) {
            return Err(reject(Rule::OutsideRoots));
        }
        if !dir.to_str().is_some_and(payload::path_dir_is_safe) {
            return Err(reject(Rule::BadChar));
        }
        Ok(())
    }

    /// 正規化後的安裝目錄。
    pub fn install_dir(&self) -> PathBuf {
        PathBuf::from(std::ffi::OsString::from_wide(&join(&self.install_dir)))
    }

    /// 正規化後的解除安裝資料夾。
    pub fn uninstall_dir(&self) -> PathBuf {
        PathBuf::from(std::ffi::OsString::from_wide(&join(&self.uninstall_dir)))
    }

    /// 解除安裝資料夾**直接底下**的檔案（uninstall.exe、日誌）：
    /// 從本程式自己的資料夾往下每一層都不能是重新導向點。
    pub fn check_in_uninstall_dir(&self, p: &Path) -> Result<(), Reject> {
        let reject = |rule| Reject {
            rule,
            target: p.display().to_string(),
        };
        let c = normalize(p).map_err(reject)?;
        if !starts_with(&c, &self.uninstall_dir) {
            return Err(reject(Rule::OutsideRoots));
        }
        if c.len() == self.uninstall_dir.len() {
            return Err(reject(Rule::IsRoot));
        }
        if c.len() != self.uninstall_dir.len() + 1 {
            return Err(reject(Rule::OutsideRoots));
        }
        check_no_reparse(self.data_dir.len(), &c).map_err(reject)
    }

    /// 解除安裝資料夾本身能不能動（建它、空了刪它）：正規化後就是它，
    /// 而且從本程式自己的資料夾往下都不是重新導向點。
    pub fn check_is_uninstall_dir(&self, p: &Path) -> Result<(), Reject> {
        let reject = |rule| Reject {
            rule,
            target: p.display().to_string(),
        };
        let c = normalize(p).map_err(reject)?;
        if !same(&c, &self.uninstall_dir) {
            return Err(reject(Rule::OutsideRoots));
        }
        check_no_reparse(self.data_dir.len(), &c).map_err(reject)
    }

    /// 本程式自己的解除安裝機碼（相對 HKCU）。
    pub fn uninstall_key(&self) -> String {
        self.reg_key.join("\\")
    }

    /// 檔案路徑：要在某個允許的根**底下**（不能是根本身），而且一路上沒有重新導向點。
    pub fn check_path(&self, p: &Path) -> Result<(), Reject> {
        self.check_under(p, &[&self.install_dir, &self.shortcut_dir])
            .map(|_| ())
    }

    /// 跟 `check_path` 一樣，但只認安裝目錄。
    pub fn check_in_install_dir(&self, p: &Path) -> Result<(), Reject> {
        self.check_under(p, &[&self.install_dir]).map(|_| ())
    }

    /// 安裝目錄本身能不能動（只給 005 的 `remove_install_dir_if_ours` 用）：
    /// `p` 要正規化後就是安裝目錄，而且它不是重新導向點。
    pub fn check_is_install_dir(&self, p: &Path) -> Result<(), Reject> {
        let reject = |rule| Reject {
            rule,
            target: p.display().to_string(),
        };
        let c = normalize(p).map_err(reject)?;
        if !same(&c, &self.install_dir) {
            return Err(reject(Rule::OutsideRoots));
        }
        check_no_reparse(c.len(), &c).map_err(reject)
    }

    /// 檔案（`create_file`、`replace_file` 的 `path`）：看起來在解除安裝資料夾裡就照那邊的規則
    /// （比較嚴），不然照安裝目錄。
    fn looks_in_uninstall_dir(&self, p: &Path) -> bool {
        normalize(p)
            .map(|c| starts_with(&c, &self.uninstall_dir))
            .unwrap_or(false)
    }

    fn check_file(&self, p: &Path) -> Result<(), Reject> {
        if self.looks_in_uninstall_dir(p) {
            self.check_in_uninstall_dir(p)
        } else {
            self.check_in_install_dir(p)
        }
    }

    /// 備份 `backup` 是不是在 `run` 這一段自己的備份位置，`path` 是備份對應的原本路徑。
    /// 一路上沒有重新導向點，比對不分大小寫。
    ///
    /// 所有的 `path` 都可以使用 `<安裝目錄>\.dew-<run>\` **底下**的位置（不能是這個資料夾本身，
    /// ADR-0013 第 3 點）。備份靠同一個磁碟區的改名搬過去，所以安裝目錄和解除安裝資料夾
    /// 在不同的磁碟區時，解除安裝資料夾和開始功能表裡的檔案改用解除安裝資料夾裡的位置，
    /// 見 [`Self::check_side_backup`]（ADR-0019 第 6 節）。
    pub fn check_backup(&self, backup: &Path, path: &Path, run: &str) -> Result<(), Reject> {
        if self.looks_in_uninstall_dir(backup) {
            return self.check_side_backup(backup, path, run);
        }
        let c = self.check_under(backup, &[&self.install_dir])?;
        let n = self.install_dir.len();
        let dir_name: Vec<u16> = backup_dir_name(run).encode_utf16().collect();
        if c.len() < n + 2 || !eq_ci(&c[n], &dir_name) {
            return Err(Reject {
                rule: Rule::NotBackup,
                target: backup.display().to_string(),
            });
        }
        Ok(())
    }

    /// 解除安裝資料夾裡的備份位置。下列條件要全部成立。
    ///
    /// - `backup` 是解除安裝資料夾直接一層的檔案，名稱是 `side_backup_name(run, n)` 的格式，
    ///   `n` 是 1 到 [`MAX_BACKUP_DIGITS`] 個 ASCII 數字。
    /// - `path` 是解除安裝資料夾直接一層的檔案，或捷徑資料夾直接一層的 `.lnk`。
    /// - `path` 的名稱不是日誌或未完成標記，也不以 [`BACKUP_PREFIX`] 開頭。最後一項同時
    ///   排除 `path` 就是備份本身的情況。
    fn check_side_backup(&self, backup: &Path, path: &Path, run: &str) -> Result<(), Reject> {
        let reject = |rule| Reject {
            rule,
            target: backup.display().to_string(),
        };
        self.check_in_uninstall_dir(backup)?;
        let b = normalize(backup).map_err(reject)?;
        let prefix: Vec<u16> = format!("{}-", backup_dir_name(run))
            .encode_utf16()
            .collect();
        let numbered = b
            .last()
            .and_then(|name| name.split_at_checked(prefix.len()))
            .is_some_and(|(head, digits)| {
                eq_ci(head, &prefix)
                    && (1..=MAX_BACKUP_DIGITS).contains(&digits.len())
                    && digits
                        .iter()
                        .all(|&u| (u16::from(b'0')..=u16::from(b'9')).contains(&u))
            });
        if !numbered {
            return Err(reject(Rule::NotBackup));
        }

        let p = normalize(path).map_err(|rule| Reject {
            rule,
            target: path.display().to_string(),
        })?;
        let Some(name) = p.last().map(|n| String::from_utf16_lossy(n).to_lowercase()) else {
            return Err(reject(Rule::NotBackup));
        };
        let in_uninstall_dir =
            p.len() == self.uninstall_dir.len() + 1 && starts_with(&p, &self.uninstall_dir);
        let shortcut = p.len() == self.shortcut_dir.len() + 1
            && starts_with(&p, &self.shortcut_dir)
            && name.ends_with(".lnk");
        let protected = name.eq_ignore_ascii_case(journal::FILE_NAME)
            || name.eq_ignore_ascii_case(pending::FILE_NAME)
            || name.starts_with(&BACKUP_PREFIX.to_lowercase());
        if !(in_uninstall_dir || shortcut) || protected {
            return Err(reject(Rule::NotBackup));
        }
        Ok(())
    }

    fn check_under(&self, p: &Path, roots: &[&Comps]) -> Result<Comps, Reject> {
        let reject = |rule| Reject {
            rule,
            target: p.display().to_string(),
        };
        let c = normalize(p).map_err(reject)?;
        // 4. 元件邊界、不分大小寫，在某個根底下。5. 不能是根本身。
        let mut is_root = false;
        for root in roots {
            if starts_with(&c, root) {
                if c.len() == root.len() {
                    is_root = true;
                    continue;
                }
                // 6. 根（含）往下到目標都不能是重新導向點。
                check_no_reparse(root.len(), &c).map_err(reject)?;
                return Ok(c);
            }
        }
        Err(reject(if is_root {
            Rule::IsRoot
        } else {
            Rule::OutsideRoots
        }))
    }

    /// 登錄表：`root` 要與環境的根相同，`key` 要等於或在 `uninstall_key_parent\<App ID>` 底下。
    pub fn check_key(&self, root: &str, key: &str) -> Result<(), Reject> {
        let reject = |rule| Reject {
            rule,
            target: format!(r"{root}\{key}"),
        };
        if root != reg_root_name(self.reg_root) {
            return Err(reject(Rule::BadRegRoot));
        }
        let comps = split_key(key).ok_or_else(|| reject(Rule::BadKey))?;
        let under = comps.len() >= self.reg_key.len()
            && self.reg_key.iter().zip(&comps).all(|(a, b)| {
                eq_ci(
                    &a.encode_utf16().collect::<Vec<_>>(),
                    &b.encode_utf16().collect::<Vec<_>>(),
                )
            });
        if !under {
            return Err(reject(Rule::KeyOutsideRoots));
        }
        Ok(())
    }

    /// 是不是捷徑資料夾底下直接一層、副檔名為 `.lnk`（不分大小寫）的檔案。
    pub fn check_shortcut(&self, path: &Path) -> Result<(), Reject> {
        let c = self.check_under(path, &[&self.shortcut_dir])?;
        let name = c.last().map(|n| String::from_utf16_lossy(n));
        let is_lnk = name.is_some_and(|n| n.to_ascii_lowercase().ends_with(".lnk"));
        if c.len() != self.shortcut_dir.len() + 1 || !is_lnk {
            return Err(Reject {
                rule: Rule::NotShortcut,
                target: path.display().to_string(),
            });
        }
        Ok(())
    }

    /// 桌面上名稱為 `name` 的捷徑的完整路徑。沒有可以使用的桌面時是 `Ok(None)`。
    ///
    /// 回傳的路徑一定是桌面直接一層的 `.lnk`。桌面資料夾和目標只允許雲端檔案的重新導向點。
    pub(crate) fn desktop_shortcut_path(&self, name: &str) -> Result<Option<PathBuf>, Reject> {
        let reject = |rule| Reject {
            rule,
            target: name.to_string(),
        };
        if !desktop_name_ok(name) {
            return Err(reject(Rule::NotShortcut));
        }
        let Some(desktop) = &self.desktop_dir else {
            return Ok(None);
        };
        let mut joined = std::ffi::OsString::from_wide(&join(desktop));
        joined.push("\\");
        joined.push(name);
        let c = normalize(Path::new(&joined)).map_err(reject)?;
        // 正規化會把 8.3 短檔名轉成長檔名，長檔名的副檔名可能不是 `.lnk`，所以轉完要再檢查一次。
        let name_ok = c
            .last()
            .is_some_and(|n| desktop_name_ok(&String::from_utf16_lossy(n)));
        if c.len() != desktop.len() + 1 || !starts_with(&c, desktop) || !name_ok {
            return Err(reject(Rule::NotShortcut));
        }
        check_only_cloud_reparse(desktop.len(), &c).map_err(reject)?;
        Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(&join(
            &c,
        )))))
    }

    /// 桌面捷徑的兩種項目：`name` 是正確的檔名，`target` 在安裝目錄底下而且不是安裝目錄本身。
    /// 這裡只比對文字。桌面的重新導向點在動手時由 [`Self::desktop_shortcut_path`] 檢查。
    fn check_desktop_op(&self, name: &str, target: &Path) -> Result<(), Reject> {
        if !desktop_name_ok(name) {
            return Err(Reject {
                rule: Rule::NotShortcut,
                target: name.to_string(),
            });
        }
        let reject = |rule| Reject {
            rule,
            target: target.display().to_string(),
        };
        let c = normalize(target).map_err(reject)?;
        if !starts_with(&c, &self.install_dir) {
            return Err(reject(Rule::OutsideRoots));
        }
        if c.len() == self.install_dir.len() {
            return Err(reject(Rule::IsRoot));
        }
        Ok(())
    }

    /// 依動作種類檢查，005 每一項還原前都呼叫這個：
    ///
    /// - `create_file`：安裝目錄底下，或解除安裝資料夾**直接底下**（uninstall.exe）。
    /// - `create_dir`：只能在安裝目錄底下。
    /// - `create_shortcut`：只能是捷徑資料夾底下**直接一層**的 `.lnk`，
    ///   這樣改過的日誌最多也只能刪到開始功能表裡的捷徑。
    /// - 登錄表：`check_key`。
    /// - `replace_file`：`path` 照 `create_file` 的規則。`remove_file` 的 `path` 在安裝目錄底下，
    ///   或是捷徑資料夾底下直接一層的 `.lnk`（升級時搬走舊捷徑）。
    ///   `backup` 只能在**這一段**（`run`，也就是這行所在的那段）自己的備份位置，
    ///   可以使用的位置取決於 `path`，見 [`Self::check_backup`]。
    /// - `add_path_entry`、`remove_path_entry`：`dir` 是安裝目錄或在它底下。
    /// - `create_desktop_shortcut`、`remove_desktop_shortcut`：`name` 是桌面捷徑的檔名，
    ///   `target` 在安裝目錄底下。沒有可以使用的桌面時也放行，因為還原時不會做任何事。
    /// - 檔案關聯的六種項目：`exe` 在安裝目錄底下，有 `ext` 的項目也檢查 `ext`。
    pub fn check_op(&self, op: &Op, run: &str) -> Result<(), Reject> {
        match op {
            Op::CreateFile { path, .. } => self.check_file(path),
            Op::CreateDir { path } => self.check_in_install_dir(path),
            Op::ReplaceFile { path, backup, .. } => {
                self.check_file(path)?;
                self.check_backup(backup, path, run)
            }
            Op::RemoveFile { path, backup } => {
                if let Err(e) = self.check_in_install_dir(path) {
                    self.check_shortcut(path).map_err(|_| e)?;
                }
                self.check_backup(backup, path, run)
            }
            Op::CreateShortcut { path } => self.check_shortcut(path),
            Op::RegCreateKey { root, key } | Op::RegSetValue { root, key, .. } => {
                self.check_key(reg_root_name(*root), key)
            }
            Op::AddPathEntry { dir, .. } | Op::RemovePathEntry { dir, .. } => {
                self.check_path_entry(dir)
            }
            Op::CreateDesktopShortcut { name, target }
            | Op::RemoveDesktopShortcut { name, target } => self.check_desktop_op(name, target),
            Op::AddFileType { ext, exe, .. }
            | Op::RemoveFileType { ext, exe, .. }
            | Op::AddSupportedType { ext, exe }
            | Op::RemoveSupportedType { ext, exe } => {
                self.check_ext(ext)?;
                self.check_app_exe(exe)
            }
            Op::AddAppCommand { exe } | Op::RemoveAppCommand { exe } => self.check_app_exe(exe),
        }
    }
}

/// 用 handle 實際打開的路徑（`GetFinalPathNameByHandleW` 的結果，`\\?\` 開頭）
/// 是不是就是 `expected`。網路路徑（`\\?\UNC\`）一律不算。
pub(crate) fn opened_matches(expected: &Path, opened: &[u16]) -> bool {
    let prefix: Vec<u16> = r"\\?\".encode_utf16().collect();
    let Some(rest) = opened.strip_prefix(&prefix[..]) else {
        return false;
    };
    let opened = PathBuf::from(std::ffi::OsString::from_wide(rest));
    match (normalize(expected), normalize(&opened)) {
        (Ok(a), Ok(b)) => same(&a, &b),
        _ => false,
    }
}

/// 日誌裡的根轉成這裡用的名字。
pub fn reg_root_name(root: RegRoot) -> &'static str {
    match root {
        RegRoot::Hkcu => "HKCU",
        RegRoot::Hklm => "HKLM",
    }
}

/// 機碼拆成元件：不能有空元件、開頭或結尾的 `\`、NUL。
fn split_key(key: &str) -> Option<Vec<String>> {
    if key.is_empty() || key.contains('\0') {
        return None;
    }
    let comps: Vec<String> = key.split('\\').map(str::to_string).collect();
    if comps.iter().any(String::is_empty) {
        return None;
    }
    Some(comps)
}

#[cfg(test)]
mod tests;
