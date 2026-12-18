# 086：程式名稱取不出安裝資料夾名稱時，改用可讀 ID 的最後一段

- 狀態：完成（commit 見 git log 中「任務單 086」）
- 危險區：否
- 建議模型：DeepSeek
- 審查：Opus
- 依賴：083、085
- 相關：任務單 029、ADR-0008、ADR-0011、M5 第三項（找不合理的設計）的第 3 點、CONTEXT.md 的「可讀 ID」「安裝資料夾」

## 要做什麼

安裝資料夾名稱只能用 ASCII 字元（任務單 009、ADR-0008）。打包工具與 `dew-builder init` 從程式名稱取安裝資料夾名稱，程式名稱全是中文時取不出來，就退回 `App`。好幾個中文名稱的程式都會使用同一個 `App` 資料夾。

2026-12-19 使用者決定維持只能用 ASCII 的規則，但退回的名稱改用可讀 ID 的最後一段。可讀 ID 只能用英文字母、數字、「.」和「-」，打包時一定要填寫。例如程式名稱是「霧」、可讀 ID 是 `com.lai.wu` 時，安裝資料夾名稱是 `wu`。可讀 ID 的最後一段也不能用的時候（例如是 Windows 保留的名稱 `con`），才退回 `App`。

保留 ASCII 規則的原因要寫進 ADR-0008（見第 4 節）。

### 1. `builder` 新增兩個函式

`crates/builder/src/name.rs` 新增：

```rust
/// 從可讀 ID 取安裝資料夾名：整理過的可讀 ID（`normalize_readable_id`）最後一個「.」後面那一段，
/// 再照 [`folder_from_name`] 的規則處理。可讀 ID 不合格，或那一段不符合規則，就回傳 `None`。
pub fn folder_from_id(readable_id: &str) -> Option<String>

/// 預設的安裝資料夾名：先從程式名稱取（[`folder_from_name`]），取不出來改用可讀 ID 的最後一段
/// （[`folder_from_id`]），兩個都取不出來用 `App`。
pub fn default_folder_name(name: &str, readable_id: &str) -> String
```

- `folder_from_id` 以 `crate::id::normalize_readable_id` 整理可讀 ID，所以大寫會轉成小寫，前後空白會去掉。
- 可讀 ID 至少有一個「.」（`IdError::NoDot`），開頭和結尾不是「.」，也沒有連續的「..」，所以最後一段一定不是空字串。
- `crates/builder/src/lib.rs` 的 `pub use name::folder_from_name;` 改成 `pub use name::{default_folder_name, folder_from_id, folder_from_name};`。

### 2. 打包工具

`crates/packager/src/form.rs`：

- `auto_folder(name: &str) -> String` 改成 `auto_folder(name: &str, readable_id: &str) -> String`，內容改成呼叫 `builder::default_folder_name(name, readable_id)`。說明改成「從名稱自動算的安裝資料夾名，取不出來改用可讀 ID 的最後一段，再取不出來用 `App`。」
- `Form::folder_name` 改成 `auto_folder(self.name.trim(), &self.id.text)`。
- `Form::new` 判斷設定檔的資料夾名稱是不是自動算的，改成 `c.folder_name != auto_folder(&c.name, &c.readable_id)`。
- `Form::folder_custom` 欄位的說明「沒有就一直跟著名稱算」改成「沒有就一直跟著名稱和可讀 ID 算」。

這樣的判斷會讓舊設定檔照舊使用 `App`。舊版打包工具以「霧」做的設定檔存的是 `folder_name: "App"`，新的自動算法得到 `wu`，兩者不同，所以 `App` 會被當成使用者自己指定的名稱保留下來。下一版安裝檔因此仍然裝在同一個資料夾。這是刻意的行為，測試要確認。

### 3. `dew-builder init`

`crates/builder/src/bin/dew-builder.rs` 決定 `folder_name` 的這段：

```rust
let folder_name = match folder_arg {
    Some(f) => f,
    None => builder::folder_from_name(&name).unwrap_or_else(|| {
        println!("程式名稱取不出安裝資料夾名，用 App；要換名字用 --folder");
        "App".into()
    }),
};
```

改成：

```rust
let folder_name = match folder_arg {
    Some(f) => f,
    None => match builder::folder_from_name(&name) {
        Some(f) => f,
        None => match builder::folder_from_id(&readable_id) {
            Some(f) => {
                println!("程式名稱取不出安裝資料夾名，改用可讀 ID 的最後一段「{f}」；要換名字用 --folder");
                f
            }
            None => {
                println!("程式名稱和可讀 ID 都取不出安裝資料夾名，用 App；要換名字用 --folder");
                "App".into()
            }
        },
    },
};
```

`readable_id` 在這段之前已經算好。如果不是，停下來回報。

### 4. 文件

