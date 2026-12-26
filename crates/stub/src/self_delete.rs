//! 自我刪除（任務單 014、015，危險區）。
//!
//! 014 量到：正在跑的 exe 在 Windows 11 上怎麼刪都不行，所以照 Inno Setup 的做法：
//!
//! 1. 原檔（解除安裝資料夾裡的 `uninstall.exe`）把自己複製到
//!    `<temp_dir>\Uninstall-<32 hex>\uninstall.exe`（ADR-0016），啟動那份，自己結束（[`hand_off`]）。
//! 2. 暫存那份等原檔的行程結束（[`wait_for_parent`]），由呼叫的人跑 013 的 `uninstall`。
//!    原檔這時沒在跑，照一般檔案刪。
//! 3. 暫存那份刪不掉自己，留著；之後任何一支 Dew 程式啟動時清掉（[`sweep`]）。
//!
//! 整台電腦範圍不能使用 `%TEMP%`，因為一般權限的程式寫得進去（任務單 097）。這個範圍開啟
//! 畫面時不執行上面三步，由解除安裝資料夾裡的原檔直接開啟（任務單 109）。上面三步用在目前
//! 使用者範圍，以及測試用的 `--no-ui`。整台電腦範圍的
//! 解除安裝程式在拆完本體之後把自己改名搬到 `<data_dir>\_trash`（[`move_away`]），拆不完時
//! 放回原位（[`put_back`]）。搬走的檔案登記為重新開機時刪除（[`delete_on_reboot`]），之後
//! 整台電腦範圍的寫檔程式也會清除（[`sweep_trash`]）。

use std::ffi::{OsStr, OsString, c_void};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{
    CloseHandle, DUPLICATE_HANDLE_OPTIONS, DuplicateHandle, ERROR_DIR_NOT_EMPTY, HANDLE,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES, MOVEFILE_DELAY_UNTIL_REBOOT,
    MoveFileExW, SYNCHRONIZE,
};
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    GetCurrentProcessId, GetProcessId, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, STARTUPINFOEXW,
    UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use crate::env::{Env, Scope};
use crate::journal::RegRoot;
use crate::ops::files::rename_new;
use crate::ops::remove::{Outcome, delete_empty_dir, delete_file, final_path, mark_delete, to_io};
use crate::product::{TRASH_DIR_NAME, UNINSTALL_COPY_PREFIX};
use crate::secure;

#[cfg(test)]
mod tests;

/// 暫存那份收到的參數：後面接日誌的絕對路徑。只有 stub 自己會傳。
pub const ARG_FROM: &str = "--uninstall-from";
/// 暫存那份收到的參數：後面接原檔的行程 handle（十進位）。
pub const ARG_PARENT: &str = "--parent";
/// 暫存那份的檔名。
pub const COPY_NAME: &str = "uninstall.exe";

/// 暫存資料夾名字裡隨機的部分：32 個小寫十六進位（跟 run id 一樣長）。
const HEX_LEN: usize = 32;
/// 等原檔結束最多等多久。原檔啟動暫存那份之後立刻結束，正常是幾毫秒。
const WAIT_PARENT_MS: u32 = 60_000;

#[derive(Debug)]
pub enum SelfDeleteError {
    /// 建暫存資料夾、複製自己失敗。什麼都沒啟動，剛建的東西已經收掉。
    Prepare(io::Error),
    /// 啟動暫存那份失敗。剛建的東西已經收掉。
    Launch(io::Error),
    /// `--parent` 的值不對。
    BadParent(String),
    /// 等了 60 秒原檔還沒結束。
    ParentTimeout,
}

impl fmt::Display for SelfDeleteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Prepare(e) => write!(f, "準備暫存的解除安裝程式失敗：{e}"),
            Self::Launch(e) => write!(f, "啟動暫存的解除安裝程式失敗：{e}"),
            Self::BadParent(why) => write!(f, "交棒的參數不對：{why}"),
            Self::ParentTimeout => write!(f, "等原本的解除安裝程式結束等太久"),
        }
    }
}

