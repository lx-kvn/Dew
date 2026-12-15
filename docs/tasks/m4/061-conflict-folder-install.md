# 061：預設位置有別人的同名資料夾時，找出撞名時的名稱

- 狀態：完成（commit 見 README 總表；2026-12-16 Sonnet 實作、Opus 審查）
- 危險區：是（允許的根、決定裝到哪）
- 建議模型：Sonnet（Claude Code 的小幫手）
- 審查：Opus 逐行審查
- 依賴：055、057
- 相關：ADR-0013 第 1 點第 4 項、第 6 點；任務單 029、062；`CONTEXT.md` 的「撞名時的名稱」「允許的根」「日誌」

## 要做什麼

第一次安裝時，如果預設位置 `programs_dir\<folder_name>` 已經有一個不是這個程式裝的資料夾，而且裡面有東西，`check` 要找出可以改裝的位置，交給畫面詢問使用者。本單只做判斷與測試。畫面上的詢問頁和「裝成 …」按鈕由 062 製作，062 也會負責把使用者選的路徑傳給 `install_watched`。

本單做完、062 還沒做之前，畫面仍然把 `Check.install_dir`（預設位置）交給安裝核心。這時安裝核心會照現在的規則回傳 `DirNotEmpty`，與目前的行為相同，不會動到撞名的資料夾。

### 1. 新增型別與欄位（`crates/stub/src/install.rs`）

```rust
/// 預設位置被別的資料夾使用時，`check` 找到的改裝位置（ADR-0013 第 6 點）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// 預設位置，也就是撞名的那個資料夾或檔案。
    pub existing: PathBuf,
    /// 可以改裝的位置。從撞名時的名稱開始往後加數字，試到 99 都被使用時是 `None`。
    pub proposed: Option<PathBuf>,
}
```

`Check` 新增欄位：

```rust
    /// 第一次安裝、預設位置又被別的資料夾使用時是 `Some`。其他情況都是 `None`。
    /// 這時 `install_dir` 仍然是預設位置，改裝的位置在 `Conflict::proposed`。
    pub conflict: Option<Conflict>,
```

`Check.install_dir` 的文件注釋要刪掉「撞名的處理是 061」這幾個字，改寫成「撞名時仍然是預設位置，改裝的位置見 `conflict`」。

### 2. 新增私有函式（`crates/stub/src/install.rs`）

```rust
/// 撞名時依序要試的資料夾名稱：先是 `base` 本身，再往後加數字，數字最大到 99。
fn conflict_candidates(base: &str) -> Vec<String>
```

規則如下：

- 第一個一律是 `base` 本身。
- `base` 結尾是「一個半形空白＋一個以上的 ASCII 數字」，而且那串數字能轉成 `u32` 時，把那個數字記為 `n`，空白前面的部分記為 `stem`。接著依序產生 `"{stem} {n+1}"`、`"{stem} {n+2}"`……直到 `"{stem} 99"`。`n` 大於或等於 99 時，後面不再產生任何名稱。
- 不符合上一條時（例如 `Haze Copy`、`Haze2`），依序產生 `"{base} 2"`、`"{base} 3"`……直到 `"{base} 99"`。
- `stem` 是空字串時（例如 `base` 是 ` 5`），照「不符合」處理。055 的資料夾名稱規則不允許開頭是空白，所以這只是防範用。

範例：

| `base` | 結果 |
|---|---|
| `Haze 2` | `Haze 2`、`Haze 3`……`Haze 99`，共 98 個 |
| `App 5` | `App 5`、`App 6`……`App 99`，共 95 個 |
| `Haze Copy` | `Haze Copy`、`Haze Copy 2`……`Haze Copy 99`，共 99 個 |
| `Haze 99` | 只有 `Haze 99` |
| `Haze 150` | 只有 `Haze 150` |
| `Haze 007` | `Haze 007`、`Haze 8`……`Haze 99`，共 93 個 |

```rust
/// 這個位置能不能裝：不存在，或是空資料夾。
/// `ours` 是這個 App ID 的日誌記錄過的安裝目錄，日誌記錄過的位置一律當成能裝。
fn is_free(path: &Path, ours: &[PathBuf]) -> bool
```

判斷表如下，由上往下取第一個符合的：

| 情況 | 結果 |
|---|---|
| `path` 與 `ours` 裡任何一個路徑相同（比較方式見下面） | 能裝 |
| `fs::symlink_metadata` 回傳 `NotFound` | 能裝 |
| `fs::symlink_metadata` 回傳其他錯誤 | 不能裝 |
| 不是資料夾（一般檔案、符號連結、junction） | 不能裝 |
| `fs::read_dir` 失敗 | 不能裝 |
| `read_dir` 的第一個項目是 `None`（空資料夾） | 能裝 |
| `read_dir` 的第一個項目是 `Some(Ok(_))` 或 `Some(Err(_))` | 不能裝 |

