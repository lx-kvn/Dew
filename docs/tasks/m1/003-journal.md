# 003：日誌——先記再做、分批、讀得懂寫一半的最後一行

- 狀態：完成（見 git log 中「feat(journal): 日誌的格式、寫入、讀取」那筆）
- 危險區：**是**
- 建議模型：Opus
- 審查：—
- 依賴：001
- 相關：ADR-0002、ADR-0006、ADR-0007

## 要做什麼

實作日誌檔的格式、寫入、讀取。**這張單只管日誌本身**，不執行任何動作、不做還原（還原是 005）。

## 要改的檔案

- 新增 `crates/stub/src/journal.rs`（必要時拆成 `journal/` 資料夾）
- `crates/stub/Cargo.toml`：加 `serde`（derive）、`serde_json`
- `CONTEXT.md`（新名詞：開始紀錄、完成紀錄）

## 規格

### 檔案

- 位置：`<安裝目錄>\uninstall-journal.jsonl`
- UTF-8，一行一個 JSON 物件，`\n` 結尾，只往後加。

### 每一行共同欄位

| 欄位 | 型別 | 說明 |
|---|---|---|
| `schema` | 整數 | 現在是 1。讀到比自己新的 → 錯誤，不猜 |
| `run` | 字串 | 32 個十六進位字元，`BCryptGenRandom` 產生 |
| `seq` | 整數 | 這個 run 裡從 0 開始遞增 |
| `at` | 整數 | Unix 毫秒 |
| `op` | 字串 | 動作種類，見下表 |

### 動作種類

| `op` | 其他欄位 | 意思 |
|---|---|---|
| `run_begin` | `scope`（`"user"`）、`app_id`、`app_version`、`install_dir`、`install_dir_created`（bool） | 一個 run 的第一行。`install_dir_created` = 安裝目錄是不是這次建的（建目錄發生在日誌存在之前，見 ADR-0007） |
| `create_dir` | `path` | 建了一個資料夾（只在原本不存在時記） |
| `create_file` | `path`、`size`、`crc32` | 寫了一個新檔案 |
| `reg_create_key` | `root`（`"HKCU"`）、`key` | 建了一個機碼（只在原本不存在時記） |
| `reg_set_value` | `root`、`key`、`name`、`prev`（`null` 或 `{ "type": 整數, "data": base64 }`） | 寫了一個值；`prev` 是寫之前的舊值 |
| `create_shortcut` | `path` | 建了一個 .lnk |
| `run_commit` | — | 這個 run 成功完成，最後一行 |

所有 `path` 是**絕對路徑**；`key` 是相對於 `root` 的路徑。

用 Rust enum + serde（`#[serde(tag = "op", rename_all = "snake_case")]`）。**不認得的 `op` → 讀取錯誤**（不能默默略過，略過就等於拆不乾淨）。

### 寫入 API

```rust
pub struct JournalWriter { /* 開著的檔案、run、下一個 seq */ }

impl JournalWriter {
    /// 開新的 run：檔案不存在就建，存在就接在後面。寫入 run_begin 並確定寫進硬碟。
    pub fn begin(path: &Path, info: RunBegin) -> io::Result<JournalWriter>;

    /// 先記：把一批項目寫進去，呼叫 FlushFileBuffers，確定寫進硬碟才回傳。
    /// 呼叫的人要在這個函式成功回傳之後，才能去做那些動作。
    pub fn record(&mut self, batch: &[Op]) -> io::Result<()>;

    /// 寫入 run_commit 並確定寫進硬碟。
    pub fn commit(self) -> io::Result<()>;
}
```

- `record` 一次寫整批（一次 `write_all` 加一次 flush），不要一行 flush 一次。批次多大由呼叫的人決定。
- 檔案用 `FILE_SHARE_READ` 開，不讓別人同時寫。

### 讀取 API

```rust
pub struct Run { pub id: String, pub begin: RunBegin, pub ops: Vec<Op>, pub committed: bool }

/// 讀整份日誌，依 run 分組、保持原本順序。
pub fn read(path: &Path) -> Result<Vec<Run>, JournalError>;
```

容錯規則（**只有這幾種，其他一律錯誤**）：

1. **最後一行**沒有 `\n` 結尾或不是合法 JSON → 當作寫到一半當掉，丟掉這一行，不算錯。
2. 一個 run 沒有 `run_commit` → `committed = false`（就是要回滾的那種）。
3. 中間某一行壞掉、`seq` 不連續、`run_begin` 不是 run 的第一行、`run_commit` 後面還有同一個 run 的行 → `JournalError::Corrupt { line }`。

### 檔案大小上限

讀取時整份日誌超過 64 MB → 錯誤（正常安裝遠遠不到）。

## 做完長什麼樣子

- 寫 → 讀來回測試，每種 `op` 都有。
- 寫兩個 run（第一個 commit、第二個沒 commit），讀回來分組和 `committed` 都對。
- 截斷測試：一份正常日誌從每一個 byte 位置截斷，讀出來只會是「少了最後一行」或合法的結果，不會 panic、不會多出項目。
- 中間行壞掉、`seq` 跳號、未知 `op`、`schema` = 2 各有測試，都回傳錯誤。
- `record` 之後**沒有** `commit` 就 drop writer，讀回來 `committed = false`。

## 要跑的指令

同 001。

## 不要做的事

- 不要在這裡執行任何動作或還原。
- 不要做「漏記也能猜回來」的邏輯（ADR-0002：只拆日誌上記的）。
- 不要加 `#[serde(other)]` 之類讓未知 `op` 通過的寫法。

## 做完的紀錄

跟單子不一樣、或單子沒寫到、我自己定的地方：

- `base64` 沒有加套件，自己寫了一個嚴格的小解碼器（`journal/b64.rs`），只用在登錄表舊值。也多加了 windows 的 `Win32_Storage_FileSystem` feature（`FILE_SHARE_READ`）。
- `create_file` 的 `crc32` 跟清單一樣寫成 8 個十六進位字元。
- `begin` 遇到已經存在的日誌，先整份讀過：中間壞掉就拒絕（不往壞日誌後面接）；最後一行寫到一半就先截掉，不然新的一行會黏在半行後面，變成中間壞掉。
- 讀和寫都檢查欄位：`path`、`install_dir` 要是絕對路徑，`key` 要是不以 `\` 開頭的相對路徑，`run` 要是 32 個小寫十六進位字元。同一個 run id 出現兩次 `run_begin` 也算壞掉。
- `record` 寫到一半失敗，writer 之後就拒絕再寫（檔案尾端狀態不明）。
- 一行裡的欄位順序是依字母排的（serde_json 預設），讀的時候不在乎順序。
- 測試 20 個，含從每一個 byte 截斷、檔案被別人同時打開來寫會失敗。
