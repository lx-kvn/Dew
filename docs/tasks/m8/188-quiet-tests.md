# 188：執行測試時不跳出視窗

- 狀態：完成（2026-12-29，與這份紀錄同一個 commit）
- 危險區：是，只因為 `crates/stub/src/end_apps.rs` 在清單中。這張單只改該檔案的測試模組，不改變正式程式的行為
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：無
- 相關：使用者在 2026-12-29 回報，執行測試時會跳出終端機並搶走焦點，左上角也會反覆出現「Dew 測試 App」視窗

## 原因

- `packager` 和 `stub` 的 `main.rs` 開頭都有 `#![windows_subsystem = "windows"]`，測試程式也會套用這個設定，所以沒有主控台。測試程式啟動 `cmd`、`whoami`、`icacls` 這類主控台程式時，Windows 會為每一個程式開啟新的終端機視窗。程式以非零的代碼結束時，Windows 終端機不會關閉視窗。2026-12-29 的兩次 packager 測試留下 13 個終端機。
- `end_apps.rs` 的測試需要有視窗的 App，視窗顯示在螢幕左上角 (40, 40)。視窗已經設定為不取得焦點，但是使用者看得到。

## 要做什麼

1. 兩個 `main.rs` 的屬性改為 `#![cfg_attr(not(test), windows_subsystem = "windows")]`，旁邊以注釋說明原因。正式版和 debug 版的執行檔仍然必須是視窗子系統。
2. 檢查 `packager`、`stub`、`builder` 的 `src` 測試模組和 `tests/`。如果某個測試啟動的主控台程式仍然可能開啟新的主控台，就在該測試加上 `CREATE_NO_WINDOW`。例如，父行程是 `DETACHED_PROCESS`、`stub.exe` 或 `Dew.exe` 時，子行程不會繼承主控台。不可以為此修改正式程式的行為。如果正式程式本身會讓使用者看到終端機，在回報中說明，不要修改。
3. `end_apps.rs` 的測試視窗移到所有螢幕以外，例如座標 (-32000, -32000)，並加上 `WS_EX_TOOLWINDOW`，讓視窗不出現在工作列。`IsWindowVisible` 仍然必須是 `true`，因為正式程式和 Restart Manager 依照可見的視窗判斷程式類型。如果 Restart Manager 因為 `WS_EX_TOOLWINDOW` 改變判斷結果，就不使用這個樣式，並在回報中說明。
4. `copy_app` 會把目前的測試程式改成視窗子系統。測試程式改為主控台子系統之後，`Role` 是 `Console` 的 App 應該維持主控台子系統，確認兩種 App 的判斷結果仍然正確。
5. 其他會顯示視窗的測試也要處理。先搜尋 `CreateWindowExW`、`ShowWindow`、`MessageBoxW` 和會啟動 `stub.exe` 的整合測試，在回報中列出結果。

## 要改的檔案

- `crates/packager/src/main.rs`、`crates/stub/src/main.rs`，只改屬性和測試模組
- `crates/stub/src/end_apps.rs`，只改測試模組
- `crates/packager`、`crates/stub`、`crates/builder` 的其他測試程式，只在第 2 項需要時修改

## 做完長什麼樣子

- 以背景的隱藏主控台執行 `packager` 的全部測試，以及 `stub` 的 `end_apps::`、`silent::apps::` 和 `self_delete::` 測試，期間沒有任何新的可見視窗出現在螢幕範圍內，前景視窗也沒有因為測試而改變。
- 檢查方式是使用指令碼每 20 毫秒列舉可見的最上層視窗，記錄開始之後新出現的視窗、位置、類別和行程名稱。指令碼放在 `../實驗/工具/watch_windows.ps1`，不讀取其他程式的視窗標題，只記錄行程名稱、類別和位置。`WindowsTerminal.exe` 的 `CASCADIA_HOSTING_WINDOW_CLASS` 和 `conhost.exe` 的 `ConsoleWindowClass` 都要計算在內。
- 確認編譯出來的 `stub.exe` 和 `Dew.exe` 的 PE 子系統仍然是 2。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p packager
cargo test --locked -p stub -- --test-threads=1 end_apps:: silent::apps:: self_delete::
```

全部測試由 Opus 執行一次。

## 審查重點

- 正式程式沒有任何行為改變，而且執行檔的子系統不變。
- `end_apps.rs` 的 `#[cfg(test)]` 模組以外沒有差異。
- 沒有刪除、忽略或放寬任何測試。

## 不要做的事

- 不要 commit，不要修改文件。
- 不要變更使用者的 Windows 終端機設定或預設終端機。
- 不要關閉不是自己啟動的程式或視窗。
- 使用者正在使用這台電腦。修正之前不要執行會跳出視窗的測試，修正之後先執行一個測試確認沒有視窗，再執行其他測試。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 結果（2026-12-29）

- 兩支程式的測試改用主控台子系統，測試啟動的程式會使用同一個主控台。正式版和 debug 版的執行檔仍然是視窗子系統。
- 測試 App 的視窗移到所有螢幕以外，並使用 `WS_EX_TOOLWINDOW`。Restart Manager 的判斷結果沒有改變。
- 沒有任何測試需要加上 `CREATE_NO_WINDOW`，也沒有發現正式程式會讓使用者看到終端機。
- 全部測試在監看視窗的情況下執行一次並通過，其中 stub 的 1050 個測試全部執行。期間沒有出現終端機，測試的視窗也沒有出現在螢幕範圍內或取得焦點。存在時間短於 20 毫秒的視窗可能沒有被記錄。
