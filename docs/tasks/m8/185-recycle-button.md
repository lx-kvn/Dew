# 185：解除安裝完成畫面的「移到資源回收筒」按鈕

- 狀態：完成（`feat(stub): 完成畫面可以把保留的檔案移到資源回收筒`）
- 危險區：是。這個按鈕會移動使用者修改過的檔案，寫檔程式也會多接收一種訊息。
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在虛擬機以滑鼠操作真正的解除安裝程式
- 依賴：184
- 相關：ADR-0024、ADR-0015 第 2 節、ADR-0020 第 8 節、[Issue 13](https://github.com/lx-kvn/Dew/issues/13)

## 要做什麼

解除安裝之後有保留修改過的檔案時，完成畫面顯示「移到資源回收筒」按鈕。按下按鈕之後，由 184 的 `Leftovers::recycle` 移動檔案，畫面再顯示結果。目前使用者範圍在畫面的行程執行。所有使用者範圍由仍在執行的寫檔程式執行。使用者在 2026-12-29 確認了畫面。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/elevated/msg.rs`、`elevated/remote.rs`、`elevated.rs`（只加 `pub use`）、`elevated/tests.rs`
- `crates/stub/src/secure.rs`（第 3 節的函式和它的測試。讀取帳號的程式可以從 `is_local_system` 抽成共用的私有函式，`is_local_system` 的行為不可以改變）
- `crates/stub/src/ui/mod.rs`、`ui/window.rs`、`ui/view.rs`、`ui/texts.rs`、`ui/shots.rs`
- `crates/stub/src/main.rs`
- `crates/stub/examples/ui_shots.rs`
- `crates/stub/tests/uninstall_worker.rs`
- `Cargo.toml` 只有在缺少 `windows` 的 feature 時才修改。

`uninstall/recycle.rs`、`uninstall/shell_bin.rs` 和 `uninstall.rs` 不修改。如果做到一半發現必須修改，停下來回報。

## 1. 型別

`ui/mod.rs`：

```rust
Outcome::Uninstalled {
    kept: Vec<Item>,
    /// 清單放不進管道訊息而省略的項目數。目前使用者範圍一律是 0。
    more: usize,
    /// 完成畫面顯示「移到資源回收筒」按鈕。
    can_recycle: bool,
}

/// 移到資源回收筒的結果。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Recycled {
    /// 移走的檔案數。
    pub moved: usize,
    /// 沒有移走的檔案。
    pub files: Vec<Item>,
    /// 仍有內容的資料夾。已經因為 `files` 而存在的資料夾不列入。
    pub dirs: Vec<Item>,
    /// 省略的項目數。
    pub more: usize,
}

