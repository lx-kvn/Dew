# 179：檢查成品中的更新公鑰

- 狀態：完成（commit `build: 檢查成品中的更新公鑰`）
- 危險區：否
- 建議模型：DeepSeek，沒有回應時改用 Sonnet
- 審查：Opus。特別確認測試公鑰不可能出現在正式的成品
- 依賴：172、173
- 相關：ADR-0021 第 4、8 節、[Issue 6](https://github.com/lx-kvn/Dew/issues/6)

## 要做什麼

`scripts/dist.ps1` 產生成品時，確認 `Dew.exe` 內嵌的公鑰是正式的公鑰，而且不含測試公鑰。另外提供明確的開關，用來產生虛擬機測試的版本。

## 要改的檔案

- `scripts/dist.ps1`
- `.github/workflows/release.yml`

`scripts/update-key.psm1` 只能匯入使用，不可以修改。

## 1. 參數

- `-UpdateTest`（switch）：產生更新的測試版本。
- `-RequireUpdateKeys`（switch）：要求已經有兩把正式的公鑰。
- 兩個參數同時使用時失敗，訊息是「-UpdateTest 和 -RequireUpdateKeys 不能同時使用。」。

## 2. 編譯之前的檢查

全部檢查都在執行 `cargo build` 之前完成。

- 沒有 `-UpdateTest`，而且環境變數 `DEW_UPDATE_TEST_KEYS` 或 `DEW_UPDATE_TEST_PORT` 任何一個有內容時失敗。訊息是「已設定更新測試的環境變數。產生測試版本時使用 -UpdateTest。」。
- 使用 `-UpdateTest`，而且任何一個環境變數沒有內容時失敗，訊息要寫出缺少的名稱。`DEW_UPDATE_TEST_KEYS` 必須是存在的檔案，並且是完整路徑。
- 以 `update-key.psm1` 的 `Read-UpdateKeys` 讀取 `crates/packager/update-keys.txt`。先閱讀這個函式，確認它傳回的內容和清單是空的情況。格式不正確時失敗。
- 使用 `-RequireUpdateKeys` 時，清單必須剛好有 `main` 和 `backup` 各一把，否則失敗。
- 沒有任何開關而且清單少於兩把時，以 `Write-Warning` 顯示「正式的更新公鑰尚未齊全，這個成品不能安裝更新。」，然後繼續。

## 3. 編譯之後的檢查

在現有的本機路徑檢查旁邊，也就是複製檔案之前執行。失敗時不複製任何檔案。比對的對象是公鑰的 Base64，因為 `build.rs` 會把清單的原文放進 `Dew.exe`。編號也要一起比對。

- 沒有 `-UpdateTest`：
  - `Dew.exe` 必須含有 `update-keys.txt` 的每一把公鑰。
  - `Dew.exe` 不可以含有 `crates/packager/testdata/update/keys.txt` 的任何公鑰和編號。這個檔案讀不到公鑰時也要失敗，避免檢查沒有作用。
- 使用 `-UpdateTest`：
  - `Dew.exe` 必須含有 `DEW_UPDATE_TEST_KEYS` 檔案中的每一把公鑰。
  - 完成時以 `Write-Warning` 顯示「這是更新的測試版本，不可以發布。」。

## 4. 發布流程

- `release.yml` 的「編譯成品」步驟：由推送標籤觸發時加上 `-RequireUpdateKeys`，手動啟動時不加。條件使用步驟的 `env`，不要把 `${{ }}` 直接寫進 `run`。
- 不要改變權限、動作的 SHA 和其他步驟。

## 5. 驗證

用下列情況實際執行 `scripts/dist.ps1`，並在回報中附上結果。輸出資料夾放在系統的暫存資料夾，完成後刪除自己建立的資料夾。

1. 沒有開關：成功並顯示警告。
2. `-RequireUpdateKeys`：目前沒有正式的公鑰，所以在編譯之前失敗。
3. 沒有開關，但是設定了兩個測試的環境變數：在編譯之前失敗。
4. `-UpdateTest`，但是沒有設定環境變數：在編譯之前失敗。
5. `-UpdateTest` 並設定兩個環境變數，公鑰使用 `testdata/update/keys.txt`：成功並顯示警告。
6. 最後再執行一次情況 1，確認切換回來之後的成品不含測試公鑰。
7. 兩個開關同時使用：失敗。

每一次失敗都要確認輸出資料夾沒有建立檔案。環境變數只在自己啟動的行程中設定。

另外執行 `pwsh -NoProfile -File scripts/update-key-tests.ps1`。

## 不要做的事

- 不要 commit，不要修改 `docs/` 和 `crates/`。
- 不要尋找或讀取 `.pem` 和 `.key` 檔案。
- 不要產生金鑰，也不要把測試公鑰放進 `update-keys.txt`。
- 不要刪除不是自己建立的檔案。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。

## 審查結果

由 DeepSeek 實作，Opus 逐行審查，沒有要求修改。第 5 節的七種情況都符合預期。切換成測試版本再切換回來之後，成品不含測試公鑰和編號。
