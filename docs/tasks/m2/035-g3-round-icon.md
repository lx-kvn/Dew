# 035：打包時把圖示套上 Apple 的 G3 圓角

- 狀態：完成（commit 見 README 總表）
- 危險區：否
- 建議模型：Opus（要把實驗 08 的形狀和切圖搬進正式程式，曲線資料抄錯不容易看出來）
- 審查：Opus 自己看
- 依賴：033、034
- 相關：實驗 08（`experiments/08-g3-corners/`）、CONTEXT.md 的「G3 圓角」「打包設定檔」

## 要做什麼

設定檔的 `round_icon` 是 `true` 時，打包把圖示（自己放的 PNG 或從主程式挖的）切成 Apple 範本的圓角方形，再放進清單。做法照實驗 08：

1. 形狀用 `../素材/App Icon 範本/App Icon 曲線範本.svg` 的路徑，**抄成程式裡的常數**，不在執行時讀 SVG。每段三次貝茲曲線切 24 份變多邊形。
2. 輸出固定 256×256（安裝清單放的就是 256）。形狀照範本留白：放在 `[23, 233]`（840／1024 × 256，四邊留 92／1024）。
3. 圖示縮放到填滿形狀的正方形；不是正方形的圖取中間的正方形。用雙線性、預乘透明度取樣。
4. 每個像素切 16 條掃描線算覆蓋率，邊緣平滑。形狀外面全透明。
5. PNG 用 WIC 解碼、編碼（`icon.rs` 已經有編碼）。
6. 命令列 `init` 加 `--round-icon` 開關（預設不開）；`build` 拿掉「圓角還沒做」那行，圖示那行加註「套了圓角」。

## 要改的檔案（不在這裡的不要碰）

- `crates/builder/src/round.rs`（新）、`crates/builder/src/round/tests.rs`（新）
- `crates/builder/src/icon.rs`：抽出 PNG 編碼，加解碼
- `crates/builder/src/lib.rs`：`Plan` 加 `round_icon`，`build` 套圓角
- `crates/builder/src/error.rs`：加「套圓角失敗」
- `crates/builder/src/config.rs`：`to_plan` 帶 `round_icon`，拿掉「先只存、不處理」的註解
- `crates/builder/src/tests.rs`、`crates/builder/src/bin/dew-builder.rs`、`crates/builder/tests/cli.rs`
- 紀錄：本單、`docs/tasks/README.md`、`docs/roadmap.md`、`CONTEXT.md`

## 做完長什麼樣子（可以檢查的條件）

- 形狀多邊形的範圍是 0～1（誤差 0.001 內），而且上下、左右對稱。
- 一張全不透明的方形圖套圓角後：256×256、四個角落像素全透明、正中央不透明、形狀外（例如 (10, 128)）透明、邊上中間 (24, 128) 不透明；左右翻、上下翻透明度都一樣。
- 寬高不同的圖也能套，輸出還是 256×256。
- `build` 用 `round_icon: true` 加一張 PNG：清單裡的圖示是 256×256、角落透明。PNG 讀不懂時回「套圓角失敗」，不留輸出檔。
- `round_icon: false` 時清單裡的 PNG 跟原本完全一樣（不重新編碼）。
- 手動：用 `--round-icon` 打包一支測試名稱的安裝檔，打開安裝畫面看圖示是圓角。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## 不要做的事

- 不加陰影（還沒決定要不要，路線圖記著）。
- 不改空殼、不改負載格式。
- 不在執行時讀 SVG 檔。

## 結果（2026-12-14，Opus）

- 照單子做完。曲線抄進 `round.rs` 時用程式從 SVG 原樣複製，也比對過 `App Icon 圖標繪製範本.svg` 裡的路徑一模一樣。
- 測試：`round` 4 個（形狀範圍和對稱、方形圖切圓角、寬高不同取中間、1 像素的圖）、`build` 2 個（套圓角後清單是 256 的圓角圖、不套時原檔照放；PNG 讀不懂回「套圓角失敗」不留輸出）、命令列 1 個（`init --round-icon` 到 `build` 出 256×256）。三個檢查都過。
- 手動（release 版、測試名稱）：Haze 用主程式圖示、另一支用實驗 08 的滿版方形圖，都加 `--round-icon` 打包，從清單解出圖示看：256×256、角照範本切、四邊留白。滿版方形那支裝進暫存資料夾再拆，都成功，測試機碼和資料夾都刪了。

**沒驗證**：

- 安裝畫面上實際的樣子（這次是從清單把 PNG 解出來看；空殼本來就是畫這張 PNG，應該一樣）。
- 已經自己留白的圖示（例如照「完整範本」匯出、四邊有空白的 PNG）再套圓角，會留白兩次、圖變小。要不要偵測、怎麼處理還沒決定。