impl std::error::Error for SelfDeleteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Prepare(e) | Self::Launch(e) => Some(e),
            _ => None,
        }
    }
}

/// 交棒成功。
#[derive(Debug)]
pub struct HandOff {
    /// 暫存那份的路徑。
    pub copy: PathBuf,
    pub pid: u32,
}

/// 名字是不是 `Uninstall-` 加 32 個小寫十六進位。
fn is_copy_dir_name(name: &OsStr) -> bool {
    let Some(rest) = name
        .to_str()
        .and_then(|s| s.strip_prefix(UNINSTALL_COPY_PREFIX))
    else {
        return false;
    };
    is_hex_name(rest)
}

/// 剛好是 32 個小寫十六進位字元。
fn is_hex_name(s: &str) -> bool {
    s.len() == HEX_LEN && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// 名字是不是 32 個小寫十六進位字元加上 `.exe`（[`move_away`] 搬走的檔案）。
fn is_trash_name(name: &OsStr) -> bool {
    name.to_str()
        .and_then(|s| s.strip_suffix(".exe"))
        .is_some_and(is_hex_name)
}

fn random_hex() -> io::Result<String> {
    let mut bytes = [0u8; HEX_LEN / 2];
    // SAFETY: 緩衝區是我們自己的；用系統預設亂數器，不需要演算法控制代碼。
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(io::Error::from)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// 組命令列（結尾有 0）。程式路徑直接加引號（Windows 的路徑不能有引號）；
/// 參數照 `CommandLineToArgvW` 的規則：引號前的反斜線加倍再跳脫引號，結尾的反斜線加倍。
fn command_line(program: &OsStr, args: &[OsString]) -> Vec<u16> {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    const SPACE: u16 = b' ' as u16;
    let mut out = vec![QUOTE];
    out.extend(program.encode_wide());
    out.push(QUOTE);
    for a in args {
        out.extend([SPACE, QUOTE]);
        let mut slashes = 0usize;
        for c in a.encode_wide() {
            match c {
                BACKSLASH => slashes += 1,
                QUOTE => {
                    out.extend(std::iter::repeat_n(BACKSLASH, slashes * 2 + 1));
                    out.push(QUOTE);
                    slashes = 0;
                }
                _ => {
                    out.extend(std::iter::repeat_n(BACKSLASH, slashes));
                    out.push(c);
                    slashes = 0;
                }
            }
        }
        out.extend(std::iter::repeat_n(BACKSLASH, slashes * 2));
        out.push(QUOTE);
    }
    out.push(0);
    out
}

/// 原檔這邊：把自己複製到暫存資料夾、從那裡啟動，傳 `--uninstall-from <journal> --parent <handle>`
/// 再接 `pass`（原樣）。成功之後呼叫的人應該立刻結束，暫存那份才刪得掉原檔。
pub fn hand_off(
    env: &Env,
    exe: &Path,
    journal: &Path,
    pass: &[OsString],
) -> Result<HandOff, SelfDeleteError> {
    if !journal.is_absolute() {
        return Err(SelfDeleteError::Prepare(io::Error::new(
            io::ErrorKind::InvalidInput,
            "日誌路徑要是絕對路徑",
        )));
    }
    fs::create_dir_all(&env.temp_dir).map_err(SelfDeleteError::Prepare)?;
    let hex = random_hex().map_err(SelfDeleteError::Prepare)?;
    let dir = env.temp_dir.join(format!("{UNINSTALL_COPY_PREFIX}{hex}"));
    // create_dir：已經存在就失敗，不會用到別人放的資料夾。
    fs::create_dir(&dir).map_err(SelfDeleteError::Prepare)?;
    let copy = dir.join(COPY_NAME);
    // 只收這次自己建的（還沒啟動任何東西，刪得掉）。
    let undo_prepare = || {
        let _ = fs::remove_file(&copy);
        let _ = fs::remove_dir(&dir);
    };
    if let Err(e) = fs::copy(exe, &copy) {
        undo_prepare();
        return Err(SelfDeleteError::Prepare(e));
    }
    match launch(&copy, &dir, journal, pass) {
        Ok(pid) => Ok(HandOff { copy, pid }),
        Err(e) => {
            undo_prepare();
            Err(SelfDeleteError::Launch(e))
        }
    }
}

fn launch(copy: &Path, dir: &Path, journal: &Path, pass: &[OsString]) -> io::Result<u32> {
    // 自己的行程 handle：只有 SYNCHRONIZE 和查基本資訊（查行程編號要用）、可以繼承。
    // 暫存那份用它等我們結束。
    let mut raw = HANDLE::default();
    // SAFETY: 來源和目標都是自己的行程；raw 是本地的輸出變數。
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            GetCurrentProcess(),
            GetCurrentProcess(),
            &mut raw,
            PROCESS_SYNCHRONIZE.0 | PROCESS_QUERY_LIMITED_INFORMATION.0,
            true,
            DUPLICATE_HANDLE_OPTIONS(0),
        )
    }
    .map_err(io::Error::from)?;
    // SAFETY: raw 是剛複製出來、只屬於我們的 handle；交給 OwnedHandle 負責關。
    let parent = unsafe { OwnedHandle::from_raw_handle(raw.0) };

    let mut args: Vec<OsString> = vec![
        ARG_FROM.into(),
        journal.as_os_str().to_owned(),
        ARG_PARENT.into(),
        (parent.as_raw_handle() as usize).to_string().into(),
    ];
    args.extend(pass.iter().cloned());
    let mut cmd = command_line(copy.as_os_str(), &args);
    let app = wide(copy.as_os_str());
    // 工作資料夾設成暫存那份自己的資料夾：繼承原檔的工作資料夾的話，
    // 那個資料夾（例如解除安裝資料夾）會被佔住刪不掉。
    let cwd = wide(dir.as_os_str());

    // 只讓子行程繼承 parent 這一個 handle。
    let mut size = 0usize;
    // SAFETY: 第一次呼叫只問要多大（照文件，這次一定回錯誤，忽略）。
    let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut size) };
    let mut buf = vec![0u64; size.div_ceil(8)];
    let list = LPPROC_THREAD_ATTRIBUTE_LIST(buf.as_mut_ptr() as *mut c_void);
    // SAFETY: buf 夠大（size bytes）、對齊 8，活到 DeleteProcThreadAttributeList 之後。
    unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &mut size) }
        .map_err(io::Error::from)?;
    let handles = [HANDLE(parent.as_raw_handle())];
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: list 已初始化；handles、cmd、app、cwd、si、pi 都活到呼叫結束。
    let r = unsafe {
        UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            Some(handles.as_ptr() as *const c_void),
            size_of_val(&handles),
            None,
            None,
        )
        .and_then(|()| {
            let si = STARTUPINFOEXW {
                StartupInfo: windows::Win32::System::Threading::STARTUPINFOW {
                    cb: size_of::<STARTUPINFOEXW>() as u32,
                    ..Default::default()
                },
                lpAttributeList: list,
            };
            CreateProcessW(
                PCWSTR(app.as_ptr()),
                Some(PWSTR(cmd.as_mut_ptr())),
                None,
                None,
                true,
                EXTENDED_STARTUPINFO_PRESENT,
                None,
                PCWSTR(cwd.as_ptr()),
                &si.StartupInfo,
                &mut pi,
            )
        })
    };
    // SAFETY: list 是上面初始化的。
    unsafe { DeleteProcThreadAttributeList(list) };
    r.map_err(io::Error::from)?;
    // SAFETY: CreateProcessW 成功時給的兩個 handle，我們用不到，關掉。
    unsafe {
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
    }
    // parent 在這裡關掉：子行程有自己繼承的那份。
    drop(parent);
    Ok(pi.dwProcessId)
}

