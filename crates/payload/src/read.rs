//! 從 exe 找出負載、讀出檔案內容。

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use liblzma::read::XzDecoder;
use liblzma::stream::MtStreamBuilder;

use crate::format::{Codec, HEADER_LEN, Header};
use crate::manifest::{FileEntry, Manifest};
use crate::{PayloadError, pe};

/// 只讀檔案開頭這麼多來找 PE 區段表。
const HEAD_READ: u64 = 64 * 1024;
/// xz 解壓最多用這麼多記憶體（就算只用一個核心也超過就直接失敗）。壓縮等級 9
/// （加不加 extreme 都一樣）單核心只需要約 65 MB；擋掉要求超大字典、想吃光記憶體的壞資料。
const XZ_MEMLIMIT: u64 = 128 << 20;
/// 多核心解壓最多開幾個核心。實驗 11：4 核心解 448 MB 約 1.4 秒（單核心 3.7 秒）。
const XZ_MAX_THREADS: u32 = 4;
/// 多核心解壓的記憶體預算。超過的話 liblzma 自己少開幾個核心，最差退回單核心，
/// 不會失敗。等級 6、4 核心實測約 226 MB。
const XZ_THREADS_MEMLIMIT: u64 = 512 << 20;

/// 解析好的負載位置和清單。
#[derive(Debug)]
pub(crate) struct Layout {
    pub manifest: Manifest,
    pub stub_len: u64,
    pub data_offset: u64,
    pub data_len: u64,
    pub codec: Codec,
}

/// 一個找到的負載。
#[derive(Debug)]
pub struct Payload {
    path: PathBuf,
    layout: Layout,
}

/// 從 exe 找負載。沒有負載回傳 `Ok(None)`；有但壞掉回傳 `Err`。
///
/// 「沒有負載」是指程式本體後面（扣掉數位簽章）沒有任何資料。
/// 後面有資料但開頭標記不對，回傳 [`PayloadError::BadMagic`]。
pub fn open(exe: &Path) -> Result<Option<Payload>, PayloadError> {
    let mut f = File::open(exe)?;
    let len = f.metadata()?.len();
    Ok(parse(&mut f, len)?.map(|layout| Payload {
        path: exe.to_path_buf(),
        layout,
    }))
}

impl Payload {
    pub fn manifest(&self) -> &Manifest {
        &self.layout.manifest
    }

    /// 依清單順序一個一個給出檔案內容（串流解壓）。見 [`FileReader`]。
    pub fn files(&self) -> Result<FileReader<'_>, PayloadError> {
        let mut f = File::open(&self.path)?;
        f.seek(SeekFrom::Start(self.layout.data_offset))?;
        FileReader::new(&self.layout, BufReader::new(f))
    }

    /// 空殼段的長度（＝負載起點），用來切出 uninstall.exe。
    pub fn stub_len(&self) -> u64 {
        self.layout.stub_len
    }
}

pub(crate) fn parse<R: Read + Seek>(
    r: &mut R,
    file_len: u64,
) -> Result<Option<Layout>, PayloadError> {
    let head_len = usize::try_from(file_len.min(HEAD_READ)).map_err(|_| PayloadError::NotExe)?;
    let mut head = vec![0u8; head_len];
    r.seek(SeekFrom::Start(0))?;
    r.read_exact(&mut head)?;
    let (start, end) = pe::overlay_range(&head, file_len).ok_or(PayloadError::NotExe)?;
    let avail = end - start;
    if avail == 0 {
        return Ok(None);
    }

    r.seek(SeekFrom::Start(start))?;
    let mut hdr = [0u8; HEADER_LEN];
    if avail < HEADER_LEN as u64 {
        // 不夠一個檔頭：標記對得上就是被截斷，對不上就是別的東西。
        let n = avail as usize;
        r.read_exact(&mut hdr[..n])?;
        let m = n.min(8);
        return Err(if hdr[..m] == crate::MAGIC[..m] && n >= 8 {
            PayloadError::DataOutOfRange
        } else {
            PayloadError::BadMagic
        });
    }
    r.read_exact(&mut hdr)?;
    let h = Header::decode(&hdr)?;

    let manifest_off = start + HEADER_LEN as u64;
    let data_off = manifest_off + u64::from(h.manifest_len);
    if data_off > end {
        return Err(PayloadError::DataOutOfRange);
    }
    // manifest_len 已在 decode 限制在 16 MB 以內
    let mut json = vec![0u8; h.manifest_len as usize];
    r.read_exact(&mut json)?;
    if crc32fast::hash(&json) != h.manifest_crc {
        return Err(PayloadError::ManifestCrc);
    }
    let manifest: Manifest =
        serde_json::from_slice(&json).map_err(|e| PayloadError::ManifestInvalid(e.to_string()))?;
    manifest.validate()?;

    let data_end = data_off
        .checked_add(h.data_len)
        .ok_or(PayloadError::DataOutOfRange)?;
    if data_end > end {
        return Err(PayloadError::DataOutOfRange);
    }
    if h.codec == Codec::None && manifest.total_size() != Some(h.data_len) {
        return Err(PayloadError::BadHeader("不壓縮時資料長度要等於檔案總大小"));
    }
    Ok(Some(Layout {
        manifest,
        stub_len: start,
        data_offset: data_off,
        data_len: h.data_len,
        codec: h.codec,
    }))
}

enum Decoder<R: Read> {
    Plain(R),
    Xz(Box<XzDecoder<R>>),
}

impl<R: Read> Read for Decoder<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(r) => r.read(buf),
            Self::Xz(r) => r.read(buf),
        }
    }
}

