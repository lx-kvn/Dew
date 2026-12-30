//! `dew`：打包命令列（任務單 034、128）。給自動化用，**不問問題**。
//! 編譯出來的檔名是 `dew-builder.exe`，由 `scripts/dist.ps1` 改名為 `dew.exe`（任務單 125）。
//!
//! ```text
//! dew init  <SOURCE> -o <CONFIG> [--id <ID>] [--name <NAME>] [--publisher <NAME>]
//!           [--main <PATH>] [--path-exe <PATH>] [--no-desktop-shortcut]
//!           [--file-type <EXT[=NAME]>]... [--icon <PNG>] [--round-icon]
//!           [--background <IMAGE>] [--background-dark <IMAGE>]
//!           [--uninstall-background <IMAGE>] [--no-uninstall-background]
//!           [--aspect <RATIO>] [--arrow <PNG>] [--no-arrow]
//!           [--folder <NAME>] [--conflict-folder-name <NAME>] [--scope <user|machine>]
//!           [--lock-scope]
//! dew build <CONFIG> [--source <SOURCE>] [--version <VERSION>] [-o <EXE>] [--stub <EXE>]
//! ```
//!
//! 兩個命令都接受 `--lang <zh-TW|zh-CN|en|ja>`。沒有指定時使用 Windows 的顯示語言。
//! 結果和進度寫到標準輸出，錯誤和警告寫到標準錯誤。
//!
//! 結束代碼：成功 0、打包失敗 1、使用錯誤 2。

mod help;
mod texts;

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use builder::{
    ArrowSource, Aspect, BuildConfig, BuildError, ConfigError, IconSource, IdError, Progress, Stub,
    UninstallBackground, build_details, build_message, config_details, config_message, id_message,
};
use payload::{FileType, FileTypeError, InstallScope, MAX_FILE_TYPES};
use ui::i18n::{Lang, Text};
use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};

/// 清除進度那一行要寫的空格數。必須不小於四種語言中最長的進度文字所占的格數。
const PROGRESS_CLEAR: usize = 20;

/// 錯誤分兩種：使用錯誤（2，會提示查看用法）和打包失敗（1）。文字都已經是指定的語言。
enum Fail {
    Usage(String),
    Build {
        message: String,
        details: Option<String>,
    },
}

fn usage<T>(text: Text, lang: Lang, args: &[(&str, &str)]) -> Result<T, Fail> {
    Err(Fail::Usage(text.fill(lang, args)))
}

/// 命令列自己的失敗訊息，沒有詳細資料。
fn failure(text: Text, lang: Lang, args: &[(&str, &str)]) -> Fail {
    Fail::Build {
        message: text.fill(lang, args),
        details: None,
    }
}

/// `builder` 的訊息在英文時改用 ASCII 標點，因為 Windows PowerShell 5.1
/// 讀取其他程式的輸出時不使用 UTF-8。
fn ascii_punctuation(message: String, lang: Lang) -> String {
    if lang != Lang::En {
        return message;
    }
    message
        .replace(['“', '”'], "\"")
        .replace('’', "'")
        .replace('…', "...")
}

fn build_failure(e: &BuildError, lang: Lang) -> Fail {
    Fail::Build {
        message: ascii_punctuation(build_message(e, lang), lang),
        details: build_details(e, lang),
    }
}

fn config_failure(e: &ConfigError, lang: Lang) -> Fail {
    Fail::Build {
        message: ascii_punctuation(config_message(e, lang), lang),
        details: config_details(e, lang),
    }
}

fn id_failure(e: &IdError, lang: Lang) -> Fail {
    Fail::Build {
        message: ascii_punctuation(id_message(e, lang), lang),
        details: None,
    }
}

fn warn(text: Text, lang: Lang, args: &[(&str, &str)]) {
    let message = text.fill(lang, args);
    eprintln!("{}", texts::WARNING.fill(lang, &[("m", &message)]));
}