/// 用 handle 拿到實際的完整路徑（長檔名、正規化）。
fn final_of(p: &Path) -> io::Result<Vec<u16>> {
    let f = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0 | SYNCHRONIZE.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(p)?;
    final_path(HANDLE(f.as_raw_handle()))
}

fn eq_ignore_ascii_case(a: &[u16], b: &[u16]) -> bool {
    let low = |c: u16| {
        if (b'A' as u16..=b'Z' as u16).contains(&c) {
            c + 32
        } else {
            c
        }
    };
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| low(*x) == low(*y))
}

/// 暫存那份這邊：`exe` 是不是剛好是 `<env.temp_dir>\Uninstall-<32 hex>\uninstall.exe`。
/// 看到 [`ARG_FROM`] 時一定要先過這關，不然有人可以叫解除安裝資料夾裡的原檔自己拆自己。
pub fn is_handed_off_copy(env: &Env, exe: &Path) -> bool {
    let named_ok = exe
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|n| n.eq_ignore_ascii_case(COPY_NAME));
    let Some(dir) = exe.parent() else {
        return false;
    };
    if !named_ok || !dir.file_name().is_some_and(is_copy_dir_name) {
        return false;
    }
    let Some(base) = dir.parent() else {
        return false;
    };
    // 用 handle 比：%TEMP% 可能是短檔名（8.3）的寫法，字串比不準。
    match (final_of(base), final_of(&env.temp_dir)) {
        (Ok(a), Ok(b)) => eq_ignore_ascii_case(&a, &b),
        _ => false,
    }
}

