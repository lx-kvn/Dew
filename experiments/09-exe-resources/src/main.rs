//! 實驗 09：在接負載「之前」把圖示和版本資訊寫進空殼，負載讀不讀得到、檔案總管看不看得到。
//!
//! 用法：exp09 <現有安裝檔.exe> <輸出.exe> [描述字尾]
//! 1. 用 payload 讀現有安裝檔：清單（名稱、版本、發行者、圖示 PNG）和空殼長度。
//! 2. 前面「空殼長度」那段複製到暫存檔，用 BeginUpdateResource 寫圖示和版本資訊。
//! 3. 把原本的負載（空殼後面全部）接回去，再用 payload 讀一次確認。

use std::fs;
use std::io::Write;
use std::path::Path;

use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{HSTRING, PCWSTR};

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("用法：exp09 <現有安裝檔.exe> <輸出.exe> [描述字尾]");
        std::process::exit(2);
    }
    let (src, out) = (Path::new(&args[1]), Path::new(&args[2]));
    let suffix = args.get(3).cloned().unwrap_or_else(|| "安裝檔".into());

    let p = payload::open(src).unwrap().expect("沒有負載");
    let m = p.manifest().clone();
    let stub_len = p.stub_len() as usize;
    let bytes = fs::read(src).unwrap();
    println!("原本：空殼 {} bytes，負載 {} bytes", stub_len, bytes.len() - stub_len);

    let tmp = out.with_extension("tmp");
    fs::write(&tmp, &bytes[..stub_len]).unwrap();

    let icons: Vec<Vec<u8>> = match &m.icon_png {
        Some(png) => SIZES.iter().map(|&s| scaled_png(png, s)).collect(),
        None => Vec::new(),
    };
    let desc = format!("{} {}", m.app_name, suffix);
    let ver = version_info(&desc, &m.app_name, &m.app_version, &m.publisher);

    let path = HSTRING::from(tmp.as_os_str());
    // SAFETY: 實驗程式。path 活到最後；每塊資料在 EndUpdateResource 前都還活著
    // （icons、group、ver 都是本函式的變數）。
    unsafe {
        let h = BeginUpdateResourceW(&path, false).unwrap();
        for (i, png) in icons.iter().enumerate() {
            UpdateResourceW(h, int(RT_ICON), int(i as u16 + 1), 0, Some(png.as_ptr().cast()), png.len() as u32).unwrap();
        }
        let group = group_icon(&icons);
        if !icons.is_empty() {
            UpdateResourceW(h, int(RT_GROUP_ICON), int(1), 0, Some(group.as_ptr().cast()), group.len() as u32).unwrap();
        }
        UpdateResourceW(h, int(RT_VERSION), int(1), 0, Some(ver.as_ptr().cast()), ver.len() as u32).unwrap();
        EndUpdateResourceW(h, false).unwrap();
    }

    let new_stub = fs::metadata(&tmp).unwrap().len();
    let mut f = fs::OpenOptions::new().append(true).open(&tmp).unwrap();
    f.write_all(&bytes[stub_len..]).unwrap();
    drop(f);
    fs::rename(&tmp, out).unwrap();

    let q = payload::open(out).unwrap().expect("改完讀不到負載");
    println!(
        "改完：空殼 {} bytes（多 {}），payload 讀到的空殼長度 {}，清單名稱 {}，檔案數 {}",
        new_stub,
        new_stub as i64 - stub_len as i64,
        q.stub_len(),
        q.manifest().app_name,
        q.manifest().files.len()
    );
    assert_eq!(q.stub_len(), new_stub);
    // 把每個檔案都解壓一遍，CRC 對得上才算數。
    let mut files = q.files().unwrap();
    let mut n = 0;
    while let Some(next) = files.next_file() {
        let (_, mut e) = next.unwrap();
        std::io::copy(&mut e, &mut std::io::sink()).unwrap();
        n += 1;
    }
    println!("解壓檢查：{n} 個檔案 CRC 都對");
    println!("圖示 {} 張：{:?} bytes", icons.len(), icons.iter().map(Vec::len).collect::<Vec<_>>());
}

fn int(id: u16) -> PCWSTR {
    PCWSTR(id as usize as *const u16)
}

