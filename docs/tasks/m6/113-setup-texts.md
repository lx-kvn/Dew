# 113：安裝和解除安裝畫面的文字改用翻譯表

- 狀態：完成（commit 訊息開頭為「feat(stub): 安裝和解除安裝畫面的文字改用翻譯表」）
- 危險區：否。只修改畫面和截圖工具，`main.rs` 只補上新欄位
- 建議模型：DeepSeek（沒有回應時改派 Sonnet）
- 審查：Opus
- 依賴：112
- 相關：路線圖「多語系」、實驗 15、`experiments/15-i18n-shots/strings.tsv`

## 背景

112 在 `ui::i18n` 建立了 `Lang`、`Text` 和 `ui::texts!`。這張單把安裝和解除安裝畫面上的文字全部改從翻譯表取得，並讓截圖工具可以產生四種語言的截圖。排版的修正由 114 處理，這張單不調整任何位置、大小和字型。

## 要做什麼

### 1. 新增 `crates/stub/src/ui/texts.rs`

- 以 `ui::texts!` 建立翻譯表。內容逐字照 `experiments/15-i18n-shots/strings.tsv` 的 65 句，包括標點和引號。常數名稱是 id 的大寫，例如 `close` 對應 `CLOSE`，`msg_locked_machine` 對應 `MSG_LOCKED_MACHINE`。
- 不可以自行修改任何文字。發現問題時在回報中列出。
- 每一項的順序和檔案相同，並依照用途加上簡短的分組注釋。
- 在 `ui/mod.rs` 加入 `mod texts;`。

### 2. 傳入語言

- `ui/mod.rs` 加入 `pub use ::ui::i18n::Lang;`。
- `Screen` 新增欄位 `pub lang: Lang`，注釋寫「畫面的語言」。
- `main.rs` 建立 `Screen` 的地方一律填 `Lang::ZhTw`，並在旁邊注明 116 會改成系統的語言。
- `Fonts::new(dw: &IDWriteFactory, lang: Lang)` 新增語言參數，`Face` 的 `locale` 使用 `lang.locale()`。`window.rs` 傳入 `screen.lang`。
- `Shooter::new(lang: Lang)` 新增語言參數。

### 3. `view.rs` 和 `window.rs` 的文字

`App` 新增兩個私有方法，畫面上的文字都經由它們取得。

```rust
/// 目前語言的文字。
fn tr(&self, t: Text) -> &'static str;
/// 目前語言的文字，並代入占位符。
fn trf(&self, t: Text, args: &[(&str, &str)]) -> String;
```

對應關係如下。占位符 `{n}` 是程式名稱，`{v}` 是 `new_version` 或「已安裝」頁的 `version`，`{from}` 是已經安裝的版本，`{p}` 是正在執行的程式或改裝的資料夾名稱，`{existing}` 是已經存在的資料夾名稱。

| 位置 | 使用的項目 |
|---|---|
| `UNDO_LABEL`、`OPT_LABEL`、`DENIED_TEXT` | `UNDO`、`SCOPE_OPTION`、`DENIED`，三個舊常數刪除 |
| `open_label` | `OPEN_NAMED`，放不下時用 `OPEN_APP` |
| 每一個「關閉」「取消」「在檔案總管中顯示」按鈕 | `CLOSE`、`CANCEL`、`SHOW_IN_EXPLORER` |
| `Installed` 的標題 | Fresh 用 `DONE_INSTALL`，Upgrade 用 `DONE_UPDATE`，Reinstall 用 `DONE_REINSTALL`，Downgrade 和 Unordered 用 `DONE_INSTALL_VERSION` |
| `Installed` 的內文（`left_behind`、`kept` 有內容） | 只有前者用 `MSG_TEMP_LEFT`，只有後者用 `MSG_KEPT_INSTALL`，兩者都有用 `MSG_TEMP_LEFT_KEPT`，都沒有時是空字串 |
| `InstallRolledBack`、`InstallIncomplete`、`InstallInterrupted`、`InstallNotStarted` 的標題 | 下面的 `fail_title` |
| `InstallRolledBack` 的內文 | `MSG_DISK_FULL`、`MSG_BLOCKED`、`MSG_ROLLED_BACK` |
| `InstallIncomplete` 的內文 | `MSG_INSTALL_INCOMPLETE` |
| `Cancelled` 的標題 | Fresh、Downgrade、Unordered 用 `CANCELLED_INSTALL`，Upgrade 用 `CANCELLED_UPDATE`，Reinstall 用 `CANCELLED_REINSTALL` |
| `Cancelled` 的內文 | Fresh 用 `MSG_NOTHING_INSTALLED`，其他用 `MSG_NOTHING_CHANGED` |
| `Uninstalled` | 標題 `DONE_UNINSTALL`，有保留的檔案時內文是 `MSG_UNINSTALL_KEPT` |
| `UninstallIncomplete` | `FAIL_UNINSTALL_PARTIAL`、`MSG_UNINSTALL_INCOMPLETE` |
| `UninstallInUse` 一個程式 | `TITLE_RUNNING`、`MSG_RUNNING_UNINSTALL` |
| `UninstallInUse` 其他數量 | `TITLE_IN_USE`、`MSG_IN_USE_UNINSTALL` |
| `InstallInUse` 一個程式 | `TITLE_RUNNING`、`MSG_RUNNING_INSTALL` |
| `InstallInUse` 其他數量 | `TITLE_IN_USE`、`MSG_IN_USE_INSTALL` |
| `InstallInterrupted`、`InstallNotStarted` 的內文 | `MSG_INSTALL_INTERRUPTED`、`MSG_NO_FILE_CHANGED` |
| `ElevationDenied` | 安裝畫面和目前的程式使用同一條路徑，照原本對應到相同意思的項目 |
| `UninstallFailed { removed: false }` | `FAIL_UNINSTALL`、`MSG_NOTHING_REMOVED` |
| `UninstallFailed { removed: true }` | `FAIL_UNINSTALL_PARTIAL`、`MSG_UNINSTALL_LEFTOVER` |
| `UninstallInterrupted` | `FAIL_UNINSTALL_PARTIAL`、`MSG_UNINSTALL_INTERRUPTED` |
| `blocked_info` | `TITLE_ALREADY`、`MSG_ALREADY` |
| `scope_blocked_info` | 標題 `CANNOT_INSTALL`，內文是 `MSG_LOCKED_MACHINE`、`MSG_LOCKED_USER`、`MSG_BOTH` |
| `conflict_info` 詢問頁 | `TITLE_CONFLICT`、`MSG_CONFLICT`、按鈕 `INSTALL_TO` |
| `conflict_info` 找不到可用名稱 | 標題 `CANNOT_INSTALL`，內文 `MSG_CONFLICT_FULL` |
| `version_labels`、`downgrade_warning` | `INSTALLED_VERSION`、`DOWNGRADE_WARNING` |
| `progress_text` | 取消中 `PROGRESS_CANCEL`，解除安裝 `PROGRESS_UNINSTALL`，安裝依種類用 `PROGRESS_INSTALL`、`PROGRESS_UPDATE`、`PROGRESS_REINSTALL` |
| 目的地的名稱、等待權限 | `TARGET_INSTALL`、`TARGET_TRASH`、`WAITING_ELEVATION` |
| `window.rs` 的視窗標題 | `WINDOW_INSTALL`、`WINDOW_UNINSTALL` |

