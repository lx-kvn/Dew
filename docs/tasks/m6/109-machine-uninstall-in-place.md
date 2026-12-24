# 109：整台電腦範圍的解除安裝畫面直接從解除安裝資料夾開啟

- 狀態：完成（b39b446），2026-12-25 使用者手測通過
- 危險區：是（`crates/stub/src/self_delete.rs` 的使用方式和解除安裝的入口）
- 建議模型：Sonnet
- 審查：Opus 逐行審查，使用者手測
- 依賴：106、107、108
- 相關：ADR-0015、ADR-0016，任務單 098

## 要做什麼

任務單 098 的手測發現，使用者從 Windows「設定」解除安裝整台電腦範圍的程式時，解除安裝程式一啟動就有系統管理員權限。目前解除安裝的原檔一律把自己複製到 `%TEMP%\Uninstall-<32 hex>\`，再從那裡開啟畫面。一般權限的程式可以寫入那個資料夾，所以能在複製之後、啟動之前換掉檔案，取得系統管理員權限。

本單做兩件事。

1. 整台電腦範圍開啟畫面時，不再複製到 `%TEMP%`，由解除安裝資料夾裡的原檔直接開啟畫面。目前使用者範圍的流程不變。
2. 解除安裝畫面已經有系統管理員權限時，不會再出現權限確認視窗，所以「資源回收筒」前面不顯示盾牌。

畫面直接從原檔開啟不會妨礙解除安裝。寫檔程式拆完本體之後會把 `uninstall.exe` 改名搬到 `_trash`，正在執行的 exe 可以改名。使用中檢查也已經排除 `uninstall.exe`。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/main.rs`
- `crates/stub/src/secure.rs`（只新增 `is_elevated` 和它的測試）
- `crates/stub/src/self_delete.rs`（只改檔案開頭的文件注釋）
- `crates/stub/src/ui/mod.rs`
- `crates/stub/src/ui/view.rs`
- `crates/stub/examples/ui_shots.rs`
- `crates/stub/tests/uninstall_worker.rs`（只新增測試和需要的 `use`）

## 1. 直接開啟畫面（`main.rs`）

新增判斷函式，兩個地方共用。

```rust
/// 要不要由解除安裝資料夾裡的原檔直接開啟畫面。……（注釋說明原因）
fn opens_in_place(env: &Env, ui: bool) -> bool {
    ui && env.scope == Scope::AllUsers
}
```

`run` 的 `Role::Uninstall` 分支改成下列順序。

1. 照原本的方式檢查參數（`check_shape`）。
2. 照原本的方式計算 `ui`。
3. `ui` 是 `true` 時，以 `machine_env(test_args, say)` 取得整台電腦範圍的環境，失敗時回傳 2。接著以 `uninstall_env(&env, &machine, &journal)` 選擇環境。`opens_in_place` 成立時呼叫 `run_in_place` 並回傳它的結果。
4. 其他情況照原本的方式呼叫 `run_hand_off`。`ui` 是 `false` 時不呼叫 `machine_env`，行為與現在完全相同。

新增函式。

```rust
fn run_in_place(env: &Env, journal: &Path, test: Option<&Args>, say: &mut dyn FnMut(&str)) -> u8
```

它依序做下列事情。

1. 呼叫 `std::env::set_current_dir(&env.data_dir)`，忽略錯誤。工作資料夾是解除安裝資料夾時，寫檔程式會刪不掉那個資料夾。
2. 寫一行記錄 `直接從解除安裝資料夾開啟畫面`。
3. 呼叫 `run_uninstall_ui(env, journal, test, say)` 並回傳它的結果。

`run_copy` 在選好環境之後、開啟畫面之前，新增一項檢查。`opens_in_place(env, ui)` 成立時，以 `refuse("整台電腦範圍的解除安裝程式不能從暫存資料夾執行，不動手".into())` 停止。正常流程不會走到這裡，這是避免別的程式以參數要求暫存那份處理整台電腦範圍。`--no-ui` 只有測試使用，照原本的方式執行。

各種情況的結果如下。

| 範圍 | 畫面 | 原檔 | 暫存那份 |
|---|---|---|---|
| 整台電腦 | 有 | 直接開啟畫面，不建立暫存那份 | 拒絕，結束碼 2 |
| 整台電腦 | `--no-ui` | 交給暫存那份 | 照日誌拆 |
| 目前使用者 | 有 | 交給暫存那份 | 開啟畫面 |
| 目前使用者 | `--no-ui` | 交給暫存那份 | 照日誌拆 |

`main.rs` 開頭和 `self_delete.rs` 開頭的文件注釋要補充這個差別。

## 2. 判斷有沒有系統管理員權限（`secure.rs`）

```rust
/// 目前的行程是否已經有系統管理員權限（權杖已經提升）。查不到時回傳 `false`。
pub fn is_elevated() -> bool
```

以 `OpenProcessToken`（`TOKEN_QUERY`）和 `GetTokenInformation`（`TokenElevation`、`TOKEN_ELEVATION`）實作，用完關閉權杖。任何一步失敗都回傳 `false`，因為這時顯示盾牌比較保險。這個函式只影響畫面，不可以用來決定要不要執行寫檔程式或跳過任何檢查。

## 3. 盾牌（`ui/mod.rs`、`ui/view.rs`、`main.rs`）

