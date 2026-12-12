# 011：鎖住 DLL 的載入位置

- 狀態：完成（見 git log 中「build(stub): 鎖住 DLL 載入位置」那筆）
- 危險區：否（不刪東西；但跟安全有關，Opus 要看）
- 建議模型：Sonnet
- 審查：Opus
- 依賴：001
- 相關：ADR-0009「沒採用的理由」、ADR-0001

## 要做什麼

安裝檔通常是在「下載」資料夾裡執行的。如果有人在旁邊放一個同名的 DLL（例如 `version.dll`），Windows 預設會先從 exe 所在的資料夾找，就會載入那個假的。這叫 DLL 劫持。要讓 stub 只從 System32 載入 DLL。

要擋兩種時間點：

1. **程式碼開始跑之前**：exe 的匯入表裡列的 DLL，是系統在 `main` 之前就載入的，這時候呼叫什麼函式都來不及。要靠連結器在 exe 裡寫一個旗標：`/DEPENDENTLOADFLAG:0x800`（`LOAD_LIBRARY_SEARCH_SYSTEM32`，Windows 10 1607 以後才認）。
2. **程式跑起來之後**才載入的 DLL（例如 COM 建捷徑時系統自己載的、之後畫面用的 d2d1、dwrite）：`main` 一開始就呼叫 `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`。

## 要改的檔案（不在這裡的不要碰）

- 新增 `crates/stub/build.rs`：只對 stub 的 bin 加連結參數（`cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800`）。先用 `rustc -vV` 確認工具鏈是 `msvc`；如果不是，停下來回報。
- `crates/stub/src/main.rs`：`main` 第一行呼叫 `SetDefaultDllDirectories`。失敗就直接結束（結束碼 2，有 `--log` 就寫原因），不要繼續跑。
- `crates/stub/Cargo.toml`：需要的話加 windows feature（`Win32_System_LibraryLoader`）。
- 新增 `experiments/03-dll-hijack/`：驗證用的實驗（見下面）。

## 實驗：真的擋得住嗎

`experiments/03-dll-hijack/`（實驗守則見 `CLAUDE.md`）：

1. 先列出 stub.exe（`min` 版）匯入了哪些 DLL：有 `dumpbin` 就用 `dumpbin /imports`，沒有就在實驗裡寫個小程式讀 PE 匯入表（不要下載工具）。挑一個**不在** `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\KnownDLLs` 裡的（KnownDLLs 本來就只從 System32 載）。
2. 實驗裡做一個假 DLL（`cdylib`，同名），`DllMain` 被呼叫時在**它自己旁邊**寫一個 `loaded.txt`，然後回傳 FALSE。只寫在實驗的輸出資料夾，不碰別的地方。
3. 輸出資料夾放在 `../實驗/03-輸出/`（相對 repo 根目錄）。把 stub.exe 和假 DLL 放在一起，各跑一次：
   - 沒加這張單的改動（先 `git stash` 或用 011 之前的 commit 編一支）
   - 加了改動之後
4. 結果表格寫進 README：哪個 DLL、有沒有出現 `loaded.txt`、程式有沒有正常跑。
5. 另外試一個「程式跑起來之後才載入」的 DLL（例如在測試環境裡建一次捷徑，看 COM 會載什麼），能找到不在 KnownDLLs 的就一樣測；找不到就在 README 的「沒驗證到」寫清楚。

## 做完長什麼樣子

- 加改動之前：假 DLL 被載入（有 `loaded.txt`）。如果連之前都載不到（例如挑的 DLL 其實被系統保護），換一個再試，兩次都載不到就停下來回報。
- 加改動之後：假 DLL 沒被載入，stub 照常跑（`--test-env` 安裝一次成功）。
- 三個自動檢查都過；`cargo build --profile min -p stub` 過，回報 exe 大小。

## 要跑的指令

```
rustc -vV
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --profile min -p stub
```

## 不要做的事

- 不要下載任何工具或套件。
- 假 DLL 不要做任何寫檔以外的事；不要放進「下載」或任何 repo 外的真實資料夾，只放 `../實驗/03-輸出/`。
- 不要用 `#[allow(...)]`。

## 做完的紀錄

Sonnet 實作，Opus 看過。結果在 `experiments/03-dll-hijack/README.md`。

- `build.rs` 只在 MSVC 工具鏈加 `/DEPENDENTLOADFLAG:0x800`；`main` 第一行 `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`，失敗就寫 log、結束碼 2。
- 實驗：靜態匯入挑 `bcrypt.dll`（不在 KnownDLLs、只匯入一個函式）。改動前假 DLL 會被載入；改動後沒有。執行中載入（`propsys`、`profapi`、`cfgmgr32`）改動前也會被偷載，改動後沒有。
- stub.exe（min）大小沒變（改動前後都是 457728 bytes，以 011 之前的程式為準）。
- 沒驗證：兩個機制各自擋什麼（同時加的）；Windows 11 以外的系統；畫面用的 DLL（d2d1、dwrite、WindowsCodecs）等畫面做完再測一次；`SetDefaultDllDirectories` 真的失敗的路徑。
