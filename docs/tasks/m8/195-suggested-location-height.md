# 195：建議其他安裝位置的頁面使用一般的高度

- 狀態：完成，commit 是「fix(stub): 降低建議安裝位置頁面的高度」。使用者在 2026-12-30 試用之後確認
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus。畫面由使用者確認
- 依賴：194
- 相關：ADR-0023、ADR-0025、`ui-copy` skill、[Issue 14](https://github.com/lx-kvn/Dew/issues/14)

## 要做什麼

選擇的資料夾不能使用，而且有建議的位置時，頁面的說明有兩行，所以資訊區高 136。其他一般畫面都是 60。使用者試用之後指出這一頁太高，下方留有空白。這張單把原因寫進標題，說明只留下建議的位置，讓資訊區高 60。

## 要改的檔案

- `crates/stub/src/ui/texts.rs`
- `crates/stub/src/ui/view.rs`

其他檔案不要修改，`bar.rs` 也不需要修改。需要修改時停下來回報。

## 文字

`texts.rs` 刪除 `LOC_ROOT`，新增下列兩個標題。`LOC_SHARED` 保留給沒有建議位置的情況。

| 名稱 | tw | cn | en | ja |
|---|---|---|---|---|
| `TITLE_LOC_ROOT` | 無法安裝到磁碟機的最上層 | 无法安装到磁盘的根目录 | Can’t install at the top level of a drive | ドライブの最上位にはインストールできません |
| `TITLE_LOC_SHARED` | 無法安裝到他人可變更的資料夾 | 无法安装到他人可更改的文件夹 | Can’t install where others can make changes | ほかのユーザーが変更できるフォルダーです |

`LOC_SUGGEST` 的 en 改成「Use “{path}” instead.」。其他語言不修改。

## `App::location_info`

- `suggested` 是 `Some` 時，標題依原因決定。`DriveRoot` 使用 `TITLE_LOC_ROOT`，`Shared` 使用 `TITLE_LOC_SHARED`，其他原因使用 `TITLE_BAD_LOCATION`。說明在 `DriveRoot` 和 `Shared` 時只有 `LOC_SUGGEST` 一段。其他原因仍然是原因和 `LOC_SUGGEST` 兩段，目前不會發生這種組合。
- `suggested` 是 `None` 時，標題、說明和按鈕都不改變。
- 有背景圖時，先計算說明能和按鈕並排的寬度。它是 `layout.w - PAD * 2 - PATH_GAP - 整列按鈕的寬度`。按鈕的寬度使用 `button_width`，按鈕之間是 `bar::BUTTON_GAP`。`PATH_GAP` 目前是私有的，可以只為它在 `bar.rs` 加上 `pub`，這是 `bar.rs` 唯一允許的修改。
- 標題的寬度不超過這個寬度，而且扣掉句子其他部分之後留給路徑的寬度至少有 100 時，路徑使用這個寬度縮短，資訊區高 60。否則路徑使用原本的整個寬度，資訊區使用比較高的排法。
- 沒有背景圖時，路徑的寬度計算不改變，標題和說明使用上面的新內容。
- 按鈕要在計算路徑之前建立。

## 測試

- 修改 `每一種原因的頁面和按鈕`，標題依上面的規則檢查。
- 新增 `建議位置的頁面高度和其他頁面相同`。zh-TW 和 zh-CN、五種比例、`DriveRoot` 和 `Shared`、建議的位置是 `D:\\Program Files\\Haze` 和 `LONG_PATH`，有背景圖的 `info_bar(i).height` 都是 60。說明包含完整的 `D:\\Program Files\\Haze`。
- 在同一個測試中，en 和 ja 只確認 `check_info` 通過。高度不是 60 的語言、比例和原因寫在回報中。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p stub -- --test-threads=1 ui::
```

## 不要做的事

不要 commit，不要修改文件，不要開啟視窗，不要新增 `#[allow]` 或相依套件。單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。

## 結果

- 其他 crate 的測試全部通過。stub 的 1110 個測試中，1108 個在完整執行時通過。`install::desktop::tests` 有兩個測試失敗，原因是測試呼叫的 `icacls` 以 -1 結束，而且沒有輸出。當時電腦同時在編譯和產生截圖。這一組的 27 個測試單獨重新執行三次都通過。`icacls` 結束的原因還沒有查到。
- zh-TW 和 zh-CN 在五種比例都是 60。
- en 在 480×640 的兩種原因和 540×540 的 `Shared` 是 118。ja 在 540×540 和 480×640 的兩種原因都是 118。原因是標題和按鈕不能並排。

## 審查重點

- 沒有建議位置的頁面和其他頁面沒有改變。
- 路徑縮短之後仍然看得到磁碟機和最後的資料夾名稱。
