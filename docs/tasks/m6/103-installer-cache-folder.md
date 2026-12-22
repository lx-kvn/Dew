# 103：本程式自己的資料夾改名為「Installer Cache」，每個程式各有一個資料夾

- 狀態：完成（commit 訊息開頭為「feat(stub)!: 本程式自己的資料夾改名為 Installer Cache」）
- 危險區：是（`roots.rs`、`pending.rs`、`install.rs`、`install/rewind.rs`、`uninstall.rs`、`self_delete.rs`）
- 建議模型：Sonnet
- 審查：Opus
- 依賴：102
- 相關：ADR-0016、ADR-0009、ADR-0007、ADR-0015。`CONTEXT.md` 的「本程式自己的資料夾」「解除安裝資料夾」「未完成標記」「允許的根」

## 要做什麼

照 ADR-0016 修改四件事。

1. 本程式自己的資料夾（`Env::data_dir`）的名稱從 `Dew` 改為 `Installer Cache`。
2. 解除安裝資料夾從 `<data_dir>\Uninstall\<App ID>` 改為 `<data_dir>\<App ID>`，`Uninstall` 這一層取消。
3. 未完成標記從 `<data_dir>\pending\<App ID>.json` 改為 `<data_dir>\<App ID>\pending.json`。
4. 解除安裝程式在 `%TEMP%` 底下的資料夾名稱從 `Dew-<32 個小寫十六進位字元>` 改為 `Uninstall-<32 個小寫十六進位字元>`。

第 3 點會讓解除安裝資料夾在收尾時多一個檔案，所以每一條「刪除解除安裝資料夾」的路徑都要先刪除未完成標記。下面「收尾順序」一節列出每一條路徑。

本專案尚未公開，不需要讀取或搬移舊位置的資料。

## 要改的檔案（不在這裡的不要碰）

- `crates/ui/src/product.rs`
- `crates/stub/src/env.rs`
- `crates/stub/src/roots.rs`、`crates/stub/src/roots/tests.rs`
- `crates/stub/src/pending.rs`
- `crates/stub/src/install.rs`、`crates/stub/src/install/rewind.rs`、`crates/stub/src/install/tests.rs`，以及 `crates/stub/src/install/` 底下其他只因路徑改變而要修改的測試檔
- `crates/stub/src/uninstall.rs`、`crates/stub/src/uninstall/tests.rs`
- `crates/stub/src/self_delete.rs`、`crates/stub/src/self_delete/tests.rs`
- `crates/stub/tests/roundtrip.rs`，以及 `crates/stub/tests/` 底下其他只因路徑改變而要修改的測試檔
- 本任務單和 `docs/tasks/README.md`

## 新增的常數和函式

### `crates/ui/src/product.rs`

```rust
/// 本程式自己的資料夾名稱（ADR-0016）。不帶產品名稱，避免使用者以為多裝了一個程式。
pub const DATA_DIR_NAME: &str = "Installer Cache";

/// 解除安裝程式在 `%TEMP%` 底下的資料夾名稱開頭（ADR-0016 第 6 點），後面接 32 個小寫十六進位字元。
pub const UNINSTALL_COPY_PREFIX: &str = "Uninstall-";
```

`PRODUCT_NAME` 和 `BACKUP_PREFIX` 不改。`PRODUCT_NAME` 的注釋「資料夾、標記檔位置都用它」要改成說明它用在哪裡：管道名稱、視窗類別名稱、訊息框標題和測試資料夾名稱。

### `crates/stub/src/pending.rs`

```rust
/// 標記檔在解除安裝資料夾裡的檔名（ADR-0016 第 3 點）。
pub const FILE_NAME: &str = "pending.json";

/// 刪除 `uninstall_dir` 直接底下的標記檔。檔案不存在時回傳 `Ok(())`。
pub fn remove_in(uninstall_dir: &Path) -> io::Result<()>
```

- `marker_path(env, app_id)` 仍然先檢查 App ID 只有英數字，再回傳 `roots::uninstall_dir(env, app_id).join(FILE_NAME)`。
- `remove(env, app_id)` 改為先呼叫 `marker_path` 檢查 App ID，再刪除那個檔案。行為不變，檔案不存在時回傳 `Ok(())`。`remove_in` 和 `remove` 共用同一段刪除的程式。
- `write` 原本以 `create_dir_all` 建立標記的上層資料夾。現在上層資料夾就是解除安裝資料夾，所以 `write` 會在安裝一開始建立解除安裝資料夾。這符合 ADR-0009 第 4 點「`<App ID>` 這一層在日誌開始之前建立，不記日誌」，不需要另外處理。
- 寫入暫存檔再以 `MoveFileExW` 換上的做法不變。暫存檔的檔名請保持在同一個資料夾裡。若暫存檔的檔名目前是由 `<App ID>.json` 衍生而來，改為由 `pending.json` 衍生，並在回報中寫出新的檔名。
- 模組開頭的注釋改成新的位置。

