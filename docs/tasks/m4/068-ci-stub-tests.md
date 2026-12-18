# 068：系統資料夾不存在時仍取得路徑，測試的暫存資料夾改用長檔名

- 狀態：完成（a942065）
- 危險區：是（`known_folder` 也供「允許的根」檢查使用）
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑三個自動檢查
- 依賴：067
- 相關：ADR-0006（環境）、任務單 004（允許的根檢查）、CONTEXT.md 的「允許的根」

## 要做什麼

2026-12-18 CI 第二次執行時，stub 的測試有 7 個失敗，其餘 301 個通過。stub 的測試是以一次執行一個的方式跑的，這次沒有發生整個行程異常結束的情況。失敗的原因有兩個。本張單修正這兩個原因。

### 問題一：`%LOCALAPPDATA%\Programs` 不存在時，`Env::current_user` 失敗

`crates/stub/src/env.rs` 的 `known_folder` 以 `KF_FLAG_DEFAULT` 呼叫 `SHGetKnownFolderPath`。使用這個旗標時，資料夾不存在就會回傳錯誤 `0x80070002`（系統找不到指定的檔案）。GitHub 的 Windows 執行環境沒有 `%LOCALAPPDATA%\Programs` 這個資料夾，所以下列兩個測試失敗：

- `env::tests::current_user_三個資料夾是絕對路徑而且存在`：`Env::current_user()` 在取得 `FOLDERID_UserProgramFiles` 時回傳錯誤。
- `roots::tests::不合規則的根_for_run_失敗`：測試對 `FOLDERID_UserProgramFiles` 呼叫 `known_folder(id).unwrap()` 時失敗。

這個問題也會發生在使用者的電腦上。使用者的帳號如果從來沒有安裝過只給自己使用的程式，就沒有這個資料夾，安裝檔會在取得系統資料夾時就失敗。安裝流程本身在安裝時已經會以 `fs::create_dir_all(&ctx.env.programs_dir)` 建立這個資料夾（`crates/stub/src/install.rs` 約第 1087 行），所以只需要讓 `known_folder` 在資料夾不存在時也回傳路徑。

#### 改法

1. 在 `crates/stub/src/env.rs` 的 `use windows::Win32::UI::Shell::{...}` 裡，把 `KF_FLAG_DEFAULT` 換成 `KF_FLAG_DONT_VERIFY`。
2. `known_folder` 裡的 `SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)` 改成 `SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None)`。
3. `known_folder` 的文件注釋改成下面這段，說明旗標的用意：

   ```rust
   /// 用 SHGetKnownFolderPath 取得系統資料夾。
   ///
   /// 使用 `KF_FLAG_DONT_VERIFY`，資料夾不存在時也回傳路徑。例如使用者從來沒有安裝過
   /// 只給自己使用的程式時，`%LOCALAPPDATA%\Programs` 不存在，安裝流程會在安裝時建立它。
   /// 這個函式不會建立任何資料夾。
   ```

   第一行以外的原本注釋內容如果有，保留在這段之後。

4. 不要使用 `KF_FLAG_CREATE`。這個旗標會在取得路徑時就建立資料夾，即使使用者之後取消安裝，資料夾也會留下來。

#### 對「允許的根」檢查的影響（審查重點）

`crates/stub/src/roots.rs` 的 `known` 呼叫 `known_folder`，失敗時回傳 `None`，該系統資料夾就不列入禁止安裝的清單。改用 `KF_FLAG_DONT_VERIFY` 之後，不存在的系統資料夾也會回傳路徑，因此也會列入禁止的清單。這讓檢查變得更嚴格，不會變得更寬鬆。`roots.rs` 的 `normalize` 已經能處理不存在的路徑（第 7 步「目標可能不存在：從最深的、存在的那層開始轉」），所以不需要修改 `roots.rs`。實作時要確認這一點，並在回報中寫出確認的結果。

#### 測試的修改

`current_user_三個資料夾是絕對路徑而且存在` 目前斷言 `env.programs_dir.is_dir()`。改完之後這個資料夾可能不存在，所以這個斷言要改成和 `data_dir` 相同的檢查方式：

