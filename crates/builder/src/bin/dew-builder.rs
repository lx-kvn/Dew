//! `dew`：打包命令列（任務單 034）。給自動化用，**不問問題**。
//! 編譯出來的檔名是 `dew-builder.exe`，由 `scripts/dist.ps1` 改名為 `dew.exe`（任務單 125）。
//!
//! ```text
//! dew init  <來源資料夾> -o <設定檔> [--id <可讀 ID>] [--name …] [--publisher …]
//!           [--main …] [--icon <PNG>] [--round-icon] [--folder <安裝資料夾名>]
//!           [--conflict-folder-name <名稱>] [--scope <user|machine>] [--lock-scope]
//! dew build <設定檔> [--source <來源資料夾>] [--version <版本>] [-o <輸出 exe>] [--stub <空殼 exe>]
//! ```
//!
//! 結束代碼：成功 0、使用錯誤 2、打包失敗 1。

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use builder::{BuildConfig, IconSource, Progress};
use payload::InstallScope;

const USAGE: &str = "\
用法：
  dew init  <來源資料夾> -o <設定檔> [--id <可讀 ID>] [--name <名稱>] [--publisher <發行者>]
            [--main <主程式相對路徑>] [--icon <PNG>] [--round-icon]
            [--folder <安裝資料夾名>] [--conflict-folder-name <名稱>]
            [--scope <user|machine>] [--lock-scope]
  dew build <設定檔> [--source <來源資料夾>] [--version <版本>] [-o <輸出 exe>] [--stub <空殼 exe>]

init   掃描來源資料夾、猜好值，寫出設定檔（已經存在就不覆蓋）。
       --round-icon 把圖示切成 Apple 的圓角方形（預設不切）。
       --scope 設定安裝檔預設的範圍，machine 是裝給整台電腦。--lock-scope 讓安裝的人不能切換範圍。
build  讀設定檔，把來源資料夾打包成安裝檔。

結束代碼：成功 0、打包失敗 1、使用錯誤 2。";

/// 錯誤分兩種：使用錯誤（2，會多印用法提示）和打包失敗（1）。
enum Fail {
    Usage(String),
    Build(String),
}

fn usage<T>(msg: impl Into<String>) -> Result<T, Fail> {
    Err(Fail::Usage(msg.into()))
}

fn failed<T>(msg: impl Into<String>) -> Result<T, Fail> {
    Err(Fail::Build(msg.into()))
}

/// 拿掉 `flag <值>`（也收 `alias`），回傳值；有 flag 沒值是使用錯誤；重複給也是。
fn take_opt(a: &mut Vec<String>, flags: &[&str]) -> Result<Option<String>, Fail> {
    let mut found = None;
    while let Some(i) = a.iter().position(|x| flags.contains(&x.as_str())) {
        let flag = a.remove(i);
        if i >= a.len() {
            return usage(format!("{flag} 後面要接值"));
        }
        if found.is_some() {
            return usage(format!("{flag} 給了不只一次"));
        }
        found = Some(a.remove(i));
    }
    Ok(found)
}

/// 拿掉開關 `flag`（不接值），回傳有沒有給。
fn take_flag(a: &mut Vec<String>, flag: &str) -> bool {
    let before = a.len();
    a.retain(|x| x != flag);
    a.len() != before
}

/// `--scope` 的值：只接受小寫的 `user` 和 `machine`。
fn parse_scope(v: &str) -> Result<InstallScope, Fail> {
    match v {
        "user" => Ok(InstallScope::User),
        "machine" => Ok(InstallScope::Machine),
        _ => usage("--scope 只能是 user 或 machine"),
    }
}

/// 剩下的引數必須剛好是 `n` 個位置引數，而且不能還有 `-` 開頭的（不認得的選項）。
fn positionals(a: Vec<String>, n: usize, what: &str) -> Result<Vec<String>, Fail> {
    if let Some(x) = a.iter().find(|x| x.starts_with('-')) {
        return usage(format!("不認得的選項：{x}"));
    }
    if a.len() != n {
        return usage(format!("要給 {n} 個{what}，實際給了 {} 個", a.len()));
    }
    Ok(a)
}

fn absolute(p: &str) -> Result<PathBuf, Fail> {
    std::path::absolute(p).or_else(|e| failed(format!("算不出 {p} 的完整路徑：{e}")))
}

/// 沒有指定 `--stub` 時使用的空殼。先找命令列旁邊，再找上一層。
/// 只有命令列所在的資料夾名稱是 `bin` 時才找上一層。
fn find_stub(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let beside = dir.join("stub.exe");
    if beside.is_file() {
        return Some(beside);
    }
    // 限制資料夾名稱，避免誤用無關的上一層資料夾裡的檔案。
    if !dir.file_name()?.eq_ignore_ascii_case("bin") {
        return None;
    }
    Some(dir.parent()?.join("stub.exe")).filter(|p| p.is_file())
}

