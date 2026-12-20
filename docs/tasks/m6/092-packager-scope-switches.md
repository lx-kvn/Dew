# 092：打包工具的「進階」新增範圍的兩個開關

- 狀態：完成（commit 訊息開頭為「feat(packager): 「進階」新增範圍的兩個開關」）。使用者在 2026-12-20 看過實際視窗，鎖定開關的名稱改由任務單 099 修改
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus＋使用者看實際視窗
- 依賴：091
- 相關：ADR-0015 第 1 節，任務單 091，CONTEXT.md 的「安裝範圍」

## 實作時的調整

- `ADV_EXTRA` 定為 190。改為 188 時，說明文字底部到資料夾資訊頂部只有 10 DIP。
- 單子原本寫「只有 `self.pressed` 等於這個開關的那一個使用 `lift` 拉長」。這樣放開滑鼠時圓鈕會立刻變短，看不到縮回的動畫。實作改為記錄最近一次拉長的開關（`lift_hit`），放開後縮回的動畫仍然畫在那個開關上。

## 要做什麼

打包的人要能在打包工具（`Dew.exe`）選擇安裝檔預設的範圍，以及是否鎖定範圍（ADR-0015 第 1 節）。091 已經讓表單保存這兩個值。這張單在填資料頁的「進階」展開後，於「備用資料夾名稱」下方新增兩個開關。

| 開關 | 文字 | 開啟時 | 關閉時 |
|---|---|---|---|
| 範圍 | 供此電腦的所有使用者使用 | `scope_default = Machine` | `scope_default = User` |
| 鎖定 | 安裝時不可變更 | `scope_locked = true` | `scope_locked = false` |

鎖定開關下方顯示一行說明文字：「開啟時，安裝檔不會讓使用者變更上面的設定。」

開關的外觀、動畫和操作方式，與既有的「套用圓角」開關完全相同。

## 要改的檔案（不在這裡的不要碰）

- `crates/packager/src/form.rs`
- `crates/packager/src/view.rs`
- `crates/packager/src/window.rs`
- `docs/tasks/m6/092-packager-scope-switches.md`、`docs/tasks/README.md`（完成時改狀態）

## 1. 表單（`form.rs`）

新增四個方法：

```rust
impl Form {
    pub fn scope_default(&self) -> InstallScope
    pub fn scope_locked(&self) -> bool
    /// 切換預設範圍：User ↔ Machine。
    pub fn toggle_scope_machine(&mut self)
    /// 切換是否鎖定。
    pub fn toggle_scope_locked(&mut self)
}
```

兩個值彼此獨立。「目前使用者並鎖定」也是合法的組合，不要在一個開關改變時自動改另一個。

新增測試：
- `切換範圍`：新的表單是 `User`，`toggle_scope_machine` 後是 `Machine`，再一次回到 `User`。`build_config` 的結果跟著改變。
- `切換鎖定`：同上，對 `scope_locked`。
- `兩個開關互不影響`：開啟鎖定後切換範圍，鎖定仍然是 `true`。

## 2. 可以點的東西（`view.rs`）

- `Hit` 新增兩個值，放在 `Advanced` 之後：

  ```rust
  /// 「供此電腦的所有使用者使用」開關（在「進階」裡）
  ScopeMachine,
  /// 「安裝時不可變更」開關（在「進階」裡）
  ScopeLocked,
  ```

- 版面。下面的 y 都是 DIP，以 `FIELD_X` 為左邊界。開關的軌道大小與 `switch_track()` 相同（寬 40、高 24）。

  | 東西 | 位置 |
  |---|---|
  | 範圍開關的軌道 | `rect(FIELD_X, 496.0, FIELD_X + 40.0, 520.0)` |
  | 範圍開關的文字 | `rect(FIELD_X + 50.0, 496.0, FIELD_R, 520.0)`，垂直置中，字型 `fonts.field` |
  | 範圍開關的點擊範圍 | `rect(FIELD_X, 496.0, FIELD_R, 520.0)` |
  | 鎖定開關的軌道 | `rect(FIELD_X, 532.0, FIELD_X + 40.0, 556.0)` |
  | 鎖定開關的文字 | `rect(FIELD_X + 50.0, 532.0, FIELD_R, 556.0)` |
  | 鎖定開關的點擊範圍 | `rect(FIELD_X, 532.0, FIELD_R, 556.0)` |
  | 說明文字 | `rect(FIELD_X, 562.0, FIELD_R, 578.0)`，字型 `fonts.hint`，顏色 `t.sub` |

  請為這三個區域各寫一個 `pub fn`，名稱為 `scope_machine_row()`、`scope_locked_row()`、`scope_hint_rect()`，軌道用 `switch_track_in(row: D2D_RECT_F) -> D2D_RECT_F` 從列的左邊取出寬 40 的軌道。

- `ADV_EXTRA` 從 `92.0` 改為 `188.0`，讓底下那排（選擇其他資料夾、資料夾資訊、製作）往下移到開關的下方。改完之後，請確認展開時說明文字的底部（578）與底下那排的頂部至少相距 12 DIP。若不夠，調整 `ADV_EXTRA`，並在回報中寫出最後的數值和實際的間距。`form_height` 的注釋（「收起「進階」時 480，展開時 572」）要改成新的數字。

- `layout_with` 在 `Page::Form` 且 `adv_open` 為真時，加入 `(Hit::ScopeMachine, scope_machine_row())` 和 `(Hit::ScopeLocked, scope_locked_row())`。收起時不加入，所以收起時點不到也走不到。

- `tab_stops` 在 `adv_open` 為真時，於 `Hit::Advanced` 之後依序加入 `Hit::ScopeMachine`、`Hit::ScopeLocked`。收起時不加入。

