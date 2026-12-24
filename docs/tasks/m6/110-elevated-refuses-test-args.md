# 110：有系統管理員權限時不接受測試用的參數

- 狀態：完成（commit 訊息開頭為「fix(stub): 有系統管理員權限時」），2026-12-25 手測通過
- 危險區：是（這項檢查決定有系統管理員權限的程式會不會在任意位置寫入或刪除檔案）
- 建議模型：Sonnet
- 審查：Opus 逐行審查，使用者手測
- 依賴：095、097、109
- 相關：ADR-0015，CONTEXT.md 的「正式環境／測試環境」

## 背景

安裝檔和解除安裝程式接受三個只有測試才會用到的參數。別的程式可以帶這些參數要求系統以系統管理員身分啟動安裝檔。使用者在權限確認視窗看到的是安裝檔的名稱，按「是」之後會發生以下的事。

- `--test-env <暫存根目錄> <測試機碼>` 會把所有資料夾換到指定的位置，程式因此以系統管理員權限在那裡寫入或刪除檔案。
- `--log <檔案>` 會在檢查其他參數之前就建立檔案，原本的內容會被清空。`main()` 只要看到這個參數就會執行，參數有錯時也一樣。寫檔程式在沒有 `--test-env` 時也接受它。
- `--no-ui` 讓解除安裝程式不開畫面就開始移除檔案。

正式的流程不會傳這三個參數。`push_test_args` 只有在測試環境才會加上 `--test-env` 和 `--log`，`pass_down` 也只有在測試環境才會傳下去。

GitHub Actions 的執行環境一律有系統管理員權限，整合測試在那裡會以這些參數啟動 `stub.exe`。整合測試使用除錯版，所以除錯版不做這項檢查，發佈用的 `release` 和 `min` 一律檢查。

## 要做什麼

### 1. `crates/stub/src/secure.rs`

新增查詢權限的函式，查不到時回傳錯誤。原本 `is_elevated()` 的內容搬到這裡。

```rust
/// 目前的行程是否已經有系統管理員權限（權杖已經提升）。查不到時回傳錯誤，由呼叫的人決定怎麼處理。
pub fn elevation() -> io::Result<bool>
```

- `OpenProcessToken` 失敗時回傳錯誤，以 `to_io` 轉換。
- `GetTokenInformation` 失敗時先關閉 token 再回傳錯誤。
- 成功時回傳 `TokenIsElevated != 0`。

`is_elevated()` 的簽章和行為不變，內容改為 `elevation().unwrap_or(false)`。它的注釋保留，並補充一句說明需要用來拒絕動作時要使用 `elevation()`。

### 2. `crates/stub/src/main.rs`

新增以下常數和函式。

```rust
/// 只有測試才會用到的參數。正式的流程不會傳這些參數。
const TEST_ONLY_ARGS: [&str; 3] = ["--test-env", "--log", "--no-ui"];

/// 要不要因為測試用的參數而拒絕執行。
fn refuses_test_args(
    argv: &[String],
    debug_build: bool,
    elevation: impl FnOnce() -> io::Result<bool>,
) -> bool
```

判斷的順序和結果如下。

| 順序 | 情況 | 結果 |
|---|---|---|
| 1 | `debug_build` 是 `true` | `false`，不呼叫 `elevation` |
| 2 | `argv` 裡沒有任何一個元素等於 `TEST_ONLY_ARGS` 的其中一個 | `false`，不呼叫 `elevation` |
| 3 | `elevation()` 回傳 `Ok(false)` | `false` |
| 4 | `elevation()` 回傳 `Ok(true)` | `true` |
| 5 | `elevation()` 回傳錯誤 | `true`，無法確認權限時當成有權限 |

比對時看 `argv` 的每一個元素，不管它的位置，也不管它是不是另一個參數的值。比對要區分大小寫，因為 `parse` 和 `parse_worker` 也區分大小寫。

`main()` 取得 `argv` 之後，在尋找 `--log` 之前呼叫它。

```rust
if refuses_test_args(&argv, cfg!(debug_assertions), secure::elevation) {
    return ExitCode::from(2);
}
```

- 這個呼叫一定要在 `File::create` 和 `OpenOptions` 之前。放在後面時，檔案已經被清空。
- `SetDefaultDllDirectories` 仍然是 `main()` 的第一件事，位置不變。
- 拒絕時不寫記錄、不顯示訊息框，也不寫入任何檔案或登錄表。這裡的注釋要說明原因。原因是寫記錄本身就會寫入呼叫者指定的位置。
- `parse`、`parse_worker`、`launch` 和其他函式不修改。

