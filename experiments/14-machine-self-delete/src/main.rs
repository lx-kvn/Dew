//! 實驗 14：整台電腦範圍的解除安裝程式能不能刪除自己（任務單 104）。見 README.md。
//!
//! ```text
//! exp14 drive <輸出資料夾>       一般權限執行，會跳出權限確認視窗
//! exp14 verify <輸出資料夾>      重新開機後以一般權限執行
//! exp14 cleanup <輸出資料夾>     清除，會跳出權限確認視窗
//! （下面三個只由程式自己呼叫）
//! exp14 elevated <輸出資料夾>
//! exp14 cleanup-elevated <輸出資料夾>
//! uninstall.exe selfdel <根目錄>
//! ```
//!
//! 會刪除檔案的地方只有三處。`selfdel` 處理自己所在的資料夾。`drive` 的權限檢查預期刪除失敗。
//! `cleanup-elevated` 刪除三個根目錄。另外 `%TEMP%` 底下的記錄檔併入主要記錄之後會刪除。

mod win;

use std::fs::{self, OpenOptions};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const OUTPUT_NAME: &str = "14-輸出";
const TEMP_NAME: &str = "Dew-exp-14";
const CACHE: &str = "Installer Cache";
const APP_ID: &str = "0123456789abcdef0123456789abcdef";
const EXE: &str = "uninstall.exe";
const JOURNAL: &str = "uninstall-journal.jsonl";
const TRASH: &str = "Trash";
const LOG_NAME: &str = "log.txt";
/// `elevated` 寫給 `drive` 讀的結果行開頭。
const RESULT_MARK: &str = "@result";
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_CANCELLED: u32 = 1223;

/// 目前的記錄檔和子命令名稱。
static LOG: OnceLock<(PathBuf, &'static str)> = OnceLock::new();

fn init_log(path: PathBuf, command: &'static str) {
    let _ = LOG.set((path, command));
}

/// 印到主控台，並附加到記錄檔。
fn log(msg: &str) {
    println!("{msg}");
    let Some((path, command)) = LOG.get() else {
        return;
    };
    let line = format!("{} [{command}] {msg}\n", win::local_time());
    let written = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| f.write_all(line.as_bytes()));
    if let Err(e) = written {
        eprintln!("寫不進記錄檔：{e}");
    }
}

/// 記錄一個步驟的結果，回傳是否成功。
fn step<T>(what: &str, r: Result<T, u32>) -> bool {
    match r {
        Ok(_) => {
            log(&format!("{what}：成功"));
            true
        }
        Err(code) => {
            log(&format!("{what}：失敗，錯誤碼 {code}"));
            false
        }
    }
}

fn io_code(e: std::io::Error) -> u32 {
    e.raw_os_error().map_or(u32::MAX, |c| c as u32)
}

fn yes_no(ok: bool) -> &'static str {
    if ok { "成功" } else { "失敗" }
}

struct Root {
    name: &'static str,
    path: PathBuf,
}

impl Root {
    fn cache(&self) -> PathBuf {
        self.path.join(CACHE)
    }

    fn app(&self) -> PathBuf {
        self.cache().join(APP_ID)
    }

    fn trash(&self) -> PathBuf {
        self.cache().join(TRASH)
    }
}

fn roots(out: &Path) -> Result<[Root; 3], u32> {
    Ok([
        Root {
            name: "new",
            path: out.join("new"),
        },
        Root {
            name: "loose",
            path: out.join("loose"),
        },
        Root {
            name: "c",
            path: win::temp_dir()?.join(TEMP_NAME).join("new"),
        },
    ])
}