/// 把 256 px PNG 縮成 size × size，再編回 PNG。
fn scaled_png(png: &[u8], size: u32) -> Vec<u8> {
    // SAFETY: 實驗程式，全部是 WIC／COM 呼叫，變數活到函式結束。
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
        let s = SHCreateMemStream(Some(png)).unwrap();
        let dec = wic.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnLoad).unwrap();
        let frame = dec.GetFrame(0).unwrap();
        let conv = wic.CreateFormatConverter().unwrap();
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).unwrap();
        let scaler = wic.CreateBitmapScaler().unwrap();
        scaler.Initialize(&conv, size, size, WICBitmapInterpolationModeHighQualityCubic).unwrap();
        let back = wic.CreateFormatConverter().unwrap();
        back.Initialize(&scaler, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).unwrap();

        let out = SHCreateMemStream(None).unwrap();
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).unwrap();
        enc.Initialize(&out, WICBitmapEncoderNoCache).unwrap();
        let mut fr = None;
        enc.CreateNewFrame(&mut fr, std::ptr::null_mut()).unwrap();
        let fr = fr.unwrap();
        fr.Initialize(None).unwrap();
        fr.SetSize(size, size).unwrap();
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        fr.SetPixelFormat(&mut fmt).unwrap();
        fr.WriteSource(&back, std::ptr::null()).unwrap();
        fr.Commit().unwrap();
        enc.Commit().unwrap();
        let mut len = 0u64;
        out.Seek(0, STREAM_SEEK_END, Some(&mut len)).unwrap();
        out.Seek(0, STREAM_SEEK_SET, None).unwrap();
        let mut buf = vec![0u8; len as usize];
        let mut got = 0u32;
        out.Read(buf.as_mut_ptr().cast(), len as u32, Some(&mut got)).ok().unwrap();
        buf.truncate(got as usize);
        buf
    }
}

/// GRPICONDIR：每張圖示 14 bytes，id 從 1 開始對到 RT_ICON。
fn group_icon(icons: &[Vec<u8>]) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend(0u16.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend((icons.len() as u16).to_le_bytes());
    for (i, png) in icons.iter().enumerate() {
        let s = SIZES[i];
        let b = if s >= 256 { 0 } else { s as u8 };
        v.extend([b, b, 0, 0]);
        v.extend(1u16.to_le_bytes());
        v.extend(32u16.to_le_bytes());
        v.extend((png.len() as u32).to_le_bytes());
        v.extend((i as u16 + 1).to_le_bytes());
    }
    v
}

/// 版本字串 "1.2.3-beta" → 數字 [1,2,3,0]（取前面的數字，最多四段）。
fn numeric(v: &str) -> [u16; 4] {
    let mut n = [0u16; 4];
    for (i, part) in v.split('.').take(4).enumerate() {
        let d: String = part.chars().take_while(char::is_ascii_digit).collect();
        n[i] = d.parse().unwrap_or(0);
        if d.len() != part.len() {
            break;
        }
    }
    n
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn pad4(v: &mut Vec<u8>) {
    while v.len() % 4 != 0 {
        v.push(0);
    }
}

/// 版本資訊裡的一個區塊：長度、值長度、型別、名稱、值、子區塊。
fn block(key: &str, value: &[u8], value_len: u16, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0u8; 6];
    v.extend(utf16z(key));
    pad4(&mut v);
    v.extend(value);
    for c in children {
        pad4(&mut v);
        v.extend(c);
    }
    let len = v.len() as u16;
    v[0..2].copy_from_slice(&len.to_le_bytes());
    v[2..4].copy_from_slice(&value_len.to_le_bytes());
    v[4..6].copy_from_slice(&(text as u16).to_le_bytes());
    v
}

fn string(key: &str, val: &str) -> Vec<u8> {
    let w = utf16z(val);
    block(key, &w, (w.len() / 2) as u16, true, &[])
}

fn version_info(desc: &str, name: &str, version: &str, publisher: &str) -> Vec<u8> {
    let n = numeric(version);
    let ms = (u32::from(n[0]) << 16) | u32::from(n[1]);
    let ls = (u32::from(n[2]) << 16) | u32::from(n[3]);
    let fixed: Vec<u8> = [
        0xFEEF04BDu32, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0,
    ]
    .iter()
    .flat_map(|x| x.to_le_bytes())
    .collect();

    let mut strings = vec![
        string("FileDescription", desc),
        string("FileVersion", version),
        string("ProductName", name),
        string("ProductVersion", version),
    ];
    if !publisher.is_empty() {
        strings.push(string("CompanyName", publisher));
    }
    // 000004B0：語言中立、Unicode。
    let table = block("000004B0", &[], 0, true, &strings);
    let sfi = block("StringFileInfo", &[], 0, true, &[table]);
    let trans: Vec<u8> = [0u16, 0x04B0].iter().flat_map(|x| x.to_le_bytes()).collect();
    let var = block("Translation", &trans, 4, false, &[]);
    let vfi = block("VarFileInfo", &[], 0, true, &[var]);
    block("VS_VERSION_INFO", &fixed, fixed.len() as u16, false, &[sfi, vfi])
}
