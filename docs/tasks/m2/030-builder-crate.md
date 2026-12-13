# 030：打包核心程式庫：把 make_installer 搬成 `builder` crate

- 狀態：待做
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