/// 檢查命令列傳入的輸出資料夾，回傳整理過的絕對路徑。
fn output_dir(arg: Option<&str>) -> Result<PathBuf, String> {
    let Some(arg) = arg else {
        return Err("缺少 <輸出資料夾>".into());
    };
    let path = Path::new(arg);
    if !path.is_absolute() {
        return Err(format!("<輸出資料夾> 必須是絕對路徑：{arg}"));
    }
    let full = std::path::absolute(path).map_err(|e| format!("路徑無法使用：{e}"))?;
    // 重新組合一次，去掉結尾的反斜線，放進命令列的引號裡才不會出錯
    let full: PathBuf = full.components().collect();
    if full.file_name().is_none_or(|n| n != OUTPUT_NAME) {
        return Err(format!(
            "<輸出資料夾> 最後一層的名稱必須是 {OUTPUT_NAME}：{arg}"
        ));
    }
    Ok(full)
}

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let command = args.first().map_or("", String::as_str);
    let arg = args.get(1).map(String::as_str);
    let command: &'static str = match command {
        "drive" => "drive",
        "elevated" => "elevated",
        "selfdel" => "selfdel",
        "verify" => "verify",
        "cleanup" => "cleanup",
        "cleanup-elevated" => "cleanup-elevated",
        _ => {
            eprintln!("用法：exp14 drive|verify|cleanup <輸出資料夾>");
            std::process::exit(2);
        }
    };
    let code = if args.len() > 2 {
        eprintln!("參數太多。路徑含有空格時要加引號。");
        2
    } else if command == "selfdel" {
        selfdel(arg)
    } else {
        match output_dir(arg) {
            Err(msg) => {
                eprintln!("{msg}");
                2
            }
            Ok(out) => run(command, &out),
        }
    };
    std::process::exit(code);
}

fn run(command: &'static str, out: &Path) -> i32 {
    if let Err(e) = fs::create_dir_all(out) {
        eprintln!("無法建立輸出資料夾：{e}");
        return 1;
    }
    init_log(out.join(LOG_NAME), command);
    let roots = match roots(out) {
        Ok(r) => r,
        Err(code) => {
            log(&format!("取得暫存資料夾：失敗，錯誤碼 {code}"));
            return 1;
        }
    };
    match command {
        "drive" => drive(out, &roots),
        "elevated" => elevated(&roots),
        "verify" => verify(&roots),
        "cleanup" => cleanup(out, &roots),
        _ => cleanup_elevated(out, &roots),
    }
}

// ---------- drive ----------

fn drive(out: &Path, roots: &[Root; 3]) -> i32 {
    match win::is_elevated() {
        Ok(false) => {}
        Ok(true) => {
            log("請以一般權限執行");
            return 2;
        }
        Err(code) => {
            log(&format!("讀取權限資訊：失敗，錯誤碼 {code}"));
            return 2;
        }
    }
    if roots.iter().any(|r| r.cache().symlink_metadata().is_ok()) {
        log("請先執行 cleanup");
        return 2;
    }
    if !prepare_loose(&roots[1]) {
        return 1;
    }

    // 記下記錄檔目前的長度，之後只讀這一次 elevated 寫的結果
    let log_path = out.join(LOG_NAME);
    let offset = fs::metadata(&log_path).map_or(0, |m| m.len()) as usize;
    let launched = win::module_path()
        .and_then(|exe| win::run_as_admin(&exe, &format!("elevated \"{}\"", out.display())));
    match launched {
        Ok(exit) => log(&format!("elevated 結束，結束碼 {exit}")),
        Err(ERROR_CANCELLED) => {
            log("使用者在權限確認視窗按了「否」（錯誤碼 1223）");
            return 3;
        }
        Err(code) => {
            log(&format!("啟動或等待 elevated：失敗，錯誤碼 {code}"));
            merge_temp_log(out, &roots[2]);
            return 1;
        }
    }
    let results = fs::read(&log_path)
        .map(|b| String::from_utf8_lossy(b.get(offset..).unwrap_or_default()).into_owned())
        .unwrap_or_default();

    let writes: Vec<bool> = roots.iter().map(permission_checks).collect();
    let pending = log_pending(roots);

    log("摘要");
    log("根目錄 | 改名搬走 | 登記重新開機刪除 | 刪除原資料夾 | 再安裝一次 | 一般權限寫不進去");
    for (i, root) in roots.iter().enumerate() {
        let (exit, reinstall) = parse_result(&results, root.name);
        // selfdel 的結束碼代表停在哪一步：4 改名、5 登記、6 刪除資料夾、0 全部成功
        let renamed = matches!(exit, Some(0 | 5 | 6));
        let registered = matches!(exit, Some(0 | 6));
        let removed = exit == Some(0);
        log(&format!(
            "{} | {} | {} | {} | {} | {}",
            root.name,
            yes_no(renamed),
            yes_no(registered),
            yes_no(removed),
            yes_no(reinstall),
            yes_no(writes[i]),
        ));
    }
    if pending.is_none() {
        log("PendingFileRenameOperations 讀取失敗，登記的內容要另外確認");
    }
    merge_temp_log(out, &roots[2]);
    0
}

