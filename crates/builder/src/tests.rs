use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

/// 測試自己的暫存資料夾，結束時刪掉。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "DewBuilderTest-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 測試程式自己當空殼（它是真的 exe，沒有負載）。
fn stub() -> Stub {
    Stub::File(std::env::current_exe().unwrap())
}

/// 在 `root` 底下建來源資料夾，回傳路徑。
fn make_source(root: &Path) -> PathBuf {
    let src = root.join("src");
    fs::create_dir_all(src.join("data/sub")).unwrap();
    fs::write(src.join("app.exe"), b"fake exe bytes").unwrap();
    fs::write(src.join("data/a.txt"), b"hello").unwrap();
    fs::write(src.join("data/sub/b.bin"), vec![7u8; 3_000_000]).unwrap();
    src
}

fn plan(src: &Path) -> Plan {
    Plan {
        source: src.to_path_buf(),
        app_id: "0123456789abcdef0123456789abcdef".into(),
        app_name: "DewTest".into(),
        app_version: "1.0".into(),
        publisher: "Test".into(),
        copyright: String::new(),
        folder_name: "DewTest".into(),
        conflict_folder_name: None,
        main_exe: "app.exe".into(),
        path_exe: None,
        desktop_shortcut: false,
        file_types: Vec::new(),
        icon: IconSource::None,
        round_icon: false,
        aspect: Aspect::Standard,
        background: None,
        background_dark: None,
        uninstall_background: UninstallBackground::Same,
        arrow: ArrowSource::Builtin,
        scope_default: InstallScope::User,
        scope_locked: false,
    }
}

fn no_progress() -> impl FnMut(Progress) {
    |_| {}
}

#[test]
fn 打包後讀得回來() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("out").join("setup.exe");
    fs::create_dir_all(out.parent().unwrap()).unwrap();

    let mut last = None;
    let mut calls = 0;
    let summary = build(&plan(&src), &stub(), &out, &mut |p| {
        calls += 1;
        if let Some(prev) = last {
            assert!(p.done_bytes >= prev, "進度只增不減");
        }
        last = Some(p.done_bytes);
        assert!(p.done_bytes <= p.total_bytes);
    })
    .unwrap();

    assert_eq!(summary.file_count, 3);
    assert_eq!(summary.output_size, fs::metadata(&out).unwrap().len());
    assert_eq!(summary.icon_png_len, None);
    assert!(calls >= 4, "大檔案要多次回報，實際 {calls} 次");
    assert_eq!(last, Some((14 + 5 + 3_000_000) * 2), "最後回報到滿");
    assert!(!out.with_file_name("setup.exe.dew-tmp").exists());

    let p = payload::open(&out).unwrap().expect("要有負載");
    let m = p.manifest();
    assert_eq!(m.app_name, "DewTest");
    assert_eq!(m.main_exe, "app.exe");
    let paths: Vec<_> = m.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["app.exe", "data/a.txt", "data/sub/b.bin"]);
    assert_eq!(m.files[1].crc32, crc32fast::hash(b"hello"));

    let mut fr = p.files().unwrap();
    let mut got = Vec::new();
    while let Some(next) = fr.next_file() {
        let (entry, mut r) = next.unwrap(); // 讀完會核對大小和 CRC
        let mut d = Vec::new();
        r.read_to_end(&mut d).unwrap();
        got.push((entry.path.clone(), d));
    }
    assert_eq!(got.len(), 3);
    assert_eq!(got[0].1, b"fake exe bytes");
    assert_eq!(got[1].1, b"hello");
    assert_eq!(got[2].1, vec![7u8; 3_000_000]);
}

#[test]
fn 內嵌和檔案打包的結果相同() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let exe = std::env::current_exe().unwrap();
    // `Embedded` 需要靜態資料。測試結束時行程就結束，所以刻意不回收這塊記憶體。
    let bytes: &'static [u8] = Box::leak(fs::read(&exe).unwrap().into_boxed_slice());

    let embedded = t.0.join("embedded.exe");
    let from_file = t.0.join("file.exe");
    build(
        &plan(&src),
        &Stub::Embedded(bytes),
        &embedded,
        &mut no_progress(),
    )
    .unwrap();
    build(
        &plan(&src),
        &Stub::File(exe),
        &from_file,
        &mut no_progress(),
    )
    .unwrap();

    // 不用 `assert_eq!`，失敗時才不會把整個檔案印出來。
    assert!(fs::read(&embedded).unwrap() == fs::read(&from_file).unwrap());
}

#[test]
fn 輸出在來源裡面就拒絕() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = src.join("data").join("setup.exe");
    let err = build(&plan(&src), &stub(), &out, &mut no_progress()).unwrap_err();
    assert!(
        matches!(err, BuildError::OutputInsideSource { .. }),
        "{err}"
    );
    assert!(!out.exists());
    assert!(!out.with_file_name("setup.exe.dew-tmp").exists());
    // 用 `..` 繞回來源裡面也要擋。
    let sneaky = src.join("data").join("..").join("setup2.exe");
    let err = build(&plan(&src), &stub(), &sneaky, &mut no_progress()).unwrap_err();
    assert!(
        matches!(err, BuildError::OutputInsideSource { .. }),
        "{err}"
    );
}

