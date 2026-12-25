# 137：結束程式的畫面

- 狀態：完成（和這張單的狀態更新是同一個 commit）。英文的「Close」按鈕是否改成「Cancel」等使用者決定
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus，文字和畫面由使用者確認
- 依賴：135、136
- 相關：ADR-0018 第 1、2 節

## 畫面和文字

`{p}` 是程式名稱，`{n}` 是正在安裝或解除安裝的 App。繁體中文的文字如下，使用者在 2026-12-25 確認。其他語言在補細這張單時加上。

| 畫面 | 標題 | 說明 | 按鈕（粗體是主要按鈕） |
|---|---|---|---|
| 一個程式正在執行 | 「{p}」正在執行 | 必須結束「{p}」才能繼續。 | **結束並繼續**、關閉 |
| 多個程式正在執行 | 有程式正在使用「{n}」 | 必須結束下列程式才能繼續： | **結束並繼續**、關閉 |
| 等待一個程式結束 | 正在結束「{p}」 | 如果「{p}」詢問是否儲存變更，請先回應。 | 沒有按鈕 |
| 等待多個程式結束 | 正在結束程式 | 如果程式詢問是否儲存變更，請先回應。 | 沒有按鈕 |
| 一個程式沒有結束 | 無法結束「{p}」 | 請儲存變更並結束「{p}」，然後再試一次。強制結束會遺失未儲存的變更。 | **再試一次**、強制結束 |
| 多個程式沒有結束 | 無法結束部分程式 | 請儲存變更並結束下列程式，然後再試一次。強制結束會遺失未儲存的變更。 | **再試一次**、強制結束 |
| 只有沒有視窗的程式 | 與「正在執行」相同 | 請結束「{p}」，然後再試一次。強制結束會遺失未儲存的變更。 | **再試一次**、強制結束 |
| 強制結束沒有成功 | 無法結束「{p}」 | 「{p}」可能以系統管理員權限執行，或由其他使用者開啟。請結束「{p}」，然後再試一次。 | **再試一次**、關閉 |
| 檔案總管 | 檔案總管正在使用「{n}」 | 請關閉「{n}」的資料夾視窗，然後再試一次。如果仍然無法繼續，請重新啟動電腦。 | **再試一次**、關閉 |
| 系統服務 | 系統服務正在使用「{n}」 | 請停止「{p}」，或重新啟動電腦，然後再試一次。 | **再試一次**、關閉 |

- 每個畫面都可以按視窗右上角的關閉離開。等待時離開，不會再對程式採取動作。
- 程式都結束後，畫面回到進行中的樣子並接著更新或解除安裝。使用者已經按了「結束並繼續」，所以解除安裝不再倒數。
- 檔案總管對應 `BusyKind::Explorer`，系統服務對應 `BusyKind::System`。

## 文字

在 `ui/texts.rs` 的「程式正在執行或使用中」一節新增下列文字。`TITLE_RUNNING` 和 `TITLE_IN_USE` 繼續使用。`MSG_RUNNING_UNINSTALL`、`MSG_IN_USE_UNINSTALL`、`MSG_RUNNING_INSTALL`、`MSG_IN_USE_INSTALL` 不再使用，全部刪除。

