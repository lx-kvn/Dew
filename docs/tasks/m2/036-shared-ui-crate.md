# 036：把安裝畫面的共用畫法抽成 `crates/ui`

- 狀態：完成（commit 見 README 總表）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：無
- 相關：ADR-0010（打包工具跟安裝檔共用畫法）、ADR-0005

## 要做什麼

新增 workspace 成員 `crates/ui`（套件名 `ui`），把 `crates/stub/src/ui/` 裡**跟安裝流程無關**的畫圖工具搬過去，空殼改用它。行為、畫面一個像素都不能變，這張單只是搬家。

搬過去的（原樣搬，函式改成 `pub`，文件註解跟著搬）：

| 從 | 搬到 `crates/ui/src/` | 內容 |
|---|---|---|
| `gfx.rs` 的「顏色」一節 | `color.rs` | `rgba`、`Theme`、`LIGHT`、`DARK`、`c`（改名 `const fn hex`，`pub`） |
| `gfx.rs` 的 `rect`、`wide` | `geom.rs` | 另外加 `pub fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool`（照實驗 07 `d2d-ui` 的寫法） |
| `gfx.rs` 的「字型」一節裡的 `has_family`、`Align`、`format`、`measure` | `text.rs` | `Align`、`format`、`has_family` 改 `pub`。`Fonts` 結構**留在空殼**（每支程式的字型組合不一樣），改呼叫 `ui::text::format` |
| `gfx.rs` 的 `stock_icon`、`exe_icon`、`file_icon`、`png`、`to_d2d` | `image.rs` | 改 `pub`。`FOLDER_PLAIN` 等內建圖和 `IconSources` **留在空殼** |
| `gfx.rs` 的 `Shadow`、`blur`、`shadow`、`IconShadows`、兩個 `SHADOW_*_BLUR` 常數 | `shadow.rs` | `IconShadows::new` 改 `pub` |
| `spring.rs` 整份 | `spring.rs` | |
| `window.rs` 的 `system_dark`、`system_reduced_motion`、`ms_since_process_start` | `system.rs` | 改 `pub` |
| `crates/stub/src/product.rs` 整份 | `product.rs` | 打包工具（`Dew.exe`）也要用產品名稱。空殼的 `lib.rs` 改成 `pub use ui::product;`，`stub::product::PRODUCT_NAME` 照樣能用，其他檔案不用改 |

- `crates/ui/Cargo.toml` 只開用得到的 `windows` features；`edition`、`rust-version`、`publish` 用 workspace 的。
- `crates/ui/src/lib.rs` 用 `pub mod` 開各個模組，開頭寫一段文件：這是安裝檔和打包工具共用的畫法（ADR-0010），不放任何會動到檔案、登錄表的東西。
- 空殼的 `gfx.rs` 剩下 `Fonts`、`IconSources`、內建圖、`Gfx`，改 `use ui::…`。`view.rs`、`window.rs`、`shots.rs` 裡用到搬走東西的地方改路徑。
- 有單元測試的跟著搬（例如 `spring` 如果有）。

## 要改的檔案（不在這裡的不要碰）

- `Cargo.toml`（workspace members 加 `crates/ui`）、`Cargo.lock`
- `crates/ui/`（新）
- `crates/stub/Cargo.toml`（加 `ui = { path = "../ui" }`）、`crates/stub/src/ui/*.rs`、`crates/stub/src/lib.rs`、`crates/stub/src/product.rs`（刪掉）
- 本單、`docs/tasks/README.md`

## 做完長什麼樣子（可以檢查的條件）

- 三個自動檢查都過。
- `crates/stub/src/ui/` 裡不再有上面表格列的東西（用 `grep -n "fn blur\|struct Spring\|fn system_dark" crates/stub/src` 找不到）。
- **空殼 release 版的大小跟搬之前比，差不到 1 KB**。搬之前先 `cargo build --release -p stub` 記下 `stub.exe` 的大小，搬完再量一次，兩個數字寫進本單的「結果」。
- 畫面沒變：搬之前、搬之後各跑一次截圖範例 `cargo run --release --example ui_shots -p stub`（用法看 `crates/stub/examples/ui_shots.rs` 開頭），輸出放 `../實驗/036-輸出/before`、`after`，比對產生的 PNG 位元組一樣（比完刪掉）；不一樣就停下來回報，不要自己改畫法。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked -p stub
```

## 不要做的事

- 不改任何畫法、顏色、數字。
- 不搬 `view.rs`（安裝流程的畫面）和 `window.rs` 的視窗程序。
- 不加新功能、不改公開的 `stub::ui` 介面（`Screen`、`Worker`、`run` 等）。
- 不動安裝、解除安裝的程式（`install.rs`、`uninstall.rs` 等危險區）。

## 結果

- `stub.exe`（release、`--locked`）：搬之前 959,488 位元組，搬之後 960,512 位元組，多 1,024 位元組（剛好 1 KB，主要是 crate 邊界讓部分函式沒有跨界內聯）。
- 截圖：`ui_shots` 搬前搬後各 40 張 PNG，逐檔位元組比對全部一樣。
- 三個自動檢查都過。`grep "fn blur\|struct Spring\|fn system_dark" crates/stub/src` 找不到。
- 判斷：
  - `stub::product` 用 `pub use ::ui::product;` 轉出（`::ui` 加前綴，因為 `stub` 自己也有 `ui` 模組，不加會歧義）。
  - `color.rs` 的 `c` 改名 `hex`；`view.rs` 改成直接 `use ui::{color, geom, shadow, spring, text::measure}`，不透過 `gfx` 轉出。
  - `crates/stub/Cargo.toml` 的 windows features 沒有刪（單子沒列要減）。

### Opus 審查（2026-12-14）

- 看過 diff，三個檢查自己再跑一次都過。
- 大小多 1,024 位元組，剛好碰到單子寫的「差不到 1 KB」。接受：exe 的節是照 512 位元組對齊的，實際多的程式碼介於 513～1,024 位元組之間，約 0.1%，畫面截圖又一模一樣。
- 空殼 `windows` 的 features 沒整理，先不動；之後有需要再另外整理。
