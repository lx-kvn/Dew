# 126：打包錯誤的翻譯移到 `builder`

- 狀態：完成（commit 訊息開頭為「refactor(builder): 錯誤訊息的翻譯移到 builder」）
- 危險區：否。只移動文字和產生訊息的函式，不改變行為
- 建議模型：Sonnet
- 審查：Opus
- 依賴：117、124
- 相關：路線圖的「在終端機以 `dew` 呼叫命令列」、任務單 127

## 要做什麼

2026-12-25 使用者決定命令列的訊息也支援四種語言。命令列需要的錯誤訊息和打包工具相同，而這些翻譯目前放在 `packager`，命令列無法使用。這張單把它們移到 `builder`，讓兩邊共用。打包工具的畫面和文字完全不變，命令列的輸出也不變。

## 要改的檔案

- `crates/builder/Cargo.toml` 和 `Cargo.lock`，加入 workspace 內的 `ui`
- `crates/builder/src/lib.rs`、新增 `crates/builder/src/texts.rs` 和 `crates/builder/src/messages.rs`
- `crates/packager/src/texts.rs`、`make.rs`、`form.rs`、`window.rs`，以及因為路徑改變而無法編譯的呼叫端

## 1. 翻譯

`crates/builder/src/texts.rs` 以 `ui::texts!` 建立，下列項目從 `crates/packager/src/texts.rs` 逐字移過來，四種語言都不改。

- `ID_ERR_` 開頭的 7 項
- `IO_` 開頭的 4 項
- `ERR_` 開頭的 12 項
- `CFG_` 開頭的項目，`CFG_KEPT_OTHER` 除外。這一項只有打包工具使用，留在原處

模組宣告為 `pub mod texts;`。加入和 `packager` 相同的測試 `翻譯表沒有問題`。

## 2. 產生訊息的函式

`crates/builder/src/messages.rs` 放下列函式，內容從 `make.rs` 和 `form.rs` 移過來，邏輯不變。`builder` 的程式庫以 `pub use` 公開前四個。

```rust
pub fn build_message(e: &BuildError, lang: Lang) -> String    // 原本的 friendly
pub fn config_message(e: &ConfigError, lang: Lang) -> String  // 原本的 friendly_config
pub fn id_message(e: &IdError, lang: Lang) -> String          // form.rs 裡 IdError 的對應
pub fn io_reason(e: &io::Error, lang: Lang) -> &'static str
fn with_reason(message: String, source: &io::Error, lang: Lang) -> String
fn last_part(path: &str) -> &str
```

- `packager` 改為呼叫這些函式，不保留同名的轉接函式。`packager` 其他地方也使用 `last_part` 時，把它一起公開。
- 訊息裡的「Dew」來自 `PRODUCT_NAME`。`builder` 如果拿不到這個常數，在回報中說明目前的定義位置和採用的做法，不可以在訊息裡直接寫死。
- 這些函式的測試跟著移到 `messages.rs`，預期值不變。
- `BuildError`、`ConfigError` 和 `IdError` 的 `Display` 這張單不改。

## 做完長什麼樣子

- 打包工具四種語言的文字和修改前完全相同。
- 命令列的輸出和修改前完全相同，`crates/builder/tests/cli.rs` 不用修改。
- 測試總數不減少。`packager` 有檢查 `texts::ALL` 寬度的測試時，確認移走的項目原本是否在檢查範圍內。原本有檢查的項目要在 `packager` 繼續檢查，並在回報中說明。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p builder -p packager -p ui
```

更新 `Cargo.lock` 時只加入 `builder` 對 `ui` 的相依，不升級任何套件。完整測試由 Opus 執行。

## 不要做的事

- 不要執行任何安裝檔、解除安裝程式或 `Dew.exe`，不要觸發權限確認視窗，不要使用 `runas` 或 `--cleanup`。
- 不要讀寫登錄表和 `Program Files`，不要修改 PATH。
- 不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。
- 不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。

## 結果

- 2026-12-25 完成。Opus 以程式核對，移動的 32 項和留在 `packager` 的 61 項都和修改前逐字相同。
- 完整測試列出 921 個，通過 920 個，略過 1 個。
