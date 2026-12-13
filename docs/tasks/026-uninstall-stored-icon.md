# 026：解除安裝畫面用打包時放的那張圖示

- 狀態：待做
- 危險區：是（安裝時多寫一個檔案進日誌、解除安裝要拆掉它）
- 建議模型：Opus
- 審查：—（Opus 自己寫）
- 依賴：021、024（兩張都改安裝／解除安裝核心，024 先做完再做這張，免得順序互相打架）
- 相關：ADR-0009、任務單 018、021、`CONTEXT.md`「解除安裝資料夾」

## 為什麼

021 決定解除安裝畫面的圖示從裝好的主程式 exe 現挖，不存 PNG（2026-12-13）。手測 025 時，Opus 用 `make_installer --icon` 放一張自己做的圖打包，結果安裝畫面顯示那張圖，解除安裝畫面卻是從 exe 挖出來的另一張，兩個畫面的圖示不一樣。打包的人自己放圖（018）、之後自動套 G3 圓角（路線圖），都會碰到這個問題。2026-12-13 使用者決定：解除安裝也用打包時放的那張圖。

## 要做什麼

1. **安裝時存下來**：清單有 `icon_png` 時，在寫完 uninstall.exe 之後，把那張 PNG 寫到解除安裝資料夾的 `icon.png`（檔名放 `install.rs` 的常數，跟 `UNINSTALL_EXE` 放一起）。照 `write_uninstall_exe` 的做法：**先記日誌** `Op::CreateFile { path, size, crc32 }`，成功後才用 `create_new` 寫檔、`sync_all`。清單沒有圖示就不寫、不記。
   - 加一個停止點 `after_icon`，讓回滾測試能停在這裡。
2. **解除安裝時拆掉**：不用寫新程式。它是日誌裡普通的 `CreateFile`，倒著拆時會跟著拆；內容被改過的話照既有規則留下。確認 024 改過的拆除順序下，`icon.png` 跟 uninstall.exe 一樣在解除安裝資料夾被拆之前拆掉。
3. **解除安裝畫面讀它**（`main.rs` 的 `uninstall_screen`）：
   - 先找 `AllowedRoots::uninstall_dir()` 裡的 `icon.png`。條件：路徑過 `check_in_uninstall_dir`、是一般檔案（不是資料夾或連結）、大小不超過 `payload::MAX_ICON_LEN`、開頭是 `PNG_SIGNATURE`。全部符合才用 `AppIcon::Png`。
   - 不符合或沒有這個檔（舊版裝的、打包時沒放圖）→ 照舊從主程式 exe 挖 → 再不行用一般程式圖示。
   - 讀檔失敗不能讓解除安裝失敗，只是換下一個來源。WIC 解不開的話，`IconSources::load` 本來就會退回一般圖示，不用另外處理。
4. 註解和 `CONTEXT.md` 記清楚：解除安裝資料夾裡現在有 uninstall.exe、日誌和 `icon.png`。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`（和 `install/tests.rs`）
- `crates/stub/src/main.rs`（`uninstall_screen` 和它的測試）
- `crates/stub/tests/roundtrip.rs`
- `CONTEXT.md`、`docs/adr/` 裡講解除安裝資料夾內容的那份（如果有寫到）
- 這張單、`docs/tasks/README.md`

## 做完長什麼樣子（可以檢查的條件）

- 清單有圖示時，安裝完解除安裝資料夾裡有 `icon.png`，內容和清單的 `icon_png` 一模一樣，日誌裡有對應的 `CreateFile`；沒圖示時沒有這個檔、日誌也沒記。
- 停在 `after_icon` 回滾：`icon.png` 被拆掉，解除安裝資料夾不留東西。
- 裝完再拆（roundtrip）：`icon.png` 不留。
- `uninstall_screen`：有合法的 `icon.png` → `AppIcon::Png`；沒有 → `AppIcon::Exe`；`icon.png` 太大、不是 PNG 開頭、是資料夾 → 退回 `AppIcon::Exe`。
- 手測（`--test-env`）：用 `make_installer --icon` 放一張明顯不一樣的圖打包，裝完開解除安裝畫面，圖示跟安裝畫面同一張。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## 不要做的事

- 不要改 `icon.png` 以外的安裝順序，也不要動 024 定好的拆除順序。
- 不要在空殼本體裡加 PNG 編碼或圓角處理：圖示怎麼做是打包工具的事，空殼只負責存、讀、畫。
- 不要在測試裡跑沒有 `--test-env` 的安裝或解除安裝。
