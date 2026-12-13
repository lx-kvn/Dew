# 038：打包工具的填資料頁

- 狀態：完成（commit 見 README 總表）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：037
- 相關：ADR-0010、ADR-0011、任務單 031～035、實驗 07、CONTEXT.md 的「可讀 ID」「打包設定檔」「G3 圓角」

## 要做什麼

把 037 的暫時填資料頁換成真的表單。版面照實驗 07 `d2d-ui` 的填資料頁，多一個「可讀 ID」欄位。

### 欄位

| 欄位 | 怎麼填好預設值 | 規則 |
|---|---|---|
| 名稱 | 從設定檔；沒有就 `Scan::guess_name(主程式)` | 不能空白 |
| 版本 | 每次從主程式讀（`builder::exe_version`）；讀不到就空的 | 不能空白；格式交給 `build` 檢查 |
| 發行者 | 從設定檔；沒有就空的 | 可以空的 |
| 可讀 ID | 從設定檔；沒有就 `builder::suggest_readable_id(發行者, 名稱)`，**使用者沒動過這欄之前，改名稱或發行者時跟著重算** | `builder::normalize_readable_id`；不合格時欄位下面用紅字顯示 `IdError` 的訊息 |
| 主程式 | 從設定檔；沒有就 `Scan::guess_main` | 點了跳出系統選單（`TrackPopupMenu`，跟實驗 07 一樣）列出 `Scan::exes` |
| 圖示 | 從設定檔；沒有就「從主程式挖」 | 旁邊兩個小按鈕：「換圖示…」（選 PNG）、「用主程式的」 |
| 套用圓角 | 從設定檔；沒有就關 | 開關，用 `ui::spring` 做動畫（實驗 07 有） |

- 安裝資料夾名不顯示：從設定檔來的就用設定檔的，不然用 `builder::folder_from_name(名稱)`，取不出來用 `App`（跟 `dew-builder init` 一樣）。
- 可讀 ID 欄位下面一行灰色小字：「之後每一版都要用同一個，改了會被當成另一個程式」。
- 打字的欄位借系統 `EDIT`（實驗 07 的做法：外框、背景自己畫，`EDIT` 疊在上面、背景色用 `WM_CTLCOLOREDIT` 跟主題一致）。ADR-0010「影響」寫的兩個坑要照顧：處理 `EN_CHANGE`／`EN_KILLFOCUS` 時不能假設狀態借得到；藏起有焦點的輸入框前先把焦點移走。
- 換字型大小、DPI 時輸入框跟著重新擺位置和字型。

### 圖示預覽

- 預覽 96 DIP，**看到的就是會放進安裝檔的那張**：把 `builder` 裡決定圖示 PNG 的那段抽成公開函式（例如 `pub fn icon_png(source: &Path, main_exe: &str, icon: &IconSource, round: bool) -> Result<Option<Vec<u8>>, BuildError>`），`build` 改呼叫它，預覽也呼叫它。
- 算預覽放背景執行緒（套圓角要一點時間），算好 `PostMessageW` 回來；算的時候舊的預覽留著，不要閃白。
- 拿不到圖示時顯示 Windows 一般的程式圖示（`ui::image` 有）加一行小字「主程式沒有圖示」。

### 按鈕

- 右下「製作安裝檔…」（主要按鈕）：名稱、版本空白或可讀 ID 不合格時變灰不能按。本單按下去只要把目前的值組成 `BuildConfig` 和版本字串存在 `App` 裡、印到除錯輸出就好，真的製作是 039。
- 左下「重選」：回空白頁。

## 要改的檔案（不在這裡的不要碰）

- `crates/packager/`
- `crates/builder/src/lib.rs`（抽出 `icon_png`）、`crates/builder/src/tests.rs`（`icon_png` 的測試）
- 本單、`docs/tasks/README.md`

## 做完長什麼樣子（可以檢查的條件）

