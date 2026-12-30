# 200：安裝時保存解除安裝畫面的背景圖

- 狀態：完成，commit 是「feat(stub): 安裝時保存解除安裝畫面的外觀」
- 危險區：是。修改 `install.rs`。不修改 `journal/`、`roots.rs`、`undo.rs`、`uninstall.rs`、`ops/`、`pe.rs` 和 `read.rs`
- 建議模型：Sonnet
- 審查：Opus 逐行審查
- 依賴：199
- 相關：ADR-0023「解除安裝畫面的背景圖」、ADR-0009、ADR-0013、ADR-0016、[Issue 7](https://github.com/lx-kvn/Dew/issues/7)、`CONTEXT.md` 的「解除安裝資料夾」「畫面設定檔」

## 要做什麼

解除安裝程式是空殼的複本，不包含負載，所以看不到清單中的背景圖。這張單在清單加入解除安裝畫面的欄位，並且在安裝時把解除安裝畫面需要的內容寫成解除安裝資料夾裡的 `screen.json`。檔案寫進日誌，更新時取代，解除安裝時由原本的流程刪除。

讀取 `screen.json` 並顯示背景圖由任務單 201 製作。打包時填入欄位由之後的單製作。這張單完成後，解除安裝畫面的外觀不改變。

## 要改的檔案

- `crates/payload/src/manifest.rs`、`background.rs`、`lib.rs`、`tests.rs`，以及新增的 `screen.rs`
- `crates/stub/src/install.rs`、`crates/stub/src/install/tests.rs`
- `crates/stub/src/uninstall/tests.rs`，只新增測試
- `crates/builder/src/lib.rs`、`id.rs`、`crates/stub/src/env.rs`，只在建立 `Manifest` 的地方填入沒有設定的值

其他檔案不要修改。其他地方也建立 `Manifest` 而無法編譯時，填入沒有設定的值，並在回報中列出。

## 1. 清單的欄位

`Manifest` 在 `arrow_hidden` 之後新增兩個欄位。兩個都可以省略，沒有設定時不寫進 JSON，格式版本不改變。

```rust
/// 解除安裝畫面另外使用的背景圖。省略時和安裝畫面相同（ADR-0023）。
pub uninstall_background: Option<Vec<u8>>,
/// 解除安裝畫面不使用背景圖。
pub uninstall_plain: bool,
```

- `uninstall_background` 使用 base64，做法和 `background_dark` 相同。長度在解碼之前檢查，上限是 `MAX_BACKGROUND_LEN`，錯誤文字使用欄位名稱 `uninstall_background`。`null` 是錯誤。
- `validate()` 在現有的 `background_dark` 檢查旁邊新增下列檢查，錯誤都是 `ManifestInvalid`：
  - 有 `uninstall_background` 而沒有 `background`：`uninstall_background 沒有 background`
  - `uninstall_plain` 是 `true` 而沒有 `background`：`uninstall_plain 沒有 background`
  - 兩個同時設定：`uninstall_background 和 uninstall_plain 不能同時設定`
- `uninstall_background` 使用 `check_photo` 檢查格式、大小和尺寸。

## 2. 畫面設定檔的內容

`crates/payload/src/screen.rs` 新增下列型別，並由 `lib.rs` 公開。放在 `payload` 是因為安裝和讀取要使用相同的檢查。

```rust
/// 解除安裝畫面的外觀。安裝時寫成解除安裝資料夾裡的 `screen.json`（ADR-0023）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallScreen {
    pub aspect: Aspect,
    pub background: Option<Vec<u8>>,
    pub background_dark: Option<Vec<u8>>,
    pub arrow_png: Option<Vec<u8>>,
    pub arrow_hidden: bool,
}

/// `screen.json` 的大小上限。
pub const MAX_SCREEN_LEN: usize;

impl UninstallScreen {
    pub fn from_manifest(m: &Manifest) -> Self;
    pub fn is_default(&self) -> bool;
    pub fn to_json(&self) -> Result<Vec<u8>, PayloadError>;
    pub fn from_json(bytes: &[u8]) -> Result<Self, PayloadError>;
}
```

- 五個欄位的 serde 設定和 `Manifest` 的同名欄位相同，直接使用同一組 base64 模組。沒有設定的欄位不寫進 JSON，所以預設值的 JSON 是 `{}`。不認識的欄位在讀取時忽略，這一點和 `Manifest` 相同。
- `from_manifest` 的結果如下表。箭頭的兩個欄位一律直接複製。

  | 清單 | `aspect` | `background` | `background_dark` |
  |---|---|---|---|
  | 沒有 `background` | `Standard` | `None` | `None` |
  | `uninstall_plain` 是 `true` | `Standard` | `None` | `None` |
  | 有 `uninstall_background` | 清單的 `aspect` | `uninstall_background` | `None` |
  | 其他 | 清單的 `aspect` | `background` | `background_dark` |

- `is_default` 在內容等於 `UninstallScreen::default()` 時傳回 `true`。
- `MAX_SCREEN_LEN` 由常數計算：兩張 `MAX_BACKGROUND_LEN` 和一張 `MAX_ARROW_LEN` 的 base64 長度，再加 4096。
- `from_json` 先檢查長度不超過 `MAX_SCREEN_LEN`，再解析，再檢查內容。檢查的規則和 `Manifest::validate` 對這五個欄位的規則相同。把這些規則移到 `manifest.rs` 或 `screen.rs` 的共用函式，兩邊呼叫同一份，錯誤文字不改變。
- 解析失敗時使用現有的 `PayloadError` 變體，不要新增變體。先看 `error.rs`，選擇 JSON 解析錯誤目前使用的那一種。

## 3. 安裝時寫入

`install.rs` 新增公開常數：

```rust
/// 解除安裝畫面的外觀存在解除安裝資料夾的檔名（ADR-0023）。
pub const SCREEN_JSON: &str = "screen.json";
```

新增 `write_screen(ctx, rec, manifest, up)`，簽章和 `write_icon` 相同。`run_steps` 在 `write_icon` 之後立刻呼叫它。寫檔使用現有的 `write_new_file` 和 `put_file`，不可以另外寫開檔、改名或刪檔的程式。

| 情況 | 處理 |
|---|---|
| 全新安裝，`is_default()` 是 `false` | `write_new_file`，日誌是 `create_file` |
| 全新安裝，`is_default()` 是 `true` | 不寫入，也不記日誌 |
| 升級，`is_default()` 是 `false` | `put_file`。原本沒有檔案時日誌是 `create_file`，原本有檔案時是 `replace_file` |
| 升級，`is_default()` 是 `true`，原本沒有檔案 | 不寫入，也不記日誌 |
| 升級，`is_default()` 是 `true`，原本有檔案 | `put_file` 寫入 `{}`，日誌是 `replace_file` |
| 升級，查詢檔案時得到「不存在」以外的錯誤 | 安裝失敗並回滾，和 `put_file` 查詢失敗時相同 |
| 目標是資料夾或連結 | 安裝失敗並回滾。這是 `put_file` 現有的行為。查詢是否存在時使用 `symlink_metadata`，不要使用會跟隨連結的函式 |

- 「升級」包括重新安裝和降版。判斷的依據是 `up` 是不是 `Some`。
- 取代時備份的位置使用 `up.outside_backups()`。
- 步驟的名稱是「寫畫面設定檔」。有寫入時記錄 `已寫入畫面設定檔`。
- 停靠點是 `before_replace_screen`、`after_backup_screen` 和 `after_screen`。`after_screen` 不論有沒有寫入都要經過，和 `after_icon` 相同。把三個名稱加進 `run_steps` 上方的說明。
- `write_icon` 上方的說明、`run_steps` 的說明，以及 `outside_backups` 的說明提到 `icon.png` 的地方，補上 `screen.json`。

`in_use_targets` 在原本有 `screen.json` 時把它加入清單，不論新版有沒有設定，因為兩種情況都會取代它。

`finish.rs` 的 `should_keep` 已經讓解除安裝資料夾裡的備份一律刪除，所以不需要修改。

## 4. 測試

`crates/payload/src/tests.rs`：

- 現有列出背景欄位名稱的測試加入兩個新欄位：預設不寫進 JSON、`null` 是錯誤、太長的 base64 在解碼前拒絕（只有 `uninstall_background`）、大小上限、寬高上限。
- `解除安裝背景_矛盾的設定是錯誤`：上面三種矛盾各一次，並確認訊息。只有 `background` 和其中一個新欄位時通過。
- `解除安裝背景_寫得出也讀得回`：兩個新欄位各一次，經過 `build_manifest` 和 `read_all`。
- `三張上限背景_箭頭和_1mb_圖示的清單小於上限`：修改現有的同類測試並加入新圖片和箭頭。
- `畫面設定檔_依照清單的設定`：上表的四種情況，每一種再加上自訂箭頭、不顯示箭頭和沒有箭頭設定。
- `畫面設定檔_預設值的_json_是空的`：內容等於 `{}`，讀回後等於預設值。
- `畫面設定檔_寫得出也讀得回`：五種比例。
- `畫面設定檔_不合格就拒絕`：超過 `MAX_SCREEN_LEN`、不是 JSON、不是物件、`background` 不是圖片、只有 `background_dark`、沒有背景而比例不是 10:7、箭頭的兩個欄位同時設定。
- `畫面設定檔_上限的圖片放得下`：兩張上限的背景和一個上限的箭頭，JSON 長度不超過 `MAX_SCREEN_LEN`，並且能讀回。

`crates/stub/src/install/tests.rs`：`Setup` 新增可以設定背景的欄位，預設沒有設定，所以現有測試的結果不改變。

- `有背景_存成_screen_json_日誌有記`：檔案內容等於 `UninstallScreen::from_manifest(...).to_json()`，日誌的路徑、大小和 CRC 正確。
- `沒有背景和箭頭_不寫也不記畫面設定檔`。
- `只有自訂箭頭_也寫畫面設定檔`。
- `停在寫完畫面設定檔之後_回滾全部收掉`：停在 `after_screen`，解除安裝資料夾不存在。
- `升級_畫面設定檔`：舊版和新版有無設定的四種組合。確認檔案內容、日誌項目的種類，以及完成後沒有留下備份。
- `升級停在畫面設定檔的停靠點_還原成舊版`：有設定的舊版升級到有設定和沒有設定的新版，各停在三個停靠點。確認回滾之後檔案內容和舊版完全相同，而且沒有留下備份。
- `畫面設定檔的位置是資料夾_升級失敗而且不動它`：資料夾裡放一個檔案，失敗後資料夾和檔案都還在。
- `跨磁碟區_畫面設定檔也備份在解除安裝資料夾`：使用現有跨磁碟區測試的做法。升級成功後沒有留下備份，停在 `after_backup_screen` 時可以還原。
- `使用中的檔案_包括原本就有的畫面設定檔`：原本有檔案時 `in_use_targets` 包含它，原本沒有時不包含。
- 現有列出所有停靠點的測試加入新的停靠點。先確認每個列表的用途，再決定要加入哪些名稱。

`crates/stub/src/uninstall/tests.rs`：

- `有畫面設定檔_解除安裝後全部刪除`：全新安裝之後解除安裝一次，升級兩次之後再解除安裝一次。解除安裝資料夾和安裝資料夾都不存在，結果沒有保留的檔案。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p payload
cargo test --locked -p stub -- --test-threads=1 畫面設定檔
cargo test --locked -p stub -- --test-threads=1 install::tests
```

完整的測試由審查的人執行。單一指令超過 10 分鐘時停止並回報。

## 做完長什麼樣子

- 上面的測試都存在而且通過。沒有設定背景和箭頭的安裝檔，安裝後的檔案和日誌與修改前相同。
- `journal/`、`roots.rs`、`undo.rs`、`uninstall.rs`、`ops/` 沒有改動。

## 審查時會特別檢查

- 每一次寫入之前都先記日誌，而且先經過允許的根檢查。
- 取代時先把舊檔搬進備份，再使用 `create_new` 寫入。任何一步失敗時，舊檔都還在原位或在備份中。
- 升級到沒有設定的版本時，解除安裝畫面不會繼續使用舊版的圖片。
- 沒有新增任何直接刪除檔案的程式。

## 不要做的事

- 不要修改解除安裝畫面，也不要新增讀取 `screen.json` 的程式。
- 不要新增日誌項目的種類。
- 不要新增相依套件。
- 不要執行 `git commit`、`git stash`、`git reset` 或切換分支。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
