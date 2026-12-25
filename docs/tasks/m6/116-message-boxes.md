# 116：系統訊息框的文字翻譯，並開始使用系統的語言

- 狀態：完成（commit 訊息開頭為「feat(stub): 安裝檔跟隨系統的顯示語言」）
- 危險區：否。修改 `main.rs` 的錯誤訊息和傳給畫面的語言，不修改寫入檔案或登錄表的程式
- 建議模型：Sonnet
- 審查：Opus
- 依賴：114、115
- 相關：路線圖「多語系」、任務單 110

## 要做什麼

### 1. 決定語言

- 安裝檔和解除安裝程式使用 `Lang::system()`。解除安裝時重新讀取，不記錄安裝時的語言。
- `Args` 新增 `lang: Option<Lang>`，對應參數 `--lang <zh-TW|zh-CN|en|ja>`。它只能和 `--test-env` 一起使用，沒有 `--test-env` 時和其他測試參數一樣視為錯誤。重複出現、沒有值或值不正確時回傳錯誤。`pass_down` 要把它傳給暫存那份解除安裝程式。檔案開頭的參數說明也要更新。
- 任務單 110 規定有系統管理員權限時不接受測試用的參數。`--lang` 要加入同一項檢查。
- 寫檔程式（`--worker`）不接受 `--lang`，因為它不顯示任何文字。`worker_test` 不傳遞這個參數。
- 新增 `fn ui_lang(test: Option<&Args>) -> Lang`，有指定時使用指定的語言，否則使用系統的語言。三個建立 `Screen` 的地方和所有訊息框都使用它，並移除 113 留下的 `Lang::ZhTw`。

### 2. 訊息框

`ui/texts.rs` 新增下列項目，`ui/mod.rs` 把 `texts` 改為公開，讓 `main.rs` 使用。

| 名稱 | 繁中 | 簡中 | 英文 | 日文 |
|---|---|---|---|---|
| `ERR_SYSTEM_FOLDERS` | 無法取得系統資料夾。 | 无法获取系统文件夹。 | The system folders couldn’t be found. | システム フォルダーを取得できませんでした。 |
| `ERR_NO_PAYLOAD` | 此安裝檔不含要安裝的內容。請重新下載。 | 此安装包不包含要安装的内容。请重新下载。 | This installer contains nothing to install. Download it again. | このインストーラーにはインストールする内容が含まれていません。もう一度ダウンロードしてください。 |
| `ERR_PAYLOAD` | 安裝檔已損毀或不完整。請重新下載。 | 安装包已损坏或不完整。请重新下载。 | This installer is damaged or incomplete. Download it again. | このインストーラーは破損しているか、不完全です。もう一度ダウンロードしてください。 |
| `ERR_PENDING` | 無法讀取上次安裝的紀錄。為避免損壞檔案，已停止安裝。 | 无法读取上次安装的记录。为避免损坏文件，安装已停止。 | The record of the previous installation couldn’t be read. Installation was stopped to avoid damaging files. | 前回のインストールの記録を読み込めませんでした。ファイルの破損を防ぐため、インストールを中止しました。 |
| `ERR_ROOTS` | 無法使用預設的安裝位置。 | 无法使用默认的安装位置。 | The default install location can’t be used. | 既定のインストール先を使用できません。 |
| `ERR_START` | 無法開始安裝。 | 无法开始安装。 | Installation couldn’t be started. | インストールを開始できませんでした。 |
| `ERR_OPEN_INSTALL` | 無法開啟安裝畫面。 | 无法打开安装窗口。 | The installation window couldn’t be opened. | インストール画面を開けませんでした。 |
| `ERR_UNINSTALL_START` | 無法開始解除安裝。未變更任何項目。 | 无法开始卸载。未更改任何项目。 | Uninstallation couldn’t be started. Nothing was changed. | アンインストールを開始できませんでした。何も変更されていません。 |
| `ERR_UNINSTALL_RECORD` | 無法讀取解除安裝紀錄。為避免損壞檔案，未變更任何項目。 | 无法读取卸载记录。为避免损坏文件，未更改任何项目。 | The uninstallation record couldn’t be read. To avoid damaging files, nothing was changed. | アンインストールの記録を読み込めませんでした。ファイルの破損を防ぐため、何も変更していません。 |
| `ERR_OPEN_UNINSTALL` | 無法開啟解除安裝畫面。未變更任何項目。 | 无法打开卸载窗口。未更改任何项目。 | The uninstallation window couldn’t be opened. Nothing was changed. | アンインストール画面を開けませんでした。何も変更されていません。 |
| `NAME_UNKNOWN` | 此程式 | 此程序 | This program | このプログラム |

