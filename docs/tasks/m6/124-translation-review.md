# 124：依照翻譯審查修改文字

- 狀態：進行中
- 危險區：否。只改翻譯表的文字
- 建議模型：DeepSeek V4.1 Flash
- 審查：Opus＋使用者看截圖
- 依賴：117、121、122、123
- 相關：任務單 120 的「要由使用者決定的事」

## 要做什麼

使用者在 2026-12-25 請 Gemini 審查四種語言的翻譯，並決定採用下列修改。繁體中文不變。依照下面的文字逐字修改，不要改寫，也不要修改沒有列出的項目和語言。

## 要改的檔案

- `crates/stub/src/ui/texts.rs`
- `crates/packager/src/texts.rs`
- 測試裡如果寫死了舊的文字，只把預期值改成新的文字，並在回報中列出

## 1. `crates/stub/src/ui/texts.rs`

| 項目 | 語言 | 新的文字 |
|---|---|---|
| `SCOPE_OPTION` | ja | この PC のすべてのユーザー用にインストール |
| `MSG_KEPT_INSTALL` | ja | 次のファイルはインストール後に変更されていたため、名前を変更して残しました: |
| `MSG_TEMP_LEFT_KEPT` | ja | 一部の一時ファイルを削除できませんでした。次回セットアップを実行したときに再試行します。次のファイルはインストール後に変更されていたため、名前を変更して残しました: |
| `MSG_BLOCKED` | ja | ファイルに書き込めませんでした。ウイルス対策ソフト、または別のプログラムがブロックしている可能性があります。すべての変更を元に戻しました。 |
| `MSG_UNINSTALL_INTERRUPTED` | ja | アンインストールが中断されました。残りの項目を削除するには、もう一度アンインストールしてください。 |
| `MSG_LOCKED_MACHINE` | ja | 「{n}」は現在のユーザー用にインストール済みです。このバージョンは、この PC のすべてのユーザー専用です。現在のバージョンをアンインストールしてから、もう一度インストールしてください。 |
| `MSG_LOCKED_USER` | ja | 「{n}」はすべてのユーザー用にインストール済みです。このバージョンは、現在のユーザー専用です。現在のバージョンをアンインストールしてから、もう一度インストールしてください。 |
| `MSG_BOTH` | cn | 已安装两个“{n}”，分别供当前用户和此电脑的所有用户使用。请先卸载其中一个，然后再次安装。 |
| `MSG_BOTH` | en | Two copies of “{n}” are installed: one for the current user and one for all users of this PC. Uninstall one of them, and then install again. |
| `MSG_BOTH` | ja | 只把「このPCの」改成「この PC の」，其他文字不變 |

## 2. `crates/packager/src/texts.rs`

| 項目 | 語言 | 新的文字 |
|---|---|---|
| `SCOPE_MACHINE` | ja | この PC のすべてのユーザー用にインストール |
| `SCOPE_CHANGE` | en | Allow changing the install scope during installation |
| `DROP_REJECTED` | en | Drag a folder or a .dew.json configuration file here. |
| `CONFLICT_HINT` | ja | インストール先のフォルダーが別のプログラムのものである場合に使用します。\n未入力の場合は「{p}」を使用します。 |
| `ID_ERR_CHAR` | en | The app ID can’t contain “{c}”. Use only English letters, numbers, periods, and hyphens. |
| `ERR_READ_SOURCE` | ja | 元のフォルダー内の「{p}」を読み込めませんでした。 |
| `ERR_LINK` | ja | 只把開頭的「元のフォルダーの」改成「元のフォルダー内の」，其他文字不變 |
| `ERR_EXTRACT_ICON` | en | The icon couldn’t be extracted from the app. |
| `ERR_TOO_LARGE` | en | The total size of the files in the source folder is too large. |
| `ERR_TOO_LARGE` | ja | 元のフォルダーにあるファイルの合計サイズが大きすぎます。 |
| `CFG_FORMAT` | ja | 設定ファイルの形式バージョンが正しくありません。 |
| `CFG_ID` | ja | 設定ファイル内のアプリ ID が正しくありません。 |
| `CFG_FOLDER` | ja | 設定ファイル内のインストール先フォルダー名が正しくありません。 |
| `CFG_CONFLICT` | ja | 設定ファイル内の代わりのフォルダー名が正しくありません。 |
| `TYPE_JSON` | ja | すべての JSON ファイル (*.json) |

`CONFLICT_HINT` 的 `\n` 是字串中的換行符號，寫法和現在的文字相同。英文的引號和撇號使用彎的符號（“ ” ’），和現在的文字相同。

## 決定不採用的建議

- 「残しました」不改成「保持しました」。原文通順，而且 `MSG_UNINSTALL_KEPT` 的建議句連續使用兩次「ため」。
- `ERR_UNINSTALL_RECORD` 的日文維持主動句。這句話說明程式為了避免損壞檔案而沒有變更任何項目。
- 英文的「Uninstallation」不改成「Uninstall」，和「Installation」的用法一致。
- `USE_EXE_ICON`、`EXE_NO_ICON` 和 `ERR_EXTRACT_ICON` 不把「App」改成「主程式」。日文按鈕的寬度放不下，而且三句現在的用詞一致。
- `WELCOME_DROP_HINT` 和 `VERSION_NOT_COMPARABLE` 不加長，因為顯示的位置有限。
- `ID_HINT_EMPTY` 不調整順序。

## 測試

不用新增測試。現有的測試會檢查翻譯表的格式，以及文字是否放得進欄位。任何文字放不下時，停下來回報是哪一句和量到的寬度，不要自行縮短文字，也不要修改版面或測試的限制。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
python -X utf8 ../實驗/多語系截圖/fulltest.py
```

## 不要做的事

- 不要執行任何安裝檔、解除安裝程式或打包工具，不要觸發權限確認視窗，不要使用 `runas` 或 `--cleanup`。
- 不要讀寫 `HKLM` 和 `Program Files`。
- 不要修改 `docs/`，由 Opus 處理。
- 不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。
