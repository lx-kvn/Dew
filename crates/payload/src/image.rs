//! 從圖檔的檔頭讀出格式和尺寸（像素）。這裡只解析檔頭，不解碼圖片。

use crate::manifest::PNG_SIGNATURE;

/// 圖檔的格式。安裝畫面只接受這兩種。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
}

/// 從檔頭讀出格式和尺寸。不是 PNG 或 JPEG、檔頭不完整，或寬高是 0 時傳回 `None`。
pub fn image_info(bytes: &[u8]) -> Option<(ImageFormat, u32, u32)> {
    if bytes.starts_with(&PNG_SIGNATURE) {
        return png_info(bytes);
    }
    if bytes.get(0..2) == Some(&[0xFF, 0xD8]) {
        return jpeg_info(bytes);
    }
    None
}

fn png_info(bytes: &[u8]) -> Option<(ImageFormat, u32, u32)> {
    if be_u32(bytes, 8)? != 13 || bytes.get(12..16)? != b"IHDR".as_slice() {
        return None;
    }
    let width = be_u32(bytes, 16)?;
    let height = be_u32(bytes, 20)?;
    if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
        return None;
    }
    Some((ImageFormat::Png, width, height))
}

fn jpeg_info(bytes: &[u8]) -> Option<(ImageFormat, u32, u32)> {
    let mut i = 2usize;
    loop {
        if *bytes.get(i)? != 0xFF {
            return None;
        }
        while *bytes.get(i)? == 0xFF {
            i = i.checked_add(1)?;
        }
        let marker = *bytes.get(i)?;
        i = i.checked_add(1)?;

        if marker == 0xD9 || marker == 0xDA {
            return None;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }

        let len = be_u16(bytes, i)?;
        if len < 2 {
            return None;
        }
        let is_sof = (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if is_sof {
            if len < 7 {
                return None;
            }
            let height = be_u16(bytes, i.checked_add(3)?)?;
            let width = be_u16(bytes, i.checked_add(5)?)?;
            if width == 0 || height == 0 {
                return None;
            }
            return Some((ImageFormat::Jpeg, u32::from(width), u32::from(height)));
        }
        i = i.checked_add(usize::from(len))?;
    }
}

fn be_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let b: [u8; 2] = bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?;
    Some(u16::from_be_bytes(b))
}

fn be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let b: [u8; 4] = bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_be_bytes(b))
}