/// 檔案類型不合格時的錯誤訊息。
fn file_type_failure(e: &FileTypeError, lang: Lang) -> Fail {
    use FileTypeError as E;
    let message = match e {
        E::EmptyExt => texts::USE_FILE_TYPE_EMPTY.get(lang).to_string(),
        E::ExtTooLong(ext) => texts::USE_FILE_TYPE_TOO_LONG.fill(lang, &[("e", ext)]),
        E::BadExt(ext) => texts::USE_FILE_TYPE_BAD_EXT.fill(lang, &[("e", ext)]),
        E::BlockedExt(ext) => texts::USE_FILE_TYPE_BLOCKED.fill(lang, &[("e", ext)]),
        E::DuplicateExt(ext) => texts::USE_FILE_TYPE_DUPLICATE.fill(lang, &[("e", ext)]),
        E::BadName(ext) => texts::USE_FILE_TYPE_BAD_NAME.fill(lang, &[("e", ext)]),
        E::TooMany => {
            texts::USE_FILE_TYPE_TOO_MANY.fill(lang, &[("n", &MAX_FILE_TYPES.to_string())])
        }
    };
    Fail::Build {
        message,
        details: None,
    }
}

/// 拿掉 `flag <值>`（也收 `alias`），回傳值；有 flag 沒值是使用錯誤；重複給也是。
fn take_opt(a: &mut Vec<String>, flags: &[&str], lang: Lang) -> Result<Option<String>, Fail> {
    let mut found = None;
    while let Some(i) = a.iter().position(|x| flags.contains(&x.as_str())) {
        let flag = a.remove(i);
        if i >= a.len() {
            return usage(texts::USE_VALUE, lang, &[("o", &flag)]);
        }
        if found.is_some() {
            return usage(texts::USE_REPEAT, lang, &[("o", &flag)]);
        }
        found = Some(a.remove(i));
    }
    Ok(found)
}

/// 拿掉可以重複的 `flag <值>`，依出現順序回傳所有值；有 flag 沒值是使用錯誤。
fn take_multi(a: &mut Vec<String>, flag: &str, lang: Lang) -> Result<Vec<String>, Fail> {
    let mut found = Vec::new();
    while let Some(i) = a.iter().position(|x| x.as_str() == flag) {
        a.remove(i);
        if i >= a.len() {
            return usage(texts::USE_VALUE, lang, &[("o", flag)]);
        }
        found.push(a.remove(i));
    }
    Ok(found)
}

/// 拿掉開關 `flag`（不接值），回傳有沒有給。
fn take_flag(a: &mut Vec<String>, flag: &str) -> bool {
    let before = a.len();
    a.retain(|x| x != flag);
    a.len() != before
}

/// 拿掉 `--lang <值>` 並決定訊息的語言。這裡的使用錯誤一律用 Windows 的顯示語言。
fn take_lang(a: &mut Vec<String>) -> Result<Lang, Fail> {
    let system = Lang::system();
    let Some(value) = take_opt(a, &["--lang"], system)? else {
        return Ok(system);
    };
    [
        ("zh-TW", Lang::ZhTw),
        ("zh-CN", Lang::ZhCn),
        ("en", Lang::En),
        ("ja", Lang::Ja),
    ]
    .into_iter()
    .find(|(name, _)| name.eq_ignore_ascii_case(&value))
    .map_or_else(|| usage(texts::USE_LANG, system, &[]), |(_, lang)| Ok(lang))
}

/// `--scope` 的值：只接受小寫的 `user` 和 `machine`。
fn parse_scope(v: &str, lang: Lang) -> Result<InstallScope, Fail> {
    match v {
        "user" => Ok(InstallScope::User),
        "machine" => Ok(InstallScope::Machine),
        _ => usage(texts::USE_SCOPE, lang, &[]),
    }
}

