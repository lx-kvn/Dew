# 034：打包命令列 `dew-builder`

- 狀態：待做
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
