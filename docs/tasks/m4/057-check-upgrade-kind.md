# 057：安裝檔開啟時判斷是第一次、升級、重新安裝還是降版

- 狀態：待做
- 危險區：是（判斷錯會裝到錯的地方；不過這一步本身唯讀）
- 建議模型：Opus
- 審查：Opus 自己寫
- 依賴：051、054
- 相關：ADR-0013 第 1 點；ADR-0007；任務單 020（`check`）

## 要做什麼

`crates/stub/src/install.rs` 的 `check` 照 ADR-0013 第 1 點的順序判斷，結果放進 `Check`：

```rust
pub enum Kind {
    Fresh,
    Upgrade { from: String },     // 含「比不出來」，畫面兩個版本號都寫、不說誰新
    Reinstall,
    Downgrade { from: String },
}
```

- `Check` 多 `kind: Kind`、`install_dir` 改成「真的會裝到哪」：升級類 = `last_committed` 的 `install_dir`；第一次 = 預設位置（撞名的處理在 061，這張先不管）。
- 另外帶 `version_order: VersionOrder`（051），讓畫面分得出「比不出來」。
- 版本**以日誌為準**，不看登錄表的 `DisplayVersion`。
- 沒有日誌、但登錄表有解除安裝資訊 → 照舊 `installed: Some(..)` 擋下來。
- 有未完成標記、最後一段沒 commit → 判斷時當它已經被還原，用前面最後一段 committed 的（沒有就是 `Fresh`）。
- 有未完成標記、最後一段已 commit（收尾沒做完，059）→ 照最後一段判斷。
- 依然**不能有任何副作用**，現有的「不寫任何東西」測試要涵蓋新路徑。

這張單**只做判斷**：`install_watched` 遇到升級類照舊回 `AlreadyInstalled`，畫面照舊顯示「已經裝過」。真的升級是 058。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`（`check`、`Check`、`Installed`）、`install/tests.rs`
- `crates/stub/src/main.rs`：`screen_for` 編得過就好，行為不變。

## 做完長什麼樣子

- 測試：沒裝過、裝過同版、新版、舊版、比不出來、日誌兩段（取最後一段）、最後一段 aborted、有標記且沒 commit、有標記且已 commit、只有登錄表沒日誌。每一種都確認沒寫任何檔案、登錄表。
- 三個自動檢查都過。

## 要跑的指令

同 051。

## 不要做的事

- 不要開始寫升級流程。
- 不要改畫面文字。
