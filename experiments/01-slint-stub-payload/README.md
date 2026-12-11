# 實驗 01：Slint 拖曳畫面 + 空殼接負載

- 日期：2026-12-12
- 環境：Windows 11 Pro（26300）、Rust 1.93、Slint 1.18.1（winit + 只用 CPU 繪圖）、MSVC
- 目的：替 ADR-0004（畫面用 Slint）和 ADR-0001（負載接在程式本體後面）拿數字

## 程式

| 資料夾 | 是什麼 |
|---|---|
| `format/` | 實驗用的負載格式（**不是定案格式**）、從 exe 檔頭算負載起點 |
| `stub/` | 空殼：拖曳畫面、彈簧回彈、找負載、解壓。用 feature 切換 `deflate`／`zstd`／`xz` |
| `pack/` | 打包小工具：資料夾 → 壓縮 → 接到空殼後面 |

## 怎麼跑

```bash
export CARGO_TARGET_DIR="DragSetup_專案/編譯產物/cargo-target-exp"
cargo build --profile min -p stub --features stub/xz     # min = 追體積（opt-level z）
cargo build --release -p pack
pack <stub.exe> <要裝的資料夾> <setup.exe> <none|deflate|zstd|xz>

setup.exe                                   # 開畫面，拖進資料夾就裝到 exe 旁邊的 exp01-install\
setup.exe --timing-out t.txt --auto-exit    # 量啟動時間
setup.exe --timing-out t.txt --extract-to x # 不開畫面，量解壓時間
```

編出來的檔案和量測紀錄在 `DragSetup_專案\實驗\01-輸出\`，測試資料在 `..\測試資料\`。

## 測試資料

| 名稱 | 內容 | 大小 |
|---|---|---|
| haze-0.2.0 | Haze 0.2.0 免安裝版（`Haze.exe` + LICENSE），少數大檔案 | 14.5 MB，2 個檔案 |
| old-src | 舊專案 HEAD 的原始碼（`git archive`），很多小檔案 | 6.1 MB，254 個檔案 |

## 結果

### 空殼大小（目標 ≤ 3 MB）❌

| 解壓功能 | release（opt-level 3） | min（opt-level z） |
|---|---|---|
| 不帶 | 7.6 MB | **6.3 MB** |
| deflate | 7.7 MB | 6.3 MB |
| zstd（ruzstd） | 7.7 MB | 6.4 MB |
| xz（liblzma） | 7.7 MB | 6.4 MB |

兩種都開了 LTO、`codegen-units = 1`、`strip`、`panic = "abort"`。

- 大頭是 Slint 本身關不掉的部分：ICU 斷行與字元屬性資料、SVG（resvg/usvg）、圖片解碼（png/gif/webp）、文字排版（parley/harfrust/swash/skrifa）、剪貼簿、選單。`default-features = false` 之後已經沒有可以再關的 feature。
- 解壓功能本身各只多 0.0～0.1 MB，不是問題。
- 對照：沒有畫面的打包小工具（含三種**壓縮**）只有 0.7 MB。

### 啟動時間（目標 < 300 ms）✅

量「程序建立 → 事件迴圈開始跑、視窗已經顯示」。只用 CPU 繪圖時 Slint 不支援「畫完一格通知我」，量不到真正第一格畫完；另外從程式外面用 PowerShell 量「視窗出現」對照，數字一致。

| 版本 | 10 次（ms） |
|---|---|
| 空殼 min | 54～70 |
| 空殼 release | 60～76（一次 146） |
| 安裝檔 min + Haze xz 負載 | 77～98 |
| 安裝檔 release + Haze xz 負載 | 75～116 |
| 外部量（空殼 min，5 次） | 60～75（第一次 187） |
| 外部量（安裝檔 min + Haze，5 次） | 76～92 |

都是剛編好、檔案在快取裡的情況。真的從網路下載、第一次執行時，Windows Defender 和 SmartScreen 會先掃描，**沒有量到**。

執行中記憶體（工作集）約 24.5 MB。

### 壓縮方式

| haze-0.2.0（14.5 MB） | 壓縮後 | 比例 | 壓縮花多久 | 解壓＋寫入（3 次，ms） |
|---|---|---|---|---|
| 不壓縮 | 14.5 MB | 100% | — | 12～16 |
| deflate（最高） | 6.7 MB | 46.1% | 1.1 秒 | 82～87 |
| zstd（level 19） | 5.5 MB | 37.7% | 4.7 秒 | 107～111 |
| xz（9e） | **5.0 MB** | **34.7%** | 6.1 秒 | 281～284 |

| old-src（6.1 MB、254 檔） | 壓縮後 | 比例 | 解壓＋寫入（3 次，ms） |
|---|---|---|---|
| 不壓縮 | 6.1 MB | 100% | 198～253 |
| deflate | 3.3 MB | 54.1% | 172～286 |
| zstd | 2.8 MB | 46.2% | 197～317 |
| xz | 2.8 MB | 45.9% | 321～450 |

- 很多小檔案時，時間主要花在建立檔案（不壓縮也要 200 ms），解壓方式的差別被蓋掉。
- 解出來的內容跟原始資料逐檔比對一致。
- 對照：Haze 自己用 Inno Setup 做的安裝檔是 6.7 MB；本實驗用 xz 包同一個 Haze 是 11.2 MB，多出來的幾乎全是 Slint。

### 拖曳和彈簧（使用者親手試）✅

使用者評語：「還挺順的」，但拖曳的彈性、回彈手感都還是半成品，之後做正式畫面再調。

更新間隔（畫圖和計時器在同一條執行緒，畫一格太久下一次更新也會跟著晚，所以拿更新間隔當每格間隔的近似值）：

| | 次數 | 平均間隔 | 99% | 最長 |
|---|---|---|---|---|
| 回彈動畫 | 9 次 | 4.2～4.9 ms（計時器設 4 ms） | 5～26 ms | 26 ms |
| 縮進資料夾 | 1 次 | 4.4 ms | 13.8 ms | 13.8 ms |
| 拖曳中 | 13 次 | 1.3～3.7 ms | 3.5～112 ms | 327 ms |

拖曳中的長間隔是滑鼠停住沒動（只有滑鼠移動才更新），不是卡頓。實際安裝 Haze（13.8 MB，xz）用了 274 ms。

## 發現

- **空殼接負載的做法可行**：從 exe 檔頭算出負載起點、讀到標記、串流解壓，全程不用把整個 exe 讀進記憶體，開啟時只讀開頭幾 KB。
- **Slint 的速度沒問題，體積是硬傷**：比目標大一倍，而且沒有設定可以再壓。
- 壓縮方式：xz 最小，zstd 解壓快 2.5 倍但大 10%。安裝檔要給很多人下載，體積比 0.2 秒的解壓時間重要。

## 沒驗證到的

- 真的第一次執行（Defender、SmartScreen 掃描）的啟動時間。
- 數位簽章之後還找不找得到負載（這台電腦沒有 `signtool`）。
- 高 DPI、多螢幕下的拖曳。
- 中文以外的語言、字型 fallback。
- 自己畫（不用 Slint）的空殼實際會多大，目前只有「沒有畫面 0.7 MB」這個參考點。
