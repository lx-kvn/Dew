# 130：負載、設定檔和命令列新增 `path_exe`

- 狀態：完成（commit 訊息開頭為「feat(builder): 設定加進 PATH 的執行檔」）
- 危險區：否。不修改 `pe.rs` 和 `read.rs`，也不寫入登錄表
- 建議模型：Sonnet
- 審查：Opus
- 依賴：128
- 相關：ADR-0017 第 3、6 節，`CONTEXT.md` 的「PATH 項目」

## 要做什麼

打包的人可以選擇一個執行檔，讓安裝檔把它所在的資料夾加進 PATH。這張單只加入這個設定，並把它寫進設定檔和負載。安裝檔還不會讀取它，所以安裝的行為不變。

## 要改的檔案

- `crates/payload/src/manifest.rs`、`crates/payload/src/lib.rs`（只在需要公開函式時）、`crates/payload/src/tests.rs`
- `crates/builder/src/` 的 `config.rs`、`config/tests.rs`、`lib.rs`、`error.rs`、`messages.rs`、`texts.rs`、`tests.rs`、`id.rs`（只補欄位）
- `crates/builder/src/bin/dew-builder/` 的三個檔案、`crates/builder/tests/cli.rs`
- `crates/packager/src/form.rs`，以及因為多了欄位而無法編譯的 `make.rs`、`view.rs`
- `crates/stub/` 底下因為多了欄位而無法編譯的地方，只補上 `path_exe: None`

## 1. 欄位

三個結構都新增 `pub path_exe: Option<String>`，放在 `main_exe` 後面。

| 結構 | JSON |
|---|---|
| `payload::Manifest` | `path_exe`，省略時是 `None`，`None` 時不寫出 |
| `builder::BuildConfig` 和 `FileRepr` | 相同 |
| `builder::Plan` | 不寫成 JSON |

值是以 `/` 分隔、相對於來源資料夾的路徑，格式和 `main_exe` 相同。可以和 `main_exe` 是同一個檔案。`None` 代表不加進 PATH。負載和設定檔的格式版本都不變。

## 2. 檢查

`payload` 新增公開函式：

```rust
/// 資料夾路徑含有這些字元時，無法安全地加進 PATH（ADR-0017）。
pub fn path_dir_is_safe(dir: &str) -> bool   // 不含 ';'、'%'、'"' 時是 true
```

`Manifest::validate` 在 `path_exe` 有值時檢查下列條件，任何一項不符都是 `ManifestInvalid`。

1. 它出現在 `files` 裡，比對方式和 `main_exe` 相同。
2. 副檔名是 `.exe`，不分大小寫。
3. 它的資料夾部分、`folder_name` 和 `conflict_folder_name`（有值時）都通過 `path_dir_is_safe`。檔名部分不檢查這些字元。

`path_exe` 是 `None` 時，`folder_name` 的規則和目前相同，含有 `;` 或 `%` 仍然可以使用。

`BuildConfig` 在 `load`、`save` 和 `to_plan` 檢查上面的第 2、3 項，不檢查檔案是否存在。失敗時是新的 `ConfigError::BadPathExe(String)`，內容是 `path_exe` 的值。`path_exe` 是空字串時也是這個錯誤。

`builder::build` 在 `scan` 之後立刻檢查 `path_exe` 是否在檔案清單裡。不在時是新的 `BuildError::PathExeNotFound { path: String }`，而且不建立任何檔案。

## 3. 文字

`crates/builder/src/texts.rs`，英文使用彎引號，和這個檔案的其他項目相同：

| 項目 | tw | cn | en | ja |
|---|---|---|---|---|
| `ERR_PATH_EXE` | 來源資料夾中找不到要加入 PATH 的執行檔「{p}」。 | 源文件夹中找不到要添加到 PATH 的可执行文件“{p}”。 | The executable to add to PATH, “{p}”, wasn’t found in the source folder. | PATH に追加する実行ファイル「{p}」がソースフォルダー内に見つかりません。 |
| `CFG_PATH_EXE` | 無法將「{p}」所在的資料夾加入 PATH。請選擇 .exe 檔案，並確認資料夾名稱不包含「;」和「%」。 | 无法将“{p}”所在的文件夹添加到 PATH。请选择 .exe 文件，并确认文件夹名称不包含“;”和“%”。 | The folder containing “{p}” can’t be added to PATH. Choose an .exe file, and make sure the folder names don’t contain “;” or “%”. | 「{p}」があるフォルダーを PATH に追加できません。.exe ファイルを選択し、フォルダー名に「;」や「%」が含まれていないことを確認してください。 |

