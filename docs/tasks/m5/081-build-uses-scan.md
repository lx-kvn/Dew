# 081：打包時走訪來源資料夾改用 `scan`，遇到連結就停止

- 狀態：完成
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus
- 依賴：無
- 相關：任務單 031、M5 第二項（找漏洞）

## 要做什麼

`crates/builder/src/lib.rs` 的 `build` 以私有函式 `collect` 列出來源資料夾裡的檔案。`collect` 用 `Path::is_dir` 判斷是不是資料夾，這個函式會跟著符號連結和交接點（junction）走，所以有兩個問題：

- 來源資料夾裡有指向上層的交接點時，`collect` 會無限遞迴，最後堆疊溢位，打包程式當掉。
- 來源資料夾裡有指向別處的交接點或符號連結時，連結目標裡的檔案會被打包進去。打包的人在打包工具裡看到的檔案清單由 `scan` 產生，`scan` 遇到連結會拒絕，所以畫面上的清單與實際打包的內容不一致。

打包工具在製作前會先呼叫 `scan`，所以只有命令列 `dew-builder` 直接受影響。打包工具則可能在掃描後、製作前有人新增連結。

本張單刪掉 `collect`，讓 `build` 改用 `scan` 列出檔案。

### 1. `build` 改用 `scan`

把 `build` 裡的這段：

```rust
let mut files = Vec::new();
collect(&plan.source, &plan.source, &mut files).map_err(|e| BuildError::ReadSource {
    path: plan.source.display().to_string(),
    source: e,
})?;
files.sort_by(|x, y| x.0.cmp(&y.0));
```

改成：

```rust
// 與打包工具畫面上的清單一樣由 `scan` 列出：不跟著連結走，遇到就停止。
let files: Vec<(String, PathBuf)> = scan(&plan.source)?
    .files
    .into_iter()
    .map(|f| {
        let mut p = plan.source.clone();
        p.extend(f.path.split('/'));
        (f.path, p)
    })
    .collect();
```

`scan` 回傳的 `files` 已經依路徑排序，排序方式與原本的 `files.sort_by` 相同（比較 `/` 分隔的相對路徑字串），所以不需要再排序。

之後使用 `files` 的程式碼不改。

### 2. 刪掉 `collect`

`collect` 沒有其他呼叫者，整個刪掉。刪掉後不再用到的 `use` 也一併刪掉。

### 3. 行為的差別

改完後有下列差別，都是預期的結果：

- 來源資料夾裡有連結時，`build` 回傳 `BuildError::ReadSource`，`path` 是連結相對來源資料夾的路徑。原本會跟著連結走。
- 讀取來源資料夾失敗時，錯誤的 `path` 是出錯的那一層相對來源資料夾的路徑。原本一律是來源資料夾本身的完整路徑。
- 既不是檔案、也不是資料夾的項目會被略過，與 `scan` 相同。原本會被當成檔案。

## 要改的檔案（不在這裡的不要碰）

- `crates/builder/src/lib.rs`
- `crates/builder/src/tests.rs`（只新增測試）
- `docs/tasks/m5/081-build-uses-scan.md`（這張單，做完填「結果」一節）

## 測試

在 `crates/builder/src/tests.rs` 新增：

- `來源裡有交接點就不打包`：
  - 用 `TempDir::new()` 和 `make_source(&t.0)` 建立來源資料夾。另外在 `t.0.join("Other")` 建一個資料夾，裡面放一個檔案 `x.txt`。
  - 用 `cmd /C mklink /J <src>\link <t.0>\Other` 建立交接點，寫法照 `crates/builder/src/scan/tests.rs` 的 `scan_reports_junction`。建不起來時印出「建不起 junction，跳過」並結束測試。
  - 呼叫 `build(&plan(&src), &stub(), &t.0.join("out.exe"), &mut no_progress())`。結果必須是 `Err(BuildError::ReadSource { path, .. })`，而且 `path` 等於 `"link"`。
  - `t.0.join("out.exe")` 不存在。
  - 最後用 `fs::remove_dir` 移除交接點本身，不動它的目標。
- `來源裡有指向上層的交接點也會停止`：
  - 同上建立來源資料夾，交接點 `<src>\data\loop` 指向 `<src>` 本身。
  - `build` 的結果必須是 `Err(BuildError::ReadSource { path, .. })`，而且 `path` 等於 `"data/loop"`。程式不會當掉。
  - 最後用 `fs::remove_dir` 移除交接點。

既有測試都不修改，全部要通過。

## 做完長什麼樣子

- `crates/builder/src/lib.rs` 裡沒有 `fn collect`。
- 兩個新測試通過，builder 的測試比原本多 2 個。
- 三個指令全部通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
```

## 不要做的事

- 不要改 `scan` 本身。
- 不要改 `crates/stub`、`crates/packager`。
- 不要加 `#[allow(...)]`。
- 不要 commit。Opus 審查後才 commit。

## 回報

做完在下面「結果」一節寫出以下內容：

- 改了哪些地方，以及三個指令的結果（builder 通過的測試數量）。
- 兩個新測試是否真的建出了交接點，還是走了「跳過」。
- 單子沒有寫到、自己判斷的地方，逐項列出。

## 結果

- `crates/builder/src/lib.rs` 的 `build` 改用 `scan` 列出來源檔案，並刪掉 `collect`。刪除 `collect` 後沒有其他 import 變成未使用，所以沒有移除任何 import。`crates/builder/src/tests.rs` 新增「來源裡有交接點就不打包」和「來源裡有指向上層的交接點也會停止」兩個測試。
- 三個指令全部通過。`cargo fmt --check` 沒有輸出並以結束碼 0 結束。`cargo clippy --all-targets --locked -- -D warnings` 沒有警告。`cargo test --locked --workspace --exclude stub` 通過，其中 builder 的單元測試有 74 個通過、1 個忽略，忽略的是原本就標記的 `scan::tests::haze_guesses`。
- 兩個新測試都真的建出了交接點，沒有走「跳過」。以 `--nocapture` 執行這兩個測試時，輸出中沒有出現「建不起 junction，跳過」。
- 單子沒有寫到、自己判斷的地方有兩項。第一項是第一個測試裡 `Other/x.txt` 的內容我填入 `b"x"`，因為單子只要求放一個檔案。第二項是第二個測試只檢查 `build` 回傳的錯誤路徑，沒有另外檢查輸出不存在的條件，因為單子只對第一個測試要求這項檢查。

### 審查

Opus 看過 diff，並在本機重跑 `cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、`cargo test --locked --workspace --exclude stub`，全部通過，builder 有 74 個測試通過、1 個忽略。`scan` 回傳的清單已經依相對路徑排序，所以拿掉原本的排序不會改變負載裡檔案的順序。實作自行判斷的兩項都可以接受。
