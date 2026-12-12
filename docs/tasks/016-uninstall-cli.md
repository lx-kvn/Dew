# 016：命令列接上解除安裝、裝完再拆的整合測試

- 狀態：完成（見本單 commit）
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

解除安裝的交棒（自我刪除）照 015 做好的入口接，不要自己重寫（2026-12-12 照 015 的規格補）：

- 兩種身分一開始（參數檢查過、`Env` 建好之後）都先呼叫 `self_delete::sweep(&env)`，結果寫進 log（刪掉幾個、跳過的附原因），失敗不影響後面。
- `Uninstall { journal }`（原檔）：呼叫 `self_delete::hand_off(&env, &exe, &journal, 原樣傳下去的參數)`，參數是 `--test-env <根> <機碼>`，有 `--log` 也傳。成功 → log 寫「交給暫存那份」、結束碼 0；失敗 → 結束碼 2。原檔自己**不**呼叫 `uninstall`。
- 有 `--uninstall-from <日誌> --parent <值>`（暫存那份）：自己不能有負載，而且要過 `self_delete::is_handed_off_copy`，不然結束碼 2、什麼都不做。接著 `wait_for_parent`，再呼叫 `uninstall::uninstall(&env, &日誌)`，照下面「log 的內容」寫。這兩個參數只有這個身分能用，別的身分看到就拒絕。
- log：暫存那份要用**附加**的方式開 `--log`（原檔已經寫過，不能蓋掉）；它的最後一行固定寫 `暫存那份結束`，整合測試靠這行知道它做完了。

### 補充（2026-12-12 Opus）

- 暫存那份的結束碼：拆乾淨 0；013 回錯誤（例如 `Incomplete`）1，並把報告每一項寫進 log（照現在安裝失敗時的寫法）；參數或身分不對 2。不管哪種，最後一行都是 `暫存那份結束`（參數錯到連 `--log` 都拿不到的情況除外）。
- 參數檢查跟安裝一樣嚴：`--test-env` 的機碼要在 `Software\DewTest\` 底下、根目錄是絕對路徑沒有 `..`；`--uninstall-from` 的日誌要是絕對路徑。現有的 `parse` 可以拆成共用的小函式，`main.rs` 裡的單元測試跟著補。
- 整合測試組安裝檔：讀 `env!("CARGO_BIN_EXE_stub")` 的 bytes 當空殼，用 `stub::env::testing::{manifest_for, write_installer}` 接負載（`payload::Codec::None` 就好），寫到測試自己的暫存資料夾再執行。`--install-to` 用 `<根>\Programs\TestApp`。
- 解除安裝資料夾的位置用 `stub::roots::uninstall_dir(&env, app_id)`，`env` 用 `Env::for_test(&根, &機碼)`（`TestEnv` 已經給了）。
- 手動測試（Haze）由 Opus 做，小幫手不用做。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/main.rs`
- 新增 `crates/stub/tests/roundtrip.rs`（整合測試：真的編出 stub.exe 來跑。用 `env!("CARGO_BIN_EXE_stub")` 拿路徑，用 `make_installer` 的同一套做法在測試裡組安裝檔）
- 整合測試可以用 `stub::env::testing`（它是 `pub` 的，不是 `#[cfg(test)]`；2026-12-12 Opus 確認過）。不要改 `env.rs`。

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

- 裝好 → 跑解除安裝資料夾裡的 `uninstall.exe --test-env …` → 結束碼 0 → 等 log 出現 `暫存那份結束` → 所有東西都不見，log 的最後一段正確；`<根>\Temp` 只剩一個 `Dew-…` 資料夾 → 再跑一次清殘留（可以重試幾次，暫存那份的行程可能還沒完全結束）→ `<根>\Temp` 是空的。
- 裝好 → 改一個檔案 → 解除安裝 → 那個檔案和安裝目錄留著，log 有列出來。
- 裝好 → 刪掉整個安裝資料夾 → 解除安裝 → 結束碼 0，登錄表和捷徑都不見。
- 解除安裝身分沒給 `--test-env` → 結束碼 2，什麼都沒動。
- 空殼段旁邊沒日誌 → 結束碼 2。
- `--uninstall-from` 由不在暫存位置的程式（例如解除安裝資料夾裡的原檔）收到 → 結束碼 2，什麼都沒動。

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
- 等暫存那份不要用固定秒數，看 log 的最後一行（設上限，例如 30 秒，超過算失敗）。

## 做完的紀錄

Sonnet 實作，Opus 看過 diff、自己跑過四個指令。

- `main.rs`：`parse` → 建 `Env` → `prepare_test_env` → `sweep` → 分身分。有 `--uninstall-from`／`--parent` 就走暫存那份（不用 `detect`，它旁邊沒有日誌），否則用 `detect` 分安裝檔和原檔。`check_shape` 檢查每種身分可以有哪些參數。
- 跟單子不一樣（都沒問題，Opus 同意）：「拆掉 N 項」的 N 是結果為「完成」的項目數；兩種身分的 log 都多一行「清殘留：刪掉 N 個」、沒刪的列原因；整合測試先自己建好 `Programs`（安裝用 `create_dir`，不會連上層一起建，正式環境本來就有）；多測了「安裝檔收到 `--uninstall-from` 也是 2」。
- 測試：整合測試 6 個（`tests/roundtrip.rs`）、`main.rs` 單元測試多 2 個。全部 165 個（payload 30、stub 125、main 4、roundtrip 6）。
- `stub.exe`（min）：480256 bytes（011 之後是 457728，多的是交棒、清殘留、解除安裝接線）。
- 小瑕疵：暫存那份自己也會跑清殘留，log 會多一行「沒刪 <自己的資料夾>：檔案正由另一個程序使用」。2026-12-12 使用者要求順手修掉：`sweep` 多一個參數（正在跑的自己），自己是暫存那份就跳過自己的資料夾，不寫進報告。整合測試多檢查 log 裡沒有「沒刪」。

### 手動測試（2026-12-12）

`make_installer` 把 Haze 0.2.0 打成安裝檔，裝進 `../實驗/16-輸出/<情況>/root`（測試環境，機碼 `Software\DewTest\m016a`～`c`），再跑解除安裝資料夾裡的 `uninstall.exe`：

| 情況 | 原檔結束碼 | 到暫存那份結束 | 結果 |
|---|---|---|---|
| a 裝好直接拆 | 0 | 232 ms | 拆掉 15 項；安裝目錄、解除安裝資料夾、捷徑、機碼都不見 |
| b 改過 `LICENSE.txt` | 0 | 218 ms | 拆掉 14 項；`LICENSE.txt` 和 `Programs\Haze` 留著，log 有列出來 |
| c 整個安裝資料夾先刪掉 | 0 | 217 ms | 拆掉 13 項；解除安裝資料夾、捷徑、機碼都不見 |

- 三種情況 `Temp` 都只剩一個 `Dew-<32 hex>\uninstall.exe`。再跑一次安裝檔（故意不給 `--install-to`，結束碼 2），開頭的清殘留都「刪掉 1 個」，`Temp` 變空的。
- 留下的只有 `Data\Dew\Uninstall`、`Data\Dew\pending` 這兩層本程式自己的資料夾（ADR-0009，設計上不刪）和測試機碼底下預先建的 `Uninstall`。
- 測完刪掉 `m016a`～`c` 機碼和測試資料夾，`HKCU\Software\DewTest` 底下是空的。
- 防毒（015 要求用真正的 stub 再看一次）：使用者看了保護歷程記錄，手動測試那段時間（安裝、交棒、暫存那份拆、清殘留）沒有新紀錄。
