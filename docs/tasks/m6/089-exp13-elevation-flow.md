# 089：實驗 13，比較三種提升權限的流程

- 狀態：完成（程式 3770310，手測紀錄 721d2ff。流程 c 沒有手測，因為使用者看過 a、b 後決定採用 b）
- 危險區：否。這是 `experiments/` 裡的獨立專案，不改 `crates/` 底下的任何檔案。
- 建議模型：Sonnet
- 審查：Opus
- 依賴：無
- 相關：ADR-0006、路線圖 M6「裝給整台電腦」、CONTEXT.md 的「安裝範圍」「允許的根」

## 要做什麼

M6 第一項要決定三件事：權限確認視窗（UAC）出現的時機、提升權限的方式、安裝畫面上切換範圍的選項的樣子。使用者偏好親手操作雛形後再決定，所以本實驗以實驗 05 的安裝畫面雛形為基礎，做出三種流程讓使用者比較。安裝本身仍然是假的，只有為了證明權限確實提升，才會寫一個記號檔和一個登錄值，兩者都使用測試名稱 `DewTest13`，並提供清除的指令。

### 1. 建立專案

- 把 `experiments/05-setup-ui-prototype/` 整個複製到 `experiments/13-elevation/`，包含 `src/`、`assets/`（若存在）、`Cargo.toml`、`Cargo.lock`，不複製 `results/` 和 05 的 `README.md`。
- `Cargo.toml` 的套件名稱改為 `elev13`。需要的 `windows` 功能可以自行增加，例如 `Win32_Security`、`Win32_System_Pipes`、`Win32_System_Ole`、`Win32_System_Variant`、`Win32_Storage_FileSystem`。增加了哪些要在回報中列出。
- 不加入 workspace。編譯產物照 `experiments/.cargo/config.toml` 放在 repo 外面。
- 實驗 05 原有的按鍵（`1`～`9`、`Q` `W` `E`、`F`、`K`、`D`、`M`、`S`、`Enter`、`Tab`）和參數全部保留。

### 2. 新的命令列參數

| 參數 | 意思 | 預設 |
|---|---|---|
| `--flow a` ／ `--flow b` ／ `--flow c` | 選擇流程，見第 4 節 | `b` |
| `--scope user` ／ `--scope machine` | 啟動時的範圍 | `user` |
| `--lock` | 鎖定範圍，不顯示切換範圍的選項 | 不鎖定 |
| `--log <檔案>` | 事件紀錄寫到哪個檔案，以附加的方式寫入 | 沒有給就不寫 |
| `--cleanup` | 清除本實驗寫過的記號，見第 7 節，做完就結束，不開視窗 | |
| `--show-token` | 只顯示一個訊息方塊，列出本程式的權限資訊，見第 6 節 | |

下面幾個參數只給程式自己啟動自己時使用，使用者不會直接輸入：

| 參數 | 意思 |
|---|---|
| `--worker <管道名稱> <UI 的 pid>` | 流程 b 的寫檔程式，見第 4 節 |
| `--resume-installing` | 流程 a 重新啟動後直接進入安裝中的畫面 |
| `--ready-event <名稱>` | 流程 a、c 重新啟動後，視窗顯示時要設定的事件名稱 |

自己啟動自己時，`--flow`、`--scope`、`--lock`、`--log`、`--icon`、`--dark` ／ `--light` 要原樣傳下去。

### 3. 切換範圍的選項

- 位置在拖曳頁，拖曳區的下方，水平置中。有 `--lock` 時不畫。
- 外觀是一個勾選框，後面接 UAC 盾牌圖示和文字「供此電腦的所有使用者使用」。盾牌圖示以 `SHGetStockIconInfo(SIID_SHIELD, SHGSI_ICON | SHGSI_SMALLICON)` 取得，轉成 Direct2D 點陣圖的方式照 `gfx.rs` 既有的 `stock_icon`。盾牌永遠顯示，因為 Windows 慣例是在需要提升權限的控制項旁邊顯示盾牌。
- 勾選框自己畫：未勾選時是圓角方框，勾選時以強調色填滿並畫白色勾號。顏色從 `Theme` 既有的顏色挑，深色和淺色都要看得清楚。
- 按一下勾選框或文字就切換範圍。滑鼠移到上面時游標改為手形。按 `U` 鍵也可以切換。
- 範圍是整台電腦時，拖曳區上方顯示的安裝位置文字（若實驗 05 有顯示）改為 `Program Files` 底下的路徑。實驗 05 沒有顯示安裝位置時不必新增，在回報中說明。
- 流程 c 的未提升程式在使用者勾選時，要立刻以第 4 節流程 c 的方式重新啟動。已提升的程式取消勾選時不重新啟動，只把範圍改回目前使用者。

