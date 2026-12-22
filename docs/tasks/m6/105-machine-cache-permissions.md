# 105：整台電腦範圍的解除安裝資料夾自行設定存取權限

- 狀態：完成（commit 訊息開頭為「feat(stub): 整台電腦範圍的解除安裝資料夾自行設定存取權限」）
- 危險區：是。改的是 `crates/stub/src/install.rs`，新增的程式會改變資料夾的擁有者和存取權限
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：103、104
- 相關：ADR-0015 第 3 節、ADR-0016「影響」、實驗 14，CONTEXT.md 的「解除安裝資料夾」「未完成標記」

## 要做什麼

整台電腦範圍的解除安裝程式會以系統管理員權限從 `%ProgramFiles%\Common Files\Installer Cache\<App ID>` 啟動，所以一般權限的程式不能寫入這個資料夾。`Installer Cache` 是通用的名稱，可能由別的程式先建立，存取權限也可能比較寬鬆。因此安裝時要自行設定權限，不依賴上層資料夾的設定。

這張單只處理安裝這一端。解除安裝由 097 處理，它會呼叫這張單新增的 `secure_existing`。

## 要改的檔案（不在這裡的不要碰）

- 新增 `crates/stub/src/secure.rs`，測試也寫在這個檔案的 `mod tests`。
- `crates/stub/src/lib.rs`：新增 `pub mod secure;`。
- `crates/stub/src/install.rs`：在兩個位置呼叫。
- `crates/stub/Cargo.toml`：`windows` 的 features 新增 `Win32_Security_Authorization`。如果需要 `Win32_Security`，可以一起新增。
- `Cargo.lock`：只有 cargo 自動產生改變時才會變動，正常情況不會變。

## 1. `secure.rs`

可以參考 `experiments/14-machine-self-delete/src/win.rs` 的 `Descriptor`、`apply_protected`、`enable_privilege` 和 `set_security`。錯誤一律轉成 `io::Error`，Windows 錯誤碼要能從 `raw_os_error()` 讀到，轉換使用 `crate::ops::remove::to_io`。

```rust
/// 擁有者是 Administrators，不繼承上層。SYSTEM 和 Administrators 有完整權限，Users 只能讀取和執行。
const SDDL: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)";

/// 安裝開始、讀取任何既有的標記或日誌之前呼叫。只處理已經存在的資料夾，不建立任何東西。
pub fn secure_existing(env: &Env, app_id: &str) -> io::Result<()>;

/// 寫未完成標記之前呼叫。資料夾不存在時建立並設定權限，存在時重新設定權限。
pub fn create(env: &Env, app_id: &str) -> io::Result<()>;
```

兩個公開函式的第一步都是判斷 `env.scope == Scope::AllUsers && env.reg_root == RegRoot::Hklm`。不成立時直接回傳 `Ok(())`，什麼都不做。目前使用者範圍不需要設定。測試環境的整台電腦範圍使用 HKCU，測試程式沒有系統管理員權限，所以也不設定。這個條件寫成私有函式 `applies(env: &Env) -> bool`，並以注釋說明原因。

真正的工作放在私有函式，並以參數接收安全性描述元，讓測試可以傳入擁有者是目前使用者的描述元。

```rust
/// 由 SDDL 轉換出來的安全性描述元。Drop 時以 LocalFree 釋放。
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    fn parse(sddl: &str) -> io::Result<Descriptor>;
}

fn secure_existing_with(data_dir: &Path, app_dir: &Path, sd: &Descriptor) -> io::Result<()>;
fn create_with(data_dir: &Path, app_dir: &Path, sd: &Descriptor) -> io::Result<()>;
```

`app_dir` 由 `crate::roots::uninstall_dir(env, app_id)` 取得，`data_dir` 是 `env.data_dir`。公開函式在呼叫私有函式之前，先檢查 `app_id` 不是空字串而且全部是英數字，不符合時回傳 `ErrorKind::InvalidInput`。

### `secure_existing_with` 的步驟

順序固定為先處理 `data_dir`，再處理 `app_dir`。上層先設定好之後，一般權限的程式就不能再替換下層的資料夾。