- `Screen` 新增欄位 `pub elevated: bool`，注釋寫明只有解除安裝畫面使用，`true` 時不會出現權限確認視窗，所以不顯示盾牌。
- `uninstall_screen` 新增參數 `elevated: bool` 並填入這個欄位。`run_uninstall_ui` 傳入 `secure::is_elevated()`。
- 安裝畫面的 `screen_from_check`、測試和 `ui_shots.rs` 既有的 `Screen` 都填 `false`。安裝畫面的盾牌不在本單的範圍，不要修改。
- `view.rs` 新增方法 `fn shows_uninstall_shield(&self) -> bool`，內容是 `self.mode == Mode::Uninstall && self.is_machine() && !self.s.elevated`。`draw_drag` 裡的 `machine_uninstall` 改用這個方法。不顯示盾牌時，「資源回收筒」照目前使用者範圍的方式置中。
- 等待權限的狀態、不倒數和「未取得系統管理員權限。」都不改。
- `ui_shots.rs` 新增一張截圖，畫面是整台電腦範圍、`elevated` 是 `true` 的解除安裝拖曳頁。名稱是下一個沒有使用的編號加上 `-uninstall-machine-elevated`。

## 測試

`main.rs`：

1. `只有整台電腦範圍的畫面直接從原檔開啟`：以 `Env::for_test` 和 `Env::for_test_all_users` 檢查 `opens_in_place` 的四種組合，只有整台電腦而且 `ui` 是 `true` 時成立。
2. 既有的 `解除安裝畫面_只有整台電腦填範圍` 改為傳入 `elevated`，兩種值都測，並檢查 `Screen::elevated` 與傳入的值相同。

`secure.rs`：

3. `查詢系統管理員權限不會失敗`：連續呼叫 `is_elevated` 兩次，結果相同。測試環境有沒有系統管理員權限不一定，所以不檢查是哪一個值。

`ui/view.rs`：

4. `解除安裝整台電腦_已有權限時不顯示盾牌`：`app_uninstall_machine()` 的 `shows_uninstall_shield()` 是 `true`。把 `a.s.elevated` 改為 `true` 之後是 `false`。目前使用者範圍的解除安裝和整台電腦範圍的安裝都是 `false`。
5. `解除安裝整台電腦_已有權限時照樣不倒數`：`elevated` 是 `true` 時，放下圖示之後立刻有一個 `Action::Start`，沒有倒數。

`tests/uninstall_worker.rs`：

6. `解除安裝程式開著時_寫檔程式照樣拆得乾淨`：模擬畫面從原檔開啟的情況。以 `CREATE_SUSPENDED` 啟動一個 `uninstall.exe`（工作資料夾設為 `env_all_users.data_dir`），它不會執行任何程式碼，但是檔案處於執行中的狀態。接著執行 `f.uninstall()`，結果是 `Uninstalled { kept: [] }`，結束碼 0，`assert_nothing_installed` 通過，`_trash` 裡有一個檔案。然後結束並等待那個暫停的行程，再呼叫 `sweep_trash`，`_trash` 不存在。測試失敗時也要結束那個行程，請用有 `Drop` 的小型結構包住它。

不要新增會開啟真實視窗或訊息框的測試。

## 做完長什麼樣子

- 新測試和既有測試都通過。既有測試只因為 `Screen` 的新欄位和 `uninstall_screen` 的新參數而修改。
- 三個自動檢查都通過，沒有新增 `#[allow]`。
- 以 `cargo run --release --example ui_shots -p stub -- ../實驗/109-輸出` 產生截圖，淺色和深色各一張。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 審查重點

- 正式環境的整台電腦範圍沒有任何路徑會在 `%TEMP%` 執行程式。
- 目前使用者範圍的流程和 `--no-ui` 的流程沒有改變。
- `is_elevated` 只影響盾牌。
- 開啟畫面的行程沒有保留解除安裝資料夾裡的檔案或資料夾的控制代碼，工作資料夾也不在裡面。

## 不要做的事

- 不要執行 `setup.exe`、`uninstall.exe` 的正式流程或 `--cleanup`，不要使用 `runas`，不要觸發權限確認視窗。自動測試在測試環境啟動行程沒有問題。
- 不要寫入 `HKLM`、Program Files、Common Files、ProgramData 或開始功能表。
- 不要改 `uninstall.rs`、`roots.rs` 和寫檔程式的流程。
- 不要 commit，也不要推送。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。

## 手測

| 步驟 | 使用者的操作 | 預期 |
|---|---|---|
| 1 | 雙擊新的安裝檔，裝給整台電腦 | 顯示已安裝 |
| 2 | 從 Windows「設定」解除安裝，在權限確認視窗按「是」 | 畫面開啟，「資源回收筒」前面沒有盾牌 |
| 3 | 把圖示放進資源回收筒 | 沒有再出現權限確認視窗，沒有倒數，顯示已解除安裝 |

解除安裝的期間和結束之後，由 Opus 確認 `%TEMP%` 沒有新的 `Uninstall-` 資料夾，正式位置只剩 `_trash`。

2026-12-25 使用者以新的安裝檔安裝並解除安裝了一次。Opus 在期間每隔約 0.3 秒查看一次 `%TEMP%`，結束後再檢查正式位置，結果如下。

- 解除安裝程式開啟約 3 秒後結束。這段期間沒有在 `%TEMP%` 看到 `Uninstall-` 資料夾。
- 程式資料夾、捷徑、「已安裝的應用程式」的項目和 `<App ID>` 資料夾都已移除。
- `Installer Cache` 裡只剩 `_trash` 和其中的一個 exe，兩者都已登記在重新開機時刪除。

使用者回報「資源回收筒」前面沒有盾牌，解除安裝正常完成。三個步驟都符合預期。

## 已知的限制

範圍的判斷使用路徑的文字比對。以 8.3 短檔名的路徑啟動 `uninstall.exe` 時，會被當成目前使用者範圍，仍然複製到 `%TEMP%`，之後由「允許的根」檢查拒絕，不會解除安裝任何東西。Windows「設定」使用 `UninstallString` 記錄的完整路徑，不會遇到這個情況。