#[test]
fn 清單不合格就什麼都不建() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    p.main_exe = "nope.exe".into();
    let err = build(&p, &stub(), &out, &mut no_progress()).unwrap_err();
    assert!(matches!(err, BuildError::Manifest(_)), "{err}");
    assert!(!out.exists());
    assert!(!out.with_file_name("setup.exe.dew-tmp").exists());
}

#[test]
fn path_exe_寫進負載() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    fs::create_dir_all(src.join("tools")).unwrap();
    fs::write(src.join("tools/cli.exe"), b"cli").unwrap();
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    p.path_exe = Some("tools/cli.exe".into());
    build(&p, &stub(), &out, &mut no_progress()).unwrap();
    let opened = payload::open(&out).unwrap().expect("要有負載");
    assert_eq!(opened.manifest().path_exe.as_deref(), Some("tools/cli.exe"));
}

#[test]
fn desktop_shortcut_寫進負載() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    p.desktop_shortcut = true;
    build(&p, &stub(), &out, &mut no_progress()).unwrap();
    let opened = payload::open(&out).unwrap().expect("要有負載");
    assert!(opened.manifest().desktop_shortcut);
}

#[test]
fn file_types_寫進負載() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    p.file_types = vec![
        payload::FileType {
            ext: "haze".into(),
            name: Some("Haze 專案".into()),
        },
        payload::FileType {
            ext: "hzt".into(),
            name: None,
        },
    ];
    build(&p, &stub(), &out, &mut no_progress()).unwrap();
    let opened = payload::open(&out).unwrap().expect("要有負載");
    assert_eq!(opened.manifest().file_types, p.file_types);
}

#[test]
fn path_exe_不存在就什麼都不建() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    p.path_exe = Some("tools/cli.exe".into());
    let err = build(&p, &stub(), &out, &mut no_progress()).unwrap_err();
    assert!(
        matches!(&err, BuildError::PathExeNotFound { path } if path == "tools/cli.exe"),
        "{err}"
    );
    assert!(!out.exists());
    assert!(!out.with_file_name("setup.exe.dew-tmp").exists());
}

#[test]
fn 失敗時不動原本的輸出檔() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    fs::write(&out, b"old output").unwrap();
    let mut p = plan(&src);
    p.app_id = "bad".into();
    build(&p, &stub(), &out, &mut no_progress()).unwrap_err();
    assert_eq!(fs::read(&out).unwrap(), b"old output");

    // 空殼讀不到也一樣。
    let err = build(
        &plan(&src),
        &Stub::File(t.0.join("no-such-stub.exe")),
        &out,
        &mut no_progress(),
    )
    .unwrap_err();
    assert!(matches!(err, BuildError::ReadStub { .. }), "{err}");
    assert_eq!(fs::read(&out).unwrap(), b"old output");
    assert!(!out.with_file_name("setup.exe.dew-tmp").exists());
}

#[test]
fn 成功時蓋掉舊的輸出檔() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    fs::write(&out, b"old output").unwrap();
    build(&plan(&src), &stub(), &out, &mut no_progress()).unwrap();
    assert!(payload::open(&out).unwrap().is_some());
}

#[test]
fn 指定_png_圖示會放進清單() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    // 要是真的 PNG：打包時會縮成各種尺寸寫進資源。
    let png = png_with_alpha(256, 256);
    let png_path = t.0.join("icon.png");
    fs::write(&png_path, &png).unwrap();
    let mut p = plan(&src);
    p.icon = IconSource::Png(png_path);
    let s = build(&p, &stub(), &out, &mut no_progress()).unwrap();
    assert_eq!(s.icon_png_len, Some(png.len()));
    let opened = payload::open(&out).unwrap().unwrap();
    assert_eq!(opened.manifest().icon_png.as_deref(), Some(&png[..]));
}

#[test]
fn 安裝資料夾名從程式名稱取() {
    let f = |n: &str| folder_from_name(n);
    assert_eq!(f("Haze").as_deref(), Some("Haze"));
    assert_eq!(f("DewTest Haze").as_deref(), Some("DewTest Haze"));
    assert_eq!(f("  My App.  ").as_deref(), Some("My App"));
    assert_eq!(f("A/B: C?").as_deref(), Some("AB C"));
    assert_eq!(f("霧 Haze").as_deref(), Some("Haze"));
    assert_eq!(f("霧").as_deref(), None);
    assert_eq!(f("...").as_deref(), None);
    assert_eq!(f("con").as_deref(), None);
    assert_eq!(f("COM1.txt").as_deref(), None);
    assert_eq!(f("Console").as_deref(), Some("Console"));
}

