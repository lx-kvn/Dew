# 097：寫檔程式可以執行整台電腦範圍的解除安裝，並把自己改名搬走

- 狀態：完成（commit 訊息開頭為「feat(stub): 寫檔程式可以執行整台電腦範圍的解除安裝」）
- 危險區：是。改的是 `uninstall.rs`、`self_delete.rs`，以及會刪除檔案的流程
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：104、105
- 相關：ADR-0009、ADR-0015 第 2 節、ADR-0016、實驗 14，CONTEXT.md 的「解除安裝資料夾」「日誌」

## 要做什麼

整台電腦範圍的解除安裝由寫檔程式執行。寫檔程式就是 `Common Files\Installer Cache\<App ID>\uninstall.exe`，以系統管理員權限啟動。它不能從 `%TEMP%` 啟動，因為一般權限的程式寫得進去。

Windows 不允許刪除正在執行的 exe，但允許在同一顆磁碟裡改名。因此寫檔程式拆完本體之後，先把自己改名搬到 `<data_dir>\_trash\<32 個小寫十六進位字元>.exe`，再拆入口，最後刪除解除安裝資料夾。搬走的檔案登記為重新開機時刪除。

這張單做寫檔程式這一端，以及管道上的結果種類。判斷範圍、啟動寫檔程式和畫面由 106 處理。做完這張單之後，使用者看得到的行為不變。

## 要改的檔案（不在這裡的不要碰）

- `crates/ui/src/product.rs`：新增常數。`stub` 以 `pub use ::ui::product;` 轉出這個模組。
- `crates/stub/src/self_delete.rs` 和 `crates/stub/src/self_delete/tests.rs`：改名搬走、放回原位、清除暫存資料夾。
- `crates/stub/src/uninstall.rs` 和 `crates/stub/src/uninstall/tests.rs`：新增由正在執行的解除安裝程式自己拆的入口。
- `crates/stub/src/elevated/msg.rs` 和 `crates/stub/src/elevated/tests.rs`：新增結果種類。
- `crates/stub/src/main.rs`：寫檔程式的參數和流程。
- 新增 `crates/stub/tests/uninstall_worker.rs`。`crates/stub/tests/worker.rs` 只在編譯失敗或參數錯誤的案例需要時才改。

## 1. `crates/ui/src/product.rs`

```rust
/// 整台電腦範圍的解除安裝程式把自己改名搬走時使用的資料夾，在 `data_dir` 底下（任務單 097）。
/// 名稱含有底線，App ID 只有英數字，所以不會與某個程式的解除安裝資料夾同名。
pub const TRASH_DIR_NAME: &str = "_trash";
```

## 2. `self_delete.rs`

```rust
/// 正在執行的解除安裝程式改名搬走的結果。
#[derive(Debug)]
pub struct MovedAway {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// 把正在執行的 `exe` 改名搬到 `<data_dir>\_trash\<32 hex>.exe`。呼叫前要先通過允許的根檢查。
pub fn move_away(env: &Env, exe: &Path) -> io::Result<MovedAway>;

/// 把搬走的檔案放回原位。原位已經有檔案時失敗，不覆蓋。
pub fn put_back(moved: &MovedAway) -> io::Result<()>;

/// 登記搬走的檔案和暫存資料夾在重新開機時刪除。只有正式環境的整台電腦範圍才登記。
pub fn delete_on_reboot(env: &Env, moved: &MovedAway) -> io::Result<()>;

/// 刪除 `<data_dir>\_trash` 裡之前留下的檔案，資料夾空了就一起刪除。
pub fn sweep_trash(env: &Env) -> SweepReport;
```

### `move_away`

1. 暫存資料夾不存在時以 `fs::create_dir` 建立，只建立最後一層。`data_dir` 一定存在，因為 `exe` 就在它底下。
2. 以 `fs::symlink_metadata` 確認暫存資料夾是資料夾，而且沒有 `FILE_ATTRIBUTE_REPARSE_POINT` 屬性。不符合時回傳錯誤，不搬。
3. 以 `random_hex()` 產生檔名，以 `MoveFileExW(from, to, MOVE_FILE_FLAGS(0))` 改名。不加任何旗標，所以不會跨磁碟複製，也不會覆蓋既有的檔案。
4. 改名失敗時，以 `ops::remove::delete_empty_dir` 刪除空的暫存資料夾，再回傳改名的錯誤。

