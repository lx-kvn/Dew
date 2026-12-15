//! 寫出負載。給打包工具和測試用。

use std::io::{self, Read, Seek, SeekFrom, Write};

use liblzma::stream::{Check, MtStreamBuilder};
use liblzma::write::XzEncoder;

use crate::PayloadError;
use crate::format::{Codec, HEADER_LEN, Header, MAX_MANIFEST_LEN};
use crate::manifest::Manifest;

/// 寫負載的選項。
#[derive(Clone, Copy, Debug)]
pub struct WriteOptions {
    /// 正式發佈一律用 xz；`None` 只給測試。
    pub codec: Codec,
    /// xz 壓縮等級（0～9，可以再加 `liblzma::stream::PRESET_EXTREME`）。
    pub xz_preset: u32,
    /// 用幾個核心壓。0 是舊的單核心壓縮器（整條一塊）；1 以上會切成好幾塊
    /// （區塊大小用 liblzma 的預設，字典的 3 倍），安裝時才能多核心解壓。
    /// 不管哪種，出來的都是標準 xz，讀的程式都讀得懂。
    pub xz_threads: u32,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions {
            codec: Codec::Xz,
            // 等級 6、最多 4 核心：實驗 11 量到 448 MB 打包從 134 秒降到 35 秒、
            // 記憶體 678 → 506 MB，安裝檔大 12%；安裝時切好的區塊可以多核心解壓。
            // 不加 extreme：實驗 10 量到只小 0.1%，打包卻慢 25%（任務單 048）。
            xz_preset: 6,
            xz_threads: default_threads(),
        }
    }
}

/// 預設的壓縮核心數：這台電腦能同時跑幾個，最多 4 個。
/// 每多一個核心，打包就多吃一份壓縮器的記憶體（等級 6 約 100 MB）。
fn default_threads() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(4) as u32)
}

/// 用預設選項（xz 等級 6、多核心）寫出完整負載：檔頭＋清單＋壓縮資料。見 [`write_payload_with`]。
pub fn write_payload<W, R>(
    w: W,
    manifest: &Manifest,
    contents: impl IntoIterator<Item = R>,
) -> Result<(), PayloadError>
where
    W: Write + Seek,
    R: Read,
{
    write_payload_with(w, manifest, contents, &WriteOptions::default())
}

/// 從 `w` 目前的位置開始寫出完整負載。
///
/// `contents` 依清單 `files` 的順序給出每個檔案的內容；大小或 CRC32 跟清單不符就失敗。
/// 需要 `Seek`：資料區壓完才知道長度，寫完要回頭補檔頭。寫完後停在負載結尾。
pub fn write_payload_with<W, R>(
    w: W,
    manifest: &Manifest,
    contents: impl IntoIterator<Item = R>,
    opts: &WriteOptions,
) -> Result<(), PayloadError>
where
    W: Write + Seek,
    R: Read,
{
    manifest.validate()?;
    let json =
        serde_json::to_vec(manifest).map_err(|e| PayloadError::ManifestInvalid(e.to_string()))?;
    write_unchecked(w, manifest, &json, contents, opts)
}

/// 不檢查清單就寫出去。只有測試直接用（用來做「讀的時候也會擋」的壞資料）。
pub(crate) fn write_unchecked<W, R>(
    mut w: W,
    manifest: &Manifest,
    json: &[u8],
    contents: impl IntoIterator<Item = R>,
    opts: &WriteOptions,
) -> Result<(), PayloadError>
where
    W: Write + Seek,
    R: Read,
{
    let manifest_len = u32::try_from(json.len())
        .ok()
        .filter(|&n| n <= MAX_MANIFEST_LEN)
        .ok_or(PayloadError::ManifestTooLarge(json.len() as u64))?;
    let mut header = Header {
        manifest_len,
        manifest_crc: crc32fast::hash(json),
        codec: opts.codec,
        data_len: 0,
    };
    let start = w.stream_position()?;
    w.write_all(&header.encode())?;
    w.write_all(json)?;

    let data_start = w.stream_position()?;
    match opts.codec {
        Codec::None => write_files(&mut w, manifest, contents)?,
        Codec::Xz => {
            let mut enc = if opts.xz_threads == 0 {
                XzEncoder::new(&mut w, opts.xz_preset)
            } else {
                let stream = MtStreamBuilder::new()
                    .preset(opts.xz_preset)
                    .threads(opts.xz_threads)
                    .check(Check::Crc64)
                    .encoder()
                    .map_err(io::Error::from)?;
                XzEncoder::new_stream(&mut w, stream)
            };
            write_files(&mut enc, manifest, contents)?;
            enc.finish()?;
        }
    }
    let data_end = w.stream_position()?;
    debug_assert_eq!(data_start, start + HEADER_LEN as u64 + json.len() as u64);

    header.data_len = data_end - data_start;
    w.seek(SeekFrom::Start(start))?;
    w.write_all(&header.encode())?;
    w.seek(SeekFrom::Start(data_end))?;
    w.flush()?;
    Ok(())
}

fn write_files<W: Write, R: Read>(
    w: &mut W,
    manifest: &Manifest,
    contents: impl IntoIterator<Item = R>,
) -> Result<(), PayloadError> {
    let mut contents = contents.into_iter();
    let mut buf = vec![0u8; 64 * 1024];
    for entry in &manifest.files {
        let mismatch = |reason| PayloadError::FileMismatch {
            path: entry.path.clone(),
            reason,
        };
        let mut r = contents
            .next()
            .ok_or_else(|| mismatch("給的內容比清單少"))?;
        let mut hasher = crc32fast::Hasher::new();
        let mut n: u64 = 0;
        loop {
            let got = match r.read(&mut buf) {
                Ok(0) => break,
                Ok(got) => got,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            };
            n += got as u64;
            if n > entry.size {
                return Err(mismatch("內容比清單宣告的大"));
            }
            hasher.update(&buf[..got]);
            w.write_all(&buf[..got])?;
        }
        if n != entry.size {
            return Err(mismatch("內容比清單宣告的小"));
        }
        if hasher.finalize() != entry.crc32 {
            return Err(mismatch("CRC32 跟清單不符"));
        }
    }
    if contents.next().is_some() {
        return Err(PayloadError::ManifestInvalid("給的內容比清單多".into()));
    }
    Ok(())
}
