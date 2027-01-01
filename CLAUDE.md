# 工作守則（Claude Code 和 OpenCode 共用）

> 這份同時給 Claude Code 和 OpenCode 讀。OpenCode 在專案裡找不到 `AGENTS.md` 時會改讀 `CLAUDE.md`，所以**不要另外建 `AGENTS.md`**，不然 OpenCode 會改讀那份、忽略這份。

## 專案是什麼

把任何 Windows 應用程式打包成 macOS DMG 風格、拖曳就能安裝的安裝檔。是舊專案 `mac-style-windows-installer`（Python 版）的 Rust 重寫，目標是拿掉網頁介面、跑得更快、體積更小。

- **名稱是 Dew**（2026-12-12 定案，GitHub 上沒有同類工具撞名）。程式碼裡會出現在使用者電腦上的名字一律從 `product.rs` 的常數拿，不要到處寫死。
- 技術：Rust + `windows` crate。安裝檔的畫面不用介面框架，自己用 Win32 + Direct2D + DirectWrite 畫，預設用 CPU 畫（ADR-0005）。打包工具 `Dew.exe` 也用同樣的方式自己畫（ADR-0010）。
- 本機 Rust 是 1.93，`Cargo.toml` 寫 `rust-version = "1.93"`（edition 2024）。不要擅自更新使用者電腦上的 Rust。
- 介面走 Apple 風格。Claude Code 做介面、動畫前先載入 `apple-design` skill。設計或修改畫面之前也要先讀 `ui-design` skill，避免畫面看起來像 AI 產生的。需要 Apple 人機介面指南的依據時讀 `apple-hig` skill，它會指出該讀哪一份，不要一次全部載入。
- 畫 App 圖示一律用使用者給的 Apple 圓角範本（Affinity 檔）：`../素材/App Icon 範本/`（repo 上一層）。`App Icon 範本.af` 是滿版的，`App Icon 完整範本.af` 含陰影跟留白。`App Icon 圖標繪製範本.af`／`.svg` 多了輔助線（米字線、128 一格的格線、三個同心圓），畫新圖示時拿來對齊；它的圓角曲線跟 `App Icon 曲線範本.svg` 一樣。

## 文件地圖

