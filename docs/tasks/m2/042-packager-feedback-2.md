# 042：打包工具第二輪手測回饋

- 狀態：完成（commit 見 README 總表；2026-12-14 使用者手測說「用起來算可以了」）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus（第 2 項要使用者親手看過才算數）
- 依賴：041
- 相關：任務單 038～041、`crates/stub/src/ui/view.rs` 結果頁的 `Glyph`、`apple-design` skill

## 背景

2026-12-14 使用者第二次親手試 `Dew.exe`，回報了五件事，這張單全部修掉。

## 要做什麼

### 1. 按鈕文字不要加「…」

使用者看到「開啟設定檔…」「選擇資料夾…」覺得像字被截掉。Windows 和 Apple 的慣例是「按了會再跳出視窗的按鈕加 …」，但這個畫面的按鈕很少，使用者看了反而誤會，所以拿掉：

- 開啟設定檔…、選擇資料夾…、選擇圖示…、製作安裝檔… → 去掉「…」
- 表示「正在進行」的「正在讀取「X」…」照留（那是進行中，不是按鈕）。
- 按鈕寬度、測試裡寫死的字串跟著改。

### 2. 製作中 → 完成頁要接得上

現在做完時，製作中頁直接消失，完成頁的圖示從 0.85 倍突然彈起來，中間沒有銜接。改成**同一個圖示從製作中的位置滑到完成頁的位置**，其他東西交叉淡入淡出：

- 圖示：兩頁都是 96 DIP，不縮放。位置從製作中版面的圖示位置，用 `ui::spring`（response 0.4、damping 1.0）移到完成頁版面的圖示位置。
- 製作中才有的東西（標題、進度條、已處理小字、關閉提示）：0.15 秒內淡出。
- 完成頁的文字和按鈕：從 0.1 秒開始淡入（response 0.25、damping 1.0），不位移。
- 綠色勾：等圖示差不多到位（第 0.3 秒）才開始，從 0 彈到 1（response 0.3、damping 0.7）。
- 拿掉 041 的「圖示從 0.85 倍彈起」。
- 減少動態：圖示直接在完成頁的位置，全部只做 150 ms 交叉淡入淡出。
- 進度條還是要先跑到底才開始換頁（039 的 `finishing`）。
- `done_pop` 照這個改，測試跟著改：0 秒時圖示在製作中的位置；夠久之後在完成頁的位置；勾在 0.3 秒前是 0。

### 3. 輸入框可以用 Ctrl+A 全選

系統的單行 `EDIT` 不支援 Ctrl+A。在 039 攔鍵盤的地方加：焦點在四個輸入框之一、按 Ctrl+A → `EM_SETSEL(0, -1)`，不要讓它發出「叮」的聲音（吃掉這個按鍵產生的 `WM_CHAR` 0x01）。

### 4. 失敗頁的警告圖示自己畫

系統的黃色三角形跟其他畫面風格不合。改成跟安裝檔失敗頁一樣：紅色圓形、白色叉，大小 48 DIP，畫法照 `crates/stub/src/ui/view.rs` 的 `Glyph::Cross`（顏色用主題的紅色）。拿掉 `SIID_WARNING` 和相關的載入程式碼。

### 5. 改了名稱，安裝資料夾名也要跟著改

現在從 `.dew.json` 讀進來時，`folder_name` 一直用設定檔裡的，使用者在表單改了名稱，做出來的安裝檔還是裝到舊名字的資料夾。改成：

- 設定檔的 `folder_name` 如果剛好等於 `builder::folder_from_name(設定檔的 name)`（也就是當初自動算的），就當作「跟著名稱」：表單的名稱改了，資料夾名跟著用 `folder_from_name(新名稱)` 重算（取不出來用 `App`）。
- 不相等（使用者當初自己指定過），就照留設定檔的。
- 沒有設定檔時照舊跟著名稱。
- 完成頁存回去的 `.dew.json` 寫的是實際用的資料夾名。
- `form.rs` 加測試：三種情況各一個。
- 表單下方來源資訊那一行後面加一段灰字「安裝到「<資料夾名>」」，讓使用者看得到會裝到哪個資料夾名（版面放不下就換到第二行，不要壓到按鈕）。

## 要改的檔案（不在這裡的不要碰）

- `crates/packager/`
- 本單、`docs/tasks/README.md`

## 做完長什麼樣子（可以檢查的條件）

