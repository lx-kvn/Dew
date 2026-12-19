# 093：判斷是否已經安裝時檢查兩種範圍，並決定這次安裝的範圍

- 狀態：完成（commit 訊息開頭為「feat(stub): 判斷是否已經安裝時檢查兩種範圍」）
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus
- 依賴：090、091
- 相關：ADR-0015 第 1、5 節，ADR-0013，CONTEXT.md 的「安裝範圍」

## 要做什麼

安裝畫面打開時，要先知道這次安裝能用哪一個範圍。這張單新增一個唯讀的判斷函式 `install::check_scopes`。它對兩種範圍各呼叫一次既有的 `install::check`，再依照清單的 `scope_default`、`scope_locked` 和兩種範圍的安裝狀態，決定這次的範圍是否可以切換、是否要擋下來。

本單不改安裝畫面，也不改 `main.rs` 的流程。正式的安裝檔仍然只呼叫 `check`。安裝畫面改用 `check_scopes` 是 095 的範圍。

本單另外新增一個測試，確認 090 做好的整台電腦測試環境能完整地安裝和解除安裝。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`（只新增 `mod scope;` 和 `pub use`）
- `crates/stub/src/install/scope.rs`（新檔案）
- `crates/stub/src/install/scope/tests.rs`（新檔案）
- `crates/stub/src/install/tests.rs`（只新增 `Setup` 用整台電腦測試環境的建構方式，以及第 4 節的測試）
- `docs/adr/0015-install-for-all-users.md`（只改第 5 節「兩種範圍都已經安裝過」那一句）
- `docs/tasks/m6/093-decide-scope.md`、`docs/tasks/README.md`（完成時改狀態）

## 1. 型別（`install/scope.rs`）

```rust
use payload::InstallScope;

/// [`check_scopes`] 的結果。
#[derive(Debug)]
pub struct ScopeCheck {
    /// 目前使用者範圍的 [`check`] 結果。
    pub user: Check,
    /// 整台電腦範圍的 [`check`] 結果。
    pub machine: Check,
    /// 這次安裝的範圍要怎麼決定。
    pub decision: ScopeDecision,
}

