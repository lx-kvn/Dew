# 082：讀未完成標記時，讀取的長度也以上限為限

- 狀態：完成
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus
- 依賴：078（兩張單都改 `install/tests.rs`）
- 相關：M5 第二項（找漏洞）、`CONTEXT.md` 的「未完成標記」

## 要做什麼

`crates/stub/src/pending.rs` 的 `read` 先用 `fs::metadata` 取得檔案大小，大小超過 `MAX_LEN`（1 MB）就回傳 `PendingError::Corrupt`，沒有超過才用 `fs::read` 讀整個檔案。檔案在取得大小之後、讀取之前可能被其他程式加長，這時 `fs::read` 會把加長後的整個檔案讀進記憶體。

解除安裝程式讀安裝圖示時（`main.rs` 的 `read_installed_icon`，約第 880 行）已經用 `take(上限 + 1)` 處理同樣的情況。本張單讓 `pending::read` 用同樣的做法。

### 修改 `pending::read`

把

```rust
let bytes = fs::read(&path).map_err(PendingError::Io)?;
```

改成

```rust
// 檢查大小之後到讀取之間，檔案可能被加長：最多讀上限多一個 byte，超過就視為壞掉。
let mut bytes = Vec::new();
File::open(&path)
    .and_then(|f| f.take(MAX_LEN + 1).read_to_end(&mut bytes))
    .map_err(PendingError::Io)?;
if bytes.len() as u64 > MAX_LEN {
    return Err(PendingError::Corrupt(format!(
        "檔案太大（超過 {MAX_LEN} bytes）"
    )));
}
```

`std::io::Read` 要加進 `use std::io::{self, Write};`，改成 `use std::io::{self, Read, Write};`。`File` 已經在 `use` 裡。

前面用 `fs::metadata` 檢查的那一段保留不動。它處理「沒有標記」回傳 `Ok(None)` 的情況，也讓一般的過大檔案不必打開就能回報。

### 不改的情況

- 讀取時發生的其他錯誤仍然回傳 `PendingError::Io`，與原本相同。
- 標記內容的其他檢查（JSON、`schema`、絕對路徑）不改。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/pending.rs`
- `crates/stub/src/install/tests.rs`（只新增一個測試）
- `docs/tasks/m5/082-pending-read-bound.md`（這張單，做完填「結果」一節）

## 測試

在 `crates/stub/src/install/tests.rs` 的 `標記壞掉_回傳錯誤_不動任何東西` 後面新增：

- `標記太大_回傳錯誤_不動任何東西`：
  - 建立 `Setup::new()`，記下 `look(&s)`。
  - 在 `pending::marker_path(&s.t.env, APP_ID)` 寫入 `(1 << 20) + 1` 個 `b' '`（比上限多一個 byte）。
  - `s.plain()` 的結果是錯誤，而且符合 `InstallError::PendingCorrupt(_)`。
  - 標記檔的長度仍是 `(1 << 20) + 1`，`look(&s)` 與之前相同。

這個測試走的是 `fs::metadata` 那一段。檢查之後才被加長的情況無法在測試中穩定重現，所以不寫測試，由審查確認。

既有測試都不修改。

## 做完長什麼樣子

- `pending::read` 不再呼叫 `fs::read`。
- stub 的測試比原本多 1 個，全部通過。
- 四個自動檢查全部通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要改 `MAX_LEN` 的值。
- 不要改 `pending.rs` 的其他函式。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及四個指令的結果（stub 通過的測試數量）。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

- `crates/stub/src/pending.rs`：`pending::read` 不再呼叫 `fs::read`，改為 `File::open` 後用 `take(MAX_LEN + 1)` 讀取，讀到的長度超過 `MAX_LEN` 時回傳 `PendingError::Corrupt`。`use std::io` 加入 `Read`。`fs::metadata` 那一段保持不變。
- `crates/stub/src/install/tests.rs`：新增 `標記太大_回傳錯誤_不動任何東西`，放在 `標記壞掉_回傳錯誤_不動任何東西` 後面。
- 四個指令全部通過。stub 的單元測試共 346 個，全部通過。
- 單子沒有寫到、需要自行判斷的地方：測試中建立標記所在資料夾時，仿照既有測試加了 `fs::create_dir_all`。檢查標記沒有被動的方式，是確認檔案長度仍為 `(1 << 20) + 1`，沒有再讀回整個檔案。

### 審查

Opus 逐行看過 diff，並在本機重跑四個自動檢查，全部通過，stub 的單元測試有 346 個。`pending::read` 最多讀取上限多一個 byte，讀到的長度超過上限時回傳 `PendingError::Corrupt`，其他讀取錯誤仍是 `PendingError::Io`。實作自行判斷的兩項都可以接受。
