# 156：無訊息解除安裝

- 狀態：完成（commit `feat(stub): 新增無訊息解除安裝`）
- 危險區：是。`main.rs` 的解除安裝流程、`end_apps.rs`、`self_delete.rs`
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：155
- 相關：ADR-0019 第 7、8、9 節、ADR-0018 第 2 節、[Issue 2](https://github.com/lx-kvn/Dew/issues/2)

## 要做什麼

解除安裝資料夾裡的 `uninstall.exe` 收到 `/quiet` 時，由同一個行程完成解除安裝，並傳回 ADR-0019 的結束代碼。過程中不顯示視窗和訊息框，也不複製到暫存資料夾。登錄表的 `QuietUninstallString` 已經是這個命令，不需要修改。

安裝檔收到 `/quiet` 時，這張單仍然傳回代碼 2，由下一張單處理。

## 要改的檔案

- `crates/stub/src/main.rs`
- `crates/stub/src/silent.rs`
- 新增 `crates/stub/src/silent/apps.rs`、`crates/stub/src/silent/uninstall.rs`
- `crates/stub/src/end_apps.rs`，只修改檔案開頭的說明
- `crates/stub/src/self_delete.rs`、`crates/stub/src/self_delete/tests.rs`，只修改 `sweep_trash`
- 新增 `crates/stub/tests/silent_uninstall.rs`

## 1. 解析命令列

- `main` 目前使用 `std::env::args()`，參數含有無效的 Unicode 時會 panic。改用 `args_os()`，任何一個參數無法轉換成 `String` 時以代碼 2 結束，不寫入任何檔案。
- `Launch` 新增 `Silent { args: Vec<String>, test: Option<(PathBuf, String)> }`。`launch` 在檢查 `--worker` 和 `ARG_FROM` 之後，以 `silent::args::is_silent` 判斷。符合時，以 `/` 開頭的參數放進 `args`，其他的參數只能是一組 `--test-env <暫存根目錄> <測試機碼>`，並以 `check_test_env` 檢查。有其他內容時是參數錯誤。
- `--worker` 後面的參數不受影響，因此寫檔程式不接受 `/quiet`。
- `refuses_test_args` 不需要修改。`/quiet` 不加入 `TEST_ONLY_ARGS`。

## 2. 流程

`run` 遇到 `Launch::Silent` 時呼叫新的 `run_silent`，在現有的 `Env::current_user` 之前就分開，因為現有的流程失敗時會顯示訊息框。`run_silent` 和它呼叫的函式都不能使用 `show_error`、`machine_env` 或任何 `ui` 的視窗。

1. 建立目前使用者和所有使用者的環境。失敗時傳回 2。
2. 取得執行檔的位置，並執行 `self_delete::sweep`。
3. 以 `role::detect` 判斷身分。安裝檔傳回 2，判斷失敗也傳回 2。
4. 以 `silent::args::parse(Job::Uninstall, …)` 解析參數，失敗時傳回 2。
5. 呼叫 `silent::uninstall::run`，傳回它的代碼。

```rust
pub struct Request<'a> {
    pub user: &'a Env,
    pub machine: &'a Env,
    /// 這次的範圍，由呼叫的人以 `uninstall_env` 選出，是 `user` 或 `machine`。
    pub env: &'a Env,
    pub journal: &'a Path,
    pub exe: &'a Path,
    pub close_apps: CloseApps,
    /// 目前的行程有沒有系統管理員權限。查不到時是 `false`。
    pub elevated: bool,
}
pub fn run(req: &Request) -> Code;
```

`silent::uninstall::run` 依照下列順序執行：

1. App ID 取自 `journal` 上層資料夾的名稱。
2. `env` 是正式的所有使用者範圍（`Scope::AllUsers` 而且 `reg_root` 是 `Hklm`），而 `elevated` 是 `false` 時，以 `user` 的環境開啟記錄檔，記錄原因，傳回 `NeedsAdmin`。這時不讀取日誌的內容，也不結束任何程式。
3. 以 `env` 開啟記錄檔。
4. 執行 `self_delete::sweep_trash(env)`，結果寫入記錄檔。
5. 把目前的工作資料夾改成 `env.data_dir`，失敗時忽略。工作資料夾是解除安裝資料夾時，Windows 不允許刪除它。
6. 以 `uninstall::checked_files` 取得檔案清單，再呼叫 `silent::apps::close`。`checked_files` 傳回錯誤時，記錄原因並依第 7 步的對應傳回代碼，不結束任何程式。`close` 的結果是 `Err` 時記錄程式名稱，傳回 `InUse`。
7. 呼叫 `uninstall_running`，依照下表傳回代碼。
8. 不論成功或失敗都執行 `path_env::notify`，和現有流程相同。這個函式如果只存在於 `main.rs` 引用的模組，確認 `lib` 可以使用它。

| 結果 | 代碼 |
|---|---|
| `Ok`，包含保留使用者修改過的檔案或資料夾 | `Done` |
| `InUse` | `InUse` |
| `NoJournal`、`Journal`、`Mismatch`、`Roots` | `UnknownInstall` |
| `Incomplete`、`Cleanup`、`MoveAway` | `Incomplete` |

比對時列出所有的變體，不使用 `_`，讓之後新增的錯誤在編譯時就會被發現。

## 3. 結束正在使用檔案的 App：`apps.rs`

```rust
/// 傳回 `Ok` 時可以繼續。傳回 `Err` 時是仍在使用檔案的程式。
pub fn close(files: &[PathBuf], how: CloseApps) -> Result<(), Vec<BusyApp>>;
```

| `how` | 動作 |
|---|---|
| `No` | 以 `end_apps::find` 查詢。有任何程式時傳回 `Err`，不結束程式 |
| `Ask` | 查詢之後，以查到的全部名稱呼叫 `end_apps::ask`。`All` 傳回 `Ok`，`Changed` 和 `Left` 傳回 `Err` |
| `Force` | 先執行 `Ask` 的動作。結果是 `Left` 時，以 `Left` 裡的名稱呼叫 `end_apps::force`。`All` 傳回 `Ok`，其他傳回 `Err`。`ask` 的結果是 `Changed` 時不強制結束 |

- 沒有程式正在使用檔案時立即傳回 `Ok`。
- 檔案總管、受保護的程式和系統程式由 `end_apps` 現有的檢查拒絕，這裡不另外處理。
- `end_apps.rs` 開頭的說明寫著「只結束畫面上列出的程式」。補充說明無訊息模式沒有畫面，清單由 `silent::apps` 在同一個行程查詢。

## 4. `sweep_trash`

目前只處理所有使用者範圍。無訊息解除安裝會在目前使用者範圍留下搬走的 `uninstall.exe`，所以改成兩種範圍都處理，其他檢查不改變。正在執行的檔案無法刪除，會列入 `skipped`。

`run` 在執行 `self_delete::sweep` 之後，也以目前使用者的環境呼叫它，因此之後開啟的任何 Dew 安裝檔都會清除這個檔案。`main.rs` 現有的 `sweep_trash` 包裝可以直接使用。

現有的測試如果確認「目前使用者範圍不處理」，改成確認會處理。

## 5. 記錄檔的內容

內容使用英文，不使用現有錯誤型別的 `Display`，因為它們是中文。

| 時機 | 內容 |
|---|---|
| 沒有權限 | `Administrator rights are required.` |
| 清除暫存檔 | 每個刪除的檔案一行 `Removed leftover file: <路徑>`，沒有刪除的一行 `Leftover file still in use: <路徑>` |
| 有程式正在使用檔案 | 每個程式一行 `In use by: <名稱>` |
| 已經結束程式 | `Apps using the files were closed.`，只在原本有程式而且全部結束時寫入 |
| 保留的檔案、資料夾 | `Kept modified file: <路徑>`、`Kept folder: <路徑>` |
| 沒有移除的項目 | `Not removed: <op.name()>`，項目有路徑時加上 ` <路徑>`，錯誤是 `io::Error` 而且有系統代碼時加上 ` (os error <代碼>)` |
| 無法辨識紀錄 | `The installation record cannot be used: <變體名稱>`，變體名稱是 `missing`、`unreadable`、`mismatch`、`not allowed` |
| `Cleanup`、`MoveAway` | `Cleanup failed.`、`The uninstaller could not be moved.`，後者有系統代碼時加上代碼 |
| `uninstall_running` 的 `log` 收到內容 | `Warning: the uninstaller file could not be fully cleaned up.` |
| 完成 | `Uninstalled.` |

## 6. 結束程式之前的檢查：`uninstall.rs`

審查時發現，`files_in_use_check` 只確認日誌可以讀取。日誌不屬於這次的安裝時，無訊息模式會先結束日誌指到的程式，之後才傳回代碼 16。因此補上以下內容。

- `uninstall_with` 第 1 步到第 3 步的檢查移到私有函式 `open_checked(env: &Env, journal_path: &Path, exe: Option<&Path>) -> Result<Installed, UninstallError>`。檢查的內容、順序和錯誤都不改變。`uninstall_with` 改為呼叫這個函式。
- 新增 `pub fn checked_files(env: &Env, journal_path: &Path, exe: &Path) -> Result<Vec<PathBuf>, UninstallError>`。它先呼叫 `open_checked`，再以 `files_to_check` 取得清單，並移除 `exe` 本身和 `roots.check_path` 不允許的路徑。只讀取資料，不寫入任何東西。
- 解除安裝核心之後仍然會重新檢查一次，因為等待程式結束的期間日誌可能改變。
- `files_in_use_check` 和有畫面的流程不改變。
- `check_path` 不包含解除安裝資料夾。其他程式開啟解除安裝資料夾裡的檔案時，無訊息模式不會結束那個程式，由解除安裝核心傳回代碼 11。

## 測試

單元測試使用 `TestEnv`。`silent::apps` 需要真正的行程，做法沿用 `end_apps.rs` 的測試；如果那裡的 `fixture` 是私有的，改成 `pub(crate)` 的測試模組，不要複製一份。

- `close`：沒有程式時三種 `how` 都是 `Ok`。有視窗的程式使用 `No` 時沒有結束，使用 `Ask` 時結束。拒絕結束的程式使用 `Ask` 時傳回 `Err` 而且仍在執行，使用 `Force` 時結束。沒有視窗的程式使用 `Ask` 時傳回 `Err`，使用 `Force` 時結束。
- 每一種 `UninstallError` 對應的代碼。
- 正式的所有使用者範圍而沒有權限時，傳回 `NeedsAdmin`，日誌沒有改變，記錄檔在目前使用者的 `_logs`。`Env` 的 `reg_root` 是 `Hklm` 時，測試只能走到這一步，不能執行真正的解除安裝。
- `sweep_trash` 在目前使用者範圍刪除名稱符合的檔案，名稱不符合的檔案留下。
- `launch` 的解析：`/quiet`；`/quiet` 和 `--test-env`，順序不同；`/quiet` 和 `--log`、`--no-ui`、`--install-to` 都是錯誤；`--worker` 後面有 `/quiet` 是錯誤。

整合測試 `silent_uninstall.rs` 執行真正的 `stub.exe`，做法沿用 `roundtrip.rs`，一律帶 `--test-env`：

- `/quiet` 傳回 0。安裝資料夾、解除安裝資料夾、捷徑和機碼都已移除，`%TEMP%` 沒有複本，`_trash` 裡剩下一個檔案。記錄檔的第一行和最後一行正確。
- 之後再執行任何一支 Dew 程式，`_trash` 就會清除。
- 使用者修改過的檔案會保留，代碼是 0，記錄檔有列出來。
- 檔案被測試行程開啟時傳回 11，全部的檔案、機碼和捷徑都沒有改變。測試行程自己開啟檔案時，不能加上 `/forcecloseapps`，因為會結束測試本身。
- 檔案被另一個沒有視窗的子行程開啟，使用 `/quiet /forcecloseapps` 時傳回 0，子行程已經結束。
- `/quiet /dir=C:\x\y`、`/allusers /quiet`、只有 `/closeapps` 都傳回 2，而且什麼都沒有改變。
- 安裝檔執行 `/quiet` 傳回 2。
- 日誌的內容損壞時傳回 16，什麼都沒有改變。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
PYTHONIOENCODING=utf-8 python ../實驗/工具/stub_tests.py
```

第三個指令把 `stub` 的全部測試分成四個行程執行。

## 審查時會特別檢查的地方

- 從收到 `/quiet` 到結束的每一條路徑都不會顯示視窗或訊息框。
- 傳回 2、10、11、16 時，檔案、登錄表和捷徑都沒有改變。
- 沒有要求 `/closeapps` 或 `/forcecloseapps` 時，不會結束任何程式。
- `sweep_trash` 只刪除名稱符合的檔案，而且不跟隨重新導向點。
- 有畫面的解除安裝流程沒有改變。

## 不要做的事

- 不要修改 `uninstall.rs` 的流程，也不要修改 `end_apps.rs` 的判斷。
- 不要在實體電腦上執行不帶 `--test-env` 的安裝檔或解除安裝程式。
- 不要加入新的套件。不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
