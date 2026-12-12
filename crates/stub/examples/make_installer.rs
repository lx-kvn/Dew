//! 做安裝檔的小工具（手動測試用，不是正式的打包工具）。
//!
//! ```text
//! make_installer <空殼 exe> <來源資料夾> <輸出 exe> <app_id> <app_name> <版本> <主程式相對路徑>
//! ```
//!
//! 把來源資料夾整個（遞迴、依路徑排序）打進負載，接在空殼 exe 後面。
//! `app_id` 要是 32 個小寫十六進位字元；主程式相對路徑用 `/` 分隔。
//! 安裝資料夾名取來源資料夾的名字（不是 ASCII 就用 `App`）。

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use payload::{FileEntry, Manifest};

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    for e in fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            collect(root, &p, out)?;
        } else {
            let rel = p
                .strip_prefix(root)
                .expect("一定在根底下")
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            out.push((rel, p));
        }
    }
    Ok(())
}

fn crc_and_size(p: &Path) -> io::Result<(u32, u64)> {
    let mut f = File::open(p)?;
    let mut h = crc32fast::Hasher::new();
    let n = io::copy(&mut f, &mut HasherWriter(&mut h))?;
    Ok((h.finalize(), n))
}

struct HasherWriter<'a>(&'a mut crc32fast::Hasher);

impl io::Write for HasherWriter<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.update(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn run() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() != 7 {
        return Err("用法：make_installer <空殼 exe> <來源資料夾> <輸出 exe> <app_id> <app_name> <版本> <主程式相對路徑>".into());
    }
    let (stub, src, out) = (Path::new(&a[0]), Path::new(&a[1]), Path::new(&a[2]));
    let err = |what: &str, e: &dyn std::fmt::Display| format!("{what}：{e}");

    let mut files = Vec::new();
    collect(src, src, &mut files).map_err(|e| err("讀來源資料夾失敗", &e))?;
    files.sort_by(|x, y| x.0.cmp(&y.0));

    let mut entries = Vec::new();
    for (rel, p) in &files {
        let (crc32, size) = crc_and_size(p).map_err(|e| err(&format!("讀 {rel} 失敗"), &e))?;
        entries.push(FileEntry {
            path: rel.clone(),
            size,
            crc32,
        });
    }
    let folder = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| n.is_ascii())
        .unwrap_or_else(|| "App".into());
    let manifest = Manifest {
        app_id: a[3].clone(),
        app_name: a[4].clone(),
        app_version: a[5].clone(),
        publisher: String::new(),
        folder_name: folder,
        main_exe: a[6].clone(),
        files: entries,
        icon_png: None,
    };

    let mut f = File::create(out).map_err(|e| err("建立輸出檔失敗", &e))?;
    let stub_bytes = fs::read(stub).map_err(|e| err("讀空殼失敗", &e))?;
    io::Write::write_all(&mut f, &stub_bytes).map_err(|e| err("寫空殼失敗", &e))?;
    let contents = files
        .iter()
        .map(|(_, p)| File::open(p).expect("來源檔案打不開"));
    payload::write_payload(&mut f, &manifest, contents).map_err(|e| err("寫負載失敗", &e))?;
    println!(
        "完成：{} 個檔案，輸出 {}",
        manifest.files.len(),
        out.display()
    );
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
