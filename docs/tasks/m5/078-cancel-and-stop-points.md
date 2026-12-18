# 078：停靠點的取消與故意失敗收成一個函式，並檢查測試的停靠點清單

- 狀態：完成
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑四個自動檢查
- 依賴：077
- 相關：ADR-0007、ADR-0013、任務單 077、M5 架構檢討的候選 02

這張單的內容原本寫在任務單 077。2026-12-19 任務單 077 合併了骨架，Opus 依合併後的程式碼評估了原本的兩項，結論如下。

## 評估的結論

### 取消

取消目前有五種傳法：

1. `Ctx` 帶一個 `AtomicBool`。
2. `Ctx::stop_point` 檢查這個旗標，取消時回傳 `InstallError::Cancelled`。
3. `gate_point` 檢查同一個旗標，取消時回傳 `files::InstallError::Stopped`。它是 `files::Upgrade::gate` 的實作。
4. `FileInstaller` 的 `watch` 閉包以回傳 `false` 表示取消。
5. `put_file` 的 `stop` 參數，目前一律傳 `ctx.stop_point`。

`ops/files.rs` 不認得 `Ctx` 和 `InstallError`，所以第 3、4 種回呼是必要的。第 5 種已經就是第 2 種。真正重複的是第 2 種和第 3 種：兩者各自用 `#[cfg(test)]` 寫了一遍「測試要在這裡取消就設旗標、旗標設了就停、測試要在這裡失敗就失敗」，只有錯誤的型別不同。本張單把這段判斷收成一個函式 `halt_at`，兩者都改成呼叫它，再各自轉成自己的錯誤型別。取消的錯誤用 `is_cancelled` 從 `RolledBack` 取出的做法不改，因為回滾後仍然要知道原因是取消。

### 停靠點

停靠點目前是沒有型別的字串，散在 `install.rs`、`ops/files.rs`、`install/finish.rs` 三個檔案。改成列舉的話，`ops/files.rs` 要認得安裝那一層的型別，而且 `install/tests.rs` 裡用到停靠點名稱的地方都要改，改動很大。列舉也無法表示「第幾個」，`UPGRADE_POINTS` 的 `n` 仍然要手寫。

實際的風險是測試清單 `POINTS`、`UPGRADE_POINTS` 漏掉新增的停靠點，或名稱寫錯，結果那個停靠點沒有被測到，而測試不會發現。本張單不改成列舉，改為讓 `halt_at` 在測試時記下走過的每一個停靠點，再新增兩個測試，比對一次正常的安裝和升級走過的停靠點與測試清單完全相同。之後新增或改名停靠點卻忘了更新清單時，這兩個測試就會失敗。

## 要做什麼

所有改動都在 `crates/stub/src/install.rs` 和 `crates/stub/src/install/tests.rs`。

### 1. `Hooks` 新增欄位

在 `Hooks` 的最後新增：

```rust
/// 走過的停靠點名稱，依走到的順序。測試用它確認停靠點的清單沒有漏。
#[cfg(test)]
seen: std::sync::Mutex<Vec<&'static str>>,
```

`Hooks` 仍然 `#[derive(Default)]`。使用 `Mutex` 是因為 `Hooks` 以 `&Hooks` 傳遞，安裝可能在別的執行緒執行，`RefCell` 不符合 `Sync`。

### 2. 新增 `Halt` 與 `halt_at`

放在 `point` 之前：

```rust
/// 停靠點的判斷結果。
enum Halt {
    /// 繼續做下去。
    Go,
    /// 使用者取消了。
    Cancel,
    /// 測試要在這裡故意失敗。
    #[cfg(test)]
    Fail,
}

/// 停靠點的共同判斷，`Ctx::stop_point`、`gate_point`、`point` 都經過這裡。
///
/// 依序做三件事：
/// 1. 測試時記下這個停靠點的名稱（`Hooks::seen`）。
/// 2. `cancel` 不是 `None` 時：測試指定在這裡取消（`cancel_at` 的名稱相同，或 `n` 不是 `None` 且 `cancel_nth` 相同）就設旗標。旗標設了就回傳 `Halt::Cancel`。
/// 3. 測試指定在這裡失敗（`fail_point` 的名稱相同，或 `n` 不是 `None` 且 `fail_nth` 相同）就回傳 `Halt::Fail`。
///
/// `n` 是同名停靠點的第幾個，只有檔案那一層的停靠點（`gate_point`）有。
fn halt_at(hooks: &Hooks, cancel: Option<&AtomicBool>, name: &'static str, n: Option<usize>) -> Halt
```

