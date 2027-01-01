# 212：只能簽署新版本草稿的工具

- 狀態：完成（commit 標題「新增只能簽署新版本草稿的工具」）。使用者在 2027-01-02 看過確認視窗並同意。完整的流程要到 0.4.0 發布時才能確認
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：211
- 相關：ADR-0021 第 4 節和第 9 節

## 要做什麼

新增 `scripts/sign-release.ps1`。它從 GitHub 找到新版本的草稿，逐項檢查，請使用者確認，再簽署並上傳到草稿。Claude Code、OpenCode 和使用者都執行相同的指令。

```powershell
pwsh -File scripts/sign-release.ps1 -TestedSha256 <測試過的安裝檔的 SHA-256>
```

指令碼只接受 `-TestedSha256` 一個參數，而且必須提供。它的用途是確認簽署的安裝檔和虛擬機測試過的檔案相同。指令碼不接受版本、檔案、金鑰、repo 和略過檢查的參數。

## 要改的檔案

- 新增 `scripts/sign-release.ps1` 和 `scripts/sign-release.psm1`。
- 新增 `scripts/sign-release-tests.ps1`，並加進 `ci.yml` 和 `release.yml`。
- 修改 `.claude/skills/feature-planning/SKILL.md` 的「簽署更新並發布」。Claude Code 和 OpenCode 都讀取這個檔案。
- 修改 `docs/update-keys.md` 中有關簽署的說明。

## 檢查的順序

repo 固定為 `lx-kvn/Dew`，寫在模組的常數中。任何一項不符合就停止，不顯示確認視窗，也不解密密碼。

1. `TestedSha256` 是 64 個十六進位字元。比對時不分大小寫。
2. 以 `gh release list` 取得全部的發布。草稿必須剛好一個。沒有或超過一個時停止，並列出標籤。
3. 草稿的標籤符合 `\Av[0-9]{1,6}\.[0-9]{1,6}\.[0-9]{1,6}\z`。版本以三個數字比較，必須大於每一個已經公開的版本。
4. 草稿的檔案剛好是 `Dew-<版本>.zip`、`Dew-<版本>-setup.exe` 和 `SHA256SUMS.txt`。已經有 `update.json` 或 `update.json.sig` 時停止。
5. 以 GitHub API 取得標籤指向的 commit。附註標籤要再解析一次。`compare/main...<commit>` 的 `status` 必須是 `behind` 或 `identical`。
6. 把三個檔案下載到暫存資料夾中新建立的隨機名稱資料夾。
7. `SHA256SUMS.txt` 剛好記錄壓縮檔和安裝檔，兩個雜湊都相符。
8. 安裝檔的 SHA-256 等於 `TestedSha256`。
9. 壓縮檔和安裝檔都通過下列檢查。

   ```
   gh attestation verify <檔案> --repo lx-kvn/Dew --signer-workflow lx-kvn/Dew/.github/workflows/release.yml --source-ref refs/tags/v<版本> --source-digest <commit> --deny-self-hosted-runners
   ```

2027-01-02 已經以 0.3.0 確認第 5 項和第 9 項的指令可以使用。標籤改成 `v0.2.0` 時，第 9 項會失敗。

## 確認和簽署

1. 以 `user32` 的 `MessageBoxW` 顯示確認視窗，使用最上層顯示的旗標。Windows Hello 的視窗不能加入自訂的文字，所以版本要在這裡顯示。

   - 標題是 `簽署 Dew 更新`。
   - 內容的第一行是 `要簽署 Dew <版本> 嗎？`。空一行之後列出目前公開的版本、commit 的前 12 個字元，以及安裝檔 SHA-256 的前 16 個字元。
   - 按鈕是「是」和「否」，預設是「否」。選擇「否」或關閉視窗時停止。

2. 使用 211 的 `Unprotect-SigningPassword` 取得密碼。這時 Windows Hello 會要求確認。
3. 從 `DEW_UPDATE_KEY` 讀取私鑰，再呼叫 `Write-UpdateSignature`。傳入的公鑰只有用途為 `main` 的那一把，所以備用金鑰不能使用這個工具簽署。
4. 上傳之前重新執行檢查的第 2 項、第 4 項和第 5 項，確認草稿沒有改變。
5. 以 `gh release upload` 上傳兩個檔案，不使用 `--clobber`。
6. 下載到另一個新的資料夾，確認共有五個檔案，原本的三個檔案沒有改變，兩個簽章檔和剛才產生的相同。
7. 顯示版本、金鑰編號，以及 `草稿已經簽署，還沒有公開發布。`

結束時刪除這次建立的暫存資料夾。不顯示密碼、私鑰的內容和私鑰的位置。失敗時的結束代碼是 1，取消時是 2。上傳只完成一個檔案時，要說明草稿的狀態，不自動刪除草稿中的檔案。

## 模組的函式

把判斷和執行分開，才能在沒有網路的情況測試。

| 函式 | 內容 |
|---|---|
| `Select-ReleaseDraft -Releases <object[]>` | 檢查第 2 項和第 3 項，傳回標籤、版本和目前公開的最新版本 |
| `Test-DraftAssets -Names <string[]> -Version <string>` | 檢查第 4 項 |
| `Test-DraftFiles -Folder <string> -Version <string> -TestedSha256 <string>` | 檢查第 7 項和第 8 項 |
| `Invoke-SignRelease -TestedSha256 <string> -Gh <scriptblock> -Confirm <scriptblock> -GetPassword <scriptblock> -GetPem <scriptblock> -Keys <object[]>` | 整個流程。指令碼傳入真正的動作，測試傳入假的動作 |

`sign-release.ps1` 不提供更換這些動作的參數。

## 測試

測試使用暫存的金鑰和檔案，不連線、不顯示視窗，也不讀取 `DEW_UPDATE_KEY`。每一項失敗的測試都要確認沒有呼叫 `GetPassword` 和上傳。

- 條件全部符合時完成簽署，簽章可以由公鑰驗證。
- 沒有草稿、有兩個草稿、標籤格式錯誤。
- 草稿的版本等於或小於公開的版本。`0.10.0` 大於 `0.9.0`。
- 缺少檔案、多出檔案、已經有簽章檔。
- commit 不在 `main` 上，狀態分別是 `ahead` 和 `diverged`。
- 雜湊清單不符、多一行、`TestedSha256` 不符。
- 產出證明驗證失敗。
- 確認時選擇「否」，結束代碼是 2。
- 使用備用金鑰時失敗。
- 確認之後草稿改變，不上傳。
- 上傳失敗，以及上傳之後的內容不同。
- 輸出不包含密碼和私鑰的位置。

## 完成之後的確認

- 由 Claude Code 和 OpenCode 各執行一次，確認兩者都會在第 2 項停止，因為目前沒有草稿。
  2027-01-02 已經確認。OpenCode 第一次執行時，中文訊息是亂碼，因為 PowerShell 在輸出重新導向時使用系統的字碼頁。指令碼改為輸出 UTF-8 之後正常。
- 完整的流程要到 0.4.0 發布時才能確認。
- 確認視窗的畫面請使用者看過。

## 不要做的事

- 不可以公開發布，也不可以修改草稿的其他內容。
- 不可以加入略過檢查或略過確認的參數。
- 保留 `scripts/sign-update.ps1`，它是工具不能使用時的備用方式，仍然只由使用者執行。
- 單子沒有寫到而需要自行判斷的地方，要在回報中逐項列出。
