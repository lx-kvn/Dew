# 063：M4 驗收

- 狀態：完成（commit 見 `docs/tasks/README.md`）
- 危險區：否（只是照做、量、檢查）
- 建議模型：Opus
- 審查：使用者手動裝拆
- 依賴：051～062、064～066 全部
- 相關：路線圖 M4「驗收一句話」；任務單 022、044

## 要做什麼

照驗收那句話，用測試名稱（`DewTest …`）的程式、正式的 `%LOCALAPPDATA%\Programs` 位置，做 1.0、1.1、1.0 三支安裝檔（同一個 App ID）：

1. 裝 1.0 → 使用者改一個設定檔、自己放一個檔案。
2. 裝 1.1（升級）：畫面寫「更新」、改過的留在旁邊、使用者放的還在、升級時間量一下（跟實驗 12 的估計 1.4 + 0.4 秒比）。
3. 1.1 再裝一次（重新安裝）：先刪掉一個檔案，裝完補回來。
4. 裝 1.0（降版）：先看到警告。
5. 升級到一半按關閉（取消）：1.0 完整回來；開著程式時升級：說正在執行、什麼都不動。
6. 預設位置先放一個別人的同名資料夾，裝一支沒裝過的：問要不要裝成撞名時的名稱，原本的資料夾不碰。
7. 解除安裝：Dew 裝的拆乾淨，使用者放的、改過的都還在；登錄表、捷徑、開始功能表、`Dew\Uninstall` 都清乾淨。

結果寫在這張單的「結果」，路線圖 M4 標成完成。

## 安裝檔

安裝檔放在 `../實驗/063-輸出/`（相對 repo 根目錄），不進 Git。三支安裝檔都以 `crates/builder` 的 `dew-builder build` 打包，負載是 `../實驗/測試資料/haze-0.2.0` 的 `Haze.exe` 和 `LICENSE.txt`，再加上幾個測試用的文字檔。

| 檔名 | 程式名稱 | 版本 | 安裝資料夾 | 負載 |
|---|---|---|---|---|
| `DewTest Upgrade 1.0-setup.exe` | DewTest Upgrade | 1.0 | `DewTest Upgrade` | `Haze.exe`、`LICENSE.txt`、`settings.ini`（一行 `theme=light`）、`version.txt`（`1.0`）、`only-1.0.txt` |
| `DewTest Upgrade 1.1-setup.exe` | DewTest Upgrade | 1.1 | `DewTest Upgrade` | `Haze.exe`（檔尾多了幾個位元組，內容與 1.0 不同）、`LICENSE.txt`、`settings.ini`（多一行 `font=12`）、`version.txt`（`1.1`）、`new-1.1.txt` |
| `DewTest Conflict 1.0-setup.exe` | DewTest Conflict | 1.0 | `DewTest Conflict` | `Haze.exe`、`LICENSE.txt` |

第 6 項需要一支從來沒有安裝過的程式，所以另外打包了 `DewTest Conflict`。1.1 的 `Haze.exe` 與 1.0 不同，升級時才會被取代，第 5 項「開著程式時升級」才測得到。

## 步驟清單

下文的「安裝資料夾」是 `%LOCALAPPDATA%\Programs\DewTest Upgrade`。每一步都記下畫面上的實際文字，與預期不同時寫進「結果」。

### 準備

1. 確認 `%LOCALAPPDATA%\Programs` 底下沒有名稱以 `DewTest` 開頭的資料夾，「設定 → 應用程式 → 已安裝的應用程式」也沒有 `DewTest` 開頭的項目。

### 第一次安裝 1.0

2. 執行 `DewTest Upgrade 1.0-setup.exe`，把圖示拖進資料夾。
   - 拖曳頁的名稱下方沒有版本號。
   - 完成頁的標題是「已安裝「DewTest Upgrade」」。
3. 打開安裝資料夾，確認裡面有 `Haze.exe`、`LICENSE.txt`、`settings.ini`、`version.txt`、`only-1.0.txt` 五個檔案。開始功能表有「DewTest Upgrade」的捷徑。
4. 用記事本打開 `settings.ini`，加一行 `mine=1` 並存檔。在安裝資料夾裡新增一個 `my-notes.txt`。

### 程式開著時升級（第 5 項的後半）

5. 從安裝資料夾執行 `Haze.exe`，讓它保持開著。
6. 執行 `DewTest Upgrade 1.1-setup.exe`，把圖示拖進資料夾。
   - 預期顯示「「…」正在執行」，說明是「沒有變更任何檔案。結束「…」後，再安裝一次。」。引號裡是程式的名稱，可能是「Haze」。
   - 確認 `version.txt` 仍然是 `1.0`。
7. 關閉 `Haze.exe`。

### 升級途中取消（第 5 項的前半）

8. 執行 `DewTest Upgrade 1.1-setup.exe`，把圖示拖進資料夾後立刻按右上角的關閉鈕。
   - 來得及取消時，預期標題是「已取消更新「DewTest Upgrade」」，說明是「沒有變更任何東西。」。確認 `version.txt` 仍然是 `1.0`，`settings.ini` 仍有 `mine=1`，`my-notes.txt` 還在，安裝資料夾裡沒有 `.dew-` 開頭的資料夾。
   - 負載只有 5.9 MB，升級可能在按下關閉前就完成。這時記下「來不及取消」，直接做第 10 步的檢查，跳過第 9 步。

### 升級到 1.1（第 2 項）

