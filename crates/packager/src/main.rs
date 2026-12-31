// 開起來不能跳黑色的命令列視窗。測試程式保留主控台子系統，否則它啟動的主控台程式
// （例如 `cmd`）會各自開啟新的終端機視窗，搶走正在使用電腦的人的焦點。
#![cfg_attr(not(test), windows_subsystem = "windows")]

//! 打包工具 `Dew.exe`：把一個程式的資料夾打包成安裝檔的畫面。
//!
//! 檔案拆法：`window` 是視窗和訊息迴圈，`form` 是填資料頁的欄位和規則，`view` 是狀態、版面和畫畫，`welcome` 是歡迎頁和設定面板的版面和畫畫，`update_panel` 是更新面板的版面和畫畫，`discard` 是捨棄變更警示的版面和畫畫，`stage_page` 是「安裝畫面」分頁和切換鈕，`stage` 是背景畫出預覽圖，`update_window` 是安裝更新時的小視窗，`make` 是背景製作和存設定檔，`settings` 是打包工具自己的設定，`dialog` 是系統的檔案對話框。

mod dialog;
mod discard;
mod form;
mod make;
mod settings;
mod stage;
mod stage_page;
mod texts;
mod update;
mod update_panel;
mod update_window;
mod view;
mod welcome;
mod window;

use settings::{LangChoice, Store};
use ui::i18n::Lang;
use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};

fn main() {
    // 第一件事：之後載入的 DLL 一律只從 System32 找（匯入表裡的 DLL 由連結參數
    // /DEPENDENTLOADFLAG 負責，見 build.rs）。擋不住就不要繼續跑。
    // SAFETY: 沒有指標參數，只改這個行程之後載 DLL 的搜尋範圍。
    if let Err(e) = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) } {
        // 這時還不知道介面語言，所以使用系統的語言。
        let lang = LangChoice::default().lang();
        window::fatal(&format!(
            "{} (0x{:08X})",
            texts::FATAL_WINDOW.get(lang),
            e.code().0 as u32
        ));
        return;
    }
    // 更新程式的參數要在其他參數之前處理。路徑可能無法轉成 UTF-8，所以使用 `args_os`。
    let raw: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    match update::run_command(&raw) {
        update::RunCommand::Absent => {}
        update::RunCommand::Valid(args) => std::process::exit(update_window::run(&args)),
        update::RunCommand::Invalid => std::process::exit(2),
    }
    let mut update_result = None;
    #[cfg(update_test)]
    let mut update_view = None;
    let mut dark = None;
    let mut open = None;
    let mut out = None;
    let mut lang = None;
    let mut settings = None;
    let mut update_json = None;
    let mut max_height = None;
    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            // 給截圖和手測用：不跟系統，強制深色或淺色
            "--dark" => dark = Some(true),
            "--light" => dark = Some(false),
            // 給手測用、不公開：開起來就當作這個路徑被拖進來（真的拖放沒辦法用程式模擬）
            "--open" => open = args.next().map(std::path::PathBuf::from),
            // 給手測用、不公開：按下「製作安裝檔…」時不跳存檔對話框，直接存在這個路徑
            "--out" => out = args.next().map(std::path::PathBuf::from),
            // 給截圖和手測用、不公開：指定畫面語言
            "--lang" => lang = Some(parse_lang(args.next().as_deref())),
            // 給手測用、不公開：限制填資料頁的內容高度（DIP），大螢幕也能測試捲動
            "--max-height" => {
                max_height = args
                    .next_if(|v| !v.starts_with("--"))
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .map(|v| v.max(480.0))
            }
            // 給截圖和手測用、不公開：從這個檔案讀取發布清單來檢查更新，不連線
            "--update-json" => update_json = args.next().map(std::path::PathBuf::from),
            // 給測試和手測用、不公開：指定設定檔的位置
            // 後面沒有值時完全不讀寫設定，不可以改用使用者的設定檔
            "--settings" => {
                settings = Some(
                    args.next_if(|v| !v.is_empty() && !v.starts_with("--"))
                        .map(std::path::PathBuf::from),
                )
            }
            // 給截圖用、不公開、只在測試更新的版本中存在。`downloading` 顯示下載中的
            // 更新面板，`installing` 顯示安裝更新的小視窗。兩者都不連線
            #[cfg(update_test)]
            "--update-view" => update_view = args.next(),
            // 更新程式重新開啟 Dew 時傳入結果
            update::UPDATE_RESULT => {
                update_result = args.next().and_then(|v| update::Outcome::from_arg(&v));
            }
            _ => {}
        }
    }
    // 只顯示視窗，不清除更新資料夾，也不讀取設定檔
    #[cfg(update_test)]
    if update_view.as_deref() == Some("installing") {
        let lang = lang.unwrap_or_else(|| LangChoice::default().lang());
        std::process::exit(update_window::preview(dark, lang));
    }
    // 測試和手測指定設定檔時，不可以接觸使用者的資料
    if settings.is_none() {
        update::clean_up(update_result.is_some());
    }
    let store = match settings {
        Some(path) => path.map(Store::at),
        None => Store::for_user(),
    };
    // 介面語言：`--lang` 優先，其次是設定檔
    let choice = lang
        .map(LangChoice::Fixed)
        .unwrap_or_else(|| store.as_ref().map(Store::load).unwrap_or_default().language);
    let lang = choice.lang();
    let start = update_result.map(update_panel::Start::Result);
    #[cfg(update_test)]
    let start = start
        .or((update_view.as_deref() == Some("downloading"))
            .then_some(update_panel::Start::Downloading));
    let options = window::Options {
        dark,
        open,
        out,
        choice,
        store,
        update_json,
        start,
        max_height,
    };
    if let Err(e) = window::run(options) {
        // 沒有主控台可以印，只能跳訊息框
        window::fatal(&format!(
            "{} (0x{:08X})",
            texts::FATAL_WINDOW.get(lang),
            e.code().0 as u32
        ));
    }
}

/// `--lang` 的值。沒有值或不認得時用繁體中文。
fn parse_lang(value: Option<&str>) -> Lang {
    match value {
        Some("zh-CN") => Lang::ZhCn,
        Some("en") => Lang::En,
        Some("ja") => Lang::Ja,
        _ => Lang::ZhTw,
    }
}
