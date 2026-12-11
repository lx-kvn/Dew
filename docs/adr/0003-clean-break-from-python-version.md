# ADR-0003：跟舊的 Python 版完全切開

- 狀態：已接受
- 日期：2026-12-12

## 背景

舊專案 `mac-style-windows-installer`（`../../mac-style-windows-installer_專案/mac-style-windows-installer`，相對 repo 根目錄）從 v0.5 到 v0.17 都是預發布版，用 Python + pywebview + PyInstaller。本專案用 Rust 重寫，目標是拿掉網頁介面、跑得更快、體積更小。

## 決定

- 不相容：本專案的安裝檔不認舊版裝過的程式，打包工具也不讀舊版的設定檔。登錄表位置、資料夾結構、設定格式都重新設計。
- 舊專案的規則（`CLAUDE.md`、commit 規範、文件放法）不套用到本專案。
- 舊專案當**參考書**：需要時去翻它的 ADR、`CONTEXT.md`、`docs/investigations/`。特別值得查的兩段：
  - 檔案被檔案總管鎖住時怎麼處理（`explorer_lock_release.py`）
  - 使用者自己改過的檔案關聯怎麼清（`CONTEXT.md`「使用者關聯覆寫」）

## 理由

- 舊版一直是預發布，沒有一批真的使用者靠它更新程式。
- 要換名字、換工作流，乾脆連格式一起重設計，不替舊的決定背書。

## 影響

- 已經用舊版裝了程式的人，要先用舊版的 `uninstall.exe` 移除，再用新版安裝。