/// 暫存那份這邊：等 [`ARG_PARENT`] 給的原檔行程結束，等完關掉 handle。
pub fn wait_for_parent(value: &str) -> Result<(), SelfDeleteError> {
    let n: usize = value
        .parse()
        .map_err(|_| SelfDeleteError::BadParent(format!("不是數字：{value}")))?;
    if n == 0 {
        return Err(SelfDeleteError::BadParent("是 0".into()));
    }
    let h = HANDLE(n as *mut c_void);
    // SAFETY: 只查這個 handle 指的行程編號；不是行程 handle 會回 0。
    let pid = unsafe { GetProcessId(h) };
    // SAFETY: 沒有參數。
    if pid == 0 || pid == unsafe { GetCurrentProcessId() } {
        return Err(SelfDeleteError::BadParent(format!(
            "不是原檔的行程：{value}"
        )));
    }
    // SAFETY: h 是行程 handle（上面查過）。
    let w = unsafe { WaitForSingleObject(h, WAIT_PARENT_MS) };
    // SAFETY: 這個 handle 是繼承給我們的，等完就用不到了。
    unsafe {
        let _ = CloseHandle(h);
    }
    match w {
        WAIT_OBJECT_0 => Ok(()),
        WAIT_TIMEOUT => Err(SelfDeleteError::ParentTimeout),
        _ => Err(SelfDeleteError::BadParent(format!(
            "等不了：{}",
            io::Error::last_os_error()
        ))),
    }
}

/// 正在執行的解除安裝程式改名搬走的結果。
#[derive(Debug)]
pub struct MovedAway {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// 確認 `trash` 是資料夾，而且不是重新導向點。
fn check_trash_dir(trash: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(trash)?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(io::Error::other("暫存資料夾是重新導向點"));
    }
    if !meta.is_dir() {
        return Err(io::Error::other("暫存資料夾的路徑不是資料夾"));
    }
    Ok(())
}

/// 把正在執行的 `exe` 改名搬到 `<data_dir>\_trash\<32 hex>.exe`。呼叫前要先通過允許的根檢查。
pub fn move_away(env: &Env, exe: &Path) -> io::Result<MovedAway> {
    let trash = env.data_dir.join(TRASH_DIR_NAME);
    // 正式的整台電腦範圍在這裡建立資料夾、檢查擁有者並設定權限。測試環境和目前使用者範圍
    // 不設定權限，資料夾由下面的 `create_dir` 建立。
    secure::create_trash(env)?;
    match fs::create_dir(&trash) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    check_trash_dir(&trash)?;
    let moved = random_hex().and_then(|hex| {
        let to = trash.join(format!("{hex}.exe"));
        rename_new(exe, &to)?;
        Ok(MovedAway {
            from: exe.to_path_buf(),
            to,
        })
    });
    if moved.is_err() {
        // 只刪空的資料夾。裡面有之前留下的檔案時會留著。
        let _ = delete_empty_dir(&trash);
    }
    moved
}

