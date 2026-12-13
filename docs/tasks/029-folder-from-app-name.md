# 029：安裝資料夾改用程式名稱，不用來源資料夾的名字

- 狀態：完成（commit 見 README 總表）
- 危險區：否（只改打包小工具；安裝端對資料夾名的檢查 `Manifest::validate` 不動）
- 建議模型：Opus
- 審查：Opus 自己
- 依賴：—
- 相關：任務單 009（`folder_name`）、022、026

## 為什麼

`make_installer` 拿來源資料夾的名字當安裝資料夾名，所以拿 `haze-0.2.0` 這種解壓出來的資料夾直接打包，就會裝成 `Programs\haze-0.2.0`，連版本號一起進去（026、022 都遇到）。一般程式裝的資料夾是程式名稱，例如 `Programs\Microsoft VS Code`。

## 要做什麼

1. 預設從 `app_name` 取：只留 ASCII、拿掉 Windows 不准的字元（`\ / : * ? " < > |`、控制字元），去掉頭尾的空白和結尾的 `.`。空白保留（`DewTest Haze` → `DewTest Haze`）。
2. 取完是空的（例如名稱全是中文），或是 Windows 保留名（`CON` 之類），就用 `App`，並印一行提醒可以用 `--folder` 指定。
3. 新增 `--folder <名稱>` 直接指定；不合格由 `Manifest::validate` 擋下來，不建輸出檔。
4. 小工具加單元測試（`Cargo.toml` 讓這個 example 跑測試）。

## 要改的檔案

- `crates/stub/examples/make_installer.rs`
- `crates/stub/Cargo.toml`（`[[example]]` 的 `test = true`）
- 紀錄：本單、`docs/tasks/README.md`、`docs/roadmap.md`（如果有這項）

## 做完長什麼樣子

- 拿 `haze-0.2.0` 資料夾、名稱 `Haze` 打包，裝進測試環境是 `Programs\Haze`。
- `--folder` 給不合格的名字，打包失敗、沒有留下輸出檔。
- 三個自動檢查都過。

## 不要做的事

- 不動 `payload` 的檢查規則，不放寬「只能 ASCII」。
- 不改空殼本身。

## 結果

2026-12-13。實際用 `haze-0.2.0` 資料夾打包：

| 給的 | 安裝資料夾 |
|---|---|
| 名稱 `Haze` | `Haze`；測試環境打開安裝畫面，預設裝到 `Programs\Haze` |
| `--folder "My Haze"` | `My Haze` |
| 名稱 `霧`（全中文） | `App`，並印出「程式名稱取不出安裝資料夾名，用 App；要換名字用 --folder」 |
| `--folder CON` | 打包失敗（「是 Windows 保留的名稱」），沒留下輸出檔 |

- 單元測試 `安裝資料夾名從程式名稱取` 涵蓋空白、不准的字元、中文、保留名（`con`、`COM1.txt`）、跟保留名很像但合格的 `Console`。
- 保留名在小工具裡先判一次，只是為了退回 `App`；真正的把關還是 `Manifest::validate`。

### 沒做

- 全中文的程式名稱會變 `App`。安裝資料夾只能用 ASCII 是 009 定的規則，要放寬另外討論。
