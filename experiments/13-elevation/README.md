# 實驗 13：比較三種提升權限的流程

- 日期：2026-12-19
- 環境：Windows 11 Pro 26300、Rust 1.93、`windows` crate 0.62、MSVC
- 對應任務單：`docs/tasks/m6/089-exp13-elevation-flow.md`
- 目的：路線圖 M6 的「裝給整台電腦」要先決定三件事：權限確認視窗（UAC）出現的時機、提升權限的方式、安裝畫面上切換範圍的選項長什麼樣子。本實驗以實驗 05 的安裝畫面雛形為基礎，做出三種流程，由使用者親手操作後比較。

安裝本身仍然是假的。為了證明權限確實提升，只有下列兩個位置會被寫入，兩者都使用測試名稱 `DewTest13`，`--cleanup` 可以清除：

| 範圍 | 記號檔 | 登錄值 |
|---|---|---|
| 目前使用者 | `%LOCALAPPDATA%\Programs\DewTest13\marker.txt` | `HKCU\Software\DewTest13` 的 `Marker`（`REG_SZ`） |
| 整台電腦 | `%ProgramFiles%\DewTest13\marker.txt` | `HKLM\Software\DewTest13` 的 `Marker`（`REG_SZ`，64 位元檢視） |

內容是寫入當下自 1970 年起算的秒數。資料夾路徑一律由 `SHGetKnownFolderPath` 取得，沒有寫死。

## 三種流程

只有範圍選「供此電腦的所有使用者使用」時，三種流程才有差別。範圍是目前使用者時，三種流程都不會提升權限。

| 流程 | 權限確認視窗出現的時機 | 提升的是什麼 |
|---|---|---|
| a | 把圖示放進資料夾的那一刻 | 整支程式以系統管理員身分重新啟動，新程式略過拖曳頁，直接進入安裝中的畫面。舊程式等到新程式顯示視窗後才結束 |
| b | 把圖示放進資料夾的那一刻 | 只有寫檔的程式（`--worker`）以系統管理員身分執行，畫面仍由未提升的 UI 負責，兩者以具名管道溝通 |
| c | 開啟安裝檔時（命令列給了 `--scope machine`），或執行中勾選選項的當下 | 整支程式在使用者看到視窗之前就以系統管理員身分重新啟動，之後的拖曳和安裝都在提升後的程序裡進行 |

流程 b 的管道：UI 建立 `\\.\pipe\DewExp13-<UI 的 pid>-<16 位十六進位亂數>`，只允許一個連線、只收不送、拒絕遠端連線。UI 以 `GetNamedPipeClientProcessId` 核對連上來的程序是不是自己剛啟動的那個。寫檔程式也以 `GetNamedPipeServerProcessId` 核對管道另一端是不是啟動自己的 UI。管道裡傳的是文字行：`p <0～1000>`、`ok`、`err <數字> <文字>`、`fg`（交還前景，見下面「流程 b 的前景修正」）。UI 收到不認得的行時照舊忽略。

## 怎麼跑

```
cd experiments/13-elevation
cargo build --release
```

exe 在 `../編譯產物/cargo-target-exp/release/elev13.exe`（相對 repo 根目錄）。

### 參數

| 參數 | 意思 | 預設 |
|---|---|---|
| `--flow a` ／ `b` ／ `c` | 選擇流程 | `b` |
| `--scope user` ／ `machine` | 啟動時的範圍 | `user` |
| `--lock` | 鎖定範圍，不顯示切換範圍的選項 | 不鎖定 |
| `--log <檔案>` | 事件紀錄，以附加的方式寫入。相對路徑會先換成絕對路徑再傳給新程序 | 不寫 |
| `--cleanup` | 清除本實驗寫過的記號，不開視窗 | |
| `--show-token` | 只顯示一個訊息方塊，列出本程式的權限資訊 | |
| `--ms <毫秒>` | 假安裝的時間（程式啟動自己時傳下去，單子第 4 節流程 b 要求；流程 a、c 也一併傳） | 1500 |
| `--worker <管道名稱> <UI 的 pid>`、`--resume-installing`、`--ready-event <名稱>` | 只給程式自己啟動自己時使用 | |