- 三個自動檢查都過。
- 截圖（只拍 `Dew.exe`，放 `../實驗/042-截圖/`）：空白頁、填資料頁（看得到「安裝到」）、製作中到完成的連拍、失敗頁，淺色、深色。
- 用測試設定檔（`folder_name` 是自動算的那種）開啟，改名稱成 `DewTest Renamed`，做出來的安裝檔用 `--test-env` 裝進暫存資料夾，裝到的資料夾名是 `DewTest Renamed`；拆掉、清掉測試機碼和輸出。
- 寫進「結果」。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked -p packager
```

## 不要做的事

- 不改 `crates/builder`、`crates/stub`、`crates/ui`。
- 不做命令列靜默安裝（那是空殼的事，記在路線圖）。

## 結果

做了什麼（都在 `crates/packager/`）：

- **1 按鈕字**：「開啟設定檔」「選擇資料夾」「選擇圖示」「製作安裝檔」拿掉「…」；「正在讀取「X」…」照留。寬度跟著字走（本來就是從 `LABEL_*` 常數算）。
- **2 接場動畫**：`done_pop` 重寫成 `icon_pos`（0 在製作中位置、1 在完成頁位置，`ui::spring` 同組參數 response 0.4、damping 1.0）、`work_alpha`（0.15 秒線性淡出）、`text_alpha`（0.1 秒起、response 0.25、damping 1.0）、`check_scale`（0.3 秒起、response 0.3、damping 0.7）。拿掉 041 的 0.85 倍彈起。畫的時候完成頁在動畫中同時畫：製作中的標題／進度條／小字／關閉提示（`work_alpha`）、從製作中位置滑到完成頁位置的圖示（96 DIP 不縮放）、完成頁文字和按鈕（`text_alpha`）、勾。製作中的畫法抽成 `draw_work`，兩頁共用。減少動態：圖示直接在完成頁位置、其他 150 ms 交叉淡入淡出。`finishing`（進度條先跑到底）沒動。測試：0 秒圖示在製作中的位置、不衝過頭且單調往完成頁位置、製作中的東西 0.15 秒淡完、文字 0.1 秒才開始、勾 0.3 秒前是 0、播完全部到位、減少動態、`lerp_rect`。
- **3 Ctrl+A**：`handle_key` 把 `VK_A` 加進攔的鍵；焦點在四個輸入框之一、按 Ctrl（沒按 Alt）→ `EM_SETSEL(0, -1)`，並回傳「已處理」，所以不會呼叫 `TranslateMessage`，不會產生 `WM_CHAR` 0x01，也就不會叮。
- **4 失敗頁圖示**：自己畫（`draw_cross`），紅色圓加白色叉，48 DIP，畫法照 stub 的 `Glyph::Cross`（44 DIP 的座標等比放大 48/44），顏色用主題的 `red`。拿掉 `SIID_WARNING`、`Gfx.warn`、`warn_tried` 和 `render` 裡載入的那段。
- **5 資料夾名**：`Form` 的 `folder_name` 改成 `folder_custom`：設定檔的 `folder_name` 等於 `folder_from_name(設定檔的 name)`（取不出來當 `App`）就是「跟著名稱」（`None`），不然記下來照留。新增 `Form::folder_name()`（自己指定的照留，不然從現在的名稱算），`build_config` 用它，所以完成頁存回去的 `.dew.json` 寫的是實際用的名字（`make::run` 本來就存 `cfg.folder_name`）。`form.rs` 三個測試（跟著名稱、自己指定過、沒有設定檔）。表單下方資訊區（`info_rect` 往上加高到 380～432）：資料夾名 → 「N 個檔案，共 X　安裝到「資料夾名」」，一行放得下就一行，放不下「安裝到…」換第二行（`Fonts::fits_one_line` 量；太長用 `fit` 截成一行加「…」），不會壓到「換資料夾」和「製作安裝檔」。

檢查：`cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、`cargo test --locked` 都過（packager 55 個）。

手測（只用 `../實驗/測試資料/haze-0.2.0` 和 `DewTest` 開頭的名稱，輸出在 `../實驗/042-輸出/`，做完已刪）：

