//! 把圖示和版本資訊寫進空殼的資源（任務單 043、ADR-0012）。
//!
//! 一律用 Windows 的資源更新 API，不自己動 PE 檔頭。要在接負載「之前」呼叫：
//! 資源變大只會讓負載起點往後，讀負載的程式從區段表算起點，不受影響。

use std::path::Path;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW,
};
use windows::core::{HSTRING, PCWSTR};

use crate::BuildError;
use crate::icon;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
/// 圖示縮成這幾種大小，最大的是來源本身的 256。
const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

/// 版本資訊要寫的字串。
pub(crate) struct ExeInfo {
    pub description: String,
    pub product_name: String,
    pub version: String,
    /// 空的就不寫 `CompanyName`。
    pub publisher: String,
    /// 空的就不寫 `LegalCopyright`。
    pub copyright: String,
}

/// 把圖示（有的話）和版本資訊寫進 `exe`，保留它原有的資源。
pub(crate) fn stamp(exe: &Path, info: &ExeInfo, icon_png: Option<&[u8]>) -> Result<(), BuildError> {
    let err = |e: windows::core::Error| BuildError::StampResources(e.to_string());

    // 先準備好所有資料，更新到一半才發現縮圖失敗就太晚了。
    let icons: Vec<Vec<u8>> = match icon_png {
        Some(png) => SIZES
            .iter()
            .map(|&s| icon::scale_png(png, s))
            .collect::<Result<_, _>>()
            .map_err(err)?,
        None => Vec::new(),
    };
    let group = group_icon(&icons);
    let ver = version_info(info);

    let path = HSTRING::from(exe.as_os_str());
    // SAFETY: path 是以 0 結尾的字串、活到函式結束。
    let h = unsafe { BeginUpdateResourceW(&path, false) }.map_err(err)?;

    let result = write_all(h, &icons, &group, &ver);
    // SAFETY: h 是上面 BeginUpdateResourceW 給的控制代碼，只結束這一次。
    // 失敗就放棄（true），exe 維持原狀；成功才寫回（false）。
    let end = unsafe { EndUpdateResourceW(h, result.is_err()) };
    result.map_err(err)?;
    end.map_err(err)
}

fn write_all(h: HANDLE, icons: &[Vec<u8>], group: &[u8], ver: &[u8]) -> windows::core::Result<()> {
    for (i, png) in icons.iter().enumerate() {
        update(h, RT_ICON, i as u16 + 1, png)?;
    }
    if !icons.is_empty() {
        update(h, RT_GROUP_ICON, 1, group)?;
    }
    update(h, RT_VERSION, 1, ver)
}

fn update(h: HANDLE, kind: u16, id: u16, data: &[u8]) -> windows::core::Result<()> {
    // SAFETY: 型別和編號是「整數資源」的寫法（MAKEINTRESOURCE，不是真的指標）；
    // data 活到呼叫結束，UpdateResourceW 會自己複製一份。
    unsafe {
        UpdateResourceW(
            h,
            PCWSTR(std::ptr::without_provenance(usize::from(kind))),
            PCWSTR(std::ptr::without_provenance(usize::from(id))),
            0,
            Some(data.as_ptr().cast()),
            data.len() as u32,
        )
    }
}

/// GRPICONDIR：每張圖示 14 bytes，id 從 1 開始對到 RT_ICON。256 的寬高寫成 0。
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

/// 版本字串 "1.2.3-beta" → 數字 [1,2,3,0]：每段取開頭的數字，最多四段；
/// 遇到不是純數字的段、或超過 u16 的段就停（那段當 0）。
pub(crate) fn numeric(v: &str) -> [u16; 4] {
    let mut n = [0u16; 4];
    for (i, part) in v.split('.').take(4).enumerate() {
        let d: String = part.chars().take_while(char::is_ascii_digit).collect();
        let Ok(x) = d.parse() else { break };
        n[i] = x;
        if d.len() != part.len() {
            break;
        }
    }
    n
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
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
    v[4..6].copy_from_slice(&u16::from(text).to_le_bytes());
    v
}

fn string(key: &str, val: &str) -> Vec<u8> {
    let w = utf16z(val);
    block(key, &w, (w.len() / 2) as u16, true, &[])
}

pub(crate) fn version_info(info: &ExeInfo) -> Vec<u8> {
    let n = numeric(&info.version);
    let ms = (u32::from(n[0]) << 16) | u32::from(n[1]);
    let ls = (u32::from(n[2]) << 16) | u32::from(n[3]);
    // VS_FIXEDFILEINFO：簽名、結構版本、檔案版本、產品版本、旗標遮罩、旗標、
    // VOS_NT_WINDOWS32、VFT_APP、其餘 0。
    let fixed: Vec<u8> = [
        0xFEEF04BDu32,
        0x0001_0000,
        ms,
        ls,
        ms,
        ls,
        0x3F,
        0,
        0x0004_0004,
        1,
        0,
        0,
        0,
    ]
    .iter()
    .flat_map(|x| x.to_le_bytes())
    .collect();

    let mut strings = vec![
        string("FileDescription", &info.description),
        string("FileVersion", &info.version),
        string("ProductName", &info.product_name),
        string("ProductVersion", &info.version),
    ];
    if !info.publisher.is_empty() {
        strings.push(string("CompanyName", &info.publisher));
    }
    if !info.copyright.is_empty() {
        strings.push(string("LegalCopyright", &info.copyright));
    }
    // 000004B0：語言中立、Unicode。
    let table = block("000004B0", &[], 0, true, &strings);
    let sfi = block("StringFileInfo", &[], 0, true, &[table]);
    let trans: Vec<u8> = [0u16, 0x04B0]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let var = block("Translation", &trans, 4, false, &[]);
    let vfi = block("VarFileInfo", &[], 0, true, &[var]);
    block(
        "VS_VERSION_INFO",
        &fixed,
        fixed.len() as u16,
        false,
        &[sfi, vfi],
    )
}
