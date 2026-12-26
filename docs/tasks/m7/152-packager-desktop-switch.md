# 152：打包工具的「建立桌面捷徑」開關

- 狀態：完成（commit `feat(packager): 新增「建立桌面捷徑」開關`）
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus，畫面由使用者在 153 確認
- 依賴：149
- 相關：ADR-0020 第 7 節、[Issue 1](https://github.com/lx-kvn/Dew/issues/1)

## 要做什麼

填資料頁的「進階」新增開關「建立桌面捷徑」。它排在「加入 PATH 的執行檔」下面、兩個範圍開關上面，外觀和操作方式與範圍開關相同。預設為關閉。

## 要改的檔案

只修改 `crates/packager/src/` 的 `form.rs`、`view.rs`、`window.rs`、`texts.rs`。

## 1. 文字（`texts.rs`）

放在 `SCOPE_MACHINE` 前面，照抄下表。

| 名稱 | tw | cn | en | ja |
|---|---|---|---|---|
| `DESKTOP_SHORTCUT` | 建立桌面捷徑 | 创建桌面快捷方式 | Create a desktop shortcut | デスクトップのショートカットを作成 |

## 2. 表單（`form.rs`）

`Form.desktop_shortcut` 維持私有，新增下列方法，做法和 `scope_locked` 相同：

```rust
/// 是否建立桌面捷徑。
pub fn desktop_shortcut(&self) -> bool
/// 切換是否建立桌面捷徑。
pub fn toggle_desktop_shortcut(&mut self)
```

## 3. 版面（`view.rs`）

| 項目 | y |
|---|---|
| 「建立桌面捷徑」 | 600 到 624 |
| 「供此電腦的所有使用者使用」 | 636 到 660 |
| 「允許在安裝時變更安裝範圍」 | 672 到 696 |

- 新增 `pub fn desktop_row() -> D2D_RECT_F`，左右邊界和 `scope_machine_row` 相同。
- `ADV_EXTRA` 從 272 改成 308，所以展開時的內容高度是 788。收起時的版面不變。注釋裡的高度也要更新。
- 新增 `Hit::Desktop`，放在 `PathExe` 後面，並加入 `is_switch`。
- `layout_with` 和 `tab_stops` 的順序是 `PathExe`、`Desktop`、`ScopeMachine`、`ScopeChangeable`。

## 4. 狀態和繪製（`view.rs`）

- 新增彈簧 `knob_desktop`，參數和 `knob_machine` 相同，初始值是 0.0。所有處理 `knob_machine` 的地方都要處理它，包含每一格的更新。
- `finish_loading` 依照表單設定初始位置，不播放動畫。`desktop_shortcut` 是 `true` 時，「進階」預設展開。其他展開的條件不變。
- 新增 `pub fn toggle_desktop(&mut self)`，做法和 `toggle_scope_changeable` 相同，但是 `true` 對應 1.0。
- 繪製時使用現有的 `draw_switch` 和 `draw_text`，參數和「供此電腦的所有使用者使用」相同，並依 `adv` 淡入淡出。

## 5. 視窗（`window.rs`）

動作的 `match` 加上 `Hit::Desktop`，呼叫 `toggle_desktop`。不需要重新產生預覽。

## 測試

- `form.rs`：`toggle_desktop_shortcut` 之後，`build_config` 的值是 `true`。再切換一次是 `false`。
- `view.rs`
  - 更新展開高度、座標和 Tab 順序的現有測試。
  - 收起時點不到 `Desktop`，Tab 也不會經過它。
  - 展開時各項不重疊，而且都在視窗內。
  - 點擊開關後，表單的值和 `knob_desktop.target` 都改變，再點一次就還原。
  - 按住 `Desktop` 時只有它拉長。
  - 設定檔的 `desktop_shortcut` 是 `true` 時，「進階」展開，而且 `knob_desktop.x` 是 1.0。之後載入沒有設定檔的資料夾時，「進階」收起，值是 0.0。
  - `減少動態` 時直接到位。範圍開關已有相同的測試時，加入同一個測試。
  - `一行的文字放得下`：四種語言的 `DESKTOP_SHORTCUT`，寬度是 `FIELD_R - FIELD_X - 50.0`。放不下時停下來回報，不要自行修改文字。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p packager
```

## 審查時會特別檢查的地方

- 收起「進階」時的畫面和修改前完全相同。
- 範圍開關的行為沒有改變。

## 不要做的事

- 不要執行 `Dew.exe`、安裝檔或解除安裝程式。
- 不要加入新的套件。不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。
- 不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