| 名稱 | 繁中 | 簡中 | 英文 | 日文 |
|---|---|---|---|---|
| `END_CONTINUE` | 結束並繼續 | 退出并继续 | Close and continue | 終了して続行 |
| `RETRY` | 再試一次 | 重试 | Try again | 再試行 |
| `FORCE_END` | 強制結束 | 强制结束 | Force close | 強制終了 |
| `MSG_MUST_END` | 必須結束「{p}」才能繼續。 | 必须退出“{p}”才能继续。 | “{p}” must be closed before you can continue. | 続行するには、「{p}」を終了する必要があります。 |
| `MSG_MUST_END_MANY` | 必須結束下列程式才能繼續： | 必须退出以下程序才能继续： | These programs must be closed before you can continue: | 続行するには、次のプログラムを終了する必要があります: |
| `TITLE_ENDING` | 正在結束「{p}」 | 正在退出“{p}” | Closing “{p}” | 「{p}」を終了しています |
| `TITLE_ENDING_MANY` | 正在結束程式 | 正在退出程序 | Closing programs | プログラムを終了しています |
| `MSG_ENDING` | 如果「{p}」詢問是否儲存變更，請先回應。 | 如果“{p}”询问是否保存更改，请先响应。 | If “{p}” asks whether to save changes, respond to it first. | 「{p}」に変更の保存を確認するメッセージが表示された場合は、先に応答してください。 |
| `MSG_ENDING_MANY` | 如果程式詢問是否儲存變更，請先回應。 | 如果程序询问是否保存更改，请先响应。 | If a program asks whether to save changes, respond to it first. | 変更の保存を確認するメッセージが表示された場合は、先に応答してください。 |
| `TITLE_END_FAILED` | 無法結束「{p}」 | 无法退出“{p}” | “{p}” couldn’t be closed | 「{p}」を終了できませんでした |
| `TITLE_END_FAILED_MANY` | 無法結束部分程式 | 无法退出部分程序 | Some programs couldn’t be closed | 一部のプログラムを終了できませんでした |
| `MSG_END_FAILED` | 請儲存變更並結束「{p}」，然後再試一次。強制結束會遺失未儲存的變更。 | 请保存更改并退出“{p}”，然后重试。强制结束会丢失未保存的更改。 | Save your changes and close “{p}”, and then try again. Force closing discards unsaved changes. | 変更を保存して「{p}」を終了してから、もう一度お試しください。強制終了すると、保存されていない変更は失われます。 |
| `MSG_END_FAILED_MANY` | 請儲存變更並結束下列程式，然後再試一次。強制結束會遺失未儲存的變更。 | 请保存更改并退出以下程序，然后重试。强制结束会丢失未保存的更改。 | Save your changes and close these programs, and then try again. Force closing discards unsaved changes. | 変更を保存して次のプログラムを終了してから、もう一度お試しください。強制終了すると、保存されていない変更は失われます。 |
| `MSG_NO_WINDOW` | 請結束「{p}」，然後再試一次。強制結束會遺失未儲存的變更。 | 请退出“{p}”，然后重试。强制结束会丢失未保存的更改。 | Close “{p}”, and then try again. Force closing discards unsaved changes. | 「{p}」を終了してから、もう一度お試しください。強制終了すると、保存されていない変更は失われます。 |
| `MSG_NO_WINDOW_MANY` | 請結束下列程式，然後再試一次。強制結束會遺失未儲存的變更。 | 请退出以下程序，然后重试。强制结束会丢失未保存的更改。 | Close these programs, and then try again. Force closing discards unsaved changes. | 次のプログラムを終了してから、もう一度お試しください。強制終了すると、保存されていない変更は失われます。 |
| `MSG_FORCE_FAILED` | 「{p}」可能以系統管理員權限執行，或由其他使用者開啟。請結束「{p}」，然後再試一次。 | “{p}”可能以管理员权限运行，或由其他用户打开。请退出“{p}”，然后重试。 | “{p}” may be running as administrator or opened by another user. Close “{p}”, and then try again. | 「{p}」は管理者権限で実行されているか、別のユーザーが開いている可能性があります。「{p}」を終了してから、もう一度お試しください。 |
| `MSG_FORCE_FAILED_MANY` | 下列程式可能以系統管理員權限執行，或由其他使用者開啟。請結束這些程式，然後再試一次。 | 以下程序可能以管理员权限运行，或由其他用户打开。请退出这些程序，然后重试。 | These programs may be running as administrator or opened by another user. Close them, and then try again. | 次のプログラムは管理者権限で実行されているか、別のユーザーが開いている可能性があります。終了してから、もう一度お試しください。 |
| `TITLE_EXPLORER` | 檔案總管正在使用「{n}」 | 文件资源管理器正在使用“{n}” | “{n}” is in use by File Explorer | 「{n}」はエクスプローラーで使用されています |
| `MSG_EXPLORER` | 請關閉「{n}」的資料夾視窗，然後再試一次。如果仍然無法繼續，請重新啟動電腦。 | 请关闭“{n}”的文件夹窗口，然后重试。如果仍然无法继续，请重新启动电脑。 | Close the “{n}” folder windows, and then try again. If you still can’t continue, restart your PC. | 「{n}」のフォルダーウィンドウを閉じてから、もう一度お試しください。それでも続行できない場合は、PC を再起動してください。 |
| `TITLE_SYSTEM` | 系統服務正在使用「{n}」 | 系统服务正在使用“{n}” | “{n}” is in use by a system service | 「{n}」はシステムサービスで使用されています |
| `MSG_SYSTEM` | 請停止「{p}」，或重新啟動電腦，然後再試一次。 | 请停止“{p}”，或重新启动电脑，然后重试。 | Stop “{p}” or restart your PC, and then try again. | 「{p}」を停止するか、PC を再起動してから、もう一度お試しください。 |
| `MSG_SYSTEM_MANY` | 請停止下列項目，或重新啟動電腦，然後再試一次。 | 请停止以下项目，或重新启动电脑，然后重试。 | Stop these items or restart your PC, and then try again. | 次の項目を停止するか、PC を再起動してから、もう一度お試しください。 |