fn png_with_alpha(w: u32, h: u32) -> Vec<u8> {
    icon::encode_png(&icon::Rgba {
        w,
        h,
        px: [200, 100, 50, 255].repeat((w * h) as usize),
    })
    .unwrap()
}

#[test]
fn 套圓角後清單裡是_256_的圓角圖() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let png_path = t.0.join("icon.png");
    fs::write(&png_path, png_with_alpha(64, 64)).unwrap();
    let mut p = plan(&src);
    p.icon = IconSource::Png(png_path.clone());
    p.round_icon = true;
    let s = build(&p, &stub(), &out, &mut no_progress()).unwrap();
    let opened = payload::open(&out).unwrap().unwrap();
    let png = opened.manifest().icon_png.clone().unwrap();
    assert_eq!(s.icon_png_len, Some(png.len()));
    let img = icon::decode_png(&png).unwrap();
    assert_eq!((img.w, img.h), (256, 256));
    assert_eq!(img.px[3], 0, "角落透明");
    assert_eq!(
        img.px[((128 * 256 + 128) * 4 + 3) as usize],
        255,
        "中央不透明"
    );

    // 不套圓角時原檔照放，不重新編碼
    p.round_icon = false;
    build(&p, &stub(), &out, &mut no_progress()).unwrap();
    let opened = payload::open(&out).unwrap().unwrap();
    assert_eq!(
        opened.manifest().icon_png,
        Some(fs::read(&png_path).unwrap())
    );
}

#[test]
fn 圖示讀不懂就套不了圓角() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let mut png = payload::PNG_SIGNATURE.to_vec();
    png.extend_from_slice(&[0u8; 32]);
    let png_path = t.0.join("icon.png");
    fs::write(&png_path, &png).unwrap();
    let mut p = plan(&src);
    p.icon = IconSource::Png(png_path);
    p.round_icon = true;
    let err = build(&p, &stub(), &out, &mut no_progress()).unwrap_err();
    assert!(matches!(err, BuildError::RoundIcon(_)), "{err}");
    assert!(!out.exists());
    assert!(!out.with_file_name("setup.exe.dew-tmp").exists());
}

#[test]
fn icon_png_沒圖示回_none() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    assert_eq!(
        icon_png(&src, "app.exe", &IconSource::None, true).unwrap(),
        None
    );
}

#[test]
fn icon_png_套圓角回_256_的圖_不套就原檔() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let png = png_with_alpha(64, 64);
    let png_path = t.0.join("icon.png");
    fs::write(&png_path, &png).unwrap();
    let source = IconSource::Png(png_path);
    let rounded = icon_png(&src, "app.exe", &source, true).unwrap().unwrap();
    let img = icon::decode_png(&rounded).unwrap();
    assert_eq!((img.w, img.h), (256, 256));
    assert_eq!(
        icon_png(&src, "app.exe", &source, false).unwrap(),
        Some(png)
    );
}

// ---- 圖示和版本資訊（任務單 043）----

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::LibraryLoader::{
    FindResourceW, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW,
};
use windows::core::{HSTRING, PCWSTR};

/// 讀 exe 版本資訊裡的一個字串；沒有就回 `None`。
fn version_string(exe: &Path, key: &str) -> Option<String> {
    let path = HSTRING::from(exe.as_os_str());
    // SAFETY: 全部是版本資訊 API；buf 活到函式結束，查到的指標只在 buf 活著時讀，
    // 長度用 VerQueryValueW 回報的字元數。
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        assert!(size > 0, "讀不到版本資訊");
        let mut buf = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, buf.as_mut_ptr().cast()).unwrap();
        let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
        let sub = HSTRING::from(format!("\\StringFileInfo\\000004B0\\{key}"));
        if !VerQueryValueW(buf.as_ptr().cast(), &sub, &mut p, &mut n).as_bool() || n == 0 {
            return None;
        }
        let s = std::slice::from_raw_parts(p.cast::<u16>(), n as usize);
        Some(String::from_utf16_lossy(s.strip_suffix(&[0]).unwrap_or(s)))
    }
}

/// exe 裡有沒有 `RT_GROUP_ICON` 1。
fn has_group_icon(exe: &Path) -> bool {
    let path = HSTRING::from(exe.as_os_str());
    // SAFETY: 只當資料檔載入、找資源、釋放；module 在 FreeLibrary 前不離開這個區塊。
    unsafe {
        let module: HMODULE = LoadLibraryExW(
            &path,
            None,
            LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        )
        .unwrap();
        // 14 = RT_GROUP_ICON，1 是資源編號（整數資源的寫法）。
        let found = !FindResourceW(
            Some(module),
            PCWSTR(std::ptr::without_provenance(1)),
            PCWSTR(std::ptr::without_provenance(14)),
        )
        .is_invalid();
        let _ = FreeLibrary(module);
        found
    }
}

