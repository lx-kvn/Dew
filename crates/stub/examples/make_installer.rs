//! 做安裝檔的小工具（手動測試用，不是正式的打包工具）。
//!
//! ```text
//! make_installer [--icon <PNG 檔>] [--folder <安裝資料夾名>] <空殼 exe> <來源資料夾> <輸出 exe> <app_id> <app_name> <版本> <主程式相對路徑>
//! ```
//!
//! 把來源資料夾整個（遞迴、依路徑排序）打進負載，接在空殼 exe 後面。
//! `app_id` 要是 32 個小寫十六進位字元；主程式相對路徑用 `/` 分隔。
//! 安裝資料夾名（任務單 029）：有給 `--folder` 就用它；沒給就從 `app_name` 取，
//! 只留 ASCII、拿掉 Windows 不准的字元，取不出來就用 `App`。合不合格最後由 `Manifest::validate` 決定。
//!
//! 程式圖示（任務單 018）：有給 `--icon` 就直接放那張 PNG；沒給就從主程式挖 256 px 的圖示
//! 轉成 PNG，挖不到就不放（畫面會用一般的程式圖示）。轉 PNG 的程式只在這裡，空殼本體沒有。

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use payload::{FileEntry, Manifest};
use windows::Win32::Foundation::S_OK;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::{SHCreateMemStream, SHDefExtractIconW};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};
use windows::core::HSTRING;

/// 從 exe 挖第一個圖示（256 px，exe 裡沒有那麼大的會被放大），用 WIC 轉成 PNG。
/// 挖不到回傳 `Ok(None)`；挖到了但轉不成 PNG 是錯誤。
fn icon_from_exe(exe: &Path) -> windows::core::Result<Option<Vec<u8>>> {
    // SAFETY: 這支小工具只有一條執行緒，開頭初始化一次 COM；重複初始化會回 S_FALSE，不影響。
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    // SAFETY: 標準的 WIC 工廠建立方式，回傳的介面由 windows crate 管理參考計數。
    let wic: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };

    let path = HSTRING::from(exe.as_os_str());
    let mut large = HICON::default();
    // SAFETY: path 是以 0 結尾的字串、活到函式結束；large 是本函式的輸出變數，用完就 DestroyIcon。
    let bitmap = unsafe {
        let hr = SHDefExtractIconW(&path, 0, 0, Some(&mut large), None, 256);
        if hr != S_OK || large.is_invalid() {
            return Ok(None);
        }
        let bmp = wic.CreateBitmapFromHICON(large);
        let _ = DestroyIcon(large);
        bmp?
    };

    // SAFETY: 全部是 WIC／COM 介面呼叫，參數都是本函式擁有、活到呼叫結束的變數；
    // 讀回 stream 時 buf 的長度就是傳給 Read 的長度。
    unsafe {
        let stream = SHCreateMemStream(None).ok_or_else(windows::core::Error::from_thread)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        frame.Initialize(None)?;
        let (mut w, mut h) = (0, 0);
        bitmap.GetSize(&mut w, &mut h)?;
        frame.SetSize(w, h)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(&bitmap, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;

        let mut len = 0u64;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut len))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut buf = vec![0u8; len as usize];
        let mut got = 0u32;
        stream
            .Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut got))
            .ok()?;
        buf.truncate(got as usize);
        Ok(Some(buf))
    }
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    for e in fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            collect(root, &p, out)?;
        } else {
            let rel = p
                .strip_prefix(root)
                .expect("一定在根底下")
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            out.push((rel, p));
        }
    }
    Ok(())
}

fn crc_and_size(p: &Path) -> io::Result<(u32, u64)> {
    let mut f = File::open(p)?;
    let mut h = crc32fast::Hasher::new();
    let n = io::copy(&mut f, &mut HasherWriter(&mut h))?;
    Ok((h.finalize(), n))
}

struct HasherWriter<'a>(&'a mut crc32fast::Hasher);