如果 `crates/stub/src/ops/` 已經有「改名而且不覆蓋」的函式（任務單 080 的 `rename_new`），就直接使用它，並確認它對正在執行的 exe 有效。它以要求 `DELETE` 權限的 handle 改名時，結果可能與 `MoveFileExW` 相同，但要由測試證明。

### `put_back`

以相同的方式把 `to` 改名回 `from`，成功後以 `delete_empty_dir` 刪除空的暫存資料夾，刪除的結果忽略。

### `delete_on_reboot`

`env.scope == Scope::AllUsers && env.reg_root == RegRoot::Hklm` 不成立時直接回傳 `Ok(())`，因為登記會寫入 HKLM，測試不能這樣做。成立時依序以 `MoveFileExW(path, NULL, MOVEFILE_DELAY_UNTIL_REBOOT)` 登記檔案和暫存資料夾。順序不能相反，因為重新開機時會依登記的順序刪除，資料夾要空了才刪得掉。檔案登記失敗時立刻回傳錯誤。

### `sweep_trash`

1. `env.scope` 不是 `AllUsers` 時回傳空的報告。
2. 暫存資料夾不存在時回傳空的報告。不是資料夾或帶有重新導向點屬性時，寫進 `skipped`，不處理裡面的東西。
3. 只處理名稱剛好是 32 個小寫十六進位字元加上 `.exe` 的項目，其他名稱不看也不寫進報告。每一個都以 `ops::remove::delete_file(path, None)` 刪除。`Outcome::Done` 寫進 `removed`，`Skipped` 不記錄，其他寫進 `skipped`。正在執行的檔案刪不掉，屬於 `skipped`。
4. 最後以 `delete_empty_dir` 刪除暫存資料夾。裡面還有東西時會回傳 `Kept`，不需要處理。

檔名的檢查寫成私有函式 `is_trash_name(name: &OsStr) -> bool`，並與 `is_copy_dir_name` 共用十六進位的判斷。

## 3. `uninstall.rs`

新增公開函式：

```rust
/// 由解除安裝資料夾裡正在執行的 `exe` 自己解除安裝（整台電腦範圍的寫檔程式，任務單 097）。
/// 與 [`uninstall`] 的差別是拆完本體之後，先把 `exe` 改名搬走，再拆入口。
pub fn uninstall_running(env: &Env, journal: &Path, exe: &Path, log: &mut dyn FnMut(&str))
    -> Result<UninstallReport, UninstallError>;
```

`uninstall_with` 新增一個參數 `running: Option<Running>`，`Running` 是私有的結構，帶有 `exe: &Path` 和 `log: &mut dyn FnMut(&str)`。既有的 `uninstall` 傳入 `None`，行為完全不變。既有測試呼叫 `uninstall_with` 的地方可以補上 `None`。

`running` 是 `Some` 時，流程有以下差別。

1. 在步驟 2、3 的檢查之後，確認 `exe` 就是這個程式的解除安裝程式。條件是 `roots.check_in_uninstall_dir(exe)` 成功，而且檔名不分大小寫等於 `uninstall.exe`。不符合時回傳 `UninstallError::Roots` 或 `UninstallError::Mismatch`，這時什麼都沒有動。
2. 步驟 4 檢查使用中的程式時，從要查的檔案裡排除 `exe`。比對時不分大小寫。不排除的話，Windows 會回報寫檔程式自己正在使用這個檔案，解除安裝永遠無法開始。
3. 步驟 5 的本體拆完而且沒有問題之後，呼叫 `self_delete::move_away(env, exe)`。
   - 失敗時回傳新的錯誤 `UninstallError::MoveAway(io::Error)`。這時入口和日誌都還在，可以再解除安裝一次。`Display` 的文字是「無法移走正在執行的解除安裝程式：<原因>。再執行一次解除安裝會接著拆」。不能使用 `Cleanup`，因為它代表全部都拆完了，畫面會顯示程式已經移除。
   - 成功時接著拆入口。日誌裡 `uninstall.exe` 的項目會因為檔案不在而回傳 `Skipped(NotFound)`，這不算問題。
