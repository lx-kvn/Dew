# 工作守則（Claude Code 和 OpenCode 共用）

> 這份同時給 Claude Code 和 OpenCode 讀。OpenCode 在專案裡找不到 `AGENTS.md` 時會改讀 `CLAUDE.md`，所以**不要另外建 `AGENTS.md`**，不然 OpenCode 會改讀那份、忽略這份。

## 專案是什麼

把任何 Windows 應用程式打包成 macOS DMG 風格、拖曳就能安裝的安裝檔。是舊專案 `mac-style-windows-installer`（Python 版）的 Rust 重寫，目標是拿掉網頁介面、跑得更快、體積更小。

- **名稱是 Dew**（2026-12-12 定案，GitHub 上沒有同類工具撞名）。程式碼裡會出現在使用者電腦上的名字一律從 `product.rs` 的常數拿，不要到處寫死。
- 技術：Rust + `windows` crate。安裝檔的畫面不用介面框架，自己用 Win32 + Direct2D + DirectWrite 畫，預設用 CPU 畫（ADR-0005）。打包工具用什麼還沒決定。
- 本機 Rust 是 1.93，`Cargo.toml` 寫 `rust-version = "1.93"`（edition 2024）。不要擅自更新使用者電腦上的 Rust。
- 介面走 Apple 風格。Claude Code 做介面、動畫前先載入 `apple-design` skill。
- 畫 App 圖示一律用使用者給的 Apple 圓角範本（Affinity 檔）：`../素材/App Icon 範本/`（repo 上一層）。`App Icon 範本.af` 是滿版的，`App Icon 完整範本.af` 含陰影跟留白。`App Icon 圖標繪製範本.af`／`.svg` 多了輔助線（米字線、128 一格的格線、三個同心圓），畫新圖示時拿來對齊；它的圓角曲線跟 `App Icon 曲線範本.svg` 一樣。

## 文件地圖

| 檔案 | 放什麼 |
|---|---|
| `CONTEXT.md` | 領域詞彙表，用詞以這份為準 |
| `docs/adr/` | 已定案（或提議中）的設計決策 |
| `docs/roadmap.md` | 里程碑、待辦、還沒決定的事 |
| `docs/tasks/` | 任務單（見下面「模型分工」），照里程碑分資料夾：`m1/`、`m2/`…；總表 `README.md` 放在外面 |
| `experiments/NN-名稱/` | 技術驗證 |

**舊專案是參考書，不是規則**：`../../mac-style-windows-installer_專案/mac-style-windows-installer`（相對 repo 根目錄）。它的 ADR、`CONTEXT.md`、`docs/investigations/` 可以查踩過的坑，但它的 `CLAUDE.md`、commit 規範、文件放法都不適用這裡。兩邊不相容（ADR-0003）。

## 模型分工

2026-12 由 Claude Code 做，之後換 OpenCode。兩邊用同一套任務單。

### Claude Code（目前）

| 模型 | 負責 |
|---|---|
| Opus（主對話） | 拆任務單、寫危險區的程式、審查其他模型的改動、跟使用者討論 |
| Sonnet（叫出來的小幫手） | 照任務單實作「建議模型：Sonnet」的單 |
| Haiku（叫出來的小幫手） | 翻舊專案找踩過的坑、跑測試整理結果 |

- 小幫手看不到主對話，**只看得到任務單**。叫它之前確認單子自己就講得清楚；它回來說單子不清楚，就改單子，不是口頭補充。
- 小幫手做完由 Opus 看過 diff、跑過三個自動檢查，才 commit。
- 危險區由 Opus 自己寫，所以不用再叫別的模型審。

### OpenCode（之後）

全域設定在使用者家目錄的 `~/.config/opencode/opencode.json`，這個專案照它的分工走：

| 角色 | 模型 | 在這個專案負責 |
|---|---|---|
| `plan` | Claude Opus 5.5 | 寫 ADR、拆任務單、危險區的設計 |
| `build` | DeepSeek V4.1 Flash（免費） | 照任務單寫程式和測試、跑測試、更新紀錄、commit |
| `review` | Claude Sonnet 5.5（不能改檔案） | 審查；**危險區的改動一定要經過它** |
| `explore` | Claude Haiku 5.5 | 搜尋程式碼、翻舊專案 |

### 任務單

`plan` 把工作拆成小單，放在 `docs/tasks/mN/NNN-簡短名稱.md`（`mN` 是它屬於的里程碑，編號跨里程碑接著排、不重來），寫到 `build` 不用猜：

```markdown
# NNN：一句話標題

- 狀態：待做 ／ 進行中 ／ 完成（完成時寫上 commit）
- 危險區：是／否
- 建議模型：Opus／Sonnet／Haiku（換到 OpenCode 時：Opus 的單由 `plan` 寫、`review` 審）
- 審查：誰看（危險區一定要有）
- 依賴：要先做完哪幾張
- 相關：ADR-XXXX、CONTEXT.md 裡的哪些詞

## 要做什麼
## 要改的檔案（不在這裡的不要碰）
## 做完長什麼樣子（可以檢查的條件）
## 要跑的指令
## 不要做的事
```

- 一張單做完應該是一個 commit 的大小。做到一半發現單子寫錯或不夠，停下來回報，不要自己擴大範圍。
- 單子做完把狀態改成「完成」並寫上 commit，跟程式一起 commit；`docs/tasks/README.md` 的總表也一起改。

### 危險區

寫錯會刪到或弄壞使用者東西的程式。這些檔案（實際路徑等程式寫出來再補）的改動，commit 前一定要叫 `review` 審過，並在 commit 內文寫 `審查：review 已看過`：