```rust
#[test]
fn current_user_三個資料夾是絕對路徑而且上層存在() {
    let env = Env::current_user().expect("取得系統資料夾失敗");
    // programs_dir 是 LocalAppData\Programs，使用者從來沒有安裝過只給自己使用的程式時不存在，
    // 所以檢查它的上層。
    assert!(env.programs_dir.is_absolute());
    assert!(env.programs_dir.parent().is_some_and(|p| p.is_dir()));
    assert!(env.start_menu_dir.is_absolute() && env.start_menu_dir.is_dir());
    // data_dir 是 LocalAppData\Dew，不一定已經建立，所以檢查它的上層。
    assert!(env.data_dir.is_absolute());
    assert!(env.data_dir.parent().is_some_and(|p| p.is_dir()));
}
```

測試名稱從「而且存在」改成「而且上層存在」。`roots::tests::不合規則的根_for_run_失敗` 不需要修改。

### 問題二：測試的暫存資料夾是 8.3 短檔名

GitHub 執行環境的使用者名稱是 `runneradmin`。`std::env::temp_dir()` 在這台機器上回傳的路徑是 8.3 短檔名，也就是 `C:\Users\RUNNER~1\AppData\Local\Temp`。測試以這個路徑建立安裝目錄，再讀回捷徑的目標。Windows 存捷徑時會把目標轉成長檔名 `C:\Users\runneradmin\...`，所以下列 5 個測試比較路徑時失敗：

- `install::tests::升級_主程式換位置_捷徑指到新位置`
- `install::tests::升級_使用者刪掉捷徑_升級後補回`
- `install::tests::升級_捷徑中斷點_捷徑回到原處`
- `install::tests::升級_捷徑當機_再裝一次_捷徑正確`
- `install::tests::重新安裝_捷徑換成新的`

錯誤訊息的形式如下：

```
left:  "C:\\Users\\runneradmin\\AppData\\Local\\Temp\\DewTest-7f01184022672315\\Programs\\Foo\\bin\\a.exe"
right: "C:\\Users\\RUNNER~1\\AppData\\Local\\Temp\\DewTest-7f01184022672315\\Programs\\Foo\\bin\\a.exe"
```

正式執行時，安裝目錄來自 `SHGetKnownFolderPath`，回傳的是長檔名，所以這個問題只發生在測試裡。修正的方式是讓 `TestEnv::new` 建立暫存資料夾之後，把 `root` 轉成長檔名。

#### 改法

1. 在 `crates/stub/src/env.rs` 的 `pub mod testing` 裡新增一個函式，放在 `random_name` 的下面：

   ```rust
   /// 把已經存在的路徑轉成長檔名。
   ///
   /// 有些電腦的暫存資料夾是 8.3 短檔名（例如 `C:\Users\RUNNER~1\...`）。Windows 存捷徑時會把
   /// 目標轉成長檔名，測試比較路徑時就會不一致，所以測試的根目錄一律先轉成長檔名。
   fn long_path_name(p: &Path) -> PathBuf
   ```

   實作要求如下：
   - 以 `GetLongPathNameW`（`windows::Win32::Storage::FileSystem`）轉換。輸入要轉成以 0 結尾的 UTF-16。
   - 先配置 300 個 `u16` 的緩衝區。回傳值大於等於緩衝區長度時，表示緩衝區不夠，依回傳值重新配置後再呼叫一次。
   - 回傳值是 0 時，以 `panic!` 結束，訊息寫出「轉換長檔名失敗」和原本的路徑。這個函式只在測試使用，失敗代表測試環境有問題，不需要回傳錯誤。
   - `unsafe` 區塊前面要寫 `// SAFETY:` 注釋，說明輸入以 0 結尾、緩衝區由本函式配置並傳入長度。
   - `GetLongPathNameW` 在這個 crate 使用的 `windows` 版本裡的簽章，以 `crates/stub/src/roots.rs` 的用法為準（第二個參數是 `Option<&mut [u16]>`）。
   - 這個函式不可以使用 `std::fs::canonicalize`，因為它會跟著 junction 走，並在路徑前面加上 `\\?\`。

2. `TestEnv::new` 裡，在 `fs::create_dir_all(&root).expect("建立暫存資料夾失敗");` 的下一行加上 `let root = long_path_name(&root);`。後面使用 `root` 的程式碼都不改。

3. `roots.rs` 裡已經有 `long_path` 和 `call_with_buf`。這兩個函式是危險區的私有函式，不要改成 `pub` 給測試使用，也不要修改它們。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/env.rs`
- `docs/tasks/m4/068-ci-stub-tests.md`（這張單，做完填「結果」一節）

