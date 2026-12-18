# 070：版本號的比較搬到負載，打包時提示比不出新舊的版本號

- 狀態：完成
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus
- 依賴：無（可以和 069 同時做，兩張單改的檔案不重疊）
- 相關：ADR-0013 第 1 點與第 8 點、任務單 051（版本號比較）、M5 架構檢討的候選 03

## 要做什麼

版本號目前有三種解讀方式，彼此不一致：

- `crates/stub/src/version.rs` 的 `compare` 判斷升級、重新安裝或降版。主體是以 `.` 分隔、1～8 段的十進位數字，可以接一個以 `-` 開頭的後綴。不符合這個格式就回傳 `VersionOrder::Unknown`。
- `crates/builder/src/res.rs` 的 `numeric` 把版本號轉成 exe 版本資源用的 4 段 `u16`。
- 負載只把 `app_version` 當成 64 字以內的文字，打包工具只檢查它不是空的。

所以打包時可以填入安裝檔比不出新舊的版本號，例如 `v1.2` 或 `2024 Spring`。ADR-0013 規定比不出新舊時一律當成升級，畫面寫出兩個版本號，不說哪一個比較新。這種安裝檔永遠不會出現降版警告，打包的人卻不知道。

2026-12-18 使用者決定，打包時遇到比不出新舊的版本號要提示，但仍然可以打包。本張單做下列三件事：

1. 把版本號的比較從空殼搬到負載，讓打包核心和空殼使用同一份規則。
2. 命令列 `dew-builder build` 遇到比不出新舊的版本號時印出警告，照常打包。
3. 打包工具的 `Form` 新增一個方法回傳這個提示。畫面上要不要顯示、放在哪裡由任務單 071 處理，本張單不改畫面。

`res.rs` 的 `numeric` 不改。它只負責 exe 版本資源，跟比較新舊是兩件事。

### 1. 負載：新增 `crates/payload/src/version.rs`

1. 把 `crates/stub/src/version.rs` 的全部內容（含 `VersionOrder`、`compare`、`split_version`、`parse_body` 和 `#[cfg(test)] mod tests`）原封不動搬到 `crates/payload/src/version.rs`。檔案開頭的模組注釋改成：

   ```rust
   //! 版本號比較（ADR-0013 第 8 點）。安裝檔判斷升級、降版，打包核心檢查版本號，都用這一份。
   ```

2. 新增下面的函式，放在 `compare` 之後：

   ```rust
   /// 這個版本號能不能拿來比新舊，也就是 [`compare`] 會不會因為它的格式回傳 `Unknown`。
   /// 頭尾的空白不算。
   pub fn is_comparable(version: &str) -> bool {
       let v = version.trim();
       split_version(v).is_some_and(|(body, _)| parse_body(body).is_some())
   }
   ```

3. `crates/payload/src/lib.rs` 加上 `pub mod version;`。

### 2. 空殼

1. 刪除 `crates/stub/src/version.rs`。
2. `crates/stub/src/lib.rs` 的 `pub mod version;` 改成 `pub use payload::version;`。這樣 `crate::version::…` 和 `stub::version::…` 的寫法都不用改。
3. 如果有其他檔案因此編譯失敗，停下來回報，不要自行修改 `install.rs` 或 `main.rs`。

### 3. 打包核心：`crates/builder/src/lib.rs`

新增下面的常數和函式，放在 `Plan` 的定義之前：

```rust
/// 版本號比不出新舊時的提示，命令列和打包工具都用這段文字。
pub const VERSION_NOT_COMPARABLE: &str =
    "無法以此版本號比較新舊。安裝時一律視為升級，降版時不會顯示警告。";

/// 版本號比不出新舊時回傳提示（ADR-0013 第 8 點）。空的版本號不算，那是別的錯誤。
pub fn version_warning(version: &str) -> Option<&'static str> {
    let v = version.trim();
    (!v.is_empty() && !payload::version::is_comparable(v)).then_some(VERSION_NOT_COMPARABLE)
}
```