fn init(mut a: Vec<String>) -> Result<(), Fail> {
    let out = take_opt(&mut a, &["-o", "--output"])?;
    let id_arg = take_opt(&mut a, &["--id"])?;
    let name_arg = take_opt(&mut a, &["--name"])?;
    let publisher_arg = take_opt(&mut a, &["--publisher"])?;
    let main_arg = take_opt(&mut a, &["--main"])?;
    let icon_arg = take_opt(&mut a, &["--icon"])?;
    let folder_arg = take_opt(&mut a, &["--folder"])?;
    let conflict_folder_arg = take_opt(&mut a, &["--conflict-folder-name"])?;
    let scope_arg = take_opt(&mut a, &["--scope"])?;
    let round_icon = take_flag(&mut a, "--round-icon");
    let lock_scope = take_flag(&mut a, "--lock-scope");
    let pos = positionals(a, 1, "來源資料夾")?;
    let Some(out) = out else {
        return usage("init 要用 -o 指定設定檔");
    };
    let source = absolute(&pos[0])?;
    let config_path = absolute(&out)?;
    if config_path.exists() {
        return failed(format!(
            "設定檔 {} 已經存在，不覆蓋；要重做請先自己刪掉",
            config_path.display()
        ));
    }

    let scan = builder::scan(&source).or_else(|e| failed(e.to_string()))?;
    let main = match main_arg {
        Some(m) => {
            let m = m.replace('\\', "/");
            if !scan.files.iter().any(|f| f.path == m) {
                return failed(format!("來源資料夾裡找不到主程式 {m}"));
            }
            m
        }
        None => match scan.guess_main() {
            Some(m) => m.to_string(),
            None => return failed("來源資料夾裡找不到 exe，請用 --main 指定主程式"),
        },
    };
    let name = name_arg.unwrap_or_else(|| scan.guess_name(&main));
    let publisher = publisher_arg.unwrap_or_default();

    let readable_id = match id_arg {
        Some(s) => builder::normalize_readable_id(&s).or_else(|e| failed(e.to_string()))?,
        None => match builder::suggest_readable_id(&publisher, &name) {
            Some(s) => s,
            None => {
                return failed(
                    "想不出可讀 ID，請用 --id 指定，例如 --id com.你的名字.程式名（只能用英文字母、數字、「.」和「-」）",
                );
            }
        },
    };

    let folder_name = match folder_arg {
        Some(f) => f,
        None => match builder::folder_from_name(&name) {
            Some(f) => f,
            None => match builder::folder_from_id(&readable_id) {
                Some(f) => {
                    println!(
                        "程式名稱取不出安裝資料夾名，改用可讀 ID 的最後一段「{f}」；要換名字用 --folder"
                    );
                    f
                }
                None => {
                    println!("程式名稱和可讀 ID 都取不出安裝資料夾名，用 App；要換名字用 --folder");
                    "App".into()
                }
            },
        },
    };
    let icon = match icon_arg {
        Some(p) => IconSource::Png(absolute(&p)?),
        None => IconSource::FromMainExe,
    };
    let scope_default = match scope_arg {
        Some(v) => parse_scope(&v)?,
        None => InstallScope::User,
    };
    let config = BuildConfig {
        readable_id,
        name,
        publisher,
        copyright: String::new(),
        folder_name,
        conflict_folder_name: conflict_folder_arg,
        main_exe: main,
        icon,
        round_icon,
        scope_default,
        scope_locked: lock_scope,
        source,
    };
    config
        .save(&config_path)
        .or_else(|e| failed(e.to_string()))?;

    println!("已寫出設定檔：{}", config_path.display());
    println!("  可讀 ID    ：{}", config.readable_id);
    println!("  名稱       ：{}", config.name);
    if !config.publisher.is_empty() {
        println!("  發行者     ：{}", config.publisher);
    }
    println!("  安裝資料夾 ：{}", config.folder_name);
    if let Some(name) = &config.conflict_folder_name {
        println!("  撞名時的名稱：{name}");
    }
    println!("  主程式     ：{}", config.main_exe);
    let scope_text = match (config.scope_default, config.scope_locked) {
        (InstallScope::User, false) => "目前使用者",
        (InstallScope::User, true) => "目前使用者（鎖定）",
        (InstallScope::Machine, false) => "整台電腦",
        (InstallScope::Machine, true) => "整台電腦（鎖定）",
    };
    println!("  範圍       ：{scope_text}");
    match &config.icon {
        IconSource::None => println!("  圖示       ：不放"),
        IconSource::Png(p) => println!("  圖示       ：{}", p.display()),
        IconSource::FromMainExe => println!("  圖示       ：從主程式挖"),
    }
    if config.round_icon && config.icon != IconSource::None {
        println!("  圓角       ：切成 Apple 的圓角方形");
    }
    println!("  來源資料夾 ：{}", config.source.display());
    println!("把這個檔案跟程式碼放一起，可讀 ID 定了就不要改（改了會被當成另一個程式）。");
    Ok(())
}

fn format_size(n: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / MB)
    } else {
        format!("{:.1} KB", n as f64 / 1024.0)
    }
}