- `docs/adr/0008-payload-format-v1.md`：在說明 `folder_name` 只能用 ASCII 的地方後面加一段：「安裝資料夾名稱維持只能用 ASCII。被打包的程式不一定能在含有中文的路徑下正常執行，這種問題 Dew 無法處理。程式名稱全是中文時，打包工具改用可讀 ID 的最後一段當安裝資料夾名稱（2026-12-19 決定，任務單 086）。程式名稱仍然照原樣顯示在捷徑和「設定 → 應用程式」中。」
- `docs/roadmap.md` 的「待辦」裡「程式名稱全是中文時，打包工具的安裝資料夾會退回 `App`」那一條刪除。
- `CONTEXT.md` 的「安裝資料夾」詞條如果寫了退回 `App`，改成本張單的規則。沒有寫就不必改。

### 5. 測試

`crates/builder/src/tests.rs` 新增：

| 測試名稱 | 輸入與預期 |
|---|---|
| `可讀_id_取資料夾名` | `folder_from_id("com.lai.wu")` 是 `Some("wu")`。`folder_from_id("  COM.Lai.Wu-2 ")` 是 `Some("wu-2")`。`folder_from_id("com.lai.con")` 是 `None`。`folder_from_id("nodot")` 是 `None`。`folder_from_id("")` 是 `None` |
| `預設資料夾名_名稱優先_再來可讀_id_最後_App` | `default_folder_name("Haze", "com.lai.wu")` 是 `Haze`。`default_folder_name("霧", "com.lai.wu")` 是 `wu`。`default_folder_name("霧", "com.lai.con")` 是 `App`。`default_folder_name("霧", "")` 是 `App` |

`crates/packager/src/form.rs` 的測試：

- 既有的 `資料夾名_設定檔的是自動算的就跟著名稱改` 最後兩行改成：`f.set_name("霧")` 之後 `f.folder_name()` 是 `haze`（設定檔的可讀 ID 是 `com.lai.haze`）。註解改成「名稱取不出資料夾名就用可讀 ID 的最後一段」。
- 新增 `資料夾名_名稱全是中文_用可讀_id_的最後一段`：`Form::new(&scan(&["Haze.exe"]), None)`，`f.set_name("霧")`，這時 `f.folder_name()` 是 `App`（可讀 ID 想不出來，是空字串）。接著 `f.id.user_edit("com.lai.wu")`，`f.folder_name()` 是 `wu`。`f.version = "1".into()` 之後 `f.build_config().unwrap().0.folder_name` 是 `wu`。
- 新增 `資料夾名_舊設定檔存的_App_照留`：`config("com.lai.wu")`，把 `name` 改成 `霧`、`folder_name` 改成 `App`。`Form::new` 之後 `f.folder_name()` 是 `App`。

`crates/builder/tests/cli.rs` 新增 `init_中文名稱用可讀_id_當資料夾名`：照同一個檔案裡既有測試的寫法，以 `init <來源> -o <設定檔> --name 霧 --id com.dewtest.wu` 執行。結束代碼是 0，標準輸出包含「改用可讀 ID 的最後一段「wu」」，讀回的設定檔 `folder_name` 是 `wu`。

## 要改的檔案（不在這裡的不要碰）

- `crates/builder/src/name.rs`
- `crates/builder/src/lib.rs`
- `crates/builder/src/tests.rs`
- `crates/builder/src/bin/dew-builder.rs`
- `crates/builder/tests/cli.rs`
- `crates/packager/src/form.rs`
- `docs/adr/0008-payload-format-v1.md`
- `docs/roadmap.md`（只刪上面那一條待辦）
- `CONTEXT.md`（只在需要時修改）
- `docs/tasks/m5/086-folder-from-readable-id.md`、`docs/tasks/README.md`（狀態）

## 做完長什麼樣子

- 測試模組以外的正式程式碼裡，字串 `"App"` 只出現在 `default_folder_name` 和 `dew-builder.rs`，`crates/packager/src` 的正式程式碼裡沒有。
- `payload` 的 `check_folder_name` 沒有被修改，安裝資料夾名稱仍然只能用 ASCII。
- 四個自動檢查都通過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --workspace --exclude stub
cargo test --locked -p stub -- --test-threads=1
```

## 不要做的事

- 不要改 `crates/payload/`。
- 不要改 `folder_from_name` 的規則。
- 不要改打包工具的畫面或版面。
- 不要把可讀 ID 的最後一段改成大寫開頭。
- 單子沒有寫到、需要自行判斷的地方，在回報中逐項列出，不要默默決定。

### 審查

- Opus 看過 diff，並自己重跑四個自動檢查，全部通過。builder 的單元測試從 74 個增加到 76 個，命令列測試從 12 個增加到 13 個，packager 的測試從 80 個增加到 82 個。
- 單子指定的兩個測試名稱含大寫的 `App`，會觸發 clippy 的 `non_snake_case` 警告，所以實作的模型把名稱裡的 `App` 改成小寫 `app`。測試內容不變。
- 既有測試 `組出打包設定和版本` 原本預期名稱「霧」、可讀 ID `com.lai.fog` 時資料夾名稱是 `App`，依新規則改成 `fog`。單子沒有點名這個測試。
- `CONTEXT.md` 沒有寫到退回 `App` 的規則，所以沒有修改。
