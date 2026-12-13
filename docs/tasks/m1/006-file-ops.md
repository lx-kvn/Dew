# 006：檔案操作——建資料夾、寫檔案、CRC 驗證

- 狀態：完成（見 git log 中「feat(ops): 檔案操作」那筆）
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

## 目前程式的樣子（2026-12-12 Opus 補，做之前先看）

- `crates/stub` 已經相依 `payload`、`crc32fast`，不用改 `Cargo.toml`。
- `crates/stub/src/ops/mod.rs` 已經有 `pub mod registry;`，加一行 `pub mod files;` 就好。
- 日誌：`crate::journal::{JournalWriter, Op, RunBegin, RunScope}`。`JournalWriter::begin(&path, RunBegin { .. })`、`w.record(&[Op])`、`w.commit()`。`Op::CreateDir { path }`、`Op::CreateFile { path, size, crc32 }`，`path` 一律是絕對路徑。讀回來用 `crate::journal::read(&path) -> Vec<Run>`，`Run { id, begin, ops, committed }`。
- 負載：清單的路徑是 `/` 分隔的相對路徑（已經檢查過，沒有 `..`、保留名稱等等），要一段一段 `join` 到安裝目錄。`FileReader::next_file()` 依清單順序給 `(entry, reader)`；**要一直呼叫到回傳 `None` 才算整份驗證完**，最後別忘了多叫一次。分批的做法：先從 `manifest.files` 看下一批有哪些、記進日誌，再從 `FileReader` 依序讀出這幾個（順序一定一樣，可以 `debug_assert` 路徑相同）。
- 安裝目錄由呼叫的人先建好（009 做），`FileInstaller` 只在底下建子資料夾。
- `InstallError` 在 `ops/files.rs` 自己定義，要帶出是哪個檔案、哪一步（記日誌／建資料夾／開檔／寫入／核對）。
- 回滾（測試用）：`crate::roots::AllowedRoots::for_run(&t.env, &dest, &manifest.app_id)`，然後 `crate::undo::undo(&runs, crate::undo::Mode::Rollback, &roots)`，`report.is_clean()` 要是 true。日誌檔本身在安裝目錄裡，「安裝目錄底下全部清空」是指除了日誌檔之外。
- 測試小工具在 `crate::env::testing`：`TestEnv::new()`（`t.env.programs_dir.join("Foo")` 當安裝目錄）、`fake_exe()`、`manifest_for(&[("app.exe", b"..."), ("sub/a.txt", b"...")])`（第一個檔案要是 `.exe`）、`write_installer(&exe_path, &fake_exe(), &manifest, &[內容…], payload::Codec::Xz)`，再用 `payload::open(&exe_path).unwrap().unwrap()` 拿到 `Payload`，`payload.files()` 拿到 `FileReader`。
- 做壞掉的負載：`write_installer` 用 `payload::Codec::None`（不壓縮），資料區就是所有檔案內容照順序接在**檔案最後面**，改最後一個 byte 就是改最後一個檔案的內容 → 讀到那個檔案結尾時 CRC 不符。
- 故意失敗：在 `FileInstaller` 加一個只有測試有的欄位（`#[cfg(test)] fail_at: Option<usize>`，第 N 個「有副作用的動作」回傳錯誤），不要用全域變數（測試會平行跑）。

## 要跑的指令

同 001。

## 不要做的事

- 不要先做再記。
- 不要覆蓋已經存在的檔案。
- 不要寫到暫存檔再改名（改名前的暫存檔沒被日誌記到，當掉就成了殘留）。
- 不要在這裡處理登錄表、捷徑、uninstall.exe。

## 做完的紀錄

Sonnet 實作，Opus 審過 diff、跑過三個檢查。

- 公開 API：`FileInstaller::new(&mut JournalWriter, dest)`、`.with_batch(files, bytes)`、`.install_all(&Manifest, FileReader) -> Result<Stats, InstallError>`。`InstallError` 分成記日誌、路徑、已經存在、建資料夾、開檔、寫入、負載、核對幾種，都帶出是哪個檔案。
- **單子沒寫到的防護**：記日誌**之前**先檢查目標檔案存不存在，存在就直接回 `AlreadyExists`、什麼都不記。因為回滾不看內容，先記了才發現已經存在的話，回滾會把使用者原本的檔案刪掉。`create_new` 還是保留，擋「記完之後才冒出來」的情況（這種極少見的競態，回滾仍可能刪到那個檔案）。
- 已經存在的資料夾不記；路徑上某一層是檔案或 junction（`symlink_metadata` 看到的不是資料夾）→ `AlreadyExists`。
- 自己再算一次大小和 CRC32（`FileReader` 讀到結尾已經核對過，這層是多保險）。
- 全部寫完後多叫一次 `next_file()`，確認負載沒有比清單多。
- 故意失敗分兩種：動作之前失敗、檔案開出來（空檔）之後失敗。每次 `record` 都會寫進硬碟，所以故意失敗的測試樣本縮成 12 個檔案，涵蓋批次 1、5、1000。
- 測試 7 個。