4. 入口拆完後，如果報告裡有問題，呼叫 `self_delete::put_back`，讓使用者還能再解除安裝一次，再照原本的方式回傳 `Incomplete`。放回失敗時只寫 log。
5. 入口沒有問題時，呼叫 `self_delete::delete_on_reboot`。失敗時只寫 log，不影響結果，因為下次有整台電腦範圍的安裝或解除安裝時，`sweep_trash` 會再刪除。
6. 步驟 6 的收尾不變。收尾失敗時不把 `exe` 放回去，因為這時登錄表的解除安裝資訊已經拆掉，剩下的由安裝檔依照日誌收拾。

本體沒有拆乾淨時，不呼叫 `move_away`。

`stop_after` 的測試用流程不受影響。

檔案開頭的說明要補上這個入口，並修正「呼叫的時候 uninstall.exe 不能是正在跑的那支」這一句，說明 `uninstall_running` 是例外。

## 4. `elevated/msg.rs`

`Finished` 新增四種結果，並把型別的說明改為安裝或解除安裝的結果。

```rust
    /// 解除安裝完成。`kept` 是留下的檔案和資料夾，內容是顯示用的文字。
    Uninstalled { kept: Vec<String> },
    /// 解除安裝沒有做完。`left` 是顯示用的項目，入口還在，可以再解除安裝一次。
    UninstallIncomplete { left: Vec<String> },
    /// 有程式開著要刪除的檔案，什麼都沒動。
    UninstallInUse { apps: Vec<String> },
    /// 解除安裝失敗。`removed` 是 `true` 時程式已經移除，只是收尾沒有做完。
    UninstallFailed { removed: bool },
```

`ToWorker` 不改。解除安裝不能取消，也不從管道接收任何資訊。

## 5. `main.rs`

### 參數

命令列是 `--worker <管道名稱> <畫面 pid> --uninstall [--test-env <暫存根目錄> <測試機碼>] [--log <檔案>]`。

`WorkerArgs` 的 `install_to: PathBuf` 改為 `job: WorkerJob`。

```rust
/// 寫檔程式要做的事。
#[derive(Debug, PartialEq, Eq)]
enum WorkerJob {
    Install { install_to: PathBuf },
    /// 解除安裝自己所在的解除安裝資料夾對應的程式。
    Uninstall,
}
```

- `--uninstall` 和 `--install-to` 同時出現時回傳錯誤「--uninstall 和 --install-to 不能一起使用」。
- 兩個都沒有時，錯誤維持「缺 --install-to <資料夾>」。
- `--uninstall` 出現兩次時回傳錯誤。
- 其他檢查不變。

檔案開頭的參數說明要補上這一行。

### 流程

`run_worker` 的第 1、2 步和建立環境的步驟由兩種工作共用。安裝的流程、訊息、結束碼和執行順序都不能改變。怎麼拆函式由實作的模型決定，但要在回報中說明。

解除安裝的流程放在 `run_uninstall_worker`，依序如下。

