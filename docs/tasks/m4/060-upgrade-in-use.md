# 060：升級前先查程式有沒有開著

- 狀態：完成（commit 見 README 總表；2026-12-16 Sonnet 實作、Opus 審查）
- 危險區：是（決定能不能開始動檔案）
- 建議模型：Sonnet（Claude Code 的小幫手）
- 審查：Opus 逐行審查
- 依賴：058、059
- 相關：ADR-0013 第 7 點；任務單 024、046；實驗 12（開著的 exe 改名會成功）；`CONTEXT.md` 的「日誌」「備份暫存資料夾」「允許的根」

## 要做什麼

升級、重新安裝、降版（以下合稱升級）在寫入任何東西之前，先找出這次會被取代或搬走的檔案，再用 Restart Manager 查詢有沒有程式開著這些檔案。有程式開著時，安裝回傳新的錯誤 `InstallError::InUse`，磁碟、登錄表、日誌、未完成標記都不變。第一次安裝不做這項檢查。

實驗 12 證實，開著的 exe 仍然可以改名搬走，原位置也寫得進新檔。少了這項檢查，升級看起來會成功，但程式仍在執行舊版，收尾時也刪不掉備份。

### 1. 開放 `in_use` 模組

`crates/stub/src/uninstall.rs` 第 35 行的 `mod in_use;` 改成 `pub(crate) mod in_use;`。`in_use.rs` 本身不改。使用的函式是：

```rust
pub fn who_uses(files: &[PathBuf]) -> io::Result<Vec<String>>
```

`files` 是空的時，它直接回傳空的清單。

### 2. 找出會被取代或搬走的檔案：`ops/files.rs`

新增一個只讀的函式：

```rust
/// 升級時會被取代或搬走、而且現在存在的檔案，依清單順序，再接舊版有、新版沒有的檔案。
/// 只讀磁碟，不寫任何東西，也不會失敗。
pub fn upgrade_targets(dest: &Path, manifest: &Manifest, recorded: &Recorded) -> Vec<PathBuf>
```

`dest` 是安裝目錄。清單裡的每個檔案依下表處理。判斷方式必須和 `plan_upgrade` 相同：

| 情況 | 處理 |
|---|---|
| 路徑的某一段不合法（`check_component` 不通過，或路徑是空的） | 不列入。真的升級時 `plan_upgrade` 會回傳錯誤。 |
| `symlink_metadata` 回傳 `NotFound` | 不列入。這個檔案會新建。 |
| `symlink_metadata` 回傳其他錯誤 | 列入。多查一個檔案只會多問一次，方向是安全的。 |
| 目標存在但不是一般檔案（資料夾、連結） | 不列入。真的升級時 `plan_upgrade` 會回傳 `NotAFile`。 |
| `recorded.last(&path) == Some(Some((entry.size, entry.crc32)))`，而且磁碟上的大小等於 `entry.size`，而且 `crc_of(&path)` 等於 `entry.crc32` | 不列入。這個檔案會跳過。 |
| `crc_of` 失敗 | 列入。 |
| 其他情況 | 列入。這個檔案會被取代。 |

路徑的組法與 `plan_path` 相同：`dest` 依序接上 `entry.path` 以 `/` 切開的每一段。只需要檢查每一段，不需要記錄要建的資料夾。

接著處理舊版有、新版沒有的檔案。選取的規則必須和 `remove_obsolete` 相同，所以把 `remove_obsolete` 開頭選取候選檔案的部分抽成一個私有函式，兩邊共用：

```rust
/// 日誌最後記為存在、位於 `dest` 底下、新版清單沒有的檔案：(路徑, 大小, CRC32)，依日誌第一次出現的順序。
fn obsolete_candidates(dest: &Path, manifest: &Manifest, recorded: &Recorded) -> Vec<(PathBuf, u64, u32)>
```

`remove_obsolete` 改成走訪 `obsolete_candidates` 的結果，迴圈內的其他行為（`tick`、比對、記日誌、搬走的順序）不改。`upgrade_targets` 對每個候選檔案這樣處理：

| 情況 | 處理 |
|---|---|
| `symlink_metadata` 回傳 `NotFound` | 不列入。 |
| `symlink_metadata` 回傳其他錯誤 | 列入。 |
| 不是一般檔案，或大小不同 | 不列入。使用者改過，升級會留在原處。 |
| `crc_of` 等於日誌記的 CRC32 | 列入。這個檔案會被搬走。 |
| `crc_of` 不同 | 不列入。 |
| `crc_of` 失敗 | 列入。 |