### `crates/stub/src/roots.rs`

- 刪除 `UNINSTALL_DIR_NAME`。
- `uninstall_dir(env, app_id)` 改為回傳 `env.data_dir.join(app_id)`。
- `AllowedRoots::for_run` 裡檢查 App ID 層數的條件從 `uninstall.len() != data.len() + 2` 改為 `uninstall.len() != data.len() + 1`，旁邊的注釋改為「剛好多一層（App ID）」。
- 解除安裝資料夾的規則不變。它直接底下的檔案都放行，子資料夾、它本身和它以外的位置都不放行。
- 注釋裡的 `<data_dir>\Uninstall\<App ID>` 都改為 `<data_dir>\<App ID>`，並注明 ADR-0016。

### `crates/stub/src/env.rs`

- `current_user`、`all_users`、`for_test`、`for_test_all_users` 四個函式的 `data_dir` 都改用 `DATA_DIR_NAME`，`PRODUCT_NAME` 只留在 `TestEnv` 的暫存資料夾名稱。
- `data_dir` 欄位的注釋改為 `%LOCALAPPDATA%\Installer Cache`。
- 測試裡「data_dir 是 LocalAppData\Dew」和「data_dir 是 Common Files\Dew」兩段注釋改為新的名稱。若這兩個測試沒有檢查資料夾名稱，請各加一行 `assert_eq!(env.data_dir.file_name(), Some(OsStr::new(DATA_DIR_NAME)))`。

### `crates/stub/src/self_delete.rs`

- `is_copy_dir_name` 改為比對 `UNINSTALL_COPY_PREFIX`，後面仍然要剛好是 32 個小寫十六進位字元。
- `hand_off` 建立的資料夾名稱改為 `format!("{UNINSTALL_COPY_PREFIX}{hex}")`。
- `sweep` 和 `sweep_one` 的其他規則不變。`sweep_one` 仍然只刪除空的資料夾，或裡面只有一個 `uninstall.exe` 的資料夾，有其他東西就留著。
- 模組開頭和 `is_handed_off_copy` 的注釋改為新的名稱。
- 不再用到 `PRODUCT_NAME` 的話，刪除那行 `use`。

## 收尾順序

以下每一條路徑都要照寫好的順序執行。審查時會逐條檢查。

### 1. `install/rewind.rs` 的 `Target::Whole`

原本的順序是「還原、刪除日誌、刪除安裝目錄、刪除解除安裝資料夾」，呼叫的人之後再刪除未完成標記。

改為「還原、刪除日誌、刪除安裝目錄、刪除未完成標記、刪除解除安裝資料夾」。

- 刪除未完成標記以 `pending::remove_in(&roots.uninstall_dir())` 執行。
- `Stop` 新增 `RemoveMarker(io::Error)`，注釋寫「刪未完成標記失敗」。刪除失敗時回傳 `Failed { report, stop: Stop::RemoveMarker(e) }`，不再刪除解除安裝資料夾。
- `Target::Last` 不刪除未完成標記，維持原狀。

呼叫 `rewind` 的地方要處理新的 `Stop::RemoveMarker`，對應方式如下。

| 呼叫的地方 | `Stop::RemoveMarker(e)` 的處理 |
|---|---|
| `install.rs` 安裝失敗的回滾（`Target::Whole`，約第 1712 行） | `Some(format!("刪未完成標記失敗：{e}"))`，與後面原本的 `pending::remove` 失敗時一樣 |
| `install.rs` 安裝失敗的回滾（`Target::Last`，約第 1790 行） | 放進 `unreachable!("Last 只還原和寫 abort")` 那一組 |
| `cleanup_previous` 的 `Target::Last` | 放進 `unreachable!("Last 只還原和寫 abort")` 那一組 |
| `cleanup_previous` 的 `Target::Whole` | `step("刪未完成標記")(e)` |

兩個 `Target::Whole` 的呼叫的人在 `rewind` 成功後原本都會呼叫 `pending::remove`。這兩處保留不動。標記已經刪除，所以這次呼叫會因為檔案不存在而直接回傳成功。

### 2. `install.rs` 的 `cleanup_previous` 裡的 `drop_marker`

原本的順序是「刪除解除安裝資料夾、刪除未完成標記」。改為「刪除未完成標記、刪除解除安裝資料夾」。

```rust
let drop_marker = || {
    pending::remove(env, app_id).map_err(step("刪未完成標記"))?;
    rewind::drop_uninstall_dir(&roots).map_err(|n| step_msg("收拾上次的解除安裝資料夾", n))
};
```