fn check_payload_ok(out: &Path) {
    let p = payload::open(out).unwrap().expect("要有負載");
    assert!(
        p.stub_len()
            > fs::metadata(std::env::current_exe().unwrap())
                .unwrap()
                .len(),
        "資源讓空殼變大"
    );
    let mut fr = p.files().unwrap();
    let mut n = 0;
    while let Some(next) = fr.next_file() {
        let (_, mut r) = next.unwrap(); // 讀完會核對 CRC
        io::copy(&mut r, &mut io::sink()).unwrap();
        n += 1;
    }
    assert_eq!(n, 3);
}

#[test]
fn 有圖示時安裝檔帶圖示和版本資訊() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let png_path = t.0.join("icon.png");
    fs::write(&png_path, png_with_alpha(256, 256)).unwrap();
    let mut p = plan(&src);
    p.icon = IconSource::Png(png_path);
    p.app_version = "0.2.0".into();
    p.publisher = "DewTest Studio".into();
    build(&p, &stub(), &out, &mut no_progress()).unwrap();

    assert_eq!(
        version_string(&out, "FileDescription").as_deref(),
        Some("DewTest Setup")
    );
    assert_eq!(
        version_string(&out, "ProductName").as_deref(),
        Some("DewTest")
    );
    assert_eq!(
        version_string(&out, "ProductVersion").as_deref(),
        Some("0.2.0")
    );
    assert_eq!(
        version_string(&out, "FileVersion").as_deref(),
        Some("0.2.0")
    );
    assert_eq!(
        version_string(&out, "CompanyName").as_deref(),
        Some("DewTest Studio")
    );
    let year = crate::current_year();
    assert_eq!(
        version_string(&out, "LegalCopyright"),
        Some(format!("© {year} DewTest Studio"))
    );
    assert!(has_group_icon(&out));
    check_payload_ok(&out);
}

#[test]
fn 沒有圖示時只有版本資訊() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    build(&plan(&src), &stub(), &out, &mut no_progress()).unwrap();
    assert_eq!(
        version_string(&out, "FileDescription").as_deref(),
        Some("DewTest Setup")
    );
    assert!(!has_group_icon(&out));
    check_payload_ok(&out);
}

#[test]
fn 發行者是空的就沒有_companyname() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    p.publisher = String::new();
    build(&p, &stub(), &out, &mut no_progress()).unwrap();
    assert_eq!(version_string(&out, "CompanyName"), None);
    assert_eq!(version_string(&out, "LegalCopyright"), None);
    assert!(version_string(&out, "ProductName").is_some());
}

#[test]
fn 有寫著作權就照寫() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    p.copyright = "  © 2024–2026 DewTest 工作室 ".into();
    build(&p, &stub(), &out, &mut no_progress()).unwrap();
    assert_eq!(
        version_string(&out, "LegalCopyright").as_deref(),
        Some("© 2024–2026 DewTest 工作室")
    );
}

#[test]
fn 著作權自動填() {
    assert_eq!(crate::copyright_or_auto("", "Lai", 2026), "© 2026 Lai");
    assert_eq!(crate::copyright_or_auto(" ", " Lai ", 2026), "© 2026 Lai");
    assert_eq!(
        crate::copyright_or_auto("自己寫的", "Lai", 2026),
        "自己寫的"
    );
    assert_eq!(crate::copyright_or_auto("", "", 2026), "");
}

#[test]
fn 天數換年份() {
    assert_eq!(crate::year_from_days(0), 1970);
    assert_eq!(crate::year_from_days(364), 1970);
    assert_eq!(crate::year_from_days(365), 1971);
    // 2000-02-29、2026-12-14、2026-12-31、2027-01-01
    assert_eq!(crate::year_from_days(11_016), 2000);
    assert_eq!(crate::year_from_days(20_801), 2026);
    assert_eq!(crate::year_from_days(20_818), 2026);
    assert_eq!(crate::year_from_days(20_819), 2027);
    assert!(crate::current_year() >= 2026);
}

#[test]
fn 版本字串轉數字() {
    assert_eq!(res::numeric("0.2.0"), [0, 2, 0, 0]);
    assert_eq!(res::numeric("1.2.3.4.5"), [1, 2, 3, 4]);
    assert_eq!(res::numeric("1.0-beta"), [1, 0, 0, 0]);
    assert_eq!(res::numeric("v2"), [0, 0, 0, 0]);
    assert_eq!(res::numeric("1.70000.3"), [1, 0, 0, 0]);
}

#[test]
fn 撞名時的名稱帶進清單() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    p.conflict_folder_name = Some("DewTest Alternative".into());
    build(&p, &stub(), &out, &mut no_progress()).unwrap();
    let opened = payload::open(&out).unwrap().unwrap();
    assert_eq!(
        opened.manifest().conflict_folder_name.as_deref(),
        Some("DewTest Alternative")
    );
    assert_eq!(
        opened.manifest().conflict_folder_name_or_default(),
        "DewTest Alternative"
    );

    let out2 = t.0.join("setup2.exe");
    build(&plan(&src), &stub(), &out2, &mut no_progress()).unwrap();
    let opened = payload::open(&out2).unwrap().unwrap();
    assert_eq!(opened.manifest().conflict_folder_name, None);
    assert_eq!(
        opened.manifest().conflict_folder_name_or_default(),
        "DewTest 2"
    );
}

