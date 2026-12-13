# 033：打包設定檔（`.dew.json`）讀寫

- 狀態：完成（commit 見 README 總表）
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

## 結果

實際公開的 API（`crates/builder/src/config.rs`，從 crate 根匯出）：

- `BuildConfig { readable_id, name, publisher, folder_name, main_exe, icon: IconSource, round_icon, source: PathBuf }`
- `BuildConfig::load(&Path) -> Result<BuildConfig, ConfigError>`、`save(&self, &Path) -> Result<(), ConfigError>`、`to_plan(&self, version: &str) -> Result<Plan, ConfigError>`
- `ConfigError`（自己的型別，`Display` 繁體中文）：`Read`、`Write`、`Parse`（訊息含行號）、`NewerFormat(n)`、`BadFormat(0)`、`BadId(IdError)`、`BadPath`
- 順手改 `lib.rs`：`IconSource` 加 `PartialEq, Eq`（比較設定用）。`build` 沒動；暫存檔路徑沿用 `temp_path`（`.dew-tmp`）。
- 新增相依：`serde`（derive）、`serde_json`，版本同 `payload`。

規則：

- 不認得的欄位：讀時忽略（頂層和 `icon` 裡都是），存時不保留。
- 先只讀 `format`：大於 1 回「這個設定檔是比較新的 Dew 做的」（即使新版欄位對不上也是這個訊息）；等於 0 回 `BadFormat`；缺 `format` 當格式錯誤。
- `publisher`、`round_icon` 缺少時當成空字串、`false`；其他欄位缺了就報錯並講出欄位名。
- `readable_id` 讀進來、存出去、`to_plan` 時都過 `normalize_readable_id`（讀進來存整理後的）；存檔不合格就拒絕且不動原檔。
- 路徑：讀進來一律轉絕對路徑（相對的接在設定檔所在資料夾後面，`/` 分隔，並消掉 `..`）；存檔時兩邊轉絕對後算相對路徑（可有 `..`，比對不分大小寫），不同磁碟才存絕對路徑；相同資料夾存 `.`。
- 存檔：縮排兩格、欄位順序固定、結尾換行；寫同資料夾 `.dew-tmp` 暫存檔、`sync_all` 後改名，失敗刪暫存檔。
- `to_plan` 的版本字串原樣放進 `Plan.app_version`，不檢查。

測試（`crates/builder/src/config/tests.rs`）：存了再讀回來一樣（三種圖示）、存檔格式和欄位順序（整份文字比對）、相對路徑用 `/`、設定檔連同來源搬家後還對、來源在設定檔外面時用 `..`、不同磁碟存絕對路徑（含 `relative` 的幾個例子）、`format: 2` 和 `format: 0` 被拒、壞 JSON 訊息含行號和檔名、缺欄位講出欄位名、讀不到檔、可讀 ID 讀進來整理並檢查、不認得的欄位忽略且不保留、存檔拒絕壞 ID 且不動原檔、存檔失敗不留暫存檔、`to_plan` 照搬並算出 App ID（用 032 的固定值）。

2026-12-14 Opus 審過。小幫手的判斷（`format` 先單獨讀、缺 `publisher`／`round_icon` 給預設、三個地方都檢查可讀 ID、同資料夾存 `.`）都同意。Opus 改了一處：JSON 壞掉時位置用中文講在前面（「第 3 行第 10 個字附近」），serde 的英文原文放在括號裡，測試改成比對「第 3 行」。