/// `--aspect` 的值。
fn parse_aspect(v: &str, lang: Lang) -> Result<Aspect, Fail> {
    match v {
        "10:7" => Ok(Aspect::Standard),
        "16:9" => Ok(Aspect::Wide),
        "4:3" => Ok(Aspect::Classic),
        "1:1" => Ok(Aspect::Square),
        "3:4" => Ok(Aspect::Portrait),
        _ => usage(texts::USE_ASPECT, lang, &[]),
    }
}

/// 視窗比例在設定檔和畫面上顯示的值。
fn aspect_label(a: Aspect) -> &'static str {
    match a {
        Aspect::Standard => "10:7",
        Aspect::Wide => "16:9",
        Aspect::Classic => "4:3",
        Aspect::Square => "1:1",
        Aspect::Portrait => "3:4",
    }
}

/// 把 `--file-type` 的值整理成檔案類型清單並檢查。
fn parse_file_types(args: Vec<String>, lang: Lang) -> Result<Vec<FileType>, Fail> {
    let mut types = Vec::with_capacity(args.len());
    for arg in args {
        let (ext_text, name) = match arg.split_once('=') {
            Some((ext, name)) => (ext, Some(name.trim().to_string())),
            None => (arg.as_str(), None),
        };
        let ext = payload::normalize_ext(ext_text).map_err(|e| file_type_failure(&e, lang))?;
        types.push(FileType { ext, name });
    }
    payload::check_file_types(&types).map_err(|e| file_type_failure(&e, lang))?;
    Ok(types)
}

/// 剩下的引數必須剛好是一個位置引數，而且不能還有 `-` 開頭的（不認得的選項）。
/// 個數不對時顯示 `wrong_count`。
fn one_positional(mut a: Vec<String>, wrong_count: Text, lang: Lang) -> Result<String, Fail> {
    if let Some(x) = a.iter().find(|x| x.starts_with('-')) {
        return usage(texts::USE_UNKNOWN_OPTION, lang, &[("o", x)]);
    }
    match a.pop() {
        Some(x) if a.is_empty() => Ok(x),
        _ => usage(wrong_count, lang, &[]),
    }
}

fn absolute(p: &str, lang: Lang) -> Result<PathBuf, Fail> {
    std::path::absolute(p).map_err(|source| {
        let e = ConfigError::BadPath {
            path: p.to_string(),
            source,
        };
        config_failure(&e, lang)
    })
}