| 檔案 | 放什麼 |
|---|---|
| `CONTEXT.md` | 領域詞彙表，用詞以這份為準 |
| `docs/adr/` | 已定案（或提議中）的設計決策 |
| `docs/roadmap.md` | 進行中的里程碑、考慮中的功能、內部的技術待辦、還沒決定的事。做完的項目要刪除，不加刪除線 |
| `docs/milestones/` | 已完成里程碑的紀錄，每個里程碑一份 |
| [GitHub Issues](https://github.com/lx-kvn/Dew/issues) | 考慮中和進行中的功能，見下面「功能規劃」 |
| `docs/tasks/` | 任務單（見下面「模型分工」），照里程碑分資料夾：`m1/`、`m2/`…；總表 `README.md` 放在外面 |
| `.claude/skills/` | 只有特定工作才需要的規則，Claude Code 和 OpenCode 共用 |
| `docs/hig-gaps.md` | 介面目前不符合 Apple 人機介面指南的地方，包含使用者已經決定的做法 |
| `docs/vm-testing.md` | 虛擬機自動測試的工具、規則和已決定的做法 |
| `docs/update-keys.md` | 更新金鑰的產生、備份和確認紀錄。除了 `scripts/sign-release.ps1`，指令只能由使用者執行 |
| `experiments/NN-名稱/` | 技術驗證 |

**舊專案是參考書，不是規則**：`../../mac-style-windows-installer_專案/mac-style-windows-installer`（相對 repo 根目錄）。它的 ADR、`CONTEXT.md`、`docs/investigations/` 可以查踩過的坑，但它的 `CLAUDE.md`、commit 規範、文件放法都不適用這裡。兩邊不相容（ADR-0003）。

## 模型分工

2026-12 由 Claude Code 做，之後換 OpenCode。兩邊用同一套任務單。

### Claude Code（目前）

| 模型 | 負責 |
|---|---|
| Opus（主對話） | 拆任務單、審查其他模型的改動、跟使用者討論。Opus 不自己寫程式。 |
| Sonnet（叫出來的小幫手） | 照任務單實作危險區的單 |
| DeepSeek V4.1 Flash（OpenCode CLI） | 照任務單實作其他的單 |
| Haiku（叫出來的小幫手） | 翻舊專案找踩過的坑、跑測試整理結果 |

- 小幫手看不到主對話，**只看得到任務單**。叫它之前確認單子自己就講得清楚；它回來說單子不清楚，就改單子，不是口頭補充。
- 小幫手做完由 Opus 看過 diff、跑過三個自動檢查，才 commit。
- 危險區的單也交給小幫手寫，由 Opus 逐行審查。Opus 審查時要特別確認刪除、取代、回滾的每一條路徑。2026-12-15 使用者決定 Opus 只負責審查，程式一律交給小幫手寫，用哪個模型由 Opus 依難度決定。

### OpenCode（之後）

全域設定在使用者家目錄的 `~/.config/opencode/opencode.json`，這個專案照它的分工走：

| 角色 | 模型 | 在這個專案負責 |
|---|---|---|
| `plan` | Claude Opus 5.5 | 寫 ADR、拆任務單、危險區的設計 |
| `build` | DeepSeek V4.1 Flash（免費） | 照任務單寫程式和測試、跑測試、更新紀錄、commit |
| `review` | Claude Sonnet 5.5（不能改檔案） | 審查；**危險區的改動一定要經過它** |
| `explore` | Claude Haiku 5.5 | 搜尋程式碼、翻舊專案 |

### 任務單

任務單放在 `docs/tasks/mN/NNN-簡短名稱.md`，要寫到實作的模型不需要猜測。撰寫、補充或修改任務單之前，先讀 `task-card` skill，裡面有範本和必須寫清楚的內容。

- 做到一半發現單子寫錯或不夠時，停下來回報，不要自己擴大範圍。
- 單子做完時，把狀態改成「完成」並寫上 commit，`docs/tasks/README.md` 的總表也一起改。

### 危險區

寫錯會刪到或弄壞使用者東西的程式。這些檔案的改動，commit 前一定要叫 `review` 審過，並在 commit 內文寫 `審查：review 已看過`：

- 日誌的寫入和還原（回滾、解除安裝）：`crates/stub/src/journal/`、`undo.rs`、`uninstall.rs`、`uninstall/`、`pending.rs`
- 「允許的根」檢查：`crates/stub/src/roots.rs`
- 讀 exe 檔頭、找負載起點：`crates/payload/src/pe.rs`、`read.rs`
- 自我刪除：`crates/stub/src/self_delete.rs`
- 結束其他程式：`crates/stub/src/end_apps.rs`
- 任何會刪檔案、刪資料夾、刪登錄表的程式：`crates/stub/src/ops/`、`install.rs`、`install/`

## 自動檢查

從第一天就開最嚴格的，有警告就算失敗。`.github/workflows/ci.yml` 已經寫好，會在 Windows 上跑同樣的檢查（測試和本機一樣拆成兩個指令，見下面），repo 在 GitHub 上是公開的，每次推送都會執行（只改文件時跳過）：

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

- commit 前這三個都要過。
- stub 的測試平行執行時，偶爾會整個行程異常結束（0xc0000409，原因還沒查到，見路線圖）。所以本機把第三個指令拆成兩個，stub 一次只跑一個測試，約需 5 分鐘：

  ```
  cargo test --locked --workspace --exclude stub
  cargo test --locked -p stub -- --test-threads=1
  ```

- 新增、移除或更新相依套件之後，執行 `pwsh -File scripts/licenses.ps1`，重新產生 `THIRD-PARTY-LICENSES.txt`。CI 會用 `-Check` 確認內容一致。
- 只跑一個測試時，寫出套件和測試名稱的一部分，例如 `cargo test --locked -p stub -- grace_tests::開啟按鈕`。測試名稱多半是中文。
- 不要為了讓檢查過關而加 `#[allow(...)]`；真的需要的話，旁邊寫為什麼。
- 編譯產物放在 repo 外面，已經寫在 `.cargo/config.toml`（正式程式 → `../編譯產物/cargo-target`）和 `experiments/.cargo/config.toml`（實驗 → `../編譯產物/cargo-target-exp`），直接 `cargo build` 就好，不用設環境變數。

## 程式架構

Cargo workspace 有五個 crate。`experiments/` 不在 workspace 裡，每個實驗是獨立的專案。

| crate | 產出 | 做什麼 |
|---|---|---|
| `stub` | `stub.exe`（空殼） | 安裝檔和解除安裝程式的本體。同一支程式依照自己的位置和檔名判斷身分（`role.rs`，ADR-0001、ADR-0009），不看命令列參數 |
| `payload` | 程式庫 | 負載的格式。負載接在空殼 exe 的結尾（ADR-0001、ADR-0008），`pe.rs` 從 exe 檔頭算出負載的起點 |
| `builder` | 程式庫和 `dew-builder.exe` | 打包的核心：掃描來源資料夾、寫圖示和版本資源（ADR-0012）、把空殼與負載組成安裝檔。命令列和打包工具共用 |
| `packager` | `Dew.exe`（打包工具） | 打包工具的畫面，製作時呼叫 `builder` |
| `ui` | 程式庫 | 安裝檔和打包工具共用的畫法：顏色（`color.rs`，ADR-0014）、字型、彈簧動畫、讀系統設定。不放任何會寫檔案或登錄表的程式 |

安裝的流程如下。每一個會留在使用者電腦上的變更，都先寫進日誌（ADR-0002）再執行，所以失敗、取消或當機時，可以依照日誌倒著還原（`undo.rs`，ADR-0007）。升級、重新安裝和降版在同一份日誌後面接著記一段新的安裝（ADR-0013）。解除安裝程式是空殼的複本，放在 `%LOCALAPPDATA%\Dew\Uninstall` 底下，讀同一份日誌倒著拆（ADR-0009）。

`stub.exe` 帶 `--test-env <暫存根目錄> <測試機碼>` 執行時，會把所有資料夾和登錄表換到測試的位置，參數的完整說明在 `crates/stub/src/main.rs` 開頭。測試一律透過 `stub::env::Env` 取得系統資料夾。

## 實測守則

- **不要動使用者電腦上真的東西。** 實測安裝一律裝到測試用的資料夾、用測試用的程式名稱，登錄表只寫在測試名稱的機碼下。測完確認登錄表、捷徑、開始功能表都清乾淨。
- 測試程式不要寫死 `C:\Program Files` 或真的 `%APPDATA%`，要能指定根目錄。
- 需要真人操作的步驟（例如權限提升的確認視窗），先請使用者在旁邊配合。
- 會修改真正系統位置的測試（例如 PATH、整台電腦範圍）在虛擬機自動執行。動手前先讀 `docs/vm-testing.md`。可以在虛擬機裡關閉權限確認視窗，實體電腦不可以。
- **截圖不能拍到使用者的私人資訊**。要放進 Git 的截圖只拍本專案自己的視窗。
- 使用者偏好**先做小實驗親眼看結果**再做決定。遇到「做不做得到」「哪個比較好」，優先提議做實驗，不要只憑印象回答。憑經驗估的數字要講明是估的，實測推翻時主動更正。

## 實驗守則

建立或修改 `experiments/` 裡的實驗、量測速度，或產生畫面截圖之前，先讀 `experiments` skill。

## 紀錄要跟著做，不要等收尾

- 每測完或改完一項，**當下**就更新紀錄（ADR、路線圖、任務單），跟那次改動一起 commit。使用者回報的測試結果也算一項。
- 「還沒做、還沒驗證」每份紀錄只留一節，有結果就改那一節，不要一直往最下面加。
- 決定（含「先不做」）、試過沒用的做法、踩到的坑都要寫。
- 新的名詞第一次出現時，順手加進 `CONTEXT.md`。

## 功能規劃

使用者看得到的功能一律記在 GitHub 的 Issues，README 只放連結。使用者提出新功能、決定延後或不做某個功能、開始製作或完成功能時，都要在當下更新 Issue，只寫進路線圖不算完成。動手之前先讀 `feature-planning` skill。

發布新版本和產生成品的步驟也在這個 skill。推送標籤和發布都要先取得使用者同意，已發布的檔案不可以替換。

## 文件和 commit 內文的寫法

commit 內文、任務單、ADR、路線圖、`CONTEXT.md`、程式注釋都用規範的書面中文。不要用 AI 常見的句型。這是 2026-12-15 使用者的要求。

- 句子要完整，主詞和動詞都要寫出來。不要只寫「改成兩條線畫」這種省略主詞的短句或名詞片語。
- 不要用「標籤：說明」的冒號句代替完整的句子。條列可以用，但每一條本身要是通順的句子。
- 不要用分號把好幾個短句串在一起。一句只講一件事，句子之間用句號分開。
- 不要用口語和比喻。例如「它吃的是度」要寫成「這個參數的單位是度」，「像繞著一邊甩」要寫成「看起來像是繞著一端轉動」。
- 不要用「不是 X，而是 Y」「不只……更……」這類刻意對比的句型，也不要一直加括號補充。
- 用詞以 `CONTEXT.md` 為準。專有名詞第一次出現時，要說清楚它指的是什麼。
- 範例：

  ```
  fix(packager): 修正「進階」箭頭的旋轉中心

  箭頭原本以文字「›」繪製。這個字形在文字框內沒有置中，所以以文字框中心旋轉時，
  看起來像是繞著箭頭的一端轉動。本次改以兩條線段繪製箭頭，三個端點對旋轉中心對稱，
  旋轉後的座標由程式自行計算。
  ```

跟使用者對話時仍然照「跟使用者合作」那一節，用口語。

## 畫面上的文字

安裝檔和打包工具畫面上的文字要像系統對話框，不能像在聊天。撰寫、修改或審查畫面文字之前，先讀 `ui-copy` skill。任務單裡的畫面文字也要照這些規則寫，因為實作的模型會照抄。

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
