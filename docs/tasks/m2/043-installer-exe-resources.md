# 043：做出來的安裝檔帶圖示和版本資訊

- 狀態：完成（commit 見 README 總表；檔案總管的樣子和用 Dew.exe 做一支，等使用者親手看）
- 危險區：否（只改打包端；讀負載、安裝、解除安裝的程式都不動）
- 建議模型：Sonnet
- 審查：Opus
- 依賴：042
- 相關：ADR-0012、ADR-0001、ADR-0009、實驗 09（`experiments/09-exe-resources/`）、CONTEXT.md 的「空殼」「負載」「安裝檔」

## 要做什麼

照 ADR-0012，`builder::build` 寫輸出檔時，在接負載**之前**把圖示和版本資訊寫進空殼的資源。實驗 09 的 `src/main.rs` 已經把整套做過一次（縮圖、圖示群組、版本資訊的格式），照它搬進打包核心，改成正式程式的寫法（不 `unwrap`、錯誤回 `BuildError`、每個 `unsafe` 前寫 `// SAFETY:`）。

1. **新模組 `crates/builder/src/res.rs`**：
   - `pub(crate) fn stamp(exe: &Path, info: &ExeInfo, icon_png: Option<&[u8]>) -> Result<(), BuildError>`：用 `BeginUpdateResourceW`（第二個參數 `false`，保留原有資源）／`UpdateResourceW`／`EndUpdateResourceW` 寫進 `exe`。中途失敗要 `EndUpdateResourceW(h, true)` 放棄，再回錯誤。
   - `ExeInfo { description, product_name, version, publisher }`（全部 `String`）。
   - 圖示：`icon_png` 有值才寫。縮成 16／20／24／32／40／48／64／256 八張，每張 PNG，`RT_ICON` id 1～8、`RT_GROUP_ICON` id 1，語言 0。格式照實驗 09 的 `group_icon`（256 寫成 0）。
   - 版本資訊：`RT_VERSION` id 1，語言 0。字串表 `000004B0`，`Translation` 是 `[0x0000, 0x04B0]`。字串：`FileDescription`、`ProductName`、`FileVersion`、`ProductVersion`、`CompanyName`（發行者空的就不寫）。固定區塊照實驗 09（`VFT_APP`、`VOS_NT_WINDOWS32`）。
   - `fn numeric(v: &str) -> [u16; 4]` 照實驗 09：取每段開頭的數字，遇到非數字的段就停；超過 `u16` 的段當 0 並停下。
2. **`crates/builder/src/icon.rs`**：加 `pub(crate) fn scale_png(png: &[u8], size: u32) -> windows::core::Result<Vec<u8>>`（WIC 解碼 → 轉 32bppPBGRA → `CreateBitmapScaler` 用 `WICBitmapInterpolationModeHighQualityCubic` → 轉回 32bppBGRA → 用現有的 `encode` 編 PNG）。
3. **`crates/builder/src/lib.rs` 的 `write_output`**：
   - 先 `File::create(tmp)` 寫空殼、`sync_all`、關掉。
   - 呼叫 `res::stamp(tmp, &info, manifest.icon_png.as_deref())`。`info.description` 是 `format!("{} 安裝工具", manifest.app_name)`，`product_name` 是名稱，`version` 是 `app_version`，`publisher` 是發行者。
   - 再用 `OpenOptions::new().write(true).open(tmp)`、`seek(SeekFrom::End(0))` 開回來接負載。**不能用 `append(true)`**：`write_payload` 寫完要回頭補檔頭，附加模式的回頭寫會跑到檔尾。
   - 其他（進度、暫存檔、失敗時刪暫存檔）照舊。
4. **`crates/builder/src/error.rs`**：加一個 `BuildError::StampResources(String)`（訊息：「無法寫入安裝檔的圖示和版本資訊：{0}」），寫法照現有的 `RoundIcon`。
5. **`crates/builder/Cargo.toml`**：`windows` 加 `Win32_System_LibraryLoader` 功能（`BeginUpdateResourceW` 那組在這裡）。不加新的 crate；`Cargo.lock` 不該變，變了就停下來回報。
6. **測試**（`crates/builder/src/tests.rs`，測試程式自己當空殼，跟現有測試一樣）：
   - `打包後讀得回來` 那種流程再加一個測試：有圖示（`IconSource::Png`，用 `icon::encode_png` 產一張 256 px 的純色圖存到暫存資料夾）時，輸出檔用 `GetFileVersionInfoSizeW`／`GetFileVersionInfoW`／`VerQueryValueW` 讀得到 `FileDescription`＝「DewTest 安裝工具」、`ProductVersion`、`CompanyName`；用 `LoadLibraryExW(…, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE)` 加 `FindResourceW` 找得到 `RT_GROUP_ICON` 1；`payload::open` 讀得到、`stub_len` 比原本空殼大、每個檔案解壓 CRC 都對。
   - 沒有圖示時：版本資訊照樣有，找不到 `RT_GROUP_ICON`。
   - 發行者空的：沒有 `CompanyName`。
   - `numeric`：`"0.2.0"` → `[0,2,0,0]`、`"1.2.3.4.5"` → `[1,2,3,4]`、`"1.0-beta"` → `[1,0,0,0]`、`"v2"` → `[0,0,0,0]`、`"1.70000.3"` → `[1,0,0,0]`。
   - 版本資訊的區塊長度：`version_info` 產出的總長度要等於開頭寫的 `wLength`，而且是 4 的倍數以內的合法長度（`GetFileVersionInfo` 讀得到就算數）。
   - 測試需要的 `windows` 功能（`Win32_Storage_FileSystem` 已經有）不夠的話，加在 `Cargo.toml` 的同一個 `features` 清單。
