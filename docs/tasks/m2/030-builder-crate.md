# 030：打包核心程式庫：把 make_installer 搬成 `builder` crate

- 狀態：完成（commit 見 README 總表）
- 危險區：否（不碰安裝端；只寫打包的人自己選的輸出檔）
- 建議模型：Sonnet
- 審查：Opus
- 依賴：—
- 相關：ADR-0008（負載格式）、ADR-0010、ADR-0011、任務單 009／018／029（`make_installer` 的由來）、CONTEXT.md「打包工具」「負載」

## 要做什麼

M1 的打包是 `crates/stub/examples/make_installer.rs` 這支手動測試小工具。M2 的命令列（034）和畫面都要用同一份打包程式，所以先把它搬成一個程式庫。

1. 新增 `crates/builder`（`[lib]`，套件名 `builder`），加進 workspace 的 `members`。相依：`payload`、`crc32fast`、`windows`（只開要用的 feature）。**不要**相依 `stub`。
2. 公開這些（名字可以調，但要在本單「結果」寫下實際的）：
   ```rust
   pub struct Plan {
       pub source: PathBuf,         // 來源資料夾
       pub app_id: String,          // 32 個小寫十六進位（032 之後由可讀 ID 算出）
       pub app_name: String,
       pub app_version: String,
       pub publisher: String,       // 可以是空的
       pub folder_name: String,
       pub main_exe: String,        // `/` 分隔、相對 source
       pub icon: IconSource,
   }
   pub enum IconSource { None, Png(PathBuf), FromMainExe }
   pub struct Progress { pub done_bytes: u64, pub total_bytes: u64 }
   pub fn build(plan: &Plan, stub_exe: &Path, out: &Path,
                progress: &mut dyn FnMut(Progress)) -> Result<Summary, BuildError>;
   pub fn folder_from_name(name: &str) -> Option<String>;   // 029 的規則原封不動搬過來
   ```
   - `Summary` 至少有檔案數、輸出大小。`BuildError` 是 enum，`Display` 用繁體中文，訊息要講到是哪個檔案出事。
   - 進度：讀檔算 CRC 和寫負載時都要回報，不用每個位元組都報，大約每 1 MB 或每個檔案報一次就好。
3. 輸出檔的安全規則：
   - **先寫到同一個資料夾裡的暫存檔**（例如 `輸出名.exe.dew-tmp`），全部寫完、`flush` 之後再改名蓋過去。失敗時刪掉暫存檔，不留寫一半的 exe，也不動原本已經存在的同名輸出檔。
   - **輸出檔在來源資料夾裡面就拒絕**（會把自己打進去）。比對前兩邊都轉成絕對路徑。
   - 寫之前先 `Manifest::validate`，不合格就不建任何檔案（跟 029 一樣）。
4. `make_installer.rs` 改成呼叫 `builder::build` 的薄殼，參數和輸出訊息不變，`stub` 的 `[dev-dependencies]` 加 `builder`。`folder_from_name` 的測試搬到 `builder`。
5. 單元測試（在測試自己建的暫存資料夾）：
   - 小資料夾打包後用 `payload::open` 讀回來，清單、檔案內容、CRC 都對。
   - 輸出在來源裡面 → 錯誤，什麼都沒建。
   - 清單不合格（例如 `main_exe` 不存在於檔案清單）→ 錯誤，輸出檔沒建、暫存檔沒留。
   - 已經有同名輸出檔、這次打包失敗 → 原本的檔案內容不變。

## 要改的檔案（不在這裡的不要碰）

- `Cargo.toml`（workspace `members`）、`Cargo.lock`
- `crates/builder/**`（新的）
- `crates/stub/examples/make_installer.rs`、`crates/stub/Cargo.toml`（只加 dev-dependency，`[[example]]` 設定照舊）
- 紀錄：本單、`docs/tasks/README.md`

## 做完長什麼樣子

- `cargo run -p stub --example make_installer -- …`（參數同 029）照樣做得出能裝的安裝檔：用 `../實驗/測試資料/haze-0.2.0`、名稱 `DewTest Haze`、測試用 app_id 打包，用 `stub.exe --install-to … --test-env …` 裝進暫存資料夾成功，再用 `uninstall.exe --test-env …` 拆乾淨。
- 上面列的單元測試都有、都過。
- 三個自動檢查都過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## 不要做的事

- 不動 `payload`、不動空殼（`crates/stub/src/**`）。
- 不做掃描猜值（031）、可讀 ID（032）、設定檔（033）、命令列（034）。
- 不加新的外部套件。

