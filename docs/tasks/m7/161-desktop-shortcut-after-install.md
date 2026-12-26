# 161：安裝完成之後移除或重新建立桌面捷徑

- 狀態：完成（commit `feat(stub): 安裝完成之後可以移除或重新建立桌面捷徑`）
- 危險區：是。這張單讓有系統管理員權限的寫檔程式在安裝完成後接受訊息，並刪除桌面的檔案
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：151、159
- 相關：ADR-0020 第 8 節、ADR-0015 第 2 節、[Issue 1](https://github.com/lx-kvn/Dew/issues/1)

## 要做什麼

提供完成畫面的勾選框需要的功能。安裝完成之後，可以移除或重新建立這一次安裝建立的桌面捷徑。所有使用者範圍由仍在執行的寫檔程式處理。

這張單不修改畫面。勾選框由下一張單加入。

## 要改的檔案

- `crates/stub/src/ops/desktop.rs`
- `crates/stub/src/install.rs`、`crates/stub/src/install/desktop.rs`
- `crates/stub/src/elevated/msg.rs`、`remote.rs`，以及 `elevated.rs` 的匯出
- `crates/stub/src/main.rs`，只修改 `run_install_worker`、`finished_of`、`ui_outcome`、`fit_finished` 和 `drive_install` 周圍需要配合的部分
- 以上檔案的測試，以及 `crates/stub/tests/worker.rs`
- 其他建立 `InstallReport` 或 `Finished::Installed` 的測試，只補上新的欄位

## 1. 操作：`ops/desktop.rs`

```rust
/// 安裝完成之後移除或重新建立桌面捷徑（ADR-0020 第 8 節）。不寫日誌。
/// 傳回操作之後桌面是否有名稱為 `name` 的項目。
pub(crate) fn set_present(roots: &AllowedRoots, name: &str, target: &Path, present: bool) -> io::Result<bool>;
```

- `present` 是 `false` 時，行為和 `undo_create` 相同。`present` 是 `true` 時，行為和 `undo_remove` 相同。這兩個函式已經處理重新導向點、實際位置、同名資料夾和同名檔案，不要另外撰寫刪除或建立的程式。
- `present` 是 `true` 而 `target` 不是存在的一般檔案時，不建立捷徑，直接以 `exists` 查詢實際的狀態。使用者可能在完成畫面開啟時解除安裝，這時建立的捷徑會指向不存在的程式，之後也沒有人移除它。這一項在審查時補上。
- 結果是 `Outcome::Failed` 或 `Outcome::Refused` 時傳回錯誤。其他結果以 `exists` 查詢實際的狀態。

不寫日誌的原因是，移除捷徑等同使用者自行刪除。日誌仍然記錄 Dew 建立過這個捷徑，所以解除安裝和更新都依照 ADR-0020 第 4 節的規則處理。

## 2. 安裝核心

- `InstallReport` 新增 `pub desktop_shortcut: Option<DesktopShortcut>`。只有這一次安裝的 `desktop::create` 傳回 `Created::Created` 時是 `Some`。沒有更動、已有同名項目、沒有桌面或建立失敗時都是 `None`。
- 型別如下。欄位不公開，只能由安裝核心建立。

```rust
/// 這一次安裝建立的桌面捷徑。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopShortcut { name: String, target: PathBuf, install_dir: PathBuf, app_id: String }

impl DesktopShortcut {
    /// 移除或重新建立捷徑，傳回之後的實際狀態。會讀寫檔案，不可以在畫面執行緒呼叫。
    pub fn set_present(&self, env: &Env, present: bool) -> io::Result<bool>;
}
```

- `set_present` 以 `AllowedRoots::for_run` 重新建立允許的根。
- 建立 `.lnk` 需要 COM。確認 `save_link` 在任何執行緒都可以呼叫。如果它需要呼叫的人先初始化，就依照現有的做法處理。

## 3. 管道的訊息

- `ToWorker` 新增 `DesktopShortcut { present: bool }`。修改型別的說明，寫出這是 ADR-0020 第 8 節的例外。訊息不可以包含檔名、路徑或目標。
- `ToUi` 新增 `DesktopShortcut { present: bool }`，代表操作之後的實際狀態。操作失敗時，以 `ops::desktop::exists` 查詢實際的狀態再回覆。查詢也失敗時，回覆和要求相反的值。
- `Finished::Installed` 新增 `desktop_shortcut: bool`，代表完成之後可以傳送上述訊息。`Finished` 不再是最後一則訊息，說明要一起修改。

## 4. 寫檔程式：`run_install_worker`

- 接收執行緒收到 `Cancel` 時設定取消旗標並繼續接收。管道關閉或讀取失敗時設定旗標並結束。
- 接收執行緒把 `DesktopShortcut` 傳給主執行緒，例如以 `mpsc`。安裝完成之前收到的一律忽略。
- 送出 `Finished` 並呼叫 `path_env::notify` 之後，只有 `InstallReport::desktop_shortcut` 是 `Some` 時才繼續等待訊息。每收到一則就呼叫 `set_present`，寫入記錄，再回覆結果。
- 管道關閉時結束。已經收到的訊息要先處理完。結束代碼不受影響。
- 其他情況和現在相同，送出結果之後立即結束。
- 等待期間不可以持有日誌或安裝資料夾中任何檔案的 handle，因為使用者可能在完成畫面開啟時從「設定」解除安裝。

## 5. 安裝畫面端：`remote.rs`

`drive` 的傳回值改成下列型別：

```rust
/// 寫檔程式的結果。
pub struct Driven {
    pub finished: Finished,
    /// 寫檔程式仍在等待桌面捷徑的訊息時是 `Some`。丟棄它會關閉管道，寫檔程式隨之結束。
    pub desktop: Option<RemoteDesktop>,
}

impl RemoteDesktop {
    /// 要求移除或重新建立捷徑，等待並傳回實際的狀態。會等待，不可以在畫面執行緒呼叫。
    pub fn set_present(&mut self, present: bool) -> io::Result<bool>;
}
```

- `desktop_shortcut` 是 `true` 時不等待寫檔程式結束，立即傳回。其他情況維持現在的等待。
- `set_present` 最多等待 10 秒。逾時、斷線或收到其他訊息都是錯誤，之後再呼叫也一律傳回錯誤，避免把延遲的回覆當成下一次的結果。
- 管道的兩端都要關閉，寫檔程式才會收到斷線。接收執行緒也持有管道，它正在讀取時，丟棄 `RemoteDesktop` 不一定能讓管道關閉。確認目前的 `Conn` 和 `Sender` 如何關閉，讓丟棄之後寫檔程式在 2 秒內結束，而且接收執行緒也會結束。以測試確認。
- `drive_install` 這張單先丟棄 `desktop`。下一張單才會使用它。
- 安裝畫面的行程意外結束時，系統會關閉管道，寫檔程式同樣會結束。

## 測試

`ops/desktop/tests.rs`：

- 移除之後檔案不存在，傳回 `false`。重新建立之後存在，目標正確，傳回 `true`。
- 捷徑已經不存在時移除，傳回 `false`。捷徑已經存在時建立，內容沒有改變，傳回 `true`。
- 移除之後使用者放入同名的檔案，再重新建立時不覆寫，傳回 `true`。
- 同名的項目是資料夾時，移除不刪除它，傳回 `true`。
- 目標不存在或是資料夾時，重新建立不建立捷徑，傳回 `false`。

`install/tests.rs`，兩種範圍都測試：

- 第一次安裝建立捷徑時是 `Some`。桌面已有同名檔案、`desktop_shortcut` 是 `false`、建立失敗時都是 `None`。
- 更新時捷徑沒有改變是 `None`。舊版沒有捷徑而新版有時是 `Some`。以相同版本重新安裝，而且捷徑已被刪除時是 `Some`。
- 完成後移除捷徑，日誌內容沒有改變，更新到新版時不重新建立，解除安裝成功。
- 完成後移除再重新建立，解除安裝會刪除捷徑。

`elevated/tests.rs`：

- 新訊息可以編碼和解碼，內容只有 `msg` 和 `present`。
- 以同一個行程中的模擬寫檔程式，確認 `set_present` 的傳回值、逾時和斷線之後再次呼叫的結果。逾時的測試要能縮短等待時間。

`tests/worker.rs`，使用真的寫檔程式和 `--test-env`：

- 安裝之後要求移除，捷徑不存在，再要求建立，捷徑存在。寫檔程式在這段期間仍在執行。
- 丟棄 `desktop` 之後，寫檔程式在 2 秒內結束，結束代碼是 0。
- 送出移除的要求之後立即關閉管道，捷徑仍然會被移除，寫檔程式結束。
- 沒有桌面捷徑的安裝檔，寫檔程式送出結果之後自行結束，和現在相同。
- 完成之後收到 `Cancel`，安裝結果沒有改變。
- 寫檔程式等待期間執行解除安裝，結果是成功。之後要求建立捷徑，傳回 `false`，桌面沒有捷徑。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 審查時會特別檢查的地方

- 從管道收到的內容只有一個布林值，不能影響檔名、路徑和目標。
- 只有這一次安裝建立的捷徑才能操作。
- 安裝失敗、取消和還原的流程沒有改變。
- 每一種關閉的順序都不會留下有系統管理員權限的行程。

## 不要做的事

- 不要修改 `ui/`，也不要在畫面上加入任何東西。
- 不要修改日誌的格式，也不要在 commit 之後寫入日誌。
- 不要在本機要求權限提升。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