/// 這次安裝的範圍要怎麼決定（ADR-0015 第 1、5 節）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeDecision {
    /// 安裝的人可以切換範圍。`initial` 是畫面一開始勾選的範圍。
    Choosable { initial: InstallScope },
    /// 範圍已經決定，安裝的人不能切換。
    Fixed { scope: InstallScope, why: FixedWhy },
    /// 不能安裝。
    Blocked(BlockedWhy),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedWhy {
    /// 打包的人鎖定了範圍。
    Locked,
    /// 已經以這個範圍安裝過，升級、重新安裝和降版沿用上次的範圍。
    InstalledBefore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockedWhy {
    /// 打包的人鎖定的範圍與上次安裝的範圍不同。`installed` 是上次安裝的範圍。
    LockedToOther { installed: InstallScope },
    /// 兩種範圍都已經安裝過。
    InstalledInBoth,
}

impl ScopeCheck {
    /// 某一個範圍的 [`check`] 結果。
    pub fn check_for(&self, scope: InstallScope) -> &Check
}
```

`check_for` 的 `User` 回傳 `&self.user`，`Machine` 回傳 `&self.machine`。

## 2. 函式

```rust
/// 唯讀地檢查兩種範圍，決定這次安裝的範圍。不能有任何副作用，規則同 [`check`]。
pub fn check_scopes(user: &Env, machine: &Env, exe: &Path) -> Result<ScopeCheck, InstallError>
```

- 開頭先檢查 `user.scope == Scope::CurrentUser` 且 `machine.scope == Scope::AllUsers`。不符合時直接 `panic!`，訊息為「check_scopes 的兩個環境範圍不對」。這是呼叫者的程式錯誤，不是使用者能遇到的情況。
- 依序呼叫 `check(user, exe)` 和 `check(machine, exe)`。任何一個回傳錯誤，就原樣回傳那個錯誤。先檢查目前使用者，所以兩個都失敗時回傳的是目前使用者的錯誤。
- 「這個範圍已經安裝過」的定義是 `Check::installed.is_some()`。這包含 `Kind::Unrecognized`。只有 `previous_unfinished` 為真、`installed` 為 `None` 的範圍不算安裝過。
- 用清單的 `scope_default`（記為 `d`）和 `scope_locked`（記為 `locked`）依下表決定 `decision`。清單從 `user` 的 `Check::manifest` 取得，兩份 `Check` 的清單相同。

| 目前使用者裝過 | 整台電腦裝過 | `locked` | 結果 |
|---|---|---|---|
| 否 | 否 | 否 | `Choosable { initial: d }` |
| 否 | 否 | 是 | `Fixed { scope: d, why: Locked }` |
| 是 | 否 | 否 | `Fixed { scope: User, why: InstalledBefore }` |
| 是 | 否 | 是，`d` 是 `User` | `Fixed { scope: User, why: InstalledBefore }` |
| 是 | 否 | 是，`d` 是 `Machine` | `Blocked(LockedToOther { installed: User })` |
| 否 | 是 | 否 | `Fixed { scope: Machine, why: InstalledBefore }` |
| 否 | 是 | 是，`d` 是 `Machine` | `Fixed { scope: Machine, why: InstalledBefore }` |
| 否 | 是 | 是，`d` 是 `User` | `Blocked(LockedToOther { installed: Machine })` |
| 是 | 是 | 任何 | `Blocked(InstalledInBoth)` |

- 表中「裝過」的判斷不看 `Kind`。舉例來說，整台電腦範圍是 `Kind::Unrecognized` 時仍然算裝過，所以範圍固定為整台電腦。之後的安裝流程會在那個範圍照既有規則擋下來。
- 決定的規則寫成一個私有的純函式，方便單獨測試：

  ```rust
  fn decide(d: InstallScope, locked: bool, user_installed: bool, machine_installed: bool) -> ScopeDecision
  ```

- 兩種範圍都已經安裝過時一律擋下來。ADR-0015 原本寫「在拆單時決定」，本單決定擋下來，理由是程式無法判斷使用者要保留哪一份。請把 ADR-0015 第 5 節的那一句改為：「兩種範圍都已經安裝過時，安裝檔不安裝，並請使用者先解除安裝其中一份。畫面文字在拆單時決定。」

## 3. 測試（`install/scope/tests.rs`）

### 決定規則

- `decide_每一種組合`：對上表的每一列呼叫 `decide`，結果與表相同。「任何」那一列要把 `locked` 的兩個值和 `d` 的兩個值都測過，共 4 種。總共 12 個組合，可以寫成一張表跑迴圈，但每一個組合失敗時的訊息要寫出是哪一組輸入。

### 實際的測試環境

下面的測試都用 `TestEnv::new()`，`user` 傳 `t.env`，`machine` 傳 `t.env_all_users`。安裝檔用 `env::testing::write_installer` 做出來，清單用 `manifest_for` 再修改 `scope_default` 和 `scope_locked`。

- `兩種都沒裝過_可以切換`：清單 `Machine`、不鎖定。結果是 `Choosable { initial: Machine }`。`user.kind` 和 `machine.kind` 都是 `Kind::Fresh`。
- `兩種都沒裝過_鎖定`：清單 `User`、鎖定。結果是 `Fixed { scope: User, why: Locked }`。
- `裝在目前使用者_沿用`：先用 `install(&t.env, ...)` 安裝一次，再用同一個安裝檔呼叫 `check_scopes`。結果是 `Fixed { scope: User, why: InstalledBefore }`，`user.kind` 是 `Kind::Reinstall`，`machine.kind` 是 `Kind::Fresh`。
- `裝在整台電腦_沿用`：先用 `install(&t.env_all_users, ...)` 安裝一次。結果是 `Fixed { scope: Machine, why: InstalledBefore }`，`machine.kind` 是 `Kind::Reinstall`。
- `鎖定的範圍與上次不同_擋下來`：先裝在 `t.env`，再用清單 `Machine`、鎖定的安裝檔檢查。結果是 `Blocked(LockedToOther { installed: User })`。
- `兩種都裝過_擋下來`：兩個環境各安裝一次。結果是 `Blocked(InstalledInBoth)`。
- `check_scopes_沒有副作用`：在 `兩種都沒裝過_可以切換` 的情境下，呼叫 `check_scopes` 前後，暫存根目錄底下的所有檔案與資料夾和測試機碼底下的所有機碼與值都相同。比較方式沿用 `install/tests.rs` 既有的 `look` 或同類工具。若既有工具只看一個環境，就把兩個環境都看過。

安裝時的安裝目錄用各環境預設的位置 `env.programs_dir.join(&manifest.folder_name)`。

## 4. 整台電腦的測試環境（`install/tests.rs`）

- `Setup` 若固定使用 `t.env`，就新增 `pub(crate) fn all_users() -> Setup`，與 `Setup::new()` 相同，但改用 `t.env_all_users`。若 `Setup` 的結構無法這樣做，就停下來回報，不要大幅改寫 `Setup`。
- 新增測試 `整台電腦的測試環境裝得起來也拆得掉`：
  1. 用 `Setup::all_users()` 安裝。
  2. 日誌的開始紀錄 `scope` 是 `RunScope::Machine`，所有登錄表項目的 `root` 是 `RegRoot::Hkcu`。
  3. `env_all_users.uninstall_key_parent\<App ID>` 存在，`env.uninstall_key_parent\<App ID>` 不存在。
  4. 捷徑在 `env_all_users.start_menu_dir` 底下，`env.start_menu_dir` 底下沒有任何捷徑。
  5. 用 `uninstall::uninstall(&t.env_all_users, <日誌路徑>)` 解除安裝，報告沒有任何拒絕或失敗。
  6. 解除安裝後，安裝目錄、捷徑和解除安裝資訊機碼都不存在。解除安裝資料夾的處理與既有的目前使用者測試相同，照既有測試的斷言寫。

## 每一種情況的處理方式

| 情況 | 結果 |
|---|---|
| 安裝檔沒有負載或負載壞掉 | `check(user, …)` 先回傳錯誤，原樣回傳 |
| 整台電腦範圍的 `AllowedRoots::for_run` 失敗 | `check(machine, …)` 回傳 `InstallError::Roots`，原樣回傳 |
| 整台電腦範圍的未完成標記壞掉 | `check(machine, …)` 回傳 `InstallError::PendingCorrupt`，原樣回傳 |
| 一般權限讀不到 `HKLM` 或 `Common Files\Dew` | `check(machine, …)` 回傳的錯誤原樣回傳。本單不另外處理 |

## 做完長什麼樣子

- 三個自動檢查都通過。
- 上面列出的新測試都存在，名稱可以略有不同，但要在回報中對照列出。
- 既有的測試全部通過，而且斷言沒有被修改。
- 非測試程式沒有任何地方呼叫 `check_scopes` 或 `Env::all_users()`。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要改 `check`、`install`、`install_watched` 的行為。
- 不要改安裝畫面和 `main.rs`。
- 不要寫入或開啟 `HKLM`，不要以系統管理員權限執行任何東西，不要觸發權限確認視窗，不要執行任何安裝檔。

## 審查時會特別檢查的地方

- `check_scopes` 完全沒有副作用。它只呼叫 `check`，不呼叫任何會收拾上次安裝的函式。
- 決定規則與表格逐列相同，尤其是鎖定與上次範圍衝突的兩列。
- 整台電腦的測試環境在解除安裝時沒有碰到目前使用者範圍的任何位置。

## 回報時要逐項列出

- 單子沒有寫到、需要自行判斷的每一個地方，以及做了什麼決定。
- `Setup::all_users` 的做法。
- 新測試的實際名稱與所在檔案。
