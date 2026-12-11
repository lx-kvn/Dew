//! 實驗用的負載格式（不是定案格式）。
//!
//! 安裝檔 = 空殼本體 + 負載。負載起點 = exe 最後一個區段的結尾（ADR-0001）。
//!
//! 負載：
//!   MAGIC (8) | 版本 u32 | 壓縮方式 u8 | 解壓後大小 u64 | 壓縮後大小 u64 | 壓縮資料
//! 解壓後是一連串檔案：
//!   路徑長度 u16 | 路徑（UTF-8，`/` 分隔） | 檔案大小 u64 | 內容

use std::io::{self, Read};

pub const MAGIC: &[u8; 8] = b"DSEXP01\0";
pub const VERSION: u32 = 1;
pub const HEADER_LEN: usize = 8 + 4 + 1 + 8 + 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Codec {
    None = 0,
    Deflate = 1,
    Zstd = 2,
    Xz = 3,
}

impl Codec {
    pub fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::None,
            1 => Self::Deflate,
            2 => Self::Zstd,
            3 => Self::Xz,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Deflate => "deflate",
            Self::Zstd => "zstd",
            Self::Xz => "xz",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Header {
    pub codec: Codec,
    pub raw_len: u64,
    pub packed_len: u64,
}

impl Header {
    pub fn to_bytes(self) -> Vec<u8> {
        let mut v = Vec::with_capacity(HEADER_LEN);
        v.extend_from_slice(MAGIC);
        v.extend_from_slice(&VERSION.to_le_bytes());
        v.push(self.codec as u8);
        v.extend_from_slice(&self.raw_len.to_le_bytes());
        v.extend_from_slice(&self.packed_len.to_le_bytes());
        v
    }

    pub fn parse(b: &[u8]) -> Option<Self> {
        if b.len() < HEADER_LEN || &b[..8] != MAGIC {
            return None;
        }
        if u32::from_le_bytes(b[8..12].try_into().ok()?) != VERSION {
            return None;
        }
        Some(Self {
            codec: Codec::from_u8(b[12])?,
            raw_len: u64::from_le_bytes(b[13..21].try_into().ok()?),
            packed_len: u64::from_le_bytes(b[21..29].try_into().ok()?),
        })
    }
}

/// 讀 PE 檔頭，算出最後一個區段在檔案裡的結尾，也就是負載起點。
pub fn overlay_start(exe: &[u8]) -> Option<usize> {
    overlay_start_in(exe, exe.len())
}

/// 同 [`overlay_start`]，但 `head` 只需要是檔案開頭（含區段表）那一段，`file_len` 是整個檔案的長度。
pub fn overlay_start_in(head: &[u8], file_len: usize) -> Option<usize> {
    let exe = head;
    let u16_at = |i: usize| Some(u16::from_le_bytes(exe.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_le_bytes(exe.get(i..i + 4)?.try_into().ok()?));
    if exe.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(0x3C)? as usize;
    if exe.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let coff = pe + 4;
    let sections = u16_at(coff + 2)? as usize;
    let opt_size = u16_at(coff + 16)? as usize;
    let table = coff + 20 + opt_size;
    let mut end = 0usize;
    for i in 0..sections {
        let s = table + i * 40;
        let raw_size = u32_at(s + 16)? as usize;
        let raw_ptr = u32_at(s + 20)? as usize;
        end = end.max(raw_ptr.checked_add(raw_size)?);
    }
    (end <= file_len).then_some(end)
}

/// 把解壓後的資料拆成一個一個檔案，交給 `f` 處理。
pub fn for_each_file(
    mut r: impl Read,
    mut f: impl FnMut(&str, &mut dyn Read, u64) -> io::Result<()>,
) -> io::Result<()> {
    loop {
        let mut len = [0u8; 2];
        match r.read_exact(&mut len) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e),
        }
        let mut path = vec![0u8; u16::from_le_bytes(len) as usize];
        r.read_exact(&mut path)?;
        let path = String::from_utf8(path).map_err(|_| io::Error::other("路徑不是 UTF-8"))?;
        let mut size = [0u8; 8];
        r.read_exact(&mut size)?;
        let size = u64::from_le_bytes(size);
        let mut body = (&mut r).take(size);
        f(&path, &mut body, size)?;
        // 處理的人沒讀完也要跳過剩下的
        io::copy(&mut body, &mut io::sink())?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_round_trip() {
        let h = Header {
            codec: Codec::Zstd,
            raw_len: 123,
            packed_len: 45,
        };
        let p = Header::parse(&h.to_bytes()).unwrap();
        assert_eq!(p.codec, Codec::Zstd);
        assert_eq!((p.raw_len, p.packed_len), (123, 45));
    }

    #[test]
    fn overlay_of_own_test_binary_is_inside_file() {
        let exe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let start = overlay_start(&exe).unwrap();
        assert!(start > 0 && start <= exe.len());
    }
}
