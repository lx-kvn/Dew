# 更新的金鑰

這份文件說明如何產生、備份和使用簽署更新的金鑰。決定和原因在 ADR-0021 第 3 節。

指令都在 PowerShell 7 執行，位置是 repo 根目錄。除了「簽署更新」一節的 `sign-release.ps1`，其他指令都由使用者在自己的終端機執行。密碼只能輸入到指令碼的提示中。Claude Code 和 OpenCode 不讀取私鑰檔案。

下列指令中的檔案位置是範例，要換成實際的位置。

## 第一次產生金鑰

### 1. 準備密碼

在密碼管理器建立兩組不同的密碼，每一組至少 12 個字元。建議由密碼管理器隨機產生。備用金鑰的密碼另外抄寫一份，並和隨身碟分開保存。

### 2. 產生主要金鑰

```powershell
pwsh -File scripts/update-key.ps1 new -Path C:\範例\dew-main.pem
```

記下畫面顯示的公鑰，之後確認備份時要使用。公鑰可以公開。

### 3. 產生備用金鑰

先接上隨身碟，再把金鑰直接產生到隨身碟，不要先放在電腦上。

```powershell
pwsh -File scripts/update-key.ps1 new -Path E:\dew-backup.pem
```

### 4. 建立其他備份

- 把主要金鑰的檔案複製到雲端硬碟。
- 把備用金鑰的內容存進密碼管理器的安全筆記。用記事本開啟隨身碟中的檔案，複製全部的文字再貼上，包含開頭和結尾的兩行。

「剪貼簿歷程記錄」開啟時，複製的內容會留在清單中。完成之後按 Windows 鍵加 V，選擇「全部清除」。內容已經由密碼加密，所以這是額外的預防措施。

### 5. 確認每一份備份

總共有四份，每一份都要確認。畫面顯示「這份備份可以使用。」才算通過。

電腦上的主要金鑰：

```powershell
pwsh -File scripts/update-key.ps1 check -Public 主要金鑰的公鑰 -Path C:\範例\dew-main.pem
```

雲端硬碟中的主要金鑰。先從雲端硬碟的網頁重新下載，再確認下載的檔案，這樣才能確認檔案確實已經上傳：

```powershell
pwsh -File scripts/update-key.ps1 check -Public 主要金鑰的公鑰 -Path C:\範例\下載的檔案.pem
```

隨身碟中的備用金鑰。先退出隨身碟再重新接上：

```powershell
pwsh -File scripts/update-key.ps1 check -Public 備用金鑰的公鑰 -Path E:\dew-backup.pem
```

密碼管理器中的備用金鑰。先從安全筆記複製全部的文字，指令碼會讀取剪貼簿，然後清除它：

```powershell
pwsh -File scripts/update-key.ps1 check -Public 備用金鑰的公鑰 -Clipboard
```

確認雲端硬碟之後，刪除重新下載的那一份。

### 6. 提供公鑰

四份都通過之後，把兩把金鑰的編號和公鑰貼到對話中，並說明已經全部確認。編號和公鑰都可以公開。不要提供密碼、`.pem` 檔案的內容和保存的位置。

公鑰會寫進 `crates/packager/update-keys.txt`。

## 設定簽署工具

簽署工具以 Windows Hello 確認之後，使用加密保存的密碼簽署更新。決定和限制在 ADR-0021 第 9 節。

每台電腦只需要設定一次。先讓環境變數 `DEW_UPDATE_KEY` 指向主要金鑰的檔案，再執行下列指令。

```powershell
pwsh -File scripts/signing-setup.ps1
```

指令碼會要求輸入主要金鑰的密碼，並以 Windows Hello 確認數次。密碼加密之後保存在 `%LOCALAPPDATA%\DewRelease\signing.json`。

重新設定時加上 `-Reset`，例如更換密碼，或重設 Windows Hello 的 PIN 之後無法解密。指令碼會先詢問，輸入 `y` 之後才刪除保存的密碼和憑證。

## 簽署更新

草稿的檔案在虛擬機測試之後，使用者、Claude Code 或 OpenCode 執行下列指令。

```powershell
pwsh -File scripts/sign-release.ps1 -TestedSha256 <測試過的安裝檔的 SHA-256>
```

工具只簽署 GitHub 上唯一的草稿。檢查通過之後，工具先顯示版本，使用者選擇「是」之後再以 Windows Hello 確認。看到不是自己要求的 Windows Hello 視窗時，應該選擇取消。工具只上傳到草稿，公開發布要另外取得使用者同意。

工具不能使用時，由使用者自己執行 `scripts/sign-update.ps1` 並輸入密碼。完整的發布步驟在 `.claude/skills/feature-planning/SKILL.md`。

## 確認備份的紀錄

每次發布時查看最近的日期。超過六個月時，重新執行第 5 步。這裡只記錄日期和結果，不記錄保存的位置。

| 日期 | 結果 |
|---|---|
| 2026-12-28 | 使用者產生兩把正式的金鑰，並確認四份備份都可以使用 |