/// 把搬走的檔案放回原位。原位已經有檔案時失敗，不覆蓋。
pub fn put_back(moved: &MovedAway) -> io::Result<()> {
    rename_new(&moved.to, &moved.from)?;
    if let Some(trash) = moved.to.parent() {
        let _ = delete_empty_dir(trash);
    }
    Ok(())
}

/// 登記搬走的檔案和暫存資料夾在重新開機時刪除。只有正式環境的整台電腦範圍才登記。
pub fn delete_on_reboot(env: &Env, moved: &MovedAway) -> io::Result<()> {
    if !(env.scope == Scope::AllUsers && env.reg_root == RegRoot::Hklm) {
        return Ok(());
    }
    // 重新開機時依照登記的順序刪除，所以檔案要在資料夾之前。
    register_delete(&moved.to)?;
    match moved.to.parent() {
        Some(trash) => register_delete(trash),
        None => Ok(()),
    }
}

/// 請 Windows 在重新開機時刪除 `p`。這個函式會寫入 HKLM。
fn register_delete(p: &Path) -> io::Result<()> {
    let p = wide(p.as_os_str());
    // SAFETY: p 以 0 結尾，呼叫期間有效；目的地是空指標，代表刪除。
    unsafe {
        MoveFileExW(
            PCWSTR(p.as_ptr()),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
    }
    .map_err(to_io)
}

/// 刪除 `<data_dir>\_trash` 裡之前留下的檔案，資料夾空了就一起刪除。兩種範圍都處理：
/// 目前使用者範圍的無訊息解除安裝也會把 `uninstall.exe` 搬到這裡（ADR-0019 第 7 節）。
/// 正在執行的檔案刪不掉，列在 `skipped`。
pub fn sweep_trash(env: &Env) -> SweepReport {
    let mut rep = SweepReport::default();
    let trash = env.data_dir.join(TRASH_DIR_NAME);
    if let Err(e) = check_trash_dir(&trash) {
        if e.kind() != io::ErrorKind::NotFound {
            rep.skipped.push((trash, e.to_string()));
        }
        return rep;
    }
    let entries = match fs::read_dir(&trash) {
        Ok(entries) => entries,
        Err(e) => {
            rep.skipped.push((trash, format!("列不出內容：{e}")));
            return rep;
        }
    };
    for entry in entries.flatten() {
        if !is_trash_name(&entry.file_name()) {
            continue;
        }
        let p = entry.path();
        match delete_file(&p, None) {
            Outcome::Done => rep.removed.push(p),
            Outcome::Skipped(_) => {}
            other => rep.skipped.push((p, other.to_string())),
        }
    }
    let _ = delete_empty_dir(&trash);
    rep
}

/// 清殘留的結果。
#[derive(Debug, Default)]
pub struct SweepReport {
    /// 刪掉的暫存資料夾（[`sweep`]）或搬走的檔案（[`sweep_trash`]）。
    pub removed: Vec<PathBuf>,
    /// 名字像我們的、但沒刪（附原因）。還在跑的那份也在這裡。
    pub skipped: Vec<(PathBuf, String)>,
}

/// 清掉 `env.temp_dir` 直接底下、之前留下的暫存那份。規則見任務單 015「清殘留」，
/// 每一條都要符合才刪；名字不像我們的，連看都不看。
///
/// `exe` 是正在跑的自己：如果自己就是某個暫存那份，跳過自己的資料夾（反正刪不掉，
/// 也不用寫進報告）。只比資料夾名字：名字裡有 128 位元的隨機數，不會撞。
pub fn sweep(env: &Env, exe: &Path) -> SweepReport {
    let own = exe
        .parent()
        .and_then(Path::file_name)
        .filter(|n| is_copy_dir_name(n));
    let mut rep = SweepReport::default();
    let rd = match fs::read_dir(&env.temp_dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return rep,
        Err(e) => {
            rep.skipped
                .push((env.temp_dir.clone(), format!("列不出暫存資料夾：{e}")));
            return rep;
        }
    };
    for entry in rd.flatten() {
        let name = entry.file_name();
        if !is_copy_dir_name(&name) || own.is_some_and(|o| o.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let p = entry.path();
        match sweep_one(&p) {
            Ok(()) => rep.removed.push(p),
            Err(why) => rep.skipped.push((p, why)),
        }
    }
    rep
}

fn sweep_one(dir: &Path) -> Result<(), String> {
    // 1. 開著資料夾：不共用刪除，別人就不能把它改名或換成 junction；不跟隨重新導向點。
    let d = OpenOptions::new()
        .access_mode(DELETE.0 | FILE_LIST_DIRECTORY.0 | FILE_READ_ATTRIBUTES.0 | SYNCHRONIZE.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(dir)
        .map_err(|e| format!("打不開：{e}"))?;
    let d_attrs = d.metadata().map_err(|e| e.to_string())?.file_attributes();
    if d_attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err("是重新導向點".into());
    }
    if d_attrs & FILE_ATTRIBUTE_DIRECTORY.0 == 0 {
        return Err("不是資料夾".into());
    }
    let d_handle = HANDLE(d.as_raw_handle());
    let d_final = final_path(d_handle).map_err(|e| e.to_string())?;

    // 2. 內容：空的，或只有一個 uninstall.exe。
    let mut file = None;
    for e in fs::read_dir(dir).map_err(|e| format!("列不出內容：{e}"))? {
        let e = e.map_err(|e| format!("列不出內容：{e}"))?;
        let is_copy = e
            .file_name()
            .to_str()
            .is_some_and(|n| n.eq_ignore_ascii_case(COPY_NAME));
        if file.is_some() || !is_copy {
            return Err("裡面有別的東西".into());
        }
        file = Some(e.path());
    }

    // 3. 刪 uninstall.exe。
    if let Some(f) = file {
        let fh = open_file_for_delete(&f).map_err(|e| format!("還在用或打不開：{e}"))?;
        let f_attrs = fh.metadata().map_err(|e| e.to_string())?.file_attributes();
        if f_attrs & (FILE_ATTRIBUTE_REPARSE_POINT.0 | FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
            return Err(format!("{COPY_NAME} 不是一般檔案"));
        }
        let f_handle = HANDLE(fh.as_raw_handle());
        let f_final = final_path(f_handle).map_err(|e| e.to_string())?;
        if !is_direct_child(&d_final, &f_final) {
            return Err(format!("{COPY_NAME} 實際的位置不在這個資料夾裡"));
        }
        mark_delete(f_handle, f_attrs).map_err(|e| format!("還在用，刪不掉：{e}"))?;
        drop(fh); // 舊方式（不是 POSIX 刪除）要關掉才真的刪
    }

    // 4. 資料夾。
    match mark_delete(d_handle, d_attrs) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(ERROR_DIR_NOT_EMPTY.0 as i32) => {
            Err("裡面還有東西".into())
        }
        Err(e) => Err(format!("刪資料夾失敗：{e}")),
    }
}

fn open_file_for_delete(p: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(DELETE.0 | FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0 | SYNCHRONIZE.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(p)
}

/// `child` 是不是 `dir` 直接底下的東西（兩個都是 `final_path` 的結果）。
fn is_direct_child(dir: &[u16], child: &[u16]) -> bool {
    const BACKSLASH: u16 = b'\\' as u16;
    child.len() > dir.len() + 1
        && eq_ignore_ascii_case(&child[..dir.len()], dir)
        && child[dir.len()] == BACKSLASH
        && !child[dir.len() + 1..].contains(&BACKSLASH)
}
