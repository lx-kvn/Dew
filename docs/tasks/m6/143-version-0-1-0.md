# 143：版本 0.1.0 和下載用的壓縮檔

- 狀態：完成（和這張單的狀態更新是同一個 commit）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：142
- 相關：ADR-0012

## 要做什麼

1. 根目錄 `Cargo.toml` 的 `[workspace.package]` 新增 `version = "0.1.0"`、`license = "MIT"` 和 `repository = "https://github.com/lx-kvn/Dew"`。五個 crate 都改為 `version.workspace = true`、`license.workspace = true`、`repository.workspace = true`。`publish = false` 不變。`Cargo.lock` 只能有這五個 crate 的版本改變。
2. `crates/packager/build.rs` 把版本資源（`RT_VERSION`，編號 1）放進 `Dew.exe`，讓檔案內容視窗顯示版本。
   - 版本取自環境變數 `CARGO_PKG_VERSION`。數字版本是主版本、次版本、修訂號和 0。
   - 字串語言使用 `000004B0`，和 `crates/builder/src/res.rs` 相同。內容如下。`FileDescription` 和 `ProductName` 是 `Dew`，`FileVersion` 和 `ProductVersion` 是版本，`OriginalFilename` 是 `Dew.exe`，`LegalCopyright` 是 `Copyright (c) 2026 lx-kvn`。
   - 加上 `cargo:rerun-if-env-changed=CARGO_PKG_VERSION` 和 `cargo:rerun-if-changed=build.rs`。
3. `scripts/dist.ps1` 新增參數 `[string]$Zip`。
   - 沒有指定時，行為和現在相同。
   - 有指定時，把成品資料夾中的 `Dew.exe`、`bin\dew.exe`、`LICENSE`、`THIRD-PARTY-LICENSES.txt` 壓縮成指定的檔案，並保留 `bin` 資料夾。只壓縮這四個檔案，資料夾裡的其他檔案不放進去。
   - 指定的檔案已經存在時，在編譯之前以錯誤結束，不覆蓋。
   - 相對路徑的計算方式和 `-Out` 相同。最後輸出壓縮檔的路徑和 SHA-256。

## 要改的檔案

`Cargo.toml`、`Cargo.lock`、五個 crate 的 `Cargo.toml`、`crates/packager/build.rs`、`scripts/dist.ps1`、`crates/packager/tests/version.rs`（新增）。不在這裡的檔案不要修改。

## 測試

`crates/packager/tests/version.rs` 的 `打包工具帶著版本資訊` 讀取 `env!("CARGO_BIN_EXE_Dew")` 的版本資源。`ProductName` 是 `Dew`，`ProductVersion` 和 `env!("CARGO_PKG_VERSION")` 相同，數字版本也相同。測試需要的 Windows API 功能如果沒有開啟，加在 `[dev-dependencies]`。

## 做完長什麼樣子

- 三項自動檢查都通過。
- 以 `-Zip` 產生的壓縮檔剛好有四個檔案。解壓縮後的 `bin\dew.exe --help` 可以執行。
- 對已存在的壓縮檔再執行一次時，腳本在編譯前結束，原本的檔案沒有改變。

## 要跑的指令

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、CLAUDE.md 規定的兩個測試指令。 另外以 repo 外的暫存資料夾執行 `scripts/dist.ps1`。

## 審查重點

- `Dew.exe` 原本的圖示資源不變。
- 安裝檔的版本資訊仍由打包的人填寫，不受這張單影響。

## 不要做的事

- 不要新增 `dew --version`，也不要在打包工具的畫面顯示版本。
- 不要建立 Git 標籤和 GitHub 發布頁。
- 不要執行安裝檔，不要使用 `runas`，不要寫入 HKLM 和 Program Files，不要修改真的 PATH，不要 commit。
- 單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
