//! 固定檔頭（明碼，little-endian），共 33 bytes：
//!
//! ```text
//! magic        8 bytes   b"DSPAYLD\0"
//! version      u32       1
//! flags        u32       0（保留）
//! manifest_len u32       清單的長度
//! manifest_crc u32       清單的 CRC32
//! data_codec   u8        2 = xz；0 = 不壓縮（只給測試用）
//! data_len     u64       資料區（壓縮後）的長度
//! ```

use crate::PayloadError;

/// 負載開頭的固定標記。不跟專案名稱綁。
pub const MAGIC: [u8; 8] = *b"DSPAYLD\0";
/// 目前的格式版本。
pub const VERSION: u32 = 1;
/// 固定檔頭的長度。
pub const HEADER_LEN: usize = 33;
/// 清單長度上限（16 MB）。
pub const MAX_MANIFEST_LEN: u32 = 16 << 20;

/// 資料區的壓縮方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Codec {
    /// 不壓縮，只給測試用。
    None = 0,
    Xz = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Header {
    pub manifest_len: u32,
    pub manifest_crc: u32,
    pub codec: Codec,
    pub data_len: u64,
}

impl Header {
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut b = [0u8; HEADER_LEN];
        b[0..8].copy_from_slice(&MAGIC);
        b[8..12].copy_from_slice(&VERSION.to_le_bytes());
        // 12..16 是 flags，保留為 0
        b[16..20].copy_from_slice(&self.manifest_len.to_le_bytes());
        b[20..24].copy_from_slice(&self.manifest_crc.to_le_bytes());
        b[24] = self.codec as u8;
        b[25..33].copy_from_slice(&self.data_len.to_le_bytes());
        b
    }

    pub fn decode(b: &[u8; HEADER_LEN]) -> Result<Header, PayloadError> {
        let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        if b[0..8] != MAGIC {
            return Err(PayloadError::BadMagic);
        }
        match u32_at(8) {
            0 => return Err(PayloadError::BadHeader("版本號是 0")),
            VERSION => {}
            v => return Err(PayloadError::VersionTooNew(v)),
        }
        if u32_at(12) != 0 {
            return Err(PayloadError::BadHeader("保留欄位不是 0"));
        }
        let manifest_len = u32_at(16);
        if manifest_len > MAX_MANIFEST_LEN {
            return Err(PayloadError::ManifestTooLarge(manifest_len.into()));
        }
        let codec = match b[24] {
            0 => Codec::None,
            2 => Codec::Xz,
            _ => return Err(PayloadError::BadHeader("不認得的壓縮方式")),
        };
        let mut len = [0u8; 8];
        len.copy_from_slice(&b[25..33]);
        Ok(Header {
            manifest_len,
            manifest_crc: u32_at(20),
            codec,
            data_len: u64::from_le_bytes(len),
        })
    }
}