// trait Worker
/// 按了「移到資源回收筒」。必須立刻返回，實際的工作在背景執行緒進行，
/// 最後以 `notify.recycled` 回報一次。只會呼叫一次。
fn recycle_kept(&mut self, _notify: Notifier) {}
```

`elevated/msg.rs`：

- `Finished::Uninstalled { kept: Vec<Item>, more: usize, can_recycle: bool }`。
- `ToWorker::RecycleKept`，不帶任何資料。列舉的說明要補上 ADR-0024 的例外，寫明檔案清單由寫檔程式保存，訊息不可以包含檔名、路徑或數量。
- `ToUi::Recycled { moved: usize, files: Vec<Item>, dirs: Vec<Item>, more: usize }`。
- 更新 `ToUi::Finished` 的說明。`can_recycle` 是 `true` 時，之後還會有一則 `Recycled`。

`ui::window::Notifier` 新增 `recycled(&self, result: Option<Recycled>)`。`None` 代表無法得知結果。資料放進共用的收件匣再送 `WM_RECYCLED`，做法和 `done` 相同。視窗收到之後取出資料，呼叫 `App::recycle_done`。收件匣是空的時候忽略訊息。`Notifier` 在 `window.rs` 有好幾處以相同的欄位建立，增加欄位時可以改用一個小函式建立。

## 2. 畫面（`view.rs`）

### 按下之前

`Outcome::Uninstalled` 有保留項目而且 `can_recycle` 是 `true` 時，按鈕由左到右是「移到資源回收筒」「在檔案總管中顯示」「關閉」。「關閉」是主要按鈕。標題、說明和清單不變。`can_recycle` 是 `false` 時畫面和現在完全相同。`more` 大於 0 時，清單最後加一行「另外 {c} 個項目」。

新增 `Act::Recycle`、`Action::RecycleKept`，以及 `Info.recycling: bool`。

### 按下之後、收到結果之前

- 送出一次 `Action::RecycleKept`，`recycling` 設成 `true`。之後再按不會送出。
- 「移到資源回收筒」按鈕以 0.4 倍的透明度繪製，不能點擊，也沒有滑鼠移上去的效果。鍵盤焦點如果在這個按鈕上就清除，Tab 略過它。Enter 和空白鍵也不能按到它。
- 其他按鈕維持可用。使用者可以關閉視窗，工作會在背景做完（見第 4 節）。
- 按鈕的位置不變。

### 收到結果

`App::recycle_done(&mut self, result: Option<Recycled>)` 只在目前的頁面是 `recycling` 的 `Info` 時有作用，其他情況忽略。它以 `go_to` 換到新的 `Info`，使用原有的淡入淡出。結果符號不再播放彈出的動畫。`App.result` 不變，結束碼因此不變。新的頁面標題仍然是「已解除安裝「{n}」」，符號仍然是打勾，都沒有「移到資源回收筒」按鈕。

| 結果 | 說明文字 | 清單 |
|---|---|---|
| `moved` > 0，沒有任何保留項目 | `MSG_RECYCLED` | 無 |
| `moved` > 0，`files` 不是空的 | `MSG_RECYCLED_KEPT` | `files` 之後接 `dirs` |
| `moved` > 0，`files` 是空的，`dirs` 不是空的 | `MSG_RECYCLED_DIRS` | `dirs` |
| `moved` = 0，有保留項目 | `MSG_RECYCLE_FAILED` | `files` 之後接 `dirs` |
| `moved` = 0，沒有任何保留項目。檔案在按下之前已經被刪除 | 空字串 | 無 |
| `None` | `MSG_RECYCLE_UNKNOWN` | 按下之前的清單，包含省略的項目數 |

「保留項目」包含 `more`。有清單時按鈕是「在檔案總管中顯示」「關閉」，沒有清單時只有「關閉」。「關閉」一律是主要按鈕。

### 文字

英文的單數和複數不同，所以 `MSG_RECYCLED`、`MSG_RECYCLED_KEPT`、`MSG_RECYCLED_DIRS` 各有一個名稱以 `_ONE` 結尾的版本，`moved` 是 1 時使用。`_ONE` 的 tw、cn、ja 和一般版本相同，把 `{c}` 寫成 1。

```
MOVE_TO_BIN          tw 移到資源回收筒 / cn 移到回收站 / en Move to Recycle Bin / ja ごみ箱に移動
MORE_ITEMS           tw 另外 {c} 個項目 / cn 另外 {c} 个项目 / en And {c} more / ja ほか {c} 項目
MSG_RECYCLED         tw 已將 {c} 個檔案移到資源回收筒。
                     cn 已将 {c} 个文件移到回收站。
                     en {c} files were moved to the Recycle Bin.
                     ja {c} 個のファイルをごみ箱に移動しました。
MSG_RECYCLED_ONE     en 1 file was moved to the Recycle Bin.
MSG_RECYCLED_KEPT    tw 已將 {c} 個檔案移到資源回收筒。下列項目無法移動，因此保留：
                     cn 已将 {c} 个文件移到回收站。以下项目无法移动，因此保留：
                     en {c} files were moved to the Recycle Bin. These items couldn’t be moved, so they were kept:
                     ja {c} 個のファイルをごみ箱に移動しました。次の項目は移動できなかったため、残しました:
MSG_RECYCLED_KEPT_ONE en 1 file was moved to the Recycle Bin. These items couldn’t be moved, so they were kept:
MSG_RECYCLED_DIRS    tw 已將 {c} 個檔案移到資源回收筒。下列資料夾含有其他檔案，因此保留：
                     cn 已将 {c} 个文件移到回收站。以下文件夹包含其他文件，因此保留：
                     en {c} files were moved to the Recycle Bin. These folders contain other files, so they were kept:
                     ja {c} 個のファイルをごみ箱に移動しました。次のフォルダーにはほかのファイルがあるため、残しました:
