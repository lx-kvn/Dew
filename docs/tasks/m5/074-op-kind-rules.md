# 074：每一種日誌項目的規則集中到一個地方

- 狀態：待做（依賴的單還沒做完，073 完成後由 Opus 補齊簽章和測試）
- 危險區：是
- 建議模型：Sonnet
- 審查：Opus 逐行審查，並在本機跑三個自動檢查
- 依賴：073
- 相關：ADR-0002、ADR-0013、任務單 052～054、059、CONTEXT.md 的「日誌項目」「入口」「本體」「還原報告」、M5 架構檢討的候選 01

## 要做什麼

`journal::Op` 是一個有標記的列舉，但每一種項目的規則散在十個以上的 `match` 裡。新增或修改一種項目，要改下列每一個地方：

| 位置 | 依種類決定的事 |
|---|---|
| `journal/mod.rs` 的 `Op::name`、`Op::check` | 日誌裡的名稱、欄位規則 |
| `journal/read.rs` 約第 203 行 | 手寫一次所有項目名稱的字串清單，與 serde 的標記和 `Op::name` 重複 |
| `roots.rs` 的 `check_op` | 允許的根 |
| `undo.rs` 的 `undo_one` | 怎麼還原 |
| `uninstall.rs` 的 `split` | 算入口還是本體 |
| `uninstall.rs` 約第 255 行、`files_to_check` | 改過的檔案要不要留下、正在使用檢查要問哪些檔案 |
| `ops/files.rs` 的 `Recorded::from_runs` | 升級時哪些檔案算已經裝過 |
| `install.rs` 的 `prior_shortcuts` | 上一版的捷徑在哪裡 |
| `install/finish.rs` 約第 106 行、`should_keep` | 升級收尾時要刪的備份、要改名保留的檔案 |
| `main.rs` 的 `left_over` | 留下的項目在畫面上怎麼寫 |

本張單的目標是讓上表中「依種類決定的事」盡量收在 `journal::Op` 本身（或緊鄰它的一個模組），其他地方只問 `Op`，不再自己 `match` 種類。初步的方向如下，073 完成後由 Opus 依當時的程式碼定案：

1. `journal/read.rs` 的字串清單改為由 `Op` 提供（例如 `Op::NAMES` 或直接嘗試以 serde 解析），新增種類時不用改 `read.rs`。
2. `Op` 提供「目標路徑」「備份路徑」「是不是入口」「改過要不要留下」這類問題的方法，`uninstall.rs`、`finish.rs`、`files.rs`、`install.rs` 改呼叫這些方法。
3. `undo.rs` 的 `delete_file`、`delete_empty_dir`、`final_path`、`mark_delete`、`Outcome`、`Why` 目前被 `install/finish.rs`、`self_delete.rs`、`ops/registry.rs` 借用，造成 `ops → undo → ops` 的循環。評估是否搬到 `ops` 底下一個不依賴 `undo` 的模組。
4. 搬檔案目前有三種寫法（`files::move_aside` 用 `fs::rename`、`undo::rename_into` 用檔案代號、`finish::rename_new` 用 `MoveFileExW`）。評估是否能統一。如果三者的差別是刻意的，在各自的注釋寫清楚理由，不要統一。
5. 測試的輔助函式（`undo/tests.rs`、`uninstall/tests.rs` 各有一份相同的 `backup_of`，`begin_info`／`next_run` 有三份，`undo/tests.rs` 的 `Setup` 把日誌放在安裝目錄、與正式程式不同）評估是否收成一份共用的測試輔助模組。這一項可以另外拆單。

## 要改的檔案、做完長什麼樣子、要跑的指令、測試

073 完成後補上。

## 不要做的事

- 依賴的單還沒做完之前不要開始做。
- 不要改變任何項目的還原行為。

## 結果

（實作完成後填寫）