struct Current {
    idx: usize,
    remaining: u64,
    hasher: crc32fast::Hasher,
}

/// 依清單順序讀出每個檔案。
///
/// 用法：一直呼叫 [`FileReader::next_file`] 直到回傳 `None`，**回傳 `None` 才算整份資料都驗證過**
/// （最後還會檢查解壓出來的資料沒有比清單多、壓縮資料的檢查碼正確）。
///
/// 每個檔案讀到結尾時核對大小和 CRC32，不符就在那次讀取回傳錯誤。
/// 沒讀完就換下一個檔案，會先把剩下的讀掉並核對。出過一次錯之後就不再給出任何東西。
pub struct FileReader<'a, R: Read = BufReader<File>> {
    entries: &'a [FileEntry],
    next: usize,
    dec: Decoder<io::Take<R>>,
    data_len: u64,
    cur: Option<Current>,
    done: bool,
}

/// [`FileReader::next_file`] 給出的東西：清單項目和它的內容。
pub type NextFile<'r, 'a, R> = Result<(&'a FileEntry, EntryReader<'r, 'a, R>), PayloadError>;

/// 一個檔案的內容。讀到 `Ok(0)` 時已經核對過大小和 CRC32。
pub struct EntryReader<'r, 'a, R: Read> {
    fr: &'r mut FileReader<'a, R>,
}

impl<R: Read> Read for EntryReader<'_, '_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.fr.read_cur(buf).map_err(|e| {
            self.fr.done = true;
            e.into_io()
        })
    }
}

impl<'a, R: Read> FileReader<'a, R> {
    /// `r` 要已經停在資料區的開頭。
    pub(crate) fn new(layout: &'a Layout, r: R) -> Result<Self, PayloadError> {
        let take = r.take(layout.data_len);
        let dec = match layout.codec {
            Codec::None => Decoder::Plain(take),
            Codec::Xz => {
                // 有切塊的 xz（任務單 049 之後）會分給好幾個核心解；只有一塊的
                // （舊的安裝檔）就跟以前一樣單核心解。
                let threads = std::thread::available_parallelism()
                    .map_or(1, |n| n.get().min(XZ_MAX_THREADS as usize) as u32);
                let stream = MtStreamBuilder::new()
                    .threads(threads)
                    .memlimit_threading(XZ_THREADS_MEMLIMIT)
                    .memlimit_stop(XZ_MEMLIMIT)
                    .decoder()
                    .map_err(|e| PayloadError::Decompress(e.to_string()))?;
                Decoder::Xz(Box::new(XzDecoder::new_stream(take, stream)))
            }
        };
        Ok(FileReader {
            entries: &layout.manifest.files,
            next: 0,
            dec,
            data_len: layout.data_len,
            cur: None,
            done: false,
        })
    }

    /// 下一個檔案。全部讀完而且驗證過回傳 `None`。
    pub fn next_file(&mut self) -> Option<NextFile<'_, 'a, R>> {
        if self.done {
            return None;
        }
        if let Err(e) = self.finish_current() {
            self.done = true;
            return Some(Err(e));
        }
        let Some(entry) = self.entries.get(self.next) else {
            self.done = true;
            return self.check_end().err().map(Err);
        };
        self.cur = Some(Current {
            idx: self.next,
            remaining: entry.size,
            hasher: crc32fast::Hasher::new(),
        });
        self.next += 1;
        Some(Ok((entry, EntryReader { fr: self })))
    }

    /// 讀目前這個檔案。讀到結尾的那一次（回傳 0 之前）核對 CRC32。
    fn read_cur(&mut self, buf: &mut [u8]) -> Result<usize, PayloadError> {
        let entries = self.entries;
        let Some(cur) = self.cur.as_mut() else {
            return Ok(0);
        };
        let entry = &entries[cur.idx];
        let mismatch = |reason| PayloadError::FileMismatch {
            path: entry.path.clone(),
            reason,
        };
        if cur.remaining == 0 {
            let ok = cur.hasher.clone().finalize() == entry.crc32;
            self.cur = None;
            return if ok {
                Ok(0)
            } else {
                Err(mismatch("CRC32 不符"))
            };
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let want = buf
            .len()
            .min(usize::try_from(cur.remaining).unwrap_or(usize::MAX));
        let got = self
            .dec
            .read(&mut buf[..want])
            .map_err(|e| PayloadError::Decompress(e.to_string()))?;
        if got == 0 {
            return Err(mismatch("資料比清單宣告的短"));
        }
        cur.hasher.update(&buf[..got]);
        cur.remaining -= got as u64;
        Ok(got)
    }

    fn finish_current(&mut self) -> Result<(), PayloadError> {
        let mut scratch = [0u8; 8192];
        while self.cur.is_some() {
            self.read_cur(&mut scratch)?;
        }
        Ok(())
    }

    /// 所有檔案都讀完之後：解壓出來的資料不能比清單多，壓縮資料要剛好用完。
    fn check_end(&mut self) -> Result<(), PayloadError> {
        let mut b = [0u8; 1];
        let n = self
            .dec
            .read(&mut b)
            .map_err(|e| PayloadError::Decompress(e.to_string()))?;
        if n != 0 {
            return Err(PayloadError::Decompress(
                "解壓出來的資料比清單宣告的多".into(),
            ));
        }
        if let Decoder::Xz(x) = &self.dec
            && x.total_in() != self.data_len
        {
            return Err(PayloadError::Decompress("壓縮資料後面有多餘的內容".into()));
        }
        Ok(())
    }
}