## 型別

`ui/mod.rs`：

- `Outcome` 新增 `AppsEnded`，代表已經沒有程式正在使用檔案。
- `Outcome` 新增 `AppsLeft { apps: Vec<BusyApp>, forced: bool }`，代表仍有程式在執行。`forced` 代表剛才的動作是強制結束。
- `Worker` 新增 `fn end_apps(&mut self, _force: bool, _shown: Vec<String>, _notify: Notifier) {}`。預設的實作不做任何事，由 138 實作。文件注釋寫明它必須立刻返回，在背景執行緒工作，最後以 `notify.done` 送出 `AppsEnded`、`AppsLeft`、`InstallInUse` 或 `UninstallInUse`。

`ui/view.rs`：

- `Act` 新增 `EndApps`、`RetryEnd`、`ForceEnd`。
- `Action` 新增 `EndApps { force: bool, shown: Vec<String> }`。`Action` 因此不再是 `Copy`，改用 `Clone`。
- `App` 新增 `ending: Option<Ending>`。`Ending` 有開始時間和 `result: Option<Outcome>` 兩個欄位。
- `App` 新增目前頁面列出的程式 `shown_apps: Vec<BusyApp>`，內容是畫面真正列出的項目。

`ui/window.rs` 收到 `Action::EndApps` 時建立 `Notifier` 並呼叫 `work.end_apps`，做法與 `Action::Check` 相同。

## 選擇頁面

新增函式 `busy_page(&self, apps: &[BusyApp], stage) -> (Info, Vec<BusyApp>)`，`stage` 分成「第一次」「沒有結束」「強制結束沒有成功」。由上往下採用第一個符合的項目。

1. `apps` 含有 `System` 時顯示系統服務的畫面。列出的項目是全部的 `System` 和 `Explorer`。
2. `apps` 含有 `Explorer` 時顯示檔案總管的畫面。列出的項目是全部的 `Explorer`，但不顯示清單方塊。
3. 強制結束沒有成功。
4. 沒有結束。
5. 第一次，而且全部都是 `NoWindow`。
6. 第一次的其他情況。

列出的項目只有一個時，使用 `{p}` 的文字，不顯示清單方塊。超過一個時，使用 `_MANY` 的文字並顯示清單方塊。符號都是 `Glyph::Info`。標題以 `self.title` 縮短，說明以 `self.trf` 產生。

`InstallInUse` 和 `UninstallInUse` 都使用「第一次」，兩者的畫面相同。`AppsLeft` 依照 `forced` 選擇另外兩種。

## 按下按鈕之後

