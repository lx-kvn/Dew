# 實驗 16：在終端機輸入 `dew`

- 日期：2026-12-25
- 環境：Windows 11 Pro（組建 26300）、Windows PowerShell 5.1、PowerShell 7、Git Bash
- 相關：`docs/roadmap.md` 的「在終端機以 `dew` 呼叫命令列」

## 要回答的問題

在不同的終端機輸入 `dew` 時，Windows 會執行命令列還是打包工具的畫面。

## 做法

實驗沒有撰寫新的程式。`run.py` 複製 release 版的 `Dew.exe` 和 `dew-builder.exe`，改名後放在 `../實驗/16-輸出/dew-com/` 底下，比較兩種擺放方式。

- 做法 A 把命令列命名為 `Dew.com`，和 `Dew.exe` 放在同一個資料夾，並把這個資料夾加進 PATH。
- 做法 B 把命令列命名為 `dew.exe`，放在 `bin` 資料夾。`Dew.exe` 留在上一層，只有 `bin` 加進 PATH。

腳本只修改子行程的 PATH，不修改系統的設定。每次執行都帶 `--settings`，打包工具收到這個參數時不讀寫使用者的設定。從 repo 根目錄以下列指令執行，需要先編譯 release 版。

```
python -X utf8 experiments/16-dew-com/run.py
```

## 結果

完整的表格在 `results/2026-12-25.md`。下表是輸入 `dew` 時執行的程式。

| 情況 | 做法 A | 做法 B |
|---|---|---|
| 命令提示字元 | 命令列 | 命令列 |
| Windows PowerShell 5.1 | 命令列 | 命令列 |
| PowerShell 7 | 命令列 | 命令列 |
| Git Bash | 畫面 | 命令列 |
| 其他程式以 `CreateProcess` 執行 `dew` | 畫面 | 命令列 |
| `PATHEXT` 沒有 `.COM` 的命令提示字元 | 畫面 | 命令列 |

命令列的結束代碼在命令提示字元和兩種 PowerShell 都能正確取得。

## 發現

- 做法 A 在 Git Bash 會開啟畫面，因為 Git Bash 只替名稱補上 `.exe`。輸入 `dew.com` 才會執行命令列。
- 其他程式以 `CreateProcess` 執行 `dew` 時，Windows 也只補上 `.exe`。建置腳本和自動化工具可能遇到這種情況。
- 做法 B 在測過的情況都執行命令列。輸入 `dew.exe` 也會執行命令列，所以終端機不能以這個名稱開啟畫面。
- 做法 B 的命令列和 `stub.exe` 不在同一個資料夾。命令列目前只從自己旁邊尋找 `stub.exe`，採用時要改成也尋找上一層。

結果表中的「未結束」表示超過 2 秒的等待時間。等待畫面關閉的情況都屬於這一種，Windows PowerShell 5.1 啟動較慢時也會出現。

## 沒有驗證的部分

- 防毒軟體對 `.com` 檔案的反應。
- 從「執行」視窗輸入 `dew` 的結果。
- 使用者在自己的終端機把資料夾加進 PATH 之後的實際操作。