- 展開與收起的動畫期間（`adv_progress()` 介於 0 和 1 之間），兩個開關和說明文字的透明度乘上 `adv`，與「備用資料夾名稱」的做法相同。`adv` 小於等於 0.001 時不畫。

## 3. 開關的狀態與動畫（`view.rs`）

- 既有的 `knob: Spring` 只給「套用圓角」使用。新增 `knob_machine: Spring` 和 `knob_locked: Spring`，參數與 `knob` 相同（`Spring::new(on, 0.25, 1.0)`）。載入表單時（目前設定 `self.knob = Spring::new(on, …)` 的地方）依照表單的值設定初始位置。
- 按住時圓鈕拉長的效果（`lift`）目前只看 `Hit::Round`。改為：`self.pressed` 與 `self.hover` 相同，而且是三個開關之一時，`lift.target = 1.0`。三個開關共用同一個 `lift`，因為同一時間只能按住一個。畫開關時，只有 `self.pressed == Some(這個開關)` 的那一個使用 `lift` 拉長，其他兩個的拉長量是 0。
- 新增 `toggle_scope_machine(&mut self)` 和 `toggle_scope_locked(&mut self)`，寫法照 `toggle_round`：呼叫表單的切換方法、設定對應 `knob_*` 的 `target`、`kick()`、減少動態時 `settle()`。
- 畫面更新時（`knob.run(dt, …)` 的地方）也要跑兩個新的彈簧，`moving` 以 `||` 合併。
- 畫開關的程式碼抽成一個私有函式，三個開關共用。參數包含軌道的位置、`on` 的進度（0～1）、是否滑過、拉長量、是否有鍵盤焦點、焦點框的範圍、透明度。「套用圓角」改用這個函式後，畫出來的結果要與改之前完全相同。焦點框的圓角半徑沿用現在的 15.0。

## 4. 操作（`window.rs`）

- `do_action` 新增 `Hit::ScopeMachine => with_app(|a| a.toggle_scope_machine())` 和 `Hit::ScopeLocked => with_app(|a| a.toggle_scope_locked())`。兩者都不需要呼叫 `request_preview`。
- 按 Enter 時，`Hit::Round` 目前不當成按它，而是按主要按鈕。兩個新開關也比照處理，也就是把 `h != Hit::Round` 的條件擴大為「不是三個開關之一」。空白鍵切換開關的行為，若既有程式只認 `Hit::Round`，也比照擴大。請在回報中寫出實際修改的條件。

## 5. 一開始要不要展開「進階」

既有的行為是設定檔有「備用資料夾名稱」時，填資料頁一開始就展開「進階」（測試 `設定檔有撞名時的名稱就一開始展開`）。這張單把條件擴大為：備用資料夾名稱有值、`scope_default` 是 `Machine`，或 `scope_locked` 是 `true`，三者有任何一個成立就展開。理由是打包的人改過的設定不應該藏起來。新增測試 `設定檔有範圍的設定就一開始展開`，分別測 `Machine` 和鎖定兩種情況。

## 6. 測試（`view.rs` 的 `tests`）

- `進階收起時點不到範圍開關`：收起時 `layout()` 不含兩個新的 `Hit`，`tab_stops()` 也不含。
- `進階展開時範圍開關在備用資料夾名稱下面`：展開後 `layout()` 含兩個新的 `Hit`。範圍開關的 `top` 大於 `adv_hint_rect().bottom`，鎖定開關的 `top` 大於範圍開關的 `bottom`。`make_rect(form_dy(true)).top` 大於 `scope_hint_rect().bottom + 12.0`。
- `tab_順序含範圍開關`：展開後 `tab_stops()` 依序含 `Btn(Advanced)`、`Btn(ScopeMachine)`、`Btn(ScopeLocked)`、`Btn(Round)`。既有的 tab 順序測試若因此需要修改期望值，只能在 `Advanced` 之後插入這兩個，其他順序不變，並在回報中列出改了哪個測試。
- `點範圍開關會切換`：比照既有測試點「套用圓角」的寫法（第 2407 行附近），在範圍開關中心按下再放開，表單的 `scope_default()` 變成 `Machine`。鎖定開關也測一次。
- `按住開關時只有那一個拉長`：按住範圍開關不放時，`pressed` 是 `ScopeMachine`，`lift.target` 是 1.0。若無法從測試讀到拉長量，就只檢查 `pressed` 和 `lift.target`。

## 做完長什麼樣子

- 三個自動檢查都通過。
- 上面列出的新測試都存在，名稱可以略有不同，但要在回報中對照列出。
- 收起「進階」時，畫面與修改前完全相同。
- 使用者開啟 `Dew.exe`、展開「進階」時，可以看到兩個開關和說明文字，外觀和「套用圓角」相同，淺色與深色都正常。這一項由使用者檢查。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要改 `builder`、`payload`、`stub`。
- 不要改「套用圓角」的外觀和行為。
- 不要讓一個開關自動改變另一個開關。
- 不要新增其他文字。畫面文字只有上面表格裡的兩句和一句說明。

## 審查時會特別檢查的地方

- 收起「進階」時兩個開關不能被點到，也不能被 Tab 走到。
- 三個開關共用畫法之後，「套用圓角」的外觀沒有改變。
- 打包時的設定（`build_config`）確實帶有開關的值。

## 回報時要逐項列出

- 單子沒有寫到、需要自行判斷的每一個地方，以及做了什麼決定。
- `ADV_EXTRA` 最後的數值和展開時說明文字到底下那排的實際間距。
- 修改過期望值的既有測試。
- 新測試的實際名稱。
