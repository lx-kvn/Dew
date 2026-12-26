use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::Foundation::{
    DUPLICATE_HANDLE_OPTIONS, DuplicateHandle, HANDLE, HLOCAL, LocalFree,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::CommandLineToArgvW;
use windows::core::PCWSTR;

use super::*;
use crate::env::testing::TestEnv;

const HEX_A: &str = "0123456789abcdef0123456789abcdef";
const HEX_B: &str = "fedcba9876543210fedcba9876543210";
/// 清殘留時「正在跑的自己」：不是暫存那份。
const NOT_A_COPY: &str = r"C:\Users\x\Downloads\setup.exe";

fn temp(t: &TestEnv) -> PathBuf {
    fs::create_dir_all(&t.env.temp_dir).unwrap();
    t.env.temp_dir.clone()
}

fn copy_dir(t: &TestEnv, hex: &str) -> PathBuf {
    let d = temp(t).join(format!("Uninstall-{hex}"));
    fs::create_dir(&d).unwrap();
    d
}

fn junction(link: &Path, target: &Path) {
    let out = Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn 名字規則() {
    for ok in [format!("Uninstall-{HEX_A}"), format!("Uninstall-{HEX_B}")] {
        assert!(is_copy_dir_name(OsStr::new(&ok)), "{ok}");
    }
    for bad in [
        format!("Uninstall-{}", HEX_A.to_uppercase()),
        format!("uninstall-{HEX_A}"),
        format!("Uninstall-{}", &HEX_A[1..]),
        format!("Uninstall-{HEX_A}0"),
        format!("Uninstall-{HEX_A}.tmp"),
        format!("DewTest-{HEX_A}"),
        format!("Foo-{HEX_A}"),
        format!("Dew-{HEX_A}"),
        format!("Uninstall{HEX_A}"),
        format!("Uninstall-{}g", &HEX_A[1..]),
        "Uninstall-".to_string(),
    ] {
        assert!(!is_copy_dir_name(OsStr::new(&bad)), "{bad}");
    }
}

#[test]
fn 清殘留_合格的刪掉() {
    let t = TestEnv::new();
    let a = copy_dir(&t, HEX_A);
    fs::write(a.join(COPY_NAME), b"exe").unwrap();
    let b = copy_dir(&t, HEX_B); // 空的
    // 大小寫不同的檔名也算
    let c = copy_dir(&t, "00000000000000000000000000000000");
    fs::write(c.join("Uninstall.EXE"), b"exe").unwrap();

    let rep = sweep(&t.env, Path::new(NOT_A_COPY));
    assert_eq!(rep.removed.len(), 3, "{rep:?}");
    assert!(rep.skipped.is_empty(), "{rep:?}");
    assert_eq!(fs::read_dir(&t.env.temp_dir).unwrap().count(), 0);
    let _ = b;
}

#[test]
fn 清殘留_名字不對的不碰_連提都不提() {
    let t = TestEnv::new();
    let base = temp(&t);
    let names = [
        format!("Uninstall-{}", HEX_A.to_uppercase()),
        format!("DewTest-{HEX_A}"),
        format!("Uninstall-{HEX_A}x"),
        "Uninstall-abc".to_string(),
        "Other".to_string(),
    ];
    for n in &names {
        fs::create_dir(base.join(n)).unwrap();
        fs::write(base.join(n).join(COPY_NAME), b"exe").unwrap();
    }
    fs::write(base.join("loose.txt"), b"x").unwrap();
    let rep = sweep(&t.env, Path::new(NOT_A_COPY));
    assert!(rep.removed.is_empty() && rep.skipped.is_empty(), "{rep:?}");
    for n in &names {
        assert!(base.join(n).join(COPY_NAME).is_file(), "{n}");
    }
    assert!(base.join("loose.txt").is_file());
}

#[test]
fn 清殘留_裡面有別的東西就整個不碰() {
    let t = TestEnv::new();
    let a = copy_dir(&t, HEX_A);
    fs::write(a.join(COPY_NAME), b"exe").unwrap();
    fs::write(a.join("other.txt"), b"x").unwrap();
    let b = copy_dir(&t, HEX_B);
    fs::write(b.join("other.txt"), b"x").unwrap();
    let c = copy_dir(&t, "11111111111111111111111111111111");
    fs::create_dir(c.join(COPY_NAME)).unwrap(); // 是資料夾

    let rep = sweep(&t.env, Path::new(NOT_A_COPY));
    assert!(rep.removed.is_empty(), "{rep:?}");
    assert_eq!(rep.skipped.len(), 3, "{rep:?}");
    assert!(a.join(COPY_NAME).is_file() && a.join("other.txt").is_file());
    assert!(b.join("other.txt").is_file());
    assert!(c.join(COPY_NAME).is_dir());
}

#[test]
fn 清殘留_名字像的不是資料夾_跳過() {
    let t = TestEnv::new();
    let f = temp(&t).join(format!("Uninstall-{HEX_A}"));
    fs::write(&f, b"x").unwrap();
    let rep = sweep(&t.env, Path::new(NOT_A_COPY));
    assert!(rep.removed.is_empty());
    assert_eq!(rep.skipped.len(), 1, "{rep:?}");
    assert!(f.is_file());
}

#[test]
fn 清殘留_junction_拒絕_外面的東西還在() {
    let t = TestEnv::new();
    let outside = t.root.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join(COPY_NAME), b"keep").unwrap();
    let link = temp(&t).join(format!("Uninstall-{HEX_A}"));
    junction(&link, &outside);

    let rep = sweep(&t.env, Path::new(NOT_A_COPY));
    assert!(rep.removed.is_empty(), "{rep:?}");
    assert_eq!(rep.skipped.len(), 1, "{rep:?}");
    assert_eq!(fs::read(outside.join(COPY_NAME)).unwrap(), b"keep");
    assert!(link.exists());
    fs::remove_dir(&link).unwrap(); // 只刪 junction 本身
    assert!(outside.join(COPY_NAME).is_file());
}

#[test]
fn 清殘留_檔案被佔住_跳過_放掉之後再清就刪掉() {
    let t = TestEnv::new();
    let a = copy_dir(&t, HEX_A);
    let exe = a.join(COPY_NAME);
    fs::write(&exe, b"exe").unwrap();
    {
        // 不共用刪除地開著，模擬還在用。
        use std::os::windows::fs::OpenOptionsExt;
        let _held = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(&exe)
            .unwrap();
        let rep = sweep(&t.env, Path::new(NOT_A_COPY));
        assert!(rep.removed.is_empty(), "{rep:?}");
        assert_eq!(rep.skipped.len(), 1, "{rep:?}");
        assert!(exe.is_file());
    }
    let rep = sweep(&t.env, Path::new(NOT_A_COPY));
    assert_eq!(rep.removed, vec![a.clone()], "{rep:?}");
    assert!(!a.exists());
}

#[test]
fn 清殘留_跳過正在跑的自己_別的照清() {
    let t = TestEnv::new();
    let me = copy_dir(&t, HEX_A);
    fs::write(me.join(COPY_NAME), b"exe").unwrap();
    let other = copy_dir(&t, HEX_B);
    fs::write(other.join(COPY_NAME), b"exe").unwrap();

    let rep = sweep(&t.env, &me.join(COPY_NAME));
    assert_eq!(rep.removed, vec![other.clone()], "{rep:?}");
    assert!(rep.skipped.is_empty(), "自己不該出現在報告裡：{rep:?}");
    assert!(me.join(COPY_NAME).is_file());
    assert!(!other.exists());

    // 名字不是暫存那份的程式（例如安裝檔）不會跳過任何東西。
    let rep = sweep(&t.env, Path::new(NOT_A_COPY));
    assert_eq!(rep.removed, vec![me], "{rep:?}");
}

#[test]
fn 清殘留_暫存資料夾不存在不算錯() {
    let t = TestEnv::new();
    assert!(!t.env.temp_dir.exists());
    let rep = sweep(&t.env, Path::new(NOT_A_COPY));
    assert!(rep.removed.is_empty() && rep.skipped.is_empty());
}

#[test]
fn 是不是暫存那份() {
    let t = TestEnv::new();
    let a = copy_dir(&t, HEX_A);
    fs::write(a.join(COPY_NAME), b"exe").unwrap();
    assert!(is_handed_off_copy(&t.env, &a.join(COPY_NAME)));
    assert!(is_handed_off_copy(&t.env, &a.join("UNINSTALL.exe")));

    // 解除安裝資料夾裡的原檔
    let un = crate::roots::uninstall_dir(&t.env, "0123456789abcdef0123456789abcdef");
    fs::create_dir_all(&un).unwrap();
    assert!(!is_handed_off_copy(&t.env, &un.join(COPY_NAME)));
    // temp_dir 本身、多一層、名字不對、檔名不對
    assert!(!is_handed_off_copy(&t.env, &t.env.temp_dir.join(COPY_NAME)));
    let deeper = a.join(format!("Uninstall-{HEX_B}"));
    fs::create_dir(&deeper).unwrap();
    assert!(!is_handed_off_copy(&t.env, &deeper.join(COPY_NAME)));
    let bad = temp(&t).join(format!("DewTest-{HEX_A}"));
    fs::create_dir(&bad).unwrap();
    assert!(!is_handed_off_copy(&t.env, &bad.join(COPY_NAME)));
    assert!(!is_handed_off_copy(&t.env, &a.join("setup.exe")));
    // 名字對、但上層是別的 temp
    let other = t.root.join("OtherTemp").join(format!("Uninstall-{HEX_A}"));
    fs::create_dir_all(&other).unwrap();
    assert!(!is_handed_off_copy(&t.env, &other.join(COPY_NAME)));
}

fn split(cmd: &[u16]) -> Vec<OsString> {
    let mut n = 0;
    // SAFETY: cmd 以 0 結尾；回傳的陣列用 LocalFree 釋放。
    unsafe {
        let argv = CommandLineToArgvW(PCWSTR(cmd.as_ptr()), &mut n);
        assert!(!argv.is_null());
        let out = (0..n as usize)
            .map(|i| OsString::from_wide((*argv.add(i)).as_wide()))
            .collect();
        let _ = LocalFree(Some(HLOCAL(argv as *mut _)));
        out
    }
}

#[test]
fn 命令列拆得回原樣() {
    let args: Vec<OsString> = [
        r"C:\Users\x\AppData\Local\Installer Cache\abc\uninstall-journal.jsonl",
        r"C:\有 空白\資料夾\",
        r"C:\結尾兩個\\",
        r#"有"引號"的"#,
        r#"反斜線接引號\"這樣"#,
        "",
        "123",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    let program = OsStr::new(r"C:\Users\x\AppData\Local\Temp\Uninstall-abc\uninstall.exe");
    let got = split(&command_line(program, &args));
    assert_eq!(got[0], program);
    assert_eq!(&got[1..], &args[..]);
}

#[test]
fn 等原檔_參數不對() {
    assert!(matches!(
        wait_for_parent("abc"),
        Err(SelfDeleteError::BadParent(_))
    ));
    assert!(matches!(
        wait_for_parent("0"),
        Err(SelfDeleteError::BadParent(_))
    ));
    assert!(matches!(
        wait_for_parent("-1"),
        Err(SelfDeleteError::BadParent(_))
    ));
    // 自己的行程不行（不然會自己等自己 60 秒）
    let mut h = HANDLE::default();
    // SAFETY: 複製自己的行程 handle，只要 SYNCHRONIZE 和查基本資訊。
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            GetCurrentProcess(),
            GetCurrentProcess(),
            &mut h,
            PROCESS_SYNCHRONIZE.0 | PROCESS_QUERY_LIMITED_INFORMATION.0,
            false,
            DUPLICATE_HANDLE_OPTIONS(0),
        )
        .unwrap();
    }
    let v = (h.0 as usize).to_string();
    assert!(matches!(
        wait_for_parent(&v),
        Err(SelfDeleteError::BadParent(_))
    ));
    // SAFETY: 被拒絕時 wait_for_parent 不會關它，這裡自己關。
    unsafe {
        let _ = windows::Win32::Foundation::CloseHandle(h);
    }
}

