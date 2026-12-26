# 160：新的設定預設建立桌面捷徑

- 狀態：完成（commit `feat(builder): 新的設定預設建立桌面捷徑`）
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus
- 依賴：152
- 相關：ADR-0020 第 1 節和第 7 節、[Issue 1](https://github.com/lx-kvn/Dew/issues/1)

## 要做什麼

在打包工具或以命令列的 `init` 建立新的設定時，`desktop_shortcut` 預設為 `true`。現有的設定檔沒有這個欄位時仍然是 `false`。

## 要改的檔案

- `crates/packager/src/form.rs`
- `crates/packager/src/view.rs`，只修改 `finish_loading` 的 `adv_open` 和相關測試
- `crates/builder/src/bin/dew-builder/main.rs`、`help.rs`、`texts.rs`
- `crates/builder/tests/cli.rs`

不要修改 `crates/builder/src/config.rs`、`crates/payload`、`crates/stub` 和 `docs/`。

## 1. 打包工具

- `Form::new` 沒有設定檔時，`desktop_shortcut` 是 `true`。有設定檔時使用設定檔的值。
- `finish_loading` 決定「進階」是否展開的條件移除 `c.desktop_shortcut`。這個值現在通常是 `true`，保留條件會讓每一個設定檔都展開。其他條件不變。
- 開關的初始位置依照表單的值設定，不播放動畫。這部分的程式已經正確，不需要修改。

## 2. 命令列

- `init` 移除 `--desktop-shortcut`，新增 `--no-desktop-shortcut`。沒有指定時是 `true`，指定時是 `false`。`--desktop-shortcut` 還沒有發布過，不需要保留，使用時顯示現有的「不認得的選項」錯誤。
- `help.rs` 和 `main.rs` 開頭的說明改成新的選項。
- `texts.rs` 的 `H_DESKTOP` 改成下列文字：

| 語言 | 文字 |
|---|---|
| tw | 安裝時不建立桌面捷徑 |
| cn | 安装时不创建桌面快捷方式 |
| en | Do not create a desktop shortcut during installation |
| ja | インストール時にデスクトップのショートカットを作成しない |

- `init` 成功時的輸出維持現在的規則，只有開啟時顯示「桌面捷徑：開啟」。

## 測試

`form.rs`：

- 沒有設定檔時，`desktop_shortcut()` 是 `true`，`build_config` 的結果也是 `true`。
- 設定檔的值是 `false` 時維持 `false`，是 `true` 時維持 `true`。
- 修改「切換桌面捷徑」和「讀設定檔再存回保留桌面捷徑的設定」等受影響的測試。測試的目的不變，只修改初始值。

`view.rs`：

- 設定檔只有 `desktop_shortcut` 是 `true`，其他都是預設值時，「進階」是收起的。
- 其他展開條件的測試仍然通過。

`cli.rs`：

- 沒有指定選項時，設定檔含有 `"desktop_shortcut": true`，輸出含有「桌面捷徑：開啟」，製作出的負載是 `true`。
- 指定 `--no-desktop-shortcut` 時，設定檔不含 `desktop_shortcut`，輸出不含「桌面捷徑」。
- 指定 `--desktop-shortcut` 時，結果和其他不認得的選項相同，沒有建立設定檔。
- 說明文字含有 `--no-desktop-shortcut`。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
```

## 審查時會特別檢查的地方

- 沒有這個欄位的舊設定檔，讀取和再次儲存之後都不會變成 `true`。
- 沒有為了通過測試而刪除既有的檢查。

## 不要做的事

- 不要改變設定檔或負載的格式。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。
