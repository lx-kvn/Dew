# 057：安裝檔開啟時判斷是第一次、升級、重新安裝還是降版

- 狀態：完成（commit 見 README 總表；2026-12-15）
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

## 結果

- `Check` 多了 `kind: Kind`、`version_order: Option<VersionOrder>`；`install_dir` 改成真的會裝到哪。
- **跟單子不一樣的地方**（都是為了不猜、不新增畫面文字）：
  - `Kind` 多一個 `Unrecognized`：裝過，但沒有日誌只有登錄表、日誌讀不懂、或日誌對不起來（各段 App ID／安裝目錄不一樣、最後一段沒 commit 又沒有標記、App ID 跟安裝檔不一樣）。照舊 `installed: Some(..)` 擋下來，`install_dir` 用預設位置。沒有新增錯誤種類，畫面不用多一種錯誤文字。
  - `version_order` 是 `Option`：只有升級、重新安裝、降版才有，第一次和認不得是 `None`。
- 認不認得日誌用 054 的 `uninstall::installed`（每一段都 commit、同一個程式裝在同一個地方，允許的根也檢查過），所以 `install_dir` 不會是被改成 `C:\Windows` 之類的地方。只讀檔案屬性，沒有副作用。
- `Installed.version` 認得日誌時取日誌最後一段的版本，認不得才退回登錄表的 `DisplayVersion`。所以「已經裝過」那頁顯示的版本、安裝位置，現在跟日誌一致（平常兩邊一樣，只有登錄表被改過或裝在非預設位置時看得出差別）。`screen_for` 沒改。
- 有標記、最後一段沒 commit：判斷時去掉最後面沒 commit 的段，前面還有裝好的就照它判斷（`previous_unfinished` 和 `installed` 都是有的）；沒有就是 `Fresh`，跟以前一樣。注意：真的安裝時 `cleanup_previous` 還不認得多段日誌（059 改），所以現在這種情況真的按下去會被 `PendingMismatch` 擋下來，不會弄壞東西。
- 測試的「不寫任何東西」檢查（`check_untouched`）加強：原本只比日誌在不在，現在日誌和未完成標記的內容也要一個 byte 都沒變。
- 新測試：新版、舊版、比不出來、兩段取最後一段、最後一段回滾完、有標記且沒 commit、有標記且已 commit、只有登錄表、日誌對不起來（三種）。舊的「沒裝過」「裝過同版」「有標記」「裝完但標記沒刪」也補上 `kind`、`install_dir` 的檢查。
- 故意弄壞七處（取第一段、有標記不去掉沒 commit 的段、新舊對調、比不出來當重裝、一律預設位置、版本看登錄表、偷偷寫日誌），每一處都有測試失敗。
