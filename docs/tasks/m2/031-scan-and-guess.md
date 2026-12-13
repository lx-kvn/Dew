# 031：掃描來源資料夾、猜預設值

- 狀態：完成（commit 見 README 總表）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：030
- 相關：實驗 07（`experiments/07-packager-ui/common/src/lib.rs` 的 `scan`、`guess_main`、`exe_version`）、ADR-0010

## 要做什麼

選了資料夾之後，打包工具要先幫忙填好名稱、版本、主程式。實驗 07 已經寫過一版、使用者摸過，照它搬進 `builder`，補上測試。

1. `pub fn scan(source: &Path) -> Result<Scan, BuildError>`：遞迴列出所有檔案（相對路徑、`/` 分隔、依路徑排序）、總大小、所有 `.exe`。不跟著資料夾連結（symlink／junction）走進去，遇到就當錯誤回報是哪一個。
2. 猜主程式 `Scan::guess_main()`：照實驗 07 的規則，依序比：路徑不含 `unins`、`setup`、`update`、`crash`、`helper`、`install`（不分大小寫）的優先 → 檔名跟資料夾名開頭對得上的優先 → 在最上層的優先 → 檔案大的優先。這些只是排順序，不會把任何 exe 排除（資料夾裡只有 `setup.exe` 時還是猜它）。沒有任何 `.exe` 時回傳 `None`。
3. 從 exe 的版本資訊讀 `ProductName`、`ProductVersion`（沒有就用 `FileVersion`、再沒有就用固定版本資訊的數字）。**讀出來要去掉前後空白**：實驗 07 遇過名稱後面補了 56 個空格的 exe。
4. 猜名稱：版本資訊的 `ProductName` → 沒有就用主程式檔名去掉 `.exe`。
5. 預設輸出檔名 `default_output_name(name, version) -> String`：`{名稱} {版本} 安裝檔.exe`，名稱、版本裡 Windows 不准的字元拿掉。
6. 單元測試：用測試自己建的暫存資料夾放假檔案測 1、2、5；3、4 拿系統裡一定有的 exe（例如 `%SystemRoot%\System32\notepad.exe`，路徑從 Windows API 拿，不寫死）確認讀得出東西、沒有前後空白。

## 要改的檔案（不在這裡的不要碰）

- `crates/builder/**`
- 紀錄：本單、`docs/tasks/README.md`

## 做完長什麼樣子

- 對 `../實驗/測試資料/haze-0.2.0` 跑 `scan` → 猜出主程式 `Haze.exe`、名稱 `Haze`、版本 `0.2.0`（寫一個 `#[ignore]` 的測試，資料夾不存在就跳過）。
- 三個自動檢查都過。

## 不要做的事

- 不做畫面、不做設定檔。
- 猜不到不要亂填：主程式猜不到就回 `None`，讓呼叫的人決定。

## 結果

公開的 API（`builder` 根）：

- `scan(&Path) -> Result<Scan, BuildError>`：遞迴列檔，遇到 symlink／junction 回 `ReadSource`（路徑是相對來源資料夾的連結位置）。
- `Scan { source, files: Vec<ScanFile{path,size}>, total_bytes, exes }`，路徑 `/` 分隔、依路徑排序。
- `Scan::guess_main() -> Option<&str>`、`guess_name(main) -> String`、`guess_version(main) -> Option<String>`。
- `exe_product_name(&Path)`、`exe_version(&Path)`：`ProductVersion` → `FileVersion` → 固定版本數字；字串都去前後空白、空的當沒有。
- `default_output_name(name, version) -> String`。
- 程式在 `crates/builder/src/scan.rs`，測試在 `src/scan/tests.rs`；`Cargo.toml` 加了 `Win32_Storage_FileSystem`。

測試（13 個 + 1 個 `#[ignore]`）：列檔排序與大小、空資料夾、資料夾不存在、junction 被回報（建不起 junction 就跳過）、主程式猜測四條規則（避開 unins、資料夾名對得上、最上層再比大小、只有 setup 時仍猜它）、猜名稱退回檔名、讀系統 notepad 的版本資訊且無前後空白、複製的 notepad 走完整猜測流程、預設輸出檔名去非法字元。

Haze（`cargo test -p builder -- --ignored`）：通過，主程式 `Haze.exe`、名稱 `Haze`、版本 `0.2.0`（資料夾不存在會跳過）。

2026-12-14 Opus 審過。小幫手自己訂的介面（`guess_main` 回傳相對路徑、多了 `guess_version`、`exe_product_name`）都同意，033、034 照這個用。Opus 補了一個退路：版本資訊的字串先照 exe 登記的語言找，找不到再試 `040904b0`、`040904e4`、`000004b0`。有些 exe 登記的語言跟實際存字串的地方對不上，只照登記的找會讀不到名稱和版本。
