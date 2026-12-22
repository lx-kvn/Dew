# 106：解除安裝程式判斷範圍，整台電腦範圍以權限確認視窗啟動寫檔程式

- 狀態：完成，截圖待使用者確認（commit 訊息開頭為「feat(stub): 解除安裝程式支援整台電腦範圍」）
- 危險區：是。改的是解除安裝的流程，決定要拆哪一個範圍
- 建議模型：Sonnet
- 審查：Opus 逐行審查，使用者看截圖。需要權限確認視窗的部分由 098 手測
- 依賴：097
- 相關：ADR-0015 第 2 節、ADR-0016，CONTEXT.md 的「安裝範圍」「解除安裝資料夾」

## 要做什麼

目前解除安裝一律使用目前使用者的環境，所以裝給整台電腦的程式無法解除安裝。這張單讓解除安裝程式依照日誌的位置判斷範圍。範圍是整台電腦時，使用者把圖示放進資源回收筒，畫面就以 `runas` 啟動解除安裝資料夾裡的 `uninstall.exe --worker … --uninstall`，並顯示它回報的結果。

目前使用者範圍的行為完全不變，包含 4 秒倒數和「復原」。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/main.rs`
- `crates/stub/src/ui/mod.rs`
- `crates/stub/src/ui/view.rs`
- `crates/stub/examples/ui_shots.rs`
- `crates/stub/tests/uninstall_worker.rs`：新增測試。
- `crates/stub/src/secure.rs`：只改錯誤文字。`check_owner` 和 `dir_exists` 也用在 `_trash`，所以錯誤文字要包含實際的路徑，並把「解除安裝資料夾」改為「資料夾」。

## 1. 判斷範圍（`main.rs`）

```rust
/// 依照日誌的位置選擇解除安裝要用的環境。日誌在整台電腦範圍的 `data_dir` 底下剛好兩層
/// （`<data_dir>\<App ID>\<日誌>`）時是整台電腦，其他情況都是目前使用者。
/// 這裡只選環境。日誌的位置是不是正確，由 `uninstall` 的允許的根檢查決定。
fn uninstall_env<'a>(user: &'a Env, machine: &'a Env, journal: &Path) -> &'a Env;
```

比較時不分大小寫。

- 暫存那份的位置、`hand_off`、`is_handed_off_copy` 和 `sweep` 一律使用目前使用者的環境，因為兩種範圍都從同一個暫存資料夾開啟畫面。
- `run_copy` 確認身分並等原檔結束之後，才以 `uninstall_env` 選出環境，再交給 `run_uninstall_ui` 或 `uninstall::uninstall`。
- `run` 在需要執行 `run_copy` 時建立整台電腦範圍的環境。測試環境是 `Env::for_test_all_users` 加上 `install::prepare_test_env`，正式環境是 `Env::all_users()`。這段程式與安裝那一段相同，請抽成一個函式 `machine_env(test: Option<&Args>, say) -> Option<Env>`，兩處共用。失敗時的訊息和結束碼與現在安裝的處理相同。
- 有 `--no-ui` 時照舊在同一個行程裡呼叫 `uninstall::uninstall`，只是環境換成選出來的那一個。`--no-ui` 只能用在測試環境，所以不需要權限。

## 2. 啟動寫檔程式（`main.rs`）

`UninstallWorker` 新增欄位：

```rust
    /// 整台電腦範圍時是 `Some`：以系統管理員權限啟動解除安裝資料夾裡的程式。
    machine: Option<MachineUninstall>,
