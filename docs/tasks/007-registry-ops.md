# 007：登錄表操作——建機碼、寫值、記下舊值

- 狀態：待做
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

## 要跑的指令

同 001。

## 不要做的事

- **不要碰 `TestEnv` 測試機碼以外的任何登錄表**，連讀都不要（測試裡）。
- 不要用 `RegDeleteTreeW`（除了 001 的測試清理）。
- 不要在這裡決定要寫哪些值（那是 009）。