`build` 不呼叫這個函式，打包照常進行。

### 4. 命令列：`crates/builder/src/bin/dew-builder.rs`

`build` 函式裡決定好 `version` 之後、算 `out` 之前，加上：

```rust
if let Some(w) = builder::version_warning(&version) {
    eprintln!("警告：{w}（版本號：{version}）");
}
```

不改結束代碼，打包成功仍然回傳 0。`init` 不需要修改，因為它不處理版本號。

### 5. 打包工具

打包工具的 `Form::version_warning` 移到任務單 071 一起做。原因是畫面還沒有呼叫它時，`cargo clippy -D warnings` 會把它當成沒有使用的程式而失敗（見「結果」一節）。

## 要改的檔案（不在這裡的不要碰）

- `crates/payload/src/version.rs`（新增）
- `crates/payload/src/lib.rs`
- `crates/stub/src/version.rs`（刪除）
- `crates/stub/src/lib.rs`
- `crates/builder/src/lib.rs`
- `crates/builder/src/tests.rs`（新增測試）
- `crates/builder/src/bin/dew-builder.rs`
- `crates/builder/tests/cli.rs`（新增測試）
- `docs/tasks/m5/070-version-rules.md`（這張單，做完填「結果」一節）

## 做完長什麼樣子

- `crates/stub/src/version.rs` 已經不存在，原本的版本號測試在 `payload` 裡全部通過。
- `rg "fn compare" crates` 只找到 `crates/payload/src/version.rs` 一個結果。
- 命令列以比不出新舊的版本號打包時，標準錯誤輸出含有警告，而且安裝檔照常產生。
- 下列新測試都通過，既有的測試都不需要修改。

### 新增的測試

`crates/payload/src/version.rs` 的測試模組：

| 測試名稱 | 輸入 | 預期 |
|---|---|---|
| `能比較的版本號` | `"1"`、`"1.2.3"`、`" 1.2 "`、`"1.2.0-beta"`、`"1.2.3.4.5.6.7.8"` | `is_comparable` 回傳 `true` |
| `不能比較的版本號` | `""`、`"v1.2"`、`"2024 Spring"`、`"1..2"`、`"-beta"`、`"1.2.3.4.5.6.7.8.9"`、`"1.x"` | `is_comparable` 回傳 `false` |
| `能比較就不會因為格式得到_unknown` | 上一列「能比較」的每個版本號跟 `"1.0"` 比 | `compare(v, "1.0")` 都不是 `Unknown` |

`crates/builder/src/tests.rs`：

| 測試名稱 | 輸入 | 預期 |
|---|---|---|
| `版本號提示` | `"1.2.0"`、`"1.2.0-beta"` | `version_warning` 回傳 `None` |
| `版本號提示_比不出新舊` | `"v1.2"`、`"2024 Spring"` | 回傳 `Some(VERSION_NOT_COMPARABLE)` |
| `版本號提示_空的不算` | `""`、`"  "` | 回傳 `None` |

`crates/builder/tests/cli.rs`，照檔案裡既有的 `cli`、`make_source`、`stub` 輔助函式寫：

| 測試名稱 | 情境 | 預期 |
|---|---|---|
| `build_版本號比不出新舊_警告但照樣打包` | `init` 之後以 `build <設定檔> --version v1.2 --stub <stub()>` 打包 | 結束代碼是 0，輸出的 exe 存在，標準錯誤輸出含有 `無法以此版本號比較新舊` |
| `build_版本號正常_沒有警告` | 同上，但 `--version 1.2.0` | 結束代碼是 0，標準錯誤輸出不含 `警告` |

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

stub 的測試約需 5 分鐘，不要平行執行。

## 審查重點