實驗 05 的 `--icon`、`--dark` ／ `--light`、`--uninstall`、`--shots`、`--timing-out`、`--auto-exit`、`--frame-log` 都保留。

### 按鍵

實驗 05 的 `1`～`9`、`Q` `W` `E`、`F`、`K`、`D`、`M`、`S`、`Enter`、`Tab`、`Esc` 都保留。新增：

| 鍵 | 做什麼 |
|---|---|
| `U` | 切換範圍，等於按一下勾選框 |
| `L` | 「開啟」的啟動方式在「自動」「直接」「透過檔案總管」之間循環 |
| `G` | 流程 b 按「是」之後拉回前景的做法，在「交還」「代拉」之間切換。要在拖曳之前按，等待權限期間按了不生效 |
| `T` | 流程 b 的「暫時置頂」開或關，預設為開。要在拖曳之前按，等待權限期間按了不生效 |

視窗左下角的小字會顯示目前的流程、這個程序是否已提升、「開啟」的啟動方式、前景的做法和暫時置頂的設定，例如「前景：交還 · 置頂：開」。

### 流程 b 的前景修正

手測發現流程 b 按「是」之後，安裝畫面會跑到其他視窗後面。推測的原因是系統把前景的權利交給了新啟動而沒有視窗的寫檔程式。以下兩種做法只用在流程 b，流程 a、c 不變：

- **交還（預設）**：寫檔程式連上管道並核對完 UI 的 pid 之後，在寫記號之前呼叫 `AllowSetForegroundWindow(<UI 的 pid>)`，再送出一行 `fg`。UI 的背景執行緒收到 `fg` 時以 `PostMessageW` 通知 UI 執行緒，由 UI 執行緒呼叫 `SetForegroundWindow(主視窗)`。
- **代拉**：UI 在寫檔程式的命令列加上 `--ui-hwnd <主視窗代碼的十進位數字>`。寫檔程式核對完 UI 的 pid 之後，在寫記號之前直接呼叫 `SetForegroundWindow(該代碼)`，不送 `fg`。

事件紀錄新增 `allow-fg`、`set-fg-remote`（寫檔程式）和 `set-fg`（UI），細節為「成功」或「失敗 <GetLastError>」。UI 收到 `fg`（交還）或第一個 `p`（代拉）的 500 ms 後，會再記一次 `foreground`，細節為 `(after-fix)`，可以和 `(shellexecute-return)` 那一次比較。

### 流程 b 的暫時置頂

前景修正的紀錄顯示，`shellexecute-return` 到 `set-fg` 之間有 30～45 ms，使用者看得出安裝畫面先被其他視窗蓋住再回來。暫時置頂的目的是讓安裝畫面在這段時間內一直留在最上層，使用者就看不到被蓋住的瞬間。這個功能只用在流程 b，而且只在範圍是整台電腦、要呼叫 `runas` 時生效。

- UI 在背景執行緒呼叫 `ShellExecuteExW` 之前，先在 UI 執行緒把主視窗設為 `HWND_TOPMOST`（不移動、不改大小、不啟用），並記 `topmost-on`。同時啟動一個 10 秒的計時器作為保險。
- 取消置頂時改設為 `HWND_NOTOPMOST`，並記 `topmost-off <原因>`。先發生的原因生效，之後不再重複。原因有下列幾種：

| 原因 | 時機 |
|---|---|
| `fg` | 交還模式：UI 執行緒處理完 `fg` 訊息的 `SetForegroundWindow` 之後 |
| `progress` | 代拉模式：收到第一個進度之後 |
| `denied` | 使用者在權限確認視窗按了「否」 |
| `fail` | 任何失敗，包含管道在收到 `ok` 或 `err` 之前關閉 |
| `done` | 收到 `ok`。這是保險，正常情況下前面已經取消 |
| `timeout` | 置頂之後 10 秒仍未取消，由計時器取消 |
| `close` | 視窗銷毀時仍在置頂（單子沒有列出，見下面「跟正式程式不一樣的地方」） |

### 事件紀錄

