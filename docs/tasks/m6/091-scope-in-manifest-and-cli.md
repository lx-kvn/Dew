# 091：負載清單新增預設範圍和鎖定範圍，命令列的打包工具可以設定

- 狀態：完成（commit 訊息開頭為「feat: 負載清單新增預設範圍和鎖定範圍」）
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus
- 依賴：090
- 相關：ADR-0015 第 1、6 節，ADR-0008（負載格式），CONTEXT.md 的「安裝範圍」「清單」「設定檔」

## 要做什麼

打包的人要能選擇安裝檔預設的範圍，並決定是否鎖定範圍（ADR-0015 第 1 節）。這張單把這兩個值從設定檔一路傳到負載的清單裡。

1. 負載的清單新增 `scope_default` 和 `scope_locked` 兩個欄位。
2. 打包核心（`builder`）的 `Plan`、`BuildConfig` 和設定檔新增同樣的兩個值，打包時寫進清單。
3. 命令列的打包工具 `dew-builder init` 新增兩個選項，可以設定這兩個值。
4. 打包工具（`Dew.exe`）讀設定檔再存檔時保留這兩個值。本單不改打包工具的畫面，畫面的選項是 092。

本單不改安裝檔（`stub`）的任何行為。安裝檔讀到這兩個欄位之後怎麼使用，是 093 和 095 的範圍。

負載格式的版本不升。ADR-0008 規定加欄位不升版本，讀的時候忽略不認得的欄位。兩個欄位省略時的值，就是目前所有安裝檔的行為，所以舊的安裝檔與新的程式相容。

## 要改的檔案（不在這裡的不要碰）

- `crates/payload/src/manifest.rs`
- `crates/payload/src/lib.rs`（只改 `pub use`）
- `crates/payload/src/tests.rs`
- `crates/builder/src/lib.rs`
- `crates/builder/src/config.rs`
- `crates/builder/src/config/tests.rs`
- `crates/builder/src/tests.rs`
- `crates/builder/src/id.rs`（只因為 `Manifest` 新增欄位而補上欄位）
- `crates/builder/src/bin/dew-builder.rs`
- `crates/builder/tests/` 底下既有的命令列測試檔（若有，新增測試放在那裡，並在回報中寫出檔名）
- `crates/packager/src/form.rs`
- `crates/packager/src/make.rs`、`crates/packager/src/view.rs`（只因為 `BuildConfig` 新增欄位而補上測試裡的欄位）
- `crates/stub/src/env.rs`（只改 `testing::manifest_for`，補上新欄位的預設值）
- `docs/tasks/m6/091-scope-in-manifest-and-cli.md`、`docs/tasks/README.md`（完成時改狀態）

## 1. 負載的清單（`payload/src/manifest.rs`）

- 新增型別：

  ```rust
  /// 安裝範圍：裝給目前使用者或整台電腦（ADR-0006、ADR-0015）。
  #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
  pub enum InstallScope {
      #[default]
      #[serde(rename = "user")]
      User,
      #[serde(rename = "machine")]
      Machine,
  }
  ```

  名稱用 `InstallScope`，不要用 `Scope`，以免和 `stub` 的 `env::Scope` 混淆。

- `Manifest` 在 `icon_png` 之後新增兩個欄位：

  ```rust
  /// 預設的安裝範圍。省略時是目前使用者，舊的安裝檔沒有這個欄位（ADR-0015）。
  #[serde(default, skip_serializing_if = "is_user")]
  pub scope_default: InstallScope,
  /// 是否鎖定範圍。鎖定時安裝的人不能切換。省略時是不鎖定（ADR-0015）。
  #[serde(default, skip_serializing_if = "is_false")]
  pub scope_locked: bool,
  ```

  `is_user` 和 `is_false` 是這個檔案裡的私有函式，簽章分別是 `fn is_user(s: &InstallScope) -> bool` 和 `fn is_false(b: &bool) -> bool`。省略預設值的目的，是讓沒有設定範圍的安裝檔產生和現在完全相同的清單。

- `validate()` 不新增任何檢查。兩個值的每一種組合都合法，包含「目前使用者並鎖定」。

- `payload/src/lib.rs` 的 `pub use manifest::{...}` 加上 `InstallScope`。

