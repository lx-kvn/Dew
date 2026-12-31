# 209：解除安裝畫面按 Enter 不再直接開始

- 狀態：完成（commit 標題「解除安裝畫面按 Enter 不再直接開始」）。使用者在 2027-01-01 以 release 版試用之後確認
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus，逐行確認開始解除安裝的每一條路徑，畫面由使用者確認
- 依賴：208
- 相關：`docs/hig-gaps.md` 的 A4、ADR-0015、任務單 025、`apple-hig` skill 的 `controls.md` 和 `dialogs.md`

## 要做什麼

解除安裝的視窗開啟之後，使用者只要按一次 Enter 就會開始解除安裝。供目前使用者使用的程式有 4 秒可以復原，供整台電腦使用的程式只有權限確認視窗。從 Windows 的「設定」以鍵盤開啟解除安裝程式時，多按一次 Enter 就可能觸發。

Apple 人機介面指南要求破壞性動作不可以是預設動作。因此改成以下的行為。

- 沒有焦點時，Enter 和空白鍵都沒有作用。
- 按 Tab 或 Shift+Tab 把焦點移到 App 圖示，圖示周圍出現焦點框。這時按 Enter 或空白鍵才開始解除安裝。
- 安裝畫面不改變，沒有焦點時按 Enter 仍然開始安裝，因為安裝不是破壞性動作。

拖曳的操作完全不改變。

## 要改的檔案

- `crates/stub/src/ui/view.rs`
- `crates/stub/src/ui/window.rs`
- `crates/stub/src/ui/shots.rs`、`crates/stub/examples/ui_shots.rs`、`crates/stub/examples/ui_background.rs`，只限於新增截圖場景
- `docs/hig-gaps.md`、`docs/tasks/README.md` 和這張單

其他檔案不要修改。需要修改時停下來回報。

## 1. 焦點

`Stop` 新增 `AppIcon`，代表解除安裝畫面的 App 圖示。

`focus_stops` 的拖曳頁分成下列三種情況。

| 情況 | 項目 |
|---|---|
| `undo_ready()` 是真 | `Undo` |
| `mode` 是 `Uninstall`，`phase` 是 `Idle`，`working` 和 `waiting` 都是假 | `AppIcon` |
| `mode` 是 `Install` | 和任務單 208 相同 |

其他情況沒有項目。圖示彈回原位的期間（`Phase::Returning`）不能停留，動畫結束之後才可以。

`AppIcon` 是唯一的項目，所以再按 Tab 或 Shift+Tab 時停在原處，不會清除焦點。以滑鼠按下任何地方時清除焦點。

## 2. 按鍵

`enter` 在 `Page::Drag` 而且 `phase` 是 `Idle` 時改成下列行為。

| `mode` | 焦點 | Enter |
|---|---|---|
| `Install` | 沒有焦點或 `Scope` | 開始安裝 |
| `Install` | `Change` | 開啟選擇資料夾的視窗 |
| `Uninstall` | `AppIcon` | 開始解除安裝 |
| `Uninstall` | 沒有焦點 | 沒有作用 |

`space` 在焦點是 `AppIcon` 而且 `phase` 是 `Idle` 時開始解除安裝。開始的動作一律呼叫 `start_absorb((0.0, 0.0))`，所以倒數、檢查使用中的程式和權限確認都和目前相同。

`start_absorb` 會清除焦點（任務單 208）。這一點在這裡特別重要，因為開始之後會出現「復原」，殘留的焦點會讓下一次 Enter 變成復原。

## 3. 略過重複的按鍵

使用者按住 Enter 時，系統會連續送出 `WM_KEYDOWN`。目前這會讓下一個畫面的主要按鈕立即被按下，例如圖示收下之後出現「結束並繼續」，使用者還沒有看到就已經結束程式。

`window.rs` 收到 `VK_RETURN` 或 `VK_SPACE`，而且 `lParam` 的第 30 位元是 1 時，不呼叫 `enter` 或 `space`。Tab 和 Esc 維持目前的行為。這個規則同時適用於安裝和解除安裝。

把判斷寫成函式，才能以單元測試驗證：

```rust
/// 這次的按鍵訊息是不是按住不放產生的重複訊息。
fn is_repeat(lp: LPARAM) -> bool
```

## 4. 畫面

