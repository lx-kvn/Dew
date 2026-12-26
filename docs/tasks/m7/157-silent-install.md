# 157：無訊息安裝

- 狀態：完成（commit `feat(stub): 新增無訊息安裝`）
- 危險區：是。這張單會以系統管理員權限安裝，也會結束使用者的程式
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：155、156
- 相關：ADR-0019 第 2、3、4、8、9 節、ADR-0013、ADR-0015、ADR-0018、[Issue 2](https://github.com/lx-kvn/Dew/issues/2)

## 要做什麼

安裝檔收到 `/quiet` 時，不顯示任何視窗，在同一個行程完成安裝，並以 ADR-0019 的結束代碼結束。結束 App 的功能使用任務單 156 的 `silent::apps::close`，所以不另外拆單。

這張單只能安裝到預設位置或已安裝的位置。第一次安裝時使用 `/dir`，一律傳回代碼 14。下一張單才開放。

## 要改的檔案

- 新增 `crates/stub/src/silent/install.rs`
- `crates/stub/src/silent.rs`，加入模組並更新開頭的說明
- `crates/stub/src/main.rs`，只修改 `run_silent`、檔案開頭的說明和相關測試
- `crates/stub/src/secure.rs`，只新增 `is_local_system` 和它的測試
- `crates/stub/src/install.rs`，只在需要時修改可見性，並依第 4 節過濾清單
- `crates/stub/src/install/tests.rs`，只新增第 4 節的測試
- 新增 `crates/stub/tests/silent_install.rs`
- `crates/stub/tests/silent_uninstall.rs`，只處理「安裝檔的_quiet_傳回_2」。這個測試改到新的檔案，或者移除

## 1. `main.rs`

`run_silent` 遇到 `Role::Install` 時，以 `Job::Install` 解析參數。解析失敗時傳回 `BadArgs`。成功時呼叫 `silent::install::run`，並傳回它的代碼。`Role::Uninstall` 的流程不改變。

## 2. `silent/install.rs`

```rust
pub struct Request<'a> {
    pub user: &'a Env,
    pub machine: &'a Env,
    pub exe: &'a Path,
    pub args: &'a Silent,
    /// 目前的行程有沒有系統管理員權限。查不到時是 `false`。
    pub elevated: bool,
    /// 目前的帳號是不是 `SYSTEM`。查不到時是 `false`。
    pub local_system: bool,
}

pub fn run(req: &Request) -> Code;

/// 決定範圍。不讀寫任何東西。
fn choose_scope(decision: ScopeDecision, asked: Option<InstallScope>) -> Result<InstallScope, Code>;
```

依照下列順序執行。前面的步驟不成立時立即結束，不執行後面的步驟。

1. 以 `payload::open` 取得 App ID。失敗或沒有負載時傳回 `Failed`，這時沒有 App ID，所以不寫記錄檔。
2. 呼叫 `check_scopes`。失敗時以 `user` 開啟記錄檔，依照第 3 節的表傳回代碼。
3. 以 `choose_scope` 決定範圍，規則如下。失敗時以 `user` 開啟記錄檔。
   - `Blocked` 傳回 `WrongScope`。
   - `Choosable` 使用參數指定的範圍，沒有指定時使用 `initial`。
   - `Fixed` 而且參數沒有指定範圍，或指定相同的範圍時，使用固定的範圍。指定不同的範圍時傳回 `WrongScope`。
4. 這個範圍的 `Check::kind` 是 `Unrecognized` 時傳回 `UnknownInstall`，以 `user` 開啟記錄檔。
5. 範圍是所有使用者，環境的 `reg_root` 是 `Hklm`，而 `elevated` 是 `false` 時，傳回 `NeedsAdmin`，以 `user` 開啟記錄檔。
6. 範圍是目前使用者，而 `local_system` 是 `true` 時，傳回 `WrongScope`，以 `user` 開啟記錄檔。
7. 從這裡開始，以選定範圍的環境開啟記錄檔。每次執行只開啟一次記錄檔。
8. `kind` 是 `Downgrade`，而參數沒有 `/allowdowngrade` 時，傳回 `NewerInstalled`。版本無法比較時 `kind` 是 `Upgrade`，照常繼續。
9. 決定安裝資料夾。
   - 已經安裝時使用 `Check::install_dir`。參數有 `/dir` 時，以 `ops::files::path_key` 比較兩個路徑，不相同就傳回 `BadDir`。
   - 第一次安裝而且有 `/dir` 時傳回 `BadDir`。
   - 第一次安裝而且 `Check::conflict` 是 `Some` 時傳回 `FolderTaken`。不使用 `proposed`。
   - 其他情況使用 `Check::install_dir`。
10. 呼叫 `self_delete::sweep_trash`，結果寫入記錄檔，格式和 `silent/uninstall.rs` 相同。兩個檔案共用同一個函式。
11. 以 `install::files_in_use_check` 取得清單，再呼叫 `apps::close`。結果是 `Err` 時記錄程式名稱，傳回 `InUse`。原本有程式而且已經結束時記錄一行。
12. 呼叫 `install::install_watched`。進度不處理，`cancel` 固定是 `false`。依照第 3 節傳回代碼。
13. 不論成功或失敗都執行 `path_env::notify`。

安裝完成後不開啟 App，不啟動寫檔程式，也不建立具名管道。第 1 步到第 9 步不可以寫入記錄檔以外的任何東西，也不可以結束任何程式。

上次的安裝或解除安裝沒有完成時，安裝核心會先還原或接著完成它。這時 `files_in_use_check` 的清單是空的，所以 `/closeapps` 不會結束程式。有程式正在使用檔案時由核心傳回錯誤，代碼是 11。

## 3. 錯誤對應的代碼

`fn code_of(error: &InstallError, asked_dir: bool) -> Code`。列出全部的變體，不使用 `_`。

| 錯誤 | 代碼 |
|---|---|
| `Payload`、`NoPayload`、`Step`、`Cancelled` | `Failed` |
| `RolledBack` | `Failed`，不看 `cause` |
| `PendingCorrupt`、`PendingMismatch`、`AlreadyInstalled` | `UnknownInstall` |
| `PreviousCleanupIncomplete`、`RollbackIncomplete` | `Incomplete` |
| `PreviousUninstallIncomplete`，內容是 `UninstallError::InUse` | `InUse` |
| `PreviousUninstallIncomplete`，其他內容 | `Incomplete` |
| `Roots` | `asked_dir` 是 `true` 時為 `BadDir`，否則為 `Failed` |
| `DirNotEmpty` | `FolderTaken` |
| `InUse` | `InUse` |

## 4. 清單只包含可以變更的檔案：`install.rs`

`files_in_use_check` 傳回之前，移除不在下列位置的路徑。這項限制避免日誌列出其他位置的檔案時，結束不相關的程式。

- `roots.check_path` 允許的路徑
- `roots.check_in_uninstall_dir` 允許的路徑

有畫面的流程也使用這個函式，所以同樣適用。安裝核心自己的檢查不改變。

## 5. `secure.rs`

新增 `pub fn is_local_system() -> bool`，以目前行程權杖的使用者 SID 和 `WinLocalSystemSid` 比較。查詢失敗時傳回 `false`。沿用檔案裡現有的權杖查詢方式和資源釋放方式。

## 6. 記錄檔的內容

內容使用英文。不可以寫入錯誤型別的 `Display`，因為它是中文。

- 決定範圍之後寫入 `Scope: current user` 或 `Scope: all users`，以及 `Folder: <路徑>`。
- 依照情況寫入 `New install of version X.`、`Updating from X to Y.`、`Reinstalling version X.`、`Replacing newer version X with Y.`。
- 每一個提早結束的步驟都寫一行原因，並寫出可以使用的參數。例如 `A newer version (X) is installed. Use /allowdowngrade to replace it.`、`The folder is already in use: <路徑>`、`Administrator rights are required.`、`The app is installed for all users.`。
- 成功時寫入 `Installed.`。`kept_beside` 的每個檔案寫入 `Kept modified file: <路徑>`，`left_behind` 的每個項目寫入 `Leftover file still in use: <路徑>`。`warnings` 不是空的時候寫入 `Warning: some cleanup steps did not finish.`。
- 失敗時寫入原因的種類。錯誤或 `cause` 是 `Step`，而且來源是 `io::Error` 時，加上 `(os error N)`。`RolledBack` 加上 `All changes were undone.`，`RollbackIncomplete` 加上 `Some changes could not be undone. Run the installer again to finish.`。

## 測試

`silent/install.rs` 的單元測試：

- `choose_scope` 的全部組合：`Choosable` 的兩種 `initial` 和三種參數、`Fixed` 的兩種範圍和三種參數、`Blocked` 的兩種原因。
- `code_of` 的每一個變體，包含 `Roots` 的兩種 `asked_dir` 和 `PreviousUninstallIncomplete` 的兩種內容。
- 所有使用者範圍使用 `reg_root: Hklm` 而且 `elevated` 是 `false`，傳回 10，兩種範圍的資料夾都沒有改變。這個測試不可以讀寫 `HKLM` 以外的正式位置。`check_scopes` 需要讀取 `HKLM` 時，改為把第 5 步抽成可以單獨測試的函式，並在回報中說明。
- `local_system` 是 `true` 而且範圍是目前使用者，傳回 15，沒有安裝任何檔案。`local_system` 是 `true` 而且範圍是所有使用者，可以安裝。

`install/tests.rs`：日誌混入允許的根以外、確實存在的檔案時，`files_in_use_check` 的清單不含那個檔案，而且仍然包含安裝資料夾的檔案和解除安裝程式。

`secure.rs`：`is_local_system` 在一般的測試行程傳回 `false`。

`tests/silent_install.rs` 以真的 `stub.exe` 加上負載執行，一律帶 `--test-env`，並沿用 `silent_uninstall.rs` 的逾時檢查。

- 第一次安裝，沒有指定範圍，傳回 0。檔案、機碼、捷徑和記錄檔都正確，記錄檔在目前使用者的位置。
- `/allusers` 和 `/currentuser` 安裝到對應的範圍。
- 安裝之後以 `/quiet` 解除安裝，傳回 0，沒有留下檔案、機碼和捷徑。
- 重新安裝和更新傳回 0。更新時保留使用者修改過的檔案，並寫入記錄檔。
- 較舊的版本傳回 12，內容沒有改變。加上 `/allowdowngrade` 傳回 0。
- 預設資料夾已經有其他檔案時傳回 13，那個資料夾和檔案沒有改變，也沒有建立備用名稱的資料夾。
- 第一次安裝使用 `/dir` 傳回 14，沒有建立資料夾。已安裝時，`/dir` 相同傳回 0，大小寫不同也傳回 0，路徑不同傳回 14。
- 已經安裝給目前使用者時，`/allusers` 傳回 15。打包時鎖定另一種範圍時傳回 15。
- 日誌損壞時傳回 16，內容沒有改變。
- 更新時檔案由測試啟動的子行程開啟。沒有參數時傳回 11，子行程仍在執行，內容沒有改變。使用 `/forcecloseapps` 傳回 0，子行程已經結束。
- 降版而且檔案由子行程開啟，使用 `/forcecloseapps` 但沒有 `/allowdowngrade`，傳回 12，子行程仍在執行。這個測試確認檢查完成之前不會結束程式。
- 參數錯誤傳回 2，沒有建立任何檔案。

子行程一律由測試自己啟動。測試行程自己開啟檔案時，不可以使用會結束程式的參數。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 審查時會特別檢查的地方

- 第 1 步到第 9 步沒有寫入記錄檔以外的東西，也沒有結束程式。
- 傳回 10 到 16 的每一條路徑，Dew 都沒有變更 App 的檔案、機碼和捷徑。唯一的例外是核心先完成上次沒有做完的工作。
- 沒有任何路徑會顯示視窗。
- 記錄檔只在確定有權限之後才寫入所有使用者的位置。
- 結束程式使用的清單只包含這個 App 的檔案。

## 不要做的事

- 不要開放第一次安裝的 `/dir`。
- 不要修改 `install_with` 的流程、還原、允許的根和有畫面的流程。第 4 節的過濾除外。
- 不要採用備用資料夾名稱。
- 不要新增相依套件。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
