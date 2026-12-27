# 170：更換要打包的資料夾並保留其他資料

- 狀態：完成（commit `feat(packager): 更換要打包的資料夾並保留其他資料`）。2026-12-27 在虛擬機操作取消、更換、沒有主程式、無法讀取、「進階」展開和資料夾不存在的情況，填寫的資料都保留，設定檔內容不變。過程中發現的兩個文字問題由任務單 171 處理。使用者在 2026-12-27 看過畫面並同意
- 危險區：否。不刪除檔案，也不修改打包的核心
- 建議模型：DeepSeek。免費額度用完時改用 Sonnet
- 審查：Opus 逐行審查，畫面由使用者確認
- 依賴：169，因為兩張單修改相同的檔案
- 相關：ADR-0010、`CONTEXT.md` 的「可讀 ID」

使用者在 2026-12-27 手動測試時指出，以 `.dew.json` 開啟之後無法更換要打包的資料夾。目前的「選擇其他資料夾」會清除全部資料並回到歡迎頁。設定檔記錄的資料夾不存在時，視窗無法開啟設定檔。使用者同意把這項功能放進 0.2.0。

## 要改的檔案（不在這裡的不要碰）

- `crates/packager/src/texts.rs`
- `crates/packager/src/form.rs`
- `crates/packager/src/view.rs`
- `crates/packager/src/window.rs`
- `crates/packager/src/dialog.rs`

## 1. 底下的一排

由左至右是「返回」、資料夾資訊、「變更資料夾」、「製作安裝檔」，高度和垂直位置不變。

- `Hit::Reset` 保留，行為不變，仍然清除資料並回到歡迎頁。按鈕文字改用 `texts::BACK`。`reset_rect` 的左緣是 32，寬度是 `text_button_width(texts::BACK.get(lang), 64.0)`。
- 新增 `Hit::ChangeFolder`。文字常數 `RESET` 改名為 `CHANGE_FOLDER`，內容是繁中「變更資料夾」、簡中「更改文件夹」、英文「Change」、日文「変更」。英文和日文使用較短的寫法，因為完整的文字放不進同一排，而按鈕的左邊就是資料夾名稱。
- 新增 `change_folder_rect(dy, lang)`，右緣是 `make_rect(dy, lang).left - 8.0`，寬度是 `text_button_width(文字, 64.0)`。
- `info_rect` 的右緣改成 `change_folder_rect(dy, lang).left - 12.0`。
- `SOURCE_STATS` 的英文改成「Files: {count} ({size})」，日文改成「{count} ファイル（{size}）」，中文不變。
- 資料夾名稱和檔案數兩行都以 `fonts.fit(…, 1)` 縮短，避免超出範圍。
- 兩個新按鈕都是次要按鈕。`tab_stops` 的填資料頁在 `Hit::Round` 之後依序是 `Hit::Reset`、`Hit::ChangeFolder`、`Hit::Make`。`Hit::Reset` 原本不在順序中，這次一起加入。

## 2. 更換資料夾

- `dialog::pick_folder` 新增參數 `start: Option<&Path>`，做法和 `pick_save` 的 `dir` 相同，找不到資料夾時使用系統的預設位置。歡迎頁傳 `None`。
- `do_action` 收到 `Hit::ChangeFolder` 時，以目前來源資料夾的上一層開啟對話框。取消時不改變任何項目。
- 選好之後，在背景執行緒以 `builder::scan` 掃描。掃描期間顯示現有的讀取中頁，`form`、`source`、`config` 和「進階」的展開狀態都要保留。
- `form.rs` 新增 `pub fn change_source(&mut self, scan: &Scan)`：
  - `source` 改成 `scan.source`。
  - `main` 不變，`main_ok` 重新計算。找不到原本的主程式時不自動選擇其他檔案，由現有的紅字提示使用者重選。
  - 版本以 `guess_version` 重新讀取，讀不到時是空字串。
  - `name_touched` 是 `false` 時重新推測名稱，可讀 ID 再以 `id.follow` 處理，和 `set_main` 相同。`main_ok` 是 `false` 時不重新推測名稱。
  - `path_exe` 不變，`path_ok` 重新計算。
  - 發行者、可讀 ID、圖示、圓角、範圍、桌面捷徑、著作權和資料夾名稱都不變。