```

```rust
struct MachineUninstall {
    /// 解除安裝資料夾裡的 `uninstall.exe`。不能使用暫存那份，因為一般權限的程式寫得進去。
    exe: PathBuf,
    /// 正式環境是 `None`。
    test: Option<WorkerTest>,
    launcher: Launcher,
}
```

- `exe` 是 `journal` 所在的資料夾加上 `self_delete::COPY_NAME`。
- `run_copy` 和 `run_uninstall_ui` 要新增參數，把 `Option<&Args>` 傳進來，才能組出測試用的參數。記錄檔的名稱與安裝相同，是 `--log` 的檔名改用 `worker.txt` 副檔名。
- `start` 在 `machine` 是 `Some` 時開「elevate」執行緒，以 `elevated::drive` 驅動。做法與 `InstallWorker::start_machine` 相同，包含 HWND 換成整數、`Foreground` 呼叫 `notify.foreground()`、`Progress` 呼叫 `notify.progress()`。傳給 `drive` 的 `cancel` 是一個永遠不會設起來的 `AtomicBool`。
- 參數由 `uninstall_worker_args(pipe: &str, ui_pid: u32, test: Option<&WorkerTest>) -> Vec<OsString>` 組成，順序是 `--worker <管道> <pid> --uninstall`，後面接測試參數。測試參數的部分與 `worker_args` 共用。
- `check` 在整台電腦範圍不會被呼叫，不需要修改。

`drive` 的結果由 `drive_uninstall_outcome(r: Result<Finished, DriveError>) -> UiOutcome` 轉換：

| `drive` 的結果 | 畫面的結果 |
|---|---|
| `Ok` 而且是四種解除安裝的結果 | `ui_outcome` 的對應 |
| `Ok` 但是安裝的結果 | `UninstallInterrupted`。正常不會發生 |
| `Launch`，錯誤碼 1223 | `ElevationDenied` |
| 其他 `Launch`、`Pipe`、`NotConnected` | `UninstallFailed { removed: false }` |
| `Lost` | `UninstallInterrupted` |

結果也要寫進 `log`，格式是「寫檔程式的結果：…」。執行緒開不起來時，回報 `UninstallFailed { removed: false }`。

`uninstall_screen` 在 `env.scope` 是整台電腦時，把 `Screen::scope` 填成 `Some(ScopeOption { machine: true, enabled: false, other: None })`，目前使用者維持 `None`。

## 3. 畫面（`ui/mod.rs`、`view.rs`）

`Outcome` 新增：

```rust
    /// 寫檔程式在解除安裝途中意外結束：有些項目可能已經移除，再解除安裝一次會接著做完
    UninstallInterrupted,