注釋「解除安裝資料夾（空了才刪）和標記，最後一起收」改為「先刪標記，解除安裝資料夾空了才刪。標記在解除安裝資料夾裡，所以順序不能對調」。

`drop_marker` 用在「日誌不存在」和「日誌裡沒有完整的紀錄」兩條路徑，兩條都不用再改。

### 3. `install.rs` 中其他刪除未完成標記的地方

下列路徑不刪除解除安裝資料夾，因為裡面還有 `uninstall.exe`。這些地方的程式不改。

- 安裝成功的最後一步（約第 973 行）。
- 安裝失敗、以 `Target::Last` 回滾之後（約第 1799 行）。
- `cleanup_previous` 中「上次其實已經做完」和「升級已經完成，接著做收尾」兩條路徑。
- `cleanup_previous` 中以 `Target::Last` 還原之後。

### 4. `uninstall.rs` 的收尾（第 6 步）

原本的順序是「刪除日誌、刪除安裝目錄、刪除解除安裝資料夾」。改為「刪除日誌、刪除安裝目錄、刪除未完成標記、刪除解除安裝資料夾」。

- `installed()` 遇到沒有 commit 的段會擋下來。所以能走到這一步時，標記只可能來自兩種情況。第一種是安裝已經 commit，只是沒來得及刪除標記。第二種是升級剛寫完標記，還沒寫入新一段的開始紀錄就停了。兩種情況下解除安裝都會拆掉全部的東西，標記已經沒有用處。
- 刪除未完成標記以 `pending::remove_in(&roots.uninstall_dir())` 執行。失敗時回傳 `UninstallError::Cleanup(format!("刪未完成標記失敗：{e}"))`，不再刪除解除安裝資料夾。
- 第 6 步開頭的注釋改成新的順序。

### 5. 當掉時留下的狀態

下表是新的順序在每一個位置當掉時留下的狀態。實作不需要為這些狀態另外寫程式，但測試要涵蓋表中標示的兩項。

| 當掉的位置 | 留下的東西 | 下次開啟安裝檔時 |
|---|---|---|
| 刪除日誌之後、刪除未完成標記之前 | 解除安裝資料夾裡只有 `pending.json` | `cleanup_previous` 走「日誌不存在」的路徑，刪除標記和資料夾 |
| 刪除未完成標記之後、刪除解除安裝資料夾之前 | 空的解除安裝資料夾 | `check` 當成沒有安裝過，安裝時沿用這個資料夾（要測試） |
| `pending::write` 建立了資料夾，但標記還沒寫入 | 空的解除安裝資料夾，或裡面只有標記的暫存檔 | 空的資料夾同上一列。有暫存檔的情況維持原本的處理方式，請在回報中寫出原本怎麼處理 |

## 要修改的測試

- 只因為路徑改變而要修改的測試，直接修改，不用回報。例如 `Data\Dew\Uninstall\<App ID>` 改為 `Data\Installer Cache\<App ID>`，`Dew-` 改為 `Uninstall-`。
- 預期結果因為其他原因改變的測試，要停下來回報，不要自行修改預期結果。
- `install/tests.rs` 的 `walk` 原本把 `Data`、`Data\Dew`、`Data\Dew\Uninstall` 當成本程式自己的資料夾，並跳過 `Data\Dew\pending`。改為把 `Data` 和 `Data\Installer Cache` 當成本程式自己的資料夾，並跳過檔名是 `pending.json`、而且直接位於 `Data\Installer Cache\<任一資料夾>` 底下的檔案。未完成標記仍然由各測試另外檢查。`for_test_all_users` 的 `Machine\Data\Installer Cache` 若也經過 `walk`，以相同的規則處理。
- `roots/tests.rs` 中「本程式自己的資料夾裡別的東西」那幾個案例改為下列四個。
  - `{LOCAL}\Data\Installer Cache\x.exe` 的結果是 `Rule::OutsideRoots`。
  - `{LOCAL}\Data\Installer Cache\{其他 App ID}\uninstall.exe` 的結果是 `Rule::OutsideRoots`。
  - `{ud}\pending.json` 的結果是放行，因為它是解除安裝資料夾直接底下的檔案（ADR-0016 的「影響」一節）。
  - 原本 `{LOCAL}\Data\Dew\pending\{APP}.json` 的案例刪除。
- `roots/tests.rs` 第 528 行附近對 `Data\Dew\Uninstall` 呼叫 `check_is_uninstall_dir` 的案例，改為對 `Data\Installer Cache` 呼叫，預期結果不變。

## 新增的測試

