//! 雛形 C：只有命令列的打包工具。
//!
//! ```text
//! exp07-cli <資料夾> [--name 名稱] [--version 版本] [--publisher 發行者]
//!           [--main 主程式] [--icon 圖示.png] [--round] [-o 輸出.exe] [-y]
//! ```
//!
//! 沒給的欄位從主程式猜；猜不到、又是在終端機裡跑的話會問。開始前把要做的列出來，
//! 按 Enter 才做（`-y` 直接做）。**假打包，不寫任何檔案。**

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

const USAGE: &str = "用法：exp07-cli <資料夾> [--name 名稱] [--version 版本] [--publisher 發行者]
                 [--main 主程式] [--icon 圖示.png] [--round] [-o 輸出.exe] [-y]";

#[derive(Default)]
struct Args {
    dir: Option<PathBuf>,
    name: Option<String>,
    version: Option<String>,
    publisher: Option<String>,
    main: Option<String>,
    icon: Option<PathBuf>,
    round: bool,
    out: Option<PathBuf>,
    yes: bool,
}

fn parse() -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(s) = it.next() {
        let mut val = |flag: &str| it.next().ok_or(format!("{flag} 後面要接值"));
        match s.as_str() {
            "--name" => a.name = Some(val("--name")?),
            "--version" => a.version = Some(val("--version")?),
            "--publisher" => a.publisher = Some(val("--publisher")?),
            "--main" => a.main = Some(val("--main")?.replace('\\', "/")),
            "--icon" => a.icon = Some(val("--icon")?.into()),
            "--round" => a.round = true,
            "-o" | "--out" => a.out = Some(val("-o")?.into()),
            "-y" | "--yes" => a.yes = true,
            "-h" | "--help" => return Err(String::new()),
            s if s.starts_with('-') => return Err(format!("不認得的選項：{s}")),
            _ if a.dir.is_none() => a.dir = Some(s.into()),
            _ => return Err(format!("多了一個參數：{s}")),
        }
    }
    Ok(a)
}

fn ask(label: &str) -> Option<String> {
    print!("{label}：");
    std::io::stdout().flush().ok()?;
    let mut s = String::new();
    std::io::stdin().read_line(&mut s).ok()?;
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn row(label: &str, value: &str, note: &str) {
    // 中文標籤兩個字寬，對齊用全形空白補
    let pad = 4usize.saturating_sub(label.chars().count());
    let note = if note.is_empty() {
        String::new()
    } else {
        format!("  \x1b[2m{note}\x1b[0m")
    };
    println!("  {label}{}  {value}{note}", "\u{3000}".repeat(pad));
}

fn run() -> Result<(), String> {
    let a = parse().map_err(|e| {
        if e.is_empty() {
            USAGE.to_string()
        } else {
            format!("{e}\n\n{USAGE}")
        }
    })?;
    let tty = std::io::stdin().is_terminal();
    let dir = match a.dir {
        Some(d) => d,
        None if tty => ask("要打包的資料夾").map(PathBuf::from).ok_or(USAGE)?,
        None => return Err(USAGE.into()),
    };
    let scan = common::scan(&dir).map_err(|e| format!("讀不了「{}」：{e}", dir.display()))?;
    if scan.exes.is_empty() {
        return Err(format!("「{}」裡沒有任何 .exe", dir.display()));
    }

    let (main, main_note) = match &a.main {
        Some(m) => {
            let i = scan
                .exes
                .iter()
                .position(|e| e.eq_ignore_ascii_case(m))
                .ok_or_else(|| format!("資料夾裡沒有「{m}」。有的是：{}", scan.exes.join("、")))?;
            (i, "")
        }
        None => (
            scan.guess_main().unwrap_or(0),
            if scan.exes.len() > 1 {
                "猜的，用 --main 改"
            } else {
                ""
            },
        ),
    };
    let exe = scan.main_path(main);

    let (name, name_note) = match a.name {
        Some(n) => (n, ""),
        None => {
            let g = scan.guess_name(main);
            if g.is_empty() {
                (ask("程式名稱").ok_or("沒有程式名稱，用 --name 指定")?, "")
            } else {
                (g, "從主程式讀的，用 --name 改")
            }
        }
    };
    let (version, ver_note) = match a.version {
        Some(v) => (v, ""),
        None => match common::exe_version(&exe) {
            Some(v) => (v, "從主程式讀的，用 --version 改"),
            None if tty => (ask("版本").ok_or("沒有版本，用 --version 指定")?, ""),
            None => return Err("主程式讀不到版本，用 --version 指定".into()),
        },
    };

    let icon_src = match &a.icon {
        Some(p) => {
            common::icon_from_png(p).ok_or(format!("「{}」不是能讀的 PNG", p.display()))?;
            format!("{}", p.display())
        }
        None => match common::icon_from_exe(&exe) {
            Some(_) => "從主程式挖".into(),
            None => "主程式沒有圖示，用一般的程式圖示".into(),
        },
    };
    let out = a
        .out
        .unwrap_or_else(|| PathBuf::from(common::default_output_name(&name, &version)));

    println!();
    row(
        "來源",
        &format!(
            "{}（{} 個檔案，{}）",
            dir.display(),
            scan.files,
            common::fmt_size(scan.bytes)
        ),
        "",
    );
    row("名稱", &name, name_note);
    row("版本", &version, ver_note);
    if let Some(p) = &a.publisher {
        row("發行者", p, "");
    }
    row("主程式", &scan.exes[main], main_note);
    row(
        "圖示",
        &icon_src,
        if a.icon.is_none() {
            "--icon 換一張 PNG"
        } else {
            ""
        },
    );
    row(
        "圓角",
        if a.round { "套用" } else { "不套用" },
        if a.round { "" } else { "--round 套用" },
    );
    row("輸出", &out.display().to_string(), "");
    println!();

    if !a.yes && tty {
        print!("按 Enter 開始製作，Ctrl+C 取消");
        std::io::stdout().flush().ok();
        let mut s = String::new();
        std::io::stdin().read_line(&mut s).ok();
    }

    let mut last = String::new();
    common::fake_pack(&scan, |p, label| {
        let n = (p * 24.0).round() as usize;
        // 中文一個字佔兩格，用全形空白補到 7 個字寬
        let pad = "\u{3000}".repeat(7usize.saturating_sub(label.chars().count()));
        let line = format!(
            "\r  {label}{pad}{}{} {:>3.0}%",
            "█".repeat(n),
            "░".repeat(24 - n),
            p * 100.0
        );
        if line != last {
            print!("{line}\x1b[K");
            std::io::stdout().flush().ok();
            last = line;
        }
        true
    })?;
    println!(
        "\r  已製作好安裝檔：{}\x1b[K\n  （雛形是假打包，沒有真的寫出檔案）",
        absolute(&out).display()
    );
    Ok(())
}

fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

fn main() -> ExitCode {
    // SAFETY: 主執行緒一開始初始化 COM 一次
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