#[test]
fn 版本號比得出新舊() {
    for v in ["1.2.0", "1.2.0-beta"] {
        assert!(version_is_comparable(v), "{v:?}");
    }
}

#[test]
fn 版本號比不出新舊() {
    for v in ["v1.2", "2024 Spring"] {
        assert!(!version_is_comparable(v), "{v:?}");
    }
}

#[test]
fn 版本號空的不算比不出() {
    for v in ["", "  "] {
        assert!(version_is_comparable(v), "{v:?}");
    }
}

#[test]
fn 版本資訊的長度欄位等於實際長度() {
    let v = res::version_info(&res::ExeInfo {
        description: "DewTest Setup".into(),
        product_name: "DewTest".into(),
        version: "1.2.3".into(),
        publisher: "x".into(),
        copyright: "© 2026 x".into(),
    });
    assert_eq!(u16::from_le_bytes([v[0], v[1]]) as usize, v.len());
}

#[test]
fn 從名稱取資料夾_保留名稱() {
    assert_eq!(folder_from_name("CONIN$"), None);
    assert_eq!(folder_from_name("con"), None);
}

#[test]
fn 從名稱取資料夾_太長() {
    assert_eq!(folder_from_name(&"a".repeat(300)), None);
}

#[test]
fn 從名稱取資料夾_一般() {
    assert_eq!(folder_from_name("Haze").as_deref(), Some("Haze"));
    assert_eq!(folder_from_name("Haze: Pro").as_deref(), Some("Haze Pro"));
}

#[test]
fn 可讀_id_取資料夾名() {
    assert_eq!(folder_from_id("com.lai.wu").as_deref(), Some("wu"));
    assert_eq!(folder_from_id("  COM.Lai.Wu-2 ").as_deref(), Some("wu-2"));
    assert_eq!(folder_from_id("com.lai.con"), None);
    assert_eq!(folder_from_id("nodot"), None);
    assert_eq!(folder_from_id(""), None);
}

#[test]
fn 預設資料夾名_名稱優先_再來可讀_id_最後_app() {
    assert_eq!(default_folder_name("Haze", "com.lai.wu"), "Haze");
    assert_eq!(default_folder_name("霧", "com.lai.wu"), "wu");
    assert_eq!(default_folder_name("霧", "com.lai.con"), "App");
    assert_eq!(default_folder_name("霧", ""), "App");
}

#[test]
fn 來源裡有交接點就不打包() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let other = t.0.join("Other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("x.txt"), b"x").unwrap();
    let link = src.join("link");
    let ok = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(&link)
        .arg(&other)
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("建不起 junction，跳過");
        return;
    }
    let out = t.0.join("out.exe");
    let err = build(&plan(&src), &stub(), &out, &mut no_progress()).unwrap_err();
    match err {
        BuildError::Link { path } => assert_eq!(path, "link"),
        other => panic!("應該回報 link：{other:?}"),
    }
    assert!(!out.exists());
    // 移除連結本身，不動目標。
    fs::remove_dir(&link).unwrap();
}

#[test]
fn 來源裡有指向上層的交接點也會停止() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let link = src.join("data").join("loop");
    let ok = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(&link)
        .arg(&src)
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("建不起 junction，跳過");
        return;
    }
    let out = t.0.join("out.exe");
    let err = build(&plan(&src), &stub(), &out, &mut no_progress()).unwrap_err();
    match err {
        BuildError::Link { path } => assert_eq!(path, "data/loop"),
        other => panic!("應該回報 data/loop：{other:?}"),
    }
    // 移除連結本身，不動目標。
    fs::remove_dir(&link).unwrap();
}

#[test]
fn 打包時範圍寫進清單() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    p.scope_default = InstallScope::Machine;
    p.scope_locked = true;
    build(&p, &stub(), &out, &mut no_progress()).unwrap();
    let opened = payload::open(&out).unwrap().unwrap();
    assert_eq!(opened.manifest().scope_default, InstallScope::Machine);
    assert!(opened.manifest().scope_locked);
}

// ---- 授權聲明的資源（任務單 142）----

use windows::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, LoadResource, LockResource, SizeofResource,
    UpdateResourceW,
};

