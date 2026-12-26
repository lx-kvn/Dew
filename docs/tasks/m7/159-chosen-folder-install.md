# 159：開放 `/dir` 並移除空的上層資料夾

- 狀態：完成（commit `feat(stub): 無訊息安裝可以指定安裝資料夾`）
- 危險區：是。這張單會在自訂的位置安裝，並在還原和解除安裝時刪除資料夾
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：158
- 相關：ADR-0019 第 5 節、ADR-0002、ADR-0007、[Issue 2](https://github.com/lx-kvn/Dew/issues/2)

## 要做什麼

第一次無訊息安裝可以用 `/dir` 指定安裝資料夾。Dew 建立的上層資料夾寫入日誌，還原和解除安裝時，如果它是空的就刪除。

## 要改的檔案

- `crates/stub/src/journal/mod.rs`，只修改 `RunBegin`
- `crates/stub/src/undo.rs`，新增 `remove_parents_if_ours`
- `crates/stub/src/install.rs`、`crates/stub/src/install/place.rs`、`crates/stub/src/install/rewind.rs`、`crates/stub/src/uninstall.rs`
- `crates/stub/src/silent/install.rs`
- `crates/stub/src/main.rs`，只補上新的錯誤種類，並更新開頭的說明
- 以上檔案的測試，以及 `crates/stub/tests/silent_install.rs`
- 其他建立 `RunBegin` 的測試，只補上新的欄位

## 1. 日誌

`RunBegin` 新增 `pub parents_created: u32`，加上 `#[serde(default, skip_serializing_if = "...")]`。值是 0 時不寫入，所以現有安裝的日誌內容完全不變。舊的日誌沒有這個欄位時讀成 0。

它記錄 Dew 在安裝資料夾上面建立了幾層。日誌不記錄這些資料夾的路徑，路徑一律由允許的根裡的安裝資料夾往上推算。

## 2. 移除：`undo.rs`

```rust
/// 安裝資料夾移除之後呼叫。刪除 Dew 建立而且已經清空的上層資料夾，由下往上，最多 `begin.parents_created` 層。
/// 傳回沒有刪除而且不是正常情況的資料夾。
pub fn remove_parents_if_ours(begin: &RunBegin, roots: &AllowedRoots) -> Vec<PathBuf>;
```

- `begin.scope` 不是 `Machine`，或 `begin.install_dir_created` 是 `false` 時，不做任何事。
- 從 `roots.install_dir()` 的上一層開始。到達磁碟機根目錄時停止，不論 `parents_created` 是多少。
- 每一層呼叫 `delete_empty_dir`。它會確認不是重新導向點，而且實際位置相同，並且只刪除空的資料夾。
- 結果是 `Done` 或 `Skipped(NotFound)` 時繼續往上。
- 結果是 `Kept` 時停止。其他 App 可能也安裝在這裡，所以這是正常情況，不放入傳回值。
- 其他結果時停止，並把這一層放入傳回值。

`rewind` 的 `Target::Whole` 在 `remove_install_dir_if_ours` 成功之後呼叫它。安裝資料夾的結果是 `Kept` 時不呼叫。`Target::Last` 不呼叫。上層資料夾沒有刪除時不讓還原失敗，因為 App 的內容已經清除。

`uninstall.rs` 在相同的位置呼叫，使用第一段的 `begin`。傳回值放入 `kept_dirs`，解除安裝仍然算成功。

## 3. 安裝核心：`install.rs`

新增下列函式，參數和 `install_watched` 相同。`install_watched` 的行為不改變。

```rust
/// 安裝到使用者指定的資料夾（ADR-0019 第 5 節）。已經安裝時和 `install_watched` 相同。
pub fn install_chosen(env: &Env, exe: &Path, install_dir: &Path, progress: &mut dyn FnMut(Progress), cancel: &AtomicBool) -> Result<InstallReport, InstallError>;
```

- `install_with` 增加參數，用來分辨是不是指定的資料夾。`Ctx` 增加 `place: Option<Place>`，`Made` 增加 `parents: u32`。
- `InstallError` 新增 `Place(PlaceError)`，`Display` 使用 `PlaceError` 的內容。
- 第一次安裝而且是指定的資料夾時，在第 3 步的檢查之後、寫入未完成標記之前呼叫 `place::check`。失敗時傳回 `InstallError::Place`，這時還沒有寫入任何東西。
- 同一個位置另外檢查 PATH。這個 App 會加入 PATH，而安裝資料夾或它的子資料夾不符合 `payload::path_dir_is_safe` 時，傳回 `InstallError::Roots`，規則是 `BadChar`。不提早檢查的話，錯誤會在安裝的最後一步才發生。
- `make_dirs` 在 `ctx.place` 是 `Some` 時，以 `place::create` 取代原本建立安裝資料夾的程式，並把 `Made` 的 `parents` 和 `created_dir` 傳進去。安裝資料夾建立之後才失敗時，由 `roll_back` 還原。
- `place::create` 在安裝資料夾建立之前失敗時，自己刪除這一次建立的上層資料夾，再傳回原本的錯誤。`roll_back` 從安裝資料夾往上推算，只建立一部分時無法對應到正確的資料夾，而 `place::create` 知道每一個路徑。它只處理 `place.missing` 中確定由這一次呼叫建立的前幾項，由下往上以 `delete_empty_dir` 刪除，每刪除一層就把 `parents` 減 1，遇到第一個沒有刪除的就停止。這一項在審查時補上。
- `begin_info` 把 `Made` 的 `parents` 填入 `parents_created`。
- 升級時安裝資料夾已被刪除，而且範圍是所有使用者、上一層不是 `env.programs_dir` 時，也在寫入未完成標記之前呼叫 `place::check`。有不存在的上層時傳回 `ParentMissing`，和目前的限制相同。`recreate_install_dir` 改用 `place::create`。`Place` 需要增加方法讓呼叫的人知道有沒有不存在的上層。

安裝在建立資料夾之後、寫入日誌之前中斷時，資料夾會留下來。再執行一次時，`place::check` 會接受這些空的資料夾，但是 `parents_created` 會是 0，所以之後解除安裝不會刪除上層資料夾。這是可以接受的情況，寫在注釋裡。

## 4. 無訊息安裝：`silent/install.rs`

第一次安裝而且有 `/dir` 時：

- 以 `path_key` 比較。和 `Check::install_dir` 相同時，當成沒有 `/dir`，使用原本的流程，包含 `conflict` 的檢查。
- 不同時，不看 `Check::conflict`，因為它只代表預設位置。呼叫 `install_chosen`。
- 位置和資料夾是否為空都由安裝核心檢查，這裡不重複。第一次安裝沒有需要結束的程式，所以不會先結束程式才發現位置不能使用。

記錄檔的 `Folder:` 寫入實際使用的資料夾。

`code_of` 新增 `Place`。`asked_dir` 是 `true` 時為 `BadDir`，否則為 `Failed`。`asked_dir` 是 `true` 時，`DirNotEmpty` 仍然是 `FolderTaken`。

`log_error` 依照 `PlaceError` 的種類寫入英文，並寫出是哪一個資料夾：

- `The folder must be on a local fixed drive.`
- `The drive does not support file permissions, which are required to install for all users.`
- `The parent folder does not exist: <路徑>`
- `Not a regular folder: <路徑>`
- `Standard users can change or replace this folder: <路徑>. Choose a parent folder that does not exist yet, or one that only administrators can change.`
- `The folder cannot be used: <路徑> (os error N)`

## 測試

`journal`：`parents_created` 是 0 時，寫入的內容和目前完全相同。是 2 時可以寫入再讀回。沒有這個欄位的日誌讀成 0。

`undo`：

- 建立兩層而且都是空的，全部刪除，再上一層仍然存在。
- 其中一層含有檔案，停止，那個檔案和更上層都沒有改變，傳回值是空的。
- `parents_created` 是很大的數字，只刪除空的資料夾，不處理磁碟機根目錄，也不會進入無窮迴圈。測試在暫存資料夾放一個檔案，讓移除停在暫存資料夾裡。
- 範圍是目前使用者，或 `install_dir_created` 是 `false`，不刪除任何東西。
- 上層是 junction 時停止，目標沒有改變。

`install/tests.rs`：

- 所有使用者的測試環境，`install_chosen` 建立兩層，日誌記錄 2，解除安裝之後兩層都不存在。
- 在 `after_dir`、`after_begin`、`after_files` 和 `before_commit` 失敗，還原之後兩層都不存在。
- 在 `after_dir` 模擬當機，再執行一次可以安裝。
- 在 `after_begin` 模擬當機，再執行一次會先移除兩層，然後重新建立，日誌記錄 2。
- 更新之後解除安裝，兩層仍然會移除，因為使用第一段的紀錄。
- 上層資料夾裡有其他檔案，解除安裝之後那個檔案和上層資料夾仍然存在，結果是成功。
- 目前使用者範圍，上層不存在時傳回 `Place`，沒有寫入任何東西，包含未完成標記。
- 預設位置的安裝，日誌沒有 `parents_created`。
- App 會加入 PATH，而資料夾名稱含有 `;`，傳回 `Roots`，沒有寫入任何東西。

- `place::create` 建立第二層失敗時，第一層已刪除，`parents` 是 0，傳回原本的錯誤。第一層被放入其他檔案時，第一層和檔案都沒有改變。
- 檢查之後安裝資料夾被其他程式建立，而且上層資料夾是這次建立的，傳回錯誤，其他程式建立的資料夾沒有改變。

`tests/silent_install.rs`，修改現有的「指定安裝資料夾」：

- 目前使用者範圍安裝到已存在的上層底下，傳回 0。解除安裝之後，安裝資料夾不存在，上層資料夾仍然存在。
- `/allusers` 安裝到兩層不存在的上層底下，傳回 0。解除安裝之後都不存在。
- 目前使用者範圍的上層不存在，傳回 14，沒有建立資料夾。
- 指定的資料夾含有檔案，傳回 13，檔案沒有改變。
- 指定的位置經過 junction，傳回 14，目標沒有改變。
- `/dir` 和預設位置相同，傳回 0。
- 預設位置已被使用，但是 `/dir` 指定其他位置，傳回 0，預設位置的檔案沒有改變。
- 已經安裝在指定的位置，不使用 `/dir` 也可以更新。`/dir` 不同時傳回 14。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 審查時會特別檢查的地方

- 刪除上層資料夾的每一條路徑都只刪除空的資料夾，而且路徑不是取自日誌。
- 傳回 `Place` 時沒有寫入任何東西。
- 有畫面的安裝、預設位置的安裝和現有的日誌內容都沒有改變。
- 還原之後沒有留下 Dew 建立的資料夾，安裝在寫入日誌之前中斷的情況除外。

## 不要做的事

- 不要在有畫面的安裝加入選擇資料夾的功能。
- 不要遞迴刪除，也不要修改既有資料夾的權限。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
