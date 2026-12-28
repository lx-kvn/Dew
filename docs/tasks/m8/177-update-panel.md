# 177：打包工具的更新畫面

- 狀態：完成（commit `feat(packager): 新增打包工具的更新畫面`）
- 危險區：是。這張單會啟動更新程式，並決定何時刪除更新資料夾
- 建議模型：Sonnet
- 審查：Opus 逐行審查。特別確認取消和啟動更新程式不會同時成功、每一種失敗都刪除更新資料夾，以及無法確認來源時不提供其他下載方式
- 依賴：173、174、175、176
- 相關：ADR-0021、`ui-copy` 和 `apple-design` skill、[Issue 6](https://github.com/lx-kvn/Dew/issues/6)

## 要做什麼

在打包工具加上「更新」按鈕、下載進度、失敗原因和完成的畫面，並接上任務單 173 到 176 的程式。使用者在 2026-12-28 看過可以操作的雛形，並同意這個流程。安裝期間的小視窗由任務單 178 製作。

流程如下。

1. 「設定」顯示「可以更新至 0.4.0」和「更新」按鈕。
2. 按下「更新」之後，面板換成下載進度，可以取消。
3. 下載和驗證完成之後，Dew 啟動更新程式並關閉。
4. 重新開啟的 Dew 顯示「已更新 Dew」或失敗的原因。

## 要改的檔案

- 新增 `crates/packager/src/update/flow.rs`，放背景工作和失敗原因的分類
- 新增 `crates/packager/src/update_panel.rs`，放更新面板的版面和畫法
- `crates/packager/src/update.rs`、`main.rs`、`window.rs`、`view.rs`、`welcome.rs`、`texts.rs`

`verify.rs`、`download.rs`、`folder.rs`、`installed.rs` 和 `updater.rs` 只可以移除已經不需要的 `#[allow]`。需要修改其他內容時停下來回報。完成後，任務單 173 到 176 加上的暫時 `#[allow(dead_code)]` 都要移除。`Outcome` 和測試使用的項目如果仍然需要，在回報中說明。

## 1. 可以更新的條件

- `update::can_install() -> Option<Scope>`。`verify::keys()` 是空的，或 `installed::scope()` 是 `None` 時傳回 `None`。
- `App` 建立之後設定一次，之後不重新檢查。按下「更新」時再檢查一次，因為開啟期間可能已經解除安裝。這時是 `None` 就顯示一般的安裝失敗。
- 不可以更新時，畫面和行為與 0.2.0 相同，也就是「可以下載 {v}」和「開啟下載頁」。
- 可以更新時：
  - 「設定」的文字改成 `UPDATE_AVAILABLE`，按鈕改成 `UPDATE_NOW`，不提供下載頁。
  - 歡迎頁的新版本使用相同的文字。按下之後開啟「設定」，並把鍵盤焦點放在「更新」，不直接開始下載。滑鼠操作時不顯示焦點框。

## 2. 背景工作

```rust
/// 更新失敗的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure { Network, Disk, Untrusted, Updating, InUse, Permission, Install, Incomplete }

/// 視窗可以使用的動作。
pub enum Remedy { Retry, DownloadPage, None }

impl Failure { pub fn remedy(self) -> Remedy; }
```

背景工作的順序如下。

1. 沒有指定版本時，先以 `update::check` 查詢。結果是最新版本時，關閉更新面板並開啟「設定」，顯示「已是最新版本」。查詢失敗是 `Network`。
2. `Place::create` 建立更新資料夾。結果是 `Busy` 時每 200 毫秒重試，最多 25 秒，因為剛才取消的工作可能還在等待伺服器。超過時間是 `Updating`。
3. 以 `download::manifest` 下載並驗證，然後把 `json` 和 `sig` 寫入 `MANIFEST` 和 `SIGNATURE`，並呼叫 `sync_all`。
4. 以 `Folder::create_file(SETUP)` 建立安裝檔，再呼叫 `download::setup`。
5. 關閉三個檔案。更新程式以只允許讀取的方式開啟它們，所以 Dew 不可以保留寫入的 handle。
6. 把狀態從「可以取消」改成「正在啟動」，成功之後才呼叫 `updater::launch`。
7. 通知視窗關閉。

- 每一次工作有自己的編號和取消旗標。視窗忽略編號不同的結果和進度。
- 取消和第 6 步使用同一個原子變數的 `compare_exchange`，所以只有一方會成功。取消成功之後，畫面立即回到「設定」，不等待背景工作結束。已經進入「正在啟動」時不能取消。
- 第 2 步之後的任何失敗和取消，都要先關閉檔案，再呼叫 `Folder::remove`。`LaunchError` 交還的資料夾也要刪除。刪除失敗時忽略，下次開啟時會再清除。
- 進度最多每 50 毫秒通知一次視窗，最後一次一定要通知。
- 無法建立執行緒時是 `Install`。

視窗關閉時的處理：

- 可以取消時，先取消再關閉，不等待背景工作。留下的檔案由下次開啟的 Dew 清除。
- 「正在啟動」時忽略關閉的要求，背景工作完成之後會自己關閉，或顯示失敗。

### 失敗原因

| 來源 | 原因 |
|---|---|
| `DownloadError::Network`、`Status`、`Redirect`、`Size`、`TimedOut` | `Network` |
| `DownloadError::Disk`、`DownloadError::Verify(VerifyError::Io)`、寫入檔案失敗、`FolderError::Io` | `Disk` |
| `DownloadError::Verify` 的其他內容 | `Untrusted` |
| `FolderError::Busy` | `Updating` |
| `FolderError::Unsafe`、`FolderError::Kept`、`LaunchError` | `Install` |
| `Outcome::Verify` | `Untrusted` |
| `Outcome::Exit(11)` | `InUse` |
| `Outcome::Exit(10)`、`Outcome::Declined` | `Permission` |
| `Outcome::Exit(1)`、`Exit(2)`、`Exit(12)` 到 `Exit(16)`、`Outcome::Start`、`Outcome::Failed` | `Install` |
| `Outcome::Exit(20)` 和其他結束代碼 | `Incomplete` |

`DownloadError::Cancelled` 不是失敗，不顯示任何訊息。`Outcome::Exit(0)` 是完成。

`Untrusted` 的 `Remedy` 是 `None`，因為帳號可能已經被盜用。`Incomplete` 是 `DownloadPage`，其他都是 `Retry`。下載頁只使用 `update::download_url(CARGO_PKG_VERSION)` 的網址。

## 3. 畫面的狀態

`App` 加上更新面板的狀態。面板開啟時 `settings_open` 是 `false`，兩者不會同時開啟。

| 狀態 | 標題 | 說明 | 進度條 | 按鈕 |
|---|---|---|---|---|
| 準備下載 | `UPDATE_DOWNLOADING` | `UPDATE_PREPARING` | 0 | 取消 |
| 下載中 | `UPDATE_DOWNLOADING` | `UPDATE_PROGRESS` | 實際進度 | 取消 |
| 正在啟動 | `UPDATE_STARTING` | 不顯示 | 滿 | 沒有 |
| 失敗 | `UPDATE_FAIL_TITLE` | 原因 | 沒有 | 關閉，以及 `Remedy` 的按鈕 |
| 完成 | `UPDATE_DONE` | `VERSION_LABEL` 和目前的版本 | 沒有 | 完成 |

- 進度的單位是 MB，除以 1048576，顯示一位小數。總數使用 `Update::size`。已下載的數字不可以大於總數。
- 失敗和完成按下「關閉」或「完成」之後回到歡迎頁。取消之後開啟「設定」。
- 「再試一次」使用原本的版本重新開始。由 `--update-result` 開啟的失敗沒有版本，所以從查詢開始。
- `--update-result` 有效時，視窗開啟就顯示對應的面板，沒有淡入。這時不執行自動檢查，等面板關閉之後才執行。
- 面板開啟時，後面的項目不能點，也不接受拖放。`accepts_input` 要包含這個條件。
- 鍵盤：Tab 只在面板的按鈕之間移動。Enter 執行主要按鈕。下載中的 Esc 是取消，失敗和完成的 Esc 是關閉。沒有按鈕時忽略。
- 失敗時，主要按鈕是 `Remedy` 的按鈕，沒有時是「關閉」。下載中的「取消」不是主要按鈕，所以 Enter 只在它有焦點時執行。

## 4. 版面和動畫

視窗是 560 × 460。更新面板的每一種狀態大小相同，避免切換狀態時移動。

| 項目 | 位置（左、上、右、下） |
|---|---|
| 面板 | 100、162、460、318 |
| Dew 圖示 | 124、182、168、226 |
| 標題 | 182、182、436、204 |
| 說明，最多三行 | 182、206、436、260 |
| 進度條，圓角 3 | 124、242、436、248 |
| 按鈕，高 32，右緣是 436，間距 12 | 上緣是 268 |

- 面板的底色、外框、圓角、背景變暗、按鈕和焦點框都使用設定面板的樣式。共用現有的 `Pen` 和按鈕的畫法，不要複製一份。
- 顏色只使用 `Theme`。進度條使用 `progress` 和 `track`。
- 標題使用現有的 16 左右、半粗體的字型。沒有合適的字型時，在 `Fonts` 加上一個。
- 從「設定」進入更新面板，以及取消後回到「設定」時，面板的外框以彈簧從目前的大小變成新的大小，參數是 `response` 0.3、`damping` 1.0。新的內容以 0.15 秒淡入，舊的內容立即消失。動畫可以隨時反轉。
- 減少動態時，外框直接改變，只保留淡入。
- 進度條追上新的進度時使用現有製作進度的方式，不會倒退。重新開始時從 0 開始。
- 四種語言的每一段說明都要在三行以內完整顯示，標題和按鈕都是一行。測試要使用實際的字型確認。

## 5. 文字

| 名稱 | 繁體中文 | 简体中文 | English | 日本語 |
|---|---|---|---|---|
| `UPDATE_NOW` | 更新 | 更新 | Update | アップデート |
| `UPDATE_AVAILABLE` | 可以更新至 {v} | 可以更新至 {v} | {v} is available | {v} にアップデートできます |
| `UPDATE_DOWNLOADING` | 正在下載更新 | 正在下载更新 | Downloading Update | アップデートをダウンロード中 |
| `UPDATE_PREPARING` | 正在準備下載… | 正在准备下载… | Preparing to download… | ダウンロードを準備中… |
| `UPDATE_PROGRESS` | {a} MB／{b} MB | {a} MB／{b} MB | {a} MB of {b} MB | {a} MB／{b} MB |
| `UPDATE_STARTING` | 正在準備安裝 | 正在准备安装 | Preparing to Install | インストールを準備中 |
| `UPDATE_DONE` | 已更新 Dew | 已更新 Dew | Dew Has Been Updated | Dew をアップデートしました |
| `UPDATE_FAIL_TITLE` | 無法更新 Dew | 无法更新 Dew | Couldn’t Update Dew | Dew をアップデートできません |
| `UPDATE_FAIL_NETWORK` | 無法下載更新。請確認網路連線。 | 无法下载更新。请确认网络连接。 | The update couldn’t be downloaded. Check your connection. | ダウンロードできませんでした。ネットワーク接続を確認してください。 |
| `UPDATE_FAIL_DISK` | 無法儲存更新檔案。請確認磁碟空間。 | 无法保存更新文件。请确认磁盘空间。 | The update couldn’t be saved. Check your disk space. | 保存できませんでした。ディスクの空き容量を確認してください。 |
| `UPDATE_FAIL_UNTRUSTED` | 無法確認更新的來源，因此未安裝。 | 无法确认更新的来源，因此未安装。 | The source of the update couldn’t be verified, so it wasn’t installed. | 提供元を確認できないため、インストールしませんでした。 |
| `UPDATE_FAIL_UPDATING` | 其他 Dew 視窗正在更新。 | 其他 Dew 窗口正在更新。 | Another Dew window is updating. | 別の Dew ウインドウがアップデート中です。 |
| `UPDATE_FAIL_IN_USE` | Dew 正在使用中。請結束其他 Dew 視窗和命令列，再試一次。 | Dew 正在使用中。请结束其他 Dew 窗口和命令行，再试一次。 | Dew is in use. Close other Dew windows and command lines, then try again. | Dew は使用中です。ほかのウインドウとコマンドラインを終了してください。 |
| `UPDATE_FAIL_PERMISSION` | 未取得系統管理員權限。 | 未获得管理员权限。 | Administrator permission wasn’t granted. | 管理者の権限を取得できませんでした。 |
| `UPDATE_FAIL_INSTALL` | 無法安裝更新。目前的版本沒有變更。 | 无法安装更新。当前版本没有更改。 | The update couldn’t be installed. The current version hasn’t changed. | インストールできませんでした。現在のバージョンは変更されていません。 |
| `UPDATE_FAIL_INCOMPLETE` | 更新未完成。請從下載頁重新安裝 Dew。 | 更新未完成。请从下载页重新安装 Dew。 | The update didn’t finish. Reinstall Dew from the download page. | 完了しませんでした。ダウンロードページから再インストールしてください。 |

取消、關閉、完成、再試一次和開啟下載頁優先使用現有的文字。沒有時，新增 `取消／取消／Cancel／キャンセル`、`關閉／关闭／Close／閉じる`、`再試一次／重试／Try Again／再試行`。

## 6. 截圖使用的參數

`update_test` 有設定時，才編譯內部參數 `--update-view downloading`。它顯示下載到 60% 的面板，不連線、不建立資料夾，也不啟動更新程式。發行版不可以有這個參數。其他狀態使用 `--update-result` 顯示。

## 7. 測試

- 失敗原因的對照表每一列都要測試，包含 `Exit(3)` 和 `Exit(0xC0000005)`。`Untrusted` 沒有重試，也沒有下載頁。
- 背景工作以暫存資料夾和本機伺服器測試。啟動更新程式的操作由測試替換，正式程式不可以有切換的參數。
  - 成功時，資料夾有三個內容正確的檔案，啟動剛好呼叫一次，呼叫時可以用只允許讀取的方式開啟三個檔案。
  - 簽章錯誤、下載中斷、取消和啟動失敗時，資料夾已經刪除，鎖定已經釋放。前三種沒有呼叫啟動。
  - 取消和啟動同時發生時，只有一方成功。以原子變數的函式測試兩種順序。
  - 資料夾忙碌時會等待，釋放之後繼續。等待期間可以取消。
- 編號不同的進度和結果不影響畫面。
- 可以更新和不可以更新時，「設定」和歡迎頁的文字、按鈕和按下的結果。
- 每一種狀態的按鈕、Tab 順序、Enter 和 Esc。
- 每一種狀態的項目都在面板內而且不重疊。四種語言的文字符合行數。
- 進度不倒退，也不超過總數。減少動態時外框直接到位。
- 「正在啟動」時不能取消，也不能關閉視窗。
- 現有的測試只可以因為這張單規定的行為改變而修改，並在回報中逐項說明。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p packager`
- 設定 `DEW_UPDATE_TEST_KEYS` 和 `DEW_UPDATE_TEST_PORT` 之後，再執行一次 `clippy` 和 `cargo test --locked -p packager`

不需要開啟視窗或截圖，由 Opus 執行。

## 不要做的事

- 不要 commit，不要修改 `docs/`、`crates/stub/` 和 `crates/ui/`。
- 不要新增相依套件。
- 測試不可以存取真正的 `%LOCALAPPDATA%\Dew`，也不可以啟動真正的更新程式。
- 不要改變檢查更新的時機，也不要自動開始下載。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。單子有錯誤時停下來回報。

## 審查結果

實作的模型回報，連線在下載途中中斷時，`download::setup` 傳回 `Verify(VerifyError::File)`，所以畫面會顯示「無法確認更新的來源」，而且不能重試。一般的網路中斷不可以顯示成來源有問題，因此允許這張單修改 `download.rs`：

- `fetch` 結束時，如果有 `Content-Length`，而且收到的內容比它少，傳回 `Network(0)`。這個規則也適用於 `update.json` 和簽章。
- `setup` 寫入的大小比 `update.json` 的大小少時，在驗證之前傳回 `Network(0)`。
- 大小正確但 SHA-256 不同時，仍然是 `Verify(VerifyError::File)`。
- 取消優先於這兩種錯誤。

Opus 已經逐行審查。取消和啟動更新程式使用同一個原子變數，所以只有一方會成功。建立資料夾之後的每一種失敗和取消都會關閉檔案，再刪除更新資料夾。全部自動檢查都通過。以測試金鑰編譯的版本截取了 12 張畫面，包含四種狀態中的下載中、完成和失敗，以及深色、英文和日文，沒有文字被截斷。

以下項目尚未驗證，留到虛擬機的完整更新測試：

- 「設定」的「更新」按鈕。它只在由安裝檔安裝的 Dew 中出現。
- 面板改變大小的動畫，需要使用者親手操作。
- 實際從 GitHub 下載，以及傳輸途中中斷。