#[test]
fn 等原檔_真的等到結束() {
    let child = Command::new("cmd")
        .args(["/C", "exit", "0"])
        .spawn()
        .unwrap();
    let mut h = HANDLE::default();
    // SAFETY: 複製子行程的 handle 給 wait_for_parent 用（它會關掉自己那份）。
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            HANDLE(child.as_raw_handle()),
            GetCurrentProcess(),
            &mut h,
            PROCESS_SYNCHRONIZE.0 | PROCESS_QUERY_LIMITED_INFORMATION.0,
            false,
            DUPLICATE_HANDLE_OPTIONS(0),
        )
        .unwrap();
    }
    wait_for_parent(&(h.0 as usize).to_string()).unwrap();
    let mut child = child;
    assert!(child.try_wait().unwrap().is_some());
}

#[test]
fn 交棒_日誌不是絕對路徑_什麼都不建() {
    let t = TestEnv::new();
    let r = hand_off(&t.env, Path::new("nope.exe"), Path::new("j.jsonl"), &[]);
    assert!(matches!(r, Err(SelfDeleteError::Prepare(_))));
    assert!(!t.env.temp_dir.exists());
}

#[test]
fn 交棒_複製失敗_剛建的資料夾收掉() {
    let t = TestEnv::new();
    let journal = t.root.join("j.jsonl");
    let r = hand_off(&t.env, &t.root.join("不存在.exe"), &journal, &[]);
    assert!(matches!(r, Err(SelfDeleteError::Prepare(_))), "{r:?}");
    assert_eq!(fs::read_dir(&t.env.temp_dir).unwrap().count(), 0);
}