1. 連上管道並送出 `Foreground`。做法與安裝相同，失敗時結束碼是 3，什麼都沒有動。
2. 不開接收執行緒，因為解除安裝不能取消。管道的連線物件要保留到函式結束。畫面在途中關閉時，解除安裝繼續做完。
3. 建立整台電腦範圍的環境，做法與安裝相同。
4. 取得自己的位置，以 `role::detect` 確認身分是 `Role::Uninstall { journal }`。
5. 把目前的工作資料夾改到 `env.data_dir`，失敗時忽略。工作資料夾是解除安裝資料夾時，資料夾會刪不掉。
6. 以 `exe` 上層資料夾的名稱當作 App ID，確認 `roots::uninstall_dir(&env, app_id)` 就是 `exe` 的上層資料夾，比對時不分大小寫。名稱不是英數字，或位置不同時停下來。接著呼叫 `secure::secure_existing(&env, app_id)`，失敗時停下來。這一步一定要在讀取日誌之前，因為它會檢查資料夾的擁有者。
7. 從 `journal` 讀出安裝資料夾。做法是 `journal::read` 之後呼叫 `uninstall::installed(&env, &runs)`，與 `uninstall_screen` 相同。日誌最後一段的 App ID 與資料夾名稱不同時停下來，比對時不分大小寫。
8. 呼叫 `self_delete::sweep_trash(&env)`，結果只寫 log。
9. 呼叫 `uninstall::uninstall_running(&env, &journal, &exe, …)`。
10. 以 `log_uninstall` 寫 log，再把結果轉成 `Finished` 送出。

第 3 到 7 步任何一步失敗時，都還沒有刪除任何東西。這時寫 log，送出 `Finished::UninstallFailed { removed: false }`，結束碼是 1。`worker_refuse` 目前固定送出 `RolledBack`，要改為由呼叫的人決定送出的結果。

結束碼：`Finished::Uninstalled` 是 0，其他結果是 1，連不上管道是 3，參數錯誤是 2。

安裝的寫檔程式也要在建立環境之後、`install_watched` 之前呼叫 `self_delete::sweep_trash(&env)`，結果只寫 log。位置在 `worker_refuse` 的所有檢查之後。

### 結果的轉換

新增 `uninstall_finished(result: &Result<UninstallReport, UninstallError>, install_dir: &Path) -> Finished`，內容照現在 `uninstall_outcome` 的對應，另外 `MoveAway` 對到 `UninstallIncomplete { left: ["uninstall.exe"] }`，因為入口還在，可以再解除安裝一次。`uninstall_outcome` 改為呼叫它再經過 `ui_outcome`，既有測試的預期值不變。`ui_outcome` 新增四種結果的對應，對到 `UiOutcome` 的 `Uninstalled`、`UninstallIncomplete`、`UninstallInUse`、`UninstallFailed`，第二個值是 `None`。

管道上一則訊息最多 64 KB，留下的檔案很多時會超過，結果就送不出去，畫面會誤以為解除安裝中斷。因此 `run_uninstall_worker` 送出之前，先以 `fit_list(list: Vec<String>) -> Vec<String>` 縮短 `kept`、`left` 和 `apps`。規則是從頭開始累加每一項的 `len() * 2 + 4`，總和超過 48 × 1024 時，捨去這一項和後面全部的項目。`*2` 是因為 JSON 會把反斜線寫成兩個字元。`uninstall_finished` 本身不縮短，因為目前使用者範圍不經過管道。

## 不處理的情況

- 不改 `run`、`run_hand_off`、`run_copy`、`run_uninstall_ui` 和 `UninstallWorker::start`。
- 不改 `crates/stub/src/ui/`。
- 不改 `undo.rs`、`roots.rs`、`install.rs`、`secure.rs`。
- 改名搬走之後、解除安裝做完之前，電腦當機的情況不另外處理。日誌還在，安裝檔會照既有的規則收拾。

## 測試

### `self_delete/tests.rs`