`main.rs` 開頭的說明要補一段，寫明發佈用的版本在有系統管理員權限時不接受 `--test-env`、`--log`、`--no-ui`，會直接以結束碼 2 結束，除錯版不受限制，以及除錯版不受限制的原因。

## 要改的檔案

- `crates/stub/src/secure.rs`
- `crates/stub/src/main.rs`

文件由 Opus 更新。其他檔案不要修改。

## 測試

全部寫在 `main.rs` 和 `secure.rs` 現有的 `mod tests` 裡。

| 測試名稱 | 檔案 | 情境 | 預期 |
|---|---|---|---|
| `有權限時_測試用的參數一律拒絕` | main.rs | `debug_build` 是 `false`，權限是 `Ok(true)`。分別放入 `--test-env`、`--log`、`--no-ui` 單獨出現的參數，再放入安裝的寫檔程式帶 `--log`、解除安裝的寫檔程式帶 `--test-env`、`--uninstall-from` 帶 `--no-ui` 的完整參數 | 每一組都是 `true` |
| `查不到權限時_測試用的參數一律拒絕` | main.rs | `debug_build` 是 `false`，權限是錯誤，參數含 `--test-env` | `true` |
| `沒有權限時_測試用的參數可以使用` | main.rs | `debug_build` 是 `false`，權限是 `Ok(false)`，參數含 `--test-env` 和 `--log` | `false` |
| `除錯版_不檢查權限` | main.rs | `debug_build` 是 `true`，參數含 `--test-env`，傳入的閉包一被呼叫就 `panic!` | `false`，閉包沒有被呼叫 |
| `正式流程的參數_不檢查權限` | main.rs | `debug_build` 是 `false`，傳入的閉包一被呼叫就 `panic!`。放入空的參數、`worker_args(…, None)` 的結果、`uninstall_worker_args(…, None)` 的結果、`--uninstall-from <日誌> --parent <值>` | 每一組都是 `false` |
| `elevation_查得到結果` | secure.rs | 呼叫 `elevation()` | 是 `Ok`，而且值等於 `is_elevated()`。不要斷言是 `true` 或 `false`，因為本機和 CI 不同 |

`worker_args` 和 `uninstall_worker_args` 回傳 `OsString`，測試裡以 `to_str().unwrap()` 轉成 `String`。

## 做完長什麼樣子

- 以下指令全部通過，沒有使用 `#[allow]`。
- 整合測試不需要修改就能通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 審查重點

- 檢查一定在任何檔案被建立或開啟之前執行。
- 查不到權限時要拒絕。
- 正式流程的參數不會被拒絕，否則整台電腦範圍會完全無法安裝和解除安裝。
- 除錯版和發佈版的差別只由 `cfg!(debug_assertions)` 決定，不能由參數、環境變數或檔案改變。

## 不要做的事

- 不要執行安裝檔或解除安裝程式。上面的測試指令會啟動 `stub.exe`，這是允許的。
- 不要使用 runas，不要觸發權限確認視窗，不要執行 `--cleanup`。
- 不要寫入 HKLM、Program Files 或任何不屬於測試的位置。
- 不要修改測試來迴避失敗。遇到單子沒有寫到的情況時停下來回報。
- 不要 commit，也不要推送。
- 需要自行判斷的地方要在回報中逐項列出。

## 手測

由 Opus 準備，使用者在權限確認視窗按「是」。以 `release` 版測試，指定的檔案和資料夾都放在 `../實驗/110-手測/` 底下。

| 步驟 | 操作 | 預期 |
|---|---|---|
| 1 | 不提升權限，帶 `--log <檔案>` 啟動 | 檔案建立，內容是參數錯誤 |
| 2 | 提升權限，帶 `--log <已有內容的檔案>` 啟動 | 結束碼是 2，檔案內容不變 |
| 3 | 提升權限，帶 `--install-to`、`--test-env` 啟動 | 結束碼是 2，指定的資料夾和測試機碼都沒有建立 |

2026-12-25 三個步驟都符合預期。第二步和第三步由使用者在權限確認視窗按「是」，兩次的結束碼都是 2。第二步的檔案內容和修改時間都沒有改變，第三步沒有建立資料夾和測試機碼。

結束碼 2 也用於參數錯誤，所以另外以一般權限執行第三步作為對照。對照時建立了資料夾和測試機碼，因此可以確認提升權限時是在寫入之前就被拒絕。對照留下的資料夾和機碼已經刪除。

## 已知的限制

- 除錯版不做這項檢查，所以不能拿除錯版的空殼製作要發佈的安裝檔。
- 完成之後，`release` 版無法再以測試環境走完提升權限的流程。需要時改用除錯版。
