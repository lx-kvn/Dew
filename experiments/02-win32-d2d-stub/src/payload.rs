//! 找負載、解壓。跟實驗 01 的空殼同一套做法。

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use format::{Codec, HEADER_LEN, Header};

pub struct Payload {
    pub exe: PathBuf,
    pub offset: u64,
    pub header: Header,
}

pub fn find() -> io::Result<Option<Payload>> {
    let exe = std::env::current_exe()?;
    let mut f = File::open(&exe)?;
    let mut head = vec![0u8; 64 * 1024];
    let n = f.read(&mut head)?;
    let len = f.metadata()?.len() as usize;
    let Some(start) = format::overlay_start_in(&head[..n], len) else {
        return Ok(None);
    };
    f.seek(SeekFrom::Start(start as u64))?;
    let mut hb = [0u8; HEADER_LEN];
    if f.read_exact(&mut hb).is_err() {
        return Ok(None);
    }
    Ok(Header::parse(&hb).map(|header| Payload {
        exe,
        offset: start as u64,
        header,
    }))
}

fn decoder<'a>(codec: Codec, r: impl Read + 'a) -> io::Result<Box<dyn Read + 'a>> {
    match codec {
        Codec::None => Ok(Box::new(r)),
        #[cfg(feature = "deflate")]
        Codec::Deflate => Ok(Box::new(flate2::read::DeflateDecoder::new(r))),
        #[cfg(feature = "zstd")]
        Codec::Zstd => Ok(Box::new(
            ruzstd::decoding::StreamingDecoder::new(r)
                .map_err(|e| io::Error::other(e.to_string()))?,
        )),
        #[cfg(feature = "xz")]
        Codec::Xz => Ok(Box::new(liblzma::read::XzDecoder::new(r))),
        #[allow(unreachable_patterns)] // 有些解壓方式沒編進這個空殼
        other => Err(io::Error::other(format!(
            "這個空殼沒有編進 {} 解壓",
            other.name()
        ))),
    }
}

pub struct Extracted {
    pub files: usize,
    pub bytes: u64,
    pub elapsed: Duration,
}

pub fn extract(p: &Payload, dest: &Path) -> io::Result<Extracted> {
    let t = Instant::now();
    let mut f = File::open(&p.exe)?;
    f.seek(SeekFrom::Start(p.offset + HEADER_LEN as u64))?;
    let packed = BufReader::with_capacity(1 << 20, f).take(p.header.packed_len);
    let raw = BufReader::with_capacity(1 << 20, decoder(p.header.codec, packed)?);
    let (mut files, mut bytes) = (0usize, 0u64);
    format::for_each_file(raw, |rel, body, _| {
        if rel.split('/').any(|c| c == ".." || c.is_empty()) || rel.contains(':') {
            return Err(io::Error::other(format!("不合法的路徑：{rel}")));
        }
        let out = dest.join(rel);
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut w = BufWriter::with_capacity(1 << 20, File::create(out)?);
        bytes += io::copy(body, &mut w)?;
        w.flush()?;
        files += 1;
        Ok(())
    })?;
    Ok(Extracted {
        files,
        bytes,
        elapsed: t.elapsed(),
    })
}

pub fn mb(b: u64) -> String {
    format!("{:.1} MB", b as f64 / 1_048_576.0)
}