/// 讀 exe 裡的 `RT_RCDATA` 編號 1；沒有就回 `None`。
fn rcdata(exe: &Path) -> Option<Vec<u8>> {
    let path = HSTRING::from(exe.as_os_str());
    // SAFETY: 只當資料檔載入。資源的指標和長度都由系統回報，內容在 FreeLibrary 之前複製出來。
    unsafe {
        let module = LoadLibraryExW(
            &path,
            None,
            LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        )
        .unwrap();
        // 10 = RT_RCDATA，1 是資源編號（整數資源的寫法）。
        let found = FindResourceW(
            Some(module),
            PCWSTR(std::ptr::without_provenance(1)),
            PCWSTR(std::ptr::without_provenance(10)),
        );
        let data = (!found.is_invalid()).then(|| {
            let size = SizeofResource(Some(module), found) as usize;
            let loaded = LoadResource(Some(module), found).unwrap();
            let p = LockResource(loaded).cast::<u8>();
            std::slice::from_raw_parts(p, size).to_vec()
        });
        let _ = FreeLibrary(module);
        data
    }
}

#[test]
fn 寫入圖示和版本時保留其他資源() {
    let t = TempDir::new();
    let exe = t.0.join("stub.exe");
    fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let text = "第三方授權聲明\n".repeat(500).into_bytes();

    let path = HSTRING::from(exe.as_os_str());
    // SAFETY: path 和 text 都活到呼叫結束。型別和編號是整數資源的寫法。
    unsafe {
        let h = BeginUpdateResourceW(&path, false).unwrap();
        UpdateResourceW(
            h,
            PCWSTR(std::ptr::without_provenance(10)),
            PCWSTR(std::ptr::without_provenance(1)),
            0,
            Some(text.as_ptr().cast()),
            text.len() as u32,
        )
        .unwrap();
        EndUpdateResourceW(h, false).unwrap();
    }
    assert_eq!(rcdata(&exe).as_deref(), Some(text.as_slice()));

    let info = res::ExeInfo {
        description: "DewTest".into(),
        product_name: "DewTest".into(),
        version: "1.0".into(),
        publisher: "Test".into(),
        copyright: String::new(),
    };
    res::stamp(&exe, &info, Some(&png_with_alpha(64, 64))).unwrap();

    assert!(has_group_icon(&exe), "圖示有寫進去");
    assert_eq!(
        version_string(&exe, "ProductName").as_deref(),
        Some("DewTest")
    );
    assert_eq!(rcdata(&exe), Some(text));
}

/// 寫一張 `w`×`h` 的單色 PNG。
fn write_png(path: &Path, w: u32, h: u32, color: [u8; 4]) {
    let px = color.repeat((w * h) as usize);
    fs::write(path, icon::encode_png(&icon::Rgba { w, h, px }).unwrap()).unwrap();
}

#[test]
fn 背景和箭頭寫進負載() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let (light, dark, arrow) = (
        t.0.join("bg.png"),
        t.0.join("dark.png"),
        t.0.join("arrow.png"),
    );
    write_png(&light, 1600, 900, [200, 0, 0, 255]);
    write_png(&dark, 900, 900, [0, 0, 200, 255]);
    write_png(&arrow, 48, 24, [0, 200, 0, 255]);
    let mut p = plan(&src);
    p.aspect = Aspect::Wide;
    p.background = Some(light.clone());
    p.background_dark = Some(dark.clone());
    p.arrow = ArrowSource::Png(arrow.clone());
    let out = t.0.join("setup.exe");
    build(&p, &stub(), &out, &mut no_progress()).unwrap();
    let opened = payload::open(&out).unwrap().expect("要有負載");
    let m = opened.manifest();
    assert_eq!(m.aspect, Aspect::Wide);
    assert_eq!(
        m.background,
        Some(picture::background_image(&light, Aspect::Wide).unwrap())
    );
    assert_eq!(
        m.background_dark,
        Some(picture::background_image(&dark, Aspect::Wide).unwrap())
    );
    assert_ne!(m.background, m.background_dark);
    assert_eq!(m.arrow_png, Some(picture::arrow_image(&arrow).unwrap()));
    assert!(!m.arrow_hidden);

    p.arrow = ArrowSource::Hidden;
    build(&p, &stub(), &out, &mut no_progress()).unwrap();
    let opened = payload::open(&out).unwrap().expect("要有負載");
    assert_eq!(opened.manifest().arrow_png, None);
    assert!(opened.manifest().arrow_hidden);
}

#[test]
fn 解除安裝的背景寫進負載() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let (light, other) = (t.0.join("bg.png"), t.0.join("uninstall.png"));
    write_png(&light, 1600, 900, [200, 0, 0, 255]);
    write_png(&other, 900, 900, [0, 200, 0, 255]);
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    p.aspect = Aspect::Wide;
    p.background = Some(light);
    let image = picture::background_image(&other, Aspect::Wide).unwrap();
    for (setting, want_image, want_plain) in [
        (UninstallBackground::Same, None, false),
        (UninstallBackground::Plain, None, true),
        (UninstallBackground::Image(other), Some(image), false),
    ] {
        p.uninstall_background = setting.clone();
        build(&p, &stub(), &out, &mut no_progress()).unwrap();
        let opened = payload::open(&out).unwrap().expect("要有負載");
        let m = opened.manifest();
        assert_eq!(m.uninstall_background, want_image, "{setting:?}");
        assert_eq!(m.uninstall_plain, want_plain, "{setting:?}");
    }
}

