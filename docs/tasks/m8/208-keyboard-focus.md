# 208：安裝範圍的勾選框可以用鍵盤操作，Shift+Tab 反向移動

- 狀態：完成（commit 標題「安裝範圍的勾選框可以用鍵盤操作」）。使用者在 2027-01-01 以 release 版試用之後確認
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus，畫面由使用者確認
- 依賴：無
- 相關：`docs/hig-gaps.md` 的 A2 和 B7、任務單 096、101、162、194、`apple-hig` skill 的 `drag-input.md`

## 要做什麼

Apple 人機介面指南要求全部功能都能只用鍵盤完成。安裝檔有兩個缺口，使用者在 2026-12-31 決定先處理。

- 拖曳頁的「供此電腦的所有使用者使用」只能用滑鼠切換。任務單 096 和 101 當時決定不處理。
- Shift+Tab 和 Tab 的方向相同。

目前鍵盤焦點存放在 `focus: Option<usize>`。同一個數字在不同頁面代表不同的項目，例如 0 可以是「變更…」、「復原」或第一個按鈕。增加項目之後容易混淆，所以這張單同時把焦點改成具名的型別。

## 要改的檔案

- `crates/stub/src/ui/view.rs`
- `crates/stub/src/ui/window.rs`
- `crates/stub/src/ui/shots.rs`、`crates/stub/examples/ui_shots.rs`、`crates/stub/examples/ui_background.rs`，只限於新增截圖場景
- `docs/hig-gaps.md`、`docs/tasks/README.md` 和這張單

其他檔案不要修改。需要修改時停下來回報。另一個工作階段可能正在修改 `crates/packager/`，不可以碰那裡的檔案。

## 1. 焦點的型別

在 `view.rs` 新增下列型別，並把 `App::focus` 的型別改成 `Option<Stop>`。

```rust
/// 鍵盤焦點可以停留的項目。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stop {
    /// 結果頁的第幾個按鈕
    Button(usize),
    /// 完成畫面的桌面捷徑勾選框
    Desktop,
    /// 解除安裝倒數中的「復原」
    Undo,
    /// 拖曳頁的「變更…」
    Change,
    /// 拖曳頁的安裝範圍勾選框
    Scope,
}
```

所有使用 `self.focus` 的地方都改成比較具體的項目，不可以再用 `is_some()` 判斷焦點在哪一個項目上。焦點框的條件如下。

| 項目 | 條件 |
|---|---|
| 「變更…」（`draw_change`） | `focus == Some(Stop::Change) && location_ready()` |
| 範圍勾選框（`draw_scope`、`draw_bar_scope`） | `focus == Some(Stop::Scope) && scope_ready()` |
| 「復原」（`draw_drag`、`draw_drag_bar`） | 保留目前的 `live` 條件，加上 `focus == Some(Stop::Undo)` |
| 結果頁的按鈕和桌面捷徑（`draw_info`、`draw_info_bar`） | 保留目前的條件，改成比較 `Stop::Button(n)` 和 `Stop::Desktop` |

## 2. 移動的順序

新增 `fn focus_stops(&self) -> Vec<Stop>`，依照順序傳回目前可以停留的項目。

| 情況 | 項目 |
|---|---|
| 正在換頁（`prev` 有值）或選擇資料夾的視窗開著（`picking`） | 沒有 |
| 拖曳頁，`undo_ready()` 是真 | `Undo` |
| 其他的拖曳頁 | `location_ready()` 時有 `Change`，`scope_ready()` 時有 `Scope`，順序固定 |
| 結果頁 | 沒有停用的按鈕依序排列，`desktop_ready()` 時最後加上 `Desktop` |

把 `pub fn tab(&mut self)` 改成 `pub fn tab(&mut self, back: bool)`。`back` 是真時反向移動。

- 沒有項目時不做任何事，也不改變 `focus`。
- 目前沒有焦點，或焦點不在清單裡時，往前移到第一個項目，反向移到最後一個項目。
- 結果頁和「復原」到達盡頭時，繞回另一端。只有一個項目時停在原處。
- 拖曳頁的 `Change` 和 `Scope` 到達盡頭時，先清除焦點，下一次才從另一端開始。目前的「變更…」已經是這個行為。這讓使用者可以回到沒有焦點的狀態，以 Enter 開始安裝。

兩個項目都存在時，Tab 的順序是沒有焦點、`Change`、`Scope`、沒有焦點。Shift+Tab 是沒有焦點、`Scope`、`Change`、沒有焦點。

`window.rs` 收到 `VK_TAB` 時，以 `GetKeyState(VK_SHIFT) < 0` 判斷有沒有按住 Shift，再呼叫 `tab`。`unsafe` 的上方寫 `// SAFETY:`。`shot_focus` 呼叫 `tab(false)`。

## 3. Enter 和空白鍵

