# 180：更新之後讓 Dew 顯示在最前方

- 狀態：完成（commit `fix(packager): 更新之後讓 Dew 顯示在最前方`）
- 危險區：否。修改的檔案會執行安裝檔，所以安裝的順序和參數不可以改變
- 建議模型：DeepSeek，沒有回應時改用 Sonnet
- 審查：Opus 逐行審查，並在虛擬機重新測試
- 依賴：176、178
- 相關：ADR-0021 第 6 節、[Issue 6](https://github.com/lx-kvn/Dew/issues/6)

## 要做什麼

2026-12-28 在虛擬機測試完整的更新流程。更新可以完成，但是重新開啟的 Dew 不在最前方，兩種安裝範圍都相同。所有使用者的範圍也出現一次安裝小視窗不在最前方的結果。

Windows 只允許符合條件的程式把自己的視窗移到最前方。啟動另一個程式的一方可以用 `AllowSetForegroundWindow` 把這個資格交給它。Dew 和更新程式目前都沒有交出資格，重新開啟的 Dew 也沒有要求顯示在最前方。

## 要改的檔案

- `crates/packager/src/update/updater.rs`
- `crates/packager/src/window.rs`

## 做法

1. `updater.rs` 新增 `fn allow_foreground(child: &Child)`，以 `child.id()` 呼叫 `AllowSetForegroundWindow`。呼叫失敗時忽略結果，因為這只影響視窗的前後順序。
2. `start_updater` 啟動更新程式成功之後，先呼叫 `allow_foreground`，再傳回 `Child`。
3. `reopen_app` 啟動 Dew 成功之後呼叫 `allow_foreground`，再傳回 `true`。啟動失敗時仍然傳回 `false`。
4. `window.rs` 的 `run` 在 `start` 是 `Some(Start::Result(_))` 時，於 `ShowWindow` 和 `UpdateWindow` 之後呼叫一次 `SetForegroundWindow(hwnd)`，並忽略結果。`start` 會在前面的 `match` 移動，所以要先以 `matches!` 保存這個條件。
5. 一般開啟 Dew 時不呼叫 `SetForegroundWindow`。`Start::Downloading` 也不呼叫。

## 做完長什麼樣子

- 既有的測試全部通過。這項行為需要真正的桌面，所以不新增單元測試，由 Opus 在虛擬機確認。
- 一般編譯和設定 `DEW_UPDATE_TEST_KEYS`、`DEW_UPDATE_TEST_PORT` 的編譯都沒有警告。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p packager`

## 不要做的事

- 不要使用 `AttachThreadInput`、模擬鍵盤輸入或暫時設為最上層視窗來取得最前方的位置。使用者可能已經切換到其他程式，Windows 拒絕時應該接受。
- 不要改變等待、驗證、安裝和重新開啟的順序，也不要改變啟動程式的參數。
- 不要修改其他檔案，不要 commit。

## 回報

單子沒有寫到而需要自行判斷的地方，要逐項列出。

## 全部單子共用的規定

- 有 `unsafe` 的地方，上面寫 `// SAFETY:` 說明為什麼安全。
- 註解用繁體中文的書面語。
- 測試不可以碰使用者真正的檔案和登錄表。

## 審查結果

由 DeepSeek 實作，Opus 逐行審查，沒有要求修改。`start` 的 `match` 和顯示視窗的程式位於 `run_inner`，所以第 4 項改在這個函式。

2026-12-28 在虛擬機以 0.2.0 和測試用的 0.2.1 重新測試，20 項全部通過。兩種安裝範圍的小視窗和重新開啟的 Dew 都在最前方。安裝小視窗的檢查改為在 0.5 秒內重複確認，因為第一次測試在視窗剛建立時就讀取結果，可能早於視窗移到最前方的時間。