### 4. 三種流程

範圍是目前使用者時，三種流程都與實驗 05 相同，不提升權限，只多寫第 5 節的記號。以下只說明範圍是整台電腦的情況。

**流程 a：拖進資料夾後，整支程式以系統管理員身分重新啟動。**

1. 使用者把圖示放進資料夾的那一刻，在背景執行緒呼叫 `ShellExecuteExW`，`lpVerb` 為 `runas`，`lpFile` 為自己的 exe 路徑（`GetModuleFileNameW`），參數加上 `--resume-installing --ready-event <名稱>`，`hwnd` 填主視窗，`fMask` 包含 `SEE_MASK_NOCLOSEPROCESS`。事件名稱為 `Local\DewExp13Ready-<自己的 pid>`，呼叫前先以 `CreateEventW`（手動重設、初始未設定）建立。
2. UI 執行緒在等待期間照常繪製。圖示停在資料夾裡，安裝位置下方顯示「正在等待系統管理員權限…」。
3. 成功時，原本的程式等待事件，最多 10 秒。事件被設定後，原本的程式關閉視窗並結束。超過 10 秒還沒設定時，顯示失敗頁，標題「無法開始安裝」。
4. 重新啟動的程式略過拖曳頁，直接進入安裝中的畫面並開始假安裝，第一次顯示視窗後立刻設定事件。
5. 失敗的處理見本節最後的「共同的錯誤處理」。

**流程 b：UI 不提升，只讓寫檔的程式以系統管理員身分執行。**

1. 放進資料夾的那一刻，UI 建立具名管道 `\\.\pipe\DewExp13-<UI 的 pid>-<16 位十六進位亂數>`，設定為 `PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED`、`PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS`、最多 1 個連線。亂數以 `BCryptGenRandom` 或 `ProcessPrng` 產生，不能用時間戳記。
2. 在背景執行緒呼叫 `ShellExecuteExW`，`runas`，參數為 `--worker <管道名稱> <UI 的 pid>` 加上第 2 節要傳下去的參數，`hwnd` 填主視窗，`fMask` 包含 `SEE_MASK_NOCLOSEPROCESS`。
3. 成功後，背景執行緒等待連線，最多 30 秒。連上後以 `GetNamedPipeClientProcessId` 取得對方的 pid，與 `GetProcessId(hProcess)` 比對。兩者不同時中斷連線，顯示失敗頁，標題「無法開始安裝」。
4. 寫檔程式不檢查自己的父程序，因為經過提升後，父程序不是 UI。寫檔程式以 `CreateFileW`（`GENERIC_WRITE`）連上管道，只做第 5 節的記號和假的進度。管道的方向是 UI 只收、寫檔程式只送，寫檔程式不從管道讀取任何資料。
5. 寫檔程式透過管道送出文字行，每行以 `\n` 結尾：
   - `p <0～1000>`：進度。假安裝的時間照 UI 目前的 `Q` `W` `E` 設定，由 UI 在命令列以 `--ms <毫秒>` 傳給寫檔程式。這是第 2 節沒有列出的參數，也要加上。
   - `ok`：完成。
   - `err <數字> <文字>`：失敗。
6. UI 收到 `ok` 時顯示完成頁。收到 `err` 時顯示失敗頁。管道在收到 `ok` 或 `err` 之前就關閉時，顯示失敗頁，標題「安裝未完成」。
7. 寫檔程式沒有視窗，做完就結束。

**流程 c：開啟安裝檔時就提升權限。**

1. 程式啟動時，若範圍是整台電腦而且自己沒有提升，在建立視窗之前就以 `runas` 重新啟動自己，參數加上 `--ready-event <名稱>`。這時沒有主視窗，`hwnd` 填 `NULL`。等事件的方式與流程 a 相同，等到後原本的程式直接結束。
2. 使用者拒絕時，原本的程式改以目前使用者的範圍開啟視窗，切換範圍的選項取消勾選，並在選項下方顯示「未取得系統管理員權限。」。
3. 已提升的程式照實驗 05 的流程進行，拖進資料夾後在自己的程序裡做第 5 節的記號和假安裝。
4. 執行中切換範圍的規則見第 3 節。

**共同的錯誤處理（三種流程都適用）：**

