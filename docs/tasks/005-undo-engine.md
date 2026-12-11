# 005：倒著還原（回滾和解除安裝共用）

- 狀態：完成（見 git log 中「feat(undo): 倒著還原」那筆）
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

## 做完的紀錄

跟單子不一樣、或單子沒寫到、我自己定的地方：

- **改過的檔案留下**：照單子做（解除安裝時大小或 CRC32 不一樣 → `Kept`）。這條還沒跟使用者確認過，確認前先這樣，因為「留下」是不會弄丟使用者東西的那一邊。
- 每一項先呼叫 004 的 `check_op`（不是 `check_path`），所以檔案只認安裝目錄、捷徑只認程式集直接一層的 `.lnk`。
- **補上 004 留下的空檔**：刪的時候用不跟隨重新導向點的方式打開（`FILE_FLAG_OPEN_REPARSE_POINT`），用 `GetFinalPathNameByHandleW` 確認實際開到的位置跟日誌寫的一樣，再用**同一個 handle** 標記刪除。檢查完才被換成 junction 的話會得到 `Refused(PathChanged)`（有測試直接模擬）。
- 刪除用 `FileDispositionInfoEx`（POSIX 語意＋無視唯讀），名字馬上消失，上層資料夾接著就能刪；檔案系統不支援（例如 FAT）時退回「先拿掉唯讀、再用舊的刪除標記」。退回的那條路**沒有測試到**（手邊沒有 FAT 磁碟）。
- 資料夾也是同一套：只會刪空的，不空的系統會回 `ERROR_DIR_NOT_EMPTY` → `Kept(NotEmpty)`。
- 多了一種結果 `Kept(WrongKind)`：日誌說是檔案，現在卻是資料夾（或反過來）→ 不動。
- 登錄表的還原函式先寫在 `ops/registry.rs`（`restore_value`、`delete_key_if_empty`，還有 007 會用到的 `read_value`、`key_exists`），007 直接接著用，不會有兩份。
  - `delete_key_if_empty` 檢查「空的」和真的刪之間如果有人寫值進去，那個值會一起被刪。空檔很短，而且只會發生在本程式自己的解除安裝機碼底下。
- 001 的 `TestEnv` 多建一個 `<測試機碼>\Uninstall`：正式環境的 Uninstall 機碼一定存在，測試也要一樣，不然解除安裝資訊會連 Uninstall 都記成「這次建的」，還原時被允許的根擋下。
- windows 套件的錯誤是 HRESULT（`0x8007xxxx`），要轉回 Win32 錯誤碼才比得到 `ERROR_DIR_NOT_EMPTY`。一開始沒轉，「資料夾不空」被當成失敗，測試抓到的。
- stub 多了 `crc32fast` 相依（跟 payload 同一個版本，Cargo.lock 只多一行）。
- 測試 14 個。
