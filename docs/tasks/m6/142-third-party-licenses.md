# 142：第三方套件的授權聲明

- 狀態：完成（和這張單的狀態更新是同一個 commit）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：無
- 相關：`LICENSE`、ADR-0012

## 背景

使用者在 2026-12-26 決定 Dew 採用 MIT 授權條款。Dew 使用的套件大多可以選擇 MIT 或 Apache 2.0，MIT 要求散布程式時附上著作權聲明和條款全文。每個以 Dew 製作的安裝檔都含有空殼，因此空殼本身也要帶著 Dew 的條文和這份聲明，製作安裝檔的人才不必另外處理。

## 要做什麼

1. 新增 `scripts/licenses.ps1`，產生 repo 根目錄的 `THIRD-PARTY-LICENSES.txt`。
   - 第一行是 `#Requires -Version 7`。參數只有 `[switch]$Check`。
   - 套件清單來自 `cargo tree --locked -p stub -p builder -p packager -e normal,no-proc-macro --prefix none --target x86_64-pc-windows-msvc`，去除重複的項目和 workspace 自己的五個 crate。
   - 套件資料夾的位置從 `cargo metadata --locked --format-version 1` 的 `manifest_path` 取得。產生的檔案不可以含有本機路徑。
   - 每個套件讀取 `LICENSE-MIT`，比對檔名時不分大小寫。沒有這個檔案時，腳本以錯誤結束並寫出套件名稱。
   - 條款全文完全相同的套件合併成一節，節首依名稱排序列出「名稱 版本」。各節依第一個套件的名稱排序。
   - `liblzma-sys` 另外加上一節 `XZ Utils (liblzma)`，內容是套件中 `xz/COPYING.0BSD` 的全文。
   - 最後加上一節 `Rust standard library`，內容是 Rust 工具鏈 `share/doc/rust/licenses/MIT.txt` 的全文。這個檔案是範本，所以要把其中的 `Copyright (c) <year> <copyright holders>` 換成 `Copyright (c) The Rust Project Contributors`。範本裡這一行不是剛好出現一次時，腳本以錯誤結束。標準函式庫內含的其他套件不逐一列出。工具鏈的位置從 `rustc --print sysroot` 取得。
   - 檔案開頭以英文說明，Dew 和以 Dew 製作的安裝檔含有下列軟體。
   - 輸出使用 UTF-8（沒有 BOM）和 LF 換行。連續執行兩次的結果必須完全相同。
   - 指定 `-Check` 時不寫入檔案。產生的內容和現有檔案不同時，以錯誤結束。比較前先把 CRLF 換成 LF。
2. `crates/stub/build.rs` 把授權文字放進 `stub.exe` 的資源。內容依序是 `LICENSE`、一個空行、`THIRD-PARTY-LICENSES.txt`，CRLF 一律先換成 LF。類型是 `RT_RCDATA`（10），編號是 1，語言中立。
   - 寫 `.res` 的方式照 `crates/packager/build.rs` 的 `entry`。兩個建置腳本不共用程式碼。
   - 對這兩個檔案和 `build.rs` 加上 `cargo:rerun-if-changed`。讀不到任何一個檔案時編譯失敗。
   - 現有的三個連結參數不變。
3. `scripts/dist.ps1` 把 `LICENSE` 和 `THIRD-PARTY-LICENSES.txt` 複製到成品資料夾的最上層。
4. `.github/workflows/ci.yml` 在 `cargo fmt --check` 之後執行 `pwsh -File scripts/licenses.ps1 -Check`。

## 要改的檔案

上面列出的檔案、`crates/builder/src/tests.rs`、`crates/stub/tests/` 底下新增的 `licenses.rs`。不在這裡的檔案不要修改。

## 測試

| 位置和名稱 | 內容 |
|---|---|
| `crates/stub/tests/licenses.rs` 的 `空殼帶著第三方授權聲明` | 以資料檔方式載入 `env!("CARGO_BIN_EXE_stub")`，讀取 `RT_RCDATA` 編號 1。內容等於換成 LF 之後的 `LICENSE`、一個空行和 `THIRD-PARTY-LICENSES.txt` |
| `crates/builder/src/tests.rs` 的 `寫入圖示和版本時保留其他資源` | 複製一支測試用的 exe，以 `UpdateResourceW` 寫入 `RT_RCDATA` 編號 1，再呼叫 `res::stamp`。寫入的內容不變 |

## 做完長什麼樣子

- 三項自動檢查都通過，`scripts/licenses.ps1 -Check` 也通過。
- 回報加入資源前後 `stub.exe` 發行版的大小。
- `crates/stub/tests/imports.rs` 沒有修改而且通過。

## 要跑的指令

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、CLAUDE.md 規定的兩個測試指令。 另外執行 `pwsh -File scripts/licenses.ps1`、`pwsh -File scripts/licenses.ps1 -Check`，以及 `pwsh -File scripts/dist.ps1 -Out <repo 外的暫存資料夾>`。

## 審查重點

- 聲明的清單和 `cargo tree` 的結果一致，沒有遺漏套件。
- `THIRD-PARTY-LICENSES.txt` 沒有本機路徑和使用者名稱。
- 空殼加入資源之後，`crates/payload/src/pe.rs` 不需要修改，仍然能找到負載。

## 不要做的事

- 不要新增相依套件，也不要安裝 `cargo-about` 這類工具。
- 不要在畫面上加入授權聲明的入口。
- 不要執行安裝檔，不要使用 `runas`，不要寫入 HKLM 和 Program Files，不要修改真的 PATH，不要 commit。
- 單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