- 焦點框圍住 128×128 的 App 圖示，範圍往外 5，圓角 34，線寬 2.5。使用 `stroke_smooth` 的連續曲率曲線。
- 沒有背景圖時，顏色是 `t.accent`，不透明度 0.6，和其他按鈕的焦點框相同。
- 有背景圖時，顏色是不透明的 `t.accent`，並在外側緊鄰處加上一條寬 1、不透明度 0.9 的白線。背景圖可能和強調色相近，只有一條線時可能看不清楚。
- 焦點框只在 `focus == Some(Stop::AppIcon)`、`prev` 是 `None`，而且 `focus_stops` 包含 `AppIcon` 時顯示。開始之後立即消失，不另外製作動畫。
- 焦點框畫在 App 圖示的上層，不可以蓋到圖示下方的名稱。

畫面上不增加說明文字。畫面沒有提示鍵盤操作方式是另一個項目（`docs/hig-gaps.md` 的 A3），這張單不處理。

`Scene` 新增 `IconFocus`，對應的 `App::shot_icon_focus` 呼叫 `tab(false)`。`ui_shots.rs` 在最後新增一張，`ui_background.rs` 新增淺色和深色各一張。

## 5. 測試

既有的測試如果以 `enter()` 開始解除安裝，在前面加上 `tab(false)`。不可以改成直接呼叫 `start_absorb`。

| 測試 | 內容 |
|---|---|
| `解除安裝_沒有焦點時按_enter_和空白鍵都沒有作用` | 目前使用者、整台電腦、整台電腦而且已有系統管理員權限各一次。按 20 次之後仍然是 `Phase::Idle`，`actions` 是空的 |
| `解除安裝_移到圖示後按_enter_開始` | 目前使用者送出 `Check`，四秒之後才送出 `Start`。整台電腦立即送出 `Start` 並等待權限 |
| `解除安裝_移到圖示後按空白鍵開始` | 和上一項相同 |
| `解除安裝_shift_tab_也移到圖示` | |
| `解除安裝_開始之後再按_enter_不會復原` | 開始之後推進一秒讓「復原」出現，再按 Enter，倒數繼續，`focus` 是 `None` |
| `解除安裝_復原之後要重新移動焦點` | 復原並推進到 `Phase::Idle`，按 Enter 沒有作用，按 Tab 再按 Enter 才開始 |
| `解除安裝_彈回原位的期間不能移到圖示` | |
| `解除安裝_按否之後按_enter_沒有作用` | 收到 `ElevationDenied` 之後 |
| `滑鼠按下時清除圖示的焦點` | 按在空白的地方之後，按 Enter 沒有作用 |
| `安裝_沒有焦點時按_enter_仍然開始` | |
| `按住按鍵的重複訊息` | `is_repeat` 對第 30 位元是 0 和 1 的值各一次 |

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 審查時會檢查的地方

- `start_absorb` 的呼叫只有拖曳放下、安裝的 Enter，以及焦點在 `AppIcon` 時的 Enter 和空白鍵。
- 任何換頁、復原和滑鼠操作之後，都沒有殘留的 `AppIcon` 焦點。
- 按住 Enter 時，結果頁和使用中程式的頁面不會自動被按下。
- 五種視窗比例的焦點框都在圖片區內，直式視窗也不碰到箭頭。

## 完成之後

- 從 `docs/hig-gaps.md` 刪除 A4，並把 A3 改成目前的情況。安裝按 Enter 開始，解除安裝先按 Tab 再按 Enter，兩者在畫面上都沒有提示。
- 更新 `apple-hig` skill 的 `dialogs.md` 和 `drag-input.md` 中相關的句子。這兩份檔案由 Opus 修改。
- 虛擬機的測試如果以 Enter 開始解除安裝，要改成先送出 Tab。這項由 Opus 確認。

## 結果

- 視窗最上方的拖動列、右鍵和中鍵不會執行 `mouse_down`，所以 `window.rs` 另外處理這些訊息並清除焦點。安裝畫面和結果頁也適用。
- 虛擬機的測試腳本以滑鼠拖曳解除安裝，沒有使用 Enter，所以不需要修改。
- 測試和截圖都通過，但是沒有在真的視窗中按住 Enter 測試。

## 不要做的事

- 不要增加確認的對話框，也不要改變倒數的秒數。
- 不要改變拖曳的判定。
- 不要 commit。測試和截圖不可以在使用者的桌面顯示視窗。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