有 `--log` 時，每個事件一行：`<系統毫秒> <自程式啟動起的毫秒> <pid> <角色> <事件> <細節>`。系統毫秒是自 1970 年起算，用來把不同程序的事件排序。角色是 `ui`、`ui-elevated`、`worker`、`show-token`、`cleanup`。事件有 `start`、`drop`、`shellexecute-call`、`shellexecute-return`、`ready-set`、`ready-wait-done`、`pipe-connected`、`pid-match`、`first-progress`、`done`、`foreground`、`marker`、`launch`、`exit`，以及流程 b 前景修正用的 `allow-fg`、`set-fg-remote`、`set-fg`，以及暫時置頂用的 `topmost-on`、`topmost-off`。`foreground` 的細節會標示是哪一個時間點量的。

## 建議的手測指令

所有紀錄都放在 `../實驗/13-輸出/`（相對 repo 根目錄），資料夾要先存在。以下指令在 repo 根目錄執行（PowerShell）：

```
$e = "../編譯產物/cargo-target-exp/release/elev13.exe"
New-Item -ItemType Directory -Force ../實驗/13-輸出 | Out-Null

# 範圍是目前使用者：三種流程都不應該跳出權限確認視窗
& $e --flow a --log ../實驗/13-輸出/user-a.log
& $e --flow b --log ../實驗/13-輸出/user-b.log
& $e --flow c --log ../實驗/13-輸出/user-c.log

# 範圍是整台電腦：勾選框也可以在畫面上自己勾
& $e --flow a --scope machine --log ../實驗/13-輸出/machine-a.log
& $e --flow b --scope machine --log ../實驗/13-輸出/machine-b.log
& $e --flow c --scope machine --log ../實驗/13-輸出/machine-c.log

# 流程 c：從沒有勾選開始，執行中再勾選
& $e --flow c --log ../實驗/13-輸出/c-toggle.log

# 鎖定範圍，畫面上不顯示選項
& $e --flow b --scope machine --lock --log ../實驗/13-輸出/machine-b-lock.log

# 看權限資訊
& $e --show-token

# 流程 b 暫時置頂：比較「置頂：開」（預設）與「置頂：關」（先按 T）
# 兩種都要各試「交還」（預設）和「代拉」（先按 G）
& $e --flow b --scope machine --log ../實驗/13-輸出/machine-b-topmost-on.log
& $e --flow b --scope machine --log ../實驗/13-輸出/machine-b-topmost-off.log

# 對照組：記事本按「是」之後，權限確認視窗結束時螢幕閃動的樣子，與流程 b 比較。看完請自己關掉記事本
Start-Process notepad -Verb RunAs
```

每種流程都要試：按「是」、按「否」，以及完成後按「開啟」。按 `L` 切換三種啟動方式，各按一次「開啟」。

**每一輪試完都要執行 `--cleanup`**，執行完會跳出一個訊息方塊，列出每個位置的結果：

```
& $e --cleanup --log ../實驗/13-輸出/cleanup.log
```

整台電腦的記號還在而這個程序沒有提升時，`--cleanup` 會自己以 `runas` 啟動一個提升後的程序來處理整台電腦的部分，這時會再跳出一次權限確認視窗。按「否」會顯示「未清除 Program Files 與 HKLM 的記號」。清除只會處理下列六個位置：兩個 `marker.txt`、兩個 `DewTest13` 資料夾、兩個 `Software\DewTest13` 機碼。資料夾只在空的時候才會刪除，機碼裡有子機碼時會失敗並照實回報，都不會遞迴刪除。`%LOCALAPPDATA%\Programs` 本身不會刪。

### 第 9 節：檔名帶 `setup` 時會不會自動要求權限

Windows 會對檔名含有 `setup`、`install` 等字的程式自動要求系統管理員權限（安裝程式偵測），但官方文件說這只適用於 32 位元、沒有宣告執行層級的程式。Dew 的空殼是 64 位元，也沒有宣告。手測步驟：

1. 把 `elev13.exe` 複製一份，改名為 `Haze-1.0-setup.exe`。
2. 雙擊（或在檔案總管裡開啟）。
3. 觀察是否跳出權限確認視窗，並在下面的表格記錄。若跳出，用 `--show-token` 確認它是否真的以提升後的身分執行。

本實驗沒有嵌入 manifest，也沒有改變程式的執行層級。

## 結果

結果表格由使用者填寫。

