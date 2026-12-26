# 165：`Dew.exe` 和命令列只從 System32 載入 DLL

- 狀態：完成（commit `fix(packager): 只從 System32 載入 DLL`）。以約 75 個假 DLL 測試，`Dew.exe` 可以開啟，命令列可以打包，都沒有載入假 DLL。還沒有在這個情況下開啟檔案對話框
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus 審查，並以假 DLL 測試
- 依賴：無。要在檢查更新之前完成
- 相關：實驗 03、實驗 20、任務單 011 和 028、[Issue 6](https://github.com/lx-kvn/Dew/issues/6)

## 問題

空殼已經有防止 DLL 劫持的保護，`Dew.exe` 和 `dew-builder.exe` 沒有。實驗 20 確認，`Dew.exe` 旁邊有同名的假 DLL 時，Windows 會使用假 DLL。使用者從「下載」資料夾執行壓縮檔版本時，其他程式放在同一個資料夾的 DLL 可能因此被執行。

## 要改的檔案

- `crates/packager/build.rs`、`crates/packager/src/main.rs`
- `crates/builder/build.rs`、`crates/builder/src/bin/dew-builder/main.rs`
- 新增 `crates/packager/tests/dll.rs` 和 `crates/builder/tests/dll.rs`

不要修改 `crates/stub`，也不要新增相依套件。兩個 crate 都已經啟用 `Win32_System_LibraryLoader`。

## 1. 連結參數

兩個 `build.rs` 在目標是 MSVC 時輸出 `cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800`。目標的判斷方式和 `crates/packager/build.rs` 現有的相同，也就是讀取 `CARGO_CFG_TARGET_ENV`。旁邊以注釋說明，這個旗標讓匯入表中的 DLL 只從 System32 載入。`builder` 的 `build.rs` 其他行為都不改變。

`crates/builder` 是程式庫和執行檔共用的 crate。`rustc-link-arg-bins` 只影響執行檔。

## 2. 程式開始時的設定

兩個 `main` 的第一個動作都是呼叫 `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`，在讀取參數和設定檔之前。`unsafe` 上方寫 `// SAFETY:`。

- `Dew.exe` 失敗時呼叫 `window::fatal`，然後結束。內容使用 `texts::FATAL_WINDOW` 和錯誤代碼，格式和現有的寫法相同。這時還不知道介面語言，所以使用 `LangChoice::default().lang()`。如果這個呼叫不存在，就使用現有可以取得系統語言的函式，並在回報中說明。
- `dew-builder.exe` 失敗時在標準錯誤輸出 `SetDefaultDllDirectories: 0x{錯誤代碼:08X}`，以結束代碼 1 結束。

這個設定不影響以完整路徑開啟的檔案，也不影響系統的檔案對話框載入以完整路徑登記的擴充元件。

## 3. 測試

兩個 `dll.rs` 各有一個測試，讀取編譯出來的執行檔（`CARGO_BIN_EXE_Dew`、`CARGO_BIN_EXE_dew-builder`），從 PE 檔頭確認 `DependentLoadFlags` 是 `0x800`。

- 只處理 64 位元的執行檔（PE32+，選用檔頭的 magic 是 `0x20b`）。解析區段和換算位址的方式參考 `crates/stub/tests/imports.rs`。
- 載入設定目錄是資料目錄的第 10 項（從 0 開始計算），每一項 8 個位元組，開頭 4 個位元組是相對虛擬位址。
- `IMAGE_LOAD_CONFIG_DIRECTORY64` 中，`DependentLoadFlags` 位於位移 78，長度是 2 個位元組。
- 測試名稱是 `執行檔的_dll_只從_system32_載入`。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p packager`
- `cargo test --locked -p builder`

## 不要做的事

- 不要 commit，不要修改 `docs/`。
- 不要改變命令列的輸出、參數和其他結束代碼。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。