#[test]
fn 沒有背景圖時忽略解除安裝的背景() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    for setting in [
        UninstallBackground::Plain,
        UninstallBackground::Image(t.0.join("missing.png")),
    ] {
        p.uninstall_background = setting.clone();
        build(&p, &stub(), &out, &mut no_progress()).unwrap();
        let opened = payload::open(&out).unwrap().expect("要有負載");
        assert_eq!(opened.manifest().uninstall_background, None, "{setting:?}");
        assert!(!opened.manifest().uninstall_plain, "{setting:?}");
    }
}

#[test]
fn 解除安裝的背景讀不到時打包失敗() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let good = t.0.join("good.png");
    write_png(&good, 60, 42, [1, 2, 3, 255]);
    let text = t.0.join("text.png");
    fs::write(&text, b"hello").unwrap();
    let missing = t.0.join("missing.png");
    let out = t.0.join("new.exe");
    for bad in [&missing, &text] {
        let mut p = plan(&src);
        p.background = Some(good.clone());
        p.uninstall_background = UninstallBackground::Image(bad.clone());
        let err = build(&p, &stub(), &out, &mut no_progress()).unwrap_err();
        let ok = if bad == &missing {
            matches!(err, BuildError::ReadPicture { .. })
        } else {
            matches!(err, BuildError::BadPicture { arrow: false, .. })
        };
        assert!(ok, "{}：{err}", bad.display());
        assert!(!out.exists());
        assert!(!out.with_file_name("new.exe.dew-tmp").exists());
    }
}

#[test]
fn 沒有設定背景時沒有新欄位() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let out = t.0.join("setup.exe");
    let mut p = plan(&src);
    // 沒有淺色背景時不處理深色背景，所以不存在的檔案不會造成失敗。
    p.background_dark = Some(t.0.join("missing.png"));
    build(&p, &stub(), &out, &mut no_progress()).unwrap();
    let opened = payload::open(&out).unwrap().expect("要有負載");
    let m = opened.manifest();
    assert_eq!(m.aspect, Aspect::Standard);
    assert_eq!(m.background, None);
    assert_eq!(m.background_dark, None);
    assert_eq!(m.arrow_png, None);
    assert!(!m.arrow_hidden);
}

#[test]
fn 圖片無法使用時不建立也不改變輸出檔() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let good = t.0.join("good.png");
    write_png(&good, 60, 42, [1, 2, 3, 255]);
    let text = t.0.join("text.png");
    fs::write(&text, b"hello").unwrap();
    // 只有檔頭的 PNG，以及宣告 20000×20000 的 PNG。
    let header = t.0.join("header.png");
    let huge = t.0.join("huge.png");
    for (path, side) in [(&header, 10u32), (&huge, 20_000)] {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend_from_slice(&side.to_be_bytes());
        bytes.extend_from_slice(&side.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        fs::write(path, bytes).unwrap();
    }
    let missing = t.0.join("missing.png");
    let old_out = t.0.join("old.exe");
    fs::write(&old_out, b"keep").unwrap();
    let new_out = t.0.join("new.exe");

    for bad in [&text, &header, &huge, &missing] {
        for slot in 0..3 {
            let mut p = plan(&src);
            p.background = Some(good.clone());
            match slot {
                0 => p.background = Some(bad.clone()),
                1 => p.background_dark = Some(bad.clone()),
                _ => p.arrow = ArrowSource::Png(bad.clone()),
            }
            for out in [&old_out, &new_out] {
                let err = build(&p, &stub(), out, &mut no_progress()).unwrap_err();
                let ok = if bad == &missing {
                    matches!(err, BuildError::ReadPicture { .. })
                } else {
                    matches!(err, BuildError::BadPicture { arrow, .. } if arrow == (slot == 2))
                };
                assert!(ok, "{} {slot}：{err}", bad.display());
            }
            assert_eq!(fs::read(&old_out).unwrap(), b"keep");
            assert!(!new_out.exists());
            assert!(!new_out.with_file_name("new.exe.dew-tmp").exists());
        }
    }
}

/// 輸出資料夾和裡面的安裝檔位置。
fn out_in(root: &Path) -> (PathBuf, PathBuf) {
    let dir = root.join("out");
    fs::create_dir_all(&dir).unwrap();
    let out = dir.join("setup.exe");
    (dir, out)
}