9. 執行 `DewTest Upgrade 1.1-setup.exe`。
   - 拖曳頁的左欄名稱下方是 `1.1`，右欄是 `已安裝 1.0`。
   - 拖進資料夾後，進度文字是「正在更新「DewTest Upgrade」…」。
   - 用碼表量從放開圖示到出現完成頁的時間。
10. 檢查完成頁和安裝資料夾。
    - 標題是「已更新「DewTest Upgrade」」，說明是「下列檔案在安裝後有變更，已改名保留：」，清單有 `settings (1.0).ini`，按鈕是「在檔案總管中顯示」「關閉」「開啟」。
    - 按「在檔案總管中顯示」會開啟安裝資料夾。
    - `version.txt` 是 `1.1`。`settings.ini` 是 1.1 的內容（兩行，沒有 `mine=1`）。`settings (1.0).ini` 有 `mine=1`。
    - `my-notes.txt` 還在。`only-1.0.txt` 不見了，`new-1.1.txt` 出現了。
    - 沒有 `.dew-` 開頭的資料夾。開始功能表的捷徑還在，而且打得開。

### 重新安裝 1.1（第 3 項）

11. 刪除安裝資料夾裡的 `LICENSE.txt`。
12. 執行 `DewTest Upgrade 1.1-setup.exe`。
    - 拖曳頁兩欄是 `1.1` 和 `已安裝 1.1`，進度文字是「正在重新安裝「DewTest Upgrade」…」，完成頁標題是「已重新安裝「DewTest Upgrade」」。
    - `LICENSE.txt` 回來了。`my-notes.txt`、`settings (1.0).ini` 都還在。

### 降版到 1.0（第 4 項）

13. 執行 `DewTest Upgrade 1.0-setup.exe`。
    - 拖曳頁兩欄是 `1.0` 和 `已安裝 1.1`，下方有橘色的警告「安裝後會以 1.0 取代較新的 1.1。」。不拖的話不會開始。
    - 拖進資料夾後，警告淡出，進度文字是「正在安裝「DewTest Upgrade」…」，完成頁標題是「已安裝「DewTest Upgrade」1.0」。
    - `version.txt` 是 `1.0`，`only-1.0.txt` 回來了，`new-1.1.txt` 不見了。`my-notes.txt`、`settings (1.0).ini` 都還在。

### 撞名（第 6 項）

14. 在 `%LOCALAPPDATA%\Programs` 底下新增資料夾 `DewTest Conflict`，在裡面放一個 `other.txt`。
15. 執行 `DewTest Conflict 1.0-setup.exe`，把圖示拖進資料夾。
    - 放開之後才出現詢問頁。標題是「已有名為「DewTest Conflict」的資料夾」，說明是「此資料夾不是由「DewTest Conflict」安裝的，其中的檔案不會變更。」，按鈕是「取消」和「安裝到「DewTest Conflict 2」」。
16. 按「取消」，確認回到拖曳頁，圖示在左邊。再拖一次，確認又出現詢問頁。
17. 按「安裝到「DewTest Conflict 2」」。
    - 完成頁標題是「已安裝「DewTest Conflict」」。
    - `DewTest Conflict 2` 資料夾裡有 `Haze.exe` 和 `LICENSE.txt`。
    - `DewTest Conflict` 資料夾裡仍然只有 `other.txt`。

### 解除安裝（第 7 項）

18. 從「設定 → 應用程式 → 已安裝的應用程式」解除安裝「DewTest Upgrade」。
    - 安裝資料夾只剩 `my-notes.txt` 和 `settings (1.0).ini`。
    - 開始功能表的「DewTest Upgrade」捷徑不見了，「設定」的清單裡也沒有它。
19. 用同樣的方式解除安裝「DewTest Conflict」。
    - `DewTest Conflict 2` 資料夾整個不見了。`DewTest Conflict` 資料夾和 `other.txt` 還在。
20. 確認 `%LOCALAPPDATA%\Dew\Uninstall` 底下沒有這兩個程式的資料夾，登錄表 `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall` 底下沒有 `DewTest` 的項目。

### 收拾

21. 手動刪除 `%LOCALAPPDATA%\Programs\DewTest Upgrade`（只剩自己放的檔案）和 `%LOCALAPPDATA%\Programs\DewTest Conflict`。

## 要改的檔案（不在這裡的不要碰）

- 這張單、`docs/roadmap.md`、`docs/tasks/README.md`。發現 bug 開新單，不在這張修。

## 做完長什麼樣子

- 上面 7 項都對，使用者手測確認過。
- 測完使用者電腦上沒有 DewTest 的東西。

## 要跑的指令

同 051（驗收前先確認三個檢查都過）。

## 不要做的事

- 不要用真的程式名稱、不要裝到使用者真的程式上。

## 結果

2026-12-18 使用者依步驟清單完成全部 21 步，結果都符合預期。

- 第 10 步的保留清單出現的是 `LICENSE (1.0).txt`。使用者確認這是因為自己在升級前修改了 `LICENSE.txt`，保留機制的行為正確。
- 使用者指出完成頁有保留檔案的清單時，「開啟」看起來像是要開啟清單裡的檔案。任務單 066 已把按鈕改為「開啟「名稱」」，安裝檔已用修改後的版本重新打包。
- 驗收前，使用者認為降版警告的橘色太淺，所以先完成了 ADR-0014 與任務單 065 的顏色修改。