fn init(mut a: Vec<String>, lang: Lang) -> Result<(), Fail> {
    let out = take_opt(&mut a, &["-o", "--output"], lang)?;
    let id_arg = take_opt(&mut a, &["--id"], lang)?;
    let name_arg = take_opt(&mut a, &["--name"], lang)?;
    let publisher_arg = take_opt(&mut a, &["--publisher"], lang)?;
    let main_arg = take_opt(&mut a, &["--main"], lang)?;
    let path_exe_arg = take_opt(&mut a, &["--path-exe"], lang)?;
    let desktop_shortcut = !take_flag(&mut a, "--no-desktop-shortcut");
    let file_type_args = take_multi(&mut a, "--file-type", lang)?;
    let icon_arg = take_opt(&mut a, &["--icon"], lang)?;
    let folder_arg = take_opt(&mut a, &["--folder"], lang)?;
    let conflict_folder_arg = take_opt(&mut a, &["--conflict-folder-name"], lang)?;
    let scope_arg = take_opt(&mut a, &["--scope"], lang)?;
    let round_icon = take_flag(&mut a, "--round-icon");
    let background_arg = take_opt(&mut a, &["--background"], lang)?;
    let background_dark_arg = take_opt(&mut a, &["--background-dark"], lang)?;
    let uninstall_arg = take_opt(&mut a, &["--uninstall-background"], lang)?;
    let no_uninstall = take_flag(&mut a, "--no-uninstall-background");
    let aspect_arg = take_opt(&mut a, &["--aspect"], lang)?;
    let arrow_arg = take_opt(&mut a, &["--arrow"], lang)?;
    let no_arrow = take_flag(&mut a, "--no-arrow");
    let lock_scope = take_flag(&mut a, "--lock-scope");
    let source = one_positional(a, texts::USE_ONE_SOURCE, lang)?;
    let Some(out) = out else {
        return usage(texts::USE_INIT_OUT, lang, &[]);
    };
    let source = absolute(&source, lang)?;
    let config_path = absolute(&out, lang)?;
    if arrow_arg.is_some() && no_arrow {
        return usage(texts::USE_ARROW_CONFLICT, lang, &[]);
    }
    if uninstall_arg.is_some() && no_uninstall {
        return usage(texts::USE_UNINSTALL_BACKGROUND_CONFLICT, lang, &[]);
    }
    if background_arg.is_none() {
        if background_dark_arg.is_some() {
            return usage(
                texts::USE_NEEDS_BACKGROUND,
                lang,
                &[("o", "--background-dark")],
            );
        }
        if uninstall_arg.is_some() {
            return usage(
                texts::USE_NEEDS_BACKGROUND,
                lang,
                &[("o", "--uninstall-background")],
            );
        }
        if no_uninstall {
            return usage(
                texts::USE_NEEDS_BACKGROUND,
                lang,
                &[("o", "--no-uninstall-background")],
            );
        }
        if aspect_arg.is_some() {
            return usage(texts::USE_NEEDS_BACKGROUND, lang, &[("o", "--aspect")]);
        }
    }
    let given_aspect = aspect_arg
        .as_deref()
        .map(|v| parse_aspect(v, lang))
        .transpose()?;
    if config_path.exists() {
        let shown = config_path.display().to_string();
        return Err(failure(texts::CONFIG_EXISTS, lang, &[("p", &shown)]));
    }

    let scan = builder::scan(&source).map_err(|e| build_failure(&e, lang))?;
    let main = match main_arg {
        Some(m) => {
            let m = m.replace('\\', "/");
            if !scan.files.iter().any(|f| f.path == m) {
                return Err(failure(texts::MAIN_NOT_FOUND, lang, &[("p", &m)]));
            }
            m
        }
        None => match scan.guess_main() {
            Some(m) => m.to_string(),
            None => return Err(failure(texts::NO_EXE, lang, &[])),
        },
    };
    let path_exe = path_exe_arg.map(|p| p.replace('\\', "/"));
    if let Some(p) = &path_exe
        && !scan.files.iter().any(|f| &f.path == p)
    {
        let e = BuildError::PathExeNotFound { path: p.clone() };
        return Err(build_failure(&e, lang));
    }
    let file_types = parse_file_types(file_type_args, lang)?;
    let name = name_arg.unwrap_or_else(|| scan.guess_name(&main));
    let publisher = publisher_arg.unwrap_or_default();

    let readable_id = match id_arg {
        Some(s) => builder::normalize_readable_id(&s).map_err(|e| id_failure(&e, lang))?,
        None => match builder::suggest_readable_id(&publisher, &name) {
            Some(s) => s,
            None => return Err(failure(texts::NO_ID, lang, &[])),
        },
    };

    let folder_name = match folder_arg {
        Some(f) => f,
        None => match builder::folder_from_name(&name) {
            Some(f) => f,
            None => {
                let f = builder::folder_from_id(&readable_id).unwrap_or_else(|| "App".into());
                warn(texts::FOLDER_FALLBACK, lang, &[("p", &f)]);
                f
            }
        },
    };
    let icon = match icon_arg {
        Some(p) => IconSource::Png(absolute(&p, lang)?),
        None => IconSource::FromMainExe,
    };
    let scope_default = match scope_arg {
        Some(v) => parse_scope(&v, lang)?,
        None => InstallScope::User,
    };
    let background = match background_arg {
        Some(p) => {
            let p = absolute(&p, lang)?;
            let aspect = match given_aspect {
                Some(a) => a,
                None => {
                    builder::picture::nearest_aspect(&p).map_err(|e| build_failure(&e, lang))?
                }
            };
            builder::picture::background_image(&p, aspect).map_err(|e| build_failure(&e, lang))?;
            Some((p, aspect))
        }
        None => None,
    };
    let aspect = background.as_ref().map_or(Aspect::Standard, |(_, a)| *a);
    let background_path = background.map(|(p, _)| p);
    let background_dark = match background_dark_arg {
        Some(d) if background_path.is_some() => {
            let d = absolute(&d, lang)?;
            builder::picture::background_image(&d, aspect).map_err(|e| build_failure(&e, lang))?;
            Some(d)
        }
        _ => None,
    };
    // 沒有背景圖而使用這兩個選項的情況已經在前面擋下。
    let uninstall_background = match (uninstall_arg, no_uninstall) {
        (Some(p), _) => {
            let p = absolute(&p, lang)?;
            builder::picture::background_image(&p, aspect).map_err(|e| build_failure(&e, lang))?;
            UninstallBackground::Image(p)
        }
        (None, true) => UninstallBackground::Plain,
        (None, false) => UninstallBackground::Same,
    };
    let arrow = match (arrow_arg, no_arrow) {
        (Some(a), _) => {
            let a = absolute(&a, lang)?;
            builder::picture::arrow_image(&a).map_err(|e| build_failure(&e, lang))?;
            ArrowSource::Png(a)
        }
        (None, true) => ArrowSource::Hidden,
        (None, false) => ArrowSource::Builtin,
    };
    let config = BuildConfig {
        readable_id,
        name,
        publisher,
        copyright: String::new(),
        folder_name,
        conflict_folder_name: conflict_folder_arg,
        main_exe: main,
        path_exe,
        desktop_shortcut,
        file_types,
        icon,
        round_icon,
        aspect,
        background: background_path,
        background_dark,
        uninstall_background,
        arrow,
        scope_default,
        scope_locked: lock_scope,
        source,
    };
    config
        .save(&config_path)
        .map_err(|e| config_failure(&e, lang))?;

    print_saved(&config, &config_path, lang);
    Ok(())
}