`crates/stub/src/roots.rs`、`crates/stub/src/install.rs` 和所有測試檔都不要改。如果發現不改這些檔案就做不到，停下來回報。

## 做完長什麼樣子

- `env.rs` 裡已經沒有 `KF_FLAG_DEFAULT`。
- `known_folder` 對不存在的系統資料夾也回傳路徑，而且不會建立資料夾。
- `TestEnv::new` 回傳的 `root` 是長檔名。
- 測試 `current_user_三個資料夾是絕對路徑而且上層存在` 取代原本的測試，內容和上面的程式碼相同。
- 上面列出的其他 6 個測試的程式碼沒有修改。
- 三個自動檢查都通過，stub 的測試一次跑一個時全部通過。
- 本機無法重現 GitHub 執行環境的兩種情況，所以修正是否有效，要等 Opus 推上 GitHub 後由 CI 驗證。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試約需 5 分鐘。不要以平行方式跑 stub 的測試，平行執行時偶爾會整個行程異常結束，這是已知的問題，和本張單無關。

## 不要做的事

- 不要使用 `KF_FLAG_CREATE`，也不要在 `known_folder` 裡建立資料夾。
- 不要修改 `roots.rs`、`install.rs` 或任何測試檔。
- 不要修改上面列出的 6 個失敗測試的斷言。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。
- 不要在使用者電腦上建立或刪除 `%LOCALAPPDATA%\Programs`，也不要刪除任何真實的系統資料夾來重現問題。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及四個指令的結果（通過的測試數量）。
- `roots.rs` 的 `normalize` 能不能處理不存在的路徑，以及確認的方式。
- 單子沒有寫到、需要自行判斷的地方，逐項列出。沒有的話寫「無」。

## 結果

### 改了哪些地方

- `crates/stub/src/env.rs` 的 `known_folder` 改用 `KF_FLAG_DONT_VERIFY`，`use` 清單中的 `KF_FLAG_DEFAULT` 一併換掉，文件注釋改為單子指定的內容。
- `pub mod testing` 新增 `long_path_name`，以 `GetLongPathNameW` 轉換，緩衝區不足時依回傳值重新配置，回傳 0 時以 `panic!` 結束。`TestEnv::new` 在建立暫存資料夾後以 `let root = long_path_name(&root);` 取得長檔名。
- 測試 `current_user_三個資料夾是絕對路徑而且存在` 改名為 `current_user_三個資料夾是絕對路徑而且上層存在`，內容與單子相同。

### 四個指令的結果

- `cargo fmt --check`：通過。
- `cargo clippy --all-targets --locked -- -D warnings`：沒有警告。
- `cargo test --locked --workspace --exclude stub`：全部通過，各套件的通過數量為 63（另有 1 個忽略）、0、10、69、44、7、0、0、0。
- `cargo test --locked -p stub -- --test-threads=1`：全部通過，單元測試 308 個，其餘測試檔依序為 28、1、6 個。

### `normalize` 能否處理不存在的路徑

可以。閱讀 `roots.rs` 的 `normalize` 第 7 步與 `long_path`：`long_path` 從最深的一層開始，依序向上嘗試 `GetLongPathNameW`，轉換失敗（路徑不存在）就改試上一層，剩下的元件照原樣接上，所以不存在的路徑不會造成錯誤。確認方式是閱讀程式碼，沒有另外寫測試，也沒有修改 `roots.rs`。

### 自行判斷的地方

- `long_path_name` 的 `use` 敘述（`OsStrExt`、`OsStringExt`、`GetLongPathNameW`、`PCWSTR`）寫在函式內部，避免影響 `testing` 模組其他部分的匯入。
- 重新配置緩衝區時，沒有像 `roots.rs` 的 `call_with_buf` 一樣設定長度上限，因為單子沒有要求，而且這個函式只在測試使用。
- 本機無法重現 GitHub 執行環境的兩種情況，所以修正是否有效，仍需等 CI 驗證。

### CI 的驗證

2026-12-18 推上 GitHub 後，CI 第三次執行全部通過。上面 7 個失敗的測試都在 GitHub 的執行環境通過，兩個修正都已經確認有效。