路徑比較的方式是把兩邊都轉成 `to_string_lossy().to_lowercase()`，去掉結尾的 `\` 之後比較字串。不要另外呼叫正規化路徑的 Windows API。

日誌記錄過的位置一律當成能裝，原因如下。上次安裝沒有完成時，預設位置裡是這個程式自己裝到一半的檔案，安裝核心會先還原它們。上次解除安裝沒有做完時，剩下的也是這個程式自己的東西。這兩種情況都不是 ADR-0013 說的「不是這個程式裝的資料夾」，所以照現在的流程處理，不詢問使用者。

```rust
/// 第一次安裝時找撞名的改裝位置。預設位置能裝就回傳 `None`。
fn find_conflict(env: &Env, manifest: &Manifest, ours: &[PathBuf]) -> Option<Conflict>
```

1. `existing = env.programs_dir.join(&manifest.folder_name)`。`is_free(&existing, ours)` 為真時回傳 `None`。
2. 對 `conflict_candidates(&manifest.conflict_folder_name_or_default())` 的每個名稱，算出 `env.programs_dir.join(name)`。跳過與 `existing` 相同（比較方式同上）的路徑。第一個 `is_free` 為真的路徑就是 `proposed`。
3. 全部都不能裝時，`proposed` 是 `None`。
4. 回傳 `Some(Conflict { existing, proposed })`。

這個函式只讀磁碟，不建立、不刪除、不改名任何東西。

### 3. `check` 的接線

- `ours` 的來源是 `check` 已經讀過的 `runs`（`Option<Vec<Run>>`）。讀得到時，取每一段的 `run.begin.install_dir`，包含回滾完和沒有 commit 的段。讀不到或沒有日誌時，`ours` 是空的。不要再讀一次日誌。
- 只有算出 `kind == Kind::Fresh` 時才呼叫 `find_conflict`。其他種類的 `conflict` 一律是 `None`。升級、重新安裝、降版裝到日誌記錄的位置，不看預設位置。
- `check` 仍然不能有任何副作用。

### 4. `install_with` 不改

畫面確認過的路徑由 062 傳進 `install_watched`。`install_with` 對第一次安裝的既有檢查已經涵蓋「按下去之前又被使用了」的情況：安裝目錄存在而且不是空的，或不是資料夾時，回傳 `InstallError::DirNotEmpty`。安裝核心不自己換下一個名稱。允許的根由 `AllowedRoots::for_run(env, install_dir, …)` 依實際的安裝目錄建立，本單不改。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`
- `crates/stub/src/install/tests.rs`

`main.rs` 和畫面相關的檔案都不改，那是 062 的範圍。如果因為 `Check` 多一個欄位而無法編譯，只補上讓它編譯得過的最少改動，並在回報中列出。

## 做完長什麼樣子

### 測試（`install/tests.rs`）

測試環境的 `folder_name` 是 `TestApp`，撞名時的名稱預設是 `TestApp 2`。`Setup::new()` 的 `dir` 是 `programs_dir\Foo`，所以要裝到預設位置或改裝位置的測試，要先把 `s.dir` 改成對應的路徑。`check` 一律透過既有的 `check_untouched(&s)` 呼叫，順便確認沒有副作用。下面說的「放一個別人的檔案」，是指在資料夾裡寫入 `other.txt`，內容為 `別人的東西`。

