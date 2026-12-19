# 085：修改六句不符合規則的畫面文字

- 狀態：完成（commit 見 git log 中「任務單 085」）
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus＋使用者看實際視窗
- 依賴：083
- 相關：M5 第四項（使用體驗的流程檢討）、CLAUDE.md「畫面上的文字」

## 要做什麼

M5 第四項檢查畫面文字時，找到七句不符合畫面文字規則的句子。2026-12-19 使用者確認全部照建議的文字修改。其中「輸出檔在來源資料夾裡」那一句由 083 修改，本張單修改其餘六句。

| # | 檔案與位置 | 目前的文字 | 改成 |
|---|---|---|---|
| 1 | `crates/stub/src/main.rs` 的 `check_error_text`，`PendingCorrupt`／`PendingMismatch` 分支 | `上次安裝留下的紀錄無法讀取。為避免弄壞你的檔案，安裝已停止。` | `上次安裝留下的紀錄無法讀取。為避免損壞檔案，已停止安裝。` |
| 2 | `crates/stub/src/main.rs`，`uninstall_screen` 失敗時的 `show_error` | `解除安裝紀錄無法讀取。為避免弄壞你的檔案，沒有做任何變更。` | `解除安裝紀錄無法讀取。為避免損壞檔案，未進行任何變更。` |
| 3 | `crates/stub/src/ui/view.rs`，`Outcome::UninstallFailed { removed: true }` 的說明 | `「{n}」已經移除，但有些資料夾沒有刪掉。` | `「{n}」已移除，但部分資料夾無法刪除。` |
| 4 | `crates/packager/src/view.rs`，`Preview::Failed(_)` 的提示 | `圖示讀不了` | `無法讀取圖示` |
| 5 | `crates/packager/src/view.rs`，`button(Hit::Reset, …)` 的按鈕文字 | `換資料夾` | `選擇其他資料夾` |
| 6 | `crates/packager/src/main.rs`，`window::fatal` 的訊息 | `沒辦法開啟視窗：{e}` | `無法開啟視窗。{e}` |

第 3 句的 `{n}` 是程式名稱，維持原本的 `format!` 寫法。

### 按鈕變寬

第 5 句從三個字變成七個字，原本的按鈕放不下。`crates/packager/src/view.rs` 的版面依照下面修改，其他版面不動。

| 函式 | 目前 | 改成 |
|---|---|---|
| `reset_rect(dy)` | `rect(32.0, 398.0 + dy, 112.0, 430.0 + dy)` | `rect(32.0, 398.0 + dy, 148.0, 430.0 + dy)` |
| `info_rect(dy)` | `rect(124.0, 380.0 + dy, 400.0, 432.0 + dy)` | `rect(160.0, 380.0 + dy, 400.0, 432.0 + dy)` |

按鈕寬度 116 的算法如下。按鈕文字以 13 DIP 估算每個中文字，七個字約 91，左右各留約 12。資料夾資訊的左邊與按鈕右邊維持原本 12 的間距。

`view.rs` 的測試裡寫死這兩個矩形的地方要一起更新，例如 `進階_收起和展開的版面` 裡 `Hit::Reset` 的 `112.0` 改成 `148.0`，`info_rect` 的 `124.0` 改成 `160.0`。同一個測試裡標籤為 `"換資料夾"` 的那一項改成 `"選擇其他資料夾"`。

資料夾資訊變窄之後，測試 `一行放不放得下`（量 `5 個檔案，共 1.0 MB　安裝到「Haze」` 放不放得下一行）如果失敗，不要改測試的字串，停下來回報。

### 註解

`view.rs` 裡提到「換資料夾」的註解（例如「填資料頁底下那排（換資料夾、資料夾資訊、製作、紅字）」與「「換資料夾」：回空白頁。」）改成「選擇其他資料夾」。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/main.rs`
- `crates/stub/src/ui/view.rs`
- `crates/packager/src/view.rs`
- `crates/packager/src/main.rs`
- `docs/tasks/m5/085-screen-copy.md`、`docs/tasks/README.md`（狀態）

## 做完長什麼樣子

- `rg "弄壞你的檔案|有些資料夾沒有刪掉|圖示讀不了|換資料夾|沒辦法開啟視窗" crates` 沒有任何結果。
- 打包工具填資料頁的「選擇其他資料夾」按鈕文字完整顯示，沒有被截斷，也沒有壓到資料夾資訊。Opus 會請使用者開實際的視窗確認。
- 四個自動檢查都通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要改表格以外的畫面文字。
- 不要改 `make.rs`。那一句由 083 修改。
- 不要改 `reset_rect` 與 `info_rect` 以外的版面。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出，不要默默決定。

### 審查

- Opus 看過 diff，並自己重跑四個自動檢查，全部通過。測試 `一行放不放得下` 在資料夾資訊變窄之後仍然通過。
- 使用者在任務單 087 的手測中確認，「選擇其他資料夾」按鈕在淺色和深色模式下都完整顯示，也沒有碰到右邊的資料夾資訊。
