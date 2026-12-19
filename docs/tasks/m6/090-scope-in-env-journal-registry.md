# 090：環境、日誌和登錄表操作認得整台電腦的範圍

- 狀態：完成（commit 見 git log，訊息開頭為「feat(stub): 環境、日誌和登錄表操作認得整台電腦的範圍」）
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus
- 依賴：無
- 相關：ADR-0015 第 3、4、6 節，ADR-0006，CONTEXT.md 的「安裝範圍」「允許的根」「開始紀錄」

## 要做什麼

這張單讓程式的底層認得整台電腦的範圍，但不改變任何安裝流程的行為。做完之後，正式的安裝檔仍然只裝給目前使用者，因為還沒有任何地方建立整台電腦範圍的 `Env`。

具體來說，本單做四件事。

1. 日誌格式新增範圍值 `machine` 和登錄表的根 `HKLM`。
2. `Env` 新增整台電腦的範圍，並記錄這個環境的登錄表寫在哪一個根底下。
3. 登錄表的底層操作改為依照呼叫者指定的根開啟機碼，不再固定使用 `HKEY_CURRENT_USER`。
4. 允許的根只放行與環境相同的登錄表根。

測試環境無法寫入 `HKLM`，所以整台電腦範圍的測試環境仍把登錄表放在 `HKCU\Software\DewTest\<隨機名稱>` 底下，日誌裡記錄的根也是 `HKCU`。正式環境的整台電腦範圍才會使用 `HKLM`。因此「範圍」與「登錄表的根」是兩個獨立的欄位，不能用其中一個推出另一個。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/journal/mod.rs`
- `crates/stub/src/journal/tests.rs`
- `crates/stub/src/env.rs`
- `crates/stub/src/ops/registry.rs`
- `crates/stub/src/roots.rs`
- `crates/stub/src/roots/tests.rs`（若 roots 的測試放在別的檔名，就改那個檔案，並在回報中寫出檔名）
- `crates/stub/src/install.rs`
- `crates/stub/src/install/state.rs`
- `crates/stub/src/undo.rs`
- `crates/stub/src/main.rs`
- 上面這些模組底下既有的測試檔案，只能因為簽章改變而修改呼叫方式，不能改測試的斷言
- `docs/tasks/m6/090-scope-in-env-journal-registry.md`、`docs/tasks/README.md`（完成時改狀態）

## 1. 日誌格式（`journal/mod.rs`）

- `RunScope` 新增 `Machine`，序列化成 `"machine"`。文件注釋改為「安裝範圍：目前使用者或整台電腦（ADR-0006、ADR-0015）」。
- `RegRoot` 新增 `Hklm`，序列化成 `"HKLM"`。
- `SCHEMA` 不變，仍然是 1。理由是舊的日誌只會出現 `user` 和 `HKCU`，新程式讀得懂。新的日誌出現 `machine` 或 `HKLM` 時，只有新程式會讀到，因為解除安裝程式就是安裝檔自己的複本。
- 新增測試：
  - `run_scope_machine_序列化成_machine`：`RunScope::Machine` 經 `serde_json::to_string` 得到 `"\"machine\""`，反序列化回來相等。
  - `reg_root_hklm_序列化成_hklm`：`RegRoot::Hklm` 經 `serde_json::to_string` 得到 `"\"HKLM\""`，反序列化回來相等。
  - `讀得懂含_machine_和_hklm_的日誌`：寫一份日誌，開始紀錄的範圍是 `Machine`，內含一筆 `RegCreateKey { root: Hklm, .. }`，`commit` 後用 `journal::read` 讀回，`Run` 的內容與寫入的相同。測試只寫檔案，不碰登錄表。

## 2. 環境（`env.rs`）

- `Scope` 改為：

  ```rust
  pub enum Scope {
      CurrentUser,
      AllUsers,
  }
  ```

  刪掉原本「之後加 AllUsers」的注釋。

- `Env` 新增欄位 `pub reg_root: RegRoot`（`crate::journal::RegRoot`）。文件注釋寫「這個環境的登錄表寫在哪個根底下。正式環境的目前使用者是 HKCU，整台電腦是 HKLM。測試環境一律是 HKCU」。`uninstall_key_parent` 的注釋改為「解除安裝資訊的上層機碼，是 `reg_root` 底下的相對路徑」。

- 新增方法：

  ```rust
  impl Env {
      /// 日誌和未完成標記裡記的範圍。
      pub fn run_scope(&self) -> RunScope
  }
  ```

  `Scope::CurrentUser` 對應 `RunScope::User`，`Scope::AllUsers` 對應 `RunScope::Machine`。

- `Env::current_user()` 多設 `reg_root: RegRoot::Hkcu`，其他欄位不變。

- 新增 `pub fn all_users() -> io::Result<Env>`，內容如下表。資料夾一律以既有的 `known_folder` 取得，`Dew` 用 `PRODUCT_NAME`。

  | 欄位 | 值 |
  |---|---|
  | `scope` | `Scope::AllUsers` |
  | `reg_root` | `RegRoot::Hklm` |
  | `programs_dir` | `known_folder(&FOLDERID_ProgramFiles)?` |
  | `start_menu_dir` | `known_folder(&FOLDERID_CommonPrograms)?` |
  | `data_dir` | `known_folder(&FOLDERID_ProgramFilesCommon)?.join(PRODUCT_NAME)` |
  | `uninstall_key_parent` | `Software\Microsoft\Windows\CurrentVersion\Uninstall` |
  | `temp_dir` | `std::env::temp_dir()` |

  `temp_dir` 在整台電腦範圍不能用來執行系統管理員權限的程式（ADR-0015「影響」一節）。本單只填入這個值，並在欄位注釋加上一句「整台電腦範圍的自我刪除不能使用這個資料夾，見 ADR-0015」。本單不改自我刪除。

  `stub` 是 64 位元的程式，所以 `FOLDERID_ProgramFiles` 與 `FOLDERID_ProgramFilesCommon` 取得的是 64 位元的資料夾。本單不處理 32 位元的情況。

- `Env::for_test(root, reg_root)` 不變，只多設 `reg_root: RegRoot::Hkcu`。

- 新增 `pub fn for_test_all_users(root: &Path, reg_root: &str) -> Env`，代表測試環境裡的整台電腦範圍。它與 `for_test` 使用同一個暫存根目錄和同一個測試機碼，但放在 `Machine` 子資料夾和子機碼底下，讓兩種範圍可以同時存在於一個測試裡：

  | 欄位 | 值 |
  |---|---|
  | `scope` | `Scope::AllUsers` |
  | `reg_root` | `RegRoot::Hkcu` |
  | `programs_dir` | `root\Machine\Programs` |
  | `start_menu_dir` | `root\Machine\StartMenu\Programs` |
  | `data_dir` | `root\Machine\Data\<PRODUCT_NAME>` |
  | `uninstall_key_parent` | `<reg_root>\Machine\Uninstall` |
  | `temp_dir` | `root\Machine\Temp` |

- `testing::TestEnv` 新增欄位 `pub env_all_users: Env`，由 `for_test_all_users(&root, &reg_root)` 建立。`TestEnv::new` 用原本建立 `Uninstall` 機碼的同一段做法，把 `env_all_users.uninstall_key_parent` 也建好。兩段可以收成一個私有函式 `create_test_key(sub: &str)`，函式開頭先 `assert!` 機碼在 `TEST_REG_PREFIX` 底下。`Drop` 不用改，因為整個測試機碼和暫存根目錄本來就會一起刪掉。

- 新增測試：
  - `all_users_資料夾是絕對路徑而且上層存在`：比照既有的 `current_user_三個資料夾是絕對路徑而且上層存在`。`programs_dir` 和 `start_menu_dir` 要存在。`data_dir` 的上層（`Common Files`）要存在。另外斷言 `reg_root == RegRoot::Hklm`、`scope == Scope::AllUsers`、`run_scope() == RunScope::Machine`。這個測試只讀路徑，不建立任何東西。
  - `test_env_兩種範圍的位置不重疊`：`TestEnv::new()` 之後，`env` 與 `env_all_users` 的 `programs_dir`、`start_menu_dir`、`data_dir`、`uninstall_key_parent` 兩兩不同，而且彼此都不是對方的上層。兩個 `uninstall_key_parent` 都已經存在（用既有的 `hkcu_key_exists`）。

## 3. 登錄表操作（`ops/registry.rs`）

- 新增私有函式 `fn hive(root: RegRoot) -> HKEY`，`Hkcu` 對應 `HKEY_CURRENT_USER`，`Hklm` 對應 `HKEY_LOCAL_MACHINE`。
- 下列每一個函式的第一個參數改為 `root: RegRoot`，內部把原本寫死的 `HKEY_CURRENT_USER` 換成 `hive(root)`。`KEY_WOW64_64KEY` 照舊保留。其他行為完全不變。
  - `pub(crate) fn open(root: RegRoot, key: &str, access: REG_SAM_FLAGS)`
  - `pub fn key_exists(root: RegRoot, key: &str)`
  - `pub fn read_value(root: RegRoot, key: &str, name: &str)`
  - `pub fn restore_value(root: RegRoot, key: &str, name: &str, prev: Option<&RegValue>)`
  - `pub fn delete_key_if_empty(root: RegRoot, key: &str)`
  - `pub fn ensure_parent_key(root: RegRoot, key: &str)`
  - 私有的 `create_key(root: RegRoot, key: &str)`
  - 這個檔案裡其他直接使用 `HKEY_CURRENT_USER` 的私有函式也照同樣方式改。改完之後，這個檔案的非測試程式不應該再出現 `HKEY_CURRENT_USER`，只有 `hive` 裡出現一次。
- `RegistryWriter::new` 改為 `pub fn new(recorder: &'a mut Recorder<'j, 'r>, root: RegRoot) -> Self`，並把 `root` 存成欄位。`ensure_key` 和 `set_value` 記進日誌的 `root` 改用這個欄位，開機碼和建機碼也用這個欄位。
- `delete_key_if_empty` 旁邊既有的 `// SAFETY:` 注釋改為「刪的是 `root` 底下這一個機碼」，其餘說明保留。

## 4. 允許的根（`roots.rs`）

- `AllowedRoots` 新增欄位 `reg_root: RegRoot`，`for_run` 從 `env.reg_root` 取得。
- `check_key(&self, root: &str, key: &str)` 的判斷改為：`root` 必須等於 `reg_root_name(self.reg_root)`，不相等就回傳 `Rule::BadRegRoot`。比較時區分大小寫，因為日誌裡的根一律由程式寫成大寫。其餘判斷不變。
- `reg_root_name` 新增 `RegRoot::Hklm => "HKLM"`。
- `Rule::BadRegRoot` 的說明文字改為「登錄表的根與安裝範圍不符」。
- `check_key` 的文件注釋改為「登錄表：`root` 要與環境的根相同，`key` 要等於或在 `uninstall_key_parent\<App ID>` 底下」。
- 新增測試：
  - `hkcu_的環境拒絕_hklm`：用 `Env::for_test` 建立的 `AllowedRoots`，`check_key("HKLM", <合法的解除安裝資訊機碼>)` 回傳 `BadRegRoot`。
  - `hklm_的環境拒絕_hkcu`：用一個 `reg_root` 是 `Hklm` 的 `Env` 建立 `AllowedRoots`，`check_key("HKCU", <合法的機碼>)` 回傳 `BadRegRoot`，`check_key("HKLM", <合法的機碼>)` 通過。這個 `Env` 用 `Env::for_test` 建立後把 `reg_root` 改成 `Hklm` 即可。測試只檢查規則，不開任何機碼。
  - `整台電腦的測試環境建得出允許的根`：用 `TestEnv` 的 `env_all_users` 和其底下的安裝目錄（例如 `env_all_users.programs_dir.join("TestApp")`）呼叫 `for_run`，回傳成功，而且 `check_in_install_dir` 放行安裝目錄底下的檔案，`check_key("HKCU", <env_all_users 的解除安裝資訊機碼>)` 通過，`check_key("HKCU", <env 的解除安裝資訊機碼>)` 回傳 `KeyOutsideRoots`。

## 5. 呼叫的地方

- `install.rs`：
  - `begin_info` 與 `marker_for` 的 `scope: RunScope::User` 改為 `scope: ctx.env.run_scope()`。若 `ctx` 取不到 `env`，就照 `ctx` 現有的欄位取得，並在回報中寫出用了哪個欄位。
  - `RegistryWriter::new(...)` 傳入 `ctx.env.reg_root`。
  - `registry::ensure_parent_key(&ctx.env.uninstall_key_parent)` 改為傳入 `ctx.env.reg_root`。
  - 第 1939 行附近以 `HKEY_CURRENT_USER` 建立測試機碼的程式碼屬於 `--test-env` 的準備步驟，維持 `HKEY_CURRENT_USER` 不變。
- `install/state.rs`：`registry::key_exists` 與 `registry::read_value` 傳入呼叫端環境的 `reg_root`。這個檔案目前若沒有 `Env` 可用，就把 `reg_root: RegRoot` 加成函式參數，由呼叫端傳入，並在回報中列出改了哪些簽章。本單不新增「兩種範圍都查」的判斷，那是之後的單子。
- `undo.rs`：`Op::RegSetValue { root, key, name, prev }` 與 `Op::RegCreateKey { root, key }` 把日誌裡的 `root` 傳給 `restore_value` 與 `delete_key_if_empty`。在呼叫之前，既有的允許的根檢查已經確認 `root` 與環境相同，這個順序不能改變。
- `main.rs`：第 1587、1594 行附近的 `RegRoot::Hkcu` 是測試資料，不用改。若編譯器要求處理 `RegRoot` 或 `RunScope` 的新值（例如 `match` 必須涵蓋所有情況），就加上新值的分支，並在回報中列出位置和處理方式。

## 每一種情況的處理方式

| 情況 | 結果 |
|---|---|
| 日誌裡是 `user`、`HKCU`，環境是目前使用者 | 與現在相同 |
| 日誌裡出現 `HKLM`，環境的 `reg_root` 是 `Hkcu` | 允許的根以 `BadRegRoot` 拒絕這一項，還原報告記為拒絕 |
| 日誌裡出現 `HKCU`，環境的 `reg_root` 是 `Hklm` | 同上，以 `BadRegRoot` 拒絕 |
| 日誌裡出現不認得的根，例如 `HKCR` | 與現在相同，讀日誌時就是讀取錯誤 |
| 日誌裡的範圍是 `machine` | 本單只需要讀得懂。用哪一個 `Env` 還原，由之後的單子決定 |

## 做完長什麼樣子

- 三個自動檢查都通過。
- `crates/stub/src/ops/registry.rs` 的非測試程式只在 `hive` 裡出現 `HKEY_CURRENT_USER` 一次。
- 既有的測試全部通過，而且斷言沒有被修改。
- 上面列出的新測試都存在，名稱可以略有不同，但要在回報中對照列出。
- 正式的安裝檔行為沒有改變。沒有任何非測試程式呼叫 `Env::all_users()`。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要在任何測試或程式中寫入或開啟 `HKLM` 底下的機碼。`all_users_資料夾是絕對路徑而且上層存在` 只讀資料夾路徑。
- 不要以系統管理員權限執行任何東西，也不要觸發權限確認視窗。
- 不要讓正式的安裝流程使用 `Env::all_users()`，也不要新增命令列參數。
- 不要改自我刪除、未完成標記的存放位置、安裝畫面。
- 不要升 `journal::SCHEMA`，也不要改負載格式。

## 審查時會特別檢查的地方

- `undo.rs` 的還原路徑中，允許的根檢查仍然在 `restore_value`、`delete_key_if_empty` 之前執行，而且傳進去的 `root` 就是剛剛檢查過的那一個。
- `RegistryWriter` 記進日誌的根與實際開啟機碼的根是同一個欄位，不會出現記 `HKCU` 卻寫 `HKLM` 的情況。
- `check_key` 不會因為大小寫、空字串或其他寫法放行與環境不同的根。
- `TestEnv` 新增的機碼建立在 `TEST_REG_PREFIX` 底下，而且 `Drop` 會一起刪掉。
- 沒有任何 `HKEY_LOCAL_MACHINE` 出現在 `hive` 以外的地方。

## 回報時要逐項列出

- 單子沒有寫到、需要自行判斷的每一個地方，以及做了什麼決定。
- 因為簽章改變而修改的每一個呼叫處（檔案和函式名稱）。
- 新測試的實際名稱。
