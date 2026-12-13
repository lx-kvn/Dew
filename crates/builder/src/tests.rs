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
fn stub() -> PathBuf {
    std::env::current_exe().unwrap()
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
        folder_name: "DewTest".into(),
        main_exe: "app.exe".into(),
        icon: IconSource::None,
        round_icon: false,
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
        &t.0.join("no-such-stub.exe"),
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
    let mut png = payload::PNG_SIGNATURE.to_vec();
    png.extend_from_slice(&[0u8; 32]);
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
