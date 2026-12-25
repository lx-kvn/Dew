# 141：等待短暫使用檔案的系統服務

- 狀態：完成（和這張單的狀態更新是同一個 commit）
- 危險區：是（`uninstall/in_use.rs`）
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：140
- 相關：ADR-0018 第 2 節、任務單 139 的測量結果

## 背景

App 結束後約 1 到 2 秒，Windows 的服務會使用主程式約 0.3 到 0.5 秒。Dew 只查詢一次，所以會停止更新，並請使用者停止系統服務。使用者在 2026-12-25 決定讓 Dew 先等待最多 5 秒。

## 要做什麼

只改 `crates/stub/src/uninstall/in_use.rs`。

- 把目前 `processes` 的內容改名為 `fn query(files: &[PathBuf]) -> io::Result<Vec<Using>>`，內容不變。
- 新增兩個常數。`SERVICE_LIMIT` 是 5 秒，`SERVICE_INTERVAL` 是 200 毫秒。
- 新增 `fn settle(mut query: impl FnMut() -> io::Result<Vec<Using>>, limit: Duration, interval: Duration) -> io::Result<Vec<Using>>`。
  1. 呼叫 `query`。失敗時立刻傳回錯誤。
  2. 結果沒有任何 `BusyKind::System` 時，立刻傳回結果。結果是空的時候也一樣。
  3. 從第一次查詢完成開始計時。經過的時間達到 `limit` 時，傳回最後一次的結果。
  4. 等待 `interval`，再回到第一步。
- `processes` 的簽章和可見範圍不變，內容改成 `settle(|| query(files), SERVICE_LIMIT, SERVICE_INTERVAL)`。注釋要說明最多等待約 5 秒，以及呼叫端必須在背景執行緒呼叫。`who_uses` 的注釋也要說明會等待。

清單同時有使用者的 App 和系統服務時也要等待，否則畫面會依照 ADR-0018 第 2 節顯示系統服務，而不顯示使用者的 App。清單只有使用者的 App、檔案總管或 `Protected` 時不等待。

所有查詢都經過 `processes`，所以要求權限之前的查詢、結束程式前後的查詢、安裝與解除安裝核心的檢查都會等待。請逐一確認正式程式的呼叫端都在背景執行緒，並在回報中列出每一處。發現有呼叫端在畫面的執行緒時，停下來回報。

## 測試

測試使用假的查詢函式，`interval` 使用 `Duration::ZERO`，並計算查詢的次數。

| 名稱 | 內容 |
|---|---|
| `系統服務放開檔案後傳回空的清單` | 依序傳回 `System`、`System`、空的清單，`limit` 是 1 分鐘。結果是空的，查詢 3 次 |
| `系統服務一直使用時傳回最後的清單` | 每次傳回名稱不同的 `System`，`limit` 是 `Duration::ZERO`。結果是第一次的清單，查詢 1 次。再以 `limit` 20 毫秒、`interval` 1 毫秒執行，結果是最後一次查詢的清單，查詢次數大於 1 |
| `沒有系統服務時不等待` | 空的清單、`Window`、`NoWindow`、`Explorer`、`Protected` 各執行一次，`limit` 是 1 分鐘。結果不變，每種都只查詢 1 次 |
| `使用者的程式和系統服務同時使用時等待` | 依序傳回 `Window` 加 `System`、只有 `Window`。結果只有 `Window`，查詢 2 次 |
| `查詢失敗時傳回錯誤` | 第一次就失敗，以及第一次是 `System`、第二次失敗。兩種情況都傳回錯誤 |

## 要跑的指令

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、CLAUDE.md 規定的兩個測試指令。

## 審查重點

- 這張單不改變哪些程式可以結束。`settle` 只查詢，不要求任何程式結束，也不停止任何服務。

## 不要做的事

- 不要改 `end_apps.rs`、`install.rs`、`uninstall.rs`、`main.rs` 和畫面。
- 不要執行安裝檔，不要使用 `runas`，不要寫入 HKLM 和 Program Files，不要 commit。
- 單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
