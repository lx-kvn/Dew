# 168：輸入法為中文模式時，空白鍵沒有作用

- 狀態：完成（commit `fix(ui): 修正輸入法攔截空白鍵`）。2026-12-27 在虛擬機以注音中文模式測試，兩種範圍的空白鍵都可以切換勾選框。假 `imm32.dll` 放在安裝檔旁邊時，載入的是 System32 的檔案。使用者在 2026-12-27 手動確認 `Dew.exe` 的空白鍵和在輸入框輸入中文都正常
- 危險區：否
- 建議模型：Sonnet。原本使用 DeepSeek，免費額度用完後改用 Sonnet
- 審查：Opus 審查，並在虛擬機以注音輸入法測試
- 依賴：167，因為兩張單都修改 `crates/packager/src/window.rs`
- 相關：任務單 153、162

## 問題

任務單 153 在虛擬機測試時，使用微軟注音的中文模式按空白鍵，完成畫面的勾選框沒有反應。按 Shift 切換成英數模式之後正常。輸入法在中文模式會先處理空白鍵，視窗收到的按鍵是 `VK_PROCESSKEY`，不是 `VK_SPACE`。安裝檔、解除安裝程式和 `Dew.exe` 的主視窗都有相同的情況。

這些視窗自己不接受文字輸入，所以不需要輸入法。`Dew.exe` 的輸入框是獨立的子視窗，有自己的輸入法設定。

## 要改的檔案

- `crates/ui/src/system.rs`、`crates/ui/Cargo.toml`
- `crates/stub/src/ui/window.rs`、`crates/stub/tests/imports.rs`
- `crates/packager/src/window.rs`

## 1. `ui::system`

```rust
/// 讓視窗不使用輸入法。輸入法在中文或日文模式會先處理空白鍵，視窗就收不到。
/// 只影響這個視窗，不影響子視窗。
pub fn disable_ime(hwnd: HWND);
```

呼叫 `ImmAssociateContext(hwnd, HIMC::default())`，忽略傳回值。`Cargo.toml` 只在 `windows` 的 features 加上 `Win32_UI_Input_Ime`。

## 2. 呼叫的位置

兩個程式的主視窗在 `CreateWindowExW` 成功之後、顯示之前呼叫一次。不要對 `Dew.exe` 的輸入框呼叫。

## 3. `crates/stub/tests/imports.rs`

`imm32.dll` 加入 `ALLOWED_DIRECT`，並在旁邊以注釋說明，它是 Windows 的 KnownDLLs，所以一律從 System32 載入。Opus 會另外以假 DLL 測試。

## 測試

- `ui` 新增一個測試，建立不顯示的視窗，呼叫 `disable_ime` 之後，`ImmGetContext` 傳回空的值。呼叫之前不檢查，因為執行測試的環境可能沒有輸入法。
- 實際的按鍵由虛擬機測試。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p ui`
- `cargo test --locked -p packager`
- `cargo test --locked -p stub --test imports`

## 不要做的事

- 不要 commit，不要修改 `docs/`。
- 不要改成處理 `VK_PROCESSKEY`，也不要停用整個行程的輸入法。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。
