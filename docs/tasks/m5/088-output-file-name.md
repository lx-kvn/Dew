# 088：預設的安裝檔名稱改為「名稱-版本-setup.exe」

- 狀態：完成（commit 見 git log 中「任務單 088」）
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus
- 依賴：087
- 相關：任務單 087 的「結果」、路線圖 M5「還沒決定」

## 要做什麼

打包工具和 `dew-builder build` 沒有指定輸出檔時，預設的安裝檔名稱由 `builder::default_output_name` 決定，目前是 `{名稱} {版本} 安裝檔.exe`。使用者在 2026-12-19 決定改成 `{名稱}-{版本}-setup.exe`，理由如下：

- Windows 上的安裝檔習慣在檔名中使用英文的 `setup`，很少在檔名中寫「安裝檔」。
- 安裝檔和程式本身的副檔名都是 `.exe`，檔名中需要有一個字標示這是安裝檔。
- 名稱和版本之間不使用空白，檔案放上網路時比較不會被改名。

程式名稱裡原本就有的空白照樣保留，例如 `DewTest Upgrade-1.1-setup.exe`。程式名稱是使用者自己填的，Dew 不改動它。

## 要改的檔案（不在這裡的不要碰）

- `crates/builder/src/scan.rs`：改寫 `default_output_name`，函式簽章不變：`pub fn default_output_name(name: &str, version: &str) -> String`。
- `crates/builder/src/scan/tests.rs`：改寫測試 `default_output_name_strips_bad_chars`，新增下面列出的測試。
- `crates/packager/src/view.rs`：測試 `預設存檔位置_設定檔來的用設定檔旁邊_不然用來源的上一層` 中預期的檔名。
- `crates/packager/src/make.rs`：測試 `設定檔放在安裝檔旁邊` 裡當作例子的路徑 `X 1.0 安裝檔.exe` 改為 `X-1.0-setup.exe`。這個測試只檢查設定檔路徑，結果不受影響。
- 這張單、`docs/tasks/README.md`、`docs/roadmap.md`。

## `default_output_name` 的規則

1. 名稱和版本各自去掉 Windows 檔名不允許的字元（`\ / : * ? " < > |` 和控制字元），再去掉頭尾空白。這一步的字元集合和現在的程式相同，處理的對象從整個字串改成名稱和版本各自處理。
2. 把處理後不是空字串的部分依序放進清單，順序是名稱、版本，最後一定加上 `setup`。
3. 清單用 `-` 連接，後面接 `.exe`。

所以會有以下結果：

| 名稱 | 版本 | 結果 |
|---|---|---|
| `Haze` | `0.2.0` | `Haze-0.2.0-setup.exe` |
| `DewTest Upgrade` | `1.1` | `DewTest Upgrade-1.1-setup.exe` |
| `霧測試` | `1.0` | `霧測試-1.0-setup.exe` |
| `" A/B:C*D? "` | `" 1<2>\|\"3\n "` | `ABCD-123-setup.exe` |
| `Haze` | 空字串或只有空白 | `Haze-setup.exe` |
| 空字串或只有不允許的字元 | `1.0` | `1.0-setup.exe` |
| 空字串 | 空字串 | `setup.exe` |

名稱中間的空白照樣保留。名稱或版本中原本就有的 `-` 也照樣保留，不另外處理。

## 測試

在 `crates/builder/src/scan/tests.rs`：

- `default_output_name_strips_bad_chars`：改成檢查上表第 1 列和第 4 列。
- `預設安裝檔名_名稱的空白和中文照留`：檢查上表第 2 列和第 3 列。
- `預設安裝檔名_名稱或版本是空的就省略那一段`：檢查上表第 5、6、7 列，版本只有空白的情況也要檢查一次。

`crates/packager/src/view.rs` 的測試把 `"App 1.2 安裝檔.exe"` 改成 `"App-1.2-setup.exe"`。`crates/builder/tests/cli.rs` 的測試透過 `default_output_name` 算出檔名，不用改。

## 做完長什麼樣子

- 在正式程式（不含測試和任務單）中搜尋 `安裝檔.exe` 和 `" 安裝檔"`，都沒有結果。
- 四個自動檢查都通過。
- 路線圖 M5「還沒決定」中關於安裝檔名稱的那一條改為已決定，寫明新的格式和任務單 088。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要改設定檔的檔名規則（`{安裝資料夾名}.dew.json`）。
- 不要改 `dew-builder` 的命令列參數。
- 不要把程式名稱裡的空白換成其他字元。

## 審查時會特別看的地方

- 名稱和版本都是空的時候，結果是 `setup.exe`，不會出現 `-setup.exe` 或 `--setup.exe`。
- 不允許的字元先去掉、再去掉頭尾空白，順序不能反過來。

單子沒寫到、需要自行判斷的地方，要在回報中逐項列出。

### 審查

- Opus 看過 diff，並自己重跑四個自動檢查，全部通過。builder 的單元測試從 76 個增加到 78 個。
- 實作的模型順手把 `default_output_name` 上方的注釋改為新的格式，這是正確的修改。
- 路線圖由 Opus 改寫，並把 M5 標成完成。
- 討論過程中，使用者問過名稱中的空白要不要換成底線。Opus 查到 GitHub 的發布頁只保留英文字母、數字和 `@ - _ +`，其他字元會被換成 `.`，所以換成底線也處理不了中文名稱。使用者決定保留空白。
