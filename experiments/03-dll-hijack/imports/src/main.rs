//! 讀 PE 檔的匯入表，列出它匯入的 DLL 名稱（不下載任何工具）。
//!
//! 用法：`imports [--funcs] <exe>`（`--funcs` 連每個 DLL 匯入的函式名稱一起列）。一般匯入和延遲載入匯入都會列。

use std::{env, fs, process::ExitCode};

fn u16at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn u32at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

struct Section {
    va: u32,
    vsize: u32,
    raw: u32,
}

fn rva_to_off(secs: &[Section], rva: u32) -> Option<usize> {
    secs.iter()
        .find(|s| rva >= s.va && rva < s.va + s.vsize)
        .map(|s| (rva - s.va + s.raw) as usize)
}

fn cstr(b: &[u8], off: usize) -> String {
    let end = b[off..].iter().position(|&c| c == 0).unwrap_or(0);
    String::from_utf8_lossy(&b[off..off + end]).into_owned()
}

fn run(path: &str, funcs: bool) -> Option<Vec<String>> {
    let b = fs::read(path).ok()?;
    let pe = u32at(&b, 0x3c)? as usize;
    if b.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let nsec = u16at(&b, pe + 6)? as usize;
    let opt_size = u16at(&b, pe + 20)? as usize;
    let opt = pe + 24;
    let magic = u16at(&b, opt)?;
    // 資料目錄的起點：PE32 是 96，PE32+ 是 112。
    let dd = opt + if magic == 0x20b { 112 } else { 96 };
    let sec0 = opt + opt_size;
    let secs: Vec<Section> = (0..nsec)
        .map(|i| {
            let s = sec0 + i * 40;
            Some(Section {
                va: u32at(&b, s + 12)?,
                vsize: u32at(&b, s + 8)?,
                raw: u32at(&b, s + 20)?,
            })
        })
        .collect::<Option<_>>()?;

    let mut names = Vec::new();
    // 第 1 項：一般匯入表（每筆 20 bytes，Name 在 +12）。
    let imp = u32at(&b, dd + 8)?;
    if imp != 0 {
        let mut o = rva_to_off(&secs, imp)?;
        loop {
            let name_rva = u32at(&b, o + 12)?;
            if name_rva == 0 {
                break;
            }
            let mut line = cstr(&b, rva_to_off(&secs, name_rva)?);
            if funcs {
                // 匯入名稱表（OriginalFirstThunk）：PE32+ 每格 8 bytes，最高位是 1 代表用序號匯入。
                let thunk = u32at(&b, o)?;
                let mut t = rva_to_off(&secs, thunk)?;
                let step = if magic == 0x20b { 8 } else { 4 };
                let mut fns = Vec::new();
                loop {
                    let v = u32at(&b, t)?;
                    if v == 0 && (step == 4 || u32at(&b, t + 4)? == 0) {
                        break;
                    }
                    if step == 8 && u32at(&b, t + 4)? & 0x8000_0000 != 0
                        || step == 4 && v & 0x8000_0000 != 0
                    {
                        fns.push(format!("#{}", v & 0xffff));
                    } else {
                        fns.push(cstr(&b, rva_to_off(&secs, v)? + 2));
                    }
                    t += step;
                }
                line = format!("{line}: {}", fns.join(" "));
            }
            names.push(line);
            o += 20;
        }
    }
    // 第 13 項：延遲載入匯入表（每筆 32 bytes，Name 在 +4）。
    let delay = u32at(&b, dd + 13 * 8)?;
    if delay != 0 {
        let mut o = rva_to_off(&secs, delay)?;
        loop {
            let name_rva = u32at(&b, o + 4)?;
            if name_rva == 0 {
                break;
            }
            names.push(format!(
                "{} (延遲載入)",
                cstr(&b, rva_to_off(&secs, name_rva)?)
            ));
            o += 32;
        }
    }
    Some(names)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let funcs = args.iter().any(|a| a == "--funcs");
    let Some(path) = args.iter().find(|a| *a != "--funcs") else {
        eprintln!("用法：imports [--funcs] <exe>");
        return ExitCode::from(2);
    };
    match run(path, funcs) {
        Some(names) => {
            for n in names {
                println!("{n}");
            }
            ExitCode::SUCCESS
        }
        None => {
            eprintln!("讀不懂這個 PE 檔：{path}");
            ExitCode::from(1)
        }
    }
}
