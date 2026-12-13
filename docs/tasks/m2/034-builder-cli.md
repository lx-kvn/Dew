# 034：打包命令列 `dew-builder`

- 狀態：完成（commit 見 README 總表）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus（最後由 Opus 用測試名稱實際裝拆一次）
- 依賴：033
- 相關：ADR-0010（命令列給自動化用）、ADR-0011、實驗 07 的 `cli`

## 要做什麼

`crates/builder` 加一個 `[[bin]]`，名稱 `dew-builder`。**不問問題**（給自動化用；互動式的留給畫面）。

```
dew-builder init  <來源資料夾> -o <設定檔> [--id <可讀 ID>] [--name …] [--publisher …] [--main …] [--icon <PNG>]
dew-builder build <設定檔> [--source <來源資料夾>] [--version <版本>] [-o <輸出 exe>] [--stub <空殼 exe>]
```

1. `init`：用 031 掃描、猜值；命令列給的蓋過猜的；可讀 ID 沒給就用 032 的建議值，建議不出來就失敗，訊息提示用 `--id`，舉 `com.你的名字.程式名` 當例子。設定檔已經存在 → 失敗，不覆蓋。寫完印出設定檔內容的摘要，最後一行提醒「把這個檔案跟程式碼放一起，可讀 ID 定了就不要改」。
2. `build`：讀設定檔；`--source` 蓋過設定檔裡的來源（新版通常換資料夾）；版本沒給就從主程式讀，讀不到就失敗、提示 `--version`；輸出沒給就用 031 的預設檔名，放在設定檔旁邊。進度印成一行一直更新（像實驗 07 的 `cli`），印出輸出路徑和大小。
3. 空殼從哪來：先用 `--stub`；沒給就找 `dew-builder.exe` 旁邊的 `stub.exe`；都沒有 → 失敗並說明。（空殼正式怎麼放進打包工具還沒決定，見路線圖「M2 還沒決定」；這裡先這樣，不要自己決定別的做法。）
4. 結束代碼：成功 0、使用錯誤 2、打包失敗 1。`--help` 印用法。
5. 刪掉 `crates/stub/examples/make_installer.rs` 和 `stub` 對 `builder` 的 dev-dependency；M1 任務單裡提到它的地方不用改（那是歷史紀錄），但在 `docs/tasks/README.md` 的「全部單子共用的規定」上方加一行：「`make_installer` 在 034 被 `dew-builder` 取代」。

## 要改的檔案（不在這裡的不要碰）

- `crates/builder/**`、`Cargo.lock`
- `crates/stub/examples/make_installer.rs`（刪）、`crates/stub/Cargo.toml`
- 紀錄：本單、`docs/tasks/README.md`、`docs/roadmap.md`（M2 第 2 步）

## 做完長什麼樣子

