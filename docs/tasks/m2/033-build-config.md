# 033：打包設定檔（`.dew.json`）讀寫

- 狀態：待做
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：031、032
- 相關：ADR-0011、CONTEXT.md「打包設定檔」

## 要做什麼

1. 格式（JSON，UTF-8，存檔時縮排兩格、欄位照下面順序）：
   ```json
   {
     "format": 1,
     "readable_id": "com.lai.haze",
     "name": "Haze",
     "publisher": "Lai",
     "folder_name": "Haze",
     "main_exe": "Haze.exe",
     "icon": { "kind": "from_main_exe" },
     "round_icon": false,
     "source": "dist/haze-0.2.0"
   }
   ```
   - `icon` 三種：`{"kind":"none"}`、`{"kind":"from_main_exe"}`、`{"kind":"png","path":"assets/icon.png"}`。
   - `source`、`icon.path` 存**相對設定檔所在資料夾**的路徑（`/` 分隔）；讀進來時轉回絕對路徑。跟設定檔不在同一個磁碟、算不出相對路徑時才存絕對路徑。
   - `round_icon` 先只存、不處理（G3 圓角是 M2 第 3 步）。
   - 版本號不存（ADR-0011）。
2. `BuildConfig::load(path)`、`BuildConfig::save(path)`：
   - `format` 不是 1 → 錯誤「這個設定檔是比較新的 Dew 做的」。
   - 不認得的欄位：讀的時候忽略、存的時候不保留（先這樣，寫進本單「結果」）。
   - `readable_id` 讀進來要過 032 的 `normalize_readable_id`。
   - 存檔先寫暫存檔再改名，跟 030 的輸出檔一樣。
3. `BuildConfig::to_plan(&self, version: &str) -> Result<Plan, …>`：App ID 用 `app_id_from(readable_id)`，其他照搬。
4. 測試：存了再讀回來一樣；相對路徑在設定檔搬到別的資料夾（連同來源一起搬）之後還對；`format: 2` 被拒；壞掉的 JSON 錯誤訊息講得出哪一行。

## 要改的檔案（不在這裡的不要碰）

- `crates/builder/**`、`crates/builder/Cargo.toml`（可以加 `serde`、`serde_json`，跟 `payload` 用同一版）
- 紀錄：本單、`docs/tasks/README.md`

## 做完長什麼樣子

- 測試都過，三個自動檢查都過。

## 不要做的事

- 不做命令列、不做畫面。
- 不在設定檔裡存 App ID 本身（只存可讀 ID）。