- 日誌的寫入和還原（回滾、解除安裝）
- 「允許的根」檢查
- 讀 exe 檔頭、找負載起點
- 自我刪除
- 任何會刪檔案、刪資料夾、刪登錄表的程式

## 自動檢查

從第一天就開最嚴格的，有警告就算失敗（CI 等 Cargo 專案建好再加）：

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

- commit 前這三個都要過。
- 不要為了讓檢查過關而加 `#[allow(...)]`；真的需要的話，旁邊寫為什麼。
- 編譯產物放在 repo 外面，已經寫在 `.cargo/config.toml`（正式程式 → `../編譯產物/cargo-target`）和 `experiments/.cargo/config.toml`（實驗 → `../編譯產物/cargo-target-exp`），直接 `cargo build` 就好，不用設環境變數。

## 實測守則

- **不要動使用者電腦上真的東西。** 實測安裝一律裝到測試用的資料夾、用測試用的程式名稱，登錄表只寫在測試名稱的機碼下。測完確認登錄表、捷徑、開始功能表都清乾淨。
- 測試程式不要寫死 `C:\Program Files` 或真的 `%APPDATA%`，要能指定根目錄。
- 需要真人操作的步驟（例如權限提升的確認視窗），先請使用者在旁邊配合。
- **截圖不能拍到使用者的私人資訊**。要放進 Git 的截圖只拍本專案自己的視窗。
- 使用者偏好**先做小實驗親眼看結果**再做決定。遇到「做不做得到」「哪個比較好」，優先提議做實驗，不要只憑印象回答。憑經驗估的數字要講明是估的，實測推翻時主動更正。

## 實驗守則

- 每個實驗一個資料夾 `experiments/NN-簡短名稱/`，裡面要有 `README.md`：日期、環境、怎麼跑、結果表格、發現、沒驗證到的部分。
- 量測結果、截圖放在該實驗的 `results/`；編譯產物不進 Git。
- 量「順不順」「多快開起來」一律用 release 版，不能用除錯版。

## 紀錄要跟著做，不要等收尾

- 每測完或改完一項，**當下**就更新紀錄（ADR、路線圖、任務單），跟那次改動一起 commit。使用者回報的測試結果也算一項。
- 「還沒做、還沒驗證」每份紀錄只留一節，有結果就改那一節，不要一直往最下面加。
- 決定（含「先不做」）、試過沒用的做法、踩到的坑都要寫。
- 新的名詞第一次出現時，順手加進 `CONTEXT.md`。

## Commit 規則

- 不用每次問，可以自己 commit。每完成一個有意義的小段落就 commit 一次，不要累積一大包。
- 照 [Conventional Commits](https://www.conventionalcommits.org/)：類型關鍵字用英文，描述用繁體中文。

  ```
  <類型>(<範圍，可省略>): <一句話描述>

  <內文，可省略：為什麼要改、改了什麼>
  ```

  | 類型 | 用在 |
  |---|---|
  | `feat` | 新功能 |
  | `fix` | 修 bug |
  | `docs` | 只改文件（含 ADR、CONTEXT.md、任務單） |
  | `refactor` | 重構，不改行為 |
  | `perf` | 效能改善 |
  | `test` | 測試 |
  | `build` | 建置設定、相依套件 |
  | `ci` | 自動化流程 |
  | `chore` | 雜事 |
  | `exp` | 本專案自訂：`experiments/` 裡的技術驗證 |

- 有破壞性變更時，類型後面加 `!`，例如 `feat!: ...`。
- commit 後用 `git show --stat` 確認該進去的檔案都有進去。

## 資料夾

上一層資料夾（`Dew_專案`）放不進 Git 的東西，**照用途收進子資料夾，不要直接散在這一層**：

| 資料夾 | 放什麼 |
|---|---|
| `Dew\` | 專案本體（Git 追蹤） |
| `素材\` | 設計素材，例如 `App Icon 範本\` |
| `編譯產物\` | Cargo 的編譯輸出（`cargo-target`、`cargo-target-exp`） |
| `實驗\測試資料\` | 實驗用的負載（例如 Haze 0.2.0、舊專案原始碼），多個實驗共用 |
| `實驗\NN-輸出\` | 各實驗編出來的 exe、量測紀錄、測試安裝目錄 |

要新增一類東西時，先想它屬於哪一類；真的都不屬於，再開新的子資料夾，並更新這張表。

## 隱私：不寫本機路徑和個人資料

- **文件、程式碼、注釋、commit 訊息都不要寫這台電腦的絕對路徑**（磁碟機代號開頭的路徑、含使用者名稱的路徑），也不要寫帳號、email 這類個人資料。
- 要指到 repo 外面的東西，用**相對 repo 根目錄**的路徑（例如 `../素材/`、`../實驗/測試資料/`）；使用者家目錄寫 `~`；系統資料夾寫 `%LOCALAPPDATA%` 這類變數。
- 舉例用的路徑一律用假的（例如 `C:\Users\x\AppData\…`）。
- 程式要用到系統資料夾時從 Windows API 拿（001 的 `Env`），不寫死。
- 2026-12-12 使用者要求。之前 commit 歷史裡的本機路徑已經清掉，commit 的作者 email 也換成 GitHub 的隱藏信箱。

## 分支

- 預設直接在 `main` 上工作。開了分支就要做完合併回 `main` 並刪掉，不留殘留分支。

## 跟使用者合作

- 回覆用繁體中文、口語。
- 使用者會注意細節（例如字變糊、動畫卡一下），這類回饋要認真查原因。