- 自動測試：用測試自己建的暫存資料夾跑 `init` → `build`，產出的 exe 用 `payload::open` 讀得回來、App ID 等於 `app_id_from(可讀 ID)`。
- 手動（Opus 跑）：`init ../實驗/測試資料/haze-0.2.0 --id com.dewtest.haze --name "DewTest Haze"`，再 `build`，用 `--install-to … --test-env …` 裝進暫存資料夾、用 `uninstall.exe --test-env …` 拆乾淨。同一個設定檔再 `build` 一次，App ID 一樣。
- 三個自動檢查都過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release -p builder -p stub
```

## 不要做的事

- 不做畫面、不做 G3 圓角（`round_icon` 是 true 時印一行「圓角還沒做，這次先不套」）。
- 不在命令列裡問問題。
- 不裝進真的 `%LOCALAPPDATA%`；手動測試一律 `--test-env`。

## 結果

程式在 `crates/builder/src/bin/dew-builder.rs`（自動成為 `dew-builder` 執行檔，沒有加參數解析套件，自己解析）。整合測試在 `crates/builder/tests/cli.rs`。

用法：

```
dew-builder init  <來源資料夾> -o <設定檔> [--id …] [--name …] [--publisher …] [--main …] [--icon <PNG>] [--folder …]
dew-builder build <設定檔> [--source …] [--version …] [-o <輸出 exe>] [--stub <空殼 exe>]
dew-builder --help
```

結束代碼：成功 0；使用錯誤 2（沒給子命令、不認得的子命令或選項、缺 `-o`、選項沒接值、選項重複、位置引數數量不對；會多印用法）；打包失敗 1（其他一切：設定檔已存在、找不到主程式、可讀 ID 不合格或建議不出來、讀不出版本、找不到空殼、`build` 本身失敗）。

判斷：

- `init` 的 `-o` 必填；可讀 ID 不合格或建議不出來算「失敗」（1）而不是使用錯誤，訊息提示 `--id com.你的名字.程式名`。建議值要有發行者才建議得出來（`com.{發行者}.{名稱}`），沒給 `--publisher` 通常就得給 `--id`。
- `--main` 要是來源裡的檔案（反斜線會轉成 `/`），否則失敗。猜不到主程式且沒給 `--main` 失敗。
- `init` 的圖示：有 `--icon` 存 PNG（轉絕對路徑），沒給就是 `from_main_exe`；`round_icon` 一律 `false`。
- `build` 的 `-o` 沒給時放設定檔所在資料夾；`--source` 蓋過設定檔的來源；`round_icon` 為 true 時印「圓角還沒做，這次先不套」。
- 空殼：`--stub`，否則 `dew-builder.exe` 旁邊的 `stub.exe`，都沒有就失敗並說明。
- 進度：輸出是終端機才畫一行（`\r` 更新百分比，結束後收掉）；不是終端機只印「打包 名稱 版本」和完成兩行。
- 刪 `crates/stub/examples/make_installer.rs`，同時拿掉 `stub` 的 `[[example]]` 與 `[dev-dependencies] builder`（stub 沒有別處用到 builder）；`Cargo.lock` 因此少一行。
- 沒碰 `docs/tasks/README.md`「make_installer 被取代」那行、路線圖、狀態與總表，留給 Opus。

測試（`tests/cli.rs`，空殼用測試程式自己）：`init` 再 `build` 產出的 exe 用 `payload::open` 讀得回來且 App ID 等於 `app_id_from(可讀 ID)`、同設定檔再 build 一次 App ID 一樣；`build` 沒給 `-o` 放在設定檔旁邊且 `--source` 可換；`init` 設定檔已存在失敗且不覆蓋；建議不出可讀 ID 失敗並提示 `--id`；找不到主程式失敗；讀不出版本提示 `--version`；找不到空殼失敗；使用錯誤結束代碼 2（五種情況）；`--help` 成功。

### Opus 審查和手動測試（2026-12-14）

小幫手的判斷都同意。手動測試用 release 版、測試名稱：

1. `dew-builder init ../實驗/測試資料/haze-0.2.0 -o haze.dew.json --id com.dewtest.haze --name "DewTest Haze"`：猜出主程式 `Haze.exe`，設定檔的 `source` 存成相對路徑 `../測試資料/haze-0.2.0`。
2. `dew-builder build haze.dew.json`（空殼放在 `dew-builder.exe` 旁邊）：版本自動讀出 `0.2.0`、圖示 PNG 20127 bytes、輸出 `DewTest Haze 0.2.0 安裝檔.exe` 5.7 MB，放在設定檔旁邊。
3. 用 `--install-to … --test-env …` 裝進暫存資料夾：成功。解除安裝資料夾和 `Uninstall` 底下的機碼名稱都是 `dd195fb3339c3fbd880646003e8e261a`，等於 032 寫死的 `com.dewtest.haze` 測試值。
4. `uninstall.exe --test-env … --no-ui` 拆：成功，程式的東西都清乾淨（剩測試環境的空資料夾、`Uninstall` 父機碼、交棒用的暫存 uninstall.exe，跟 030 一樣）。
5. 同一個設定檔再 `build` 一次：輸出跟第一次**位元組完全相同**，App ID 當然一樣。
6. 測試機碼和暫存資料夾都刪了。

**沒驗證**：終端機上那一行跑動的進度百分比。小幫手和 Opus 的指令都是把輸出導走的，沒有真的在終端機裡看過。
