//! 實驗 21：驗證簽章、下載轉址，以及更新程式的完整流程。用法見 README。
//!
//! 這支程式同時扮演 Dew、更新程式和更新後重新開啟的 Dew。

mod crypto;
mod http;

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, w};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["verify", public, json, sig] => {
            let data = fs::read(json).unwrap();
            println!("{:?}", crypto::verify(&key(public), &data, &signature(sig)));
        }
        ["download", url, out] => http::download(url, Path::new(out)),
        ["start", dir, scope] => start(Path::new(dir), scope),
        ["run", handle, dir, scope, app] => {
            run(
                handle.parse().unwrap(),
                Path::new(dir),
                scope,
                Path::new(app),
            );
        }
        ["opened", code, dir] => opened(code, Path::new(dir)),
        _ => println!("用法見 README"),
    }
}

fn unbase64(path: &str) -> Vec<u8> {
    crypto::unbase64(fs::read_to_string(path).unwrap().trim())
}

fn key(path: &str) -> [u8; 64] {
    unbase64(path).try_into().expect("公鑰不是 64 個位元組")
}

fn signature(path: &str) -> Vec<u8> {
    unbase64(path)
}

fn log(dir: &Path, text: &str) {
    // 記錄檔放在更新資料夾旁邊，刪除更新資料夾之後仍然可以讀取。
    let path = dir.with_extension("log");
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    writeln!(f, "{text}").unwrap();
}

/// 扮演 Dew。從安裝的位置把自己複製到更新資料夾並啟動複本，然後結束。
fn start(dir: &Path, scope: &str) {
    let me = std::env::current_exe().unwrap();
    let copy = dir.join("updater.exe");
    fs::copy(&me, &copy).unwrap();
    let mut own = HANDLE::default();
    // SAFETY: 複製自己的行程 handle，並允許子行程繼承。
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            GetCurrentProcess(),
            GetCurrentProcess(),
            &mut own,
            PROCESS_SYNCHRONIZE.0,
            true,
            DUPLICATE_HANDLE_OPTIONS(0),
        )
        .unwrap();
    }
    log(dir, &format!("start version={}", version(&me)));
    Command::new(&copy)
        .args(["run", &(own.0 as isize).to_string()])
        .arg(dir)
        .arg(scope)
        .arg(&me)
        // 目前資料夾會阻止其他程式刪除和改名，所以不使用更新資料夾。
        .current_dir(me.parent().unwrap())
        .spawn()
        .unwrap();
    // 讓更新程式確實需要等待。
    std::thread::sleep(Duration::from_millis(1500));
}

fn version(exe: &Path) -> String {
    fs::read_to_string(exe.with_file_name("version.txt"))
        .unwrap_or_else(|e| format!("({e})"))
        .trim()
        .into()
}

fn code<T>(r: std::io::Result<T>) -> String {
    match r {
        Ok(_) => "成功".into(),
        Err(e) => format!("錯誤 {}", e.raw_os_error().unwrap_or(-1)),
    }
}

/// 扮演更新程式。
fn run(parent: isize, dir: &Path, scope: &str, app: &Path) {
    let t = Instant::now();
    let parent = HANDLE(parent as *mut _);
    // SAFETY: handle 由 start 複製並繼承給這個行程。
    let waited = unsafe { WaitForSingleObject(parent, 30_000) };
    log(
        dir,
        &format!("wait={} ms={}", waited.0, t.elapsed().as_millis()),
    );

    let setup = dir.join("setup.exe");
    let mut held = OpenOptions::new()
        .read(true)
        .share_mode(1) // FILE_SHARE_READ
        .open(&setup)
        .unwrap();
    let mut bytes = Vec::new();
    held.read_to_end(&mut bytes).unwrap();
    let hash = crypto::sha256(&bytes);
    let manifest = fs::read(dir.join("update.json")).unwrap();
    let public = key(dir.join("public.txt").to_str().unwrap());
    let sig = signature(dir.join("update.json.sig").to_str().unwrap());
    let signed = crypto::verify(&public, &manifest, &sig);
    let hash_ok = String::from_utf8_lossy(&manifest).contains(&hash);
    log(dir, &format!("signature={signed:?} hash={hash_ok}"));

    try_replace(dir, &setup, "執行前");
    // 更新程式的目前資料夾也不能是安裝資料夾，否則安裝檔可能無法取代它。
    std::env::set_current_dir(std::env::var_os("SystemRoot").unwrap()).unwrap();
    try_replace(dir, &setup, "改變目前資料夾後");
    let t = Instant::now();
    let exit = if scope == "/allusers" {
        elevated(&setup, "/quiet /allusers", dir, &setup)
    } else {
        let mut child = Command::new(&setup).args(["/quiet", scope]).spawn();
        try_replace(dir, &setup, "執行中");
        match &mut child {
            Ok(c) => c.wait().unwrap().code().unwrap_or(-1).to_string(),
            Err(e) => format!("start:{}", e.raw_os_error().unwrap_or(-1)),
        }
    };
    log(dir, &format!("exit={exit} ms={}", t.elapsed().as_millis()));
    let _ = held.as_raw_handle();
    drop(held);
    let opened = Command::new(app)
        .arg("opened")
        .arg(&exit)
        .arg(dir)
        .current_dir(app.parent().unwrap())
        .spawn();
    log(dir, &format!("reopen={}", code(opened)));
}

/// 開啟安裝檔期間，嘗試寫入、刪除和改名檔案，以及改名所在的資料夾。
fn try_replace(dir: &Path, setup: &Path, when: &str) {
    let write = code(File::options().write(true).open(setup));
    let rename = code(fs::rename(setup, dir.join("other.exe")));
    let folder = code(fs::rename(dir, dir.with_extension("moved")));
    let remove = code(fs::remove_file(setup));
    log(
        dir,
        &format!("{when} 寫入={write} 改名={rename} 資料夾改名={folder} 刪除={remove}"),
    );
}

fn elevated(setup: &Path, args: &str, dir: &Path, held: &Path) -> String {
    let file = HSTRING::from(setup.as_os_str());
    let args = HSTRING::from(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        lpParameters: windows::core::PCWSTR(args.as_ptr()),
        ..Default::default()
    };
    // SAFETY: 字串在呼叫期間有效，傳回的 handle 只使用到這個函式結束。
    unsafe {
        if ShellExecuteExW(&mut info).is_err() {
            return format!("start:{}", GetLastError().0);
        }
        try_replace(dir, held, "執行中");
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut exit = 0;
        let got = GetExitCodeProcess(info.hProcess, &mut exit);
        let _ = CloseHandle(info.hProcess);
        match got {
            Ok(()) => exit.to_string(),
            Err(e) => format!("code:{e}"),
        }
    }
}

/// 扮演更新後的 Dew。
fn opened(code_text: &str, dir: &Path) {
    let me = std::env::current_exe().unwrap();
    // SAFETY: 沒有參數。
    let admin = unsafe { IsUserAnAdmin().as_bool() };
    let mut removed = String::new();
    let t = Instant::now();
    for _ in 0..50 {
        removed = code(fs::remove_dir_all(dir));
        if !dir.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    log(
        dir,
        &format!(
            "opened version={} code={code_text} admin={admin} 刪除更新資料夾={removed} ms={}",
            version(&me),
            t.elapsed().as_millis()
        ),
    );
}