| 情況 | 判斷方式 | 畫面 |
|---|---|---|
| 使用者在權限確認視窗按「否」 | `ShellExecuteExW` 失敗，`GetLastError` 為 `ERROR_CANCELLED`（1223） | 圖示回到原位，回到拖曳頁，選項下方顯示「未取得系統管理員權限。」。這行字在下一次拖曳開始時消失 |
| 其他啟動失敗 | `ShellExecuteExW` 失敗，其他錯誤碼 | 失敗頁，標題「無法開始安裝」，說明文字「錯誤代碼 <數字>」 |
| `GetLastError` 為 0 或讀不到 | 同上 | 當成其他啟動失敗，不當成使用者拒絕 |

### 5. 證明權限的記號

安裝完成前，負責寫檔的那一方要寫下記號。範圍是整台電腦時：

- 檔案 `<FOLDERID_ProgramFiles>\DewTest13\marker.txt`，內容是一行目前時間（`SystemTime` 轉成自 1970 年起的秒數即可）。資料夾不存在就建立。`FOLDERID_ProgramFiles` 以 `SHGetKnownFolderPath` 取得，不能寫死。
- 登錄值 `HKLM\Software\DewTest13` 的 `Marker`，`REG_SZ`，內容同上。開啟機碼時加上 `KEY_WOW64_64KEY`。

範圍是目前使用者時，檔案改為 `<FOLDERID_LocalAppData>\Programs\DewTest13\marker.txt`，登錄值改為 `HKCU\Software\DewTest13` 的 `Marker`。

寫入失敗時，假安裝以失敗結束，失敗頁的說明文字為「錯誤代碼 <數字>」。記號以外的任何位置都不能寫入。

### 6. 「開啟」按鈕與權限資訊

- 完成頁的「開啟」按鈕原本不做事或只是關閉。本實驗改為啟動自己的 exe 並加上 `--show-token`。
- `--show-token` 的程式以 `MessageBoxW` 顯示下列資訊，每項一行，然後結束：
  - 是否已提升：`GetTokenInformation(TokenElevation)`。
  - 完整性等級：`GetTokenInformation(TokenIntegrityLevel)`，顯示 `Medium`、`High` 或 RID 的數字。
  - 使用者名稱：`GetUserNameW`。
  - `FOLDERID_LocalAppData` 的路徑。
- 啟動方式有兩種，按 `L` 鍵在「自動」「直接」「透過檔案總管」三種設定之間循環，目前的設定以小字顯示在視窗左下角：
  - 直接：`ShellExecuteExW`，`open`。
  - 透過檔案總管：以 `IShellWindows::FindWindowSW`（`SWC_DESKTOP`、`SWFO_NEEDDISPATCH`）取得桌面，`IServiceProvider::QueryService(SID_STopLevelBrowser)` 取得 `IShellBrowser`，`QueryActiveShellView`，`GetItemObject(SVGIO_BACKGROUND)` 取得 `IShellFolderViewDual`，再取 `Application` 得到 `IShellDispatch2`，呼叫 `ShellExecute`。這樣啟動的程式會以檔案總管的權限執行。
  - 自動：自己已提升時用「透過檔案總管」，否則用「直接」。預設是自動。
- 透過檔案總管失敗時（例如檔案總管沒有在執行），不要改用直接啟動，而是在完成頁的說明文字顯示「無法開啟。錯誤代碼 <HRESULT 十六進位>」。

### 7. `--cleanup`

- 依序處理四個位置：兩個 `marker.txt`、兩個 `DewTest13` 資料夾、兩個 `Software\DewTest13` 機碼。
- 只刪 `marker.txt` 這個檔名。資料夾只在刪完 `marker.txt` 後是空的才以 `RemoveDirectoryW` 刪除，不能遞迴刪除。機碼以 `RegDeleteKeyExW`（`KEY_WOW64_64KEY`）刪除，裡面有子機碼時會失敗，失敗就照實回報，不改用遞迴刪除。
- 若整台電腦的檔案或機碼存在而自己沒有提升，以 `runas` 啟動自己並加上 `--cleanup`，等它結束後再結束。使用者拒絕時印出「未清除 Program Files 與 HKLM 的記號」。
- 每個位置的結果印在標準輸出，格式為 `已刪除 <位置>`、`不存在 <位置>` 或 `失敗 <位置> <錯誤碼>`。因為是視窗程式，標準輸出可能看不到，所以同時寫進 `--log`（有給的話），並在結束前以 `MessageBoxW` 顯示同樣的內容。

### 8. 事件紀錄

