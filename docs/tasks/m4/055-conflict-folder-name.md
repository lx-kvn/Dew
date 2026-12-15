# 055：清單和打包設定多一格「撞名時的名稱」

- 狀態：完成（commit 見 README 總表；2026-12-15 DeepSeek 做、Opus 審過）
- 危險區：否（負載清單多一個可以省略的欄位，不動找負載起點的程式）
- 建議模型：DeepSeek V4.1 Flash（OpenCode 的 `build`，2026-12-15 使用者決定原本給 Sonnet 的單改給它）
- 審查：Opus
- 依賴：無
- 相關：ADR-0013 第 6 點、ADR-0008；CONTEXT.md「撞名時的名稱」；任務單 029（資料夾名規則）

## 要做什麼

1. **負載清單**（`crates/payload/src/manifest.rs`）：多一個欄位 `conflict_folder_name: Option<String>`，JSON 裡沒有就是 `None`，`None` 時寫出去不要出現這個鍵（`skip_serializing_if`）。讀的時候照 `folder_name` 的規則檢查（只能 ASCII 可見字元和空白、不准的字元、保留名），不合格是讀取錯誤。
2. 加一個函式給安裝檔用：`manifest.conflict_folder_name_or_default()` → 有填就用，沒填就是 `"<folder_name> 2"`。
3. **打包設定**（`crates/builder/src/config.rs`，`.dew.json`）：多一個可以省略的欄位 `conflict_folder_name`，存檔時沒填就不寫。打包時帶進清單。檢查跟 `folder_name` 一樣；另外不能跟 `folder_name` 一樣（不分大小寫），錯誤訊息講清楚。
4. **打包命令列** `dew-builder`：多一個選項 `--conflict-folder-name <名稱>`（照現有選項的寫法），寫進說明。

## 要改的檔案（不在這裡的不要碰）

- `crates/payload/src/manifest.rs`、`crates/payload/src/tests.rs`
- `crates/builder/src/config.rs`、`crates/builder/src/lib.rs`（帶進清單的地方）、`crates/builder/src/name.rs`（要共用檢查的話）、`crates/builder/src/tests.rs`
- `crates/builder/src/bin/` 底下的命令列
- `crates/builder/src/config/tests.rs`：設定檔的新測試放這裡。
- 只補新欄位（`conflict_folder_name: None` 之類），其他一行都不要動（2026-12-15 DeepSeek 回報漏列，Opus 補上）：
  - `crates/stub/src/env.rs`（測試用的 `manifest_for`）
  - `crates/builder/src/id.rs`（測試裡的 `Manifest { .. }`）
  - `crates/packager/src/make.rs`、`crates/packager/src/form.rs`（`BuildConfig { .. }`；form 從設定檔讀進來的要原樣帶著，存回去時不要弄丟，畫面不改）

## 做完長什麼樣子

- 舊的清單（沒有這個欄位）照樣讀得懂；有填的讀得回來；填了不准的名字讀取失敗。
- 舊的 `.dew.json` 照樣讀得懂；存檔沒填時檔案裡不出現這個鍵。
- 跟 `folder_name` 一樣時打包報錯。
- 預設值測試：`"Haze"` → `"Haze 2"`。
- 三個自動檢查都過。

## 要跑的指令

同 051。

## 不要做的事

- 不要升負載格式版本（ADR-0008：不認得的欄位忽略，舊空殼讀得懂）。
- 不要動打包工具的畫面（056）、不要動安裝檔（061）。

## 結果

- 2026-12-15：DeepSeek 第一次照單做時發現漏列檔案（加欄位後清單外 6 個地方編譯不過），停下來回報、沒動任何檔案。Opus 補了「要改的檔案」，第二次做完。
- Opus 審查時改了一處：DeepSeek 把負載清單的資料夾名規則整份抄進 `builder/src/name.rs`，改成負載那邊公開 `payload::check_folder_name`，清單和打包工具共用同一個檢查。
- 三個檢查都過（stub lib 171 個，一個一個跑）。