| 流程 | 要看的事 | a | b | c | 備註 |
|---|---|---|---|---|---|
| a、b、c | 權限確認視窗出現的時機和位置，是否在最前面，或只在工作列閃爍 | | | | |
| a、b、c | 按「是」之後，安裝畫面是否回到最前面（紀錄裡的 `foreground`） | 是 | 否，安裝畫面跑到其他視窗後面 | | 2026-12-19 使用者手測。b 的原因推測是權限確認視窗結束後，系統把前景的權利交給了沒有視窗的寫檔程式 |
| a、c | 重新啟動時視窗是否閃一下，位置是否改變 | | 不適用 | | |
| a、c | 已提升的視窗裡拖曳圖示是否正常 | | 不適用 | | |
| a、b、c | 按「否」之後畫面的反應 | 回到拖曳頁，再拖一次可以正常安裝 | | | a 的紀錄為 `shellexecute-return 1223` |
| a、b、c | 「開啟」三種設定下，`--show-token` 顯示的是否已提升 | 透過檔案總管：否 | 直接：否 | | a 的 UI 已提升，透過檔案總管啟動的程式回到 Medium 完整性。b 的 UI 沒有提升，直接啟動即可 |
| 全部 | 切換範圍的選項的位置、文字和外觀 | | | | |
| b | 流程 b 修正後，按「是」之後安裝畫面是否回到最前面（交還填在 a 欄、代拉填在 b 欄，紀錄裡的 `foreground ... (after-fix)`） | 交還：是 | 代拉：是 | 不適用 | 2026-12-19 使用者手測，兩種做法的安裝畫面都留在最前面。紀錄中 `allow-fg`、`set-fg`、`set-fg-remote` 都成功，`foreground` 兩次都是「是」 |
| b | 流程 b 暫時置頂時，按「是」之後安裝畫面是否閃動（「置頂：開」填在 a 欄、「置頂：關」填在 b 欄、記事本對照填在 c 欄） | | | | |
| 第 9 節 | 改名成 `Haze-1.0-setup.exe` 後是否跳出權限確認視窗 | | | | |

## 跟正式程式不一樣的地方

- 安裝是假的，只寫上面兩個記號，不寫日誌、不能還原。
- 「開啟」不是開啟 App，而是啟動自己並加上 `--show-token`，用來觀察被啟動的程序有沒有提升。
- 流程 b 的寫檔程式不支援 `F` 鍵（模擬失敗）。它只會回報成功，或寫記號失敗時回報 `err`。
- 視窗左下角的流程、提升狀態、啟動方式、前景做法和置頂設定的小字，以及 `U` `L` `G` `T` 四個鍵，只有實驗有。
- 暫時置頂在視窗銷毀時若仍在置頂，會多記一次原因為 `close` 的 `topmost-off`，確保視窗關閉前一定已經取消。
- 以 `runas` 啟動時加了 `SEE_MASK_NOASYNC` 和 `SEE_MASK_FLAG_NO_UI`，讓失敗時由本程式自己畫失敗頁，不由系統跳出錯誤對話框。權限確認視窗本身不受 `SEE_MASK_FLAG_NO_UI` 影響。

## 發現

（等使用者手測後填寫。）

## 沒驗證到的部分

- 整台電腦的範圍，三種流程都還沒有實際按過權限確認視窗，需要使用者在旁邊操作。
- 暫時置頂只用目前使用者範圍、`open` 動詞的測試副本驗證過紀錄的順序（`fg`、`progress`、`done`、`timeout`、`fail` 各出現一次）。`denied` 需要按權限確認視窗的「否」，視覺上是否減少閃動也要由使用者親眼比較。
- 流程 b 的核對 `GetProcessId(hProcess)` 是否一定等於寫檔程式自己的 pid，只用 `open` 動詞驗證過，`runas` 動詞下的結果要看手測紀錄裡的 `pid-match`。
- 從已提升的程式用「透過檔案總管」啟動，是否真的降回未提升，要看 `--show-token` 的結果。
- 提升時使用另一個系統管理員帳號（標準使用者輸入管理員密碼）的情況沒有考慮。這時提升後的程序屬於另一個使用者，`HKCU`、`%LOCALAPPDATA%` 和管道的存取權限都可能不同。
