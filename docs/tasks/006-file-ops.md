# 006：檔案操作——建資料夾、寫檔案、CRC 驗證

- 狀態：待做
- 危險區：**是**（會寫使用者的硬碟；記錄順序錯了就會漏記）
- 建議模型：Sonnet
- 審查：Opus
- 依賴：002、003、005
- 相關：ADR-0002（先記再做、分批）

## 要做什麼

把負載裡的檔案寫進安裝目錄。**每個動作都要先經過日誌記下來（003 的 `record` 成功回傳），才能真的去做。**

## 要改的檔案

- 新增 `crates/stub/src/ops/mod.rs`、`crates/stub/src/ops/files.rs`

## 規格

```rust
pub struct FileInstaller<'a> {
    journal: &'a mut JournalWriter,
    dest: PathBuf,           // 安裝目錄
    batch_files: usize,      // 預設 256
    batch_bytes: u64,        // 預設 64 MB
}

impl FileInstaller<'_> {
    /// 依清單順序寫出所有檔案。files 是 002 的 Payload::files()。
    pub fn install_all(&mut self, manifest: &Manifest, files: FileReader) -> Result<Stats, InstallError>;
}
```

### 一批的流程

1. 從清單取下一批（到 `batch_files` 個或累計 `batch_bytes` 為止，至少 1 個）。
2. 算出這批需要的**新**資料夾（目前不存在、這次也還沒記過的），依由淺到深排好。
3. `journal.record(該批所有 create_dir + create_file)`——**一次**記完，成功才往下。
4. 依序建資料夾（`create_dir`，不要 `create_dir_all`，因為上層已經在前面建好），再依序寫檔案。
5. 寫檔案：
   - 用 `CREATE_NEW` 開（`OpenOptions::create_new(true)`）。檔案已經存在 → 錯誤 `AlreadyExists`（不覆蓋不是我們的檔案）。
   - 一邊寫一邊算 CRC32，寫完核對大小和 CRC32，不符 → 錯誤。
   - 寫完 `sync_all`？**不要**每個檔案都 sync（太慢）；整批寫完後不需要額外 sync，因為日誌已經記了，當掉的話回滾會刪掉寫一半的檔案。
6. 下一批。

### 錯誤

任何錯誤直接回傳，**不要自己回滾**（回滾是 009 呼叫 005 做的）。錯誤要說出是哪一個檔案、哪一步。

### CRC32

用 `crc32fast`（實驗已經間接用過，很小）。

## 做完長什麼樣子

用 `TestEnv`：

- 寫 300 個檔案（跨好幾層資料夾），內容、大小都對；日誌裡每個檔案、每個資料夾都剛好記一次。
- 日誌的順序：每個 `create_file` 前面一定已經有它所在資料夾的 `create_dir`（或那個資料夾原本就存在）。
- 目標檔案已經存在 → 回傳 `AlreadyExists`，那個檔案內容沒被改。
- 負載裡某個檔案 CRC 被改壞 → 回傳錯誤；然後呼叫 005 `Rollback` → 安裝目錄底下全部清空。
- **故意失敗**：讓第 N 個檔案寫入時失敗（用一個測試用的失敗點，例如 `#[cfg(test)]` 的計數器），N 從 0 到全部，每次都接著 `Rollback`，安裝目錄底下都是空的。
- 批次邊界：`batch_files = 1`、`= 7`、`= 1000` 都通過上面的測試。

## 要跑的指令

同 001。

## 不要做的事

- 不要先做再記。
- 不要覆蓋已經存在的檔案。
- 不要寫到暫存檔再改名（改名前的暫存檔沒被日誌記到，當掉就成了殘留）。
- 不要在這裡處理登錄表、捷徑、uninstall.exe。