- 每一種輸入的結果：

  | 清單 JSON 裡的寫法 | 讀出的結果 |
  |---|---|
  | 兩個欄位都沒有 | `User`、`false` |
  | `"scope_default": "machine"` | `Machine` |
  | `"scope_default": "user"` | `User` |
  | `"scope_default": "Machine"`、`"everyone"`、`1`、`null` | 讀取錯誤，與其他欄位寫錯時的錯誤相同 |
  | `"scope_locked": true` | `true` |
  | `"scope_locked": "true"`、`1`、`null` | 讀取錯誤 |

- 新增測試（放在 `payload/src/tests.rs`）：
  - `沒有範圍欄位的清單讀成目前使用者而且不鎖定`：用不含兩個欄位的 JSON 反序列化，得到 `User` 和 `false`。
  - `預設值不寫進清單`：`scope_default` 是 `User`、`scope_locked` 是 `false` 的 `Manifest` 經 `serde_json::to_string`，結果不含 `scope_default` 也不含 `scope_locked`。
  - `整台電腦和鎖定寫得出也讀得回`：`Machine`、`true` 序列化後含 `"scope_default":"machine"` 和 `"scope_locked":true`，反序列化回來相等。
  - `範圍寫錯是讀取錯誤`：上表四種錯誤的 `scope_default` 寫法和三種錯誤的 `scope_locked` 寫法，反序列化都失敗。
  - `帶範圍的負載寫得出也讀得回`：用既有的寫負載與讀負載工具，清單是 `Machine`、`true`，`open` 之後的 `manifest()` 與寫入的相同。

## 2. 打包核心（`builder`）

- `Plan` 在 `round_icon` 之後新增：

  ```rust
  /// 預設的安裝範圍（ADR-0015）。
  pub scope_default: InstallScope,
  /// 是否鎖定範圍。
  pub scope_locked: bool,
  ```

  `build` 建立 `Manifest` 時把這兩個值原樣放進去。

- `BuildConfig` 在 `round_icon` 之後新增同樣的兩個欄位與注釋。`to_plan` 原樣傳入 `Plan`。

- 設定檔（`FileRepr`）在 `round_icon` 之後新增：

  ```rust
  #[serde(default, skip_serializing_if = "is_user")]
  scope_default: InstallScope,
  #[serde(default, skip_serializing_if = "is_false")]
  scope_locked: bool,
  ```

  `is_user`、`is_false` 在 `config.rs` 裡另外寫一份私有函式，不要從 `payload` 匯出。設定檔的 `FORMAT` 不升，因為舊的設定檔讀得懂，而且沒有設定範圍的設定檔存出來與現在完全相同。`load` 和 `save` 原樣讀寫這兩個值。設定檔裡範圍寫錯時（例如 `"scope_default": "all"`），`load` 回傳既有的 `ConfigError::Parse`。

- 新增測試：
  - `config/tests.rs` 的 `範圍存檔再讀回不變`：`Machine`、`true` 的設定 `save` 再 `load`，兩個值相同。
  - `config/tests.rs` 的 `沒有設定範圍的設定檔存出來不含範圍欄位`：預設值的設定 `save` 後，檔案文字不含 `scope_default` 和 `scope_locked`。
  - `config/tests.rs` 的 `舊的設定檔讀成目前使用者而且不鎖定`：手寫一份不含兩個欄位的設定檔 JSON，`load` 後是 `User`、`false`。
  - `config/tests.rs` 的 `設定檔的範圍寫錯是讀取錯誤`：`"scope_default": "all"` 回傳 `ConfigError::Parse`。
  - `tests.rs` 的 `打包時範圍寫進清單`：`Plan` 設 `Machine`、`true`，`build` 之後用 `payload::open` 讀出的清單是 `Machine`、`true`。

## 3. 命令列（`dew-builder.rs`）

- `init` 新增兩個選項：
  - `--scope <user|machine>`：設定預設的範圍。值只接受小寫的 `user` 和 `machine`。其他值是使用錯誤，訊息為「--scope 只能是 user 或 machine」。重複給是既有 `take_opt` 的使用錯誤。沒給時是 `user`。
  - `--lock-scope`：鎖定範圍，用 `take_flag` 取得。沒給時不鎖定。