有 `--log` 時，每個事件寫一行：`<自程式啟動起的毫秒> <pid> <角色> <事件> <細節>`。角色是 `ui`、`ui-elevated`、`worker`、`show-token`、`cleanup` 其中之一。至少要記下列事件：

- `start`：細節為是否已提升、完整性等級、使用者名稱、`LocalAppData` 路徑。
- `drop`、`shellexecute-call`、`shellexecute-return <成功或錯誤碼>`。
- 流程 a、c：`ready-set`（新程式）、`ready-wait-done`（舊程式）、`exit`。
- 流程 b：`pipe-connected <對方 pid>`、`pid-match <是或否>`、`first-progress`、`done`。
- `foreground <是或否>`：在 `shellexecute-return` 之後 500 ms，以及流程 a、c 的新視窗第一次顯示後 500 ms，記下 `GetForegroundWindow()` 是不是自己的主視窗。
- `marker <位置> <成功或錯誤碼>`。
- `launch <直接或透過檔案總管> <結果>`。

毫秒的計時照實驗 05 的 `ms_since_process_start`。不同程序的時間起點不同，所以另外在每行最前面加上 `GetSystemTimePreciseAsFileTime` 換算的毫秒，讓不同程序的事件可以排序。

### 9. 檔名帶 setup 時會不會自動要求權限

Windows 會對檔名含有 `setup`、`install` 等字的程式自動要求系統管理員權限（安裝程式偵測），但官方文件說這只適用於 32 位元、沒有宣告執行層級的程式。Dew 的 stub 是 64 位元，也沒有宣告。本實驗只需要在 README 寫下手測的步驟，由使用者執行：把 `elev13.exe` 複製一份並改名為 `Haze-1.0-setup.exe`，雙擊後觀察是否跳出權限確認視窗。不要為此加入 manifest。

### 10. README

照「實驗守則」寫 `experiments/13-elevation/README.md`，包含日期、環境、怎麼跑、參數和按鍵表、跟正式程式不一樣的地方。結果表格先留空，列出下面的手測項目，由使用者填寫：

| 流程 | 要看的事 |
|---|---|
| a、b、c | 權限確認視窗出現的時機和位置，是否在最前面，或只在工作列閃爍 |
| a、b、c | 按「是」之後，安裝畫面是否回到最前面 |
| a、c | 重新啟動時視窗是否閃一下，位置是否改變 |
| a、c | 已提升的視窗裡拖曳圖示是否正常 |
| a、b、c | 按「否」之後畫面的反應 |
| a、b、c | 「開啟」三種設定下，`--show-token` 顯示的是否已提升 |
| 全部 | 切換範圍的選項的位置、文字和外觀 |
| 第 9 節 | 改名成 `Haze-1.0-setup.exe` 後是否跳出權限確認視窗 |

另外寫出建議的手測指令，所有 `--log` 都放在 `../實驗/13-輸出/`（相對 repo 根目錄），並在最後提醒執行 `--cleanup`。

### 11. 補充：流程 b 按「是」之後把安裝畫面拉回最前面（2026-12-19 手測後追加）

使用者手測時發現，流程 b 按下權限確認視窗的「是」之後，安裝畫面會跑到其他視窗後面，紀錄為 `foreground 否`。推測的原因是系統把前景的權利交給了新啟動的寫檔程式，而寫檔程式沒有視窗。本節加入兩種修正方式，以 `G` 鍵切換，讓使用者比較。目前的方式以小字附在視窗左下角既有的小字後面，例如「前景：交還」。

- **交還（預設）**：寫檔程式連上管道、核對完 UI 的 pid 之後，在寫記號之前呼叫 `AllowSetForegroundWindow(<UI 的 pid>)`，然後送出一行 `fg`。UI 收到 `fg` 時，在 UI 執行緒呼叫 `SetForegroundWindow(主視窗)`。背景執行緒收到 `fg` 時要以 `PostMessageW` 通知 UI 執行緒，不能在背景執行緒直接呼叫。
- **代拉**：UI 在命令列多傳 `--ui-hwnd <主視窗代碼的十進位數字>`。寫檔程式連上管道、核對完 UI 的 pid 之後，在寫記號之前直接呼叫 `SetForegroundWindow(該代碼)`，不送 `fg`。
- 兩種方式只用在流程 b。流程 a、c 不變。
- `G` 鍵的設定要在拖曳之前切換，等待權限期間按 `G` 不生效。
- 新增事件紀錄：寫檔程式記 `allow-fg <成功或錯誤碼>` 或 `set-fg-remote <成功或失敗>`，UI 記 `set-fg <成功或失敗>`。`SetForegroundWindow` 回傳 `false` 時，細節寫 `失敗`，並附上 `GetLastError` 的值。
- 既有的 `foreground` 檢查不變，仍在 `shellexecute-return` 之後 500 ms 記一次。另外在 UI 收到 `fg`（交還）或收到第一個 `p`（代拉）之後 500 ms 再記一次，細節為 `foreground 是或否 (after-fix)`。
- `fg` 是新的管道訊息，UI 收到其他不認得的行時照舊忽略。
- README 的結果表格新增一列「流程 b 修正後，按「是」之後安裝畫面是否回到最前面」，分「交還」「代拉」兩欄，留空給使用者填。