## 結果

2026-12-13，Sonnet 實作、Opus 審過。Opus 看過的判斷：`[[example]]` 拿掉 `test = true`（範例裡沒測試了）；函式庫裡初始化 COM 不理會回傳值（呼叫端可能已經用別的模式初始化，真的不能用時後面的 `CoCreateInstance` 會報錯）；進度總量用兩倍檔案大小。都同意。

Opus 另外用測試名稱自己裝拆一次：程式的東西（安裝資料夾、解除安裝資料夾、捷徑、`Uninstall\<app_id>` 機碼）都清乾淨；剩下測試環境的空資料夾、`Uninstall` 這層父機碼（正式環境本來就有）和交棒用的暫存 uninstall.exe（下次執行會清），跟 M1 驗收一樣。

### 實際公開的 API（`crates/builder`）

- `Plan { source, app_id, app_name, app_version, publisher, folder_name, main_exe, icon }`
- `IconSource::{None, Png(PathBuf), FromMainExe}`
- `Progress { done_bytes, total_bytes }`：`total_bytes` ＝ 來源檔案總大小的兩倍（算 CRC 讀一遍、寫負載再讀一遍），`done_bytes` 只增不減，最後等於 `total_bytes`
- `Summary { file_count, output_size, icon_png_len: Option<usize> }`
- `BuildError`（`Display` 繁體中文，帶檔案路徑）：`OutputInsideSource`、`ReadSource`、`ReadIcon`、`ExtractIcon`、`ReadStub`、`TooLarge`、`Manifest`、`WriteOutput`、`Payload`
- `build(&Plan, stub_exe: &Path, out: &Path, progress: &mut dyn FnMut(Progress)) -> Result<Summary, BuildError>`
- `folder_from_name(&str) -> Option<String>`
- 內部：`icon.rs`（從 exe 挖圖示轉 PNG，原本在 make_installer）、`name.rs`、`error.rs`

### 做法

- 先檢查輸出檔不在來源資料夾裡（兩邊 `canonicalize`，輸出檔還不存在就轉它的資料夾再接檔名），再掃檔案、算 CRC、取圖示、`Manifest::validate`，都過了才建 `輸出名.exe.dew-tmp`，寫完 `flush`＋`sync_all` 後改名蓋過去；任何一步失敗就刪暫存檔。
- 進度大約每 1 MB 或每個檔案結束回報一次。
- `make_installer.rs` 變成薄殼（參數、輸出訊息不變）；`stub` 加 `[dev-dependencies] builder`，`[[example]]` 拿掉 `test = true`（範例裡已經沒有測試）。

### 測試（`crates/builder/src/tests.rs`，7 個）

1. 打包後讀得回來（清單、順序、內容、CRC、進度單調且到滿、沒留暫存檔）
2. 輸出在來源裡面就拒絕（含用 `..` 繞回來源）
3. 清單不合格（`main_exe` 不存在）就什麼都不建
4. 失敗時不動原本的輸出檔（app_id 不合格、空殼讀不到兩種）
5. 成功時蓋掉舊的輸出檔
6. 指定 PNG 圖示會放進清單
7. 安裝資料夾名從程式名稱取（原 029 的測試）

測試用測試程式自己（`current_exe`）當空殼，暫存資料夾在 `%TEMP%`、結束刪掉。

### 手動驗證

1. `cargo build --release -p stub`。
2. `make_installer` 用 `haze-0.2.0`、名稱 `DewTest Haze`、隨機 app_id、`Haze.exe` 打包到 `../實驗/030-輸出/`：2 個檔案、圖示 PNG 20127 bytes，安裝檔做出來。
3. `安裝檔.exe --install-to <暫存根目錄>\DewTest Haze --test-env <暫存根目錄> Software\DewTest\030-<隨機> --log …`：exit 0，日誌「成功：2 個檔案」，安裝資料夾、uninstall.exe、開始功能表捷徑、登錄表都在暫存根目錄／測試機碼底下。（第一次 `--install-to` 指到還不存在的兩層資料夾，空殼回「建安裝資料夾失敗」並乾淨還原；改成暫存根目錄正下一層就成功。與本單無關。）
4. `uninstall.exe --test-env … --no-ui`：exit 0，「完成：拆掉 16 項」。
5. 確認安裝資料夾、解除安裝資料夾、開始功能表捷徑都沒了；測試機碼手動刪除、暫存資料夾整個刪除。
