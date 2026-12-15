//! 實驗 10：負載的 xz 壓縮設定（等級、多核心）對打包時間、大小、記憶體、解壓時間的影響。
//!
//! 一次只做一件事，每件事一個程序，這樣量到的記憶體最高值只算那一件：
//!
//! ```text
//! exp10 c <來源資料夾> <輸出檔> <等級 0-9> <extreme 0/1> <執行緒 0=單核心> [區塊 MB，0=預設]
//! exp10 d <壓縮檔> <執行緒 0=單核心>
//! ```
//!
//! 壓縮跟正式的打包一樣：檔案照相對路徑排序後接成一整條、壓成一個 xz（solid），
//! 從磁碟一邊讀一邊壓，不整個讀進記憶體。解壓寫到 `io::sink`，只量解壓本身。
//! 輸出一行 `key=value`，給 `run.ps1` 收。

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use liblzma::read::XzDecoder;
use liblzma::stream::{Check, MtStreamBuilder, PRESET_EXTREME, Stream};
use liblzma::write::XzEncoder;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::GetCurrentProcess;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("c") if args.len() == 6 || args.len() == 7 => compress(
            Path::new(&args[1]),
            Path::new(&args[2]),
            args[3].parse().expect("等級"),
            args[4] == "1",
            args[5].parse().expect("執行緒"),
            args.get(6).map_or(0, |b| b.parse().expect("區塊")),
        ),
        Some("d") if args.len() == 3 => {
            decompress(Path::new(&args[1]), args[2].parse().expect("執行緒"))
        }
        _ => {
            eprintln!("用法見 src/main.rs 開頭");
            std::process::exit(2);
        }
    };
    if let Err(e) = r {
        eprintln!("失敗：{e}");
        std::process::exit(1);
    }
}

fn files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d)? {
            let e = e?;
            let t = e.file_type()?;
            if t.is_dir() {
                stack.push(e.path());
            } else if t.is_file() {
                out.push(e.path());
            }
        }
    }
    out.sort();
    Ok(out)
}

fn compress(
    src: &Path,
    out: &Path,
    level: u32,
    extreme: bool,
    threads: u32,
    block_mb: u64,
) -> io::Result<()> {
    let preset = level | if extreme { PRESET_EXTREME } else { 0 };
    let list = files(src)?;
    let t0 = Instant::now();
    let w = BufWriter::new(File::create(out)?);
    let stream = if threads == 0 {
        Stream::new_easy_encoder(preset, Check::Crc64)?
    } else {
        // 區塊大小 0 是預設（字典的 3 倍：等級 9 是 192 MB，448 MB 只切得出 3 塊）
        let mut b = MtStreamBuilder::new();
        b.preset(preset).threads(threads).check(Check::Crc64);
        if block_mb > 0 {
            b.block_size(block_mb << 20);
        }
        b.encoder()?
    };
    let mut enc = XzEncoder::new_stream(w, stream);
    let mut raw = 0u64;
    let mut buf = vec![0u8; 1 << 20];
    for p in &list {
        let mut r = File::open(p)?;
        loop {
            let n = r.read(&mut buf)?;
            if n == 0 {
                break;
            }
            raw += n as u64;
            enc.write_all(&buf[..n])?;
        }
    }
    enc.finish()?.flush()?;
    let secs = t0.elapsed().as_secs_f64();
    let size = fs::metadata(out)?.len();
    println!(
        "mode=c block_mb={block_mb} files={} raw={raw} size={size} ratio={:.4} secs={secs:.2} peak_mb={:.0}",
        list.len(),
        size as f64 / raw as f64,
        peak_mb()
    );
    Ok(())
}

fn decompress(input: &Path, threads: u32) -> io::Result<()> {
    let t0 = Instant::now();
    let r = BufReader::new(File::open(input)?);
    let stream = if threads == 0 {
        // 跟空殼一樣的解壓器（payload/src/read.rs）
        Stream::new_stream_decoder(u64::MAX, 0)?
    } else {
        MtStreamBuilder::new()
            .threads(threads)
            .memlimit_threading(u64::MAX)
            .memlimit_stop(u64::MAX)
            .decoder()?
    };
    let mut dec = XzDecoder::new_stream(r, stream);
    let n = io::copy(&mut dec, &mut io::sink())?;
    println!(
        "mode=d threads={threads} out={n} secs={:.2} peak_mb={:.0}",
        t0.elapsed().as_secs_f64(),
        peak_mb()
    );
    Ok(())
}

fn peak_mb() -> f64 {
    let mut c = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: c 是區域變數，cb 填了正確的大小
    unsafe {
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb);
    }
    c.PeakWorkingSetSize as f64 / (1024.0 * 1024.0)
}