### 12. 補充：流程 b 暫時置頂（2026-12-19 手測後追加）

第 11 節的兩種做法都讓安裝畫面回到最前面，但紀錄顯示 `shellexecute-return` 到 `set-fg` 之間有 30～45 ms，使用者看得出安裝畫面先被其他視窗蓋住再回來。本節加入「暫時置頂」，讓使用者比較閃動是否消失。

- 新增 `T` 鍵，切換「暫時置頂」開或關，預設為開。狀態以「置頂：開」或「置頂：關」附在左下角小字的最後面。等待權限期間按 `T` 不生效。
- 只用在流程 b，而且只在範圍是整台電腦、要呼叫 `runas` 時生效。
- 開啟時，UI 在背景執行緒呼叫 `ShellExecuteExW` 之前，先在 UI 執行緒呼叫 `SetWindowPos(主視窗, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)`，記 `topmost-on <成功或失敗>`。
- 取消置頂的時機與方式：`SetWindowPos(主視窗, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)`，記 `topmost-off <原因>`。原因是下列其中一個，先發生的那一個觸發，之後不再重複：
  - `fg`：交還模式下，UI 執行緒處理完 `WM_E_FG` 的 `SetForegroundWindow` 之後。
  - `progress`：代拉模式下，UI 執行緒收到第一個進度之後。
  - `denied`：使用者按「否」。
  - `fail`：任何失敗，包含管道在收到 `ok` 或 `err` 之前關閉。
  - `done`：收到 `ok`。這是保險，正常情況下前面已經取消。
  - `timeout`：`SetWindowPos(HWND_TOPMOST)` 之後 10 秒仍然沒有取消時，由計時器取消。
- 不論哪一條路徑，視窗關閉前一定已經取消置頂。
- README 的「建議的手測指令」新增一個對照組，請使用者在 PowerShell 執行 `Start-Process notepad -Verb RunAs`，按「是」，觀察權限確認視窗結束時螢幕閃動的樣子，與流程 b 比較。執行後請使用者自己關掉記事本。
- README 的結果表格新增一列「流程 b 暫時置頂時，按「是」之後安裝畫面是否閃動」，分「置頂：開」「置頂：關」「記事本對照」三欄，留空。

## 要改的檔案（不在這裡的不要碰）

- 新增 `experiments/13-elevation/` 底下的所有檔案。
- 不修改 `crates/`、`docs/`、其他實驗和任何設定檔。

## 做完長什麼樣子（可以檢查的條件）

- 在 `experiments/13-elevation/` 執行 `cargo build --release` 成功，沒有警告。
- `cargo clippy --release -- -D warnings` 通過。
- 範圍是目前使用者時，三種流程都不會跳出權限確認視窗，記號寫在 `LocalAppData` 和 `HKCU`。
- `--cleanup` 只會刪除第 7 節列出的位置。
- README 包含第 10 節的內容。

## 要跑的指令

```
cd experiments/13-elevation
cargo fmt
cargo build --release
cargo clippy --release -- -D warnings
```

不要自己執行需要權限確認視窗的流程，那要由使用者手測。可以執行範圍是目前使用者的流程確認記號的位置，執行後要跑 `--cleanup`。

## 不要做的事

- 不要寫入第 5 節以外的位置，不要刪除第 7 節以外的東西。
- 不要嵌入 manifest，也不要改變程式的執行層級。
- 不要以 UI Automation 或任何方式代按權限確認視窗。
- 不要 commit。

## 回報時要列出的事

- 單子沒有寫到、自行決定的地方，逐項列出。
- 增加了哪些 `windows` 功能。
- 實驗 05 有沒有顯示安裝位置，第 3 節的路徑文字怎麼處理。
- 「透過檔案總管」那條路是否編譯成功並用目前使用者的範圍試過一次。