正在執行的 exe 以 `stub.exe` 以外的現成程式模擬。做法照 014、015 既有的測試；沒有合適的輔助函式時，把 `%SystemRoot%\System32\ping.exe` 複製到暫存資料夾執行 `-n 30 127.0.0.1`，測試結束前結束這個行程。

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `正在執行的程式搬得走_原資料夾刪得掉` | 執行中的複本在 `<data_dir>\<App ID>\uninstall.exe` | `move_away` 成功，原位沒有檔案，`_trash` 裡有一個名稱符合規則的檔案，原資料夾可以刪除 |
| `搬走後放回原位` | 接著呼叫 `put_back` | 原位的內容相同，`_trash` 不存在 |
| `放回時原位已有檔案_不覆蓋` | 搬走後在原位寫入別的內容 | `put_back` 失敗，原位的內容不變，`_trash` 的檔案還在 |
| `暫存資料夾是重新導向點_不搬` | `_trash` 是 junction | `move_away` 失敗，`exe` 還在原位，junction 的目標是空的 |
| `測試環境不登記重新開機刪除` | `t.env_all_users` | 回傳 `Ok`，檔案還在。測試前後讀取 `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager` 的 `PendingFileRenameOperations`，確認裡面沒有這個測試的路徑 |
| `清除暫存資料夾_只刪符合名稱的` | `_trash` 裡有一個符合名稱的檔案、一個 `keep.txt`、一個大寫十六進位名稱的檔案 | 只刪除第一個，資料夾留著 |
| `清除暫存資料夾_空了就刪` | 只有符合名稱的檔案 | 檔案和資料夾都不在 |
| `清除暫存資料夾_正在執行的留著` | 執行中的檔案 | 在 `skipped` 裡，檔案還在 |
| `清除暫存資料夾_是重新導向點_不進去` | `_trash` 是 junction，目標裡有符合名稱的檔案 | 目標裡的檔案還在 |
| `清除暫存資料夾_目前使用者範圍不處理` | `t.env` 的 `data_dir\_trash` 裡有符合名稱的檔案 | 檔案還在 |

### `uninstall/tests.rs`

用既有的 `Setup` 安裝，`exe` 是解除安裝資料夾裡的 `uninstall.exe`。

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `自己拆_全部拆乾淨_搬走的檔案留在暫存資料夾` | `uninstall_running` | 成功，安裝目錄、捷徑、機碼、解除安裝資料夾都不在，`_trash` 裡剛好一個檔案 |
| `自己拆_exe_不在解除安裝資料夾_什麼都不動` | `exe` 傳入安裝目錄的主程式 | 回傳錯誤，前後的狀態相同 |
| `自己拆_exe_檔名不對_什麼都不動` | `exe` 傳入解除安裝資料夾裡的 `icon.png` 或日誌 | 回傳 `Mismatch`，前後的狀態相同 |
| `自己拆_本體沒拆乾淨_不搬走` | 以 `skip_in_use_check` 跳過檢查並鎖住主程式 | 回傳 `Incomplete`，`uninstall.exe` 還在，`_trash` 不存在。放開後再拆一次會拆乾淨 |
| `自己拆_搬不走_入口和日誌都還在` | `_trash` 的位置放一個檔案 | 回傳 `MoveAway`，機碼、日誌、`uninstall.exe` 都在。移開那個檔案後再拆一次會拆乾淨 |
| `自己拆_入口沒拆乾淨_放回原位` | 以 `skip_in_use_check` 跳過檢查並鎖住 `icon.png` | 回傳 `Incomplete`，`uninstall.exe` 回到原位，`_trash` 不存在，日誌還在。放開後再拆一次會拆乾淨 |
| `自己拆_三段日誌_拆乾淨` | `three_runs()` | 與第一個測試相同 |

### `elevated/tests.rs` 和 `main.rs` 的單元測試

- 四種新結果編碼後再解碼，內容相同。
- `parse_worker`：只有 `--uninstall`、`--uninstall` 加 `--test-env` 和 `--log`、與 `--install-to` 同時出現、出現兩次、兩個都沒有。
- `ui_outcome` 四種新結果的對應，以及 `MoveAway` 對到 `UninstallIncomplete`。
- `fit_list`：短的清單不變；很長的清單縮短後，`Finished::Uninstalled` 編碼成功；反斜線很多的清單編碼成功；空的清單不變。

### `tests/uninstall_worker.rs`