- 三個自動檢查都過。
- 「可讀 ID 跟著名稱重算、使用者改過就不再動」寫成不用開視窗也能測的函式，有單元測試。
- `icon_png` 有測試：`IconSource::None` 回 `None`；PNG 加圓角回 256×256。
- 手動（寫進「結果」）：拖 Haze 進去，欄位是 `Haze`、`0.2.0`、空白、`com.haze`… 等（實際值照抄）；改名稱可讀 ID 跟著變；改過可讀 ID 再改名稱不會變；輸入 `Bad ID` 看到紅字、按鈕變灰；打開圓角預覽有變；中文輸入法可以打中文名稱；深淺色都看過。用 `dew-builder init` 做的 `.dew.json` 拖進去，欄位照設定檔填。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked -p packager
```

## 不要做的事

- 不真的打包（039）。
- 不自己畫下拉選單（ADR-0010 記為還沒決定）。
- 不改 `crates/ui`、`crates/stub`。

## 結果

做了什麼：

- `crates/builder`：把決定圖示 PNG 的那段抽成公開的 `icon_png(source, main_exe, icon, round)`，`build` 改呼叫它；測試兩個（`IconSource::None` 回 `None`；PNG 加圓角回 256×256，不套圓角就是原檔）。
- `crates/packager` 新增 `form.rs`（欄位值和規則，不碰視窗）：`IdField`（沒動過就跟著名稱、發行者重算，動過或來自設定檔就不再動）、`Form`（預設值、`can_make`、`id_error`、`build_config`）。9 個單元測試。
- `view.rs`：填資料頁版面（左邊 96 DIP 預覽、套用圓角開關、「換圖示…」「用主程式的」；右邊名稱、版本、發行者、可讀 ID、主程式；底下「重選」和「製作安裝檔…」）、開關用 `ui::spring`、灰掉的按鈕不吃滑鼠。畫和點擊判斷仍共用 `layout`。
- `window.rs`：四個系統 `EDIT`（名稱、版本、發行者、可讀 ID），背景和字色在 `WM_CTLCOLOREDIT` 照主題給；處理 `EN_SETFOCUS`／`EN_KILLFOCUS`／`EN_CHANGE`（借不到狀態就略過，程式自己填字時先改狀態再填，所以 `EN_CHANGE` 看到字一樣就不算使用者打字）；藏輸入框前先移走焦點；`WM_DPICHANGED` 時重擺位置並換字型。主程式用 `TrackPopupMenuEx`。預覽在背景執行緒算（`builder::icon_png`），用 `PostMessageW` 回來，每次要的有編號、舊的結果丟掉；算的時候舊的預覽留著。拿不到圖示時畫 Windows 一般程式圖示加「主程式沒有圖示」小字。
- 「製作安裝檔…」按下去只把 `BuildConfig` 和版本字串存在 `App.pending`、用 `OutputDebugStringW` 印出來。
- `dialog.rs` 加 `pick_png`。`Cargo.toml` 補 windows 的 feature（`Win32_Graphics_Imaging`、`Win32_System_Diagnostics_Debug`、`Win32_UI_Shell_Common`）。

判斷：

- 單子寫「手動：Haze 拖進去，欄位是 `Haze`、`0.2.0`、空白、`com.haze`…」。實際可讀 ID 是**空的**：`suggest_readable_id` 規定發行者空白就不猜（跟 `dew-builder init` 一樣），所以沒填發行者時可讀 ID 欄位是空的、按鈕灰的。空的又沒動過時不顯示紅字（免得一打開就一片紅），改顯示灰色提示「填一個，例如 com.你的名字.程式名。之後每一版都要用同一個」；有字或動過才顯示 `IdError` 的紅字。
- 視窗加了 `WS_CLIPCHILDREN`：沒有的話自己畫的那一層重畫時會蓋掉上面的輸入框，字會消失（手測時真的遇到，加了就好）。
- 圓鈕用「20 DIP 見方、圓角半徑 10」的圓角矩形畫，下拉箭頭用文字「▾」畫，沒用 `FillEllipse`／`DrawLine`：它們要 `windows_numerics::Vector2`，會多一個相依套件、動到 `Cargo.lock`，單子沒列。要換成跟實驗 07 一樣的線條箭頭的話，需要加 `windows-numerics` 並改 `Cargo.lock`。
- 版本每次從主程式讀，所以換主程式時版本會被重讀（使用者改過的也會蓋掉）；名稱沒動過才重猜。
- 填資料頁的紅字（預覽失敗、拖了不能用的東西）放在按鈕下面一行（`form_error_rect`），不跟按鈕重疊。

手測（只用 `../實驗/測試資料/haze-0.2.0`，截圖用 `shot.ps1`，放 `../實驗/038-輸出/`，沒放進 repo）：

- `--open haze-0.2.0`，淺色、深色都看過：名稱 `Haze`、版本 `0.2.0`、發行者空白、可讀 ID 空白（灰色提示）、主程式 `Haze.exe`、圖示預覽是 Haze 自己的圖示、開關關著、「製作安裝檔…」灰的、「用主程式的」灰的。
- 用 `dew-builder init --publisher Lai --id com.dewtest.haze` 做的 `.dew.json` 拖進去（用 `--open` 帶路徑）：欄位照設定檔填（Haze、0.2.0、Lai、com.dewtest.haze）、按鈕可按；改成 `round_icon: true` 的設定檔：開關是開的、預覽是縮進去的 G3 圓角。
- 用腳本對真的輸入框送 `WM_SETTEXT`（會走真的 `EN_CHANGE` 路徑）：發行者填 `Lai` → 可讀 ID 變 `com.lai.haze`；名稱改 `Cloud Nine` → 變 `com.lai.cloud-nine`；可讀 ID 改成 `com.me.mine` 後再改名稱 → 不再動；改成 `Bad ID` → 輸入框變紅框、下面紅字「可讀 ID 不能有「 」…」、「製作安裝檔…」變灰。名稱設成中文字串也正常顯示（可讀 ID 想不出來就清空）。
- `Dew.exe`（release）423 KB。

沒驗證：

- 真的用鍵盤打字、中文輸入法組字（腳本送的是整串文字，不是一個字一個字打）。
- 點「主程式」跳出選單、選另一個 exe（Haze 只有一個 exe；`TrackPopupMenuEx` 的路徑只有程式碼）。
- 點「換圖示…」開 PNG 對話框、選完預覽換掉；點「用主程式的」。
- 滑鼠點開關看到圓鈕彈簧動畫、「重選」、按「製作安裝檔…」後除錯輸出的那一行（只有單元測試驗證 `build_config`；沒親眼看除錯輸出）。
- 拖不同 DPI 的螢幕時輸入框跟著換字型、系統深淺色執行中切換時輸入框跟著變色。
- 輸入框的 Tab／Enter（039 一起補）。

### Opus 審查（2026-12-14）

- 看過 `icon_png` 的抽法和截圖（Haze 淺色、設定檔加圓角深色、`Bad ID` 紅字），三個檢查自己再跑一次都過。`Dew.exe` 423 KB。
- 小幫手提的照它的做法收：
  - 沒填發行者時可讀 ID 不猜、只顯示灰色提示（跟 `dew-builder init` 一樣），單子寫的 `com.haze` 是單子寫錯。
  - 圓鈕用半徑等於一半的圓角矩形、下拉箭頭用「▾」字，不為此加相依套件。
  - 視窗加 `WS_CLIPCHILDREN`，不然重畫會蓋掉輸入框的字。
  - 換主程式時版本重讀（單子本來就寫「每次從主程式讀」）。
- 039 要拿掉：按「製作安裝檔…」時印到除錯輸出的那行（含本機路徑）。
- 小問題，之後再說：可讀 ID 有空白時，`IdError` 的訊息會寫成「不能有「 」」，空白看不出來，改 `builder` 時順手換成「不能有空格」。
