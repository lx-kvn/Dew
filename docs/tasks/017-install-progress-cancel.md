# 017：安裝核心回報進度、可以中途取消

- 狀態：待做
- 危險區：是（改的是安裝流程本身，取消要走回滾）
- 建議模型：Opus
- 審查：—（Opus 自己寫）
- 依賴：009
- 相關：ADR-0002（先記再做、回滾）、ADR-0007（未完成標記）、任務單 009、`CONTEXT.md`「回滾」

## 要做什麼

畫面要接上安裝核心，核心缺三樣東西：

1. **回報進度**：`install_with` 多收一個回報進度的參數（例如 `&mut dyn FnMut(Progress)`，`Progress { done_bytes, total_bytes }`）。總量用清單的檔案大小加總（不含 uninstall.exe）；每寫完一塊資料（不是每個檔案，大檔案也要動）就回報一次，回報的頻率自己節流（例如每 64 KB 或每 16 ms 一次），不要讓回報拖慢複製。寫 uninstall.exe、登錄表、捷徑這些收尾步驟不算在總量裡，全部寫完才回報 100%。
2. **中途取消**：多收一個取消旗標（`&AtomicBool`，畫面執行緒會設它）。在每個檔案之間、每一塊資料之間、每個停靠點（現在的 `point()` 那幾個位置）檢查；看到取消就回傳新的錯誤 `InstallError::Cancelled`，**走跟一般失敗完全一樣的回滾路徑**（結果是 `RolledBack { cause: Cancelled, .. }` 或 `RollbackIncomplete { cause: Cancelled, .. }`）。commit 之後就不再理會取消（已經裝好了）。
3. **事先檢查是不是裝過了**：新增唯讀的 `install::check(env, exe) -> Result<Check, InstallError>`，回傳清單（名稱、版本、圖示）、預設安裝目錄、和「已經裝過（附舊版本號）」。畫面一開就要用它決定要顯示拖曳頁還是「已安裝」頁。**這個函式不能有任何副作用**：不收拾上次的、不建資料夾、不寫登錄表；`install` 真的開始時照舊再檢查一次（使用者看畫面的期間狀態可能變了）。

現有的 `install`、`install_logged` 保持原樣（內部傳不回報、不取消），命令列和整合測試不用改。

## 要改的檔案（不在這裡的不要碰）

- `crates/stub/src/install.rs`
- `crates/stub/src/install/tests.rs`
- `crates/stub/src/ops/files.rs`（如果分塊回報要從這裡出來）

## 做完長什麼樣子

- 測試：裝一個多檔案、含一個大檔案（例如 3 MB）的負載，收到的進度只會遞增、最後一次是 total、中間至少有一次停在大檔案中間。
- 測試：在第 N 個檔案時設取消 → 回傳 `RolledBack { cause: Cancelled }`，安裝目錄、解除安裝資料夾、登錄表、捷徑、未完成標記都不在；用好幾個 N（第一個、中間、最後一個、寫 uninstall.exe 之前）各跑一次。
- 測試：一開始就是取消 → 什麼都沒建。
- 測試：`check` 在沒裝過、裝過、有未完成標記三種情況下回傳正確，而且跑完前後暫存根目錄和測試機碼底下一模一樣（列出所有檔案和機碼比對）。
- 三個自動檢查都過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## 不要做的事

- 不要碰畫面（任務單 019、020）。
- 不要做解除安裝的取消（2026-12-13 使用者決定：解除安裝做到一半不取消，做完才關）。
- 不要為了取消另外寫一套還原，一律走現有的回滾。
