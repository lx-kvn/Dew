# 032：可讀 ID：檢查、建議值、算出 App ID

- 狀態：待做
- 危險區：否（不刪東西）。但算法一旦發佈就永遠不能改，改了等於所有程式換身分，所以由 Opus 寫
- 建議模型：Opus
- 審查：Opus 自己
- 依賴：030
- 相關：ADR-0011、ADR-0008（`app_id` 格式）、CONTEXT.md「可讀 ID」「程式識別碼」

## 要做什麼

照 ADR-0011 在 `builder` 裡做：

1. `pub fn normalize_readable_id(s: &str) -> Result<String, IdError>`：去前後空白、大寫轉小寫，再檢查：只能有 `a-z`、`0-9`、`.`、`-`；至少一個 `.`；長度 3～100；開頭結尾不能是 `.` 或 `-`；不能有連續的 `..`。錯誤訊息用繁體中文、講到哪一條沒過。
2. `pub fn app_id_from(readable: &str) -> String`：輸入必須是 normalize 過的。`SHA-256("dew-app-id-v1:" + readable)` 取前 16 個位元組，寫成 32 個小寫十六進位字元。SHA-256 用 Windows 內建的 BCrypt（`BCryptHash` 或 `BCryptCreateHash`），不加新套件。
3. `pub fn suggest_readable_id(publisher: &str, name: &str) -> Option<String>`：兩個都各自轉成「只留英文字母和數字、空白和其他符號換成 `-`、連續 `-` 合成一個、頭尾去掉 `-`、轉小寫」；兩個都轉得出東西 → `com.{發行者}.{名稱}`；任何一個轉不出（空的、全中文）→ `None`，不猜。
4. 測試：
   - **固定測試值**：至少三組可讀 ID → App ID 寫死在測試裡（例如 `com.lai.haze`），另外用一個獨立工具（例如 PowerShell 的 `Get-FileHash` 對字串算）核對過一次，核對方法寫在本單「結果」。這些測試以後不准改。
   - 算出來的 App ID 一定通過 `Manifest::validate` 對 `app_id` 的檢查。
   - normalize 的每一條規則都有過和不過的例子。
   - 建議值：`("Lai", "Haze")` → `com.lai.haze`；`("", "Haze")` → `None`；`("霧", "Haze")` → `None`；`("Lai Xuan", "My App 2")` → `com.lai-xuan.my-app-2`。

## 要改的檔案（不在這裡的不要碰）

- `crates/builder/**`
- 紀錄：本單、`docs/tasks/README.md`

## 做完長什麼樣子

- 上面的測試都有、都過，三個自動檢查都過。

## 不要做的事

- 不改 ADR-0011 的算法或規則；覺得規則有問題就停下來回報。
- 不做設定檔、不做畫面。
