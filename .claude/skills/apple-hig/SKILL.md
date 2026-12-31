---
name: apple-hig
description: 需要 Apple 人機介面指南（HIG）的依據時使用，例如決定版面、視窗、對話框、按鈕、開關、分頁、選單、輸入框、拖放、鍵盤焦點、動畫、進度、錯誤提示、顏色、深色模式、字級、圖示、無障礙，或要在 ADR、任務單引用指南。內容依主題分檔，先看對照表，只讀需要的那一份。
---

# Apple 人機介面指南

這個 skill 是 Apple 人機介面指南的重點整理，只收 Dew 用得到的 macOS 內容。整理日期是 2026-12-31。內容以自己的文字改寫，不是原文。

## 使用方式

1. 從下面的對照表找出和工作有關的檔案，只讀那一份。大部分工作只需要一份，最多兩份。
2. 要在 ADR 或任務單引用指南，或整理的內容不足以判斷時，用 `scripts/read_page.py` 讀該頁的原文。不可以憑印象引用。
3. 整理的內容忠實記錄指南的要求，Dew 目前的做法不同時也照寫。每份檔案最後的「Dew 的情況」列出目前的差異，完整的清單在 `docs/hig-gaps.md`。
4. 發現 Dew 的做法和指南不同時，告訴使用者指南的要求、目前的做法和原因，不可以省略。清單沒有的差異要補上。
5. 差異需要處理時由使用者決定。已經由使用者或 ADR 決定的做法，在使用者改變決定之前維持不變。

## 對照表

| 正在做的事 | 讀這份 |
|---|---|
| 方向不明確，要比較幾個方案或決定要不要做某個功能 | `references/principles.md` |
| 版面、對齊、分組、視窗、捲動、方框 | `references/layout-windows.md` |
| 警示、確認、設定面板、彈出的視窗，以及要不要打斷使用者 | `references/dialogs.md` |
| 按鈕、開關、勾選框、分頁、切換鈕、下拉選單、滑桿、清單、展開 | `references/controls.md` |
| 輸入框、表單、驗證、設定項目、選擇檔案、儲存 | `references/forms-files.md` |
| 拖曳安裝、放下的回應、手勢、游標、鍵盤、焦點框 | `references/drag-input.md` |
| 進度、完成、失敗、載入、啟動、復原、動畫 | `references/feedback-motion.md` |
| 顏色、深色模式、材質、字型、字級、背景圖 | `references/color-type.md` |
| App 圖示、介面圖示、文件圖示 | `references/icons.md` |
| 標題、按鈕文字、錯誤訊息、提示、工具提示 | `references/writing.md`，並先讀 `ui-copy` skill |
| 對比、字級下限、點擊範圍、減少動態、只用鍵盤操作 | `references/accessibility.md` |

常見的組合如下。

- 新的對話框需要 `dialogs.md` 和 `writing.md`。
- 打包工具的新欄位需要 `forms-files.md`。使用新的元件時再加上 `controls.md`。
- 安裝畫面的拖曳動畫需要 `drag-input.md` 和 `feedback-motion.md`。
- 交付之前的檢查需要 `accessibility.md`。

## 和其他 skill 的分工

- `ui-design` 放使用者對 Dew 畫面的要求和設計稿步驟。修改畫面時一定要讀，這個 skill 不能取代它。
- `ui-copy` 放畫面文字的寫法。
- `apple-design` 放彈簧參數、手勢速度和動畫的實作方法。這個 skill 只說明什麼時候應該使用動畫。

## 閱讀原文

指南的網頁需要執行 JavaScript，一般的抓取工具只會得到空白頁面。這個指令直接讀取網頁背後的資料，並略過其他平台的段落。頁面名稱是網址的最後一段。在 repo 根目錄執行：

```
python .claude/skills/apple-hig/scripts/read_page.py alerts
python .claude/skills/apple-hig/scripts/read_page.py --list
```

- `--list` 列出全部頁面，包含這裡沒有整理的內容，例如通知和小工具。
- `--all-platforms` 保留其他平台的段落。
- 原文的著作權屬於 Apple，而這個 repo 是公開的。不可以把原文或輸出的檔案放進 repo。引用時改寫，並附上頁面的網址。

## 套用到 Windows 時的換算

- 指南的 pt 對應 Dew 的 DIP。
- Command 對應 Ctrl，Option 對應 Alt，Return 對應 Enter。快速鍵以 Windows 的慣例為準，例如 Alt+F4 關閉視窗。
- 指南要求使用系統元件，但 Dew 的畫面是自己畫的（ADR-0005、ADR-0010）。系統元件自動提供的狀態都要自己處理，包括按下、停用、焦點、視窗失去焦點、深色模式、高對比和減少動態。
- 選單列、Dock、Finder 擴充功能和觸控式軌跡板的內容不適用，這裡沒有收錄。
- 英文大小寫的規則只適用於英文介面。
