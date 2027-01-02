# 216：製作期間可以取消

- 狀態：完成（commit 標題「製作安裝檔期間可以取消」）。實測從取消到停止不到 0.04 秒。使用者在 2027-01-02 試用並確認
- 危險區：否，但是取消之後會刪除未完成的檔案，所以由 Opus 逐行審查
- 建議模型：Sonnet
- 審查：Opus 逐行審查，畫面由使用者確認
- 依賴：215，只是為了避免同時執行檢查
- 相關：[Issue 15](https://github.com/lx-kvn/Dew/issues/15)、`docs/hig-gaps.md` 的 A7、`ui-copy` skill、`ui-design` skill

## 要做什麼

打包工具製作安裝檔時不能取消，也不能關閉視窗。這張單讓 `builder` 可以中途停止，並在製作中的畫面加上「取消」按鈕。取消之後回到填資料的頁面，填寫的內容都保留。

## 要改的檔案

- `crates/payload/src/write.rs`、`tests.rs`
- `crates/builder/src/lib.rs`、`error.rs`、`messages.rs`、`texts.rs`、`tests.rs`
- `crates/packager/src/make.rs`、`view.rs`、`window.rs`、`texts.rs`

命令列的行為不變。其他檔案需要修改時停下來回報。文件由 Opus 更新。

## 1. `builder`

```rust
/// 和 `build` 相同。`cancel` 變成真之後盡快停止，並傳回 `BuildError::Cancelled`。
pub fn build_cancellable(
    plan: &Plan,
    stub: &Stub,
    out: &Path,
    progress: &mut dyn FnMut(Progress),
    cancel: &AtomicBool,
) -> Result<Summary, BuildError>
```

- 現有的 `build` 改成以不會變成真的 `AtomicBool` 呼叫它，簽章不變。
- `BuildError` 新增 `Cancelled`。`Display` 是「已取消製作」。`build_message` 和 `build_details` 也要處理它，四種語言是「已取消製作。」「已取消制作。」「The installer creation was canceled.」「作成をキャンセルしました。」，`build_details` 傳回 `None`。
- 檢查 `cancel` 的時間如下。
  1. 函式開頭和掃描之後。
  2. 第一遍讀取時，每讀一塊（256 KB）檢查一次。
  3. 每處理一張圖片之前、讀取空殼之前、建立暫存檔之前。
  4. 寫負載時，`Counting::read` 每次讀取之前檢查。已經取消時傳回 `io::Error`，種類使用 `Other`。**不可以使用 `Interrupted`**，因為標準程式庫會自動重試。
  5. 寫入暫存檔的 `Write` 也要包一層，每次 `write` 和 `flush` 之前檢查。`write_payload` 在壓縮途中會定期呼叫 `flush`，見下一節。
  6. `sync_all` 之後、`fs::rename` 之前。改名之後不再檢查，因為安裝檔已經完成。
- 寫負載的途中傳回錯誤，而且 `cancel` 是真時，一律改成 `BuildError::Cancelled`。沒有取消時，錯誤和現在相同。
- 取消之後由現有的 `fs::remove_file(&tmp)` 刪除暫存檔。**不可以新增任何刪除檔案的程式，也不可以刪除 `out`。** 輸出的位置原本有檔案時，取消之後內容要和原本相同。刪除之前，暫存檔的所有 handle 都要關閉。

### `payload` 的壓縮

實作時實測，原本的做法從取消到停止約需 8.7 秒。`XzEncoder` 在釋放時會嘗試完成剩下的壓縮，而且多執行緒壓縮要等第一個約 24 MB 的區塊完成才會寫出資料。這張單改成由 `write.rs` 直接使用 `liblzma::stream::Stream`。

- 只修改 `xz_threads` 大於 0 的情況。0 仍然使用 `XzEncoder`，正式的程式不會使用這個值。
- `MtStreamBuilder` 加上 `timeout_ms(100)`，讓每次呼叫最多等待約 0.1 秒。逾時的呼叫可能沒有讀取或產生任何資料，這種情況要繼續呼叫，不可以當成錯誤，也不可以遺失輸入的資料。
- 新增私有的型別實作 `Write`，並提供 `finish(self)`。每次呼叫 `Stream` 之後，把產生的資料寫入 `w`，再呼叫一次 `w.flush()`。`finish` 以 `Action::Finish` 重複呼叫，到 `Status::StreamEnd` 為止。
- 發生錯誤時直接傳回，由 `Stream` 的釋放停止壓縮，不完成剩下的壓縮。
- `write_payload` 和 `write_payload_with` 的簽章不變。文件注釋要寫明壓縮途中會定期呼叫 `flush`，`flush` 傳回錯誤就會停止。
- 輸出必須和原本的做法逐位元組相同。

## 2. `make.rs`

- 新增 `pub enum MakeError { Cancelled, Failed(String) }`。`run` 增加參數 `cancel: &AtomicBool`，錯誤型別改成 `MakeError`。
- 取消時不寫入設定檔，也不加入最近使用。
- 安裝檔已經完成之後才要求取消時，照常寫入設定檔並傳回成功。

## 3. 畫面

### 版面

`WorkLayout` 新增 `cancel`。順序是圖示、標題、進度條、小字，再隔 24 放「取消」按鈕，高 `BTN_H`，寬 `button_width`，水平置中。關閉的提示移到按鈕下面，距離 8。整塊的高度計算到按鈕為止，不包含提示。標題、進度條和小字的相對位置不變。

### 行為

- 新增 `Hit::BuildCancel`，文字使用四種語言的「取消」「取消」「Cancel」「キャンセル」。現有的文字表有相同內容時直接使用。樣式是次要按鈕。
- `App` 新增 `cancelling: bool` 和 `pub fn request_cancel(&mut self) -> bool`。只有在 `Page::Working`、`cancelling` 是假而且 `finishing` 是 `None` 時，設成真並傳回真。
- `window.rs` 把 `Arc<AtomicBool>` 放在 `Res`，每次製作建立新的一個。`request_cancel` 傳回真時才設定它。
- `cancelling` 是真時，小字改成「正在取消…」「正在取消…」「Canceling…」「キャンセルしています…」，按鈕變成停用的樣式，進度條停在原位。
- 取得 `MakeError::Cancelled` 之後回到 `Page::Form`，欄位、分頁和捲動位置都不變，不顯示錯誤。輸入框要重新顯示，做法和失敗頁的「返回」相同。
- 取消來不及生效、安裝檔已經完成時，照常進入完成的頁面。取消之後才發生其他錯誤時，照常進入失敗的頁面。
- `finishing` 是 `Some` 時，按鈕是停用的樣式。進入完成頁時，按鈕和進度條一起淡出。
- Esc 等於「取消」。Tab 可以移到按鈕，空白鍵和 Enter 按下目前有焦點的按鈕。沒有焦點時 Enter 不做任何事。
- 製作中按關閉鈕時仍然不關閉視窗，提示的內容改成「取消製作後才能關閉。」「取消制作后才能关闭。」「Cancel the creation before closing this window.」「作成をキャンセルしてから閉じてください。」

## 測試

| 測試 | 預期結果 |
|---|---|
| `builder`：`開始前取消不建立任何檔案` | 傳回 `Cancelled`，輸出資料夾是空的 |
| `builder`：`第一遍讀取時取消` | 在第一次回報進度時取消，輸出資料夾是空的 |
| `builder`：`寫入負載時取消會刪除暫存檔` | 進度超過一半時取消，傳回 `Cancelled`，沒有 `.dew-tmp`，也沒有輸出檔 |
| `builder`：`取消之後保留原本的安裝檔` | 輸出的位置先放一個檔案，取消之後內容完全相同 |
| `builder`：`取消之後可以再次製作` | 相同的設定再做一次會成功 |
| `builder`：`取消之後很快停止` | 來源使用 64 MB 無法壓縮的資料，進度超過一半時取消，到函式傳回的時間記錄在回報中。測試以 5 秒為上限 |
| `builder`：`壓縮收尾時取消也很快停止` | 來源使用 16 MB 無法壓縮的資料，進度到達 100% 之後才取消，以 5 秒為上限。傳回 `Cancelled`，沒有暫存檔，也沒有輸出檔 |
| `payload`：`壓縮的輸出和 XzEncoder 相同` | 空的資料、小於一塊、剛好一塊和超過一塊的資料，輸出和以相同設定使用 `XzEncoder` 的結果逐位元組相同 |
| `payload`：`flush 失敗時停止壓縮` | 第一次 `flush` 就傳回錯誤，`write_payload` 傳回相同的錯誤，不會當掉 |
| `packager`：`取消之後不寫入設定檔` | 輸出資料夾是空的，錯誤是 `MakeError::Cancelled` |
| `packager`：`取消之後回到填資料頁並保留內容` | 欄位、分頁和捲動位置相同，`fail` 和 `error` 都是 `None` |
| `packager`：`取消只會要求一次` | 第二次的 `request_cancel` 傳回假 |
| `packager`：`已經完成時不能取消` | `finishing` 是 `Some` 時傳回假，按鈕停用 |
| `packager`：`取消來不及時進入完成頁` | `cancelling` 是真時收到成功的結果，最後是 `Page::Done` |
| `packager`：`製作中的內容不重疊` | 四種語言的所有矩形都在視窗內，也不重疊 |

現有的測試因為新的參數需要修改時，只改呼叫的方式。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
```

## 不要做的事

- 不要刪除暫存檔以外的檔案。
- 不要在取消之前詢問。
- 不要修改負載的格式和壓縮的設定。
- 不要 commit，也不要推送。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 審查重點

- 壓縮的迴圈在逾時、輸出緩衝區用完和輸入為空時都不會停住或遺失資料。

- 每一條取消的路徑都只刪除自己建立的暫存檔，原本的輸出檔保持不變。
- 每次製作使用自己的取消旗標，上一次的取消不會影響下一次。
- 沒有取消時，產生的安裝檔和修改前相同。