fn build(mut a: Vec<String>) -> Result<(), Fail> {
    let source_arg = take_opt(&mut a, &["--source"])?;
    let version_arg = take_opt(&mut a, &["--version"])?;
    let out_arg = take_opt(&mut a, &["-o", "--output"])?;
    let stub_arg = take_opt(&mut a, &["--stub"])?;
    let pos = positionals(a, 1, "設定檔")?;
    let config_path = absolute(&pos[0])?;

    let mut config = BuildConfig::load(&config_path).or_else(|e| failed(e.to_string()))?;
    if let Some(s) = source_arg {
        config.source = absolute(&s)?;
    }

    let version = match version_arg {
        Some(v) => v,
        None => {
            let mut main = config.source.clone();
            main.extend(config.main_exe.split('/'));
            match builder::exe_version(&main) {
                Some(v) => v,
                None => {
                    return failed(format!(
                        "讀不出主程式 {} 的版本，請用 --version 指定",
                        config.main_exe
                    ));
                }
            }
        }
    };

    if let Some(w) = builder::version_warning(&version) {
        eprintln!("警告：{w}（版本號：{version}）");
    }

    let out = match out_arg {
        Some(o) => absolute(&o)?,
        None => config_path
            .parent()
            .unwrap_or(Path::new("."))
            .join(builder::default_output_name(&config.name, &version)),
    };

    let stub = match stub_arg {
        Some(s) => absolute(&s)?,
        None => match std::env::current_exe().ok().and_then(|p| find_stub(&p)) {
            Some(p) => p,
            None => {
                return failed(
                    "找不到 stub.exe。請將它放在 Dew.exe 所在的資料夾，或以 --stub 指定位置。",
                );
            }
        },
    };

    let plan = config
        .to_plan(&version)
        .or_else(|e| failed(e.to_string()))?;
    println!("打包 {} {version}", plan.app_name);
    let tty = std::io::stdout().is_terminal();
    let mut last_pct = u64::MAX;
    let result = builder::build(&plan, &stub, &out, &mut |p: Progress| {
        if !tty || p.total_bytes == 0 {
            return;
        }
        let pct = p.done_bytes * 100 / p.total_bytes;
        if pct != last_pct {
            last_pct = pct;
            print!("\r  進度 {pct:>3}%");
            let _ = std::io::stdout().flush();
        }
    });
    if tty && last_pct != u64::MAX {
        // 把進度那一行收掉，後面的輸出才不會接在它後面。
        print!("\r{}\r", " ".repeat(20));
        let _ = std::io::stdout().flush();
    }
    let summary = result.or_else(|e| failed(e.to_string()))?;
    match summary.icon_png_len {
        Some(n) if plan.round_icon => println!("圖示：PNG {n} bytes（套了圓角）"),
        Some(n) => println!("圖示：PNG {n} bytes"),
        None => println!("沒有圖示可放，安裝畫面會用一般的程式圖示"),
    }
    println!(
        "完成：{} 個檔案，{}，輸出 {}",
        summary.file_count,
        format_size(summary.output_size),
        out.display()
    );
    Ok(())
}

fn run() -> Result<(), Fail> {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    if a.is_empty() {
        return usage("沒有給子命令");
    }
    if a.iter().any(|x| x == "--help" || x == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let cmd = a.remove(0);
    match cmd.as_str() {
        "init" => init(a),
        "build" => build(a),
        other => usage(format!("不認得的子命令：{other}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail::Usage(m)) => {
            eprintln!("{m}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Fail::Build(m)) => {
            eprintln!("失敗：{m}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "DewBuilderStubTest-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// 建立 `<root>\<folder>` 資料夾，回傳其中命令列的路徑。命令列本身不需要存在。
    fn exe_in(root: &Path, folder: &str) -> PathBuf {
        let dir = root.join(folder);
        fs::create_dir_all(&dir).unwrap();
        dir.join("dew.exe")
    }

    #[test]
    fn 空殼先用旁邊的() {
        let t = TempDir::new();
        let exe = exe_in(&t.0, "bin");
        let beside = t.0.join("bin").join("stub.exe");
        fs::write(&beside, b"beside").unwrap();
        fs::write(t.0.join("stub.exe"), b"above").unwrap();
        assert_eq!(find_stub(&exe), Some(beside));
    }

    #[test]
    fn 在_bin_裡會找上一層() {
        for folder in ["bin", "BIN"] {
            let t = TempDir::new();
            let exe = exe_in(&t.0, folder);
            let above = t.0.join("stub.exe");
            fs::write(&above, b"above").unwrap();
            assert_eq!(find_stub(&exe), Some(above), "{folder}");
        }
    }

    #[test]
    fn 不在_bin_裡不找上一層() {
        let t = TempDir::new();
        let exe = exe_in(&t.0, "tools");
        fs::write(t.0.join("stub.exe"), b"above").unwrap();
        assert_eq!(find_stub(&exe), None);
    }

    #[test]
    fn 同名的資料夾不算空殼() {
        let t = TempDir::new();
        let exe = exe_in(&t.0, "tools");
        fs::create_dir_all(t.0.join("tools").join("stub.exe")).unwrap();
        assert_eq!(find_stub(&exe), None);
    }
}