- 用 `dew-builder init` 做了兩份測試設定檔：資料夾名是自動算的（`DewTest Haze`），和用 `--folder DewTestKeep` 指定過的。各自 `--open` 開啟，用 `WM_SETTEXT` 把名稱改成 `DewTest Renamed`，按 Enter（`--out` 指到輸出資料夾）做出安裝檔：
  - 自動算的：旁邊的 `.dew.json` 是 `DewTest Renamed.dew.json`、`folder_name` 是 `DewTest Renamed`；安裝檔裡 manifest 的 `folder_name` 也是 `DewTest Renamed`（用 `payload::open` 讀出來確認）。
  - 指定過的：`folder_name` 還是 `DewTestKeep`（`DewTestKeep.dew.json`、manifest 都是）。
  - 自動算的那個安裝檔用 `--install-to <暫存>\Programs\DewTest Renamed --test-env <暫存> Software\DewTest\042Rename` 裝：成功（Haze.exe、LICENSE.txt、開始功能表 `DewTest Renamed.lnk`、登錄表都有）；用 `uninstall.exe --test-env … --no-ui` 拆，結束代碼 0，剩的跟 039 一樣（空資料夾、`Temp` 裡交棒用的 uninstall.exe）。注意 `--install-to` 是直接指定資料夾，所以裝到的資料夾名是我給的；「manifest 的 `folder_name` 是 `DewTest Renamed`」才是這次改動真正的證據（一般安裝會用它）。
- 清理：`HKCU\Software\DewTest\042Rename` 刪掉，`HKCU\Software\DewTest\` 底下機碼數跟測試前一樣（319）；暫存環境和 `../實驗/042-輸出/` 都刪了；開始功能表沒有留下 `DewTest*`。
- `Dew.exe`（release）629.0 KB（041 是 631.5 KB）。

截圖（`../實驗/042-截圖/`，沒進 repo）：**不是視窗截圖，是離屏渲染**。這次執行環境裡，我自己啟動的 `Dew.exe`（包括 041 的舊版）視窗內容一律是整片白，只有系統輸入框和標題列看得到，所以 `shot.ps1` 拍不到畫面。(使用者之前開著的那個 `Dew.exe` 拍得到，所以不是程式壞掉，是這個環境對新開的視窗不顯示 Direct2D 那層；原因沒查出來。) 改在草稿資料夾（不在 repo 裡）把 `Gfx.rt` 換成 WIC 位元圖的 render target，直接呼叫 `App::draw` 畫出來存 PNG，淺色深色各有：空白頁、填資料頁（看得到「安裝到「DewTest Renamed」」，以及長名稱時被截成一行加「…」）、製作中、接場動畫 11 格（t = 0、0.04、0.08、0.12、0.16、0.2、0.26、0.32、0.4、0.5、播完）、失敗頁（新的紅圓叉）。這些圖裡系統輸入框的字沒畫（輸入框是系統控制項，離屏渲染畫不到）。

沒驗證：

- **Ctrl+A**：`handle_key` 靠 `GetKeyState` 讀按鍵狀態，我用 `PostMessage` 模擬不出來，也不想用 `SendInput`（可能打到別人的視窗）；只有程式碼。要使用者親手按一次，並注意有沒有叮聲。
- **接場動畫順不順**：離屏的格子只能看每一格長什麼樣，掉幀、節奏要使用者親手看。
- 真正視窗裡的畫面（上面說的環境問題）、高 DPI、系統深淺色執行中切換。
- `cargo build --release --locked -p packager`（預設的 `../編譯產物/cargo-target`）失敗：「存取被拒」，因為 `Dew.exe` 正在執行（不是我啟動的，沒有動它）。改用另一個 target 資料夾（`CARGO_TARGET_DIR`）建過，一樣的指令成功。

想請 Opus 決定：

- 接場動畫剛開始的 0.1～0.15 秒，製作中的標題和完成頁的標題會在差不多的位置疊在一起（各自半透明），截圖第 4～5 格看得到淡淡的重影。單子是這樣寫的所以照做；要不要把完成頁文字再晚一點（例如 0.15 秒）開始，等使用者看過動畫再說。
- 資訊區「安裝到」那行用 12 pt 灰字、跟「N 個檔案」同一組字型；一行放不下就換行這件事用的是 DirectWrite 量出來的，不是估的。

### Opus 審查（2026-12-14）

- 看過離屏渲染的截圖（填資料頁「安裝到」、失敗頁紅叉、接場連拍），三個檢查自己再跑一次都過。
- 改了一處：連拍第 4～5 格兩頁標題疊出淡淡重影，完成頁文字改成等製作中的字淡完（0.15 秒）才開始淡入。
- 小幫手自己開的 `Dew.exe` 視窗內容整片白（使用者開的那個正常），原因沒查到，記在這裡；之後截圖遇到可以改用離屏渲染。