#[test]
fn 交棒_啟動失敗_剛建的東西收掉() {
    let t = TestEnv::new();
    // 不是 exe 的檔案：複製得了，啟動不了。
    let fake = t.root.join("fake.exe");
    fs::write(&fake, b"not an exe").unwrap();
    let r = hand_off(&t.env, &fake, &t.root.join("j.jsonl"), &[]);
    assert!(matches!(r, Err(SelfDeleteError::Launch(_))), "{r:?}");
    assert_eq!(fs::read_dir(&t.env.temp_dir).unwrap().count(), 0);
}

// 任務單 097：整台電腦範圍的解除安裝程式把自己改名搬走。

const APP_ID: &str = "0123456789abcdef0123456789abcdef";

/// 測試啟動的行程。離開範圍時結束它。
struct Running(std::process::Child);

impl Running {
    /// 把 `ping.exe` 複製到 `exe` 並執行，模擬正在執行的解除安裝程式。
    fn start(exe: &Path) -> Running {
        let system = std::env::var_os("SystemRoot").unwrap();
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::copy(Path::new(&system).join("System32").join("ping.exe"), exe).unwrap();
        let child = Command::new(exe)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        Running(child)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn udir(env: &Env) -> PathBuf {
    crate::roots::uninstall_dir(env, APP_ID)
}

fn trash(env: &Env) -> PathBuf {
    env.data_dir.join(TRASH_DIR_NAME)
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect()
}

#[test]
fn 正在執行的程式搬得走_原資料夾刪得掉() {
    let t = TestEnv::new();
    let exe = udir(&t.env_all_users).join(COPY_NAME);
    let mut running = Running::start(&exe);
    let moved = move_away(&t.env_all_users, &exe).unwrap();
    assert!(running.0.try_wait().unwrap().is_none(), "行程要還在執行");
    assert!(!exe.exists());
    assert_eq!(moved.from, exe);
    assert_eq!(
        entries(&trash(&t.env_all_users)),
        std::slice::from_ref(&moved.to)
    );
    assert!(is_trash_name(moved.to.file_name().unwrap()));
    fs::remove_dir(udir(&t.env_all_users)).unwrap();
}

#[test]
fn 搬走後放回原位() {
    let t = TestEnv::new();
    let exe = udir(&t.env_all_users).join(COPY_NAME);
    let _running = Running::start(&exe);
    let original = fs::read(&exe).unwrap();
    let moved = move_away(&t.env_all_users, &exe).unwrap();
    put_back(&moved).unwrap();
    assert_eq!(fs::read(&exe).unwrap(), original);
    assert!(!trash(&t.env_all_users).exists());
}

#[test]
fn 放回時原位已有檔案_不覆蓋() {
    let t = TestEnv::new();
    let exe = udir(&t.env_all_users).join(COPY_NAME);
    let _running = Running::start(&exe);
    let moved = move_away(&t.env_all_users, &exe).unwrap();
    fs::write(&exe, b"other").unwrap();
    assert!(put_back(&moved).is_err());
    assert_eq!(fs::read(&exe).unwrap(), b"other");
    assert!(moved.to.is_file());
}

#[test]
fn 暫存資料夾是重新導向點_不搬() {
    let t = TestEnv::new();
    let exe = udir(&t.env_all_users).join(COPY_NAME);
    let _running = Running::start(&exe);
    let outside = t.root.join("outside");
    fs::create_dir(&outside).unwrap();
    let link = trash(&t.env_all_users);
    junction(&link, &outside);
    assert!(move_away(&t.env_all_users, &exe).is_err());
    assert!(exe.is_file());
    assert!(entries(&outside).is_empty());
    fs::remove_dir(&link).unwrap(); // 只刪 junction 本身
}

/// 重新開機時要刪除或改名的清單（只讀取，不寫入 HKLM）。沒有這個值時是空字串。
fn pending_renames() -> String {
    let value = crate::ops::registry::read_value(
        RegRoot::Hklm,
        r"SYSTEM\CurrentControlSet\Control\Session Manager",
        "PendingFileRenameOperations",
    )
    .unwrap();
    let units: Vec<u16> = value
        .map(|v| v.data)
        .unwrap_or_default()
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units).to_ascii_lowercase()
}

#[test]
fn 測試環境不登記重新開機刪除() {
    let t = TestEnv::new();
    let exe = udir(&t.env_all_users).join(COPY_NAME);
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    fs::write(&exe, b"exe").unwrap();
    let moved = move_away(&t.env_all_users, &exe).unwrap();
    // 測試根目錄的最後一段是隨機名稱。
    let mark = t
        .root
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_ascii_lowercase();
    assert!(!pending_renames().contains(&mark));
    delete_on_reboot(&t.env_all_users, &moved).unwrap();
    assert!(!pending_renames().contains(&mark));
    assert!(moved.to.is_file());
}

/// 暫存資料夾裡放一個名稱符合規則的檔案。
fn trash_file(env: &Env, hex: &str) -> PathBuf {
    fs::create_dir_all(trash(env)).unwrap();
    let p = trash(env).join(format!("{hex}.exe"));
    fs::write(&p, b"exe").unwrap();
    p
}

#[test]
fn 清除暫存資料夾_只刪符合名稱的() {
    let t = TestEnv::new();
    let a = trash_file(&t.env_all_users, HEX_A);
    let keep = trash(&t.env_all_users).join("keep.txt");
    fs::write(&keep, b"x").unwrap();
    let upper = trash_file(&t.env_all_users, &HEX_B.to_uppercase());
    let rep = sweep_trash(&t.env_all_users);
    assert_eq!(rep.removed, std::slice::from_ref(&a), "{rep:?}");
    assert!(rep.skipped.is_empty(), "{rep:?}");
    assert!(!a.exists());
    assert!(keep.is_file() && upper.is_file());
}

#[test]
fn 清除暫存資料夾_空了就刪() {
    let t = TestEnv::new();
    let a = trash_file(&t.env_all_users, HEX_A);
    let rep = sweep_trash(&t.env_all_users);
    assert_eq!(rep.removed, std::slice::from_ref(&a), "{rep:?}");
    assert!(!a.exists());
    assert!(!trash(&t.env_all_users).exists());
}

#[test]
fn 清除暫存資料夾_正在執行的留著() {
    let t = TestEnv::new();
    let exe = trash(&t.env_all_users).join(format!("{HEX_A}.exe"));
    let _running = Running::start(&exe);
    let rep = sweep_trash(&t.env_all_users);
    assert!(rep.removed.is_empty(), "{rep:?}");
    assert_eq!(rep.skipped.len(), 1, "{rep:?}");
    assert_eq!(rep.skipped[0].0, exe);
    assert!(exe.is_file());
}

#[test]
fn 清除暫存資料夾_是重新導向點_不進去() {
    let t = TestEnv::new();
    let outside = t.root.join("outside");
    fs::create_dir(&outside).unwrap();
    let file = outside.join(format!("{HEX_A}.exe"));
    fs::write(&file, b"keep").unwrap();
    fs::create_dir_all(&t.env_all_users.data_dir).unwrap();
    let link = trash(&t.env_all_users);
    junction(&link, &outside);
    let rep = sweep_trash(&t.env_all_users);
    assert!(rep.removed.is_empty(), "{rep:?}");
    assert_eq!(rep.skipped.len(), 1, "{rep:?}");
    assert_eq!(fs::read(&file).unwrap(), b"keep");
    assert!(link.exists());
    fs::remove_dir(&link).unwrap(); // 只刪 junction 本身
}

#[test]
fn 清除暫存資料夾_目前使用者範圍也處理() {
    let t = TestEnv::new();
    let a = trash_file(&t.env, HEX_A);
    let keep = trash(&t.env).join("keep.txt");
    fs::write(&keep, b"x").unwrap();
    let rep = sweep_trash(&t.env);
    assert_eq!(rep.removed, std::slice::from_ref(&a), "{rep:?}");
    assert!(rep.skipped.is_empty(), "{rep:?}");
    assert!(!a.exists());
    assert!(keep.is_file());
}
