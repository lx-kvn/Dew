use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

/// 測試自己的暫存資料夾，結束時刪掉。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "DewScanTest-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    /// 建一個檔案（含上層資料夾），內容是 `size` 個位元組。
    fn file(&self, rel: &str, size: usize) {
        let p = self.0.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![1u8; size]).unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 在暫存資料夾底下建名叫 `name` 的來源資料夾。
fn source(t: &TempDir, name: &str) -> PathBuf {
    let p = t.0.join(name);
    fs::create_dir_all(&p).unwrap();
    p
}

fn notepad() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").expect("有 SystemRoot"))
        .join("System32")
        .join("notepad.exe")
}

#[test]
fn scan_lists_files_sorted_with_slash_paths() {
    let t = TempDir::new();
    let src = source(&t, "App");
    for (rel, n) in [
        ("b.txt", 5),
        ("sub/z.EXE", 10),
        ("a.exe", 20),
        ("sub/deep/c.bin", 7),
    ] {
        let p = src.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![0u8; n]).unwrap();
    }
    let s = scan(&src).unwrap();
    let paths: Vec<&str> = s.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["a.exe", "b.txt", "sub/deep/c.bin", "sub/z.EXE"]);
    assert_eq!(s.total_bytes, 42);
    assert_eq!(s.exes, ["a.exe", "sub/z.EXE"]);
}

#[test]
fn scan_empty_folder() {
    let t = TempDir::new();
    let src = source(&t, "Empty");
    let s = scan(&src).unwrap();
    assert!(s.files.is_empty());
    assert_eq!(s.total_bytes, 0);
    assert_eq!(s.guess_main(), None);
}

#[test]
fn scan_missing_folder_is_error() {
    let t = TempDir::new();
    assert!(matches!(
        scan(&t.0.join("不存在")),
        Err(BuildError::ReadSource { .. })
    ));
}

#[test]
fn scan_reports_junction() {
    let t = TempDir::new();
    let src = source(&t, "App");
    t.file("App/a.exe", 1);
    t.file("Other/x.txt", 1);
    let link = src.join("link");
    let ok = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(&link)
        .arg(t.0.join("Other"))
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("建不起 junction，跳過");
        return;
    }
    match scan(&src) {
        Err(BuildError::Link { path }) => assert_eq!(path, "link"),
        other => panic!("應該回報 link：{other:?}"),
    }
    // 移除連結本身，不動目標。
    fs::remove_dir(&link).unwrap();
}

#[test]
fn guess_main_prefers_non_helper_over_bigger_setup() {
    let t = TempDir::new();
    let src = source(&t, "Foo");
    t.file("Foo/unins000.exe", 9000);
    t.file("Foo/app.exe", 10);
    assert_eq!(scan(&src).unwrap().guess_main(), Some("app.exe"));
}

#[test]
fn guess_main_prefers_folder_name_match() {
    let t = TempDir::new();
    let src = source(&t, "Haze");
    t.file("Haze/big.exe", 9000);
    t.file("Haze/haze.exe", 10);
    assert_eq!(scan(&src).unwrap().guess_main(), Some("haze.exe"));
}

#[test]
fn guess_main_prefers_top_level_then_size() {
    let t = TempDir::new();
    let src = source(&t, "Zed");
    t.file("Zed/bin/huge.exe", 9000);
    t.file("Zed/small.exe", 10);
    t.file("Zed/medium.exe", 100);
    assert_eq!(scan(&src).unwrap().guess_main(), Some("medium.exe"));
}

#[test]
fn guess_main_still_picks_helper_when_only_choice() {
    let t = TempDir::new();
    let src = source(&t, "Foo");
    t.file("Foo/Setup.exe", 10);
    assert_eq!(scan(&src).unwrap().guess_main(), Some("Setup.exe"));
}

#[test]
fn guess_name_falls_back_to_file_stem() {
    let t = TempDir::new();
    let src = source(&t, "Foo");
    t.file("Foo/MyTool.exe", 10); // 不是真的 exe，沒有版本資訊
    let s = scan(&src).unwrap();
    assert_eq!(s.guess_name("MyTool.exe"), "MyTool");
    assert_eq!(s.guess_version("MyTool.exe"), None);
}

#[test]
fn version_info_read_from_system_exe_is_trimmed() {
    let exe = notepad();
    let name = exe_product_name(&exe).expect("notepad 有 ProductName");
    let ver = exe_version(&exe).expect("notepad 有版本");
    for s in [&name, &ver] {
        assert!(!s.is_empty());
        assert_eq!(s.as_str(), s.trim());
    }
    assert!(ver.chars().next().unwrap().is_ascii_digit(), "版本：{ver}");
}

#[test]
fn guess_name_and_version_use_exe_info() {
    let t = TempDir::new();
    let src = source(&t, "Foo");
    fs::copy(notepad(), src.join("notepad.exe")).unwrap();
    let s = scan(&src).unwrap();
    assert_eq!(s.guess_main(), Some("notepad.exe"));
    let copy = src.join("notepad.exe");
    let name = s.guess_name("notepad.exe");
    assert_eq!(Some(name.clone()), exe_product_name(&copy));
    assert_eq!(name, name.trim());
    let ver = s.guess_version("notepad.exe");
    assert_eq!(ver, exe_version(&copy));
    assert!(ver.is_some());
}

#[test]
fn default_output_name_strips_bad_chars() {
    assert_eq!(default_output_name("Haze", "0.2.0"), "Haze-0.2.0-setup.exe");
    assert_eq!(
        default_output_name(" A/B:C*D? ", " 1<2>|\"3\n "),
        "ABCD-123-setup.exe"
    );
}

#[test]
fn 預設安裝檔名_名稱的空白和中文照留() {
    assert_eq!(
        default_output_name("DewTest Upgrade", "1.1"),
        "DewTest Upgrade-1.1-setup.exe"
    );
    assert_eq!(default_output_name("霧測試", "1.0"), "霧測試-1.0-setup.exe");
}

#[test]
fn 預設安裝檔名_名稱或版本是空的就省略那一段() {
    assert_eq!(default_output_name("Haze", ""), "Haze-setup.exe");
    assert_eq!(default_output_name("Haze", "   "), "Haze-setup.exe");
    assert_eq!(default_output_name("", "1.0"), "1.0-setup.exe");
    assert_eq!(default_output_name("<>?", "1.0"), "1.0-setup.exe");
    assert_eq!(default_output_name("", ""), "setup.exe");
}

/// Haze 0.2.0 在 repo 上一層的 `../實驗/測試資料/haze-0.2.0`；不存在就跳過。
#[test]
#[ignore = "需要 ../實驗/測試資料/haze-0.2.0"]
fn haze_guesses() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../實驗/測試資料/haze-0.2.0");
    if !src.is_dir() {
        eprintln!("找不到 Haze 測試資料，跳過");
        return;
    }
    let s = scan(&src).unwrap();
    let main = s.guess_main().expect("有主程式");
    assert_eq!(main, "Haze.exe");
    assert_eq!(s.guess_name(main), "Haze");
    assert_eq!(s.guess_version(main).as_deref(), Some("0.2.0"));
}
