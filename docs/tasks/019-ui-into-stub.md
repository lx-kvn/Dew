# 019：把實驗 05 的畫面搬進正式專案

- 狀態：待做
- 危險區：否（只搬畫面，不接安裝核心）
- 建議模型：Sonnet
- 審查：Opus 看一眼（後面 020、021 都蓋在這上面）
- 依賴：無（可以跟 017、018 同時做）
- 相關：ADR-0005（自己畫）、實驗 05 README、`CONTEXT.md`「安裝身分」「解除安裝身分」

## 要做什麼

把 `experiments/05-setup-ui-prototype/src/` 的畫面程式搬到 `crates/stub/src/ui/`，**行為和畫出來的樣子不變**，只整理成正式程式能接的樣子：

1. 檔案：
   - `ui/gfx.rs`（Direct2D、DirectWrite、WIC、影子模糊）
   - `ui/spring.rs`
   - `ui/view.rs`（原本的 `ui.rs`：頁面、拖曳、結果頁、彈簧動畫）
   - `ui/window.rs`（原本 `main.rs` 裡的視窗、訊息迴圈、DPI、深淺色、「減少動態」偵測、`--frame-log`）
   - `ui/mod.rs`：對外只開放一個入口，例如 `ui::run(screen: Screen, work: impl Worker) -> Outcome`。
2. **假資料和假安裝拿出來**，改成由呼叫的人傳進來：
   - `Screen`：身分（安裝／解除安裝）、程式名稱、版本、安裝路徑（顯示用）、圖示（PNG bytes，`None` 就用一般程式圖示；解不開也用一般程式圖示，不能讓視窗打不開）、要不要一開始就顯示「已安裝」頁。
   - 「開始做」交給呼叫的人：畫面在圖示被收下時呼叫 `Worker` 開始做事，Worker 在另一條執行緒跑，用跟實驗一樣的 `PostMessage`（`WM_APP + n`）回報進度和結果。結果的種類（成功、失敗已收乾淨、失敗沒收乾淨＋沒拆掉的清單、解除安裝留下的檔案清單）用一個 enum 傳回畫面，文字還是畫面這邊組。
   - 按鈕「開啟」「在檔案總管中顯示」也交給呼叫的人（callback），畫面不自己開東西。
   - 關閉鈕：安裝中按下時呼叫 Worker 的「取消」（實際取消是 020 的事，這張單只要接好介面）；解除安裝中關閉鈕變暗、按了沒反應（2026-12-13 使用者決定）。
3. **開發用的鍵**（數字鍵切畫面、F／K／Q／W／E／S、D 切深淺色）不要進正式程式。截圖模式改成 `crates/stub/examples/ui_shots.rs`，用假的 `Screen`／`Worker` 產生跟現在一樣的截圖，存到它自己的參數指定的資料夾。
4. **PNG 縮小**：`assets/` 的三張 512 px 圖示（約 460 KB）縮成 256 px（圖示 90 DIP，最大 250% 縮放約 225 px），放到 `crates/stub/assets/`。量縮小前後 release exe 的體積，寫進這張單的「結果」。
5. `crates/stub/Cargo.toml` 加上畫面需要的 `windows` 功能和 `windows-numerics`。

`main.rs` **這張單不改**（命令列照舊），畫面只有 `ui_shots` 會叫到。

## 要改的檔案（不在這裡的不要碰）

- 新增 `crates/stub/src/ui/` 底下的檔案
- 新增 `crates/stub/assets/`（三張縮小的 PNG）
- 新增 `crates/stub/examples/ui_shots.rs`
- `crates/stub/src/lib.rs`（加 `pub mod ui;`）
- `crates/stub/Cargo.toml`、`Cargo.lock`
- 本單（填「結果」）

## 做完長什麼樣子

- `cargo run --release --example ui_shots -- <資料夾>` 產生的截圖跟 `experiments/05-setup-ui-prototype/results/` 裡同名的圖看起來一樣（Opus 會並排比對；圖示縮小後邊緣可能有一點差別，可以接受）。
- `ui/` 底下沒有任何寫死的程式名稱、路徑、假資料（`Haze`、`C:\Users\x\…` 這些只能出現在 `ui_shots.rs`）。
- 沒有開發用的鍵。
- 三個自動檢查都過。
- 這張單的「結果」寫上 release stub.exe 的體積（加畫面前、加畫面後）。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release
cargo run --release --example ui_shots -- ../實驗/05-輸出/shots-019
```

## 不要做的事

- 不要改畫面的樣子、文字、彈簧參數、時間。看到想改的寫在回報裡，不要動。
- 不要接安裝核心、不要改 `main.rs`（020、021 的事）。
- 不要刪 `experiments/05-setup-ui-prototype/`。
- 不要為了過 clippy 加 `#[allow]`；真的需要的話旁邊寫為什麼。

## 結果

（做完填）