impl io::Write for HasherWriter<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.update(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// 從程式名稱取安裝資料夾名：只留 ASCII 可見字元和空白，拿掉 Windows 不准的字元，
/// 去掉頭尾空白和結尾的 `.`。取完是空的或是 Windows 保留名就回傳 `None`。
fn folder_from_name(name: &str) -> Option<String> {
    let kept: String = name
        .chars()
        .filter(|c| (c.is_ascii_graphic() || *c == ' ') && !r#"\/:*?"<>|"#.contains(*c))
        .collect();
    let folder = kept.trim().trim_end_matches(['.', ' ']).to_string();
    let stem = folder
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    (!folder.is_empty() && !reserved).then_some(folder)
}

/// 拿掉 `flag <值>` 這一對，回傳值；有 flag 沒值是錯誤。
fn take_opt(a: &mut Vec<String>, flag: &str, what: &str) -> Result<Option<String>, String> {
    match a.iter().position(|x| x == flag) {
        Some(i) if i + 1 < a.len() => {
            let v = a.remove(i + 1);
            a.remove(i);
            Ok(Some(v))
        }
        Some(_) => Err(format!("{flag} 後面要接{what}")),
        None => Ok(None),
    }
}

fn run() -> Result<(), String> {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let icon_arg = take_opt(&mut a, "--icon", " PNG 檔")?.map(PathBuf::from);
    let folder_arg = take_opt(&mut a, "--folder", "安裝資料夾名")?;
    if a.len() != 7 {
        return Err("用法：make_installer [--icon <PNG 檔>] [--folder <安裝資料夾名>] <空殼 exe> <來源資料夾> <輸出 exe> <app_id> <app_name> <版本> <主程式相對路徑>".into());
    }
    let (stub, src, out) = (Path::new(&a[0]), Path::new(&a[1]), Path::new(&a[2]));
    let err = |what: &str, e: &dyn std::fmt::Display| format!("{what}：{e}");

    let mut files = Vec::new();
    collect(src, src, &mut files).map_err(|e| err("讀來源資料夾失敗", &e))?;
    files.sort_by(|x, y| x.0.cmp(&y.0));

    let mut entries = Vec::new();
    for (rel, p) in &files {
        let (crc32, size) = crc_and_size(p).map_err(|e| err(&format!("讀 {rel} 失敗"), &e))?;
        entries.push(FileEntry {
            path: rel.clone(),
            size,
            crc32,
        });
    }
    let folder = match folder_arg {
        Some(f) => f,
        None => folder_from_name(&a[4]).unwrap_or_else(|| {
            println!("程式名稱取不出安裝資料夾名，用 App；要換名字用 --folder");
            "App".into()
        }),
    };
    println!("安裝資料夾：{folder}");
    let icon_png = match &icon_arg {
        Some(p) => Some(fs::read(p).map_err(|e| err("讀 --icon 的圖失敗", &e))?),
        None => {
            let mut main = src.to_path_buf();
            main.extend(a[6].split('/'));
            let png = icon_from_exe(&main).map_err(|e| err("從主程式挖圖示失敗", &e))?;
            if png.is_none() {
                println!("主程式裡挖不到圖示，不放");
            }
            png
        }
    };
    if let Some(png) = &icon_png {
        println!("圖示：PNG {} bytes", png.len());
    }
    let manifest = Manifest {
        app_id: a[3].clone(),
        app_name: a[4].clone(),
        app_version: a[5].clone(),
        publisher: String::new(),
        folder_name: folder,
        main_exe: a[6].clone(),
        files: entries,
        icon_png,
    };

    // 先檢查清單（含圖示），不合格就不建輸出檔，免得留下寫一半的 exe。
    manifest.validate().map_err(|e| e.to_string())?;
    let mut f = File::create(out).map_err(|e| err("建立輸出檔失敗", &e))?;
    let stub_bytes = fs::read(stub).map_err(|e| err("讀空殼失敗", &e))?;
    io::Write::write_all(&mut f, &stub_bytes).map_err(|e| err("寫空殼失敗", &e))?;
    let contents = files
        .iter()
        .map(|(_, p)| File::open(p).expect("來源檔案打不開"));
    payload::write_payload(&mut f, &manifest, contents).map_err(|e| err("寫負載失敗", &e))?;
    println!(
        "完成：{} 個檔案，輸出 {}",
        manifest.files.len(),
        out.display()
    );
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::folder_from_name;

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
}
