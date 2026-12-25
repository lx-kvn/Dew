# 127：把空殼放進 `Dew.exe` 和命令列

- 狀態：完成（commit 訊息開頭為「feat(builder): 把空殼放進打包工具和命令列」）
- 危險區：否。空殼的內容和負載格式都不變，只改變打包工具取得空殼的方式
- 建議模型：Sonnet
- 審查：Opus
- 依賴：125、126
- 相關：ADR-0001、ADR-0012、`CONTEXT.md` 的「空殼」

## 要做什麼

打包時需要空殼。目前 `Dew.exe` 和命令列都要從資料夾裡尋找 `stub.exe`。2026-12-25 使用者決定把空殼放進這兩支程式。做完之後，只有 `Dew.exe` 或只有 `dew.exe` 都能打包，成品資料夾不再有 `stub.exe`。

平常開發時直接執行 `cargo build` 和 `cargo test`，不需要先編譯空殼。這時程式沒有內嵌空殼，改用自己旁邊的 `stub.exe`。

## 要改的檔案

- 新增 `crates/builder/build.rs` 和 `crates/builder/src/stub.rs`
- `crates/builder/src/lib.rs`、`crates/builder/src/tests.rs`、`crates/builder/src/bin/dew-builder.rs`、`crates/builder/tests/cli.rs`
- `crates/packager/src/make.rs` 和呼叫 `stub_path`、`make::run` 的檔案
- 其他呼叫 `builder::build` 而無法編譯的檔案
- `scripts/dist.ps1`

## 1. `crates/builder/build.rs`

- 讀取環境變數 `DEW_STUB`，值是空殼的完整路徑。輸出 `cargo:rerun-if-env-changed=DEW_STUB`。因為有 `rerun-if` 之後 Cargo 不再監看其他檔案，也要輸出 `cargo:rerun-if-changed=build.rs`。
- 沒有設定，或者值是空字串時，在 `OUT_DIR` 產生 `embedded_stub.rs`，內容是 `None`。
- 有設定時，輸出 `cargo:rerun-if-changed=<路徑>`，把檔案複製成 `OUT_DIR/stub.bin`，並讓 `embedded_stub.rs` 的內容是 `Some(include_bytes!(concat!(env!("OUT_DIR"), "/stub.bin")))`。型別要能指定給 `Option<&'static [u8]>`。
- 檔案讀不到，或者開頭不是 `MZ` 時，讓編譯失敗，訊息要寫出環境變數的名稱。不可以改為不內嵌。

## 2. `crates/builder/src/stub.rs`

```rust
/// 空殼的來源。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stub {
    /// 編譯時放進程式的空殼。
    Embedded(&'static [u8]),
    /// 磁碟上的空殼。
    File(PathBuf),
}

impl Stub {
    /// 沒有指定空殼時使用的來源。有內嵌的空殼就使用它，否則使用 `exe` 旁邊的 `stub.exe`。
    pub fn for_exe(exe: &Path) -> Stub;
    pub(crate) fn read(&self) -> Result<Cow<'static, [u8]>, BuildError>;
}
```

- `for_exe` 不檢查檔案是否存在。`exe` 沒有上一層時，回傳 `Stub::File("stub.exe".into())`。
- 選擇來源的邏輯放在私有函式 `choose(embedded: Option<&'static [u8]>, exe: &Path) -> Stub`，讓測試不受環境變數影響。
- 有內嵌的空殼時，旁邊的 `stub.exe` 一律忽略，避免用到舊版的檔案。
- `read` 讀檔失敗時回傳原本的 `BuildError::ReadStub`。
- `lib.rs` 公開 `Stub`，`build` 的第二個參數改為 `stub: &Stub`。讀取空殼的時機維持在原本的位置，其他步驟不變。

## 3. 命令列

- 有 `--stub` 時使用 `Stub::File`，它優先於內嵌的空殼。
- 沒有 `--stub` 時使用 `Stub::for_exe(current_exe)`。結果是 `File` 而且該路徑不是檔案時，輸出「找不到 stub.exe。請以 --stub 指定位置。」，結束代碼是 1。`current_exe` 失敗時的處理相同。
- 移除 `find_stub` 和它的四個測試。成品一律內嵌空殼，不再需要從 `bin` 的上一層尋找。

