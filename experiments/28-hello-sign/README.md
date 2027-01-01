# 實驗 28：以 Windows Hello 保護簽署更新的密碼

- 日期：2027-01-02
- 環境：Windows 11 專業版，PowerShell 7 呼叫 Windows PowerShell 5.1

## 目的

簽署更新的工具需要使用者以指紋或 PIN 確認。本實驗確認能否以 Windows Hello 的簽章作為鑰匙，把私鑰的密碼加密保存。這個做法要求同一份資料每次的簽章都相同。

實驗只使用隨機產生的測試文字和名稱為 `DewExp28` 的憑證，不使用真正的金鑰和密碼。

## 執行方式

在 repo 根目錄執行下列指令。`lock` 和 `unlock` 會顯示 Windows Hello 的視窗，需要使用者操作。

```powershell
pwsh -File experiments/28-hello-sign/test.ps1 lock
pwsh -File experiments/28-hello-sign/test.ps1 unlock
pwsh -File experiments/28-hello-sign/test.ps1 delete
```

## 結果

| 項目 | 結果 |
|---|---|
| 這台電腦可以使用 Windows Hello | 可以 |
| 使用者的終端機可以建立憑證 | 可以 |
| Claude Code 可以找到使用者的終端機建立的憑證 | 可以 |
| 同一份資料的兩次簽章相同 | 相同 |
| Claude Code 可以解密使用者的終端機加密的內容 | 可以，由使用者確認一次 |
| 刪除憑證之後沒有殘留 | 沒有 |

## 發現

- 第一次執行 `lock` 時，憑證建立成功，但簽章失敗。`CryptographicBuffer` 在 PowerShell 5.1 傳回的物件不能再傳給 WinRT 的方法。改用 `WindowsRuntimeBufferExtensions` 轉換之後，不需要確認的部分已經通過測試。
- Windows PowerShell 的錯誤訊息和一般的輸出混在一起。指令碼原本只顯示簽章的狀態，所以沒有顯示失敗的原因。

- 每次簽章都需要使用者確認一次，等待的時間是 3 到 4 秒，包含使用者操作的時間。
- `RequestSignAsync` 沒有說明文字的參數，所以 Windows Hello 的視窗不能顯示要簽署的版本。

採用的設計記錄在 ADR-0021 第 9 節。

## 還沒驗證

- OpenCode 能否使用相同的憑證。2027-01-02 只確認 OpenCode 可以執行簽署工具，當時沒有草稿，所以沒有使用憑證。
- 重設 PIN 之後憑證是否失效。
- Windows Hello 的視窗是否會顯示在最前面。
