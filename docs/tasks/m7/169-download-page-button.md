# 169：設定面板以按鈕開啟下載頁

- 狀態：完成（commit `feat(packager): 以按鈕開啟下載頁`）。2026-12-27 在虛擬機按下按鈕，瀏覽器開啟了正確的網址。使用者在 2026-12-27 看過畫面並同意
- 危險區：否
- 建議模型：DeepSeek。免費額度用完時改用 Sonnet
- 審查：Opus 逐行審查，畫面由使用者確認
- 依賴：167
- 相關：[Issue 6](https://github.com/lx-kvn/Dew/issues/6)、ADR-0014

使用者在 2026-12-27 手動測試時指出，「設定」中的「可以下載 0.3.0」看不出來可以按，並同意雛形的做法：查到新版本之後，「檢查更新」按鈕換成「開啟下載頁」，結果那一行改成一般的說明文字。

## 要改的檔案（不在這裡的不要碰）

- `crates/packager/src/texts.rs`
- `crates/packager/src/welcome.rs`
- `crates/packager/src/view.rs`

## 要做什麼

1. `texts.rs` 新增 `OPEN_DOWNLOAD`：繁中「開啟下載頁」、簡中「打开下载页」、英文「Open Page」、日文「ページを開く」。旁邊的說明文字已經寫出可以下載的版本，所以英文和日文使用較短的寫法。
2. `welcome.rs` 新增 `pub fn open_download_rect(lang: Lang) -> D2D_RECT_F`，內容是 `button_rect(texts::OPEN_DOWNLOAD.get(lang), 88.0, 250.0)`。
3. `welcome::layout` 在面板開啟時，`Newer` 只放 `(Hit::Download, open_download_rect(lang))`，不放 `Hit::CheckUpdate`。其他狀態只放 `Hit::CheckUpdate`。順序是語言、自動檢查、這個按鈕、完成。`update_result_rect()` 不再可以點。
4. `draw_panel` 依照相同的條件畫其中一個按鈕，兩個都是次要按鈕。結果文字在 `Newer` 時使用 `t.sub`。刪除結果文字外圍的焦點框，因為 `button` 已經會畫焦點框。
5. `App::tab_stops` 在面板開啟時，`Newer` 是語言、自動檢查、`Download`、`Done`，其他狀態是語言、自動檢查、`CheckUpdate`、`Done`。
6. 焦點跟著按鈕移動，只在 `settings_open` 時處理。
   - `finish_update_check` 之後狀態是 `Newer`，而且 `kfocus` 是 `CheckUpdate` 時，改成 `Download`。
   - `begin_update_check` 之後狀態是 `Checking`，而且 `kfocus` 是 `Download` 時，改成 `CheckUpdate`。
   - 面板關閉時不改變 `kfocus`，歡迎頁的藍字也使用 `Hit::Download`。
7. 歡迎頁的藍字不變。

## 測試

- 修改 `兩種頁面在每一種狀態的版面和_tab_順序`，依照第 3 點和第 5 點檢查。`Newer` 時，按鈕的中心是 `Download`，`update_result_rect()` 的中心是 `None`。
- 新增 `查到新版本時焦點移到開啟下載頁`：面板開啟，焦點在「檢查更新」，查詢結果分別是 `Newer`、`Latest` 和失敗，焦點分別是 `Download`、`CheckUpdate`、`CheckUpdate`。另外驗證第 6 點的第二項，以及面板關閉時焦點不變。
- 四種語言的 `OPEN_DOWNLOAD` 都放得進按鈕，而且按鈕不和 `version_rect()` 中實際的版本文字重疊。沿用現有測試量測「檢查更新」和版本文字的方式。

## 不要做的事

- 不要修改 `window.rs` 中開啟瀏覽器的程式，也不要修改網址的組成方式。
- 不要 commit，不要修改 `docs/` 和 README。

## 審查重點

- 檢查更新的按鈕和開啟下載頁的按鈕不會同時出現，也不會同時消失。
- 焦點不會停在畫面上沒有的按鈕。
