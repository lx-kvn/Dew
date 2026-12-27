# 167：檢查更新的畫面

- 狀態：完成（commit `feat(packager): 新增檢查更新的畫面`）。使用者在 2026-12-27 確認了畫面和 README
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus 逐行審查，畫面由使用者確認
- 依賴：166
- 相關：路線圖「檢查 Dew 的更新」、任務單 119、[Issue 6](https://github.com/lx-kvn/Dew/issues/6)

## 要做什麼

在「設定」面板加入自動檢查的開關、目前的版本和「檢查更新」按鈕。查到新版本時，在歡迎頁的「設定」按鈕上方顯示一行文字，按下後以瀏覽器開啟下載頁。使用者選擇了這個位置，歡迎頁平常不改變。

## 要改的檔案

- `crates/packager/src/main.rs`、`window.rs`、`view.rs`、`welcome.rs`、`texts.rs`
- `crates/packager/src/update.rs`，只新增 `check_file`
- 以上檔案的測試，並移除 166 加入的 `#[allow(dead_code)]`

## 1. 狀態：`view.rs`

```rust
/// 檢查更新的狀態。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    Latest,
    Failed,
    /// 可以下載的版本。
    Newer(String),
}
```

- `App` 新增 `auto_update: bool`、`knob_update: Spring`（數值和 `knob_desktop` 相同）、`update: UpdateState` 和 `update_manual: bool`。
- `Hit` 新增 `AutoUpdate`、`CheckUpdate` 和 `Download`。`AutoUpdate` 加入 `is_switch`。
- `begin_update_check(&mut self, manual: bool) -> bool`：目前是 `Checking` 時，`manual` 是 `true` 就把 `update_manual` 設為 `true`，並傳回 `false`。其他情況把狀態改為 `Checking`、記住 `manual`，並傳回 `true`。
- `finish_update_check(&mut self, result: Result<Checked, CheckError>)`：不是 `Checking` 時忽略。`Newer` 一律記住。`Latest` 和錯誤只在 `update_manual` 是 `true` 時變成 `Latest` 和 `Failed`，否則變成 `Idle`。
- 已經找到新版本之後再手動檢查而失敗時，狀態恢復成原本的 `Newer`，不顯示失敗。因此 `App` 要記住檢查之前的版本。
- 開啟「設定」面板時，`Latest` 和 `Failed` 變成 `Idle`。`Checking` 和 `Newer` 不改變。
- 改變語言時不改變狀態，文字在繪製時依照目前的語言產生。
- `enabled`：`CheckUpdate` 在 `Checking` 時是 `false`，`Download` 只在 `Newer` 時是 `true`。
- `CheckUpdate` 取得鍵盤焦點之後變成停用時，焦點留在原位。檢查結束之後可以再按一次。繪製焦點框的條件不變。

## 2. 版面：`welcome.rs`

面板的四個邊改為 `rect(100.0, 108.0, 460.0, 372.0)`，其他位置如下。

| 項目 | 位置 |
|---|---|
| 標題 | `rect(124, 128, 436, 154)` |
| 語言的文字 | `rect(124, 172, 220, 202)` |
| 語言下拉欄位 | `rect(228, 172, 436, 202)` |
| 「自動檢查更新」文字 | `rect(124, 214, 384, 238)` |
| 開關的軌道 | `rect(396, 214, 436, 238)` |
| 開關的點擊範圍和焦點框 | `rect(124, 214, 436, 238)` |
| 版本的文字 | `rect(124, 250, 270, 282)` |
| 「檢查更新」按鈕 | 右緣 436，`250` 到 `282`，寬度以 `done_rect` 相同的方式計算，最少 88 |
| 檢查結果 | `rect(124, 288, 436, 306)` |
| 「完成」 | 上緣 320，下緣 352，其他和現在相同 |
| 「無法儲存設定」 | `rect(124, 327, 完成的左緣 - 12, 345)` |
| 歡迎頁的新版本 | `rect(32, 374, 218, 398)`，文字置中 |

- `done_rect` 估計寬度的部分取出成共用的函式，讓兩個按鈕使用。
- 結果列在 `Newer` 時顯示和歡迎頁相同的文字，也可以點擊（`Hit::Download`）。點擊範圍是整列。
- 歡迎頁只在 `Newer` 而且面板關閉時可以點擊 `Hit::Download`。面板開啟時，`Hit::Download` 只存在於面板。
- `layout` 的參數增加檢查更新的狀態。
- Tab 的順序，面板是語言、自動檢查更新、檢查更新、下載（`Newer` 時）、完成。歡迎頁是選擇資料夾、開啟設定檔、下載（`Newer` 時）、設定，然後是清單。

## 3. 繪製

- 開關使用 `App::draw_switch`，包含按住時拉長、滑過的顏色和鍵盤焦點。面板淡入淡出時，開關的透明度和面板相同。`draw_switch` 在 `App`，面板在 `Welcome`，所以由 `App` 在畫完面板之後畫開關。不要複製一份開關的畫法。
- 說明「四個開關」的注釋改成五個。
- 版本的文字使用 `fonts.field` 和 `t.sub`。
- 「檢查更新」使用次要按鈕的樣式。停用時文字使用 `t.sub`，不顯示滑過的顏色。
- 結果列使用 `fonts.label` 和 `t.sub`。`Failed` 使用 `t.danger_text`。`Newer` 使用 `t.accent_text`，因為 ADR-0014 規定連結的文字使用這個顏色。
- 歡迎頁的新版本使用 `fonts.button` 和 `t.accent_text`，滑過時顯示和「設定」相同的底色和圓角，鍵盤焦點框也相同。
- `Newer` 的版本最長可以是 41 個字元。文字放不下時以 `fonts.fit` 或現有的省略方式處理，不可以超出範圍或換行。

## 4. 文字：`texts.rs`

| 名稱 | tw | cn | en | ja |
|---|---|---|---|---|
| `AUTO_UPDATE` | 自動檢查更新 | 自动检查更新 | Check for updates automatically | アップデートを自動的に確認 |
| `VERSION_LABEL` | 版本 {v} | 版本 {v} | Version {v} | バージョン {v} |
| `CHECK_UPDATE` | 檢查更新 | 检查更新 | Check for Updates | アップデートを確認 |
| `UPDATE_CHECKING` | 正在檢查更新… | 正在检查更新… | Checking for updates… | アップデートを確認中… |
| `UPDATE_LATEST` | 已是最新版本。 | 已是最新版本。 | Dew is up to date. | 最新バージョンです。 |
| `UPDATE_FAILED` | 無法檢查更新。請確認網路連線。 | 无法检查更新。请确认网络连接。 | Couldn’t check for updates. Check your internet connection. | アップデートを確認できません。ネットワーク接続を確認してください。 |
| `UPDATE_NEWER` | 可以下載 {v} | 可以下载 {v} | {v} is available | {v} をダウンロードできます |
| `UPDATE_OPEN_FAILED` | 無法開啟瀏覽器。 | 无法打开浏览器。 | Couldn’t open the browser. | ブラウザーを開けません。 |

英文的 `Dew` 照現有文字使用產品名稱的方式處理。現有的欄位名稱如果已經有相同的文字，就使用現有的，並在回報中說明。`UPDATE_FAILED` 的日文放不下時改成「アップデートを確認できません。」，並在回報中說明。

## 5. 動作：`window.rs`

- 新增 `WM_UPDATE`（`WM_APP + 6`）和存放結果的 `UPDATE_INBOX`，做法和 `WM_LOADED` 相同。收到訊息時呼叫 `finish_update_check` 並重畫。
- `start_update_check(hwnd, manual)`：`begin_update_check` 傳回 `true` 時開一條背景執行緒，呼叫 `update::check(env!("CARGO_PKG_VERSION"))`，再傳送訊息。無法建立執行緒時直接以 `CheckError::Network(0)` 結束。不可以在畫面的執行緒連線。視窗關閉時不等待這條執行緒。
- 視窗顯示之後檢查是否要自動檢查。以設定檔的 `update_check_due` 判斷，現在的時間取自 `SystemTime`。先把這次的時間寫入 `last_update_check`，成功之後才開始。寫入失敗或沒有設定檔時不檢查。以 `--open` 開啟時同樣適用。這項動作不可以延後第一個畫面。
- 按下「自動檢查更新」時切換 `auto_update`，立即播放動畫並儲存。儲存失敗時恢復原本的狀態，並設定 `save_failed`。打開開關時不立即檢查。沒有設定檔時視為儲存失敗，和語言相同。
- 按下「檢查更新」時呼叫 `start_update_check(hwnd, true)`。手動檢查不寫入 `last_update_check`。
- 按下 `Hit::Download` 時以 `update::download_url` 取得網址，再以 `ShellExecuteW` 的 `open` 開啟。只可以開啟這個函式傳回的網址。傳回值小於或等於 32 時顯示 `UPDATE_OPEN_FAILED`，面板開啟時顯示在 `save_failed` 的位置，歡迎頁使用現有的 `reject`。
- 空白鍵和 Enter 的行為沿用現有的按鈕和開關。

## 6. 截圖和手測用的參數

`main.rs` 新增不公開的參數 `--update-json <檔案>`。指定時，檢查更新改為讀取這個檔案，不連線。注釋說明它給截圖和手測使用。

```rust
/// 給截圖和手測用：從檔案讀取發布清單，不連線。
pub fn check_file(path: &Path, current: &str) -> Result<Checked, CheckError>;
```

讀取失敗時是 `Network(0)`，超過 1 MB 時是 `TooLarge`，其他部分使用 `pick`。

## 測試

- `begin_update_check` 和 `finish_update_check` 的每一種組合，包含自動檢查失敗時是 `Idle`、自動檢查進行中按下手動檢查、已經有新版本時手動檢查失敗，以及沒有開始就收到結果。
- 開啟面板時 `Latest` 和 `Failed` 會清除，`Newer` 不會。
- 兩種頁面在每一種狀態下的 Tab 順序和 `layout`。`Download` 在沒有新版本時不存在，面板開啟時歡迎頁的位置不能點擊。
- `Checking` 時不能按「檢查更新」，焦點仍然在這個按鈕。
- 現有檢查文字寬度、元件不重疊和不超出面板的測試，加入新的項目和四種語言。
- 開關的點擊範圍是整列，按住時的行為和其他開關相同。
- `check_file`：正常、檔案不存在、太大。
- 沒有任何測試連線到網際網路或開啟瀏覽器。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p packager`

## 不要做的事

- 不要 commit，不要修改 `docs/` 和 README。
- 不要下載檔案，不要自動開啟瀏覽器。
- 歡迎頁在沒有新版本時，畫面不可以有任何改變。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 結果

- 英文和日文的 `UPDATE_FAILED` 在結果列放不下，所以英文改成「Couldn’t check for updates. Check your connection.」，日文改成「アップデートを確認できません。」。
- 版本很長時，歡迎頁的日文會在結尾顯示「…」，面板的結果列則會顯示完整的文字。
- 以 `--update-json` 拍攝淺色、深色和三種語言的截圖，並實際連線到 GitHub 查詢一次，結果是「已是最新版本。」。設定檔使用暫存的位置。
- `Dew.exe` 從 891,392 位元組增加到 941,568 位元組。
- 在旁邊放滿假 DLL 的資料夾執行 `Dew.exe` 和實際查詢，都沒有載入假 DLL。
- 還沒有實際按下下載連結開啟瀏覽器。

## 使用者手動測試（2026-12-27）

使用者在虛擬機操作 `Dew.exe`。檢查更新、輸入中文、空白鍵，以及製作和安裝的流程都正常，另外回報下列兩點。改法由使用者決定之後再開單。

- 「設定」中的「可以下載 0.3.0」看不出來可以按。它的外觀和一般說明文字相同，滑鼠移到上面時也沒有變化。
- 以 `.dew.json` 開啟之後無法更換要打包的資料夾。「選擇其他資料夾」會清除全部資料並回到歡迎頁，拖入其他資料夾則會當成新的 App。設定檔記錄的資料夾已經移動或刪除時，視窗無法開啟這個設定檔。命令列可以用 `--source` 更換，視窗沒有對應的功能。