1. 以 `fs::symlink_metadata(data_dir)` 檢查。不存在時回傳 `Ok(())`。
2. `data_dir` 不是資料夾，或帶有 `FILE_ATTRIBUTE_REPARSE_POINT` 屬性時，回傳錯誤，不設定任何權限。
3. 把描述元的擁有者和 DACL 套用到 `data_dir`。使用 `SetNamedSecurityInfoW`，旗標是 `OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION`。
4. 以 `fs::symlink_metadata(app_dir)` 檢查。不存在時回傳 `Ok(())`。不是資料夾或帶有重新導向點屬性時回傳錯誤。
5. 以 `GetNamedSecurityInfoW` 讀取 `app_dir` 的擁有者。擁有者與描述元的擁有者相同（`EqualSid`），或擁有者是 SYSTEM（`IsWellKnownSid` 搭配 `WinLocalSystemSid`）時才繼續。其他情況回傳 `ErrorKind::PermissionDenied`，訊息是「解除安裝資料夾不是由系統管理員建立的」，而且不改變 `app_dir`。
6. 把描述元套用到 `app_dir`，做法同第 3 步。

第 5 步的原因要寫在注釋裡。本程式建立的解除安裝資料夾，擁有者一定是 Administrators。擁有者是一般使用者時，資料夾裡的日誌和標記也可能是那個使用者放的，所以不能採用。

### `create_with` 的步驟

1. `data_dir` 不存在時，以 `CreateDirectoryW` 建立，並在 `SECURITY_ATTRIBUTES` 傳入描述元，讓資料夾一建立就有正確的權限。只建立最後一層，上層不存在時回傳錯誤。錯誤碼是 `ERROR_ALREADY_EXISTS` 時不算錯誤，繼續下一步。
2. 呼叫 `secure_existing_with(data_dir, app_dir, sd)`。
3. `app_dir` 不存在時，以相同的方式建立。錯誤碼是 `ERROR_ALREADY_EXISTS` 時，再呼叫一次 `secure_existing_with`，讓它檢查擁有者。

「不存在」一律以 `fs::symlink_metadata` 的 `NotFound` 判斷。其他錯誤原樣回傳。

### 權限的啟用

`secure_existing` 和 `create` 在判斷 `applies` 之後、呼叫私有函式之前，啟用 `SeTakeOwnershipPrivilege` 和 `SeRestorePrivilege`。啟用失敗時不停下來，因為資料夾原本就屬於 Administrators 時不需要這兩項權限。真的需要時，後面的設定會失敗並回傳錯誤。`AdjustTokenPrivileges` 成功時仍要檢查 `GetLastError`，做法與實驗相同，但結果可以忽略。

DACL 的指標是空值時代表任何人都有完整權限。套用之前要檢查 `present` 是 `true` 而且指標不是空值，否則回傳錯誤。

## 2. `install.rs`

1. `install_with` 在 `let app_id = …;` 之後、`cleanup_previous` 之前呼叫：

   ```rust
   // 0. 整台電腦範圍：讀取上次留下的標記和日誌之前，先確認資料夾只有系統管理員寫得進去（ADR-0016）。
   secure::secure_existing(env, &app_id).map_err(step("設定解除安裝資料夾的存取權限"))?;
   ```

2. `run_steps` 在第 1 步 `pending::write` 之前呼叫 `secure::create(ctx.env, &app_id)`，錯誤的步驟名稱同上。

第二個位置失敗時，走 `run_steps` 既有的失敗處理。請確認 `app_dir` 還沒建立時，既有的回滾不會因為找不到標記或日誌而出錯，並在回報中寫出看到的程式位置。`make_dirs` 和 `pending::write` 裡的 `create_dir_all`、`create_dir` 都不改，因為資料夾已經存在時它們會照原本的規則沿用。

## 不處理的情況

- 資料夾重新設定權限之前就已經被其他程式開啟的情況不處理。
- `Installer Cache` 底下別的程式的檔案不逐一處理。
- 不修改 `pending.rs`、`roots.rs`、`main.rs` 和解除安裝。

## 測試

