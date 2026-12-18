# 067：打包工具的測試不再受執行測試的電腦的動畫設定影響

- 狀態：完成（924b824）
- 危險區：否（只改打包工具的畫面狀態和測試）
- 建議模型：DeepSeek V4.1 Flash（OpenCode 的 `build`）
- 審查：Opus 審查 diff，並在本機跑三個自動檢查
- 依賴：無
- 相關：任務單 039（打包工具的製作和完成頁）、`crates/ui/src/system.rs` 的 `system_reduced_motion`

## 要做什麼

2026-12-18 repo 第一次推上 GitHub，CI 的第一次執行失敗了。失敗的測試是 `crates/packager/src/view.rs` 的 `進階動畫會播完停下來_中途反轉不跳`，錯誤訊息顯示 `half` 的值是 `1`。

失敗的原因如下。`App::kick` 每次開始播放動畫前，都會呼叫 `system_reduced_motion()` 讀取 Windows 的「顯示動畫效果」設定，並寫入 `self.reduced`。GitHub 的 Windows 執行環境關閉了這個設定，所以 `reduced` 變成 `true`，「進階」區塊在第一次 `toggle_advanced` 時就直接展開完畢。測試預期動畫播到一半，所以斷言失敗。使用者的電腦開啟了這個設定，所以本機的測試一直通過。

本次要讓 `App` 透過一個可以替換的函式讀取這個設定。正式執行時仍然讀取系統設定，測試時固定為「不減少動態」，讓測試結果不受執行測試的電腦影響。正式執行時的行為不變。

### 具體的改法

1. 在 `App` 結構新增一個欄位，放在 `reduced` 欄位的正下方：

   ```rust
   /// 讀取系統是否要求減少動態的函式。正式執行時是 `system_reduced_motion`。
   /// 測試時換成回傳固定值的函式，讓結果不受執行測試的電腦的設定影響。
   read_reduced: fn() -> bool,
   ```

2. 在 `App::new` 裡，於 `reduced: false,` 的下一行加上 `read_reduced: system_reduced_motion,`。`App::new` 的簽章 `pub fn new(dpi: f32, dark: bool) -> Self` 不變。

3. `App::kick` 裡的 `self.reduced = system_reduced_motion();` 改成 `self.reduced = (self.read_reduced)();`。`kick` 的其他內容不變。

4. 在 `mod tests` 裡新增一個輔助函式，放在 `fn app_with_form()` 的前面：

   ```rust
   /// 測試用的 App。動畫一律照常播放，不讀取執行測試的電腦的系統設定。
   fn new_app() -> App {
       let mut app = App::new(96.0, false);
       app.read_reduced = || false;
       app
   }
   ```

5. `mod tests` 裡目前有 8 處呼叫 `App::new(96.0, false)`，全部改成呼叫 `new_app()`。原本寫 `let app = App::new(96.0, false);`（沒有 `mut`）的那一處改成 `let app = new_app();`，其他寫 `let mut app = ...` 的保持 `mut`。改完後 `mod tests` 裡除了 `new_app` 本身以外，不可以再有 `App::new(` 的呼叫。

6. 目前有一個測試在 `app.progress(50, 100);` 之後寫了 `app.reduced = false;`。這一行原本是為了避開系統設定。改完後 `new_app` 已經固定了設定，而且下一次 `kick` 會覆寫 `reduced`，所以刪除這一行。

7. 新增一個測試，確認減少動態時「進階」直接到位。這個測試驗證 `read_reduced` 確實被 `kick` 使用：

   ```rust
   #[test]
   fn 減少動態時進階直接展開和收起() {
       let mut app = app_with_form();
       app.read_reduced = || true;
       app.toggle_advanced();
       assert!(app.adv_open);
       assert_eq!(app.adv_progress(), 1.0);
       app.toggle_advanced();
       assert!(!app.adv_open);
       assert_eq!(app.adv_progress(), 0.0);
   }
   ```

   這個測試放在 `進階動畫會播完停下來_中途反轉不跳` 的正下方。

