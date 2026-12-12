//! 實驗 04：自我刪除要怎麼做才不留垃圾（任務單 014）。見 README.md。
//!
//! ```text
//! selfdel drive <做法> <輸出根目錄> [--real-temp]     量一種做法
//! （下面兩個只由程式自己呼叫）
//! uninstall.exe orig <做法> <暫存根目錄> <log>
//! uninstall.exe temp <做法> <原檔> <父行程 handle> <log> [<檔案 handle> <資料夾 handle>]
//! ```
//!
//! 做法：A、A2、B、B2、C、D（見 README）。

use std::ffi::{OsStr, c_void};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{
    CloseHandle, DUPLICATE_HANDLE_OPTIONS, DuplicateHandle, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, DELETE, DeleteFileW, FILE_DISPOSITION_FLAG_DELETE,
    FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX,
    FILE_DISPOSITION_INFO_EX_FLAGS, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_DELETE_ON_CLOSE,
    FILE_FLAGS_AND_ATTRIBUTES, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileDispositionInfo, FileDispositionInfoEx, FileRenameInfo,
    MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW, OPEN_EXISTING, SYNCHRONIZE,
    SetFileInformationByHandle,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JobObjectBasicAccountingInformation, QueryInformationJobObject,
};
use windows::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcess, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
    PROCESS_SYNCHRONIZE, STARTUPINFOW, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

const PREFIX: &str = "Dew-exp-04-";
const JOURNAL: &str = "uninstall-journal.jsonl";

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn log(path: &Path, msg: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} [{}] {msg}", now_ms(), std::process::id());
    }
}

fn rand_name() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(now_ms());
    h.write_u32(std::process::id());
    format!("{PREFIX}{:016x}", h.finish())
}

/// CreateProcessW，bInheritHandles = TRUE（B 要把 handle 交給暫存那份）。
fn spawn(exe: &Path, args: &[String]) -> windows::core::Result<PROCESS_INFORMATION> {
    let mut cmd = format!("\"{}\"", exe.display());
    for a in args {
        // 結尾的反斜線要加倍，不然會把收尾的引號吃掉（例如 %TEMP% 的路徑）。
        let n = a.len() - a.trim_end_matches('\\').len();
        cmd.push_str(&format!(" \"{a}{}\"", "\\".repeat(n)));
    }
    let mut cmdw: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
    let app = wide(exe.as_os_str());
    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: 字串都以 0 結尾、活到呼叫結束；si、pi 是本地變數。
    unsafe {
        CreateProcessW(
            PCWSTR(app.as_ptr()),
            Some(PWSTR(cmdw.as_mut_ptr())),
            None,
            None,
            true,
            PROCESS_CREATION_FLAGS(0),
            None,
            PCWSTR::null(),
            &si,
            &mut pi,
        )?;
    }
    Ok(pi)
}

/// 用 FILE_FLAG_DELETE_ON_CLOSE 開檔案或資料夾。
fn open_doc(path: &Path, dir: bool, inherit: bool) -> windows::core::Result<HANDLE> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: inherit.into(),
    };
    let mut flags = FILE_FLAG_DELETE_ON_CLOSE;
    if dir {
        flags |= FILE_FLAG_BACKUP_SEMANTICS;
    }
    let w = wide(path.as_os_str());
    // SAFETY: w 以 0 結尾；sa 活到呼叫結束。
    unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            DELETE.0 | SYNCHRONIZE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            Some(&sa),
            OPEN_EXISTING,
            flags,
            None,
        )
    }
}

