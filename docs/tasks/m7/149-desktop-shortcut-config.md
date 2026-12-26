# 149：負載、設定檔和命令列新增 `desktop_shortcut`

- 狀態：完成（`feat(builder): 設定檔和命令列新增 `desktop_shortcut``）
- 危險區：否。不修改 `pe.rs` 和 `read.rs`，也不建立捷徑
- 建議模型：DeepSeek
- 審查：Opus
- 依賴：無
- 相關：ADR-0020 第 7 節、[Issue 1](https://github.com/lx-kvn/Dew/issues/1)

## 要做什麼

打包的人可以選擇是否建立桌面捷徑。這張單只加入這個設定，並把它寫進設定檔和負載。安裝檔還不會讀取它，所以安裝的行為不變。

## 要改的檔案

- `crates/payload/src/manifest.rs`、`crates/payload/src/tests.rs`
- `crates/builder/src/` 的 `config.rs`、`config/tests.rs`、`lib.rs`、`tests.rs`、`id.rs`（只補欄位）
- `crates/builder/src/bin/dew-builder/` 的 `main.rs`、`help.rs`、`texts.rs`，以及 `crates/builder/tests/cli.rs`
- `crates/packager/src/form.rs`，以及因為多了欄位而無法編譯的 `make.rs`、`view.rs`
- `crates/stub/` 底下因為多了欄位而無法編譯的地方，只補上 `desktop_shortcut: false`

## 1. 欄位

下列結構都新增 `pub desktop_shortcut: bool`，放在 `path_exe` 後面。`FileRepr` 的欄位不加 `pub`。

| 結構 | JSON |
|---|---|
| `payload::Manifest` | `desktop_shortcut`，使用 `#[serde(default, skip_serializing_if = "is_false")]` |
| `builder::BuildConfig` 和 `FileRepr` | 相同。`FileRepr` 才有 serde 屬性 |
| `builder::Plan` | 不寫成 JSON |

- 兩個檔案都已經有 `is_false`，直接使用。
- 省略時是 `false`，`false` 時不寫出。值不是布林值時，讀取失敗，由 serde 現有的錯誤處理。
- 負載和設定檔的格式版本都不變，也不需要新的檢查。
- `load`、`save`、`to_plan` 和 `build` 都要傳遞這個值。

## 2. 命令列

- `init` 新增旗標 `--desktop-shortcut`，以 `take_flag` 取得，做法和 `--round-icon` 相同。
- 成功的輸出在 `K_PATH_EXE` 後面顯示 `K_DESKTOP`，值是現有的 `V_ON`。`false` 時不顯示。
- 說明裡的 `--desktop-shortcut` 放在 `--path-exe <PATH>` 後面。`main.rs` 開頭的用法注釋也要更新。

命令列的 `texts.rs` 新增下列項目：

| 項目 | tw | cn | en | ja |
|---|---|---|---|---|
| `K_DESKTOP` | 桌面捷徑 | 桌面快捷方式 | Desktop shortcut | デスクトップのショートカット |
| `H_DESKTOP` | 安裝時建立桌面捷徑 | 安装时创建桌面快捷方式 | Create a desktop shortcut during installation | インストール時にデスクトップのショートカットを作成 |

## 3. 打包工具

`Form` 新增私有欄位 `desktop_shortcut: bool`，這張單不顯示在畫面上。

- 開啟設定檔時保留它的值，製作時寫回設定檔和負載。
- 沒有設定檔時是 `false`。

## 測試

- `payload`：`true` 來回相同；省略時是 `false`；`false` 時 JSON 不含 `desktop_shortcut` 這個字；值是字串 `"yes"` 時讀取失敗。
- `builder` 設定檔：`true` 存檔後讀回相同；舊的設定檔讀出 `false`；`false` 存檔後不含這個字；`to_plan` 傳遞 `true`。
- `builder` 打包：`Plan` 的 `true` 寫進負載，以 `payload::open` 讀回確認。
- 命令列：`init --desktop-shortcut` 的設定檔是 `true`，輸出含有 `K_DESKTOP`，`build` 後的負載也是 `true`；沒有旗標時設定檔和輸出都不含它；`--help` 含有 `--desktop-shortcut`。
- `packager`：開啟值為 `true` 的設定檔，再產生設定檔，值不變；沒有設定檔時是 `false`。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
```

## 審查時會特別檢查的地方

- 沒有使用這個設定時，負載和設定檔的內容和修改前逐位元組相同。
- 所有建立這些結構的地方都明確寫出這個欄位，沒有遺漏傳遞。

## 不要做的事

- 不要執行任何安裝檔、解除安裝程式或 `Dew.exe`。
- 不要讀寫登錄表、桌面和「開始」功能表。
- 不要加入新的套件。不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。
- 不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
