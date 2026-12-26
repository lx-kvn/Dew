# 162：安裝完成畫面的「建立桌面捷徑」勾選框

- 狀態：完成（commit `feat(stub): 安裝完成畫面新增桌面捷徑的勾選框`）
- 危險區：否。會刪除檔案的程式都在 161，這張單只傳送布林值。但是它決定什麼時候要求刪除，所以仍由 Opus 逐行審查
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並查看截圖
- 依賴：161
- 相關：ADR-0020 第 8 節、ADR-0015 第 2 節、[Issue 1](https://github.com/lx-kvn/Dew/issues/1)

## 要做什麼

這一次安裝建立了桌面捷徑時，完成畫面在按鈕下方顯示「建立桌面捷徑」勾選框，預設為勾選。取消勾選立即移除捷徑，重新勾選立即建立捷徑。兩種範圍的行為相同，所有使用者範圍不會再次要求權限。

這一次安裝沒有建立捷徑時不顯示勾選框，畫面和現在完全相同。

## 要改的檔案

- `crates/stub/src/ui/mod.rs`、`view.rs`、`window.rs`、`texts.rs`、`shots.rs`
- `crates/stub/src/main.rs`：安裝畫面的部分（`run_install_ui`、`InstallWorker`、`drive_machine_install`、`drive_install`、`drive_outcome`、`outcome_of`、`ui_outcome`），以及從 `run_install_worker` 取出一個共用的函式
- `crates/stub/examples/ui_shots.rs`
- 以上檔案的測試。其他建立 `Outcome::Installed` 的地方只補上新的欄位

## 1. 畫面和工作之間的介面

`ui/mod.rs`：

```rust
// Outcome::Installed 新增欄位
/// 這一次安裝建立了桌面捷徑，完成畫面顯示勾選框。
desktop_shortcut: bool,

// trait Worker 新增方法，預設不做任何事
/// 完成畫面的勾選框改變了。必須立刻返回，實際的工作在背景執行緒進行，
/// 最後以 `notify.desktop_shortcut` 回報一次。前一次還沒有回報時不會再次呼叫。
fn set_desktop_shortcut(&mut self, _present: bool, _notify: Notifier) {}
```

`ui/window.rs`：

- 新增訊息 `WM_DESKTOP`（`WM_APP + 5`）。
- 新增 `Notifier::desktop_shortcut(&self, state: Option<bool>)`。`Some` 是操作之後的實際狀態。`None` 表示無法得知狀態，而且之後也不能再操作。以 `WPARAM` 傳送 0（沒有捷徑）、1（有捷徑）或 2（`None`），不需要新的共用變數。視窗收到其他數值時忽略。
- 收到訊息時呼叫 `App::desktop_shortcut_done(state)` 並重畫。
- 新增 `Action::SetDesktopShortcut(bool)` 的處理，呼叫 `work.set_desktop_shortcut(present, Notifier { .. })`。

## 2. 畫面：`ui/view.rs`

### 狀態

`Info` 新增欄位 `desktop: Option<DesktopCheck>`，`Info::new` 設為 `None`。`info_for` 處理 `Outcome::Installed` 而且 `desktop_shortcut` 是 `true` 時設為 `Some`。

```rust
/// 完成畫面的「建立桌面捷徑」勾選框。
struct DesktopCheck {
    /// 畫面顯示的狀態。
    on: bool,
    /// 已經送出要求，還沒有收到結果。
    pending: bool,
    /// 還能不能操作。
    usable: bool,
}
```

初始值是 `on: true, pending: false, usable: true`。

- 新增 `Hit::Desktop`。
- `desktop_ready()`：沒有換頁動畫（`prev` 是 `None`），目前是 `Page::Info`，`desktop` 是 `Some`，而且 `usable`。
- `toggle_desktop()`：`desktop_ready()` 是 `false` 或 `pending` 是 `true` 時不做任何事。其他情況把 `on` 反過來，`pending` 設為 `true`，並送出 `Action::SetDesktopShortcut(on)`。畫面立即顯示新的狀態，不等待結果。
- `desktop_shortcut_done(state: Option<bool>)`：目前頁面沒有勾選框或 `pending` 是 `false` 時忽略。`pending` 設為 `false`。`Some(now)` 時 `on` 設為 `now`。`None` 時 `on` 恢復成要求之前的值，`usable` 設為 `false`，並更新滑鼠狀態的彈簧。
- 不顯示錯誤訊息。勾選框恢復成實際的狀態就是回饋。
- 等待期間不變淡，避免每次點擊都閃爍。`usable` 是 `false` 時以 0.45 的透明度繪製，和範圍勾選框停用時相同。

### 版面

- `InfoLayout` 新增 `desktop: Option<D2D_RECT_F>`，是方塊和文字四周各多 6 的點擊範圍，高 28，水平置中。寬度的算法和 `scope_rect` 相同，但是沒有盾牌，所以總寬是 `16 + 8 + 文字寬`。
- 勾選框的中心在按鈕底部下方 39。結果頁有清單（`lines` 不是空的）時改為 30。
- 中心超過 `H - 28` 時，把整頁的 `top` 往上移動超出的距離，所以符號、標題、說明、清單和按鈕一起往上移。其他情況的位置和沒有勾選框時完全相同。
- `hit` 在按鈕之後、清單之前判斷 `Hit::Desktop`，條件是 `desktop_ready()`。

### 繪製

- 從 `draw_scope` 取出 `draw_check(&self, g, t, left, y, on, a)`，畫 16×16 的方塊和勾號，包含滑鼠移入和按住的顏色。`draw_scope` 改為呼叫它，畫出的結果必須和現在每個像素都相同。
- 在 `draw_info` 畫勾選框和文字。文字使用 `fonts.label` 和 `t.text`，左邊距離方塊 8。
- 滑鼠狀態沿用 `scope_hot` 和 `scope_down` 兩個彈簧，因為兩個勾選框不會同時出現。`update_scope_targets` 改為 `(scope_ready() && hover == Hit::Scope) || (desktop_ready() && hover == Hit::Desktop)`，並更新欄位的說明。換到完成畫面時，兩個彈簧必須已經回到 0，換頁動畫中不可以看到勾選框帶著滑鼠移入的顏色。
- 鍵盤焦點框畫在方塊外側 3 的位置，圓角 7，線寬和顏色與按鈕的焦點框相同，不包含文字。

### 鍵盤

- `focus` 等於 `buttons.len()` 時代表勾選框。`tab()` 在 `desktop_ready()` 時多一個位置，順序是由左到右的按鈕、勾選框，再回到第一個按鈕。`None` 使 `usable` 變成 `false` 而焦點在勾選框時，焦點清除為 `None`。
- 空白鍵在焦點位於勾選框時切換，焦點留在原位。
- Enter 在焦點位於勾選框時按下主要按鈕，和 Windows 的對話框相同。

### 其他

- 完成畫面開啟期間關閉視窗、按「開啟」或按「在檔案總管中顯示」的行為都不變。`pending` 是 `true` 時仍可以關閉。
- 減少動態時沒有額外的規則，因為勾號本來就沒有動畫。

## 3. 文字：`ui/texts.rs`

在 `SCOPE_OPTION` 附近新增 `DESKTOP_OPTION`，和打包工具的開關使用相同的文字：

| 語言 | 文字 |
|---|---|
| tw | 建立桌面捷徑 |
| cn | 创建桌面快捷方式 |
| en | Create a desktop shortcut |
| ja | デスクトップのショートカットを作成 |

## 4. 實際的工作：`main.rs`

```rust
/// 安裝完成之後操作桌面捷徑的方式。
enum DesktopControl {
    /// 目前使用者範圍，在這個行程處理。
    Local { env: Env, shortcut: DesktopShortcut },
    /// 所有使用者範圍，由仍在執行的寫檔程式處理。
    Remote(RemoteDesktop),
}

/// 移除或重新建立捷徑，傳回之後的實際狀態。失敗時寫入記錄並查詢實際的狀態，
/// 查詢也失敗時傳回和要求相反的值。
fn set_desktop_shortcut(shortcut: &DesktopShortcut, env: &Env, present: bool, say: &mut dyn FnMut(&str)) -> bool;
```

- `set_desktop_shortcut` 的內容從 `run_install_worker` 的等待迴圈取出，記錄的文字不變。寫檔程式和 `Local` 都呼叫它。
- `InstallWorker` 新增 `desktop: Arc<Mutex<Option<DesktopControl>>>` 和 `desktop_threads: Arc<Mutex<Vec<JoinHandle<()>>>>`。
- 安裝的背景執行緒必須先把 `DesktopControl` 放進 `desktop`，才可以呼叫 `notify.done`。順序相反時，使用者可能在它放進去之前點擊勾選框。
- 目前使用者範圍的 `DesktopShortcut` 從 `InstallReport.desktop_shortcut` 複製。所有使用者範圍的 `RemoteDesktop` 由 `drive_install` 和 `drive_machine_install` 多傳回一個值，不再於 `drive_install` 丟棄。
- `Outcome::Installed.desktop_shortcut` 是 `true` 時，`desktop` 必定是 `Some`。寫檔程式回報 `true` 而 `Driven.desktop` 是 `None` 時，畫面的欄位設為 `false`。
- `InstallWorker::set_desktop_shortcut` 開一條執行緒，在執行緒中鎖定 `desktop` 並操作，最後呼叫一次 `notify.desktop_shortcut`。把 `JoinHandle` 放進 `desktop_threads`。
  - `Local` 回報 `Some(set_desktop_shortcut(..))`。
  - `Remote` 成功時回報 `Some(now)`。失敗時寫入記錄，把 `desktop` 設為 `None` 使管道關閉，並回報 `None`。
  - `desktop` 是 `None`、鎖定失敗或無法建立執行緒時回報 `None`。無法建立執行緒時由呼叫的執行緒回報。
- `run_install_ui` 在 `ui::run` 傳回之後、寫出記錄之前，等待 `desktop_threads` 的所有執行緒結束，然後把 `desktop` 設為 `None`。這樣可以避免行程在捷徑寫到一半時結束，留下空的檔案。畫面這時已經關閉，使用者不會看到等待。`Remote` 最多等待 10 秒。
- 執行緒發生 panic 時忽略 `join` 的錯誤，不影響結束代碼。

## 5. 截圖

`Scene` 新增 `DesktopOff(Outcome)`（取消勾選）和 `DesktopFocus(Outcome)`（鍵盤焦點在勾選框）。`ui_shots.rs` 在清單最後新增以下場景，編號接續現有的最大編號：

- 第一次安裝完成，有勾選框、已勾選
- 第一次安裝完成，取消勾選
- 第一次安裝完成，鍵盤焦點在勾選框
- 更新完成，有保留的檔案清單和暫存檔說明，有勾選框。清單使用 7 個項目，確認最高的版面

現有場景的 `desktop_shortcut` 一律是 `false`，畫出的圖必須和修改之前完全相同。請在修改之前先以相同的參數輸出一份，完成之後逐檔比對內容，回報是否相同。輸出放在 `../實驗/` 底下的測試輸出資料夾，不可以放進 repo。

## 6. 測試

`view.rs`：

- 安裝完成而 `desktop_shortcut` 是 `false` 時沒有勾選框，按鈕位置和 `true` 時相同（沒有清單時）。
- 點擊勾選框送出一次 `SetDesktopShortcut(false)`，畫面立即是未勾選。結果回來之前再次點擊不送出任何動作。
- 回報 `Some(true)`（移除失敗）時恢復為勾選，可以再次點擊。
- 回報 `None` 時恢復為要求之前的狀態，之後點擊沒有反應，Tab 不會移到勾選框。
- 沒有等待中的要求時收到回報，狀態不變。
- 換頁動畫期間點擊沒有反應。
- Tab 依序經過所有按鈕和勾選框並回到第一個。空白鍵切換勾選框。焦點在勾選框時按 Enter 開啟 App。
- 等待期間要求關閉，`quit` 是 `true`。
- 四種語言、最長的說明文字加上最高的清單時，勾選框的底部不超過 `H - 14`，頁面頂部不小於 12，而且勾選框和按鈕的點擊範圍不重疊。

`main.rs` 或 `tests/`，只使用 `TestEnv`：

- 目前使用者範圍安裝之後，以 `InstallWorker` 操作 `false` 和 `true`，測試桌面的捷徑移除並重新出現。
- `desktop` 是 `None` 時操作回報 `None`，不可以 panic。`Notifier` 無法在測試中建立時，把決定結果的部分寫成不需要 `Notifier` 的函式並測試它。
- `drive_install` 傳回 `RemoteDesktop`，操作之後丟棄，寫檔程式結束。
- 寫檔程式被結束之後操作 `Remote`，回報 `None`，而且 `desktop` 變成 `None`。只可以結束測試自己啟動的行程。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
PYTHONIOENCODING=utf-8 python ../實驗/工具/stub_tests.py
```

## 審查時會特別檢查的地方

- `DesktopControl` 在 `notify.done` 之前放好。
- 畫面執行緒不會等待檔案操作或管道，也不會等待 `desktop` 的鎖。
- 每一次要求都剛好回報一次，否則勾選框會永遠停在等待狀態。
- `ui::run` 傳回錯誤時也會等待執行緒並關閉管道。
- 從畫面傳出的內容只有布林值。

## 不要做的事

- 不要修改 `ops/`、`install/`、`elevated/` 和 `undo.rs`。需要修改時停下來回報。
- 不要在拖曳畫面、解除安裝畫面或失敗的結果頁顯示勾選框。
- 不要新增錯誤訊息或其他畫面文字。
- 不要執行沒有 `--test-env` 的安裝檔，不要要求權限提升，不要動到真正的桌面。
- 不要修改 `docs/`，不要 commit。

單子沒有寫到、需要自行判斷的地方，請在回報中逐項列出。