- `compare` 的程式碼是否原封不動搬過去，沒有任何行為改變。
- 命令列的警告是否只寫到標準錯誤輸出，結束代碼不變。

## 不要做的事

- 不要改 `compare`、`split_version`、`parse_body` 的規則。
- 不要改 `res.rs` 的 `numeric`。
- 不要讓打包核心或打包工具因為版本號比不出新舊而拒絕打包。
- 不要改打包工具的畫面（`view.rs`、`window.rs`）。
- 不要改 `crates/stub/src/install.rs` 或 `crates/stub/src/main.rs`。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及四個指令的結果（通過的測試數量）。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

- 已把 `crates/stub/src/version.rs` 的內容原封不動搬到 `crates/payload/src/version.rs`，模組注釋照單子修改，並在 `compare` 之後新增 `is_comparable`。`crates/payload/src/lib.rs` 加上 `pub mod version;`，`crates/stub/src/lib.rs` 的 `pub mod version;` 改成 `pub use payload::version;`，舊的 `crates/stub/src/version.rs` 已刪除。
- `crates/builder/src/lib.rs` 新增 `VERSION_NOT_COMPARABLE` 和 `version_warning`。`crates/builder/src/bin/dew-builder.rs` 的 `build` 在決定好 `version` 之後、算出 `out` 之前把警告印到標準錯誤輸出，結束代碼和打包流程都不變。
- `crates/packager/src/form.rs` 的 `impl Form` 新增 `version_warning`，`can_make` 沒有修改。審查時這部分已撤回，移到任務單 071。
- 新增的測試如下。`crates/payload/src/version.rs` 新增 `能比較的版本號`、`不能比較的版本號`、`能比較就不會因為格式得到_unknown`。`crates/builder/src/tests.rs` 新增 `版本號提示`、`版本號提示_比不出新舊`、`版本號提示_空的不算`。`crates/builder/tests/cli.rs` 新增 `build_版本號比不出新舊_警告但照樣打包`、`build_版本號正常_沒有警告`。`crates/packager/src/form.rs` 新增 `版本號比不出新舊_有提示但能製作`。
- `cargo fmt --check` 通過。
- `cargo clippy --all-targets --locked -- -D warnings` 失敗。`packager` 的 `Dew` 二進位目標回報 `Form::version_warning` 沒有被使用（`dead_code`），因為 `view.rs` 還沒有呼叫它，而 `-D warnings` 把這個警告變成錯誤。任務單禁止加 `#[allow(...)]`，也禁止改 `view.rs` 和 `window.rs`，所以這裡沒有自行處理，留給 Opus 決定。審查時 Opus 撤回 `form.rs` 的修改，移到任務單 071，與畫面的呼叫一起加入。撤回後 clippy 通過。
- `cargo test --locked --workspace --exclude stub` 通過。builder 的單元測試 66 個通過、1 個既有的需外部資料測試被忽略，builder 的 `cli` 整合測試 12 個通過，packager 70 個通過，payload 56 個通過，ui 7 個通過。
- `cargo test --locked -p stub -- --test-threads=1` 通過。stub 的 lib 單元測試 299 個通過，`src/main.rs` 的單元測試 28 個通過，`imports` 整合測試 1 個通過，`roundtrip` 整合測試 6 個通過。
- 沒有 commit。

### 自行判斷的地方

- 新增測試用迴圈逐一檢查多個輸入，沒有把每個輸入拆成獨立的斷言。
- `crates/builder/tests/cli.rs` 的兩個新測試照檔案裡既有測試的寫法呼叫 `init`，沒有檢查 `init` 的輸出。
- `crates/packager/src/form.rs` 的新測試重用檔案內既有的 `ready_form` 輔助函式，只把版本改成 `v1.2`。
- 執行 `cargo fmt` 調整了 `crates/payload/src/lib.rs` 的模組宣告順序和兩個新測試的陣列排版；其他檔案沒有被格式化工具改動。