- `EndApps` 和 `RetryEnd` 送出 `Action::EndApps { force: false, shown }`。`ForceEnd` 送出 `force: true`。`shown` 是 `shown_apps` 的名稱。
- 送出後立刻換到「正在結束」的畫面，並設定 `ending`。這個畫面沒有按鈕。`force` 是真時不顯示說明文字，因為程式不會再詢問。
- 這段期間 `working` 是假，所以按視窗的關閉會直接離開。
- `work_done` 在 `ending` 有值時把結果放進 `ending.result`，不直接換頁。這個畫面顯示滿 0.5 秒之後才處理結果，避免畫面閃爍。等待處理時要持續更新畫面，不可以進入休眠。
- `ending` 沒有值時收到 `AppsEnded` 或 `AppsLeft`，不處理。
- 結果是 `AppsEnded` 時，直接開始更新或解除安裝。做法與 `Act::UseProposed` 後半段相同，把那一段抽成共用的函式 `resume_work`。解除安裝不倒數。目前使用者範圍的解除安裝把進度條的目標設為 `GRACE_BAR`。整台電腦範圍由 `push_start` 進入等待權限的狀態。
- 結果是其他值時，換到對應的頁面。
- 之後 `start` 又回報 `InstallInUse` 或 `UninstallInUse` 時，照原本的流程回到第一次的畫面。

離開「正在結束」以外的流程不變。撞名、取消、拒絕權限和倒數的行為都不能改變。

## 要改的檔案

`crates/stub/src/ui/` 的 `mod.rs`、`view.rs`、`window.rs`、`texts.rs`、`shots.rs`（需要時），以及 `crates/stub/examples/ui_shots.rs`。`main.rs` 只在編譯需要時補上 `match` 的分支。

## 截圖

`ui_shots` 新增下列場景，每種都有淺色、深色和既有的四種語言。解除安裝的兩張既有場景（19、20）和更新的一張（34）保留編號。

- 只有沒有視窗的程式、正在結束一個程式、正在結束多個程式
- 沒有結束一個程式、沒有結束多個程式、強制結束沒有成功
- 檔案總管、系統服務

## 測試

| 名稱 | 內容 |
|---|---|
| `程式開著時的頁面` | 上面六種情況，各檢查標題、說明、清單和按鈕的順序與主要按鈕 |
| `檔案總管和系統服務沒有結束的按鈕` | 混合 `Window` 時，只列出規定的項目，按鈕只有「再試一次」和「關閉」 |
| `按結束並繼續_送出列出的程式` | 送出一次 `EndApps`，`force` 是假，名稱正確，畫面換成「正在結束」 |
| `按強制結束_送出強制` | `force` 是真，「正在結束」沒有說明文字 |
| `結束後接著更新` 和 `結束後接著解除安裝_不倒數` | 收到 `AppsEnded` 並經過 0.5 秒後，只送出一次 `Start`，`working` 是真 |
| `結束後接著要求權限` | 整台電腦範圍，`waiting` 是真 |
| `沒有結束時回到選擇的頁面` | 收到 `AppsLeft` 並經過 0.5 秒後換頁，沒有送出 `Start` |
| `結果太快時先顯示正在結束` | 收到結果後 0.3 秒仍然是「正在結束」的畫面 |
| `正在結束時可以關閉視窗` | `request_close` 之後 `quit` 是真，沒有送出 `Cancel` |
| `沒有在結束時不理會結果` | 拖曳頁收到 `AppsEnded`，沒有送出 `Start` |

`TITLES` 加入新的標題，`{p}` 和 `{n}` 的長名稱測試都要通過。所有說明在四種語言都要放得進視窗，沿用既有的排版測試。

## 要跑的指令

`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、CLAUDE.md 規定的兩個測試指令、`ui_shots`。

## 審查重點

- 只有 `AppsEnded` 會自動開始更新或解除安裝。
- 每個按鈕只送出一次動作。

## 不要做的事

- 不要在這張單結束任何程式，也不要呼叫 `end_apps::ask` 和 `end_apps::force`。
- 不要改變上面沒有提到的文字和排版。
- 單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