/// `init` 成功時的輸出。
fn print_saved(config: &BuildConfig, config_path: &Path, lang: Lang) {
    let field = |key: Text, value: &str| {
        let line = texts::FIELD.fill(lang, &[("k", key.get(lang)), ("v", value)]);
        println!("  {line}");
    };
    let shown = config_path.display().to_string();
    println!("{}", texts::INIT_DONE.fill(lang, &[("p", &shown)]));
    field(texts::K_ID, &config.readable_id);
    field(texts::K_NAME, &config.name);
    if !config.publisher.is_empty() {
        field(texts::K_PUBLISHER, &config.publisher);
    }
    field(texts::K_FOLDER, &config.folder_name);
    if let Some(name) = &config.conflict_folder_name {
        field(texts::K_CONFLICT, name);
    }
    field(texts::K_MAIN, &config.main_exe);
    if let Some(path_exe) = &config.path_exe {
        field(texts::K_PATH_EXE, path_exe);
    }
    if config.desktop_shortcut {
        field(texts::K_DESKTOP, texts::V_ON.get(lang));
    }
    if !config.file_types.is_empty() {
        let sep = if lang == Lang::En { ", " } else { "、" };
        let list = config
            .file_types
            .iter()
            .map(|ft| format!(".{}", ft.ext))
            .collect::<Vec<_>>()
            .join(sep);
        field(texts::K_FILE_TYPES, &list);
    }
    let scope = match (config.scope_default, config.scope_locked) {
        (InstallScope::User, false) => texts::V_USER,
        (InstallScope::User, true) => texts::V_USER_LOCKED,
        (InstallScope::Machine, false) => texts::V_MACHINE,
        (InstallScope::Machine, true) => texts::V_MACHINE_LOCKED,
    };
    field(texts::K_SCOPE, scope.get(lang));
    match &config.icon {
        IconSource::None => field(texts::K_ICON, texts::V_NONE.get(lang)),
        IconSource::Png(p) => field(texts::K_ICON, &p.display().to_string()),
        IconSource::FromMainExe => field(texts::K_ICON, texts::V_FROM_MAIN.get(lang)),
    }
    if config.round_icon && config.icon != IconSource::None {
        field(texts::K_ROUND, texts::V_ON.get(lang));
    }
    if let Some(background) = &config.background {
        field(texts::K_BACKGROUND, &background.display().to_string());
        if let Some(dark) = &config.background_dark {
            field(texts::K_BACKGROUND_DARK, &dark.display().to_string());
        }
        match &config.uninstall_background {
            UninstallBackground::Same => {}
            UninstallBackground::Plain => {
                field(texts::K_UNINSTALL_BACKGROUND, texts::V_NONE.get(lang));
            }
            UninstallBackground::Image(p) => {
                field(texts::K_UNINSTALL_BACKGROUND, &p.display().to_string());
            }
        }
        field(texts::K_ASPECT, aspect_label(config.aspect));
    }
    match &config.arrow {
        ArrowSource::Builtin => {}
        ArrowSource::Hidden => field(texts::K_ARROW, texts::V_HIDDEN.get(lang)),
        ArrowSource::Png(p) => field(texts::K_ARROW, &p.display().to_string()),
    }
    field(texts::K_SOURCE, &config.source.display().to_string());
    println!("{}", texts::ID_NOTE.get(lang));
}

