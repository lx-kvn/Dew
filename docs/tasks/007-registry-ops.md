# 007：登錄表操作——建機碼、寫值、記下舊值

- 狀態：完成（見 git log 中「feat(ops): 登錄表操作」那筆）
- 危險區：**是**
- 建議模型：Sonnet
- 審查：Opus
- 依賴：003、005
- 相關：ADR-0002、ADR-0006

## 要做什麼

寫「新增或移除程式」清單要用的登錄表資訊。每個動作先經過日誌記下來才做。

## 要改的檔案

- 新增 `crates/stub/src/ops/registry.rs`
- `crates/stub/Cargo.toml`：`windows` 加 `Win32_System_Registry` feature

## 規格

```rust
pub struct RegistryWriter<'a> { journal: &'a mut JournalWriter }

impl RegistryWriter<'_> {
    /// 機碼不存在才建，而且建之前先 record(reg_create_key)。
    /// 上層機碼不存在的話，從最上面那層缺的開始，一層一層記、一層一層建。
    pub fn ensure_key(&mut self, key: &str) -> Result<()>;
    /// 先讀舊值（沒有就是 None），record(reg_set_value { prev }) 成功後才寫。
    pub fn set_string(&mut self, key: &str, name: &str, value: &str) -> Result<()>;
    pub fn set_dword(&mut self, key: &str, name: &str, value: u32) -> Result<()>;
}
```

- `root` 固定 `HKCU`（ADR-0006）。`key` 一律是相對 `HKCU` 的路徑。
- 舊值照原樣保存：型別（`REG_SZ`、`REG_EXPAND_SZ`、`REG_DWORD`…）＋原始 bytes，base64 放進日誌（003 的格式）。
- 開機碼用 `KEY_WOW64_64KEY`（64 位元程式也明寫，之後 32 位元版不會跑錯位置）。

### 005 那邊需要的還原函式

005 的表格裡 `reg_set_value`、`reg_create_key` 的還原，實際呼叫的 Windows 函式寫在這裡，給 005 用：

```rust
pub fn restore_value(key: &str, name: &str, prev: Option<&RegValue>) -> Result<Outcome>;
pub fn delete_key_if_empty(key: &str) -> Result<Outcome>;  // RegDeleteKeyExW，有子機碼或值就不刪
```

如果 005 已經先寫了自己的版本，改成呼叫這裡的，不要留兩份。

## 做完長什麼樣子

全部在 `TestEnv` 的測試機碼底下：

- `ensure_key("a\\b\\c")`（三層都不存在）→ 日誌依序記 a、a\b、a\b\c；`Rollback` 後三層都消失。
- 其中 `a` 原本就存在 → 只記 b、c；回滾後 `a` 還在。
- `set_string` 蓋掉一個原本的 `REG_EXPAND_SZ` 值 → 回滾後型別和內容都跟原本一樣。
- 寫一個原本沒有的值 → 回滾後值消失。
- 使用者另外在 `a\b\c` 加了一個值 → `Uninstall` 後 `a\b\c` 留下（不空）。
- 故意失敗：第 N 個動作失敗，接著 `Rollback`，測試機碼底下跟開始前一模一樣（逐一比對所有值）。

## 目前程式的樣子（2026-12-12 Opus 補，做之前先看）

- `crates/stub/src/ops/registry.rs` **已經存在**（005 寫的），裡面有：`Key`（會自己關的機碼）、`open(key, access) -> io::Result<Option<Key>>`（自動加 `KEY_WOW64_64KEY`，不存在回 `None`）、`key_exists`、`read_value(key, name) -> io::Result<Option<RegValue>>`、`read_value_in(&Key, name)`、`restore_value`、`delete_key_if_empty`、`win_err`。`RegistryWriter` 加在同一個檔案，用這些函式，不要重寫一份。
- `Cargo.toml` 的 `Win32_System_Registry` 已經有了，不用改。
- `Outcome`、`Why` 在 `crate::undo`。`undo` 已經在呼叫 `registry::restore_value`、`registry::delete_key_if_empty`。
- 日誌：`crate::journal::{JournalWriter, Op, RegRoot, RegValue}`；`Op::RegCreateKey { root: RegRoot::Hkcu, key }`、`Op::RegSetValue { root, key, name, prev: Option<RegValue> }`；`RegValue { kind: u32, data: Vec<u8> }`。
- `RegistryWriter` 的 `Result` 用 `io::Result`。值的名稱 `""` 是機碼的預設值，也要能用。
- `REG_SZ` 的資料是 UTF-16LE **含結尾的 0**；`REG_DWORD` 是 4 bytes little-endian。
- **允許的根**：還原時機碼一定要在 `uninstall_key_parent\<App ID>` 底下（`AllowedRoots::uninstall_key()` 會給這個字串），所以測試裡的 `a\b\c` 要放在它底下，例如 `format!(r"{}\a\b\c", roots.uninstall_key())`；「`a` 原本就存在」那條，就先自己建好 `…\<App ID>\a`。`TestEnv` 已經先建好 `<測試機碼>\Uninstall`（正式環境的 Uninstall 也一定存在），`<App ID>` 這層不存在。
- 回滾（測試用）：`AllowedRoots::for_run(&t.env, &t.env.programs_dir.join("Foo"), APP_ID)`（安裝目錄不用真的存在），日誌放在 `t.root` 底下任意位置就行，`crate::undo::undo(&runs, Mode::Rollback, &roots)`。
- 「跟開始前一模一樣」：自己寫一個測試小工具，用 `RegEnumKeyExW`／`RegEnumValueW` 把 `t.reg_root` 底下整棵樹（機碼、值的名稱、型別、資料）讀成一個可以比較的結構，前後比對。
- 故意失敗：`#[cfg(test)]` 的欄位，第 N 個有副作用的動作回傳錯誤，不要用全域變數。

## 要跑的指令

同 001。

## 不要做的事

- **不要碰 `TestEnv` 測試機碼以外的任何登錄表**，連讀都不要（測試裡）。
- 不要用 `RegDeleteTreeW`（除了 001 的測試清理）。
- 不要在這裡決定要寫哪些值（那是 009）。

## 做完的紀錄

Sonnet 實作，Opus 審過 diff、跑過三個檢查。

- `RegistryWriter::new(&mut JournalWriter)`、`ensure_key`、`set_string`、`set_dword`，都回 `io::Result`。值的名稱 `""`（預設值）可以用。
- `ensure_key`：缺的層（由淺到深）**一次記成一批**，再一層一層建。單子寫「一層一層記」，結果一樣、少幾次寫進硬碟。
- `set_*` 不會自己建機碼，機碼不存在回 `NotFound`、什麼都不記。
- 機碼路徑、值名稱的寫法不對（空層、開頭結尾 `\`、NUL）回 `InvalidInput`。
- 故意失敗跟 006 同一套（動作前、動作後各一輪），每一輪回滾後把整棵測試機碼讀出來跟開始前比對，完全一樣。
- 測試 8 個。