測試使用 `TestEnv` 的暫存資料夾。描述元以目前使用者的 SID 建立，格式是 `O:<SID>D:P(A;OICI;FA;;;<SID>)(A;OICI;0x1200a9;;;BU)`。SID 字串由測試裡的輔助函式從行程權杖取得（`TokenUser` 和 `ConvertSidToStringSidW`）。

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `正式的描述元解析得出來` | `Descriptor::parse(SDDL)` | 成功 |
| `測試環境和目前使用者範圍不設定` | 對 `t.env` 和 `t.env_all_users` 呼叫 `create` 和 `secure_existing` | `applies` 都是 `false`，兩個函式都回傳 `Ok`，`data_dir` 沒有被建立 |
| `正式的整台電腦範圍要設定` | 把 `t.env_all_users` 複製一份，`reg_root` 改成 `Hklm`，只呼叫 `applies` | `true`。這個測試不呼叫其他函式 |
| `app_id_不合法_不動` | 把 `t.env_all_users` 複製一份，`reg_root` 改成 `Hklm`，以空字串和 `..\x` 呼叫 `create` 和 `secure_existing` | 都回傳 `InvalidInput`，`data_dir` 沒有被建立。App ID 的檢查要在啟用權限之前 |
| `不存在_create_建立兩層而且不繼承` | 上層存在，兩個資料夾都不存在 | 兩個資料夾都存在，讀回的 DACL 帶有保護旗標，而且項目與描述元相同 |
| `不存在_secure_existing_什麼都不建立` | 兩個資料夾都不存在 | 回傳 `Ok`，兩個資料夾仍然不存在 |
| `原本寬鬆的資料夾_重新設定` | 以一般方式建立兩個資料夾，並給 Everyone 完整權限 | `create_with` 成功，讀回的 DACL 沒有 Everyone |
| `擁有者不符_不採用` | `app_dir` 以一般方式建立，傳入擁有者是另一個 SID 的描述元來做第 5 步的檢查 | 回傳 `PermissionDenied`，`app_dir` 的 DACL 不變。一般權限無法把 `data_dir` 的擁有者設成別人，所以把第 5 步寫成可以單獨呼叫的私有函式 `check_owner(app_dir, sd)`，並直接測試它 |
| `資料夾是重新導向點_不動` | `app_dir` 是指到另一個資料夾的 junction。建立 junction 的方法照既有測試的輔助函式 | 回傳錯誤，目標資料夾的 DACL 不變 |
| `同名的是檔案_不動` | `data_dir` 是一個檔案 | 回傳錯誤 |
| `上層不存在_create_失敗` | `data_dir` 的上層不存在 | 回傳錯誤，沒有建立上層 |
| `設定後裡面的新檔案沿用權限` | `create_with` 之後在 `app_dir` 寫入一個檔案 | 檔案的 DACL 只有繼承來的項目，而且與描述元一致 |

`install.rs` 的既有測試全部不改，而且全部通過。

## 審查時會特別看的地方

- `applies` 不成立時，沒有呼叫任何會改變權限的函式。
- 先設定 `data_dir`，再檢查和設定 `app_dir`。
- 擁有者的檢查在改變 `app_dir` 之前。
- 每一個 `LocalFree` 只釋放一次，SID 和 ACL 的指標沒有在描述元釋放之後使用。
- 測試不會呼叫到 `applies` 成立時的設定流程。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要 commit。
- 不要執行安裝檔，不要用 runas 或任何會跳出權限確認視窗的方式啟動程式，不要帶 `--cleanup` 執行任何東西。
- 不要寫 HKLM、Program Files 或真正的 `%APPDATA%`、`%LOCALAPPDATA%`。
- 不要改上面列出以外的檔案。
- 不要加 `#[allow(...)]`。

## 回報時要逐項列出

- 改了哪些函式。
- 每個新測試的名稱和結果，以及四個指令的結果。
- 測試結束後，`%TEMP%` 底下有沒有留下 `DewTest-` 開頭的資料夾。
- 單子沒有寫到、自己判斷的地方。

## 實作時的調整

`secure::create` 的呼叫位置改在 `install_with`，位於最後一次取消檢查之後、建立 `Ctx` 之前，不放在 `run_steps`。呼叫失敗時，`install_with` 直接回傳錯誤，不進入 `roll_back`。原因是 `roll_back` 會讀取解除安裝資料夾裡的日誌並照著還原。如果 `secure::create` 因為資料夾的擁有者不符而失敗，回滾就會以系統管理員權限執行不可信的日誌。在新的呼叫位置，安裝程式還沒有寫入未完成標記和日誌，所以沒有東西需要還原。

設定 `data_dir` 的權限時，Windows 會把繼承項目傳到子資料夾，因此擁有者檢查之前，`app_dir` 的繼承項目可能已經改變。這個改變不影響檢查，因為檢查只讀取擁有者。
- 第一次檢查時 `data_dir` 還不存在的話，在讀取標記之前，別的程式仍有可能建立它。這個情況不處理，因為 `Common Files` 只有系統管理員能建立資料夾，一般權限的程式做不到。