fn names_in(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

/// 無法壓縮的內容（xorshift），讓寫入負載需要一段時間。
fn noise(len: usize) -> Vec<u8> {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut v = Vec::with_capacity(len + 8);
    while v.len() < len {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.extend_from_slice(&x.to_le_bytes());
    }
    v.truncate(len);
    v
}

/// 進度超過總量的指定比例時要求取消。第一遍讀取占總量的前一半。
/// 傳回打包結果和要求取消的時間。
fn cancel_at(
    src: &Path,
    out: &Path,
    ratio: f64,
) -> (Result<Summary, BuildError>, Option<std::time::Instant>) {
    let cancel = AtomicBool::new(false);
    let mut asked = None;
    let result = build_cancellable(
        &plan(src),
        &stub(),
        out,
        &mut |p| {
            if asked.is_none() && p.done_bytes as f64 >= p.total_bytes as f64 * ratio {
                asked = Some(std::time::Instant::now());
                cancel.store(true, Ordering::Relaxed);
            }
        },
        &cancel,
    );
    (result, asked)
}

#[test]
fn 開始前取消不建立任何檔案() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let (dir, out) = out_in(&t.0);
    let result = build_cancellable(
        &plan(&src),
        &stub(),
        &out,
        &mut no_progress(),
        &AtomicBool::new(true),
    );
    assert!(
        matches!(result, Err(BuildError::Cancelled)),
        "{:?}",
        result.err()
    );
    assert!(names_in(&dir).is_empty());
}

#[test]
fn 第一遍讀取時取消() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let (dir, out) = out_in(&t.0);
    let (result, asked) = cancel_at(&src, &out, 0.0);
    assert!(asked.is_some());
    assert!(
        matches!(result, Err(BuildError::Cancelled)),
        "{:?}",
        result.err()
    );
    assert!(names_in(&dir).is_empty());
}

#[test]
fn 寫入負載時取消會刪除暫存檔() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let (dir, out) = out_in(&t.0);
    let (result, asked) = cancel_at(&src, &out, 0.6);
    assert!(asked.is_some());
    assert!(
        matches!(result, Err(BuildError::Cancelled)),
        "{:?}",
        result.err()
    );
    assert!(names_in(&dir).is_empty(), "{:?}", names_in(&dir));
}

#[test]
fn 取消之後保留原本的安裝檔() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let (dir, out) = out_in(&t.0);
    fs::write(&out, b"previous installer").unwrap();
    for ratio in [0.0, 0.6, 1.0] {
        let (result, asked) = cancel_at(&src, &out, ratio);
        assert!(asked.is_some(), "{ratio}");
        assert!(matches!(result, Err(BuildError::Cancelled)), "{ratio}");
        assert_eq!(fs::read(&out).unwrap(), b"previous installer", "{ratio}");
        assert_eq!(names_in(&dir), ["setup.exe"], "{ratio}");
    }
}

#[test]
fn 取消之後可以再次製作() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    let (dir, out) = out_in(&t.0);
    let (result, _) = cancel_at(&src, &out, 0.6);
    assert!(matches!(result, Err(BuildError::Cancelled)));
    let summary = build(&plan(&src), &stub(), &out, &mut no_progress()).unwrap();
    assert_eq!(summary.output_size, fs::metadata(&out).unwrap().len());
    assert_eq!(names_in(&dir), ["setup.exe"]);
}

#[test]
fn 取消之後很快停止() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    fs::write(src.join("data/noise.bin"), noise(64 * 1024 * 1024)).unwrap();
    let (dir, out) = out_in(&t.0);
    let (result, asked) = cancel_at(&src, &out, 0.75);
    let took = asked.unwrap().elapsed();
    println!("取消到停止：{took:?}");
    assert!(
        matches!(result, Err(BuildError::Cancelled)),
        "{:?}",
        result.err()
    );
    assert!(names_in(&dir).is_empty());
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
}

#[test]
fn 壓縮收尾時取消也很快停止() {
    let t = TempDir::new();
    let src = make_source(&t.0);
    fs::write(src.join("data/noise.bin"), noise(16 * 1024 * 1024)).unwrap();
    let (dir, out) = out_in(&t.0);
    let cancel = AtomicBool::new(false);
    let (reached, wait) = std::sync::mpsc::channel();
    let (result, took) = std::thread::scope(|s| {
        // 進度到達 100% 之後，下一次讀取就會檢查取消。稍等一下才要求取消，
        // 這時讀取已經結束，壓縮正在收尾。
        let flag = &cancel;
        let asker = s.spawn(move || {
            wait.recv().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(300));
            flag.store(true, Ordering::Relaxed);
            std::time::Instant::now()
        });
        let result = build_cancellable(
            &plan(&src),
            &stub(),
            &out,
            &mut |p| {
                if p.done_bytes == p.total_bytes {
                    let _ = reached.send(());
                }
            },
            &cancel,
        );
        let end = std::time::Instant::now();
        (result, end.saturating_duration_since(asker.join().unwrap()))
    });
    println!("壓縮收尾時取消到停止：{took:?}");
    assert!(
        matches!(result, Err(BuildError::Cancelled)),
        "{:?}",
        result.err()
    );
    assert!(names_in(&dir).is_empty(), "{:?}", names_in(&dir));
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
}