## 要改的檔案（不在這裡的不要碰）

- `crates/packager/src/view.rs`
- `docs/tasks/m4/067-test-reduced-motion.md`（這張單，做完填「結果」一節）

`crates/ui/src/system.rs`、`crates/packager/src/window.rs`、`crates/stub/` 都不要改。stub 也會讀這個設定，但讀取的地方在 `crates/stub/src/ui/window.rs`，不在測試會執行的程式裡，所以這張單不處理 stub。

## 做完長什麼樣子

- `kick` 不再直接呼叫 `system_reduced_motion()`。整個 `view.rs` 裡，`system_reduced_motion` 只出現在 `use` 那一行和 `App::new` 裡。
- `mod tests` 裡除了 `new_app` 以外沒有 `App::new(` 的呼叫。
- `app.reduced = false;` 那一行已經刪除。
- 新測試 `減少動態時進階直接展開和收起` 通過。
- 原本的所有測試都通過，而且沒有修改任何測試的斷言。
- 三個自動檢查都通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
```

這張單沒有改 stub，所以不需要跑 stub 的測試。

## 不要做的事

- 不要改 `App::new` 的參數。
- 不要用 `#[cfg(test)]` 讓正式程式和測試走不同的程式碼。
- 不要修改任何既有測試的斷言或等待的格數來讓測試通過。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及三個指令的結果（通過的測試數量）。
- 單子沒有寫到、需要自行判斷的地方，逐項列出。沒有的話寫「無」。

## 結果

### 改了哪些地方

- `crates/packager/src/view.rs` 的 `App` 結構在 `reduced` 欄位下面新增 `read_reduced: fn() -> bool`。這個欄位存的是讀取系統設定用的函式。
- `App::new` 在 `reduced: false,` 下面新增 `read_reduced: system_reduced_motion,`。`App::new` 的簽章沒有改。
- `App::kick` 改成呼叫 `(self.read_reduced)()`。`kick` 的其他內容沒有改。
- `mod tests` 新增輔助函式 `new_app`，放在 `app_with_form` 前面。這個函式建立 `App` 之後把 `read_reduced` 換成回傳 `false` 的函式。
- `mod tests` 原本 8 處 `App::new(96.0, false)` 都改成呼叫 `new_app()`。原本沒有 `mut` 的那一處維持沒有 `mut`。`app_with_form` 也是其中之一，它改成先呼叫 `new_app()` 再填假的掃描結果。
- 刪除 `製作中_進度條追上進度_做完等跑到底才換頁` 裡的 `app.reduced = false;`。
- 在 `進階動畫會播完停下來_中途反轉不跳` 下面新增測試 `減少動態時進階直接展開和收起`。這個測試把 `read_reduced` 換成回傳 `true`，驗證展開和收起都直接到位。

### 三個指令的結果

- `cargo fmt --check` 通過，沒有輸出。
- `cargo clippy --all-targets --locked -- -D warnings` 通過，沒有警告。
- `cargo test --locked --workspace --exclude stub` 全部通過。各套件的通過數量如下：`builder` 63 個、`builder` 的 `cli` 整合測試 10 個、`packager` 69 個、`payload` 44 個、`ui` 7 個，合計 193 個通過、0 個失敗。`builder` 另有 1 個需要測試資料的測試被忽略。新增的 `減少動態時進階直接展開和收起` 通過，原本的測試全部通過，沒有修改任何斷言。

### 單子沒有寫到、需要自行判斷的地方

- 單子要求 `system_reduced_motion` 只出現在 `use` 那一行和 `App::new` 裡。實際上這個名稱還出現在新增欄位的注釋中，因為單子第 1 點給的注釋文字本身就寫了這個名稱。程式碼中真正呼叫它的地方只有 `App::new`。
- 單子說 `new_app` 放在 `app_with_form` 前面。有幾個使用 `new_app` 的測試寫在它前面，Rust 允許同一模組內先使用後定義的函式，所以沒有調整這些測試的位置。