MSG_RECYCLED_DIRS_ONE en 1 file was moved to the Recycle Bin. These folders contain other files, so they were kept:
MSG_RECYCLE_FAILED   tw 下列項目無法移到資源回收筒，因此保留：
                     cn 以下项目无法移到回收站，因此保留：
                     en These items couldn’t be moved to the Recycle Bin, so they were kept:
                     ja 次の項目はごみ箱に移動できなかったため、残しました:
MSG_RECYCLE_UNKNOWN  tw 無法確認下列項目是否已移到資源回收筒：
                     cn 无法确认以下项目是否已移到回收站：
                     en Couldn’t confirm whether these items were moved to the Recycle Bin:
                     ja 次の項目がごみ箱に移動されたかどうかを確認できませんでした:
```

## 3. 比對帳號（`secure.rs`）

```rust
/// 指定的行程是不是和目前的行程使用同一個帳號。無法確認時是 `false`。
pub fn same_user_as(pid: u32) -> bool
```

以 `PROCESS_QUERY_LIMITED_INFORMATION` 開啟行程，以 `TOKEN_QUERY` 開啟權杖，讀取 `TokenUser` 並以 `EqualSid` 比較。任何一步失敗都傳回 `false`。`secure.rs` 已有讀取目前帳號的程式，應該重複使用。handle 一律要關閉。

## 4. 執行（`main.rs`）

### 共用的部分

```rust
/// 建立資源回收筒的方式。正式程式是 `ShellBin`，測試換成自己的實作。
type MakeBin = fn() -> io::Result<Box<dyn Bin>>;

