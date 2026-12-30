# 173：驗證更新的簽章和內容

- 狀態：完成（commit `feat(packager): 新增更新簽章的驗證`）
- 危險區：否。不下載檔案，也不執行任何程式。它決定 Dew 是否執行下載的檔案，所以由 Opus 逐行審查
- 建議模型：DeepSeek，沒有回應時使用 Sonnet
- 審查：Opus 逐行審查，並確認簽章通過之前沒有解析 `update.json`
- 依賴：172
- 相關：ADR-0021 第 2 節、實驗 21、[Issue 6](https://github.com/lx-kvn/Dew/issues/6)

## 要做什麼

在 `packager` 新增驗證更新的模組。輸入是已經讀進記憶體的 `update.json` 和 `update.json.sig`，以及已經開啟的安裝檔。這張單不連線、不修改畫面，也沒有其他程式呼叫它。

## 要改的檔案

- 新增 `crates/packager/src/update/verify.rs`，並在 `update.rs` 以 `mod verify;` 宣告。`update.rs` 維持在原本的位置
- 新增 `crates/packager/testdata/update/`，放一組由 PowerShell 簽署的測試檔案
- 新增 `.gitattributes`
- `crates/packager/Cargo.toml`，在 `windows` 的 features 加上 `Win32_Security_Cryptography`
- `crates/packager/build.rs`，加上 `bcrypt.dll` 的延遲載入，以及選擇公鑰清單的程式

不要新增相依套件，`Cargo.lock` 不應該改變。還沒有使用的項目會產生 `dead_code` 警告，可以在 `mod verify;` 上方加 `#[allow(dead_code)]`，並以注釋說明後續的任務單會移除它。

## 1. `build.rs`

- 目標是 MSVC 時，在 `winhttp.dll` 旁邊加上 `/DELAYLOAD:bcrypt.dll`，原因和 `winhttp.dll` 相同。
- 環境變數 `DEW_UPDATE_TEST_KEYS` 沒有設定或是空的時候，把 `update-keys.txt` 複製到 `OUT_DIR/update-keys.txt`。有設定時改為複製它指定的檔案，讀取失敗時讓編譯失敗。
- 輸出 `rerun-if-env-changed` 和 `rerun-if-changed`，寫法參考 `crates/builder/build.rs`。`build.rs` 使用的其他檔案也要一起列出，避免修改圖示之後沒有重新編譯。
- 使用測試的公鑰清單時，輸出 `cargo:rustc-cfg=update_test`。同時一律輸出 `cargo:rustc-check-cfg=cfg(update_test)`，避免產生警告。

## 2. `verify.rs`

```rust
/// 一把可以簽署更新的公鑰。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey {
    /// 公鑰的 SHA-256 的前 8 個位元組，以小寫十六進位表示。
    id: String,
    /// X 和 Y 各 32 個位元組。
    point: [u8; 64],
}

/// 驗證通過的更新。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    pub file: String,
    pub size: u64,
    pub sha256: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifyError {
    /// 簽章檔的格式不正確、金鑰不在清單裡，或簽章不符合。
    Signature,
    /// 簽章正確，但是內容的格式、產品或檔名不符合。
    Manifest,
    /// 版本和預期的不同，或沒有比目前的版本新。
    Version,
    /// 安裝檔的大小或 SHA-256 不符合。
    File,
    /// 讀取檔案或呼叫 Windows 的加密功能失敗。
    Io,
}

/// 內嵌的公鑰。清單的內容不正確時傳回空的清單。
pub fn keys() -> Vec<PublicKey>;

/// 依照順序驗證 `update.json`。`expected` 是發布標籤中的版本，不含 `v`。
pub fn manifest(
    keys: &[PublicKey],
    json: &[u8],
    sig: &[u8],
    expected: &str,
    current: &str,
) -> Result<Update, VerifyError>;

/// 從檔案的開頭讀到結尾，確認大小和 SHA-256。
pub fn setup(update: &Update, file: &mut std::fs::File) -> Result<(), VerifyError>;
```

### 公鑰清單

- 以 `include_str!(concat!(env!("OUT_DIR"), "/update-keys.txt"))` 內嵌。格式寫在任務單 172 第 1 節。
- 接受 LF 和 CRLF，因為 Git 可能在取出檔案時轉換換行。
- 清單只有注釋時是空的清單。任何一行不正確、編號和公鑰不一致、用途重複或公鑰重複時，整個清單都不使用。
- Base64 自行解碼。只接受標準的字元，長度必須是 4 的倍數，補位字元只能在結尾，而且最後沒有使用的位元必須是 0。

### `manifest` 的順序

1. `json` 超過 4096 個位元組時傳回 `Manifest`，`sig` 超過 256 個位元組時傳回 `Signature`。
2. `sig` 必須剛好是 `<16 個小寫十六進位字元> <Base64>\n`。Base64 解碼之後是 64 個位元組。不接受 CRLF、多餘的空格和多餘的行。
3. 以編號在 `keys` 尋找公鑰，找不到時傳回 `Signature`。
4. 以 CNG 驗證 `json` 全部位元組的簽章。只有 `STATUS_SUCCESS` 代表通過，其他結果都是 `Signature`。在這一步通過之前，不可以解析 `json` 的內容，也不可以把它轉成字串。
5. 以 `serde_json` 解析。最外層必須是物件，`format` 是整數 1，`product` 是 `io.github.lx-kvn.dew`，`version` 是字串，`file` 是 `Dew-<version>-setup.exe`，`size` 是 1 到 64 MiB 的整數，`sha256` 是 64 個小寫十六進位字元。任何一項不符合時傳回 `Manifest`。允許不認得的欄位。
6. `version` 必須符合 `update.rs` 的 `version_of` 對標籤 `v<version>` 的規則，不符合時傳回 `Manifest`。
7. `version` 必須和 `expected` 完全相同，而且 `payload::version::compare(version, current)` 是 `Newer`，否則傳回 `Version`。

產品的可讀 ID 定義成這個模組的常數，並以注釋說明它和 `packaging/dew.dew.json` 的 `readable_id` 相同。測試要讀取 `packaging/dew.dew.json` 確認兩者一致。

### `setup`

- 先把位置移到檔案的開頭。
- 分段讀取，每段 64 KiB，不一次讀進記憶體。讀取的總數超過 `size` 時立即傳回 `File`。
- 讀完之後比較大小和 SHA-256。
- 分段計算 SHA-256 使用 `BCryptCreateHash`、`BCryptHashData` 和 `BCryptFinishHash`。handle 以 `Drop` 釋放。
- 結束時不關閉檔案，因為呼叫的人會繼續使用同一個檔案。

簽章的寫法參考 `experiments/21-install-update/src/crypto.rs`，但是不使用 `unwrap`、`expect` 和 `assert!`。金鑰的 handle 以 `Drop` 釋放。每一個 `unsafe` 區塊上方寫 `// SAFETY:`。

## 3. 測試檔案

`crates/packager/testdata/update/` 包含下列檔案，由 `scripts/update-key.psm1` 的函式產生。私鑰只放在系統的暫存資料夾，產生之後刪除。

- `keys.txt`：一行 `main` 和一行 `backup`
- `Dew-9.8.7-setup.exe`：內容是文字 `test setup`，不是真的執行檔
- `main/update.json`、`main/update.json.sig`
- `backup/update.json`、`backup/update.json.sig`

Git 可能轉換這些檔案的換行，簽章因此失效。在 repo 根目錄新增 `.gitattributes`，內容是 `crates/packager/testdata/** -text`。

## 4. 測試

放在 `verify.rs` 的 `mod tests`。其他情況需要簽署任意的內容，所以測試以 CNG 的 `BCryptGenerateKeyPair` 和 `BCryptSignHash` 建立臨時的金鑰並簽署。這些程式只放在 `#[cfg(test)]`。

- PowerShell 簽署的兩組檔案都通過，欄位的內容正確，`setup` 也通過。
- `json` 的每一個位元組分別改變一個位元，全部都是 `Signature`。
- 簽章的 64 個位元組分別改變一個位元，全部都是 `Signature`。
- 簽章檔：空的內容、沒有結尾的換行、CRLF、兩個換行、兩個空格、開頭的空格、大寫的編號、不在清單的編號、63 和 65 個位元組的簽章、不正確的 Base64、超過 256 個位元組。
- 編號是主要金鑰，但是由備用金鑰簽署時是 `Signature`。
- 空的金鑰清單是 `Signature`。
- 簽章不正確而且 `json` 也不是 JSON 時是 `Signature`，不是 `Manifest`。
- 簽章正確時的 `Manifest`：不是 JSON、陣列、`format` 是 2、`"1"` 和 1.5、其他產品、缺少每一個欄位、檔名包含路徑、檔名的版本不同、`size` 是 0、負數和超過上限、`sha256` 是大寫和 63 個字元、版本是 `9.8` 和 `9.8.7/../x`。
- 多一個不認得的欄位時通過。
- `Version`：和 `expected` 不同、和 `current` 相同、比 `current` 舊，以及無法比較的版本。
- `setup`：內容改變一個位元組、少一個位元組、多一個位元組、空的檔案，以及檔案的位置已經在結尾時仍然從開頭計算。內容大於 64 KiB 的檔案也要通過一次。
- 公鑰清單：LF 和 CRLF、只有注釋、編號不正確、用途重複、公鑰重複、多一個欄位、不認得的用途。
- Base64：`AA==` 通過，`AB==`、`A===`、`AA=`、`A A=` 和含有換行的內容都不通過。
- 內嵌的清單可以解析。清單不是空的時候，剛好有 `main` 和 `backup` 各一把。

## 要跑的指令

- `cargo fmt --check`
- `cargo clippy --all-targets --locked -- -D warnings`
- `cargo test --locked -p packager`

## 不要做的事

- 不要 commit，不要修改 `docs/`。
- 不要把私鑰放進 repo。
- 不要在發行版加入更換公鑰的參數或在執行時讀取環境變數。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。

## 審查結果

- 由 DeepSeek 實作，Opus 逐行審查。簽章通過之前沒有解析 `update.json`。
- 審查之後調整 `Sha256` 的欄位順序，讓雜湊先釋放，再關閉演算法。
- 加上 `bcrypt.dll` 的延遲載入之後，在 2026-12-31 以假的 DLL 重新測試。`Dew.exe` 旁邊放入 System32 所有 DLL 名稱的假檔案，更新程式旁邊放入 13 個。尋找、下載、驗證和安裝更新時都沒有載入假的 DLL。
