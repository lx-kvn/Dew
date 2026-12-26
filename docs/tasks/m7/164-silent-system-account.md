# 164：以 `SYSTEM` 帳號執行無訊息安裝

- 狀態：完成（commit `fix(stub): 修正 SYSTEM 帳號無法執行無訊息安裝`）
- 危險區：是。這張單改變安裝之前的檢查
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：159
- 相關：ADR-0019 第 4 節、ADR-0015 第 5 節、任務單 163、[Issue 2](https://github.com/lx-kvn/Dew/issues/2)

## 問題

任務單 163 在虛擬機以 `SYSTEM` 執行安裝檔，`/quiet` 和 `/quiet /allusers` 都傳回 1。預期的結果分別是 15 和 0。

`SYSTEM` 的使用者資料夾是 `%SystemRoot%\System32\config\systemprofile`，位於 Windows 資料夾底下。`check_scopes` 先檢查目前使用者範圍，允許的根拒絕 Windows 資料夾底下的位置，所以傳回 `InstallError::Roots`。無訊息安裝因此在決定範圍之前就結束。部署工具大多以這個帳號執行，所以這個問題會讓無訊息安裝無法用於部署。

允許的根的規則是正確的，不可以放寬。修正的方式是在帳號是 `SYSTEM` 時不檢查目前使用者範圍，因為這個帳號本來就不能安裝給目前使用者。

## 要改的檔案

- `crates/stub/src/install/scope.rs` 和它的測試
- `crates/stub/src/silent/install.rs` 和它的測試

不要修改 `roots.rs`、`env.rs`、`install.rs` 的 `check` 和有畫面的流程。

## 1. `install/scope.rs`

```rust
/// 帳號是 `SYSTEM` 時使用。只檢查所有使用者範圍，並當成目前使用者範圍沒有安裝過。
pub fn check_machine_only(machine: &Env, exe: &Path) -> Result<(Check, ScopeDecision), InstallError>;
```

- `machine.scope` 不是 `AllUsers` 時 panic，和 `check_scopes` 相同。
- 呼叫一次 `check(machine, exe)`，再以 `decide(預設範圍, 是否鎖定, false, occupied(&檢查結果))` 取得決定。
- 沒有任何副作用。
- `check_scopes` 的行為和簽章不改變。

## 2. `silent/install.rs`

- `run` 取得 App ID 之後，`req.local_system` 是 `true` 時呼叫 `check_machine_only`，否則維持呼叫 `check_scopes`。`local_system` 是 `true` 時，任何路徑都不可以對 `req.user` 呼叫 `check`，也不可以在 `req.user` 寫入記錄檔。
- `local_system` 是 `true` 時，記錄檔一律使用 `req.machine`。這個帳號有系統管理員權限，所以可以寫入。包含 `check_machine_only` 失敗、`choose_scope` 失敗，以及範圍是目前使用者而傳回 15 的情況。
- 選定的範圍是目前使用者時傳回 `WrongScope`，原因的文字和目前相同。這時沒有目前使用者範圍的 `Check`，所以記錄檔只寫入 `Scope: current user` 和原因，不寫入 `Folder:`。
- `proceed` 的參數改成可以表示「沒有目前使用者範圍的檢查結果」。不可以用所有使用者範圍的 `Check` 代替，也不可以用 `unwrap` 或 `expect` 處理這種情況。
- `local_system` 是 `false` 時，所有步驟的順序、記錄檔的位置和內容都不改變。

結果如下。

| 已安裝的範圍 | 負載的預設範圍 | 鎖定 | 參數 | 代碼 |
|---|---|---|---|---|
| 沒有 | 目前使用者 | 否 | 沒有 | 15 |
| 沒有 | 目前使用者 | 否 | `/allusers` | 0 |
| 沒有 | 目前使用者 | 是 | `/allusers` | 15 |
| 沒有 | 所有使用者 | 否 | 沒有 | 0 |
| 沒有 | 所有使用者 | 否 | `/currentuser` | 15 |
| 所有使用者 | 目前使用者 | 否 | 沒有 | 0，更新 |
| 所有使用者 | 目前使用者 | 是 | 沒有 | 15 |

## 測試

- `scope.rs`：`check_machine_only` 在沒有安裝、已經安裝、鎖定目前使用者而且已經安裝到所有使用者時的決定。
- `silent/install.rs`：上表的每一列，使用測試環境和 `local_system: true`。
- `silent/install.rs`：重現虛擬機的情況。`req.user` 的資料夾設成允許的根會拒絕的位置，也就是 Windows 資料夾底下不存在的子資料夾，路徑由 Windows API 或現有的測試工具取得，不寫死。`local_system: true` 加上 `/allusers` 傳回 0，沒有參數時傳回 15。測試只讀取路徑，不可以在 Windows 資料夾寫入任何東西，並在測試確認那個子資料夾仍然不存在。
- 同樣的環境使用 `local_system: false` 時仍然傳回 1，確認測試真的重現了原本的問題。
- `local_system` 是 `true` 而傳回 15 時，記錄檔在所有使用者範圍的位置，最後一行是 `Exit code: 15`，目前使用者的 `data_dir` 沒有建立。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p stub -- --test-threads=1 scope`
- `cargo test --locked -p stub -- --test-threads=1 silent`

完整的測試由 Opus 執行。

## 不要做的事

- 不要 commit，不要修改 `docs/`。
- 不要放寬允許的根。
- 不要讓 `SYSTEM` 可以安裝給目前使用者，也不要自動改成所有使用者範圍。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 審查重點

- `local_system` 是 `true` 時，沒有任何路徑讀寫 `req.user`。
- `local_system` 是 `false` 時，行為完全不變。
