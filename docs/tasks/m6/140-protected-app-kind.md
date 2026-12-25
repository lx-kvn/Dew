# 140：分辨以系統管理員權限執行的程式

- 狀態：完成（和這張單的狀態更新是同一個 commit）
- 危險區：是（`uninstall/in_use.rs`、`end_apps.rs`）
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：138
- 相關：ADR-0018 第 2 節、任務單 139

## 背景

任務單 139 的截圖顯示，以系統管理員權限執行的 App 被當成系統服務，畫面請使用者停止服務。畫面行程的權限不足時，Restart Manager 對這種 App 傳回的種類是 1000。真正的系統行程也是 1000。

## 要做什麼

`BusyKind` 新增 `Protected`，代表畫面行程沒有權限結束的 App。

- `kind_of` 改成 `fn kind_of(rm_type: i32, session: u32) -> BusyKind`。`session` 使用 `RM_PROCESS_INFO.TSSessionId`。
- 種類是 1000，而且 `session` 不是 0 也不是 `u32::MAX` 時，結果是 `Protected`。0 是系統服務使用的工作階段，`u32::MAX` 代表無法取得。其他對應不變。
- `merge` 的優先順序改成 `System`、`Explorer`、`Protected`、`Window`、`NoWindow`。
- `end_apps.rs` 的 `allowed` 遇到 `Protected` 時，處理方式與 `Explorer`、`System` 相同。Dew 不要求它結束，也不強制結束它。
- `busy_page` 在檔案總管的判斷之後，新增 `Protected` 的判斷。清單只列出 `Protected` 的項目。標題與「第一次」相同，一個程式使用 `TITLE_RUNNING`，多個程式使用 `TITLE_IN_USE`。說明使用 `MSG_FORCE_FAILED` 或 `MSG_FORCE_FAILED_MANY`。按鈕是「關閉」和「再試一次」，主要按鈕是「再試一次」。三個階段都使用這個畫面。
- 含有 `System` 時列出的項目加上 `Protected`。

`Protected` 的畫面不新增文字。

### 英文版的「Cancel」按鈕

第一次的畫面同時有「Close」和「Close and continue」，英文容易混淆。使用者在 2026-12-25 同意把前者改成「Cancel」。

- `ui/texts.rs` 在 `END_CONTINUE` 之前新增 `END_CANCEL { tw: "關閉", cn: "关闭", en: "Cancel", ja: "閉じる" }`。
- `busy_page` 只有同時顯示 `END_CONTINUE` 的畫面改用 `END_CANCEL`，動作仍然是 `Act::Done`，也仍然是次要按鈕。
- 共用的 `CLOSE` 和其他畫面都不變。

## 要改的檔案

`crates/stub/src/` 的 `busy.rs`、`uninstall/in_use.rs`、`end_apps.rs`、`ui/view.rs`、`ui/texts.rs`，以及它們的測試、`elevated/tests.rs` 的 JSON 測試和 `examples/ui_shots.rs`。

## 測試

| 名稱 | 內容 |
|---|---|
| `種類的對應` | 1000 搭配工作階段 0、1、2、`u32::MAX`，結果依序是 `System`、`Protected`、`Protected`、`System`。原有的種類搭配工作階段 1，結果不變。3 搭配 0 和 1 都是 `System` |
| `合併時系統的種類優先` | 加上 `Protected` 和 `Window` 的兩種順序，結果都是 `Protected`。加上 `Protected` 和 `Explorer` 的兩種順序，結果都是 `Explorer` |
| `種類可以來回轉換成json` | 加上 `Protected` |
| `權限不足的程式沒有結束的按鈕` | 檢查一個和多個程式的標題、說明、清單和按鈕。混合 `Window` 時只列出 `Protected`。三個階段相同 |
| `只有可以結束的種類才會動手` | 把 `allowed` 判斷清單的部分抽成不查詢 Windows 的函式，檢查 `Explorer`、`Protected`、`System` 都傳回 `Changed`，即使名稱在 `shown` 裡 |
| `英文版結束並繼續旁邊是取消` | 英文的第一次畫面，按鈕依序是「Cancel」和「Close and continue」。英文的 `Protected` 畫面，第一個按鈕仍然是「Close」 |

`ui_shots` 新增一個場景，編號接在既有場景之後，內容是一個 `Protected` 的程式。

## 要跑的指令

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、CLAUDE.md 規定的兩個測試指令。

## 審查重點

- `Protected` 不會登記到 `RmShutdown`，也不會呼叫 `TerminateProcess`。

## 不要做的事

- 不要啟用 `SeDebugPrivilege`，不要改由寫檔程式結束程式。
- 不要執行安裝檔，不要使用 `runas`，不要寫入 HKLM 和 Program Files，不要 commit。
- 單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