fn format_size(n: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / MB)
    } else {
        format!("{:.1} KB", n as f64 / 1024.0)
    }
}

fn build(mut a: Vec<String>, lang: Lang) -> Result<(), Fail> {
    let source_arg = take_opt(&mut a, &["--source"], lang)?;
    let version_arg = take_opt(&mut a, &["--version"], lang)?;
    let out_arg = take_opt(&mut a, &["-o", "--output"], lang)?;
    let stub_arg = take_opt(&mut a, &["--stub"], lang)?;
    let config_path = one_positional(a, texts::USE_ONE_CONFIG, lang)?;
    let config_path = absolute(&config_path, lang)?;

    let mut config = BuildConfig::load(&config_path).map_err(|e| config_failure(&e, lang))?;
    if let Some(s) = source_arg {
        config.source = absolute(&s, lang)?;
    }

    let version = match version_arg {
        Some(v) => v,
        None => {
            let mut main = config.source.clone();
            main.extend(config.main_exe.split('/'));
            match builder::exe_version(&main) {
                Some(v) => v,
                None => {
                    let p = &config.main_exe;
                    return Err(failure(texts::VERSION_MISSING, lang, &[("p", p)]));
                }
            }
        }
    };

    if !builder::version_is_comparable(&version) {
        warn(texts::VERSION_NOT_COMPARABLE, lang, &[("v", &version)]);
    }

    let out = match out_arg {
        Some(o) => absolute(&o, lang)?,
        None => config_path
            .parent()
            .unwrap_or(Path::new("."))
            .join(builder::default_output_name(&config.name, &version)),
    };

    // 使用者以 `--stub` 指定的檔案，讀取失敗時要在訊息裡指出來。
    let given_stub = match stub_arg {
        Some(s) => Some(absolute(&s, lang)?),
        None => None,
    };
    let stub = match &given_stub {
        Some(p) => Stub::File(p.clone()),
        None => match std::env::current_exe().ok().map(|p| Stub::for_exe(&p)) {
            Some(Stub::File(p)) if p.is_file() => Stub::File(p),
            Some(s @ Stub::Embedded(_)) => s,
            _ => return Err(failure(texts::STUB_MISSING, lang, &[])),
        },
    };

    let plan = config
        .to_plan(&version)
        .map_err(|e| config_failure(&e, lang))?;
    let building = texts::BUILDING.fill(lang, &[("n", &plan.app_name), ("v", &version)]);
    println!("{building}");
    let tty = std::io::stdout().is_terminal();
    let mut last_pct = u64::MAX;
    let result = builder::build(&plan, &stub, &out, &mut |p: Progress| {
        if !tty || p.total_bytes == 0 {
            return;
        }
        let pct = p.done_bytes * 100 / p.total_bytes;
        if pct != last_pct {
            last_pct = pct;
            let line = texts::PROGRESS.fill(lang, &[("pct", &pct.to_string())]);
            print!("\r{line}");
            let _ = std::io::stdout().flush();
        }
    });
    if tty && last_pct != u64::MAX {
        // 把進度那一行收掉，後面的輸出才不會接在它後面。
        print!("\r{}\r", " ".repeat(PROGRESS_CLEAR));
        let _ = std::io::stdout().flush();
    }
    let summary = result.map_err(|e| match (&e, &given_stub) {
        (BuildError::ReadStub { .. }, Some(p)) => {
            let shown = p.display().to_string();
            Fail::Build {
                message: texts::STUB_UNREADABLE.fill(lang, &[("p", &shown)]),
                details: build_details(&e, lang),
            }
        }
        _ => build_failure(&e, lang),
    })?;
    if summary.icon_png_len.is_none() {
        warn(texts::NO_ICON, lang, &[]);
    }
    let shown = out.display().to_string();
    println!("{}", texts::BUILD_DONE.fill(lang, &[("p", &shown)]));
    let count = summary.file_count.to_string();
    let size = format_size(summary.output_size);
    let stats = texts::STATS.fill(lang, &[("count", &count), ("size", &size)]);
    println!("{stats}");
    Ok(())
}