fn open_for_delete(path: &Path) -> windows::core::Result<HANDLE> {
    let w = wide(path.as_os_str());
    // SAFETY: w 以 0 結尾。
    unsafe {
        CreateFileW(
            PCWSTR(w.as_ptr()),
            DELETE.0 | SYNCHRONIZE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
}

/// A：對正在跑的自己用 POSIX 語意刪除。
fn posix_delete(me: &Path) -> String {
    let h = match open_for_delete(me) {
        Ok(h) => h,
        Err(e) => return format!("開檔失敗 {e}"),
    };
    let info = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_INFO_EX_FLAGS(
            FILE_DISPOSITION_FLAG_DELETE.0 | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0,
        ),
    };
    // SAFETY: info 是本地變數，大小正確。
    let r = unsafe {
        SetFileInformationByHandle(
            h,
            FileDispositionInfoEx,
            &info as *const _ as *const c_void,
            size_of::<FILE_DISPOSITION_INFO_EX>() as u32,
        )
    };
    // SAFETY: h 是上面開的。
    let _ = unsafe { CloseHandle(h) };
    match r {
        Ok(()) => "POSIX 刪除：成功".into(),
        Err(e) => format!("POSIX 刪除失敗 {e}"),
    }
}

/// A2：先把預設資料流改名成替代資料流，再刪（公開的手法，看看現在的 Windows 還行不行）。
fn ads_delete(me: &Path) -> String {
    let h = match open_for_delete(me) {
        Ok(h) => h,
        Err(e) => return format!("開檔失敗 {e}"),
    };
    let name: Vec<u16> = ":dewx".encode_utf16().collect();
    let size = size_of::<FILE_RENAME_INFO>() + name.len() * 2;
    let mut buf = vec![0u64; size.div_ceil(8)];
    let info = buf.as_mut_ptr() as *mut FILE_RENAME_INFO;
    // SAFETY: buf 夠大、對齊 8；FileName 是結構最後的變長陣列。
    let r = unsafe {
        (*info).FileNameLength = (name.len() * 2) as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            std::ptr::addr_of_mut!((*info).FileName) as *mut u16,
            name.len(),
        );
        SetFileInformationByHandle(
            h,
            FileRenameInfo,
            buf.as_ptr() as *const c_void,
            size as u32,
        )
    };
    // SAFETY: h 是上面開的。
    let _ = unsafe { CloseHandle(h) };
    if let Err(e) = r {
        return format!("改名成替代資料流失敗 {e}");
    }
    let h = match open_for_delete(me) {
        Ok(h) => h,
        Err(e) => return format!("改名後重開失敗 {e}"),
    };
    let d = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: d 是本地變數。
    let r = unsafe {
        SetFileInformationByHandle(
            h,
            FileDispositionInfo,
            &d as *const _ as *const c_void,
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    // SAFETY: h 是上面開的。
    let _ = unsafe { CloseHandle(h) };
    match r {
        Ok(()) => "改名＋刪除：呼叫成功".into(),
        Err(e) => format!("改名後刪除失敗 {e}"),
    }
}

fn delay_until_reboot(p: &Path) -> String {
    let w = wide(p.as_os_str());
    // SAFETY: w 以 0 結尾。
    match unsafe {
        MoveFileExW(
            PCWSTR(w.as_ptr()),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
    } {
        Ok(()) => format!("重開機再刪 {}：登記成功（要記得清）", p.display()),
        Err(e) => format!("重開機再刪 {}：失敗 {e}", p.display()),
    }
}

/// 刪「原檔」那邊：uninstall.exe、日誌、資料夾。
fn remove_original(orig: &Path, logp: &Path) {
    let dir = orig.parent().expect("原檔要有資料夾");
    for p in [orig.to_path_buf(), dir.join(JOURNAL)] {
        match fs::remove_file(&p) {
            Ok(()) => log(logp, &format!("刪掉 {}", p.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => log(logp, &format!("刪 {} 失敗：{e}", p.display())),
        }
    }
    match fs::remove_dir(dir) {
        Ok(()) => log(logp, "刪掉原本的資料夾"),
        Err(e) => log(logp, &format!("刪原本的資料夾失敗：{e}")),
    }
}

/// 開好 delete-on-close 的 handle，故意不關，等行程結束時由系統關。
fn leak_doc(p: &Path, dir: bool, logp: &Path) {
    match open_doc(p, dir, false) {
        Ok(h) => log(
            logp,
            &format!("delete-on-close 開好 {} = {:?}", p.display(), h.0),
        ),
        Err(e) => log(
            logp,
            &format!("delete-on-close 開 {} 失敗：{e}", p.display()),
        ),
    }
}

fn orig_role(method: &str, tempbase: &Path, logp: &Path) {
    let me = std::env::current_exe().expect("current_exe");
    log(logp, &format!("原檔開始：{}", me.display()));
    let work = tempbase.join(rand_name());
    if let Err(e) = fs::create_dir(&work) {
        log(logp, &format!("建暫存資料夾失敗：{e}"));
        return;
    }
    let copy = work.join("uninstall.exe");

    if method == "D" {
        // 不複製：正在跑的自己改名搬出去。
        if let Err(e) = fs::rename(&me, &copy) {
            log(
                logp,
                &format!("改名搬出去失敗：{e}（os error {:?}）", e.raw_os_error()),
            );
            let _ = fs::remove_dir(&work);
            return;
        }
        log(logp, &format!("改名搬到 {}", copy.display()));
        remove_original(&me, logp);
        leak_doc(&copy, false, logp);
        leak_doc(&work, true, logp);
        log(logp, "原檔結束");
        return;
    }

    if let Err(e) = fs::copy(&me, &copy) {
        log(logp, &format!("複製失敗：{e}"));
        return;
    }
    let mut extra = Vec::new();
    let mut keep = Vec::new();
    if method == "B" {
        for (p, dir) in [(&copy, false), (&work, true)] {
            match open_doc(p, dir, true) {
                Ok(h) => {
                    extra.push((h.0 as usize).to_string());
                    keep.push(h);
                }
                Err(e) => {
                    log(
                        logp,
                        &format!("delete-on-close 開 {} 失敗：{e}", p.display()),
                    );
                    extra.push("0".into());
                }
            }
        }
    }
    let mut parent = HANDLE::default();
    // SAFETY: 複製自己的行程 handle，只要 SYNCHRONIZE，可以繼承。
    let dup = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            GetCurrentProcess(),
            GetCurrentProcess(),
            &mut parent,
            PROCESS_SYNCHRONIZE.0,
            true,
            DUPLICATE_HANDLE_OPTIONS(0),
        )
    };
    if let Err(e) = dup {
        log(logp, &format!("複製行程 handle 失敗：{e}"));
        return;
    }
    let mut args = vec![
        "temp".to_string(),
        method.to_string(),
        me.display().to_string(),
        (parent.0 as usize).to_string(),
        logp.display().to_string(),
    ];
    args.extend(extra);
    match spawn(&copy, &args) {
        Ok(pi) => {
            log(logp, &format!("暫存那份啟動了：pid {}", pi.dwProcessId));
            // SAFETY: pi 的 handle 是 CreateProcessW 給的。
            unsafe {
                let _ = CloseHandle(pi.hThread);
                let _ = CloseHandle(pi.hProcess);
            }
        }
        Err(e) => log(logp, &format!("啟動暫存那份失敗：{e}")),
    }
    log(logp, "原檔結束");
}

fn temp_role(method: &str, orig: &Path, parent: usize, logp: &Path) {
    let parent = HANDLE(parent as *mut c_void);
    // SAFETY: parent 是父行程繼承給我們的 handle。
    let w = unsafe { WaitForSingleObject(parent, 30_000) };
    log(
        logp,
        &format!(
            "暫存那份：等原檔結束 {}",
            if w == WAIT_OBJECT_0 { "OK" } else { "逾時" }
        ),
    );
    remove_original(orig, logp);

    let me = std::env::current_exe().expect("current_exe");
    let work = me.parent().expect("暫存資料夾").to_path_buf();
    match method {
        "A" => {
            log(logp, &posix_delete(&me));
            let w = wide(me.as_os_str());
            // SAFETY: w 以 0 結尾。
            match unsafe { DeleteFileW(PCWSTR(w.as_ptr())) } {
                Ok(()) => log(logp, "DeleteFileW：成功"),
                Err(e) => log(logp, &format!("DeleteFileW 失敗 {e}")),
            }
        }
        "A2" => log(logp, &ads_delete(&me)),
        "B" => log(logp, "B：handle 已經繼承，什麼都不做"),
        "B2" => {
            leak_doc(&me, false, logp);
            leak_doc(&work, true, logp);
        }
        "C" => {
            log(logp, &delay_until_reboot(&me));
            log(logp, &delay_until_reboot(&work));
        }
        other => log(logp, &format!("不認得的做法 {other}")),
    }
    if matches!(method, "A" | "A2") {
        match fs::remove_dir(&work) {
            Ok(()) => log(logp, "刪掉暫存資料夾"),
            Err(e) => log(logp, &format!("刪暫存資料夾失敗：{e}")),
        }
    }
    log(logp, "暫存那份結束");
}

fn new_entries(tempbase: &Path, before: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(tempbase) {
        for e in rd.flatten() {
            let p = e.path();
            let ours = p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(PREFIX));
            if ours && !before.contains(&p) {
                out.push(p.clone());
                if let Ok(rd2) = fs::read_dir(&p) {
                    out.extend(rd2.flatten().map(|e| e.path()));
                }
            }
        }
    }
    out
}

fn job_active(job: HANDLE) -> u32 {
    let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    // SAFETY: info 是本地變數，大小正確。
    let r = unsafe {
        QueryInformationJobObject(
            Some(job),
            JobObjectBasicAccountingInformation,
            &mut info as *mut _ as *mut c_void,
            size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
            None,
        )
    };
    if r.is_err() { 0 } else { info.ActiveProcesses }
}

fn drive(method: &str, out_root: &Path, real_temp: bool) {
    assert!(
        out_root.file_name().is_some_and(|n| n == "04-輸出"),
        "輸出根目錄一定要叫 04-輸出"
    );
    let label = if real_temp {
        format!("{method}-realtemp")
    } else {
        method.to_string()
    };
    let base = out_root.join(&label);
    if base.exists() {
        fs::remove_dir_all(&base).expect("清掉上次的輸出");
    }
    let app_dir = base.join("Uninstall").join("TestApp");
    fs::create_dir_all(&app_dir).unwrap();
    let orig = app_dir.join("uninstall.exe");
    fs::copy(std::env::current_exe().unwrap(), &orig).unwrap();
    fs::write(app_dir.join(JOURNAL), "{}\n").unwrap();
    let tempbase = if real_temp {
        std::env::temp_dir()
    } else {
        let t = base.join("Temp");
        fs::create_dir_all(&t).unwrap();
        t
    };
    let before: Vec<PathBuf> = new_entries(&tempbase, &[]);
    let logp = base.join("log.txt");

    // SAFETY: 建一個沒名字的工作物件，把自己放進去；之後啟動的行程都會在裡面。
    let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.expect("CreateJobObjectW");
    // SAFETY: job 是上面建的。
    unsafe { AssignProcessToJobObject(job, GetCurrentProcess()) }
        .expect("AssignProcessToJobObject");

    let t0 = Instant::now();
    let args = vec![
        "orig".into(),
        method.into(),
        tempbase.display().to_string(),
        logp.display().to_string(),
    ];
    let pi = spawn(&orig, &args).expect("啟動原檔");
    // SAFETY: pi 的 handle 是 CreateProcessW 給的。
    unsafe {
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
    }
    while job_active(job) > 1 && t0.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(1));
    }
    let t_exit = t0.elapsed();
    let gone = || !orig.exists() && !app_dir.exists() && new_entries(&tempbase, &before).is_empty();
    while !gone() && t0.elapsed() < t_exit + Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(1));
    }
    let t_gone = if gone() { Some(t0.elapsed()) } else { None };
    let left = new_entries(&tempbase, &before);

    println!("== {label}");
    println!("原檔刪掉：{}", !orig.exists());
    println!("原本資料夾刪掉：{}", !app_dir.exists());
    println!("暫存留下：{left:?}");
    println!("全部行程結束：{} ms", t_exit.as_millis());
    match t_gone {
        Some(t) => println!("全部清乾淨：{} ms", t.as_millis()),
        None => println!("全部清乾淨：沒有（多等 3 秒）"),
    }
    println!("--- log");
    print!("{}", fs::read_to_string(&logp).unwrap_or_default());

    if real_temp {
        // 只收自己建的 Dew-exp-04-* 資料夾。
        for p in &left {
            if p.parent() == Some(tempbase.as_path()) {
                let r = fs::remove_dir_all(p);
                println!("收掉真 %TEMP% 裡的 {}：{r:?}", p.display());
            }
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let s: Vec<&str> = a.iter().map(String::as_str).collect();
    match s.as_slice() {
        ["drive", m, out, rest @ ..] => drive(m, Path::new(out), rest.contains(&"--real-temp")),
        ["orig", m, tb, logp] => orig_role(m, Path::new(tb), Path::new(logp)),
        ["temp", m, orig, parent, logp, ..] => temp_role(
            m,
            Path::new(orig),
            parent.parse().unwrap_or(0),
            Path::new(logp),
        ),
        _ => eprintln!("用法見原始碼最上面"),
    }
}
