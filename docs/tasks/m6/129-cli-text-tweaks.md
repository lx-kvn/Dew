# 129：依照第二次翻譯審查修改命令列的文字

- 狀態：完成（commit 訊息開頭為「fix(builder): 依照翻譯審查修改命令列的文字」）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：128
- 相關：任務單 128 的翻譯表

## 要做什麼

使用者提供了 Gemini 對命令列翻譯表的第二次審查。這張單只修改下表的文字，沒有列出的語言和項目都不變。程式的行為不變。

## 要改的檔案

- `crates/builder/src/bin/dew-builder/texts.rs`
- `crates/builder/tests/cli.rs`，只在測試的預期文字受影響時修改

## 修改的文字

| 項目 | 語言 | 新的文字 |
|---|---|---|
| `USE_HINT` | en | Run dew --help for usage information. |
| `H_INIT` | en | Create a configuration file from a source folder. Existing files aren't overwritten. |
| `H_MAIN` | en | Path to the main program, relative to the source folder |
| `H_ICON` | en | Icon in PNG format. Default: the main program's icon |
| `H_ROUND` | tw | 為圖示套用圓角 |
| `H_CONFLICT` | en | Alternative folder name if the install folder is already in use by another program |
| `H_CONFLICT` | ja | インストール先が別のプログラムで使用されている場合の代わりのフォルダー名 |
| `H_LOCK` | en | Don't allow changing the install scope during installation |
| `H_VERSION` | en | Version. Default: the main program's version |
| `H_BUILD_OUT` | en | Where to save the installer. Default: the folder containing the configuration file |
| `H_STUB` | tw | 用來替代內建 stub.exe 的檔案。一般不需要指定 |
| `H_STUB` | cn | 用于替代内置 stub.exe 的文件。一般无需指定 |
| `H_STUB` | en | Replacement for the built-in stub.exe. Usually not needed |
| `H_LANG` | en | Message language. Default: Windows display language |
| `H_EXIT_1` | en | Operation failed |
| `H_EXIT_2` | en | Invalid command or option |

## 沒有採用的建議

- `H_OPTIONS` 的英文保留小寫，因為它只用在用法的 `[options]`。
- 「All users of this PC」保留，和打包工具、安裝畫面一致。
- 中文的 `USE_ONE_SOURCE` 和 `USE_ONE_CONFIG` 保留。「請指定一個」已經包含沒有指定和指定太多的情況。
- `BUILDING` 的「…」保留，和打包工具一致。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p builder
```

## 不要做的事

- 不要修改 `docs/` 和其他程式。不要執行任何安裝檔、解除安裝程式或 `Dew.exe`。
- 不要讀寫登錄表，不要修改 PATH，不要觸發權限確認視窗。
- 不要 commit，也不要推送。