非測試的組態只做第 2 步的「旗標設了就回傳 `Halt::Cancel`」。沒有用到的參數用 `let _ = (hooks, name, n);` 處理，照 `point` 現在的寫法。`seen` 的 `lock()` 失敗（被毒化）時用 `unwrap_or_else(|e| e.into_inner())` 取得內容，不可以 panic。

### 3. 三個呼叫的地方

三者的行為都要與現在完全相同，包括錯誤的文字。

- `point(hooks, name)`：改成 `halt_at(hooks, None, name, None)`。`Halt::Fail` 回傳 `Err(step_msg(name, "測試用的故意失敗"))`，其他回傳 `Ok(())`。`point` 不檢查取消，與現在相同。
- `Ctx::stop_point(name)`：改成 `halt_at(self.hooks, Some(self.cancel), name, None)`。`Halt::Cancel` 回傳 `Err(InstallError::Cancelled)`，`Halt::Fail` 回傳 `Err(step_msg(name, "測試用的故意失敗"))`，`Halt::Go` 回傳 `Ok(())`。原本 `stop_point` 最後呼叫 `point`，改完後不再呼叫，否則同一個停靠點會被記兩次。
- `gate_point(hooks, cancel, name, n)`：改成 `halt_at(hooks, Some(cancel), name, Some(n))`。`Halt::Cancel` 回傳 `Err(files::InstallError::Stopped)`，`Halt::Fail` 回傳 `Err(files::InstallError::Interrupted { why: format!("測試在 {name} 第 {n} 個故意失敗") })`，`Halt::Go` 回傳 `Ok(())`。`gate_point` 原本 `#[cfg(test)]` 和 `#[cfg(not(test))]` 兩段整個拿掉。

`Halt::Fail` 只在測試組態存在，所以比對它的 `match` 分支前面要加 `#[cfg(test)]`。

### 4. 不改的地方

- `install/finish.rs` 的 `gate` 不改。它只在模擬當機時才失敗，規則與其他停靠點不同，也不檢查取消。所以收尾的停靠點不會記進 `seen`。
- `ops/files.rs` 不改。
- `FileInstaller` 的 `watch` 閉包不改。
- `InstallError::is_cancelled` 不改。

### 5. 新增兩個測試

放在 `install/tests.rs`，各自放在 `POINTS` 和 `UPGRADE_POINTS` 的相關測試附近。

- `停靠點清單與全新安裝走過的一致`：
  - 用 `Setup::new()` 和 `Hooks::default()` 呼叫 `s.go(&hooks)`，結果必須是 `Ok`。
  - 取出 `hooks.seen` 的內容，必須完全等於 `POINTS` 依序加上 `"after_commit"`，也就是 10 個名稱，順序相同。
- `停靠點清單與升級走過的一致`：
  - 用 `ready_to_upgrade()`，接著 `user_edits(&s)`，再用 `Hooks::default()` 呼叫 `s.go(&hooks)`，結果必須是 `Ok`。這與 `每個停靠點失敗_只還原這一段_日誌留著` 每一輪的準備方式相同。
  - 把 `seen` 轉成 `(名稱, 第幾個)` 的清單。「第幾個」是這個名稱在它之前出現過幾次，從 0 數。
  - 這份清單必須完全等於 `UPGRADE_POINTS` 的前 23 項依序加上 `("after_commit", 0)`。`UPGRADE_POINTS` 的最後三項是「不存在的第幾個」和 `after_commit`，不是依走到的順序排的，所以不放進比對。
  - 寫一個常數或在測試裡註明「前 23 項」的由來。不要改 `UPGRADE_POINTS` 的內容和順序。