`{p}` 是 `path_exe` 完整的相對路徑，不使用 `last_part`。`build_details` 和 `config_details` 對這兩種錯誤都回傳 `None`。兩個 `Display` 各寫一句中文說明。

命令列的 `texts.rs`，英文只能使用 ASCII：

| 項目 | tw | cn | en | ja |
|---|---|---|---|---|
| `K_PATH_EXE` | 加入 PATH 的執行檔 | 添加到 PATH 的可执行文件 | Executable added to PATH | PATH に追加する実行ファイル |
| `H_PATH_EXE` | 將此執行檔所在的資料夾加入 PATH。以相對於來源資料夾的路徑指定 | 将此可执行文件所在的文件夹添加到 PATH。使用相对于源文件夹的路径指定 | Add the folder containing this executable to PATH. Specify a path relative to the source folder | この実行ファイルがあるフォルダーを PATH に追加。ソースフォルダーからの相対パスで指定 |

## 4. 命令列

- `init` 新增 `--path-exe <PATH>`。`\` 換成 `/`，做法和 `--main` 相同。重複指定或沒有值時的處理也和其他選項相同。
- 檔案不在來源資料夾時，顯示 `ERR_PATH_EXE`，結束代碼是 1，不寫出設定檔。可以直接建立 `BuildError::PathExeNotFound` 並交給 `build_failure`。
- 欄位 `K_PATH_EXE` 顯示在 `K_MAIN` 後面。沒有指定時不顯示。
- 說明裡的 `--path-exe <PATH>` 放在 `--main <PATH>` 後面。

## 5. 打包工具

`Form` 新增 `path_exe: Option<String>`，這張單不顯示在畫面上。

- 開啟設定檔時保留它的值，製作時寫回設定檔和負載。這樣用打包工具開啟命令列建立的設定檔時，設定不會遺失。
- 選擇新的來源資料夾、沒有設定檔時是 `None`。
- 以設定檔開啟，但是來源資料夾中沒有這個檔案時，保留原本的值，製作時由 `builder` 顯示錯誤。

## 測試

- `payload`：`path_exe` 來回相同；省略時是 `None`；`None` 時 JSON 不含這個字；不在 `files` 裡、不是 `.exe`、子資料夾含有 `;` 或 `%`、`folder_name` 含有 `%`、`conflict_folder_name` 含有 `;` 都失敗；檔名含有 `%` 而資料夾沒有時成功；`path_exe` 是 `None` 而 `folder_name` 含有 `%` 時成功。
- `builder` 設定檔：來回相同；舊的設定檔讀出 `None`；`BadPathExe` 的每一種情況，`load`、`save`、`to_plan` 各至少一個；`save` 失敗時不留下檔案，也不改變原本的檔案。
- `builder` 打包：`path_exe` 寫進負載；檔案不存在時失敗，而且沒有輸出檔和暫存檔。
- 訊息：兩種錯誤加進現有的逐項測試。
- 命令列：`init` 加上 `--path-exe tools\cli.exe` 後，設定檔的值是 `tools/cli.exe`，輸出含有欄位，`build` 後負載也有；檔案不存在時結束代碼是 1 而且沒有設定檔；沒有指定時設定檔不含 `path_exe`。
- `packager`：開啟有 `path_exe` 的設定檔，再產生設定檔，值不變。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p payload -p builder -p packager
```

## 審查時會特別檢查的地方

- 沒有使用這個設定時，負載和設定檔的內容和修改前逐位元組相同。
- 所有建立 `Manifest` 的地方都明確寫出這個欄位，沒有遺漏傳遞。

## 不要做的事

- 不要執行任何安裝檔、解除安裝程式或 `Dew.exe`，不要觸發權限確認視窗，不要使用 `runas` 或 `--cleanup`。
- 不要讀寫登錄表和 `Program Files`，不要修改 PATH。
- 不要加入新的套件。不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。
- 不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
