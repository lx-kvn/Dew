//! 實驗 01 的打包小工具：把一個資料夾壓縮後接到空殼後面。
//!
//!   pack <空殼.exe> <要裝的資料夾> <輸出.exe> <none|deflate|zstd|xz>
//!
//! 輸出一行統計：解壓後大小、壓縮後大小、壓縮花多久。

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use format::{Codec, Header};

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            collect(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [stub, input, output, codec] = a.as_slice() else {
        eprintln!("用法：pack <空殼.exe> <要裝的資料夾> <輸出.exe> <none|deflate|zstd|xz>");
        std::process::exit(2);
    };
    let codec = match codec.as_str() {
        "none" => Codec::None,
        "deflate" => Codec::Deflate,
        "zstd" => Codec::Zstd,
        "xz" => Codec::Xz,
        _ => {
            eprintln!("不認得的壓縮方式：{codec}");
            std::process::exit(2);
        }
    };

    // 解壓後的樣子：一連串（路徑、大小、內容）
    let root = PathBuf::from(input);
    let mut files = Vec::new();
    collect(&root, &mut files)?;
    files.sort();
    let mut raw = Vec::new();
    for f in &files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let body = std::fs::read(f)?;
        raw.extend_from_slice(&(rel.len() as u16).to_le_bytes());
        raw.extend_from_slice(rel.as_bytes());
        raw.extend_from_slice(&(body.len() as u64).to_le_bytes());
        raw.extend_from_slice(&body);
    }

    let t = Instant::now();
    let packed = match codec {
        Codec::None => raw.clone(),
        Codec::Deflate => {
            let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
            e.write_all(&raw)?;
            e.finish()?
        }
        Codec::Zstd => zstd::stream::encode_all(&raw[..], 19)?,
        Codec::Xz => {
            let mut e =
                liblzma::write::XzEncoder::new(Vec::new(), 9 | liblzma::stream::PRESET_EXTREME);
            e.write_all(&raw)?;
            e.finish()?
        }
    };
    let pack_ms = t.elapsed().as_secs_f64() * 1000.0;

    let stub_bytes = std::fs::read(stub)?;
    let start =
        format::overlay_start(&stub_bytes).ok_or_else(|| io::Error::other("空殼不是正常的 exe"))?;
    if start != stub_bytes.len() {
        eprintln!(
            "注意：空殼後面原本就有 {} 位元組，丟掉",
            stub_bytes.len() - start
        );
    }

    let mut out = std::fs::File::create(output)?;
    out.write_all(&stub_bytes[..start])?;
    out.write_all(
        &Header {
            codec,
            raw_len: raw.len() as u64,
            packed_len: packed.len() as u64,
        }
        .to_bytes(),
    )?;
    out.write_all(&packed)?;

    println!(
        "codec={} files={} raw={} packed={} ratio={:.1}% stub={} total={} pack_ms={:.0}",
        codec.name(),
        files.len(),
        raw.len(),
        packed.len(),
        packed.len() as f64 * 100.0 / raw.len().max(1) as f64,
        start,
        start + format::HEADER_LEN + packed.len(),
        pack_ms
    );
    Ok(())
}
