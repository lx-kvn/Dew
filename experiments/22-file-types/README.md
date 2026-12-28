# 實驗 22：Windows 的檔案關聯

- 日期：2026-12-28
- 環境：Windows 11 25H2 繁體中文虛擬機，每一輪都從快照開始
- 相關：ADR-0022、[Issue 3](https://github.com/lx-kvn/Dew/issues/3)

## 目的

確認 ADR-0022 的登錄方式是否符合使用者的決定。沒有其他 App 使用副檔名時，由安裝的 App 開啟。已經有其他 App 時維持不變，只加進「開啟檔案」的清單。

## 執行方式

`probe.ps1` 提供登錄、查詢和開啟檔案的函式，由 repo 外面的 `../實驗/22-檔案關聯/run.py`、`run2.py` 和 `run3.py` 送進虛擬機執行。它會寫入真正的登錄表，所以只能在虛擬機使用。開啟檔案時由檔案總管啟動，和使用者按兩下相同。App1 代表以 Dew 安裝的 App，App2 代表其他 App。

## 結果

| 原本的狀態 | 加入 App1 的方式 | 按兩下的結果 |
|---|---|---|
| 沒有 App 使用 | 不登錄 | 詢問要使用的 App |
| 沒有 App 使用 | 只加入 `OpenWithProgids` | 直接由 App1 開啟，圖示和類型名稱也是 App1 的 |
| 沒有 App 使用 | 加入 `OpenWithProgids` 並寫入副檔名的預設值 | 直接由 App1 開啟，和上一列相同 |
| 沒有 App 使用 | 只登錄 `Applications` 和 `SupportedTypes` | 詢問要使用的 App |
| App2 只有預設值 | 加入 `OpenWithProgids` | 每次都詢問，圖示變成空白文件 |
| App2 有預設值和 `OpenWithProgids` | 加入 `OpenWithProgids` | 每次都詢問，圖示變成空白文件 |
| App2 只有預設值 | 登錄 `RegisteredApplications` | 詢問要使用的 App |
| App2 有預設值，不論有沒有 `OpenWithProgids` | 登錄 `Applications` 和 `SupportedTypes` | 仍然由 App2 開啟，圖示不變 |
| 系統已經選擇 App（`.txt`、`.png`） | 加入 `OpenWithProgids` | 詢問要使用的 App |
| 系統已經選擇 App（`.txt`、`.png`） | 登錄 `Applications` 和 `SupportedTypes` | 不詢問，`.txt` 仍然由記事本開啟 |

其他結果如下。

- 所有使用者範圍寫入 `HKLM` 的結果和目前使用者範圍相同。App2 裝給所有使用者、App1 裝給目前使用者時也相同。
- 兩個 App 都加入 `OpenWithProgids` 時會詢問。移除其中一個之後，直接由剩下的 App 開啟。
- App2 解除安裝後留下預設值時，只登錄 `SupportedTypes` 的 App1 不會自動接手。改為加入 `OpenWithProgids` 之後由 App1 開啟。
- ProgID 的名稱長度為 39、40、80、200 和 255 個字元時都可以使用。名稱可以包含連字號和底線。
- 副檔名可以包含 `-`、`_` 和 `+`。
- 路徑中的空格和中文都正確傳給 App。

## 結論

- 不需要寫入副檔名的預設值。
- 已經有其他 App 時不可以加入 `OpenWithProgids`，否則使用者每次開啟都會看到詢問視窗，原本的圖示也會消失。改為登錄 `Applications` 和 `SupportedTypes`。

## 沒有驗證到的部分

- `Applications` 登錄的 App 在「選擇應用程式」視窗中的樣子。`SHAssocEnumHandlers` 的完整清單包含它，但是建議清單不包含。測試程式沒有拍到這個視窗。
- App 登錄 `Applications` 之後，也會出現在其他副檔名的完整清單中。畫面是否也會顯示還沒有確認。
- `.png` 開啟之後的 App。第一次開啟時啟動了相片的檢視器。第二次沒有出現詢問視窗，也沒有觀察到新啟動的程式，可能是由已經執行的程式開啟。
- Windows 10 和其他版本的 Windows 11。