如果比對失敗，代表測試清單與實際的停靠點不一致。這時**不要修改** `POINTS` 或 `UPGRADE_POINTS`，停下來回報實際走過的順序，由 Opus 判斷是清單錯還是程式錯。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`
- `crates/stub/src/install/tests.rs`（只新增兩個測試，不改既有測試）
- `docs/tasks/m5/078-cancel-and-stop-points.md`（這張單，做完填「結果」一節）

## 做完長什麼樣子

- `install.rs` 裡檢查取消旗標並回傳錯誤的程式碼只剩 `halt_at` 一處，以及 `install_with` 開頭和動手之前那兩處「還沒動手就取消」的檢查（這兩處不是停靠點，不改）。
- stub 的測試從 341 個變成 343 個，全部通過。
- 四個自動檢查全部通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試約需 3 到 7 分鐘。

## 審查時會特別檢查的地方

- `Ctx::stop_point` 的判斷順序：先看測試要不要在這裡取消，再看旗標，最後看測試要不要在這裡失敗。這與現在相同。
- `fail_nth`、`cancel_nth` 只在 `n` 不是 `None` 時比對，所以仍然只對檔案那一層的停靠點有效。
- `point` 仍然不檢查取消。`after_commit` 在 commit 之後，不能因為取消而失敗。
- 非測試的組態沒有 `seen`、`Halt::Fail`，也沒有多出的警告。

## 不要做的事

- 不要改變停靠點的位置、名稱和順序。
- 不要改 `install/finish.rs`、`ops/` 底下的檔案。
- 不要修改既有測試，也不要修改 `POINTS`、`GATES`、`UPGRADE_POINTS`。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些函式，新增了哪些型別和測試。
- 四個指令的結果，含 stub 通過的測試數量。
- 兩個新測試是否第一次就通過。沒有通過時，寫出實際走過的順序。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

### 改動

- `crates/stub/src/install.rs`：`Hooks` 新增只在測試組態存在的欄位 `seen`。新增列舉 `Halt`（`Go`、`Cancel`，以及只在測試組態存在的 `Fail`）和函式 `halt_at`。`point`、`Ctx::stop_point`、`gate_point` 改為呼叫 `halt_at`，並各自轉成原本的錯誤型別，錯誤文字不變。`gate_point` 原本的兩段 `cfg` 已拿掉。
- `crates/stub/src/install/tests.rs`：新增 `停靠點清單與全新安裝走過的一致` 和 `停靠點清單與升級走過的一致` 兩個測試，放在 `rolls_back` 之後。既有測試、`POINTS`、`GATES`、`UPGRADE_POINTS` 都沒有改。

### 指令結果

- `cargo fmt --check`：通過。
- `cargo clippy --all-targets --locked -- -D warnings`：沒有警告。
- `cargo test --locked --workspace --exclude stub`：227 個通過，1 個忽略。
- `cargo test --locked -p stub -- --test-threads=1`：378 個通過（工具把 stub 的五個測試套件合計），約 174 秒。

### 兩個新測試

兩個測試第一次就通過，沒有需要回報的實際走過順序。

### 自行判斷的地方

- 單子寫 stub 的測試從 341 個變成 343 個，但實際的總數是 378 個（含 stub 的五個測試套件）。新增的數量是 2 個，與單子一致，只是基準數字不同。
- `halt_at` 的非測試組態用 `let _ = (hooks, name, n);` 處理未使用的參數，取消的判斷使用 let chain（edition 2024）。
- 升級測試的「前 23 項」寫成測試裡的區域常數 `WALKED`，並在注釋說明由來。

### 審查

Opus 逐行看過 diff，並在本機重跑四個自動檢查，全部通過，stub 的單元測試有 343 個。審查確認了下列幾點。

- `halt_at` 先記下停靠點名稱，再依測試的指定設定取消旗標，接著檢查取消，最後才檢查故意失敗。這個順序與原本的 `gate_point` 和 `stop_point` 相同。
- `cancel_nth` 與 `fail_nth` 只在 `n` 不是 `None` 時比對，所以只影響檔案那一層的停靠點。
- `point` 傳入的 `cancel` 是 `None`，因此仍然不檢查取消。
- `stop_point` 不再呼叫 `point`，故意失敗的錯誤文字與原本相同。
- 實作回報的 378 個是 stub 五個測試套件的合計，單元測試本身從 341 個變成 343 個，與單子一致。