這個函式會讀檔案算 CRC32，真的升級時 `plan_upgrade` 與 `remove_obsolete` 會再讀一次。第二次讀取大多會由系統的檔案快取供應。為了不更動 `plan_upgrade` 的判斷方式，本單接受讀兩次，不要做快取。

### 3. 接上安裝流程：`install.rs`

新增錯誤：

```rust
/// 有程式開著這次升級要取代或搬走的檔案（程式名稱，不重複）。什麼都還沒寫。
InUse { apps: Vec<String> },
```

`Display` 寫成 `有程式正在使用要更新的檔案：{apps 以「、」連接}`。

新增私有函式：

```rust
/// 升級前要查的檔案：`files::upgrade_targets` 的結果，加上解除安裝資料夾裡會被取代、而且存在的檔案。
fn in_use_targets(env: &Env, install_dir: &Path, manifest: &Manifest, prior: &Prior) -> Vec<PathBuf>
```

- 以 `Recorded::from_runs(&prior.runs)` 建立記錄，呼叫 `files::upgrade_targets(install_dir, manifest, &recorded)`。
- `uninstall_dir(env, &manifest.app_id).join(UNINSTALL_EXE)` 存在時加入。升級一律會取代它。
- `manifest.icon_png` 是 `Some`，而且 `uninstall_dir(...).join(ICON_PNG)` 存在時加入。新版沒有圖示時，舊圖示不會被動到，所以不加入。
- 「存在」以 `symlink_metadata(...).is_ok()` 判斷。

`Hooks` 新增一個欄位，寫法與其他欄位相同：

```rust
/// 跳過「有沒有程式開著」的檢查：模擬檢查完到真的動手之間才被開起來。
#[cfg(test)]
skip_in_use_check: bool,
```

在 `install_with` 裡，`log("安裝資料夾檢查通過");` 之後、「收拾上次的、檢查都做完了」的取消檢查之前，加入下列檢查。這個位置在 `run_upgrade` 寫入未完成標記之前，所以查到時什麼都還沒寫：

```rust
// 4. 升級前先查有沒有程式開著要取代或搬走的檔案（ADR-0013 第 7 點）。
//    問不到（Restart Manager 自己失敗）就照常升級，與解除安裝的做法相同。
if let Some(p) = &prior {
    #[cfg(test)]
    let check = !hooks.skip_in_use_check;
    #[cfg(not(test))]
    let check = true;
    if check {
        let files = in_use_targets(env, install_dir, payload.manifest(), p);
        match in_use::who_uses(&files) {
            Ok(apps) if !apps.is_empty() => {
                log(&format!("有程式正在使用要更新的檔案：{}，什麼都沒做", apps.join("、")));
                return Err(InstallError::InUse { apps });
            }
            Ok(_) => {}
            Err(e) => log(&format!("無法查詢是否有程式正在使用檔案（{e}），照常繼續")),
        }
    }
}
```

`prior` 是 `None`（第一次安裝）時不呼叫 `in_use_targets`，也不呼叫 `who_uses`。上面的程式碼是行為的規格，變數名稱可以依實際程式調整，但順序與每一個分支的行為不可以改。

### 4. 畫面：`ui/mod.rs`、`ui/view.rs`、`main.rs`

安裝畫面沒有倒數，使用者把圖示拖進去之後核心會立刻開始，上面第 3 節的檢查也就立刻執行。所以本單**不**在畫面一開時先查，`InstallWorker` 不實作 `check`，`view.rs` 也不新增 `Action::Check` 的安裝版本。這個決定與任務單 046 的解除安裝不同，原因寫在 ADR-0013 第 7 點。

- `ui/mod.rs` 的 `Outcome` 新增：

  ```rust
  /// 有程式開著升級要取代或搬走的檔案，什麼都沒動（程式名稱，任務單 060）
  InstallInUse(Vec<String>),
  ```

- `main.rs` 的 `outcome_of` 新增一個分支：`InstallError::InUse { apps } => UiOutcome::InstallInUse(apps)`。這個分支要放在最後的 `other =>` 之前。
- `view.rs` 的 `info_for` 新增兩個分支，寫法比照 `UninstallInUse`，符號用 `Glyph::Info`，按鈕只有一個 `btn("關閉", Act::Done, true)`。畫面文字如下，062 會再檢查：

  | 情況 | 標題 | 說明 | 清單 |
  |---|---|---|---|
  | 只有一個程式 `p` | `「{p}」正在執行` | `沒有變更任何檔案。結束「{p}」後，再安裝一次。` | 空的 |
  | 兩個以上 | `有程式正在使用「{n}」`（`n` 是 `self.s.name`） | `沒有變更任何檔案。結束下列程式後，再安裝一次：` | 程式名稱 |

