# 017：安裝核心回報進度、可以中途取消

- 狀態：完成（見本單 commit）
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

## 結果（2026-12-13）

- 對外多了三樣：`install_watched(env, exe, install_dir, &mut progress, &cancel)`、`check(env, exe)`、`InstallError::Cancelled`（加上 `is_cancelled()`，畫面不用自己拆 `RolledBack` 的 `cause`）。`install`、`install_logged` 沒變。
- 進度：`ops/files.rs` 的 `FileInstaller::with_watch` 在每一批、每個檔案、每一塊（64 KB）之前問一次，回 `false` 就回 `Stopped`，安裝那邊轉成 `Cancelled`。節流在 `install.rs`，最多每 16 ms 報一次（`REPORT_EVERY`）；途中不報 100%，commit 之後才報。
- 取消的時機：一開始、收拾完上次的和檢查完之後（這兩個還沒動手，直接回 `Cancelled`，不回滾），之後每個停靠點和寫檔案的每一塊。commit 之後不理會。
- `check` 的判斷跟安裝開頭一樣：有未完成標記而且日誌不是完整的一次安裝 → `previous_unfinished`、不算裝過（安裝會先還原它，就算登錄表已經寫了）；標記在但日誌已經 commit → 算裝過；上次解除安裝拆到一半 → 不算裝過。預設安裝目錄是 `programs_dir\<folder_name>`。
- 測試：進度嚴格遞增、100% 只有最後一次、3 MB 檔案中間有回報；第 0、2（大檔案）、3、4 個檔案取消、大檔案寫到 1 MB 取消、每個停靠點取消（`after_files` 就是寫 uninstall.exe 之前）都還原乾淨；一開始就取消什麼都沒建也沒回報進度；commit 後才取消照樣裝好；`check` 在沒裝過、裝過、四種當機留下的標記、裝完沒刪標記時都對，前後檔案和測試機碼一模一樣。
- 沒做：寫 uninstall.exe 本身那段（數百 KB）中間不檢查取消，下一個停靠點才停；不算在進度裡，照單子。
