# 136：結束程式的核心

- 狀態：完成（和這張單的狀態更新是同一個 commit）
- 危險區：是。寫錯時會結束無關的程式
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：135
- 相關：ADR-0018 第 2、4、5 節、實驗 17

## 要做什麼

新增 `crates/stub/src/end_apps.rs`，提供要求結束和強制結束兩個函式。這張單不接到畫面和安裝流程。

```rust
/// 要求結束或強制結束之後的情況。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// 沒有程式正在使用檔案。無法查詢時也是這個結果，之後由核心自行檢查。
    All,
    /// 清單和畫面不同，或含有 `Explorer`、`System`。沒有結束任何程式。
    Changed(Vec<BusyApp>),
    /// 已經要求或強制結束，仍有程式在執行。
    Left(Vec<BusyApp>),
}

/// 請程式自行結束，最多約 10 秒。`shown` 是畫面上列出的名稱。
pub fn ask(files: &[PathBuf], shown: &[String]) -> Ended;
/// 強制結束，最多約 5 秒。
pub fn force(files: &[PathBuf], shown: &[String]) -> Ended;
```

兩個函式都會等待，所以呼叫端必須在背景執行緒呼叫。

## 共同的步驟

1. 呼叫 `in_use::processes(files)`，移除行程代碼等於自己的項目。
2. 查詢失敗或清單是空的時候，傳回 `All`。
3. 清單含有 `Explorer`、`System`，或含有 `shown` 沒有的名稱時，傳回 `Changed(merge(清單))`。這時不可以對任何程式採取動作。
4. 執行下面各自的步驟。
5. 再次呼叫 `processes` 並移除自己。結果是空的或查詢失敗時傳回 `All`，否則傳回 `Left(merge(清單))`。

## `ask` 的步驟

1. 挑出種類是 `Window` 的行程。一個都沒有時，直接到共同的步驟 5，不等待。
2. 以 `RM_UNIQUE_PROCESS`（行程代碼和啟動時間）登記這些行程，不登記檔案，也不登記 `NoWindow` 的行程。
3. 在新的執行緒呼叫 `RmStartSession`、`RmRegisterResources`、`RmShutdown(session, 0, None)`、`RmEndSession`。不使用 `RmForceShutdown`。返回後以 channel 通知。任何一步失敗也要通知，並結束已經開啟的 session。
4. 執行緒無法建立時，直接到共同的步驟 5。
5. 期限是 10 秒。收到通知後，期限改成「現在加 1 秒」和原本期限中較早的一個。
6. 每 100 毫秒檢查一次。清單裡的所有行程都結束，或到了期限，就停止等待。不等待執行緒返回。

檢查行程是否結束時，在步驟 2 之前以 `PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION` 開啟每個行程，並以 `GetProcessTimes` 核對啟動時間。開啟失敗且錯誤是 87，或啟動時間不同，代表原本的行程已經結束。其他錯誤時視為仍在執行。之後以 `WaitForSingleObject(handle, 0)` 檢查。

## `force` 的步驟

對清單裡的每個行程依序執行。任何一個失敗時，繼續處理下一個。

1. 以 `PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION` 開啟行程。失敗就略過。
2. 以同一個 handle 呼叫 `GetProcessTimes`，啟動時間必須等於 `started`。不同或查詢失敗就略過。
3. 以同一個 handle 呼叫 `IsProcessCritical`。結果是真或查詢失敗就略過。
4. 以同一個 handle 呼叫 `TerminateProcess(handle, 1)`。
5. 全部處理完後，等待成功結束的行程，總時間最多 5 秒。

不可以在核對之後重新開啟 handle。不啟用 `SeDebugPrivilege`。所有 handle 都要在離開時關閉，使用具有 `Drop` 的型別。

## 要改的檔案

`crates/stub/src/end_apps.rs`、宣告模組的檔案、`crates/stub/Cargo.toml`（只加必要的 `windows` 功能）、`crates/stub/tests/imports.rs`（只有新增的 DLL 需要時才改）。

這張單完成時還沒有正式程式呼叫它。若出現未使用的警告，不要加 `#[allow]`，停下來回報。

## 測試

測試 App 由測試程式自己的複本擔任，放在測試的暫存資料夾。複本以環境變數選擇行為，並在 60 秒後自行結束。測試只能結束自己開啟的行程，並在每個測試結束時以 `Child` 結束和等待它們。

測試程式是主控台程式。需要 `Window` 種類時，比照實驗 17 的 `copy_app` 把複本改成視窗子系統，並以 `DETACHED_PROCESS` 開啟，視窗不取得焦點。

| 名稱 | 內容 |
|---|---|
| `沒有程式使用檔案` | 兩個函式都傳回 `All` |
| `畫面沒有列出的程式不結束` | `shown` 是空的，兩個函式都傳回 `Changed`，測試 App 仍在執行 |
| `要求一般視窗結束` | 傳回 `All`，測試 App 已經結束，時間少於 5 秒 |
| `詢問是否儲存的程式不會被關閉` | 測試 App 收到關閉和結束工作階段的訊息都拒絕。`ask` 傳回 `Left`，時間少於 5 秒，測試 App 仍在執行 |
| `一直不回應時最多等待十秒` | 測試 App 收到關閉的訊息後只隱藏視窗。`ask` 傳回 `Left`，時間在 9 到 13 秒之間 |
| `沒有視窗的程式不要求結束` | 主控台測試 App。`ask` 在 2 秒內傳回 `Left`，測試 App 仍在執行 |
| `強制結束沒有視窗的程式` | `force` 傳回 `All`，時間少於 5 秒 |
| `一次強制結束多個程式` | 兩個測試 App 使用同一批檔案，`force` 傳回 `All`，兩個都已經結束 |
| `不結束自己` | 測試行程自己開啟檔案，兩個函式都傳回 `All`，測試行程仍在執行 |
| `啟動時間不同時不結束` | 以錯誤的 `started` 呼叫內部結束單一行程的函式，測試 App 仍在執行 |

## 要跑的指令

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、CLAUDE.md 規定的兩個測試指令。

## 審查重點

- 每一條通往 `TerminateProcess` 和 `RmShutdown` 的路徑，都先通過共同的步驟 3。
- 行程代碼一定和啟動時間一起核對。
- `NoWindow`、`Explorer` 和 `System` 不會登記到 Restart Manager 的關閉要求。

## 不要做的事

- 不要以名稱尋找或結束程式，不要呼叫 `taskkill`。
- 不要結束不是由測試開啟的行程。使用者可能正在使用真正的 App。
- 不要執行安裝檔，不要使用 `runas`，不要寫入 HKLM 和 Program Files，不要 commit。
- 單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
