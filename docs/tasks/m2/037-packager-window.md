# 037：打包工具 `Dew.exe` 的視窗和第一頁

- 狀態：待做
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：036
- 相關：ADR-0010、ADR-0011、實驗 07（`experiments/07-packager-ui/d2d-ui/`）、CONTEXT.md 的「打包工具」「打包設定檔」

## 背景

M2 第 4 步：打包工具的畫面。2026-12-14 使用者決定：exe 叫 **`Dew.exe`**（命令列 `dew-builder.exe` 照留給自動化用）；設定檔做安裝檔時**自動存在安裝檔旁邊**；第一版**不放**安裝畫面預覽。

實驗 07 的 `d2d-ui` 是使用者摸過、選定的雛形，版面、顏色、互動照它做，但程式要重寫成正式的樣子（拆檔案、不寫死假資料、錯誤講清楚）。畫面分三張單：本單做視窗和第一頁，038 做填資料那頁，039 做製作和完成頁。

## 要做什麼

1. 新增 workspace 成員 `crates/packager`（套件名 `packager`），`[[bin]] name = "Dew"`，`main.rs` 開頭 `#![windows_subsystem = "windows"]`（開起來不能跳黑色視窗）。依賴 `ui`（036）、`builder`。
2. 視窗：照實驗 07 `d2d-ui` 的大小（560×460 DIP）、不能拉大小、標題用 `ui::product::PRODUCT_NAME`。每個螢幕各自的 DPI（Per-Monitor V2），換螢幕時跟著換。用 CPU 畫（`D2D1_RENDER_TARGET_TYPE_SOFTWARE`，寫法照 `crates/stub/src/ui/window.rs` 的 `render`）。深淺色跟系統（`ui::system::system_dark`），標題列也要跟著變深色（照空殼 `window.rs` 用 DWM 設定的寫法）；加 `--dark`、`--light` 參數強制，給截圖和手測用。
3. 頁面狀態用一個 `enum Page`，本單只有兩頁：
   - **空白頁**：中間一個虛線圓角框，裡面一行標題「拖進程式的資料夾」、一行小字「或之前存的 .dew.json」，下面一個按鈕「選擇資料夾…」。文字照實驗 07 的語氣，標題講要做什麼、按鈕用動詞。
   - **讀取中**：拖進來或選好之後，掃描在背景執行緒做（`builder::scan`），畫面顯示「正在讀取…」。做完用 `PostMessageW` 通知視窗（照空殼 `Notifier` 的做法），不在背景執行緒碰畫面。
   - 掃描完先進一個**暫時的填資料頁**：只顯示資料夾名稱、檔案數、總大小、猜到的主程式（`Scan::guess_main`）。038 會把它換成真的表單，這頁的狀態結構要留好欄位讓 038 接（見下面）。
4. 拖放：`DragAcceptFiles` + `WM_DROPFILES`。只收第一個項目：
   - 資料夾 → 掃描。
   - 副檔名 `.json` 的檔案 → `builder::BuildConfig::load`，成功就掃描設定檔裡的 `source`。
   - 其他 → 空白頁下面顯示紅字「只能拖資料夾或 .dew.json」，不換頁。
   - 掃描或讀設定檔失敗 → 回空白頁，紅字顯示錯誤訊息（`BuildError`／`ConfigError` 的 `Display`）。
5. 「選擇資料夾…」用 `IFileOpenDialog` 加 `FOS_PICKFOLDERS`（實驗 07 `common/src/lib.rs` 的 `pick_folder`）。
6. 狀態放在一個 `struct App`（之後 038、039 加欄位），裡面存 `source: Option<Scan>`、`config: Option<(PathBuf, BuildConfig)>`（從設定檔來的才有）。畫畫和點擊判斷用同一份版面函式（照實驗 07 的 `layout` → `Vec<(Hit, D2D_RECT_F)>`），不要兩邊各算一次座標。
7. 按鈕滑過有反白、按下馬上有反應（按下時就變色，不是放開才變），照 `apple-design` 的原則。`Tab`／`Enter` 先不做，039 一起補。

建議的檔案拆法：`main.rs`（參數、COM 初始化、跑訊息迴圈）、`window.rs`（視窗程序、DPI、拖放、背景執行緒通知）、`view.rs`（版面和畫畫）、`dialog.rs`（檔案對話框）。

## 要改的檔案（不在這裡的不要碰）

- `Cargo.toml`（workspace members）、`Cargo.lock`
- `crates/packager/`（新）
- 本單、`docs/tasks/README.md`

## 做完長什麼樣子（可以檢查的條件）

- 三個自動檢查都過。版面函式至少有一個單元測試：空白頁的按鈕在視窗內、跟虛線框不重疊。
- `cargo build --release -p packager` 出 `Dew.exe`，雙擊打開不會有黑色視窗。
- 手動（寫進本單「結果」）：拖 `../實驗/測試資料/haze-0.2.0` 進去，看到暫時的填資料頁寫著 `Haze.exe`、2 個檔案；拖一個 `.txt` 看到紅字；`--dark`、`--light` 兩種都開過。
- **只能用測試資料，不能在使用者真的資料夾上跑**。截圖只拍 `Dew.exe` 自己的視窗（實驗 07 的 `shot.ps1` 做法）。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked -p packager
```

## 不要做的事

- 不做表單、不打包（038、039 的事）。
- 不改 `crates/ui`、`crates/builder`、`crates/stub`；缺什麼停下來回報。
- 不接 OLE 拖放、不做拖到上方時反白（ADR-0010 記為還沒決定）。
