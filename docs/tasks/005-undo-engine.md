# 005：倒著還原（回滾和解除安裝共用）

- 狀態：待做
- 危險區：**是**（這是唯一會刪東西的地方）
- 建議模型：Opus
- 審查：—
- 依賴：003、004
- 相關：ADR-0002、ADR-0007

## 要做什麼

給一份讀進來的日誌和要還原哪些 run，把它們倒著拆掉。回滾（安裝失敗、當機後收拾）和解除安裝都呼叫這裡。

## 要改的檔案

- 新增 `crates/stub/src/undo.rs`
- `CONTEXT.md`（新名詞：還原報告）

## 規格

```rust
pub enum Mode {
    /// 沒完成的 run：使用者還沒拿到程式，這次建的東西全部拆掉
    Rollback,
    /// 已完成的 run：程式裝好之後使用者可能改過東西，要小心
    Uninstall,
}

pub struct Report { pub items: Vec<Item> }
pub enum Outcome { Done, Skipped(Why), Kept(Why), Refused(Reject), Failed(io::Error) }

/// runs 依日誌順序傳進來，這裡會倒著處理（最後的 run 先拆、每個 run 裡最後的項目先拆）。
pub fn undo(runs: &[Run], mode: Mode, roots: &AllowedRoots) -> Report;
```

### 每種動作怎麼還原

每一項**先**呼叫 004 檢查，不過 → `Refused`，記下來，繼續下一項。

| op | 還原 |
|---|---|
| `create_file` | 檔案不在 → `Skipped`。`Rollback`：直接刪。`Uninstall`：算 CRC32，跟日誌一樣才刪；不一樣 → `Kept`（使用者改過，不動） |
| `create_shortcut` | 不在 → `Skipped`；在 → 刪 |
| `create_dir` | 不在 → `Skipped`。用 `RemoveDirectoryW`（只能刪空的），不空 → `Kept`（裡面有使用者的東西） |
| `reg_set_value` | `prev` 是 null → 刪掉這個值（不在就 `Skipped`）；有 `prev` → 寫回舊值 |
| `reg_create_key` | 機碼不在 → `Skipped`；還有子機碼或值 → `Kept`；空的 → 刪 |
| `run_begin`／`run_commit` | 不做事 |

刪檔案時：唯讀屬性先拿掉再刪。刪不掉（被佔用）→ `Failed`，**繼續做下一項**，不要中斷（拆越多越好，最後由呼叫的人決定怎麼跟使用者說）。

### 不在這裡做的事

- 安裝目錄本身、日誌檔本身、未完成標記：由呼叫的人（009、解除安裝身分）在 `undo` 之後處理，因為它們不在日誌的項目裡（ADR-0007）。這裡提供一個小函式給他們用：

```rust
/// 日誌檔刪掉之後呼叫：run_begin 說這個目錄是這次建的，而且現在是空的，才刪。
pub fn remove_install_dir_if_ours(begin: &RunBegin, roots: &AllowedRoots) -> Outcome;
```

  這個函式的檢查：路徑要跟 `roots` 裡的安裝目錄一致、不是重新導向點、`install_dir_created` 是 true、而且是空的。

## 做完長什麼樣子

用 001 的 `TestEnv`，實際建檔案、資料夾、登錄表，寫日誌，再還原：

- 一個完整的 run，`Rollback` 後全部消失（安裝目錄本身除外）。
- 同樣的 run，`Uninstall`：改過內容的檔案留下（`Kept`）、它所在的資料夾也留下（不空）、其他都消失。
- 使用者自己多放一個檔案在安裝目錄裡 → 留下，所在資料夾留下。
- `reg_set_value` 有舊值 → 還原後是舊值；沒有舊值 → 值消失。
- 日誌項目指到根外面的路徑（例如手動改成暫存區另一個資料夾）→ `Refused`，那個檔案還在。
- 兩個 run 只還原第二個 → 第一個的東西都還在。
- 有一個檔案被開著（別的 handle 佔用）→ `Failed`，其他項目照樣拆完。
- 執行兩次 `undo` 結果一樣（第二次全部 `Skipped`）。

## 要跑的指令

同 001。

## 不要做的事

- 不要遞迴刪資料夾（不准用 `remove_dir_all`）。
- 不要刪日誌裡沒記的東西。
- 不要碰到錯誤就停下來。