/// 以一般權限建立 `loose` 的資料夾和 `planted.txt`，並記錄原本的權限。
fn prepare_loose(root: &Root) -> bool {
    let cache = root.cache();
    let planted = cache.join("planted.txt");
    let ok = step(
        "以一般權限建立 loose 的 Installer Cache",
        fs::create_dir_all(&cache).map_err(io_code),
    ) && step(
        "建立 planted.txt",
        fs::write(&planted, "以一般權限建立的檔案\n").map_err(io_code),
    );
    if ok {
        log_security("一般權限建立後", &cache);
        log_security("一般權限建立後", &planted);
    }
    ok
}

fn log_security(when: &str, path: &Path) {
    match win::security_string(path) {
        Ok(s) => log(&format!("{when}的權限 {}：{s}", path.display())),
        Err(code) => log(&format!(
            "{when}的權限 {}：讀取失敗，錯誤碼 {code}",
            path.display()
        )),
    }
}

/// 記錄一項預期「拒絕存取」的檢查。
fn expect_denied(what: &str, r: &Result<(), u32>) -> bool {
    let (text, ok) = match r {
        Ok(()) => ("成功".to_string(), false),
        Err(code) => (format!("失敗，錯誤碼 {code}"), *code == ERROR_ACCESS_DENIED),
    };
    let note = if ok { "" } else { "（與預期不同）" };
    log(&format!("{what}：{text}{note}"));
    ok
}

/// 嘗試建立 `probe.txt`。意外成功時立刻刪除。
fn probe(root: &Root, dir: &Path) -> bool {
    let file = dir.join("probe.txt");
    let r = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
        .map(drop)
        .map_err(io_code);
    let ok = expect_denied(&format!("{} 建立 {}", root.name, file.display()), &r);
    if r.is_ok() {
        step("刪除意外建立的 probe.txt", win::delete_file(&file));
    }
    ok
}

fn permission_checks(root: &Root) -> bool {
    let app = root.app();
    let exe = app.join(EXE);
    let renamed = app.join("x.exe");
    let name = root.name;
    let mut ok = probe(root, &root.cache());
    ok &= probe(root, &app);
    ok &= probe(root, &root.trash());

    let r = win::rename(&exe, &renamed);
    ok &= expect_denied(&format!("{name} 把 uninstall.exe 改名為 x.exe"), &r);
    if r.is_ok() {
        // 改回原名，後面的檢查和實驗步驟才能繼續
        step("把意外改名的檔案改回原名", win::rename(&renamed, &exe));
    }
    ok &= expect_denied(
        &format!("{name} 刪除 uninstall.exe"),
        &win::delete_file(&exe),
    );

    let mut head = [0u8; 2];
    let read = fs::File::open(&exe)
        .and_then(|mut f| f.read_exact(&mut head))
        .map_err(io_code);
    let read_ok = read.is_ok() && &head == b"MZ";
    match read {
        Ok(()) => log(&format!(
            "{name} 讀取 uninstall.exe 的前 2 個位元組：成功，內容是 {}{}",
            String::from_utf8_lossy(&head),
            if read_ok { "" } else { "（與預期不同）" }
        )),
        Err(code) => log(&format!(
            "{name} 讀取 uninstall.exe 的前 2 個位元組：失敗，錯誤碼 {code}（與預期不同）"
        )),
    }
    ok &= read_ok;

    if name == "loose" {
        ok &= expect_denied(
            "loose 刪除 planted.txt",
            &win::delete_file(&root.cache().join("planted.txt")),
        );
    }
    ok
}

/// 把含有三個根目錄路徑的登記寫進記錄。讀取失敗時回傳 `None`，否則回傳符合的筆數。
fn log_pending(roots: &[Root; 3]) -> Option<usize> {
    let list = match win::pending_renames() {
        Ok(Some(list)) => list,
        Ok(None) => {
            log("PendingFileRenameOperations：沒有登記（值不存在）");
            return Some(0);
        }
        Err(code) => {
            log(&format!(
                "讀取 PendingFileRenameOperations：失敗，錯誤碼 {code}"
            ));
            return None;
        }
    };
    let prefixes: Vec<String> = roots
        .iter()
        .map(|r| format!("{}\\", r.path.display()).to_lowercase())
        .collect();
    let mut count = 0;
    for (source, target) in &list {
        let text = source.to_lowercase();
        if prefixes.iter().any(|p| text.contains(p)) {
            count += 1;
            let target = if target.is_empty() {
                "空字串（刪除）".to_string()
            } else {
                target.clone()
            };
            log(&format!(
                "PendingFileRenameOperations：來源 {source}，目標 {target}"
            ));
        }
    }
    if count == 0 {
        log("PendingFileRenameOperations：沒有登記（沒有含三個根目錄路徑的項目）");
    }
    Some(count)
}