- 如果其他地方對 `Outcome` 做了完整的 `match`（例如 `shots.rs`），編譯不過時只補上 `InstallInUse` 的分支，行為比照 `UninstallInUse`。在回報中列出改了哪裡。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/uninstall.rs`：只改 `mod in_use;` 這一行。
- `crates/stub/src/ops/files.rs`：新增 `upgrade_targets`、`obsolete_candidates`，`remove_obsolete` 改成使用 `obsolete_candidates`。
- `crates/stub/src/install.rs`、`crates/stub/src/install/tests.rs`
- `crates/stub/src/ui/mod.rs`、`crates/stub/src/ui/view.rs`
- `crates/stub/src/main.rs`：只改 `outcome_of` 和它的測試。
- 編譯需要時才改的檔案（例如 `ui/shots.rs`），只補 `match` 的分支。

## 測試

鎖住檔案的方式比照 `uninstall/tests.rs` 的 `lock`：`OpenOptions::new().read(true).share_mode(0).open(p)`。Restart Manager 認得出這種開法。`share_mode(1)` 是只允許別人讀取的開法，用在「開著但內容要能比對」的情況。下列測試都放在 `install/tests.rs`，使用既有的 `ready_to_upgrade`、`user_edits`、`path_of`、`look`、`journal_bytes`、`backup_dirs`、`assert_current`、`assert_aborted`。

`ready_to_upgrade` 裝好 1.0 之後換成 2.0 的安裝檔。2.0 會取代 `app.exe` 與 `sub/b.txt`，跳過 `a.txt`，新建 `new/n.txt`，搬走 `sub/deep/c.dat` 與 `d/e.txt`。

1. `升級_要取代的檔案開著_什麼都不動`
   - 記下 `look(&s)` 與 `journal_bytes(&s)`。用 `share_mode(0)` 開著 `app.exe`。
   - `s.plain()` 回傳 `InstallError::InUse { apps }`，`apps` 不是空的。
   - 放開檔案之後，`look(&s)` 與開始前完全相同，`journal_bytes(&s)` 完全相同，`s.marker()` 是 false，`backup_dirs(&s)` 是空的。
   - 再執行一次 `s.plain()` 成功，`assert_current(&s, 2)` 通過。
2. `升級_要搬走的舊檔開著_什麼都不動`：與第 1 項相同，開著的是 `sub/deep/c.dat`。
3. `升級_解除安裝程式開著_什麼都不動`：與第 1 項相同，開著的是 `s.udir().join(UNINSTALL_EXE)`。
4. `升級_沒變的檔案開著_照常升級`：用 `share_mode(1)` 開著 `a.txt`，`s.plain()` 成功，`assert_current(&s, 2)` 通過，`a.txt` 的內容沒變。
5. `升級_使用者改過而留下的舊檔開著_照常升級`：先 `user_edits(&s)`，再用 `share_mode(0)` 開著 `sub/deep/c.dat`。`s.plain()` 成功。放開之後，`sub/deep/c.dat` 的內容仍是「使用者改過的內容」。
6. `升級_問完才被鎖住_回滾乾淨`
   - 用 `share_mode(0)` 開著 `app.exe`，以 `Hooks { skip_in_use_check: true, ..Hooks::default() }` 呼叫 `s.go(&hooks)`。
   - 結果是 `InstallError::RolledBack`。放開檔案之後，`assert_aborted(&s, &old_journal, "此測試")` 通過，所有 1.0 的檔案內容都還在。
   - 再執行一次 `s.plain()` 成功，`assert_current(&s, 3)` 通過。如果實際段數不是 3，在回報中說明原因，不要直接改數字。
7. `升級要查的檔案_清單正確`
   - 先 `user_edits(&s)`，再以 `recognize_prior` 取得 `Prior`，呼叫 `in_use_targets`。
   - 結果依 `path_key` 排序後，必須剛好是 `app.exe`、`sub/b.txt`、`d/e.txt`、`uninstall.exe`、`icon.png` 這五個檔案的完整路徑。後兩個在解除安裝資料夾裡。
   - 結果不可以包含 `a.txt`、`new/n.txt`、`sub/deep/c.dat`、`mine.txt`。
8. `第一次安裝_檔案開著也不查`：用 `Setup::new()` 第一次安裝。這個情況沒有要取代的檔案，所以用程式碼審查確認 `prior` 為 `None` 時不呼叫 `who_uses`。測試只確認 `s.plain()` 成功，`assert_installed` 通過。

`main.rs`：

9. `程式開著對到正在執行頁`：`outcome_of(Err(InstallError::InUse { apps: vec!["Foo".into()] }), dir).0` 等於 `UiOutcome::InstallInUse(vec!["Foo".into()])`。

`view.rs`（測試模組可以讀 `Info` 的私有欄位）：

10. `安裝_一個程式開著_標題寫程式名稱`：`Mode::Install`，名稱「Haze」，`info_for(&Outcome::InstallInUse(vec!["Haze".into()]))` 的標題是「「Haze」正在執行」，說明是「沒有變更任何檔案。結束「Haze」後，再安裝一次。」，清單是空的，按鈕只有「關閉」。
11. `安裝_兩個程式開著_列出程式`：`vec!["A".into(), "B".into()]`，標題是「有程式正在使用「Haze」」，清單是 `["A", "B"]`。

## 做完長什麼樣子

- 上面 11 個測試都通過。
- 058、059 原有的測試全部照常通過，不可以修改它們的斷言。如果有測試因為本單失敗，停下來回報。
- 三個自動檢查都通過。stub 的測試要用 `cargo test --locked -p stub -- --test-threads=1` 這一個指令完整跑完，跑的期間不要同時執行其他 cargo 測試。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 審查重點

- 檢查的位置在所有只讀的檢查之後、`run_upgrade` 寫入未完成標記之前。回傳 `InUse` 的路徑上沒有任何寫入。
- `upgrade_targets` 的跳過條件與 `plan_upgrade` 完全一致。如果兩邊不一致，可能會有開著的檔案沒被查到。
- `remove_obsolete` 改用 `obsolete_candidates` 之後，選到的檔案與順序和原本相同。
- `prior` 為 `None` 時不做檢查。
- Restart Manager 失敗時照常升級，只記一行紀錄。
- 沒有任何關閉程式的程式碼。

## 回報

- 列出每個測試的結果，以及三個檢查的輸出摘要。
- 單子沒有寫到、需要自行判斷的地方，逐項列出。不可以默默決定。
- 不要 commit，也不要修改任務單的狀態。

## 不要做的事

- 不要幫使用者關閉程式。
- 不要改 `in_use.rs`、`plan_upgrade` 的判斷方式、`run_upgrade` 的步驟順序。
- 不要在畫面一開時先查（見第 4 節）。

## 結果

Sonnet 依照本單實作，Opus 逐行審查了 `upgrade_targets`、`obsolete_candidates`、`in_use_targets` 與 `install_with` 新增的檢查。

- 檢查位於「安裝資料夾檢查通過」之後、取消檢查之前，早於 `run_upgrade` 寫入未完成標記。查到有程式開著時，安裝檔直接回傳 `InUse`，不寫入任何檔案、日誌或標記。
- `remove_obsolete` 改為走訪 `obsolete_candidates` 的結果。走訪順序與原本相同，迴圈內的判斷與搬移步驟沒有改變。
- `upgrade_targets` 跳過檔案的條件與 `plan_upgrade` 相同。遇到讀取錯誤或 CRC 計算失敗時，這個函式會把檔案列入檢查。
- 本單列出的 11 個測試全部通過。058、059 的既有測試沒有修改斷言，也全部通過。
- `shots.rs` 沒有對 `Outcome` 做完整的 `match`，所以沒有修改。

實作者自行判斷、經 Opus 審查後接受的事項如下：

1. 測試 1 到 3 的步驟相同，實作者把它們抽成輔助函式 `assert_in_use_changes_nothing`。這個函式另外確認檔案放開後，安裝資料夾、日誌、未完成標記與備份暫存資料夾都沒有變化，而且再升級一次會成功。
2. 測試 6 除了 `app.exe`，也確認 `sub/b.txt` 與 `d/e.txt` 回滾後仍是 1.0 的內容。
3. 測試 7 以轉成小寫的路徑字串排序，因為 `path_key` 是私有函式。
4. 舊版有、新版沒有的檔案只在 CRC 不同時不列入。`crc_of` 失敗時仍會列入。
5. `view.rs` 的兩個測試放在既有的 `grace_tests` 模組，因為該模組已經有建立 `App` 的輔助函式。
6. `install_with` 新增的注釋沿用本單的編號「4.」，後面注釋的編號沒有調整。