```

`Screen::scope` 的說明改為「解除安裝畫面只有範圍是整台電腦時是 `Some`，用來決定要不要等待權限，不畫勾選框」。

`view.rs` 的改動如下。

1. 新增私有方法 `fn is_machine(&self) -> bool`，回傳 `self.s.scope.as_ref().is_some_and(|s| s.machine)`。`push_start` 改用它。
2. `start_absorb` 的 `grace` 改為 `self.mode == Mode::Uninstall && !self.is_machine()`。範圍是整台電腦時不倒數，也不送出 `Action::Check`，直接走 `self.working = true; self.push_start();`。
3. 等待權限的文字「正在等待系統管理員權限…」改為安裝和解除安裝都顯示，位置相同。條件從 `install && self.waiting` 改為 `self.waiting`。
4. `work_progress` 的倒數比例只用在有倒數的情況，也就是 `self.mode == Mode::Uninstall && !self.is_machine()`。
5. 等待結束後，解除安裝沒有逐項的進度，進度條會一直是空的。因此 `elevation_ready` 在解除安裝時，把拖曳頁的 `bar.target` 設為 `GRACE_BAR`。安裝不變。
6. `ElevationDenied` 回到拖曳頁之後，解除安裝在 `rect(0.0, 340.0, W, 356.0)` 顯示「未取得系統管理員權限。」，樣式與 `draw_scope` 裡的說明相同，透明度是 `a * d.icon_alpha()`。文字放在常數，兩處共用。
7. `scope_ready` 加上 `self.mode == Mode::Install`，確保解除安裝畫面沒有可以點的隱形區域。
8. `info_for` 新增 `UninstallInterrupted`：符號是 `Glyph::Bang`，標題是「無法完整解除安裝「Haze」」，說明是「解除安裝已中斷。再解除安裝一次，以移除其餘項目。」，只有「關閉」按鈕。

`ElevationDenied` 的結果頁在 `info_for` 裡目前寫的是安裝的文字。解除安裝時正常不會走到這裡，改為顯示與 `UninstallFailed { removed: false }` 相同的頁面，不要顯示「無法安裝」。

## 4. 截圖（`ui_shots.rs`）

新增下列畫面，編號接在 48 後面。`uninstall_machine` 是 `Screen::scope` 為整台電腦、`install_path` 為 `C:\Program Files\Haze` 的解除安裝畫面。

- `49-uninstall-machine`：`Scene::Initial`
- `50-uninstall-machine-waiting`：`Scene::Waiting`
- `51-uninstall-machine-denied`：`Scene::Denied`
- `52-uninstall-interrupted`：`Scene::Result(Outcome::UninstallInterrupted)`

`shot_waiting` 如果只適用於安裝，改到兩種模式都正確。截圖輸出到 `../實驗/106-輸出/`，不放進 Git。

## 不處理的情況

- 不在解除安裝畫面預先顯示盾牌圖示。這一點還沒有決定，之後再問使用者。
- 兩種範圍都安裝了同一個程式時，各自的解除安裝程式只拆自己的範圍，不需要額外處理。
- `journal` 的路徑以 8.3 短檔名或 `\\?\` 開頭表示時，`uninstall_env` 會選到目前使用者的環境，核心會因為允許的根檢查而停下來，不會刪除任何東西。這個情況不另外處理。
- 不改 `elevated/`、`uninstall.rs`、`self_delete.rs`、`window.rs`。

## 測試

### `view.rs` 的 `grace_tests`

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `解除安裝整台電腦_放下就開始_不倒數` | 解除安裝、範圍是整台電腦，`drop_in` | 立刻有一個 `Start`，沒有 `Check`，`waiting` 是 `true`，`grace` 是 `None`。再執行 5 秒仍然只有一個 `Start` |
| `解除安裝整台電腦_沒有復原按鈕` | 同上，執行 1 秒 | `undo_ready()` 是 `false` |
| `解除安裝整台電腦_按否_回到拖曳頁可以再拖` | `work_done(ElevationDenied)`，執行 1 秒，再 `drop_in` | 回到拖曳頁，`denied` 先是 `true`，再拖時是 `false`，總共有兩個 `Start` |
| `解除安裝整台電腦_取得權限後進度條到四分之一` | `elevation_ready()` | `waiting` 是 `false`，`bar.target` 是 `GRACE_BAR` |
| `解除安裝整台電腦_沒有可以點的勾選框` | 對 `scope_center` 呼叫 `hit` | 不是 `Hit::Scope` |
| `解除安裝整台電腦_開始後不能關閉` | `drop_in` 後 `request_close` | `quit` 是 `false`，沒有 `Cancel` |
| `解除安裝中斷_顯示再解除安裝一次` | `show_result` | 標題、說明和按鈕與上面相同 |
| `解除安裝目前使用者_照舊倒數` | `scope` 是 `None` | 4 秒後才有 `Start` |

### `main.rs`

- `uninstall_env`：整台電腦的日誌、目前使用者的日誌、大小寫不同的路徑、多一層或少一層的路徑、完全無關的路徑。後三種之中只有大小寫不同的算整台電腦。
- `uninstall_worker_args` 組出的參數能被 `parse_worker` 讀回 `WorkerJob::Uninstall`，測試參數有和沒有各一次。
- `drive_uninstall_outcome` 上表的每一列。
- `uninstall_screen` 在兩種範圍的 `scope` 值。
- `UninstallWorker` 的 `exe` 指到解除安裝資料夾裡的程式。

### `tests/uninstall_worker.rs`

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `整台電腦範圍_沒有畫面_從原檔開始拆得乾淨` | 安裝到整台電腦的測試環境，執行 `uninstall.exe --test-env … --log … --no-ui`，等 log 的最後一行 | 什麼都沒有裝，log 有「完成：拆掉」 |
| `兩種範圍都安裝_只拆自己的範圍` | 兩種範圍都安裝，執行整台電腦範圍的 `uninstall.exe` | 整台電腦範圍拆乾淨，目前使用者範圍的檔案、機碼和日誌都還在。反過來再做一次 |

## 審查時會特別看的地方

- 啟動的 exe 是解除安裝資料夾裡的那一份，不是暫存那份。
- 目前使用者範圍的倒數、檢查和「復原」都沒有改變。
- 選錯環境時，核心會因為允許的根檢查而停下來，不會拆到另一個範圍。
- 解除安裝畫面不會出現「安裝」的文字。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
cargo run --release --example ui_shots -p stub -- ../實驗/106-輸出
```

## 不要做的事

- 不要 commit。
- 不要手動執行安裝檔或解除安裝程式，不要用 runas 或任何會跳出權限確認視窗的方式啟動程式，不要帶 `--cleanup` 執行任何東西。測試裡的 `launcher` 不能是 `runas_worker`。整合測試以 `--test-env` 加 `--no-ui` 或 `--worker` 啟動程式是允許的。
- 不要寫 HKLM、Program Files 或真正的 `%APPDATA%`、`%LOCALAPPDATA%`。
- 不要改上面列出以外的檔案。
- 不要加 `#[allow(...)]`。

## 回報時要逐項列出

- 改了哪些函式。
- 每個新測試的名稱和結果，以及五個指令的結果。
- 測試結束後，測試機碼和 `%TEMP%` 底下 `DewTest-` 開頭的資料夾各有幾個。
- 單子沒有寫到、自己判斷的地方。
