# 實驗 03：DLL 劫持，鎖住載入位置真的擋得住嗎

任務單 011。日期：2026-12-12。

## 環境

- Windows 11，Rust 1.93（`x86_64-pc-windows-msvc`）。
- 受測的是 `crates/stub` 用 `--profile min` 編的 `stub.exe`：
  - 「改動前」：011 之前的程式（沒有 `build.rs`，`main` 也沒有 `SetDefaultDllDirectories`）。
  - 「改動後」：加了 `/DEPENDENTLOADFLAG:0x800`（`crates/stub/build.rs`）和 `main` 第一行的 `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`。

## 內容

- `imports/`：小程式，讀 PE 匯入表列出 DLL 名稱（`--funcs` 連函式名稱一起列），不用 `dumpbin`。
- `fake-dll/`：假 DLL（`cdylib`）。`DllMain` 在 `DLL_PROCESS_ATTACH` 時，在**自己旁邊**的 `loaded.txt` 附加一行（寫自己的檔名），然後回傳 FALSE。同一份檔案複製成不同檔名使用。
  它還匯出一個假的 `BCryptGenRandom`：載入器要先解析完匯入的函式才會呼叫 `DllMain`，少了它會以 `0xC0000139` 失敗，看不出有沒有被載入。

## 怎麼跑

實驗輸出放在 `../實驗/03-輸出/`（相對 repo 根目錄），編譯產物不進 Git。

```
cd experiments/03-dll-hijack
cargo build --release                       # 產出 imports.exe 和 fake_dll.dll
imports --funcs <stub.exe>                  # 看匯入了哪些 DLL
# 把 fake_dll.dll 複製成想假冒的檔名，和 stub.exe（或安裝檔）放同一個資料夾，執行後看有沒有 loaded.txt
```

1. 列匯入表，對照 `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\KnownDLLs`，挑不在裡面的。
2. 靜態匯入：把假 DLL 改名放在 stub.exe 旁邊，直接執行。
3. 執行後才載入：用 `crates/stub/examples/make_installer.rs` 做一個小安裝檔，旁邊放一批假 DLL（約 60 個常見系統 DLL 名稱，含 `propsys`、`profapi`、`windows.storage`、`WindowsCodecs`、`dwrite`、`d2d1` 等），用 `--test-env` 安裝一次（測試機碼 `Software\DewTest\exp03`，測完刪掉），看哪些被載入。

## 匯入表

stub.exe 匯入的 DLL：kernel32、advapi32、bcryptprimitives、ntdll、shell32、combase、bcrypt、ole32、oleaut32、api-ms-win-core-synch-l1-2-0、VCRUNTIME140、api-ms-win-crt-*。

KnownDLLs 裡有 kernel32、advapi32、combase、ole32、OLEAUT32、SHELL32（本來就只從 System32 載）。
**不在 KnownDLLs 裡**：`bcrypt.dll`、`bcryptprimitives.dll`、`VCRUNTIME140.dll`。
挑 `bcrypt.dll`：它只匯入一個函式（`BCryptGenRandom`），假 DLL 好做。`api-ms-*` 是 API Set（虛擬名稱），不會對應到實際檔案。

## 結果

| # | 情況 | 假 DLL | 改動前 | 改動後 |
|---|---|---|---|---|
| 1 | 靜態匯入（`main` 之前載入），exe 旁邊放假 DLL，直接執行 | `bcrypt.dll` | **被載入**：有 `loaded.txt`，程式以 `0xC0000142`（DLL 初始化失敗）起不來 | **沒被載入**：沒有 `loaded.txt`，程式照常跑（沒給參數，以參數錯誤結束碼 2 離開，這是正常行為） |
| 2 | 同上，假 DLL 沒匯出 `BCryptGenRandom` | `VCRUNTIME140.dll`、`bcrypt.dll` | 載入器已經把假 DLL 載進來，但函式解析失敗，以 `0xC0000139` 起不來（`DllMain` 沒跑，所以沒有 `loaded.txt`）。這一列是做實驗時踩到的，證明光是「放了就會被載」 | 未測 |
| 3 | 執行中載入（`--test-env` 安裝一次），安裝檔旁邊放約 60 個假 DLL | `PROPSYS.dll`（26 次）、`profapi.dll`（5 次）、`CFGMGR32.dll`（1 次） | **被載入**：`loaded.txt` 有上述 3 個；因為假 DLL 回 FALSE，系統退而求其次載真的，安裝仍成功 | **沒被載入**：沒有 `loaded.txt`，安裝成功 |

重點：改動前，攻擊者只要在「下載」資料夾放一個假 `bcrypt.dll`，程式一開始就會執行攻擊者的程式碼（`DllMain`）；改動後兩種時間點都擋住了。

## 發現

- 沒給參數時 stub 的結束碼是 2（參數錯誤），不代表失敗；「照常跑」用 `--test-env` 安裝成功來驗證（表格第 3 列）。
- 執行中被偷載的是 `propsys`、`profapi`、`cfgmgr32`（建捷徑、檢查路徑時系統自己載的），這些都不在 KnownDLLs，所以預設搜尋順序會先去 exe 旁邊找。
- 沒有分開驗證「只有連結旗標」和「只有 `SetDefaultDllDirectories`」各自擋得住哪幾種（改動後兩者同時存在）。理論上：靜態匯入靠旗標、執行中載入靠函式；實驗只證明合起來有效。

## 沒驗證到

- 沒有分開量兩個機制各自的效果（見上）。
- 只在 Windows 11 測。`/DEPENDENTLOADFLAG` 要 Windows 10 1607 以後才認，更舊的系統會忽略旗標，只剩 `SetDefaultDllDirectories`（Windows 7 要裝 KB2533623 才有這個函式）。
- 畫面做好之後會用的 `d2d1`、`dwrite`、`WindowsCodecs` 等：假 DLL 有放，但目前 stub 還沒有畫面，這次沒載入它們，等有畫面後要再測一次。
- 只測了 x64。
