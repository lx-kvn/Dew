# 012：程式自己判斷是安裝還是解除安裝

- 狀態：待做
- 危險區：否（只判斷，不動東西）
- 建議模型：Sonnet
- 審查：Opus 看一眼
- 依賴：010
- 相關：ADR-0001 第 1 點、ADR-0009 第 6 點

## 要做什麼

同一支 stub 有兩個身分。開起來先看自己：

| 自己的樣子 | 身分 |
|---|---|
| 程式本體後面有負載 | 安裝 |
| 沒有負載，而且**同一個資料夾**有 `uninstall-journal.jsonl` | 解除安裝 |
| 都不是 | 錯誤，什麼都不做 |
| 負載讀不懂（壞掉、格式版本不認得） | 錯誤，什麼都不做（不要當成「沒有負載」） |

命令列參數不決定身分（ADR-0001）。

## 要改的檔案（不在這裡的不要碰）

- 新增 `crates/stub/src/role.rs`（測試放 `role/tests.rs`）
- `crates/stub/src/lib.rs`：加模組

## 規格

```rust
pub enum Role {
    Install,
    /// 日誌的絕對路徑
    Uninstall { journal: PathBuf },
}

pub enum RoleError { /* 讀負載失敗、都不是……，要有繁體中文的 Display */ }

/// exe 通常是 std::env::current_exe()；測試傳自己做的檔案。
pub fn detect(exe: &Path) -> Result<Role, RoleError>;
```

- 負載用 `payload::open(exe)`：`Ok(Some(_))` → 安裝；`Ok(None)` → 看旁邊有沒有日誌；`Err` → 錯誤。
- 「旁邊有日誌」：`exe.parent()` 底下的 `journal::FILE_NAME`，用 `symlink_metadata` 看，而且要是一般檔案（不是資料夾、不是重新導向點）。
- 這裡**不**檢查日誌內容、不檢查允許的根（013 做）。

## 做完長什麼樣子

測試（用 `env::testing::{fake_exe, write_installer}`，檔案都放 `TestEnv` 的暫存資料夾）：

- 有負載 → `Install`
- 空殼段（`fake_exe()`）＋旁邊有日誌 → `Uninstall`，路徑對
- 空殼段、旁邊沒日誌 → 錯誤
- 空殼段、旁邊的 `uninstall-journal.jsonl` 是資料夾 → 錯誤
- 有負載、旁邊也有日誌 → `Install`（有負載優先）
- 負載標記在但內容壞掉 → 錯誤，不是 `Uninstall`

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## 不要做的事

- 不要改 `main.rs`（016 才接）。
- 不要讀日誌內容。