- `show_error` 改為 `fn show_error(lang: Lang, text: Text, code: Option<u32>)`。有錯誤碼時，在文字後面空一行，顯示 `(0x80070005)` 這種格式。
- 新增 `fn error_code(e: &(dyn std::error::Error + 'static)) -> Option<u32>`，沿著 `source()` 找到第一個有 Windows 錯誤碼的 `io::Error`，轉成 `0x8007xxxx`。原始值已經是負數時直接使用它的位元，不再加上 `0x80070000`。找不到時回傳 `None`。
- `check_error_text` 改為回傳 `Text`，五種情況和現在相同。
- 訊息框不再附上錯誤的原文。每一個地方都要先以 `say` 寫入原文，再顯示訊息框。目前沒有寫入的地方要補上。
- `run_copy` 的 `refuse` 和 `run_hand_off` 的失敗都使用 `ERR_UNINSTALL_START`。`refuse` 的原因是文字，所以沒有錯誤碼。
- 讀不到程式名稱時的「這個程式」改用 `NAME_UNKNOWN`。

### 3. 不翻譯的內容

log、參數錯誤和 `dew-builder` 的輸出維持中文，因為這些文字不會顯示給安裝的人。

## 要改的檔案

- `crates/stub/src/main.rs`
- `crates/stub/src/ui/texts.rs`、`ui/mod.rs`
- `crates/stub/tests/` 中因為參數或文字改變而需要修改的測試

## 測試

| 測試 | 內容 |
|---|---|
| `語言參數_四種值` | 和 `--test-env` 一起使用時，四種值都正確 |
| `語言參數_不正確時拒絕` | 不認得的值、沒有值、重複出現、沒有 `--test-env` |
| `語言參數_傳給暫存那份` | `pass_down` 的結果經過 `parse` 之後語言相同 |
| `語言參數_寫檔程式不接受` | `--worker` 的參數中有 `--lang` 時回傳錯誤 |
| `有權限時不接受語言參數` | 和任務單 110 的測試使用相同的做法 |
| `錯誤碼_找到最裡面的系統錯誤` | 包在 `InstallError` 裡的 `io::Error::from_raw_os_error(5)` 是 `0x80070005`，沒有系統錯誤時是 `None` |
| `檢查失敗的說明_每一種` | `check_error_text` 的五種情況 |

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1
```

## 審查重點

- 正式執行時不能以任何參數改變語言。
- `machine_env`、`run_copy` 和 `run_hand_off` 的執行順序與結束碼都沒有改變。
- `main.rs` 顯示給使用者的文字中沒有留下中文字串。

## 不要做的事

- 不要修改 `install.rs`、`uninstall.rs`、`undo.rs`、`self_delete.rs`、`journal/` 和 `ops/`。
- 不要執行安裝檔或解除安裝程式，不要使用 runas，不要使用 `--cleanup`，不要寫入 HKLM 和 Program Files。整合測試由 `cargo test` 執行，不受這項限制。
- 不要 commit，也不要推送。
- 單子沒有寫到而需要自行判斷的地方，在回報中逐項列出。

## 結果

`main.rs` 建立 `Screen` 的地方是兩處，單子寫成三處。開不了畫面時也顯示錯誤碼。完整測試列出 902 個，901 個通過，1 個略過。訊息框的外觀沒有實際看過。
