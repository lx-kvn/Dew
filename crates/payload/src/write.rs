//! 寫出負載。給打包工具和測試用。

use std::io::{self, Read, Seek, SeekFrom, Write};

use liblzma::stream::{Action, Check, MtStreamBuilder, Status, Stream};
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
///
/// `xz_threads` 大於 0 時，壓縮途中大約每 0.1 秒以內會呼叫一次 `w.flush()`。`flush`
/// 傳回錯誤就停止壓縮並傳回該錯誤，呼叫的人可以用這個方法中途停止。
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
        Codec::Xz if opts.xz_threads == 0 => {
            let mut enc = XzEncoder::new(&mut w, opts.xz_preset);
            write_files(&mut enc, manifest, contents)?;
            enc.finish()?;
        }
        Codec::Xz => {
            let mut enc = MtEncoder::new(&mut w, opts)?;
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

/// 多核心壓縮。直接驅動 [`Stream`]，不使用 `XzEncoder`。
///
/// `XzEncoder` 在釋放時會嘗試完成剩下的壓縮，發生錯誤之後仍然要等好幾秒。這個型別沒有
/// 自己的 `Drop`，發生錯誤時由 `Stream` 的釋放直接停止壓縮。
struct MtEncoder<W: Write> {
    w: W,
    stream: Stream,
    out: Vec<u8>,
}

impl<W: Write> MtEncoder<W> {
    fn new(w: W, opts: &WriteOptions) -> io::Result<Self> {
        let stream = MtStreamBuilder::new()
            .preset(opts.xz_preset)
            .threads(opts.xz_threads)
            .check(Check::Crc64)
            // 讓每次呼叫定期返回，呼叫的人才有機會用 `flush` 停止壓縮。
            .timeout_ms(100)
            .encoder()
            .map_err(io::Error::from)?;
        Ok(MtEncoder {
            w,
            stream,
            out: Vec::with_capacity(32 * 1024),
        })
    }

    /// 呼叫一次 `Stream`，寫出產生的資料，再呼叫 `flush`。傳回讀取的位元組數和狀態。
    /// 逾時的呼叫可能沒有讀取或產生任何資料，由呼叫的人繼續呼叫。
    fn step(&mut self, input: &[u8], action: Action) -> io::Result<(usize, Status)> {
        let before = self.stream.total_in();
        let status = self
            .stream
            .process_vec(input, &mut self.out, action)
            .map_err(io::Error::from)?;
        let used = (self.stream.total_in() - before) as usize;
        self.w.write_all(&self.out)?;
        self.out.clear();
        // 資料已經交給壓縮器，這裡傳回 `Interrupted` 的話 `write_all` 會重送同一段資料，
        // 所以在這裡重試。
        while let Err(e) = self.w.flush() {
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
        Ok((used, status))
    }

    fn finish(mut self) -> io::Result<()> {
        while !matches!(self.step(&[], Action::Finish)?.1, Status::StreamEnd) {}
        Ok(())
    }
}

impl<W: Write> Write for MtEncoder<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            let (used, _) = self.step(buf, Action::Run)?;
            // 傳回 0 會被當成寫入失敗。
            if used > 0 {
                return Ok(used);
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.w.flush()
    }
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