1. `撞名_預設位置不存在_不算撞名`：`Setup::new()`，`check` 的 `conflict` 是 `None`。
2. `撞名_預設位置是空資料夾_不算撞名`：先建立空的 `programs_dir\TestApp`。`conflict` 是 `None`。
3. `撞名_預設位置有別人的檔案_改裝成撞名時的名稱`：`programs_dir\TestApp` 放一個別人的檔案。`conflict` 等於 `Some(Conflict { existing: programs_dir\TestApp, proposed: Some(programs_dir\TestApp 2) })`，`install_dir` 仍然是 `programs_dir\TestApp`，`kind` 是 `Kind::Fresh`。
4. `撞名_預設位置是檔案_也算撞名`：`programs_dir\TestApp` 是一個一般檔案。`proposed` 是 `programs_dir\TestApp 2`。
5. `撞名_撞名時的名稱是空資料夾_可以用`：`TestApp` 有別人的檔案，`TestApp 2` 是空資料夾。`proposed` 是 `TestApp 2`。
6. `撞名_連撞好幾個_往後加數字`：`TestApp`、`TestApp 2`、`TestApp 3` 都放一個別人的檔案。`proposed` 是 `TestApp 4`。
7. `撞名_撞到99_裝不了`：`TestApp` 與 `TestApp 2`～`TestApp 99` 都放一個別人的檔案。`conflict` 是 `Some`，`proposed` 是 `None`。
8. `撞名_上次沒裝完在預設位置_不算撞名`：`s.dir` 改成 `programs_dir\TestApp`。用 `Hooks { fail_point: Some("after_registry"), crash: true, ..Hooks::default() }` 讓安裝停在中間，`programs_dir\TestApp` 裡會留下裝到一半的檔案。`check` 的 `conflict` 是 `None`，`previous_unfinished` 為真。接著 `s.plain()` 成功。
9. `撞名_已經裝過_不看預設位置`：先用 `Setup::new()` 裝到 `Foo`，再在 `programs_dir\TestApp` 放一個別人的檔案。改成新版本重新打包後呼叫 `check`，`kind` 是 `Kind::Upgrade`，`conflict` 是 `None`。
10. `撞名_裝到撞名時的名稱_撞名的資料夾原封不動`：`TestApp` 放一個別人的檔案，再放一個子資料夾裡的檔案 `sub\keep.txt`。用 `check` 取得 `proposed`，把 `s.dir` 改成 `proposed`，`s.plain()` 成功，`assert_installed` 通過。接著呼叫 `uninstall::uninstall(&s.t.env, &journal_path(&s))`。安裝後與解除安裝後，`TestApp` 裡兩個檔案的內容都不變，`TestApp` 裡也沒有多出或少掉任何項目。
11. `撞名_裝到撞名時的名稱失敗_撞名的資料夾原封不動`：準備方式同第 10 項。用 `Hooks { fail_point: Some("before_commit"), ..Hooks::default() }` 安裝，結果是 `InstallError::RolledBack`。`TestApp` 的內容與項目都不變，`TestApp 2` 已經被移除。
12. `撞名_按下去之前又被使用_不自己換名稱`：`TestApp` 放一個別人的檔案，用 `check` 取得 `proposed`（`TestApp 2`），然後在 `TestApp 2` 放一個別人的檔案，再把 `s.dir` 改成 `proposed` 安裝。結果是 `InstallError::DirNotEmpty { path }`，`path` 是 `TestApp 2`。`TestApp 3` 不存在，兩個資料夾的內容都不變。
13. `撞名_候選名稱`：直接測試 `conflict_candidates`，涵蓋上面範例表的每一列，檢查第一個名稱、最後一個名稱與總數。

### 三個自動檢查都通過

stub 的測試要用單一指令跑完，約需 2.5 分鐘。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 審查重點

- `find_conflict`、`is_free`、`conflict_candidates` 都只讀磁碟，沒有任何寫入、刪除或改名。
- `is_free` 遇到任何讀取錯誤都判斷為不能裝。junction 與符號連結也判斷為不能裝。
- 只有 `Kind::Fresh` 會計算 `conflict`。
- 日誌記錄過的位置一律當成能裝，`ours` 使用 `check` 已經讀過的段。
- `install_with` 與 `AllowedRoots` 沒有改動。

## 回報

- 列出每個測試的結果，以及四個指令的輸出摘要。
- 單子沒有寫到、需要自行判斷的地方，逐項列出。不可以默默決定。
- 不要 commit，也不要修改任務單的狀態。
- 結束前停掉自己啟動的背景工作。

## 不要做的事

- 不要提供「取代」，也不要刪除或搬移撞名的資料夾。
- 不要改升級、重新安裝、降版的判斷。這些情況裝到日誌記錄的位置，不看預設位置。
- 不要改畫面和 `main.rs`（見「要改的檔案」）。
- 不要在 `install_with` 裡自己換下一個名稱。

## 結果

Sonnet 依照本單實作，Opus 逐行審查了 `conflict_candidates`、`is_free`、`find_conflict` 與 `check` 的接線。

- 三個新函式都只讀取磁碟，沒有任何寫入、刪除或改名。`is_free` 遇到讀取錯誤時判斷為不能裝。
- 只有 `Kind::Fresh` 會計算 `conflict`。`ours` 取自 `check` 已經讀過的日誌段，沒有再讀一次日誌。
- `install_with`、`AllowedRoots`、`main.rs` 與畫面相關的檔案都沒有修改。`Check` 新增欄位後，其他地方不需要修改就能編譯。
- 本單列出的 13 個測試全部通過，既有的測試也全部通過。

實作者自行判斷、經 Opus 審查後接受的事項如下：

1. `conflict_candidates` 在 `n` 小於 99 時才產生後面的名稱。這樣也避免了 `n` 為 `u32::MAX` 時 `n + 1` 溢位。
2. `is_free` 以 `symlink_metadata` 的 `is_dir()` 判斷是否為資料夾。這個函式不跟隨連結，所以符號連結與 junction 都判斷為不能裝。
3. 測試以輔助函式 `snapshot` 記錄資料夾裡每個項目的相對路徑與檔案內容，比對撞名的資料夾是否原封不動。
4. 測試 9 把版本改成 `1.2.4` 後重新打包，產生新版的安裝檔。
5. 測試 8 另外確認安裝停下後，預設位置裡確實留有檔案。測試 10 到 12 共用輔助函式 `conflict_setup` 準備撞名的資料夾。
