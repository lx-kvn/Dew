# 016：命令列接上解除安裝、裝完再拆的整合測試

- 狀態：待做
- 危險區：否（只是接線和測試；真正會刪東西的是 013、015）
- 建議模型：Sonnet
- 審查：Opus
- 依賴：012、013、015
- 相關：ADR-0001 第 1 點、任務單 009 的命令列

## 要做什麼

`main.rs` 現在只會安裝。改成先用 012 的 `role::detect(current_exe)` 判斷身分：

- `Install` → 跟現在一樣（`--install-to`、`--test-env`、`--log`）。
- `Uninstall { journal }` → 解除安裝。M1 這一段一樣**只給測試用**：一定要 `--test-env <暫存根目錄> <Software\DewTest\…>`，沒給就拒絕。`--install-to` 在這個身分不能出現。
- 錯誤 → 寫 `--log`，結束碼 2。

解除安裝的交棒（自我刪除）照 015 做好的入口接，不要自己重寫。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/main.rs`
- 新增 `crates/stub/tests/roundtrip.rs`（整合測試：真的編出 stub.exe 來跑。用 `env!("CARGO_BIN_EXE_stub")` 拿路徑，用 `make_installer` 的同一套做法在測試裡組安裝檔）
- 如果整合測試需要共用 `env::testing` 的東西，停下來回報（那是 `#[cfg(test)]` 的，整合測試看不到），不要自己改 `env.rs`。

## log 的內容

解除安裝成功時，最後要列出：

```
完成：拆掉 N 項
留下這些你改過的檔案：
  <路徑>
留下這些資料夾（裡面還有東西）：
  <路徑>
```

沒有留東西就不要印那兩段。

## 做完長什麼樣子

整合測試（每個測試自己的暫存資料夾和 `Software\DewTest\<隨機>`，測完刪掉）：

- 裝好 → 跑解除安裝資料夾裡的 `uninstall.exe --test-env …` → 結束碼 0，所有東西都不見，log 的最後一段正確。
- 裝好 → 改一個檔案 → 解除安裝 → 那個檔案和安裝目錄留著，log 有列出來。
- 裝好 → 刪掉整個安裝資料夾 → 解除安裝 → 結束碼 0，登錄表和捷徑都不見。
- 解除安裝身分沒給 `--test-env` → 結束碼 2，什麼都沒動。
- 空殼段旁邊沒日誌 → 結束碼 2。

手動測試（Opus 跑）：用 Haze 0.2.0 照上面前三種情況各跑一次，結果寫進這張單的「做完的紀錄」。測完確認測試機碼和測試資料夾都清乾淨。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --profile min -p stub
```

## 不要做的事

- 不要做正式入口（沒有 `--test-env` 的解除安裝），等畫面做好。
- 不要改 013、015 的程式。