/// 從 `elevated` 寫的結果行取出 `selfdel` 的結束碼和再安裝是否成功。
fn parse_result(log_text: &str, name: &str) -> (Option<u32>, bool) {
    let mark = format!("{RESULT_MARK} {name} ");
    let Some(rest) = log_text.lines().rev().find_map(|l| l.split(&mark).nth(1)) else {
        return (None, false);
    };
    let mut fields = rest.split_whitespace();
    let exit = fields.next().and_then(|s| s.parse().ok());
    (exit, fields.next() == Some("1"))
}

/// 把 `c` 根目錄上一層的記錄併入主要記錄，併入後刪除原檔，`cleanup` 才能刪掉空的資料夾。
fn merge_temp_log(out: &Path, c: &Root) {
    let Some(source) = c.path.parent().map(|p| p.join(LOG_NAME)) else {
        return;
    };
    let text = match fs::read(&source) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            log(&format!("讀取暫存資料夾的記錄：失敗，{e}"));
            return;
        }
    };
    let appended = OpenOptions::new()
        .create(true)
        .append(true)
        .open(out.join(LOG_NAME))
        .and_then(|mut f| f.write_all(&text));
    if step("併入暫存資料夾的記錄", appended.map_err(io_code)) {
        step("刪除暫存資料夾的記錄檔", win::delete_file(&source));
    }
}

// ---------- elevated ----------

fn require_elevated() -> bool {
    match win::is_elevated() {
        Ok(true) => true,
        Ok(false) => {
            log("沒有系統管理員權限");
            false
        }
        Err(code) => {
            log(&format!("讀取權限資訊：失敗，錯誤碼 {code}"));
            false
        }
    }
}

fn elevated(roots: &[Root; 3]) -> i32 {
    if !require_elevated() {
        return 2;
    }
    let descriptor = match win::Descriptor::parse(win::SDDL) {
        Ok(d) => d,
        Err(code) => {
            log(&format!("轉換安全性描述元：失敗，錯誤碼 {code}"));
            return 1;
        }
    };
    let me = match win::module_path() {
        Ok(p) => p,
        Err(code) => {
            log(&format!("取得自己的路徑：失敗，錯誤碼 {code}"));
            return 1;
        }
    };

    // 建立或重設三個根目錄的 Installer Cache
    let mut usable = [false; 3];
    for (i, root) in roots.iter().enumerate() {
        let cache = root.cache();
        usable[i] = if root.name == "loose" {
            secure_loose(&descriptor, &cache)
        } else if cache.symlink_metadata().is_ok() {
            log(&format!("{} 的 Installer Cache 已經存在，跳過", root.name));
            false
        } else if step(
            &format!("{} 建立上層資料夾", root.name),
            fs::create_dir_all(&root.path).map_err(io_code),
        ) && step(
            &format!("{} 建立 Installer Cache", root.name),
            descriptor.create_dir(&cache),
        ) {
            log_security("建立後", &cache);
            true
        } else {
            false
        };
    }

    for (root, _) in roots.iter().zip(usable).filter(|(_, u)| *u) {
        let name = root.name;
        step(
            &format!("{name} 建立 <App ID>"),
            fs::create_dir(root.app()).map_err(io_code),
        );
        step(
            &format!("{name} 建立 Trash"),
            fs::create_dir(root.trash()).map_err(io_code),
        );
        step(
            &format!("{name} 複製 uninstall.exe"),
            fs::copy(&me, root.app().join(EXE)).map_err(io_code),
        );
        step(
            &format!("{name} 寫入日誌檔"),
            fs::write(root.app().join(JOURNAL), "{\"fake\":true}\n").map_err(io_code),
        );
    }

    let mut exits: [Option<u32>; 3] = [None; 3];
    for (i, root) in roots.iter().enumerate().filter(|(i, _)| usable[*i]) {
        let args = format!("selfdel \"{}\"", root.path.display());
        // 目前資料夾設在根目錄，避免子行程的目前資料夾讓 <App ID> 刪不掉
        match win::run_child(&root.app().join(EXE), &args, &root.path) {
            Ok(exit) => {
                log(&format!("{} selfdel 結束，結束碼 {exit}", root.name));
                exits[i] = Some(exit);
            }
            Err(code) => log(&format!(
                "{} 啟動或等待 selfdel：失敗，錯誤碼 {code}",
                root.name
            )),
        }
    }

    for (root, _) in roots.iter().zip(usable).filter(|(_, u)| *u) {
        let app_exists = root.app().symlink_metadata().is_ok();
        log(&format!(
            "{} <App ID> 資料夾：{}",
            root.name,
            if app_exists {
                "還在（與預期不同）"
            } else {
                "不在"
            }
        ));
        log_trash(root, TrashExpect::One);
    }

    for (i, root) in roots.iter().enumerate().filter(|(i, _)| usable[*i]) {
        let name = root.name;
        let dir = step(
            &format!("{name} 再安裝：建立 <App ID>"),
            fs::create_dir_all(root.app()).map_err(io_code),
        );
        let ok = dir
            && step(
                &format!("{name} 再安裝：複製 uninstall.exe"),
                fs::copy(&me, root.app().join(EXE)).map_err(io_code),
            );
        let exit = exits[i].map_or_else(|| "-".to_string(), |e| e.to_string());
        log(&format!("{RESULT_MARK} {name} {exit} {}", u8::from(ok)));
    }
    0
}