- `USAGE` 和檔案開頭的注釋都加上 `[--scope <user|machine>] [--lock-scope]`，並在 `init` 的說明加一行：「--scope 設定安裝檔預設的範圍，machine 是裝給整台電腦。--lock-scope 讓安裝的人不能切換範圍。」
- `init` 印出的摘要在「主程式」之後加一行。值是 `user` 且沒有鎖定時印「  範圍       ：目前使用者」。值是 `machine` 時印「  範圍       ：整台電腦」。有鎖定時在後面加「（鎖定）」。
- `build` 不新增選項。範圍只從設定檔讀取。
- 新增測試。若 `crates/builder/tests/` 已經有執行 `dew-builder` 的測試，就照同樣的方式新增。若沒有，就把選項的解析寫成可以單獨測試的函式 `fn parse_scope(v: &str) -> Result<InstallScope, Fail>`，並在 `dew-builder.rs` 裡加 `#[cfg(test)] mod tests`。測試至少涵蓋以下情況：
  - `user` 得到 `User`，`machine` 得到 `Machine`。
  - `Machine`、`all`、空字串都是使用錯誤。
  - 若有整合測試：`init --scope machine --lock-scope` 寫出的設定檔 `load` 後是 `Machine`、`true`。

## 4. 打包工具（`packager/src/form.rs`）

- 表單新增兩個欄位 `scope_default: InstallScope` 和 `scope_locked: bool`。`Form::new` 從設定檔取得，沒有設定檔時是 `User`、`false`。
- `build_config` 建立 `BuildConfig` 時原樣放入這兩個值。
- 本單不新增修改這兩個值的方法，也不改畫面。
- 新增測試 `讀設定檔再存回保留範圍`：用 `Machine`、`true` 的 `BuildConfig` 建立表單，`build_config()` 得到的設定仍是 `Machine`、`true`。

## 5. 其他建立 `Manifest`、`Plan`、`BuildConfig` 的地方

下列位置用結構的字面值建立，新增欄位後無法編譯。每一處都補上 `scope_default: InstallScope::User, scope_locked: false`，不改其他內容：

- `builder/src/id.rs` 第 153 行附近
- `builder/src/bin/dew-builder.rs` 的 `init`（這裡填入選項的值，不是預設值）
- `builder/src/config/tests.rs` 的 `sample`
- `builder/src/tests.rs` 的 `plan`
- `packager/src/form.rs` 的測試 `config`
- `packager/src/make.rs` 的測試 `config`
- `packager/src/view.rs` 第 2867 行附近的測試
- `payload/src/tests.rs` 的 `manifest_for` 和 `with_icon`
- `stub/src/env.rs` 的 `testing::manifest_for`

若編譯器指出其他位置，照同樣方式補上，並在回報中列出。

## 做完長什麼樣子

- 三個自動檢查都通過。
- 上面列出的新測試都存在，名稱可以略有不同，但要在回報中對照列出。
- 既有的測試全部通過，而且斷言沒有被修改。
- 沒有設定範圍時，打包出來的清單 JSON 與修改前完全相同。
- `crates/stub/src/` 只有 `env.rs` 的 `testing::manifest_for` 被修改。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要升負載格式的 `VERSION`，也不要升設定檔的 `FORMAT`。
- 不要在 `stub` 讀取或使用這兩個欄位。
- 不要改打包工具的畫面。
- 不要讓 `dew-builder build` 接受範圍的選項。
- 不要執行任何安裝檔，也不要觸發權限確認視窗。

## 審查時會特別檢查的地方

- 沒有設定範圍時，清單與設定檔都不會多出欄位。
- 範圍寫錯一律是讀取錯誤，不會悄悄當成目前使用者。
- 打包工具讀設定檔再存回時不會遺失這兩個值。
- `--scope` 的錯誤是使用錯誤（結束代碼 2），不是打包失敗。

## 回報時要逐項列出

- 單子沒有寫到、需要自行判斷的每一個地方，以及做了什麼決定。
- 因為新增欄位而修改的每一個字面值位置。
- 新測試的實際名稱與所在檔案。