| 檔案 | 測試名稱 | 情境 | 預期 |
|---|---|---|---|
| `roots/tests.rs` | `解除安裝資料夾_在本程式自己的資料夾直接底下` | `uninstall_dir(&env, APP)` | 等於 `env.data_dir.join(APP)` |
| `pending.rs` 的測試 | `標記_放在解除安裝資料夾裡` | `marker_path(&env, APP)` | 等於 `uninstall_dir(&env, APP).join("pending.json")` |
| `pending.rs` 的測試 | `remove_in_檔案不在也算成功` | 對一個不存在 `pending.json` 的資料夾呼叫 `remove_in` | 回傳 `Ok(())` |
| `install/tests.rs` | `回滾_解除安裝資料夾和標記都刪掉` | 用 `install_with` 在寫完檔案之後故意失敗（不是當掉），讓它走 `Target::Whole` 回滾 | 回傳 `RolledBack`，`uninstall_dir` 不存在，`pending::exists` 是 `false` |
| `install/tests.rs` | `只剩標記_下次安裝收乾淨` | 手動建立解除安裝資料夾並以 `pending::write` 寫入標記，不建立日誌 | 接著正常安裝成功，安裝後解除安裝資料夾裡沒有 `pending.json` |
| `install/tests.rs` | `空的解除安裝資料夾_當成沒裝過` | 手動建立空的 `uninstall_dir`，不寫標記，不寫登錄表 | `check` 的 `installed` 是 `None`，`previous_unfinished` 和 `uninstall_unfinished` 都是 `false`。接著正常安裝成功 |
| `uninstall/tests.rs` | `解除安裝_有已完成安裝留下的標記_一起刪掉` | 正常安裝後，以 `pending::write` 補寫一個標記，模擬安裝 commit 後沒來得及刪除標記，然後解除安裝 | 解除安裝成功，`uninstall_dir` 不存在 |
| `self_delete/tests.rs` | 修改現有的名稱測試 | `Uninstall-<32 hex>` 合格，`Dew-<32 hex>` 不合格，其餘不合格的案例照原本的規則改用新開頭 | 照現有測試的寫法 |

`install/tests.rs` 的「故意失敗」請使用現有的 `Hooks` 失敗點，例如 `fail_point`，不要新增失敗點。若現有的失敗點都走不到 `Target::Whole`，停下來回報。

## 做完長什麼樣子

- 程式碼裡找不到 `UNINSTALL_DIR_NAME`，也找不到 `join("pending")`。
- `grep -rn 'Data\\\\Dew\|"Dew-\|Dew-{' crates` 沒有結果。管道名稱 `\\.\pipe\Dew-` 的測試除外。
- 每一條會刪除解除安裝資料夾的路徑，都先刪除未完成標記。
- 新增的七個測試都通過，原有的測試全部通過。
- 測試跑完後，`HKCU\Software\DewTest` 底下沒有新的機碼，`%TEMP%` 底下沒有新的 `DewTest-` 資料夾。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要讀取、搬移或刪除舊位置 `%LOCALAPPDATA%\Dew` 或 `Common Files\Dew`。不要寫遷移的程式。
- 不要修改管道名稱、視窗類別名稱和 `BACKUP_PREFIX`。
- 不要修改允許的根對解除安裝資料夾的規則，只修改層數。
- 不要修改負載格式、日誌格式和未完成標記的內容格式。
- 不要做任務單 097 的內容，例如暫存資料夾 `Trash` 和存取權限的設定。
- 不要執行任何安裝檔，不要使用 runas，不要觸發權限確認視窗，不要執行 `--cleanup`，不要寫入 HKLM 或 Program Files。測試一律透過 `--test-env` 或 `Env::for_test`。
- 不要加 `#[allow(...)]`。

## 回報時要列出的事

- 標記暫存檔的檔名有沒有改，改成什麼。
- 「`pending::write` 建立了資料夾，但標記還沒寫入」時原本怎麼處理。
- 修改了哪些測試的預期結果。只改路徑的不用列。
- 單子沒有寫到、自行判斷的每一個地方。

## 實作時的調整

- `make_dirs` 原本只接受空的解除安裝資料夾。未完成標記搬進這個資料夾之後，第 1 步寫入標記時就會建立資料夾並放入 `pending.json`，所以每一次安裝都會失敗。實作改為資料夾裡只有 `pending.json` 時也可以沿用，有其他檔案時仍然擋下。這一項單子沒有寫到，Opus 審查後同意。
- 標記暫存檔的檔名從 `<App ID>.json.tmp` 改為 `pending.json.tmp`。
- 五個「標記有問題時不動任何東西」的測試，原本在寫入標記之前記錄環境的樣子。標記所在的資料夾現在會出現在記錄裡，所以這五個測試改為寫入標記之後才記錄。預期結果沒有改變。
- `install/tests.rs` 的 `walk` 也跳過整台電腦測試環境 `Machine\Data\Installer Cache` 底下的標記。
- 四個檢查都通過。stub 的測試是 426 個加上整合測試 61 個，跑完後沒有留下測試機碼和暫存資料夾。

