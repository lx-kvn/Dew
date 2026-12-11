# 002：負載格式 v1——寫入、讀取、路徑檢查

- 狀態：完成（見 git log 中「feat(payload): 負載格式 v1」那筆）
- 危險區：**是**（讀 exe 檔頭、解析外來資料；路徑檢查沒做好，解壓時就能寫到安裝目錄外面）
- 建議模型：Opus
- 審查：—（Opus 自己寫）
- 依賴：001
- 相關：ADR-0001、ADR-0007、實驗 01／02（`experiments/01-slint-stub-payload/format/`）

## 要做什麼

把實驗用的負載格式換成正式的 v1，**做完這張格式就凍結**（之後要改只能升版本號，而且新版程式要讀得懂舊版）。同時寫 ADR-0008 記下格式。

## 要改的檔案

- `crates/payload/src/*.rs`、`crates/payload/Cargo.toml`
- 新增 `docs/adr/0008-payload-format-v1.md`
- `CONTEXT.md`（新名詞：清單 Manifest）

## 規格

### 位置

負載起點 = exe 最後一個區段的結尾（ADR-0001）。照實驗 02 的 `overlay_start_in(檔頭, 檔案長度)`：只需要讀檔案開頭幾 KB。

### 版面

```
固定檔頭（明碼，little-endian）
  magic        8 bytes   b"DSPAYLD\0"（不跟專案名稱綁，名稱定案也不用改）
  version      u32       1
  flags        u32       0（保留）
  manifest_len u32       清單的長度
  manifest_crc u32       清單的 CRC32
  data_codec   u8        2 = xz（v1 只支援 xz；0 = 不壓縮，只給測試用）
  data_len     u64       資料區（壓縮後）的長度
清單（UTF-8 JSON，不壓縮，manifest_len bytes）
資料區（data_len bytes）：所有檔案內容照清單順序接起來，再整個用 xz 壓
```

清單不壓縮：畫面一開就能顯示程式名稱、版本、需要多少空間，不用先解壓。

### 清單（Manifest）

```json
{
  "app_id": "8c1f…（打包工具產生，32 個十六進位字元）",
  "app_name": "顯示名稱（任何語言）",
  "app_version": "1.2.3",
  "publisher": "發行者，可以空字串",
  "folder_name": "安裝資料夾名（只能 ASCII，規則同下面的路徑元件）",
  "main_exe": "相對路徑，必須出現在 files 裡",
  "files": [ { "path": "bin/app.exe", "size": 123, "crc32": "1a2b3c4d" } ]
}
```

不認得的欄位忽略（之後加欄位不用升版本）。缺必要欄位 → 錯誤。

### 路徑規則（讀的時候檢查，寫的時候也檢查）

每個 `path` 用 `/` 分隔，每個元件都要符合：

- 不是空字串、不是 `.`、不是 `..`
- 不含 `\ : * ? " < > |` 和控制字元（0x00～0x1F）
- 不以空白或 `.` 結尾
- 不是保留名稱（不分大小寫、不管副檔名）：`CON PRN AUX NUL COM0-9 LPT0-9`
- 每個元件 ≤ 255 字元，整個 path ≤ 400 字元
- 整份清單裡不分大小寫不能重複（Windows 檔名不分大小寫）；也不能有「某個檔案的路徑是另一個檔案的資料夾」

`folder_name` 也是同一套元件規則，另外只能是 ASCII。

### API

```rust
pub struct Manifest { /* 上面的欄位 */ }
pub struct FileEntry { pub path: String, pub size: u64, pub crc32: u32 }

/// 給打包工具和測試用：寫出完整負載（檔頭＋清單＋壓縮資料）
pub fn write_payload(w: impl Write, manifest: &Manifest, contents: impl Iterator<Item = impl Read>) -> Result<()>;

/// 從 exe 找負載。沒有負載回傳 Ok(None)；有但壞掉回傳 Err。
pub fn open(exe: &Path) -> Result<Option<Payload>>;

impl Payload {
    pub fn manifest(&self) -> &Manifest;
    /// 依清單順序一個一個給出檔案內容（串流解壓，不要整個讀進記憶體）。
    /// 每個檔案讀完要核對大小和 CRC32，不符就回傳錯誤。
    pub fn files(&self) -> Result<FileReader>;
    /// 空殼段的長度（= 負載起點），009 要用它切出 uninstall.exe
    pub fn stub_len(&self) -> u64;
}
```

錯誤型別要分得出：不是 exe、檔頭標記不對、版本太新、清單 CRC 不符、清單格式錯、路徑不合法（附哪一個）、資料長度超出檔案、解壓失敗、檔案 CRC 或大小不符。

### 防壞資料

讀的是外來的檔案，**任何輸入都不能讓程式崩潰或吃光記憶體**：

- `manifest_len` 上限 16 MB；`data_len` 不能超過檔案剩下的長度
- 所有加法用 `checked_add`
- 解壓時檔案總大小不能超過清單宣告的總和

## 做完長什麼樣子

- 寫 → 讀來回的測試（含 0 個檔案、空檔案、很多小檔案、一個 50 MB 檔案）
- 每一條路徑規則各有一個會被擋下的測試
- 破壞測試：把正常負載的每一個 byte 都試著改掉（檔頭和清單逐 byte，資料區抽樣），`open`／`files` 只能回傳錯誤或正確資料，不能 panic
- 截斷測試：從各個長度截斷，同上
- 拿一個真的 exe（測試 binary 自己）接上負載，`open` 找得到；沒接的回傳 `Ok(None)`
- ADR-0008 寫好

## 要跑的指令

同 001。

## 不要做的事

- 不要支援 xz 以外的壓縮（`0 = 不壓縮` 只給測試）。
- 不要在這裡寫解壓到硬碟的程式（那是 006／009）。這張單只給出「路徑 + 內容串流」。
- 不要從實驗資料夾 `use` 程式碼，要用的部分複製過來。

## 做完的紀錄

跟單子不一樣、或單子沒寫到、我自己定的地方：

- `write_payload` 要 `Write + Seek`（單子寫 `impl Write`）：資料區壓完才知道長度，要回頭補檔頭。另外有 `write_payload_with` 可以選壓縮方式和等級，測試用它跑快速壓縮。
- 根目錄 `Cargo.toml` 加了除錯版也最佳化 `liblzma-sys`、`crc32fast` 的設定（不在「要改的檔案」裡），不然 50 MB 的測試很慢。
- 數位簽章：負載終點是簽章起點；只有簽章沒有負載 → `Ok(None)`；有資料但標記不對 → `BadMagic`。
- xz 解壓記憶體上限 128 MB。
- 保留名稱多擋了 `CONIN$`、`CONOUT$`、`COM¹²³`；`main_exe` 要是 `.exe`；`publisher` 可以省略；`app_id` 只收小寫。
- 不壓縮（測試用）時，`data_len` 必須等於檔案總大小。
- 0 個檔案的清單不合法（`main_exe` 一定要在 `files` 裡）。
- `FileReader` 一定要讀到 `next_file` 回傳 `None`，最後的整體檢查才會跑（ADR-0008「影響」）。
- 測試 30 個，含逐 byte 破壞（檔頭、清單、資料區全部，清單另外補對 CRC 再試一次）和每個長度的截斷。50 MB 那個在除錯版約 10 秒。