| 焦點 | 空白鍵 | Enter |
|---|---|---|
| `Scope` | 切換範圍，焦點留在勾選框 | 開始安裝，和沒有焦點時相同 |
| `Change` | 開啟選擇資料夾的視窗 | 相同 |
| `Undo` | 復原 | 相同 |
| `Button(n)` | 按下按鈕 | 相同 |
| `Desktop` | 切換桌面捷徑 | 按下主要按鈕 |
| 沒有焦點 | 沒有作用 | 拖曳頁開始安裝或解除安裝，倒數中沒有作用，結果頁按下主要按鈕 |

焦點在勾選框時，Enter 執行主要的動作。這和完成畫面的桌面捷徑勾選框相同（任務單 162）。解除安裝的 Enter 在任務單 209 修改，這張單不處理。

`start_absorb` 通過 `picking` 和頁面的檢查之後，把 `focus` 清成 `None`。這樣安裝開始之後不會殘留焦點，之後的畫面也不會誤用它。

`toggle_scope` 的內容不需要修改。它已經檢查 `scope_ready()`，並處理路徑、撞名資訊和「未取得系統管理員權限。」的說明。

## 4. 畫面

- 沒有背景圖時，範圍勾選框的焦點框和完成畫面的桌面捷徑勾選框相同，範圍是 `(l - 3, opt_y - 11, l + 19, opt_y + 11)`，圓角 7，線寬 2，顏色是 `t.accent` 乘以 0.6 的不透明度。
- 有背景圖時，使用 `stroke_smooth`，圓角 5，其他和 `draw_info_bar` 的桌面捷徑勾選框相同。
- 兩處的焦點框只圍住方塊，不包含盾牌和文字。
- 以滑鼠按下任何地方時清除焦點，沿用 `mouse_down` 目前的做法。

`Scene` 新增 `ScopeFocus`，對應的 `App::shot_scope_focus` 直接設定 `focus = Some(Stop::Scope)`。`ui_shots.rs` 在最後新增未勾選和已勾選兩張，編號接續現有的最大編號。`ui_background.rs` 新增一張有背景圖的未勾選畫面。

## 5. 測試

既有的測試改用 `Stop`，`tab()` 改成 `tab(false)`，原本驗證的行為不可以減少。

| 測試 | 內容 |
|---|---|
| `勾選框_可以用鍵盤切換` | 可以更換位置而且範圍可以切換。Tab 兩次到 `Scope`，空白鍵送出 `SetScope(true)`，路徑換成另一個範圍，焦點仍然是 `Scope`。再按空白鍵送出 `SetScope(false)`，路徑恢復 |
| `勾選框_有焦點時按_enter_開始安裝` | 進入 `Phase::Absorbing`，送出 `Start`，沒有送出 `SetScope`，`focus` 是 `None` |
| `勾選框_灰色或沒有時_tab_略過` | `enabled` 是假和 `scope` 是 `None` 各一次 |
| `升級時只有勾選框可以停留` | `InstallKind::Upgrade` 而且範圍可以切換時，`focus_stops` 只有 `Scope` |
| `拖曳頁_shift_tab_反向移動` | 驗證上面寫的兩種完整順序 |
| `結果頁_shift_tab_反向移動` | 沒有焦點時移到最後一個項目，再依序往前並繞回最後一個，包含桌面捷徑的勾選框 |
| `反向移動時略過停用的按鈕` | 等待移到資源回收筒的結果時，兩個方向都不會停在 `Act::Recycle` |
| `復原_兩個方向都停在復原` | 倒數中按 Tab 和 Shift+Tab |
| `換頁和選擇資料夾時不移動焦點` | `prev` 有值和 `picking` 是真各一次 |
| `安裝開始後不能用鍵盤切換範圍` | 有焦點時開始安裝，再按 Tab 和空白鍵，沒有送出 `SetScope` |

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 審查時會檢查的地方

- 沒有殘留以數字或 `is_some()` 判斷項目的地方。
- 範圍切換之後，畫面顯示的路徑、`Action::SetScope` 和實際安裝的範圍一致。
- 等待權限、收下動畫和換頁期間不能切換範圍。
- 四種語言和五種視窗比例的焦點框沒有被切掉，也沒有蓋到文字。

## 完成之後

- 從 `docs/hig-gaps.md` 刪除 A2，B7 只保留清單無法用鍵盤捲動的部分。
- 更新 `apple-hig` skill 的 `accessibility.md` 和 `drag-input.md` 中提到 A2 和 Shift+Tab 的句子。這兩份檔案由 Opus 修改。

## 不要做的事

- 不要增加方向鍵、清單的鍵盤捲動或快速鍵。
- 不要改變解除安裝按 Enter 的行為。
- 不要 commit。測試和截圖不可以在使用者的桌面顯示視窗。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
