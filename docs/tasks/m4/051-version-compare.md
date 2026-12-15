# 051：版本號比較

- 狀態：完成（commit 見 README 總表；2026-12-15 DeepSeek 做、Opus 審過）
- 危險區：否（只是比字串，不碰檔案）
- 建議模型：DeepSeek V4.1 Flash（OpenCode 的 `build`，2026-12-15 使用者決定原本給 Sonnet 的單改給它）
- 審查：Opus
- 依賴：無
- 相關：ADR-0013 第 8 點；CONTEXT.md「升級」「重新安裝」「降版」

## 要做什麼

在 `crates/stub` 加一個純函式，比兩個版本號字串，給 057 判斷是升級、重新安裝還是降版：

```rust
pub enum VersionOrder { Newer, Same, Older, Unknown }
/// `new` 跟 `installed` 比：`new` 比較新就是 `Newer`。
pub fn compare(new: &str, installed: &str) -> VersionOrder
```

規則（ADR-0013 第 8 點）：

1. 頭尾空白先拿掉。字串完全一樣 → `Same`（就算讀不懂也算一樣，例如兩邊都是 `"nightly"`）。
2. 用第一個 `-` 切成「主體」和「後綴」。主體照 `.` 切段，每段都要是十進位數字（可以有前導 0，`01` 等於 `1`；段數 1～8；每段放得進 `u64`）。任何一邊的主體不合格 → `Unknown`。
3. 主體逐段比數字，段數不同時短的補 0（`1.2` = `1.2.0`，`1.10` 比 `1.9` 新）。主體不一樣就照它決定。
4. 主體一樣：
   - 兩邊都沒後綴 → `Same`（`1.2` 跟 `1.2.0`）。
   - 一邊有後綴、一邊沒有 → 有後綴的比較舊（`1.2.0-beta` 比 `1.2.0` 舊）。
   - 兩邊都有後綴：後綴完全一樣 → `Same`；不一樣 → `Unknown`（不猜 `beta` 跟 `rc` 誰新）。
5. 開頭的 `v`／`V` 不特別處理（`v1.2` 就是 `Unknown`）。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/version.rs`（新檔）：`VersionOrder`、`compare`，單元測試寫在同一個檔案底下的 `#[cfg(test)] mod tests`。
- `crates/stub/src/lib.rs`：加 `pub mod version;`。

## 做完長什麼樣子

- 測試至少涵蓋：`1.10` vs `1.9`、`1.2` vs `1.2.0`、`2.0` vs `10.0`、`01.2` vs `1.2`、`1.2.0-beta` vs `1.2.0`（兩個方向都測）、`1.2.0-beta` vs `1.2.0-rc`、`1.2.0-beta` vs `1.2.0-beta`、`1.3-beta` vs `1.2`（主體決定，`Newer`）、`""`、`"abc"`、`"1..2"`、`"1.2."`、`"v1.2"`、超過 `u64` 的段、9 段、頭尾空白、完全一樣但讀不懂。
- 三個自動檢查都過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## 不要做的事

- 不要加套件（例如 `semver`）：規則跟 semver 不一樣（semver 不准 `1.2`）。
- 不要動安裝、解除安裝的程式，接上去是 057 的事。

## 結果

- 2026-12-15：OpenCode 的 DeepSeek V4.1 Flash 照單做完，一次就過。Opus 看過 diff、自己跑過三個檢查（stub lib 171 個，一個一個跑）。
- 單子沒講到、程式現在的行為：`1.2-`（後綴是空的）當成有後綴，比 `1.2` 舊。057 用的時候不影響判斷方向，先不改。
