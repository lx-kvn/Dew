---
name: experiments
description: 在 experiments 資料夾建立、修改或記錄技術驗證，量測速度和動畫，或以 ui_shots 產生安裝畫面的截圖時使用。
---

# 實驗和截圖

- 每個實驗一個資料夾 `experiments/NN-簡短名稱/`，裡面要有 `README.md`：日期、環境、怎麼跑、結果表格、發現、沒驗證到的部分。
- 量測結果、截圖放在該實驗的 `results/`；編譯產物不進 Git。
- 量「順不順」「多快開起來」一律用 release 版，不能用除錯版。

## 截圖

- 安裝畫面的截圖用 `cargo run --release --example ui_shots -p stub -- <輸出資料夾>` 產生，淺色和深色各一張。輸出資料夾放在 `../實驗/` 底下。
- 截圖不能拍到使用者的私人資訊，規則見 `CLAUDE.md` 的「實測守則」。