fn recycle_leftovers(
    leftovers: Leftovers, install_dir: &Path, make: MakeBin, say: &mut dyn FnMut(&str),
) -> ui::Recycled
```

- `ShellBin` 不能跨執行緒，所以 `make` 一定在執行 `Leftovers::recycle` 的執行緒呼叫。
- `make` 失敗時寫入記錄，並改用一個私有的 `NoBin`。它的 `capacity` 傳回 `Capacity::Unknown`，`recycle` 傳回 `BinError::Other`。184 的核心在容量是 `Unknown` 時不移動任何檔案，所以全部的檔案會出現在保留清單。
- `kept_files` 以 `Item::from_path` 轉成 `files`，不顯示 `KeptWhy`，原因已經由核心寫入記錄。`kept_dirs` 轉成 `dirs`，相同的項目只列一次。

`uninstall_finished` 改成接收 `can_recycle: bool`。只有結果是 `Ok`，而且 `leftovers` 是 `Some` 時，呼叫端才可以傳 `true`。

### 目前使用者範圍

`UninstallWorker` 增加下列兩個 `Arc`，由 `run_uninstall_ui` 保留複本：

- `recycle: Arc<Mutex<Option<RecycleControl>>>`。`RecycleControl` 是 `Local { leftovers: Box<Leftovers> }` 或 `Remote(RemoteRecycle)`。
- `recycle_thread: Arc<Mutex<Option<JoinHandle<()>>>>`。

`start` 的執行緒在 `Notifier::done` 之前把 `leftovers` 放進 `recycle`。`recycle_kept` 開啟一條執行緒，取出 `RecycleControl`，執行之後以 `notify.recycled` 回報。取不到時回報 `None`。執行緒無法開啟時，由畫面執行緒回報 `None`，檔案沒有變更。取出之後要先放開鎖才執行，因為執行的時間可能很長。

`run_uninstall_ui` 在 `ui::run` 返回之後，先等待這條執行緒結束，再清空 `recycle`，最後寫入記錄。等待沒有時間上限。中途結束行程會留下 `.dew-keep-` 開頭的連結，所以一定要等它做完。`ui::run` 失敗時也要執行相同的步驟。

`file_type::notify` 和 `path_env::notify` 的時機不變。

### 所有使用者範圍的寫檔程式

`run_uninstall_worker` 的順序如下。前面的步驟不變。

1. 解除安裝結束之後，取出 `leftovers`。`can_recycle` 只有在 `leftovers` 是 `Some` 而且 `secure::same_user_as(args.ui_pid)` 是 `true` 時才是 `true`。帳號不同時寫入記錄。
2. 送出 `Finished`，再執行兩個 `notify`。
3. 結果沒有送出或 `can_recycle` 是 `false` 時，和現在一樣結束。
4. 否則在主執行緒以 `conn.recv::<ToWorker>()` 等待。收到 `RecycleKept` 時執行一次 `recycle_leftovers`，送出 `ToUi::Recycled`，然後結束。其他訊息忽略並繼續等待。讀取失敗或管道關閉時不移動任何檔案，直接結束。
5. 執行期間畫面關閉時照樣做完。送不出結果只寫入記錄。

結束碼只取決於解除安裝的結果。

等待期間沒有自己的執行緒，所以不需要像安裝流程一樣設定 `ready`。畫面在收到結果之前送出 `RecycleKept` 時，寫檔程式會在解除安裝之後處理它。這可以接受，因為寫檔程式只移動自己記錄的檔案。

### 畫面端的連線（`remote.rs`）

```rust
/// 解除安裝完成後仍在執行的寫檔程式，只接受一次移到資源回收筒的要求。
pub struct RemoteRecycle { conn: Conn }
impl RemoteRecycle {
    /// 會等待，不可以在畫面執行緒呼叫。沒有時間上限，寫檔程式結束時管道會關閉並傳回錯誤。
    pub fn run(self) -> io::Result<(usize, Vec<Item>, Vec<Item>, usize)>  // 或以具名的結構傳回
}
```

- `Driven` 增加 `recycle: Option<RemoteRecycle>`。
- `drive` 的接收執行緒收到 `Finished::Uninstalled { can_recycle: true, .. }` 之後不再讀取管道，把 `Conn` 交還給 `drive`。可以由執行緒的回傳值交還，`drive` 在收到結果之後 `join`。這時不等待寫檔程式結束。
- 丟棄 `RemoteRecycle` 會關閉管道，寫檔程式隨之結束。
- 收到 `Recycled` 以外的訊息時傳回錯誤。
- 桌面捷徑的行為不變。

`drive_machine_uninstall` 除了畫面的結果，也傳回 `Option<RemoteRecycle>`。`start_machine` 在 `Notifier::done` 之前放進 `recycle`。`run` 失敗時寫入記錄並回報 `None`。

### 清單的大小

`fit_items` 省略項目時要能得知省略了幾個。`Finished::Uninstalled` 和 `ToUi::Recycled` 填入 `more`。`Recycled` 的 `files` 和 `dirs` 合計不超過 `LIST_LIMIT`，`files` 優先。安裝和其他結果的行為不變。

## 5. 測試

**任何自動測試都不可以建立 `ShellBin`，也不可以對真正的寫檔程式送出 `RecycleKept`。** 測試使用的 `Bin` 把檔案移到測試自己的暫存資料夾，可以參考 `uninstall/recycle/tests.rs` 的做法。

`view.rs`：

1. `can_recycle` 是 `true` 時有三個按鈕，順序和主要按鈕正確，四種語言的按鈕都在視窗內而且不重疊。
2. `can_recycle` 是 `false` 時按鈕和原本相同。
3. 按下之後只送出一次 `Action::RecycleKept`。再按、Enter、空白鍵都不會再送出。Tab 不會停在這個按鈕。
4. 等待期間可以按「關閉」和「在檔案總管中顯示」。
5. 第 2 節表格的六種結果各一個測試，檢查文字、清單和按鈕。
6. `moved` 是 1 時英文是「1 file was」。
7. 不在等待時收到結果沒有任何改變。
8. `more` 大於 0 時清單最後有「另外 {c} 個項目」。
9. 結果頁沒有留下占位符的既有測試要加入新的結果。
10. 收到結果之後 `App.result` 不變。

`elevated/tests.rs`：

1. 新訊息的來回轉換。`RecycleKept` 的 JSON 只有 `msg` 一個欄位。
2. `can_recycle` 是 `true` 時 `drive` 立即傳回 `RemoteRecycle`，`false` 時是 `None`。
3. `run` 收到結果。寫檔程式斷線時是錯誤。收到其他訊息時是錯誤。
4. 丟棄 `RemoteRecycle` 時對方看到管道關閉。

`secure.rs`：自己的行程編號是 `true`。編號 0 和 4 是 `false`。

`main.rs`：

1. `recycle_leftovers` 使用測試的 `Bin` 時移動檔案並傳回正確的數量。
2. `make` 失敗時一個檔案都不移動，`files` 列出全部的檔案，檔案內容不變。
3. 目前使用者範圍的 `UninstallWorker` 從解除安裝到 `recycle_kept` 的完整流程，使用測試的 `Bin`。`Notifier` 不容易在測試建立時，把執行緒內的工作抽成函式再測試，並在回報說明。
4. 沒有 `leftovers` 時 `can_recycle` 是 `false`。
5. 清單超過上限時 `more` 的數量正確，而且訊息放得進 `MAX_LINE`。`Recycled` 也要測試。

6. `serve_recycle` 使用行程內的管道和測試的 `Bin`。分別驗證管道關閉時不移動、只收到其他訊息之後管道關閉時不移動、收到 `RecycleKept` 時移動並回覆，以及收到要求之後管道關閉時照樣做完。

`tests/uninstall_worker.rs`：

1. 修改過一個檔案再解除安裝。結果的 `can_recycle` 是 `true`。直接丟棄 `RemoteRecycle` 之後，寫檔程式結束，結束碼是 0，修改過的檔案仍然存在而且內容不變，資料夾內沒有 `.dew-keep-` 開頭的檔案。既有的「使用者改過的檔案留著」可以擴充成這個測試。
2. 沒有保留檔案時 `can_recycle` 是 `false`，寫檔程式自行結束。

`ui_shots.rs`：`11-uninstall-done-kept` 改成有按鈕的畫面，另外新增等待中、全部移走、部分保留、只剩資料夾、全部無法移動、無法確認六個場景。編號接在現有最大的編號之後。

## 做完長什麼樣子

- 下列指令全部通過，沒有新增 `#[allow]`。
- 安裝流程、無訊息解除安裝和桌面捷徑的行為沒有改變。

