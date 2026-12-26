# 147：移除成品中的本機路徑

- 狀態：完成
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：143
- 相關：`CLAUDE.md` 的「隱私」、任務單 146

## 為什麼要做

編譯器會把原始碼的絕對路徑寫進執行檔，供程式異常結束時顯示位置。2026-12-26 檢查 0.1.0 的成品時，在 `Dew.exe`、`bin\dew.exe` 和空殼中都找到使用者資料夾和 repo 的路徑。空殼會放進每一個安裝檔，所以用 Dew 製作的安裝檔也含有這些路徑。

## 要做什麼

只修改 `scripts/dist.ps1`。

1. 編譯之前設定環境變數 `CARGO_ENCODED_RUSTFLAGS`，兩次 `cargo build` 都使用相同的值。
   - 加入三個參數，各參數以字元 `0x1F` 分隔。使用這個變數是因為路徑可能含有空白。
     - `--remap-path-prefix=<Cargo 資料夾>=cargo`。Cargo 資料夾是環境變數 `CARGO_HOME`，沒有設定時是使用者資料夾底下的 `.cargo`。
     - `--remap-path-prefix=<編譯輸出資料夾>=target`。這個資料夾由 `cargo metadata` 的 `target_directory` 取得，因此 `cargo metadata` 要移到第一次編譯之前執行。
     - `--remap-path-prefix=<repo 根目錄>=dew`。
   - 原本已經設定 `CARGO_ENCODED_RUSTFLAGS` 時，保留原本的參數並接在前面。沒有設定它但設定了 `RUSTFLAGS` 時，把 `RUSTFLAGS` 以空白分開後接在前面。
   - 結束時在 `finally` 還原，做法和 `DEW_STUB` 相同。原本沒有設定時要移除變數。
2. 編譯完成之後、複製檔案之前，檢查 `stub.exe`、`Dew.exe` 和 `dew-builder.exe`。
   - 搜尋使用者資料夾、Cargo 資料夾、編譯輸出資料夾和 repo 根目錄的完整路徑。每一個路徑都檢查反斜線和斜線兩種寫法，以及 UTF-8 和 UTF-16LE 兩種編碼，並且不分英文大小寫。
   - 找到任何一個時以 `throw` 停止，訊息要列出檔名，不顯示路徑。此時不複製檔案，也不產生壓縮檔。
   - 檢查的時間不超過數秒。不要以 PowerShell 迴圈逐一比較位元組。
3. 更新檔案開頭的說明。

## 要改的檔案

- `scripts/dist.ps1`

## 做完長什麼樣子

- 執行 `pwsh -File scripts/dist.ps1 -Out <資料夾> -Zip <檔案>` 成功，四個檔案和壓縮檔都存在。
- 成品的 `Dew.exe` 和 `bin\dew.exe` 找不到使用者帳號和 repo 的路徑。
- 暫時拿掉其中一個 `--remap-path-prefix` 參數時，檢查會失敗，而且輸出資料夾沒有任何檔案。確認後要還原。
- 執行腳本前後，`DEW_STUB`、`CARGO_ENCODED_RUSTFLAGS` 和 `RUSTFLAGS` 的狀態相同。
- `bin\dew.exe --help` 可以執行。

## 不要做的事

- 不要修改 `Cargo.toml`、`.cargo/config.toml` 和任何 Rust 程式。
- 不要改用 nightly 的功能。
- 不要在檔案中寫入本機的路徑和帳號。
- 不要執行 `Dew.exe`、`stub.exe` 和任何安裝檔，也不要 commit。

## 結果（2026-12-26）

- 成品和用它製作的安裝檔都沒有本機路徑，路徑改為 `cargo`、`target` 和 `dew` 開頭的相對位置。
- 拿掉一個替換參數時，腳本停止並列出三個執行檔，沒有產生任何輸出。
- 直接執行 `cargo build` 產生的執行檔仍然含有路徑。要給別人的檔案一律由 `scripts/dist.ps1` 產生。
