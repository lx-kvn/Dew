# 102：有上次沒做完的安裝或解除安裝時，範圍固定在那個範圍

- 狀態：完成（commit 訊息開頭為「feat(stub): 有上次沒做完的安裝或解除安裝時固定範圍」）
- 危險區：是。改的是 `crates/stub/src/install.rs` 和 `crates/stub/src/install/` 底下的檔案
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：093、100
- 相關：ADR-0015 第 5 節、ADR-0007、ADR-0013 第 1 點，CONTEXT.md 的「未完成標記」「安裝範圍」

## 要做什麼

`check_scopes` 判斷範圍時，只看兩種範圍各自的 `Check::installed` 是不是 `Some`。以下兩種情況下 `installed` 是 `None`，所以範圍仍然可以切換。

- 上次安裝做到一半就結束，留下未完成標記。`check` 把這種情況回報為 `previous_unfinished == true`、`installed == None`。
- 上次解除安裝拆到登錄表之後就停了。`state::classify` 回傳 `Situation::UninstallUnfinished`，`check` 把它當成沒有安裝過，`Check` 上也沒有欄位標示這種情況。

安裝的人切換到另一個範圍時，原本範圍裡沒做完的變更就沒有機會被還原。2026-12-22 使用者決定，有這兩種情況的範圍要當成已經安裝過，勾選框固定在那個範圍。這次安裝一開始會先還原上次沒裝完的變更，或接著做完上次的解除安裝，這部分 `install_watched` 已經會做，這張單不改。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`：`Check` 新增一個欄位，`check` 填入它。
- `crates/stub/src/install/scope.rs`：`check_scopes` 改用新的判斷。
- `crates/stub/src/install/scope/tests.rs`：新增測試。
- `crates/stub/src/install/tests.rs`：只新增一個測試，不改既有的測試和 `Setup`。

## 1. `Check` 的新欄位

在 `Check` 的 `previous_unfinished` 後面加：

```rust
/// 上次解除安裝拆到登錄表之後就停了（`state::Situation::UninstallUnfinished`）。
/// 真的開始安裝時會先接著做完那次解除安裝。
pub uninstall_unfinished: bool,
```

`check` 在 `let situation = state::classify(env, &app_id, &observed);` 之後算出 `let uninstall_unfinished = matches!(situation, state::Situation::UninstallUnfinished);`，並在建立 `Check` 時填入。`check` 的其他邏輯一律不改。

## 2. `check_scopes`

在 `scope.rs` 新增私有函式：

```rust
/// 這個範圍是否要當成已經安裝過：裝好的、上次沒裝完的、上次沒拆完的都算（ADR-0015 第 5 節）。
fn occupied(c: &Check) -> bool {
    c.installed.is_some() || c.previous_unfinished || c.uninstall_unfinished
}
```

`check_scopes` 呼叫 `decide` 時，第三和第四個參數改成 `occupied(&user_check)` 和 `occupied(&machine_check)`。`decide`、`installed_in`、`ScopeDecision`、`FixedWhy`、`BlockedWhy` 都不改。`decide` 的參數名稱 `user_installed`、`machine_installed` 和 doc 注釋改為「已經安裝過，或有上次沒做完的安裝或解除安裝」的意思，名稱可以維持原樣。

結果如下表。「有東西」代表 `occupied` 是 `true`。

| 目前使用者 | 整台電腦 | 鎖定 | 結果 |
|---|---|---|---|
| 只有未完成標記 | 沒有東西 | 否 | `Fixed { scope: User, why: InstalledBefore }` |
| 沒有東西 | 只有未完成標記 | 否 | `Fixed { scope: Machine, why: InstalledBefore }` |
| 沒有東西 | 解除安裝沒做完 | 否 | `Fixed { scope: Machine, why: InstalledBefore }` |
| 沒有東西 | 只有未完成標記 | 是，鎖定目前使用者 | `Blocked(LockedToOther { installed: Machine })` |
| 已安裝 | 只有未完成標記 | 否 | `Blocked(InstalledInBoth)` |

最後兩列的畫面文字仍然寫「已安裝」。ADR-0015 決定不為這種少見的組合另寫文字，所以這張單不改畫面。

`main.rs` 的 `screen_for` 在 `Choosable` 時有 `debug_assert!`，檢查兩種範圍的 `installed` 都是 `None`。改完後這個斷言仍然成立，不需要改 `main.rs`。

## 3. 不處理的情況

- 不改 `install_watched`、`state.rs`、`pending.rs` 和還原的程式。
- 不改畫面和 `main.rs`。
- 不改寫檔程式 `run_worker` 對安裝位置的核對。

## 做完長什麼樣子

- 某個範圍有未完成標記，或解除安裝沒做完時，`check_scopes` 的結果不會是 `Choosable`。
- 兩種範圍都沒有東西時，結果和改之前完全相同。
- 既有的測試全部不改，而且全部通過。

## 測試

`scope/tests.rs` 新增以下測試。做出未完成標記的方法照 `install/tests.rs` 的 `check_有未完成標記`：建立 `Hooks { fail_point: Some("after_files"), crash: true, ..Hooks::default() }`，呼叫 `s.go(&hooks)` 並確認回傳錯誤，再確認 `s.marker()` 是 `true`。整台電腦範圍用 `Setup::all_users()`。`write_scoped` 要在 `s.go` 之前呼叫，讓安裝檔帶有指定的範圍設定。

做出「解除安裝沒做完」的方法：先用 `install_in(&s, Machine)` 正常安裝，再刪掉整台電腦範圍的解除安裝資訊機碼。機碼路徑是 `format!(r"{}\{}", s.t.env_all_users.uninstall_key_parent, <App ID>)`，App ID 從安裝檔的清單取。刪除前先 `assert!` 路徑以 `TEST_REG_PREFIX` 開頭，再以 `RegDeleteTreeW(HKEY_CURRENT_USER, …)` 刪除。刪完後 `check(&s.t.env_all_users, &s.exe)` 的 `uninstall_unfinished` 必須是 `true`，否則測試要失敗並印出 `Check`。

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `目前使用者有未完成標記_固定在目前使用者` | `Setup::new()`，`write_scoped(User, false)`，目前使用者範圍在 `after_files` 當掉 | `Fixed { scope: User, why: InstalledBefore }`，`c.user.installed` 是 `None`，`c.user.previous_unfinished` 是 `true` |
| `整台電腦有未完成標記_固定在整台電腦` | `Setup::all_users()`，`write_scoped(User, false)`，整台電腦範圍在 `after_files` 當掉 | `Fixed { scope: Machine, why: InstalledBefore }`。預設是目前使用者，所以這個測試同時確認標記比預設優先 |
| `整台電腦解除安裝沒做完_固定在整台電腦` | 上面「解除安裝沒做完」的做法，`write_scoped(User, false)` | `Fixed { scope: Machine, why: InstalledBefore }`，`c.machine.uninstall_unfinished` 是 `true` |
| `有未完成標記_鎖定另一個範圍_擋下來` | 整台電腦範圍在 `after_files` 當掉，之後 `write_scoped(User, true)` | `Blocked(LockedToOther { installed: Machine })` |
| `一邊已安裝_另一邊有未完成標記_擋下來` | `Setup::all_users()`，`write_scoped(User, false)`，先 `install_in(&s, User)`，再讓整台電腦範圍在 `after_files` 當掉 | `Blocked(InstalledInBoth)` |
| `有未完成標記時_check_scopes_沒有副作用` | 整台電腦範圍在 `after_files` 當掉後，用 `look(&s)` 記下現況，呼叫 `check_scopes`，再用 `look(&s)` 比較 | 兩次相同，標記仍然存在 |

`install/tests.rs` 新增一個測試：

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `check_解除安裝沒做完` | 正常安裝後刪掉解除安裝資訊機碼（做法同上，用 `s.key()` 和 `s.t.env`） | `installed` 是 `None`，`uninstall_unfinished` 是 `true`，`previous_unfinished` 是 `false`，`kind` 是 `Kind::Fresh` |

既有測試裡建立 `Check` 的地方如果因為新欄位編譯失敗，只能補上新欄位，不能改其他內容。

如果 `Setup::all_users()` 做出的安裝檔、`look`、`Hooks` 的實際用法和上面描述不同，照實際的程式寫，並在回報中說明。

## 審查時會特別看的地方

- `check` 只多算一個布林值，沒有改變其他欄位的值。
- `occupied` 包含三個條件，沒有漏掉任何一個。
- 刪機碼的測試只刪 `Software\DewTest\` 底下的機碼。
- `check_scopes` 仍然沒有副作用。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要 commit。
- 不要執行安裝檔，不要用 runas 或任何會跳出權限確認視窗的方式啟動程式，不要帶 `--cleanup` 執行任何東西。
- 不要寫 HKLM、Program Files 或真正的 `%APPDATA%`、`%LOCALAPPDATA%`。
- 不要改上面列出以外的檔案。
- 不要加 `#[allow(...)]`。

## 回報時要逐項列出

- 改了哪些函式和欄位。
- 每個新測試的名稱和結果，以及四個指令的結果。
- 單子沒有寫到、自己判斷的地方。

## 實作時的調整

- `Setup::go` 只有 `install::tests` 用得到，所以 `scope/tests.rs` 另外寫了 `crash_after_files`，直接呼叫 `install_with` 做出未完成標記。
- 解除安裝資訊機碼的路徑使用 `install::tests::APP_ID`，沒有從清單讀取。
- 跑完全部測試後，測試機碼和暫存資料夾都沒有留下殘留。