## 要跑的指令

每個指令都要設定時間上限。

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1 <相關測試名稱的一部分>
cargo run --release --example ui_shots -p stub -- ../實驗/24-移除修改過的檔案/ui-shots
```

完整的測試由 Opus 執行。

## 審查時會特別檢查

- 沒有任何路徑會在使用者按下按鈕之前移動檔案。
- 管道關閉、讀取失敗和帳號不同時不移動檔案。
- 訊息不包含路徑、檔名或數量，寫檔程式不使用訊息提供的任何資料。
- `ShellBin` 在使用它的執行緒建立，測試沒有使用它。
- 視窗關閉之後會等待移動做完。
- `Leftovers` 只使用一次。

## 不要做的事

- 不要 commit，不要修改文件。
- 不要在這台電腦執行真正的移到資源回收筒，也不要開啟解除安裝視窗並按下按鈕。
- 不要加入「復原」按鈕或確認視窗。
- 不要永久刪除任何檔案。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。

## 結果（2026-12-29）

- Opus 逐行審查了全部的改動，沒有發現按下按鈕之前會移動檔案的路徑。審查之後補上 `serve_recycle` 的測試，並允許修改 `ui/shots.rs`，因為原本的場景無法表示按過按鈕的畫面。
- fmt、clippy 和全部的測試通過，stub 執行 1050 個測試。
- 在 Windows 11 25H2 虛擬機以滑鼠操作真正的解除安裝程式，並使用真正的資源回收筒。下列情況都符合預期，沒有檔案遺失，沒有留下永久連結，關閉視窗之後也沒有留下執行中的程式。
  - 目前使用者範圍有五種情況，包括全部移走、沒有按下按鈕就關閉、資料夾含有使用者的檔案、資源回收筒設定為直接刪除，以及按下之後立刻關閉視窗。
  - 所有使用者範圍有兩種情況，包括全部移走和沒有按下按鈕就關閉。
  - `same_user_as` 對同一個帳號傳回 `true`，對另一個帳號的行程傳回 `false`。
- 第一次執行時，剛開機的虛擬機沒有完成滑鼠拖曳，解除安裝因此沒有開始，前兩種情況沒有通過。測試增加等待時間之後重跑這兩種情況，兩種都通過。
- 沒有測試在權限確認視窗輸入另一個帳號的完整流程，也沒有測試 Windows 10。
