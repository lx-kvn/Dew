---
name: feature-planning
description: 使用者提出新功能、決定延後或不做某個功能、開始製作或完成功能時使用。規劃里程碑、發布新版本、推送版本標籤、執行 dist.ps1 產生成品時也要使用。內容包括 GitHub Issues 的寫法和發布步驟。
---

# 功能規劃和發布

使用者看得到的功能一律記在 GitHub 的 Issues。README 只放連結，不另外列出清單。這是 2026-12-26 使用者的要求，目的是避免清單過期。

- 使用者提出新功能，或決定某個功能先不做、之後再做時，建立一個 Issue，並加上 `enhancement` 標籤。只寫進路線圖不算完成。
- 標題和內文都是英文在前、繁體中文在後。內文說明目前的情況、功能的用途和狀態，不寫完成日期。建立之前先給使用者看文字。
- 開始製作時，把 Issue 的狀態改成「In progress / 進行中」，任務單的「相關」欄寫上 Issue 編號。
- 完成時，在 commit 內文寫 `Closes #編號`。推送之後 GitHub 會關閉這個 Issue。決定不做時，在 Issue 說明原因再關閉。
- 功能完成時，同時檢查兩份 README 的「功能」「已知限制」「安裝檔會變更的項目」是否需要修改。
- 每個里程碑規劃前和發布新版本前，用 `gh issue list` 核對 Issues、路線圖和 README 是否一致。
- 新版本由 GitHub Actions 編譯並附上產出證明（任務單 148）。先更新版本號並寫好 `docs/releases/<版本>.md`，再推送 `v<版本>` 標籤。流程會建立草稿，草稿的檔案在虛擬機測試之後才發布。推送標籤和發布都要先取得使用者同意。已發布的檔案不可以替換，需要修正時發布新的版本。
- Issue 會公開，不可以寫入本機路徑和個人資料。設計細節和內部的技術問題仍然寫在 ADR、任務單和路線圖。

## 簽署更新並發布

0.3.0 開始，每個版本多發布 `update.json` 和 `update.json.sig`。Dew 以它們確認更新的來源（ADR-0021）。Claude Code 和 OpenCode 以 `scripts/sign-release.ps1` 簽署草稿（ADR-0021 第 9 節）。

下列限制一律適用。

- Claude Code 和 OpenCode 不讀取私鑰檔案，也不要求使用者提供密碼。
- `scripts/signing-setup.ps1`（設定簽署的密碼）和 `scripts/sign-update.ps1`（備用的簽署方式）仍然只由使用者執行。
- `sign-release.ps1` 只上傳到草稿。公開發布仍然要另外取得使用者同意。
- 使用者看到不是自己要求的 Windows Hello 視窗時，應該選擇取消。

步驟如下。

1. 推送標籤之前，確認 `crates/packager/update-keys.txt` 有主要和備用兩把正式的公鑰。同時查看 `docs/update-keys.md` 中最近一次確認備份的日期，超過六個月時請使用者再次確認每一份備份。
2. GitHub Actions 建立草稿之後，以 `gh release download v<版本> -D <資料夾>` 下載全部檔案。核對 `SHA256SUMS.txt`，並以 `gh attestation verify` 確認壓縮檔和安裝檔的產出證明，再到虛擬機測試下載的檔案。記下測試過的安裝檔的 SHA-256。
3. 先告訴使用者即將出現確認視窗和 Windows Hello 視窗，再執行下列指令。`-TestedSha256` 是第 2 步測試過的安裝檔的 SHA-256，不可以在測試之後重新下載檔案再計算。

   ```powershell
   pwsh -File scripts/sign-release.ps1 -TestedSha256 <測試過的安裝檔的 SHA-256>
   ```

   工具會檢查草稿，顯示版本請使用者確認，再以 Windows Hello 取得密碼，簽署並上傳到草稿。結束代碼 0 是完成，1 是失敗，2 是使用者取消。使用者取消時不要自行重新執行。工具顯示還沒有設定簽署的密碼時，請使用者在自己的終端機執行 `pwsh -File scripts/signing-setup.ps1`。
4. 工具在上傳階段失敗時，依照畫面的說明檢查草稿。工具不會刪除草稿中的檔案，刪除之前要取得使用者同意。
5. 取得使用者同意之後才公開發布。沒有簽章的版本公開之後，已安裝的 Dew 會顯示無法確認更新的來源，所以不可以先發布再補上簽章。

工具不能使用時，請使用者在自己的終端機執行下列指令。`-Setup` 使用第 2 步下載並測試過的安裝檔，不可以使用本機編譯的檔案。

```powershell
pwsh -File scripts/sign-update.ps1 -Version <版本> -Setup <安裝檔> -Key <主要金鑰> -Out <資料夾>
```

之後以 `gh release upload v<版本> <資料夾>/update.json <資料夾>/update.json.sig` 上傳到草稿。上傳之後重新下載草稿，確認共有五個檔案，而且 `update.json` 記錄的大小和 SHA-256 與安裝檔相同。

## 發布之後清理編譯產物

編譯產物不會自動清除。2026-12-27 發布 0.2.0 之後，`../編譯產物/` 已經累積到 29 GB。使用者決定每次公開發布之後清理一次，平常不清理，也不關閉增量編譯。

公開發布並確認檔案可以下載之後，先確認沒有正在執行的編譯或測試，再執行下列兩個指令。第一個指令在 repo 根目錄執行，會清除正式程式的編譯產物。第二個指令進入其中一個實驗的資料夾，會清除所有實驗共用的編譯產物。

```
cargo clean
cd experiments/20-update-check && cargo clean
```

- 清理之後的第一次編譯會從頭開始，2026-12-27 實測約需 50 秒。
- 不可以刪除 `../實驗/`。其中的截圖、量測紀錄和發布檔案有一部分無法重新產生。
- 完成之後回報清出多少空間。

## 產生成品

成品中的 `Dew.exe` 和命令列都內嵌空殼，各自都能單獨打包（任務單 127）。編譯 `builder` 時，環境變數 `DEW_STUB` 指定要內嵌的空殼，由 `scripts/dist.ps1` 設定。平常開發時沒有設定這個變數，兩支程式都改用自己旁邊的 `stub.exe`，命令列也可以用 `--stub` 指定。命令列在成品中的檔名是 `bin\dew.exe`。Windows 的檔名不分大小寫，所以編譯時命令列仍然叫 `dew-builder.exe`，避免和 `Dew.exe` 互相覆蓋。成品資料夾用 `pwsh -File scripts/dist.ps1 -Out <資料夾>` 產生（任務單 125）。
