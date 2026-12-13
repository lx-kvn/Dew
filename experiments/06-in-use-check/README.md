# 實驗 06：解除安裝前怎麼知道有檔案正在使用

- 日期：2026-12-13
- 環境：Windows 11 Pro（26300），Rust 1.93，release 版
- 為了：任務單 024。拆之前先檢查，有檔案正在使用就什麼都不動。

## 怎麼跑

```
cargo build --release
inuse06 <檔案>...           # 每個檔案用四種方法查，最後真的刪一次（只能拿測試副本跑）
inuse06 --many <資料夾>      # 資料夾裡所有檔案放進同一個 Restart Manager session，量時間
```

測試檔放在 `../實驗/06-輸出/case/`（相對 repo 根目錄），由 PowerShell 用不同方式開著：

| 檔案 | 怎麼被用 |
|---|---|
| `running.exe` | Haze.exe 的副本，直接執行 |
| `loaded.dll` | 系統 `version.dll` 的副本，另一個 PowerShell 用 `LoadLibraryW` 載入 |
| `locked.dat` | 另一個 PowerShell 開著，只分享讀（`FileShare.Read`） |
| `sharedel.dat` | 另一個 PowerShell 開著，分享讀寫刪（`ReadWrite, Delete`） |
| `free.dat` | 沒人開 |

## 結果

「真的刪」是標準答案。

| 檔案 | Restart Manager（`RmGetList`） | 不分享開啟 | 改名再改回來 | 真的刪 |
|---|---|---|---|---|
| running.exe | 抓到：Haze | 開得了 ✗ | 改得動 ✗ | 失敗（存取被拒） |
| loaded.dll | 抓到：PowerShell 7 | 開得了 ✗ | 改得動 ✗ | 失敗（存取被拒） |
| locked.dat | 抓到：PowerShell 7 | 失敗 ✓ | 失敗 ✓ | 失敗（共用違規） |
| sharedel.dat | 抓到：PowerShell 7（多報） | 失敗（多報） | 改得動 ✓ | 刪掉了 |
| free.dat | 沒有 ✓ | 開得了 ✓ | 改得動 ✓ | 刪掉了 |

量時間（`--many`，三次）：

| 資料夾 | 檔案數 | 時間 |
|---|---|---|
| `haze-0.2.0` | 2 | 17 ms |
| `haze-big` | 3 | 17～35 ms |
| `old-src` | 254 | 44～53 ms |

## 發現

- **執行中的 exe 和載入中的 dll，兩種土法都抓不到**：沒有人用檔案 handle 開著它（系統是用映像對應），所以不分享開啟和改名都成功，但真的刪會被拒。021 手測 m9（開著 Haze 拆）失敗的正是這種。只有 Restart Manager 抓得到。
- Restart Manager 會多報「開著但允許刪除」的檔案（sharedel.dat）。多報的方向是安全的：最多叫使用者先關掉程式，不會誤刪。開著程式自己檔案的通常就是那個程式本身，請使用者關掉也合理。
- Restart Manager 還順便給**程式名稱**（`strAppName`），畫面可以直接說「「Haze」正在執行」。
- 夠快：254 個檔案約 50 ms，放在拖進回收筒、倒數完之後再查，使用者感覺不到。
- 考慮過「先標記刪除再取消標記」來精準判斷，不採用：標記和取消之間當掉的話，使用者的檔案就真的被刪了，違反「檢查不能動到任何東西」。

**結論：用 Restart Manager。** 只問日誌裡、會被刪的檔案。

## 沒驗證到的

- 別的使用者（或系統服務）開著的檔案：Restart Manager 文件說查得到，但這次沒有測。
- 網路磁碟上的檔案。
- Restart Manager 本身失敗時（例如系統的 session 數用完）：實作時當成「沒查到」，照舊去拆。拆的順序改了之後，拆不掉也還留得下再拆一次的入口（任務單 024 的第二部分）。
