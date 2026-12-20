# 099：鎖定範圍的開關改為「允許在安裝時變更安裝範圍」

- 狀態：完成（commit 訊息開頭為「feat(packager): 鎖定範圍的開關改為「允許在安裝時變更安裝範圍」」）。使用者在 2026-12-20 看過實際視窗，沒有問題
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus＋使用者看實際視窗
- 依賴：092
- 相關：任務單 092，ADR-0015 第 1 節，CONTEXT.md 的「安裝範圍」

## 要做什麼

092 在打包工具的「進階」裡加了一個「安裝時不可變更」開關，開啟時代表鎖定範圍。使用者在 2026-12-20 看過實際視窗後，認為這個名稱只寫「不可變更」，看不出是哪一項設定不可變更。使用者決定把開關改為「允許在安裝時變更安裝範圍」，開關的意義也跟著反過來。

| | 修改前 | 修改後 |
|---|---|---|
| 文字 | 安裝時不可變更 | 允許在安裝時變更安裝範圍 |
| 開啟時 | `scope_locked = true` | `scope_locked = false` |
| 關閉時 | `scope_locked = false` | `scope_locked = true` |
| 新的表單 | 關閉 | 開啟 |

開關下方的說明文字「開啟時，安裝檔不會讓使用者變更上面的設定。」整行刪除。新的名稱已經說明這個開關的作用，所以不再需要說明文字。

設定檔、負載清單和 `build_config` 裡的欄位仍然是 `scope_locked`，值的意義不變。這張單只改畫面上的顯示方式。

## 要改的檔案（不在這裡的不要碰）

- `crates/packager/src/view.rs`
- `crates/packager/src/window.rs`
- `docs/tasks/m6/099-scope-switch-rename.md`、`docs/tasks/README.md`（完成時改狀態）

`form.rs` 不要改。`Form::scope_locked()` 和 `Form::toggle_scope_locked()` 照舊使用。

## 1. 改名（`view.rs`、`window.rs`）

下列名稱照表改名，所有使用的地方一起改，包含測試。注釋裡的「安裝時不可變更」也一起改成新的文字。

| 修改前 | 修改後 |
|---|---|
| `Hit::ScopeLocked` | `Hit::ScopeChangeable` |
| `scope_locked_row()` | `scope_changeable_row()` |
| `knob_locked` | `knob_changeable` |
| `App::toggle_scope_locked()` | `App::toggle_scope_changeable()` |

`Hit::ScopeChangeable` 的注釋寫成「「允許在安裝時變更安裝範圍」開關（在「進階」裡）」。

## 2. 開關的值反過來（`view.rs`）

圓鈕的位置改用「是否允許變更」計算，也就是 `scope_locked` 的反面。

- 載入表單時（目前寫 `let locked = if form.scope_locked() { 1.0 } else { 0.0 };` 的地方），改為 `scope_locked()` 為 `false` 時是 1.0，為 `true` 時是 0.0。
- `App::new` 裡 `knob_changeable` 的初始值從 `Spring::new(0.0, …)` 改為 `Spring::new(1.0, …)`，因為新的表單是允許變更。
- `toggle_scope_changeable` 仍然呼叫 `f.toggle_scope_locked()`，之後把 `knob_changeable.target` 設為「`scope_locked()` 為 `false` 時 1.0，否則 0.0」。其餘照舊。
- 「一開始要不要展開「進階」」的條件不變。設定檔的 `scope_locked` 是 `true` 時仍然展開，因為那是打包的人改過的設定。

## 3. 刪除說明文字並縮短「進階」（`view.rs`）

- 刪除 `scope_hint_rect()` 和畫說明文字的那一段 `draw_text`。
- `ADV_EXTRA` 從 `190.0` 改為 `168.0`。說明文字原本占 562～578，刪除後底下那排往上移 22 DIP，開關列的底部（556）到底下那排的間距與修改前說明文字底部到底下那排的間距相同。
- `form_height` 的注釋改為「收起「進階」時 480，展開時 648」。
- 開關列的位置（496～520、532～556）不變。

## 4. 測試（`view.rs` 的 `tests`）

既有測試照下面修改，不要刪除測試。

- `form_height(true)` 的期望值從 670 改為 648。
- `進階展開時範圍開關在備用資料夾名稱下面`：原本比較 `scope_hint_rect().bottom` 的兩個斷言，改為比較 `scope_changeable_row().bottom`。也就是 `make_rect(form_dy(true)).top > scope_changeable_row().bottom + 12.0`，以及 `info_rect(form_dy(true)).top >= scope_changeable_row().bottom + 12.0`。
- 點鎖定開關的測試：新的表單點一次之後，`scope_locked()` 是 `true`，`knob_changeable.target` 是 0.0。再點一次，`scope_locked()` 是 `false`，`knob_changeable.target` 是 1.0。
- 讀設定檔後檢查圓鈕位置的測試（目前斷言 `app.knob_locked.x == want_locked` 的那一個）：設定檔 `scope_locked` 是 `true` 時 `knob_changeable.x` 是 0.0，是 `false` 時是 1.0。
- 新增測試 `新的表單允許在安裝時變更範圍`：載入沒有設定檔的表單後，`scope_locked()` 是 `false`，`knob_changeable.x` 是 1.0。

其他測試只做改名，期望值不變。

## 做完長什麼樣子

- 三個自動檢查都通過。
- `view.rs`、`window.rs` 裡找不到 `ScopeLocked`、`knob_locked`、`scope_locked_row`、`scope_hint_rect`、「安裝時不可變更」和「開啟時，安裝檔不會讓使用者變更上面的設定。」。
- 開啟 `Dew.exe` 選擇一個沒有設定檔的資料夾，展開「進階」時，「允許在安裝時變更安裝範圍」是開著的，底下沒有說明文字。這一項由使用者檢查。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
```

這張單沒有改 stub，所以不用跑 stub 的測試。

## 不要做的事

- 不要改 `form.rs`、`builder`、`payload`、`stub`。
- 不要改設定檔或負載清單的欄位名稱和意義。
- 不要改「套用圓角」和「供此電腦的所有使用者使用」兩個開關。
- 不要新增其他畫面文字。

## 審查時會特別檢查的地方

- 開關顯示開啟時，`build_config` 的 `scope_locked` 是 `false`。
- 讀入 `scope_locked` 為 `true` 的設定檔時，開關顯示關閉，而且「進階」一開始就展開。
- 收起「進階」時畫面與修改前相同。

## 回報時要逐項列出

- 單子沒有寫到、需要自行判斷的每一個地方，以及做了什麼決定。
- 修改過期望值的既有測試，以及新測試的實際名稱。