7. **紀錄**：實驗 09 README 不動；`docs/roadmap.md` 那一項改成「完成（任務單 043）」由 Opus 做，你不用改。

## 要改的檔案（不在這裡的不要碰）

- `crates/builder/src/res.rs`（新）
- `crates/builder/src/icon.rs`
- `crates/builder/src/lib.rs`
- `crates/builder/src/error.rs`
- `crates/builder/src/tests.rs`
- `crates/builder/Cargo.toml`
- `docs/tasks/m2/043-installer-exe-resources.md`（只加「## 結果」）

`crates/payload`、`crates/stub`、`crates/packager`、`crates/ui` 一律不動。

## 做完長什麼樣子

- 三個自動檢查都過；`cargo build --release --locked` 也過。
- 用 release 的 `dew-builder` 從 `../實驗/測試資料/haze-0.2.0` 打包（名稱 `DewTest Res`、發行者 `DewTest Studio`、`--round-icon`），輸出放 `../實驗/043-輸出/`：
  - PowerShell `(Get-Item <安裝檔>).VersionInfo` 的描述是「DewTest Res 安裝工具」、版本 0.2.0、公司 DewTest Studio。
  - 測試環境安裝：`<安裝檔> --install-to <暫存根>\Programs\DewTest Res --test-env <暫存根> Software\DewTest\043Res`（`--install-to` 一定要在暫存根底下），結束代碼 0。解除安裝程式 `uninstall.exe` 的描述也是「DewTest Res 安裝工具」。
  - 再用 `uninstall.exe --test-env <暫存根> Software\DewTest\043Res --no-ui` 拆，結束代碼 0。
  - 刪掉 `HKCU\Software\DewTest\043Res` 和暫存根。`../實驗/043-輸出/` 留著做好的安裝檔給使用者看，其他刪掉。
- 打包工具（`Dew.exe`）不用改就會帶上這些，因為它呼叫的是同一個 `build`；用 `Dew.exe --open <設定檔> --out <路徑>` 做一支，確認描述一樣。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
```

`../編譯產物/cargo-target` 的 `Dew.exe` 如果被占用（使用者開著），release build 會失敗；不要關使用者的程式，回報就好。

## 不要做的事

- 不要改讀負載、安裝、解除安裝的任何程式（危險區）。
- 不要自己寫 `.rsrc` 區段或改 PE 檔頭，一律用 Windows 的資源 API。
- 不要給 `Dew.exe`、`dew-builder.exe`、`stub.exe` 本身加圖示（那是另一件事，要先有 Dew 的圖示）。
- 不要加新的 crate。
- 不要加 `#[allow(...)]` 逃避檢查。

## 結果

- 照單實作：`res.rs`（新）、`icon::scale_png`、`write_output` 先寫空殼、蓋資源、再用一般開檔接負載；`BuildError::StampResources`；`windows` 加 `Win32_System_LibraryLoader`。`Cargo.lock` 沒變。
- 三個自動檢查和 `cargo build --release --locked` 都過。新增 5 個測試（有圖示、沒圖示、發行者空的、版本數字、區塊長度）；原本「指定 PNG 圖示」的測試用的是假 PNG，現在打包會縮圖，改成真的 256 px PNG。
- 實測（release `dew-builder`，來源 haze-0.2.0，名稱 `DewTest Res`）：描述「DewTest Res 安裝工具」、版本 0.2.0、公司 DewTest Studio；測試環境安裝和解除安裝結束代碼都是 0，解除安裝程式描述同上；空殼從 960,512 變 989,184 bytes，多 28,672 bytes（約 28 KB）。
- 已清掉測試用機碼和暫存根；`../實驗/043-輸出/` 留著做好的安裝檔。
- 沒驗證：`Dew.exe` 介面做一支（它是視窗程式，要人點開始）。

### Opus 審查（2026-12-14）

- 看過 diff：`stamp` 先備好所有資料才開始改，失敗就放棄（`EndUpdateResourceW(h, true)`），exe 不會改一半；接負載用一般開檔加移到檔尾，沒用附加模式。
- 單子外改了 `指定_png_圖示會放進清單` 的假 PNG：現在會縮圖，假 PNG 過不了，合理。壞掉的 PNG 打包時錯誤變成 `StampResources`（不套圓角時），訊息仍然看得懂，接受。
- 三個檢查、release 編譯自己再跑一次都過，`Cargo.lock` 沒變。