fn run(mut a: Vec<String>, lang: Lang) -> Result<(), Fail> {
    if a.is_empty() {
        return usage(texts::USE_NO_COMMAND, lang, &[]);
    }
    if a.iter().any(|x| x == "--help" || x == "-h") {
        println!("{}", help::help(lang));
        return Ok(());
    }
    let cmd = a.remove(0);
    match cmd.as_str() {
        "init" => init(a, lang),
        "build" => build(a, lang),
        other => usage(texts::USE_UNKNOWN_COMMAND, lang, &[("c", other)]),
    }
}

fn main() -> ExitCode {
    // 第一件事：之後載入的 DLL 一律只從 System32 找（匯入表裡的 DLL 由連結參數
    // /DEPENDENTLOADFLAG 負責，見 build.rs）。擋不住就不要繼續跑。
    // SAFETY: 沒有指標參數，只改這個行程之後載 DLL 的搜尋範圍。
    if let Err(e) = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) } {
        eprintln!("SetDefaultDllDirectories: 0x{:08X}", e.code().0 as u32);
        return ExitCode::from(1);
    }
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    // `--lang` 要最先處理，之後的每一則訊息才會使用指定的語言。
    let (lang, result) = match take_lang(&mut a) {
        Ok(lang) => (lang, run(a, lang)),
        Err(e) => (Lang::system(), Err(e)),
    };
    let error = |m: &str| eprintln!("{}", texts::ERROR.fill(lang, &[("m", m)]));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail::Usage(m)) => {
            error(&m);
            eprintln!("{}", texts::USE_HINT.get(lang));
            ExitCode::from(2)
        }
        Err(Fail::Build { message, details }) => {
            error(&message);
            if let Some(d) = details {
                eprintln!("{}", texts::DETAILS.fill(lang, &[("m", &d)]));
            }
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 清除的寬度蓋得住每一種語言的進度() {
        for lang in Lang::ALL {
            let line = texts::PROGRESS.fill(lang, &[("pct", "100")]);
            // 中文和日文字元占兩格。
            let cells: usize = line.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
            assert!(cells <= PROGRESS_CLEAR, "{lang:?}：{cells}");
        }
    }
}