/// `loose` 的資料夾原本由一般權限建立，在這裡重新設定權限。
fn secure_loose(descriptor: &win::Descriptor, cache: &Path) -> bool {
    if !cache.is_dir() {
        log("loose 的 Installer Cache 不存在，跳過");
        return false;
    }
    let planted = cache.join("planted.txt");
    log_security("重新設定前", cache);
    log_security("重新設定前", &planted);
    for name in ["SeTakeOwnershipPrivilege", "SeRestorePrivilege"] {
        step(&format!("啟用 {name}"), win::enable_privilege(name));
    }
    step(
        "loose 重新設定 Installer Cache 的權限",
        descriptor.apply_protected(cache),
    );
    step(
        "loose 重新設定 planted.txt 的權限",
        descriptor.apply_inherited(&planted),
    );
    log_security("重新設定後", cache);
    log_security("重新設定後", &planted);
    // 重新設定失敗時仍然繼續，之後的權限檢查會顯示失敗
    true
}

// ---------- Trash ----------

enum TrashExpect {
    One,
    None,
}

fn is_trash_name(name: &str) -> bool {
    name.strip_suffix(".exe").is_some_and(|hex| {
        hex.len() == 32
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// 記錄 `Trash` 底下的檔案。回傳檔名清單，讀不到時回傳 `None`。
fn log_trash(root: &Root, expect: TrashExpect) -> Option<Vec<String>> {
    let listed = fs::read_dir(root.trash()).and_then(|entries| {
        entries
            .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect::<std::io::Result<Vec<_>>>()
    });
    match listed {
        Ok(names) => {
            let expected = match expect {
                TrashExpect::One => names.len() == 1 && is_trash_name(&names[0]),
                TrashExpect::None => names.is_empty(),
            };
            let text = if names.is_empty() {
                "沒有檔案".to_string()
            } else {
                names.join("、")
            };
            let note = if expected {
                ""
            } else {
                "（與預期不同）"
            };
            log(&format!("{} Trash：{text}{note}", root.name));
            Some(names)
        }
        Err(e) => {
            log(&format!(
                "{} 列出 Trash：失敗，錯誤碼 {}",
                root.name,
                io_code(e)
            ));
            None
        }
    }
}

// ---------- selfdel ----------

fn selfdel(arg: Option<&str>) -> i32 {
    let Some(path) = arg.map(PathBuf::from).filter(|p| p.is_absolute()) else {
        eprintln!("缺少 <根目錄>，或不是絕對路徑");
        return 2;
    };
    let root = Root { name: "", path };
    let Some(parent) = root.path.parent() else {
        eprintln!("<根目錄> 沒有上一層");
        return 2;
    };
    init_log(parent.join(LOG_NAME), "selfdel");
    let expected = root.app().join(EXE);
    let me = match win::module_path() {
        Ok(p) => p,
        Err(code) => {
            log(&format!("取得自己的路徑：失敗，錯誤碼 {code}"));
            return 2;
        }
    };
    if me.to_string_lossy().to_lowercase() != expected.to_string_lossy().to_lowercase() {
        log(&format!(
            "自己的路徑不是預期的位置：{}，預期 {}",
            me.display(),
            expected.display()
        ));
        return 2;
    }
    log(&format!("開始，位置 {}", me.display()));
    step("刪除日誌檔", win::delete_file(&root.app().join(JOURNAL)));
    match win::delete_file(&me) {
        Ok(()) => log("直接刪除正在執行的自己：成功（與預期不同）"),
        Err(code) => log(&format!("直接刪除正在執行的自己：失敗，錯誤碼 {code}")),
    }
    let target = match win::random_hex() {
        Ok(hex) => root.trash().join(format!("{hex}.exe")),
        Err(code) => {
            log(&format!("產生亂數：失敗，錯誤碼 {code}"));
            return 4;
        }
    };
    if !step(
        &format!("改名搬到 {}", target.display()),
        win::rename(&me, &target),
    ) {
        return 4;
    }
    if !step("登記重新開機時刪除", win::delete_on_reboot(&target)) {
        return 5;
    }
    if !step("刪除 <App ID> 資料夾", win::remove_dir(&root.app())) {
        return 6;
    }
    0
}

// ---------- verify ----------

fn verify(roots: &[Root; 3]) -> i32 {
    match win::is_elevated() {
        Ok(false) => {}
        Ok(true) => log("注意：verify 應以一般權限執行"),
        Err(code) => log(&format!("讀取權限資訊：失敗，錯誤碼 {code}")),
    }
    let rows: Vec<(bool, bool)> = roots
        .iter()
        .map(|root| {
            let deleted = log_trash(root, TrashExpect::None).is_some_and(|n| n.is_empty());
            let exists = root.app().join(EXE).is_file();
            log(&format!(
                "{} <App ID>\\uninstall.exe：{}",
                root.name,
                if exists {
                    "存在"
                } else {
                    "不存在（與預期不同）"
                }
            ));
            (deleted, exists)
        })
        .collect();
    log_pending(roots);
    log("摘要");
    log("根目錄 | 重新開機後已刪除 | 再安裝的檔案還在");
    for (root, (deleted, exists)) in roots.iter().zip(rows) {
        log(&format!(
            "{} | {} | {}",
            root.name,
            yes_no(deleted),
            yes_no(exists)
        ));
    }
    0
}

// ---------- cleanup ----------

fn cleanup(out: &Path, roots: &[Root; 3]) -> i32 {
    merge_temp_log(out, &roots[2]);
    let launched = win::module_path().and_then(|exe| {
        win::run_as_admin(&exe, &format!("cleanup-elevated \"{}\"", out.display()))
    });
    match launched {
        Ok(exit) => {
            log(&format!("cleanup-elevated 結束，結束碼 {exit}"));
            exit as i32
        }
        Err(ERROR_CANCELLED) => {
            log("使用者在權限確認視窗按了「否」（錯誤碼 1223）");
            3
        }
        Err(code) => {
            log(&format!("啟動或等待 cleanup-elevated：失敗，錯誤碼 {code}"));
            1
        }
    }
}

/// 刪除根目錄之前的檢查。
fn may_remove(out: &Path, root: &Root) -> bool {
    let Ok(expected) = roots(out) else {
        return false;
    };
    if !expected.iter().any(|r| r.path == root.path) {
        return false;
    }
    let Some(parent) = root.path.parent() else {
        return false;
    };
    if root.name == "c" {
        win::temp_dir().is_ok_and(|t| parent == t.join(TEMP_NAME))
    } else {
        parent.file_name().is_some_and(|n| n == OUTPUT_NAME)
    }
}

fn cleanup_elevated(out: &Path, roots: &[Root; 3]) -> i32 {
    if !require_elevated() {
        return 2;
    }
    let mut failed = false;
    for root in roots {
        let what = format!("刪除 {}", root.path.display());
        if !may_remove(out, root) {
            log(&format!("{what}：不符合刪除條件，跳過"));
            failed = true;
        } else if root.path.symlink_metadata().is_err() {
            log(&format!("{what}：不存在，跳過"));
        } else {
            failed |= !step(&what, fs::remove_dir_all(&root.path).map_err(io_code));
        }
    }
    if let Some(parent) = roots[2].path.parent()
        && may_remove(out, &roots[2])
        && parent.symlink_metadata().is_ok()
    {
        // remove_dir 只刪除空的資料夾
        failed |= !step(
            &format!("刪除空的 {}", parent.display()),
            win::remove_dir(parent),
        );
    }
    i32::from(failed)
}
