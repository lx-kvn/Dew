# 028：Restart Manager 改成用到時才載，補 DLL 劫持的洞

- 狀態：完成（commit 見 README 總表）
- 危險區：否（不刪東西）；但這是防 DLL 劫持的安全設定，由 Opus 寫
- 建議模型：Opus
- 審查：Opus 自己，用實驗 03 的假 DLL 實測
- 依賴：024、022 的發現
- 相關：任務單 011（`/DEPENDENTLOADFLAG`）、024、022

## 為什麼

022 驗收時發現：024 讓空殼直接匯入 `rstrtmgr.dll`。`rstrtmgr.dll` 依賴 `ncrypt.dll`，`ncrypt.dll` 又會去載 `ntasn1.dll`。這兩個都不在 Windows 的受保護清單（KnownDLLs）裡。

011 加的 `/DEPENDENTLOADFLAG` 只管空殼自己的匯入表，系統 DLL 再往下載的東西還是照預設順序找，第一個就找 exe 旁邊。所以安裝檔旁邊放一個假 `ntasn1.dll`，雙擊就會被執行。

## 要做什麼

1. 連結時把 `rstrtmgr.dll` 設成延遲載入（`/DELAYLOAD:rstrtmgr.dll` 加 `delayimp.lib`）。第一次呼叫 Restart Manager 時才載入，那時 `main` 已經跑過 `SetDefaultDllDirectories`，它和它的依賴都只會從 System32 找。
2. 加一個測試讀空殼執行檔的匯入表：直接匯入的 DLL 只能是已經用假 DLL 測過沒問題的那些，`rstrtmgr.dll` 一定要在延遲載入那欄。以後誰又加了新的直接匯入，這個測試會擋下來，提醒要再跑一次假 DLL。

## 要改的檔案

- `crates/stub/build.rs`
- 新測試 `crates/stub/tests/imports.rs`
- 紀錄：本單、`docs/tasks/README.md`、`docs/tasks/m1/022-m1-acceptance.md`、`docs/tasks/m1/024-uninstall-in-use.md`、`docs/roadmap.md`

## 做完長什麼樣子

- 匯入表：`rstrtmgr.dll` 只出現在延遲載入。
- 實驗 03 的 62 個假 DLL 放在新的空殼旁邊直接執行，沒有任何一個被載入。
- 假 DLL 放在 uninstall.exe 旁邊、Haze 開著解除安裝（會真的叫 Restart Manager）：沒有被載入，而且照樣偵測到 Haze。
- 三個自動檢查都過。

## 不要做的事

- 不改 Restart Manager 的用法（`in_use.rs` 的邏輯不動）。
- 不改其他匯入。

## 結果

2026-12-13。

- 匯入表：`rstrtmgr.dll` 只在延遲載入那欄，其他直接匯入沒變。`min` 版從 716288 變 719872 bytes（多 3.5 KB，是延遲載入的小程式）。
- 新測試 `tests/imports.rs`：把 `build.rs` 的延遲載入拿掉再跑，測試會失敗；放回去就過。

用實驗 03 的假 DLL 重測（同 022 的 62 個檔名）：

| 情況 | 022（修之前） | 028（修之後） |
|---|---|---|
| 空殼旁邊放全部 62 個，直接執行 | `NTASN1.dll` 被載入 | 沒被載入，照常跑 |
| 空殼旁邊只放 `ntasn1.dll` | 被載入 | 沒被載入 |
| 安裝檔旁邊放 62 個，開安裝畫面 | —— | 沒被載入 |
| Haze 開著，解除安裝畫面出來後把 62 個放進暫存那份旁邊，送 Enter 按解除安裝 | —— | 沒被載入。`rstrtmgr.dll`、`ncrypt.dll`、`NTASN1.dll` 都從 System32 載入，Haze 的檔案一個都沒動（偵測到正在使用） |

最後一種要在暫存那份的畫面上按下去才會叫 Restart Manager，所以等畫面出來才放假 DLL、用視窗訊息送 Enter。測完把我開的 Haze 和暫存那份關掉，不開畫面再拆一次（16 項），測試資料夾和 `DewTest\m028` 機碼都刪了。

### 沒驗證到

- 延遲載入萬一載不到 `rstrtmgr.dll`（Vista 以後都有，理論上不會）會直接讓程式出例外結束，不是走 `who_uses` 的錯誤回報。沒測。
