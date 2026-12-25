# 125：命令列放在 `bin` 資料夾，以 `dew` 呼叫

- 狀態：完成（commit 訊息開頭為「feat(builder): 命令列以 dew 呼叫」）
- 危險區：否。只改命令列尋找空殼的位置和說明文字，並新增一支整理成品的腳本
- 建議模型：Sonnet
- 審查：Opus，並在各種終端機實際執行
- 依賴：034、實驗 16
- 相關：路線圖的「在終端機以 `dew` 呼叫命令列」

## 要做什麼

2026-12-25 使用者看過實驗 16 的結果後，決定把命令列命名為 `dew.exe` 並放在 `bin` 資料夾，畫面 `Dew.exe` 留在上一層，只有 `bin` 加進 PATH。成品的資料夾如下。

```
Dew.exe
stub.exe
bin\dew.exe
```

編譯出來的檔名維持 `dew-builder.exe`。Cargo 把所有執行檔放在同一個資料夾，而 Windows 的檔名不分大小寫，所以編譯時就命名為 `dew.exe` 會和 `Dew.exe` 互相覆蓋。改名由整理成品的腳本處理。

這張單不翻譯命令列的訊息，也不把任何資料夾加進 PATH。

## 要改的檔案

- `crates/builder/src/bin/dew-builder.rs`
- `crates/builder/tests/cli.rs`
- `crates/packager/src/make.rs`，只改 `stub_path` 的注釋
- `scripts/dist.ps1`，新增

## 1. 尋找空殼

在 `dew-builder.rs` 新增下列函式。

```rust
/// 沒有指定 `--stub` 時使用的空殼。先找命令列旁邊，再找上一層。
/// 只有命令列所在的資料夾名稱是 `bin` 時才找上一層。
fn find_stub(exe: &Path) -> Option<PathBuf>
```

| 情況 | 結果 |
|---|---|
| 命令列旁邊有 `stub.exe` 檔案 | 使用旁邊的檔案，不檢查上一層 |
| 旁邊沒有，資料夾名稱是 `bin`，上一層有 `stub.exe` 檔案 | 使用上一層的檔案 |
| 旁邊沒有，資料夾名稱不是 `bin` | `None`，即使上一層有也不使用 |
| `stub.exe` 是資料夾 | 當成沒有 |
| `exe` 沒有上一層 | `None`，不能 panic |

`bin` 的比較不分大小寫，使用 `eq_ignore_ascii_case`。限制資料夾名稱的理由是避免誤用無關的上一層資料夾裡的檔案。

`build` 裡沒有 `--stub` 時改用 `std::env::current_exe().ok().and_then(|p| find_stub(&p))`。找不到時的訊息改成「找不到 stub.exe。請將它放在 Dew.exe 所在的資料夾，或以 --stub 指定位置。」結束代碼仍然是 1。`--stub` 的行為不變。

## 2. 說明文字

`USAGE` 裡的指令名稱由 `dew-builder` 改成 `dew`，後續各行的縮排一起調整，讓選項維持對齊。檔案開頭的注釋也改成 `dew`，並補一句說明編譯出來的檔名是 `dew-builder.exe`，由 `scripts/dist.ps1` 改名。其他訊息不變。

`make.rs` 的注釋改成「空殼放在 `Dew.exe` 旁邊。命令列在 `bin` 資料夾裡，會從上一層找到同一個空殼（任務單 125）。」

## 3. `scripts/dist.ps1`

腳本使用 PowerShell 7，開頭寫 `#Requires -Version 7`，並設定 `$ErrorActionPreference = 'Stop'`。

- 參數是 `[Parameter(Mandatory)][string]$Out`，表示成品資料夾。相對路徑以目前的位置計算，不存在時建立。
- 切換到 repo 根目錄執行 `cargo build --release --locked -p stub -p builder -p packager`。結束代碼不是 0 時，以 `throw` 停止，不複製任何檔案。結束時還原原本的位置。
- 編譯輸出的位置從 `cargo metadata --no-deps --format-version 1 --locked` 的 `target_directory` 取得，不寫死。讀取之前把 `[Console]::OutputEncoding` 設成 UTF-8，因為路徑可能含有中文。
- 複製三個檔案：`Dew.exe`、`stub.exe`，以及由 `dew-builder.exe` 改名的 `bin\dew.exe`。只覆蓋這三個檔案。
- 不刪除任何檔案或資料夾，不修改 PATH，不寫入登錄表。
- 最後逐行印出三個檔案的完整路徑。

## 測試

單元測試寫在 `dew-builder.rs` 的 `#[cfg(test)] mod tests`，檔案都放在各測試自己的暫存資料夾，結束時清除。整合測試寫在 `tests/cli.rs`，沿用現有的輔助函式。

| 測試 | 內容 |
|---|---|
| `空殼先用旁邊的` | 旁邊和上一層都有時，回傳旁邊的路徑 |
| `在_bin_裡會找上一層` | 資料夾名稱分別是 `bin` 和 `BIN`，回傳上一層的路徑 |
| `不在_bin_裡不找上一層` | 資料夾名稱是 `tools`，上一層有 `stub.exe`，結果是 `None` |
| `同名的資料夾不算空殼` | 旁邊的 `stub.exe` 是資料夾，結果是 `None` |
| `從_bin_打包會用上一層的空殼`（整合測試） | 把命令列複製成 `<暫存>\bin\dew.exe`，空殼複製成 `<暫存>\stub.exe`，不帶 `--stub` 執行 `build`，結束代碼是 0，而且輸出檔存在 |
| 現有的說明測試 | 預期值由 `dew-builder init` 改成 `dew init`，並確認說明裡沒有 `dew-builder` |

現有測試如果檢查找不到空殼的訊息，預期值跟著修改。

## 要跑的指令

```
cargo fmt --check
cargo clippy -p builder -p packager --all-targets --locked -- -D warnings
cargo test --locked -p builder
pwsh -NoProfile -File scripts/dist.ps1 -Out ../實驗/16-輸出/dist
```

完整測試由 Opus 執行。

## 不要做的事

- 不要執行任何安裝檔、解除安裝程式或 `Dew.exe`，不要觸發權限確認視窗，不要使用 `runas` 或 `--cleanup`。
- 不要修改使用者或系統的 PATH，不要寫入登錄表，不要讀寫 `Program Files`。
- 不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`，由 Opus 處理。
- 不要新增相依套件。
- 不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。

## 結果

- 2026-12-25 完成。完整測試列出 919 個，通過 918 個，略過 1 個。
- Opus 以 `scripts/dist.ps1` 產生的成品，在命令提示字元、Windows PowerShell 5.1、PowerShell 7 和 Git Bash 各以 `dew build` 打包一次測試程式。四次的結束代碼都是 0，四個安裝檔的內容完全相同。安裝檔沒有執行。
- 測試只修改執行中行程的 PATH。使用者還沒有在自己的終端機把 `bin` 加進 PATH 並實際操作。