以一般權限執行，全部使用 `TestEnv`。先以 `worker.rs` 的方式，由寫檔程式安裝到整台電腦範圍的測試環境，再直接啟動解除安裝資料夾裡的 `uninstall.exe --worker … --uninstall --test-env …`，由 `drive` 驅動。需要的輔助函式複製過來即可，不要為了共用而改動 `worker.rs`。

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `寫檔程式拆得乾淨` | 正常 | 結果是 `Uninstalled { kept: [] }`，第一個事件是 `Foreground`，結束碼 0，什麼都沒有裝。`_trash` 裡剛好一個檔案，行程結束後 `sweep_trash` 刪得掉 |
| `使用者改過的檔案留著` | 安裝後改寫 `data/readme.txt` | `kept` 有這個檔案，檔案內容不變 |
| `程式開著時什麼都不動` | 測試行程以不共用的方式開啟 `app.exe` | `UninstallInUse`，全部還在，結束碼 1 |
| `安裝檔收到_uninstall_不動手` | 以安裝檔執行 `--uninstall` | `UninstallFailed { removed: false }`，全部還在，結束碼 1 |
| `目前使用者範圍的解除安裝程式不動手` | 安裝到 `t.env`，再執行它的 `uninstall.exe --worker … --uninstall` | `UninstallFailed { removed: false }`，全部還在，結束碼 1 |
| `沒連上管道時不動手` | 管道名稱不正確 | `NotConnected`，結束碼 3，全部還在 |
| `畫面中途關閉也會拆完` | 收到 `Foreground` 之後，畫面端立刻關閉管道 | 等行程結束後，什麼都沒有裝。這個測試不使用 `drive`，直接使用管道的公開函式；如果公開函式不夠，改為回報，不要擴大公開範圍 |
| `解除安裝後可以再安裝` | 拆完後立刻再安裝一次 | 安裝成功，新的 `uninstall.exe` 在，舊的暫存檔已經被清除 |

## 審查時會特別看的地方

- 每一個刪除和改名都先確認位置，沒有使用遞迴刪除。
- `running` 是 `None` 時，`uninstall_with` 的行為完全不變。
- 所有會停下來的檢查都在第一個刪除之前。
- `move_away` 之後的每一條失敗路徑，日誌都還在，或入口已經放回。
- 測試環境不會呼叫 `MOVEFILE_DELAY_UNTIL_REBOOT`。
- 安裝的寫檔程式除了多清一次暫存資料夾之外沒有改變。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要 commit。
- 不要手動執行安裝檔，不要用 runas 或任何會跳出權限確認視窗的方式啟動程式，不要帶 `--cleanup` 執行任何東西。整合測試以 `--test-env` 啟動程式是允許的。
- 不要寫 HKLM、Program Files 或真正的 `%APPDATA%`、`%LOCALAPPDATA%`。
- 不要改上面列出以外的檔案。
- 不要加 `#[allow(...)]`。

## 回報時要逐項列出

- 改了哪些函式，`run_worker` 怎麼拆。
- 每個新測試的名稱和結果，以及四個指令的結果。
- 測試結束後，測試機碼和 `%TEMP%` 底下 `DewTest-` 開頭的資料夾各有幾個。
- 單子沒有寫到、自己判斷的地方。

## 實作時的調整

`_trash` 要和解除安裝資料夾一樣設定存取權限，並且檢查擁有者。原因是 `put_back` 會把 `_trash` 裡的檔案搬回受保護的解除安裝資料夾，而那個檔案之後會以系統管理員權限執行。如果 `_trash` 是一般使用者事先建立的，搬走的檔案可能被掉包。因此 `secure.rs` 新增 `create_trash`，`move_away` 在建立暫存資料夾之前呼叫它。呼叫失敗時 `move_away` 回傳錯誤，解除安裝的結果是 `MoveAway`，入口不會被拆除。這項調整修改了原本列在「不處理的情況」裡的 `secure.rs`。

`ops::files::rename_new` 是旗標為 0 的 `MoveFileExW`，它不以要求 `DELETE` 權限的 handle 改名。`move_away` 和 `put_back` 直接使用它，測試已確認它對正在執行的 exe 有效。

入口沒有拆乾淨時，`uninstall.exe` 會放回原位。解除安裝時先移除登錄表的項目，再移除圖示和 `uninstall.exe`，所以「設定」裡的項目這時可能已經移除。使用者要執行安裝檔，由安裝檔依照日誌收拾。
