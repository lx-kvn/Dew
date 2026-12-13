//! 做安裝檔的小工具（手動測試用，不是正式的打包工具）。實際的打包在 `builder` crate（任務單 030）。
//!
//! ```text
//! make_installer [--icon <PNG 檔>] [--folder <安裝資料夾名>] <空殼 exe> <來源資料夾> <輸出 exe> <app_id> <app_name> <版本> <主程式相對路徑>
//! ```
//!
//! 把來源資料夾整個（遞迴、依路徑排序）打進負載，接在空殼 exe 後面。
//! `app_id` 要是 32 個小寫十六進位字元；主程式相對路徑用 `/` 分隔。
//! 安裝資料夾名（任務單 029）：有給 `--folder` 就用它；沒給就從 `app_name` 取，
//! 只留 ASCII、拿掉 Windows 不准的字元，取不出來就用 `App`。合不合格最後由 `Manifest::validate` 決定。
//!
//! 程式圖示（任務單 018）：有給 `--icon` 就直接放那張 PNG；沒給就從主程式挖 256 px 的圖示
//! 轉成 PNG，挖不到就不放（畫面會用一般的程式圖示）。

use std::path::{Path, PathBuf};

use builder::{IconSource, Plan};

/// 拿掉 `flag <值>` 這一對，回傳值；有 flag 沒值是錯誤。
fn take_opt(a: &mut Vec<String>, flag: &str, what: &str) -> Result<Option<String>, String> {
    match a.iter().position(|x| x == flag) {
        Some(i) if i + 1 < a.len() => {
            let v = a.remove(i + 1);
            a.remove(i);
            Ok(Some(v))
        }
        Some(_) => Err(format!("{flag} 後面要接{what}")),
        None => Ok(None),
    }
}

fn run() -> Result<(), String> {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let icon_arg = take_opt(&mut a, "--icon", " PNG 檔")?.map(PathBuf::from);
    let folder_arg = take_opt(&mut a, "--folder", "安裝資料夾名")?;
    if a.len() != 7 {
        return Err("用法：make_installer [--icon <PNG 檔>] [--folder <安裝資料夾名>] <空殼 exe> <來源資料夾> <輸出 exe> <app_id> <app_name> <版本> <主程式相對路徑>".into());
    }
    let (stub, src, out) = (Path::new(&a[0]), Path::new(&a[1]), Path::new(&a[2]));

    let folder = match folder_arg {
        Some(f) => f,
        None => builder::folder_from_name(&a[4]).unwrap_or_else(|| {
            println!("程式名稱取不出安裝資料夾名，用 App；要換名字用 --folder");
            "App".into()
        }),
    };
    println!("安裝資料夾：{folder}");
    let plan = Plan {
        source: src.to_path_buf(),
        app_id: a[3].clone(),
        app_name: a[4].clone(),
        app_version: a[5].clone(),
        publisher: String::new(),
        folder_name: folder,
        main_exe: a[6].clone(),
        icon: match icon_arg {
            Some(p) => IconSource::Png(p),
            None => IconSource::FromMainExe,
        },
    };
    let summary = builder::build(&plan, stub, out, &mut |_| {}).map_err(|e| e.to_string())?;
    match summary.icon_png_len {
        Some(n) => println!("圖示：PNG {n} bytes"),
        None => println!("主程式裡挖不到圖示，不放"),
    }
    println!(
        "完成：{} 個檔案，輸出 {}",
        summary.file_count,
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
