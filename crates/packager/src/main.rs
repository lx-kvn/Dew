// 開起來不能跳黑色的命令列視窗
#![windows_subsystem = "windows"]

//! 打包工具 `Dew.exe`：把一個程式的資料夾打包成安裝檔的畫面。
//!
//! 檔案拆法：`window` 是視窗和訊息迴圈，`form` 是填資料頁的欄位和規則，`view` 是狀態、版面和畫畫，`make` 是背景製作和存設定檔，`dialog` 是系統的檔案對話框。

mod dialog;
mod form;
mod make;
mod view;
mod window;

fn main() {
    let mut dark = None;
    let mut open = None;
    let mut out = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            // 給截圖和手測用：不跟系統，強制深色或淺色
            "--dark" => dark = Some(true),
            "--light" => dark = Some(false),
            // 給手測用、不公開：開起來就當作這個路徑被拖進來（真的拖放沒辦法用程式模擬）
            "--open" => open = args.next().map(std::path::PathBuf::from),
            // 給手測用、不公開：按下「製作安裝檔…」時不跳存檔對話框，直接存在這個路徑
            "--out" => out = args.next().map(std::path::PathBuf::from),
            _ => {}
        }
    }
    if let Err(e) = window::run(dark, open, out) {
        // 沒有主控台可以印，只能跳訊息框
        window::fatal(&format!("沒辦法開啟視窗：{e}"));
    }
}