## 4. 打包工具

- `make::stub_path` 改為 `make::stub() -> Stub`，內容是 `Stub::for_exe`。`current_exe` 失敗時使用 `Stub::File("stub.exe".into())`。
- `make::run` 的 `stub` 參數改為 `&Stub`。
- 找不到空殼時仍然使用現有的 `ERR_STUB` 訊息，翻譯不改。

## 5. `scripts/dist.ps1`

1. 先執行 `cargo build --release --locked -p stub`。
2. 以現有的 `cargo metadata` 做法取得輸出資料夾。
3. 把 `DEW_STUB` 設為 `release\stub.exe` 的完整路徑，再執行 `cargo build --release --locked -p builder -p packager`。
4. 在 `finally` 把 `DEW_STUB` 還原成腳本執行前的值。原本沒有設定時，要移除這個變數。
5. 只複製 `Dew.exe` 和 `bin\dew.exe`。腳本不刪除任何東西，所以舊的成品資料夾裡原有的 `stub.exe` 會留著，這是預期的結果。

每一次 `cargo` 失敗都要停止，並且不複製任何檔案。檔案開頭的說明要跟著更新。

## 測試

`crates/builder/src/stub.rs`：

- `有內嵌的空殼就用內嵌的`：`choose(Some(b"MZ"), …)`，旁邊同時有 `stub.exe`，結果是 `Embedded`。
- `沒有內嵌時用旁邊的檔案`：`choose(None, <資料夾>\Dew.exe)` 的結果是 `File(<資料夾>\stub.exe)`，檔案不存在時也相同。
- `內嵌和檔案打包的結果相同`：以相同的位元組分別用 `Embedded` 和 `File` 打包，兩個輸出檔的內容完全相同。需要靜態資料時使用 `Box::leak`。這個測試可以放在 `tests.rs`，使用現有的測試工具。

`crates/builder/tests/cli.rs`：

- `從_bin_打包會用上一層的空殼` 改為 `沒有內嵌時用旁邊的空殼`。把命令列複製成暫存資料夾裡的 `dew.exe`，旁邊放 `stub.exe`，不加 `--stub` 也能打包。
- 新增 `沒有空殼時提示用_stub_指定`。命令列複製到沒有 `stub.exe` 的資料夾，結束代碼是 1，標準錯誤包含 `--stub`，而且沒有產生輸出檔。

這兩個 `cli.rs` 的測試假設編譯時沒有設定 `DEW_STUB`，在測試旁邊註明。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p builder -p packager
pwsh -File scripts/dist.ps1 -Out ../實驗/16-輸出/dist-127
```

最後執行 `../實驗/16-輸出/dist-127/bin/dew.exe`，以 `init` 和 `build` 打包暫存資料夾裡的假程式，確認沒有 `stub.exe` 也能成功。App 的名稱使用 `DewTest` 開頭。只產生安裝檔，不執行它。完整測試由 Opus 執行。

## 審查時會特別檢查的地方

- 編譯時指定的空殼有問題時，編譯必須失敗。
- `DEW_STUB` 改變或取消之後，再次編譯的結果要跟著改變。
- 內嵌的空殼和 `release\stub.exe` 逐位元組相同。

## 不要做的事

- 不要執行任何安裝檔、解除安裝程式或 `Dew.exe`，不要觸發權限確認視窗，不要使用 `runas` 或 `--cleanup`。
- 不要讀寫登錄表和 `Program Files`，不要修改 PATH。
- 不要加入新的套件。不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。
- 不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。

## 結果

- 2026-12-25 完成。完整測試列出 921 個，通過 920 個，略過 1 個。
- 成品資料夾只有 `Dew.exe` 和 `bin\dew.exe`。沒有 `stub.exe` 時，命令列仍然成功打包。兩支程式都包含和 `release\stub.exe` 相同的完整內容。
- 取消 `DEW_STUB` 之後再次編譯，程式不再包含空殼。指定的檔案不是 exe 時，編譯會失敗。
- 使用者在 2026-12-25 以自己電腦上的防毒軟體掃描成品，沒有發現問題。尚未驗證以 `Dew.exe` 的畫面打包，也尚未確認其他防毒軟體的反應。