- 刪除 `verb()`。新增 `fn fail_title(&self) -> String`，Fresh、Downgrade、Unordered 用 `FAIL_INSTALL`，Upgrade 用 `FAIL_UPDATE`，Reinstall 用 `FAIL_REINSTALL`。
- 結果頁的條件、符號、按鈕順序和動作都不變。
- `kept` 和 `left` 清單的內容仍然是傳入的字串，由 115 處理。

### 4. 截圖工具

`examples/ui_shots.rs` 新增 `--lang <zh-TW|zh-CN|en|ja>`，預設是 `zh-TW`，其他的值顯示用法並回傳 2。檔案開頭的說明也要更新。`Shooter` 和每一個 `Screen` 都使用這個語言。假資料（路徑、檔名和程式名稱）不翻譯。

## 要改的檔案

- `crates/stub/src/ui/texts.rs`（新增）
- `crates/stub/src/ui/mod.rs`、`view.rs`、`window.rs`、`gfx.rs`、`shots.rs`
- `crates/stub/examples/ui_shots.rs`
- `crates/stub/src/main.rs`：只在建立 `Screen` 的地方補上 `lang`

其他檔案的測試如果因為缺少 `lang` 欄位而無法編譯，可以補上欄位，並在回報中列出。

## 測試

- 現有測試比對的繁體中文改成翻譯表的新文字。只能修改預期的文字，不可以刪除測試，也不可以放寬比對的條件。

- 新增以下測試：

| 測試 | 內容 |
|---|---|
| `翻譯表沒有問題` | `ui::i18n::problems(texts::ALL)` 是空的，失敗時列出全部問題。寫在 `texts.rs` |
| `每個結果頁_四種語言都沒有留下占位符` | 四種語言、五種 `InstallKind` 和所有 `Outcome` 的組合，`info_for` 的標題、內文和按鈕都不含 `{` 和 `}`，標題不是空的 |
| `撞名和不能安裝的頁面_四種語言都沒有留下占位符` | `conflict_info` 的兩種情況、`blocked_info` 和三種 `Blocked` |
| `進度文字_依安裝種類` | 繁體中文和英文，五種 `InstallKind`、解除安裝和取消中的完整文字 |
| `開啟時不能安裝和安裝失敗_英文標題不同` | 前者是 `“Haze” can’t be installed`，後者是 `“Haze” couldn’t be installed` |
| `程式名稱含有大括號時原樣顯示` | 名稱是 `{v}`、種類是降版時，完成頁的標題是 `已安裝「{v}」0.1.0` |

## 做完長什麼樣子

- `view.rs` 和 `window.rs` 除了注釋、測試和給開發者看的 `expect` 訊息以外，沒有中文字串。
- 繁體中文的截圖中，除了翻譯表改過的句子以外，其他畫面和修改前相同。Opus 會逐張比對。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub --lib ui:: -- --test-threads=1
cargo run --release --locked --example ui_shots -p stub -- --lang en ../實驗/多語系截圖/113-en
```

`stub` 的完整測試由 Opus 執行。

## 審查重點

- 翻譯表和 `strings.tsv` 逐字相同。Opus 會以程式比對。
- 每個 `Outcome` 對應的項目正確，安裝的文字沒有出現在解除安裝的畫面。
- `Fonts` 和 `Screen` 使用同一種語言。

## 不要做的事

- 不要調整排版，包括縮短名稱、行高和按鈕文字的位置。
- 不要翻譯 log、命令列的文字和 `main.rs` 的訊息框。
- 不要執行安裝檔或解除安裝程式，不要使用 runas，不要使用 `--cleanup`。
- 不要修改 `experiments/`。
- 不要 commit，也不要推送。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 結果

修改後的繁體中文截圖有 32 張和基準不同，差異都是翻譯表改過的句子。
