# 001：正式專案骨架

- 狀態：完成（見 git log 中「feat: 建立正式專案骨架」那筆）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus 看一眼結構
- 依賴：無
- 相關：ADR-0001、ADR-0005、ADR-0006、`CLAUDE.md`「自動檢查」

## 要做什麼

在 repo 根目錄建立正式的 Cargo workspace，之後所有單子都在這個骨架上做。這張單**只搭架子**，不寫安裝邏輯。

## 要改的檔案（不在這裡的不要碰）

- 新增 `Cargo.toml`（workspace 根）、`Cargo.lock`
- 新增 `crates/payload/`（library，負載格式；這張單只放空的 `lib.rs`）
- 新增 `crates/stub/`（library + binary；空殼本體）
  - `src/lib.rs`、`src/main.rs`、`src/product.rs`、`src/env.rs`
- 新增 `.github/workflows/ci.yml`
- 修改 `.gitignore`（如果需要）
- `.cargo/config.toml` 已經存在（編譯產物位置），不要改

## 規格

### workspace

```toml
[workspace]
members = ["crates/payload", "crates/stub"]
exclude = ["experiments"]   # 實驗各自是獨立的 workspace
resolver = "3"

[workspace.package]
edition = "2024"
rust-version = "1.93"
publish = false
```

profile 照實驗 01、02：`release`（opt-level 3、lto、codegen-units 1、strip、panic = "abort"）和 `min`（繼承 release，opt-level "z"）。正式發佈用 `min`。

相依套件先只加需要的：`stub` 加 `windows`（0.62）。其他套件等用到的單子再加。

### `stub` 的 binary

- `#![windows_subsystem = "windows"]`
- `main.rs` 只有很薄的進入點，邏輯都在 library（測試才測得到）。這張單的 `main` 什麼都不做，直接結束即可。

### `product.rs`：名稱集中放一處

專案名稱是 Dew。所有會出現在使用者電腦上的名字都從這裡拿，不要到處寫死：

```rust
/// 本專案的名稱。資料夾、標記檔位置都用它。
pub const PRODUCT_NAME: &str = "Dew";
```

### `env.rs`：環境（Env）

ADR-0006 要求「跟範圍有關的路徑和登錄表根位置，集中由一個地方算出來」，而且測試要能整個換掉。定義：

```rust
pub enum Scope { CurrentUser }   // 之後加 AllUsers

pub struct Env {
    pub scope: Scope,
    /// 預設安裝位置的上層，例如 %LOCALAPPDATA%\Programs
    pub programs_dir: PathBuf,
    /// 開始功能表的「程式集」資料夾，例如 %APPDATA%\Microsoft\Windows\Start Menu\Programs
    pub start_menu_dir: PathBuf,
    /// 放未完成標記等本專案自己資料的地方，例如 %LOCALAPPDATA%\<PRODUCT_NAME>
    pub data_dir: PathBuf,
    /// 解除安裝資訊的上層機碼（HKCU 底下的路徑），
    /// 正式是 Software\Microsoft\Windows\CurrentVersion\Uninstall
    pub uninstall_key_parent: String,
}

impl Env {
    /// 正式環境：用 SHGetKnownFolderPath 取得資料夾（FOLDERID_UserProgramFiles、
    /// FOLDERID_Programs、FOLDERID_LocalAppData），不要自己讀環境變數拼。
    pub fn current_user() -> io::Result<Env>;

    /// 測試環境：全部放在 root 底下，登錄表放在 reg_root（HKCU 底下的路徑）底下。
    pub fn for_test(root: &Path, reg_root: &str) -> Env;
}
```

另外提供一個**測試小工具**（`#[cfg(test)]` 或 `pub mod testing`，後面的單子都會用）：

```rust
/// 建一個暫存資料夾和 HKCU\Software\DewTest\<隨機名稱> 機碼，
/// Drop 時兩個都刪掉（登錄表用 RegDeleteTreeW，只刪這個測試自己的機碼）。
pub struct TestEnv { pub env: Env, /* ... */ }
impl TestEnv { pub fn new() -> TestEnv; }
```

隨機名稱用 `BCryptGenRandom` 產生 8 bytes 轉十六進位。**`RegDeleteTreeW` 只能對 `Software\DewTest\` 開頭的機碼呼叫**，在函式裡 assert 這件事。

### CI

`.github/workflows/ci.yml`：`windows-latest`，裝 Rust 1.93（`dtolnay/rust-toolchain@1.93`，components `rustfmt, clippy`），依序跑 `CLAUDE.md`「自動檢查」那三個指令。`paths-ignore`：`docs/**`、`experiments/**`、`**.md`。

`.cargo/config.toml` 把編譯產物放到 repo 上一層，在 CI 上不需要：在 workflow 的 `env` 設 `CARGO_TARGET_DIR: target`，讓它放回 repo 裡面。

## 做完長什麼樣子

- 根目錄 `cargo build`、`cargo build --profile min` 成功。
- 三個自動檢查指令都過。
- 有一個測試：`TestEnv::new()` 建出來的資料夾和機碼存在，drop 之後都不見了。
- 有一個測試：`Env::current_user()` 回傳的三個資料夾都是絕對路徑而且存在（只讀，不寫）。

## 要跑的指令

```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## 不要做的事

- 不要把 `experiments/` 加進 workspace。
- 不要寫任何安裝邏輯、日誌、負載解析（那是 002～009）。
- 不要在 `Env::current_user()` 以外的地方取得系統資料夾。
- 不要 push（還沒有遠端 repo）。
- 不要 commit（Opus 看過再 commit）。
- 文件、程式、注釋不要寫這台電腦的絕對路徑或個人資料（見 `CLAUDE.md`「隱私」）。

## 做完的紀錄

- `min` 版 `stub.exe`（什麼都不做）約 97 KB。
- `TestEnv` 放在 `env.rs` 的 `pub mod testing`；`for_test` 的配置：`root\Programs`、`root\StartMenu\Programs`、`root\Data\Dew`，解除安裝資訊放 `<reg_root>\Uninstall`。
- 測完會留下一個空的 `HKCU\Software\DewTest` 上層機碼（每個測試只刪自己的隨機子機碼，上層多個測試共用，同時刪會打架）。裡面是空的，算可接受；要整個清掉可以手動刪。
- `FOLDERID_UserProgramFiles` 只在 Windows 11 上測過。
