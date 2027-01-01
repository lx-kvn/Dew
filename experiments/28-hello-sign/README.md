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

## 發現

- 第一次執行 `lock` 時，憑證建立成功，但簽章失敗。`CryptographicBuffer` 在 PowerShell 5.1 傳回的物件不能再傳給 WinRT 的方法。改用 `WindowsRuntimeBufferExtensions` 轉換之後，不需要確認的部分已經通過測試。
- Windows PowerShell 的錯誤訊息和一般的輸出混在一起。指令碼原本只顯示簽章的狀態，所以沒有顯示失敗的原因。

## 還沒驗證

- 同一份資料的兩次簽章是否相同。
- Claude Code 和 OpenCode 能否解密使用者的終端機加密的內容。
- Windows Hello 的視窗是否會顯示在最前面。