- `App` 新增：
  - `pub fn begin_change(&mut self, name: String)`：記住「進階」是否展開，再換到讀取中頁。
  - `pub fn finish_change(&mut self, result: std::result::Result<Scan, String>)`：回到填資料頁，恢復「進階」的展開狀態，不播放動畫。成功時呼叫 `change_source`、更換 `source`、清除錯誤，並讓舊的預覽失效，做法和 `finish_loading` 相同。失敗時保留原本的全部資料，並在 `error` 顯示訊息。沒有在更換資料夾時忽略結果。
- `self.config` 不變，因此存檔對話框的預設資料夾仍然是設定檔所在的位置。
- 結果使用和 `Loaded` 不同的型別或列舉值傳遞，避免更換資料夾的結果被當成開啟新的資料夾。`WM_LOADED` 完成之後的 `fit_window`、`sync_edits`、`place_edits` 和 `request_preview` 都要執行。更換資料夾不會改變最近使用的清單。
- 拖入資料夾或設定檔的行為不變，仍然視為開啟新的 App。

## 3. 設定檔記錄的資料夾不存在

- 讀取設定檔成功，而且 `std::fs::metadata(&cfg.source)` 的錯誤是 `NotFound` 時，傳回新的結果，內容是設定檔的路徑和來源資料夾的路徑。其他錯誤維持現在的做法。
- 收到這個結果時，回到歡迎頁，並以 `texts::SOURCE_MISSING` 顯示錯誤。`{p}` 是資料夾的最後一段名稱。文字是：
  - 繁中「找不到資料夾「{p}」。請選擇 App 目前所在的資料夾。」
  - 簡中「找不到文件夹“{p}”。请选择应用当前所在的文件夹。」
  - 英文「The folder “{p}” can’t be found. Choose the folder that contains the app.」
  - 日文「フォルダー「{p}」が見つかりません。アプリのあるフォルダーを選択してください。」
- 畫面更新之後開啟選擇資料夾的對話框，`start` 是設定檔所在的資料夾。對話框不能在借用狀態時開啟。在 `WM_LOADED` 中先完成畫面，再以 `PostMessageW` 送出新的訊息 `WM_APP + 7`，由該訊息開啟對話框。送出之前先確認這個編號沒有使用。
- 取消時停在歡迎頁，錯誤文字保留。
- 選好之後，重新讀取設定檔，把 `source` 換成選擇的資料夾，再掃描。後續和正常開啟設定檔相同，包含最近使用的清單。掃描失敗時顯示現有的錯誤。
- 不修改原本的設定檔。新的位置在製作安裝檔時才會寫入，和目前相同。
- 從最近使用的清單開啟時也適用。

## 測試

- `form.rs`：更換到有相同主程式的資料夾，只有來源和版本改變。更換到沒有主程式的資料夾，`main` 不變，`can_make` 是 `false`。`path_exe` 不存在時顯示原因，再換回原本的資料夾時恢復。沒有修改過名稱時重新推測，修改過則不變。
- `view.rs`：更換成功和失敗之後的頁面、資料、錯誤和「進階」狀態。沒有在更換時忽略結果。更新 `進階_收起和展開的版面`、`按鈕放得下文字` 和 Tab 順序的測試。
- `view.rs`：四種語言都以 `count` 是 12345、`size` 是 999.9 MB 量測檔案數的文字，一行放得進 `info_rect`。`一行放不放得下` 原本要求檔案數和安裝位置在同一行，改以固定的寬度 245 測試這個函式。
- `window.rs`：`load` 讀取設定檔，來源資料夾存在、不存在，以及指定新的資料夾。新的資料夾中，載入的 `cfg.source` 是新的位置，磁碟上的設定檔內容不變。測試只使用暫存資料夾。
- `四種語言都不重疊` 的測試要通過。文字放不下時停止並回報需要的寬度，不要自行更換文字。

## 不要做的事

- 不要修改 `builder`、`ui` 和 `stub`。
- 不要增加相依套件，不要加 `#[allow(...)]`。
- 不要 commit，不要修改 `docs/` 和 README。

## 審查重點

- 更換失敗或取消時，使用者填寫的資料不會消失。輸入框中已經輸入的文字也要保留。
- 對話框開啟期間沒有借用狀態，對話框關閉之後也不假設頁面沒有改變。
- 舊的預覽結果不會顯示在新的資料夾上。
