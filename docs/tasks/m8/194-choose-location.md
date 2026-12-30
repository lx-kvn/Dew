# 194：在安裝畫面更換安裝位置

- 狀態：完成，commit 是「feat(stub): 在安裝畫面更換安裝位置」。使用者在 2026-12-30 試用之後確認
- 危險區：是。`install.rs` 和寫檔程式的檢查
- 建議模型：Sonnet
- 審查：Opus 逐行審查。畫面由使用者確認
- 依賴：193
- 相關：[Issue 14](https://github.com/lx-kvn/Dew/issues/14)、ADR-0025、ADR-0019 第 5 節、`ui-design` 和 `ui-copy` skill
- 設計稿：`../實驗/25-自訂背景/設計稿/v6/直式和變更位置.png` 和同一個資料夾的 `page.html`

## 要做什麼

第一次安裝時，按一下資料夾或「變更…」會開啟 Windows 的選擇資料夾視窗。位置可以使用時，畫面顯示新的路徑，之後的安裝使用這個位置。不能使用時，畫面說明原因，原本的位置不變。

## 要改的檔案

- `crates/stub/src/install.rs`，只新增唯讀的 `check_chosen`
- `crates/stub/src/main.rs`
- `crates/stub/src/ui/` 的 `mod.rs`、`view.rs`、`bar.rs`、`window.rs`、`texts.rs`、`shots.rs`，以及新增的 `pick.rs`
- `crates/stub/examples/ui_background.rs` 和 `ui_shots.rs`
- 上述檔案的測試。需要增加 `windows` 的功能名稱時可以修改 `crates/stub/Cargo.toml`，不可以新增相依套件

`install/place.rs`、`roots.rs`、`secure.rs` 和安裝的步驟不可以修改。需要修改時停下來回報。

## 1. 計算位置

`main.rs` 新增 `fn target_in(picked: &Path, folder_name: &str) -> PathBuf`。`picked` 的最後一層名稱和 `folder_name` 相同時傳回 `picked`，其他情況傳回 `picked` 加上 `folder_name`。比較時使用 `ops::files::path_key` 的規則，不分大小寫。`folder_name` 是清單中的 `folder_name`。

## 2. 檢查位置

`install.rs` 新增 `pub fn check_chosen(env: &Env, exe: &Path, install_dir: &Path) -> Result<(), InstallError>`。這個函式只讀取，不寫入任何東西。順序是開啟負載、`AllowedRoots::for_run`、安裝資料夾不存在或是空的一般資料夾、`check_is_install_dir`（資料夾存在時）、`check_place(first_chosen = true)`。各項錯誤和 `install_with` 傳回的錯誤相同。真正安裝時 `install_with` 會再檢查一次，所以 `install_with` 的順序和內容都不修改。

## 3. 畫面和工作之間的介面

`Worker` 新增下列方法，預設的實作傳回 `Location::Refused`。

```rust
/// 使用者選擇了資料夾。立即檢查並傳回結果，只讀取，不寫入任何東西。
fn choose_location(&mut self, picked: &Path) -> Location;
/// 使用者採用建議的位置。
fn use_suggested(&mut self) -> Location;

pub enum Location {
    /// 可以使用，值是完整的安裝路徑
    Ready(String),
    /// 不能使用。`suggested` 是可以改用的位置的完整路徑
    Refused { reason: LocationReason, suggested: Option<String> },
}

pub enum LocationReason {
    /// 選擇了磁碟機根目錄
    DriveRoot,
    /// 不是本機的固定磁碟機，或不是磁碟機代號開頭的路徑
    Drive,
    /// 磁碟機不支援存取權限
    FileSystem,
    /// 資料夾中已有其他內容。值是資料夾名稱
    Occupied(String),
    /// 其他使用者可以變更這個資料夾
    Shared,
    /// 其他原因
    Other,
}
```

`ScopeSlot` 記錄預設的 `install_dir`，另外以 `chosen: Option<PathBuf>` 記錄選擇的位置，以 `suggested: Option<PathBuf>` 記錄建議的位置。

- 選擇的位置和預設位置相同時，把 `chosen` 設成 `None`。預設位置撞名時仍然使用原本的詢問頁。這時傳回 `Ready`，值是預設位置。
- `check_chosen` 成功時才修改 `chosen`。失敗時保留原本的值。
- `set_scope` 把兩個範圍的 `chosen` 和 `suggested` 都清除，並恢復預設位置。
- 開始安裝、查詢正在使用的檔案、開啟 App 和顯示資料夾都使用目前的位置。有 `chosen` 時，目前使用者範圍呼叫 `install_chosen`，其他情況呼叫 `install_watched`。
- `use_suggested` 重新執行 `check_chosen`，成功才採用。

錯誤和原因的對應如下。`DirNotEmpty` 是 `Occupied`。`PlaceError::NotFixedDrive` 是 `Drive`。`NoPermissions` 是 `FileSystem`。`NotProtected` 是 `Shared`。其他全部是 `Other`。在呼叫 `check_chosen` 之前，先判斷 `picked` 是否為磁碟機根目錄。目前使用者範圍傳回 `DriveRoot`。所有使用者範圍也傳回 `DriveRoot`，並附上建議的位置。以 `\\` 開頭的路徑傳回 `Drive`。

只有所有使用者範圍，而且原因是 `Shared` 或 `DriveRoot` 時才有建議的位置。它是同一個磁碟機的 `Program Files\<folder_name>`。這個磁碟機和 `env.programs_dir` 相同時，使用 `env.programs_dir\<folder_name>`，也就是預設位置。測試環境的 `programs_dir` 不在磁碟機的 `Program Files`，所以磁碟機的判斷要集中在一個可以單獨測試的函式。建議的位置也要通過 `check_chosen`，沒有通過時 `suggested` 是 `None`。預設位置撞名時不建議它。

## 4. 寫檔程式

`run_worker` 目前只接受預設位置和撞名的改裝位置。改成下列規則。

- 位置是預設位置或改裝位置時，行為完全不變，呼叫 `install_watched`。
- 其他位置只有在 `check.kind` 是 `Kind::Fresh` 時接受，並呼叫 `install_chosen`。`Kind` 是其他值時仍然拒絕。
- 寫檔程式以系統管理員權限執行，不可以信任畫面行程已經檢查過。`install_chosen` 會在寫入任何東西之前檢查每一層資料夾，寫檔程式另外在呼叫之前先執行 `check_chosen`，失敗時使用 `worker_refuse`，不執行 `sweep_trash`。
- 命令列的格式不修改。

## 5. 選擇資料夾的視窗

`ui/pick.rs` 新增 `pub fn pick_folder(owner: HWND, lang: Lang, start: &Path) -> Option<PathBuf>`，寫法參考 `crates/packager/src/dialog.rs`，選項加上 `FOS_PATHMUSTEXIST`。`start` 是目前安裝位置最近的一個已經存在的上層資料夾。取消或失敗時傳回 `None`，畫面不改變。

`Action::PickLocation` 在 `window.rs` 的訊息迴圈處理，和其他 `Action` 相同。視窗開啟期間不可以持有 `App` 的借用，因為對話方塊會處理訊息。取得路徑之後呼叫 `Worker::choose_location`，再把結果交給 `App::location_result(Location)`。對話方塊開啟期間不可以再次開啟，也不可以開始安裝。關閉之後焦點回到安裝視窗。

解除安裝畫面不會呼叫這個函式。`ui_demo` 之類的範例可以使用預設的實作。

## 6. 什麼時候可以更換

新增 `fn location_ready(&self) -> bool`。下列條件全部成立時傳回 `true`：安裝模式、`InstallKind::Fresh`、沒有顯示已安裝或擋下的頁面、目前是拖曳頁而且階段是 `Idle` 或 `Returning`、沒有在換頁、沒有在等待權限、沒有開啟選擇資料夾的視窗。不成立時沒有「變更…」，資料夾也不能按。

- `Hit` 新增 `ChangeLocation`。在資料夾或「變更…」按下並在同一個項目放開時，送出 `Action::PickLocation`。按下之後拖到別處放開時不處理。
- 滑鼠移到資料夾或「變更…」時，「變更…」加上底線。按住時顏色加深，和按鈕相同。資料夾本身不改變。
- 鍵盤的 Tab 可以把焦點移到「變更…」，再按一次取消焦點。空白鍵和 Enter 執行它。沒有焦點時，Enter 仍然開始安裝。焦點框使用現有按鈕的樣式。
- 「變更…」的點擊範圍上下左右比文字大 6，但是不可以和勾選框的範圍重疊。

## 7. 有背景圖的畫面

- 字級 11，顏色使用 `Theme` 的強調色，在資訊區底色上的對比至少 4.5。沒有適合的顏色時，在回報中說明使用的數值。
- 位置在路徑文字右邊 10，和路徑同一列。`DragInput` 增加它的寬度。任務單 193 的四個位置把路徑、間隔和「變更…」的總寬當成路徑的寬度來判斷。路徑需要縮短時，「變更…」保持完整。縮短的方式要能看到磁碟機和最後的資料夾名稱。
- 直式的 zh-TW 第一次安裝會變成兩列，高度仍然是 60，和設計稿相同。
- 選擇很長的路徑時高度仍然是 60，圖示的位置不改變。

## 8. 沒有背景圖的畫面

- 「變更…」置中放在「安裝位置」下面，也就是升級時顯示版本的那一列，字級使用 `fonts.sub`。
- 路徑改放在再下面一列，和升級時的 `path_offset` 相同。滑鼠移到資料夾或「變更…」時顯示。已經更換位置時，路徑一直顯示。
- 圖示放進資料夾之後，「變更…」和勾選框一起淡出。
- 進度、拒絕說明和勾選框不可以和路徑重疊。

## 9. 不能使用時的頁面

使用 `Glyph::Info` 的結果頁，和撞名的詢問頁相同。標題是「無法使用此安裝位置」。

有建議的位置時，按鈕是「取消」和「使用建議的位置」，說明在原因後面加上「可改用「{path}」。」。沒有時，按鈕是「取消」和「選擇其他資料夾」。「取消」回到拖曳頁。「選擇其他資料夾」回到拖曳頁並送出 `Action::PickLocation`。採用建議的位置之後回到拖曳頁並顯示新的路徑，不會自動開始安裝。

| 原因 | zh-TW |
|---|---|
| `DriveRoot`，沒有建議的位置 | 請選擇磁碟機中的資料夾。 |
| `DriveRoot`，有建議的位置 | 無法直接安裝到磁碟機的最上層。 |
| `Drive` | 不支援網路磁碟機和卸除式磁碟機。 |
| `FileSystem` | 供所有使用者使用時，磁碟機必須支援存取權限，例如 NTFS。 |
| `Occupied` | 「{existing}」資料夾已有其他內容。 |
| `Shared` | 其他使用者可以變更此資料夾，因此無法供此電腦的所有使用者使用。 |
| `Other` | 無法安裝到此資料夾。 |

選擇資料夾視窗的標題是「選擇安裝位置」。其他三種語言依照 `texts.rs` 現有的用語翻譯，並在回報中逐條列出。路徑太長時，說明裡的路徑要能換行或縮短，不可以超出畫面。

## 10. 切換範圍

`App` 記錄更換之前的路徑和撞名資訊。更換位置之後 `conflict` 是 `None`。切換範圍時先恢復目前範圍的預設值，再和另一個範圍交換，`Worker::set_scope` 使用相同的規則。權限被拒絕而回到拖曳頁時，選擇的位置保留。

## 測試

- `target_in`：一般資料夾、名稱相同、大小寫不同、磁碟機根目錄。
- `check_chosen`：不存在、空的、有內容、是檔案、上層不存在、重新導向點。每一種情況之後比對資料夾和登錄表，確認沒有任何改變。
- `InstallWorker`：可以使用、有內容、選到預設位置、失敗時保留之前選擇的位置、切換範圍清除選擇、建議的位置有效和無效。
- 目前使用者範圍實際安裝到選擇的位置，解除安裝之後資料夾和登錄表都已清除，上層資料夾仍然存在。
- 寫檔程式：預設位置和改裝位置照舊。第一次安裝的其他位置通過檢查時安裝。未受保護的資料夾、有內容的資料夾和已安裝的情況都拒絕，而且沒有寫入任何東西。原本「不是安裝核心算出來的位置就拒絕」的測試改成新的規則，不可以只刪除。
- `App`：`location_ready` 的每一個條件、點擊和拖離、鍵盤、對話方塊開啟期間不能開始安裝、每一種原因的頁面和按鈕、切換範圍、權限被拒絕。
- 五種比例、四種語言：「變更…」、路徑和勾選框不重疊，都在資訊區內，第一次安裝的高度是 60。包含很長的路徑。
- 沒有背景圖時四種語言都不重疊。
- 測試不可以開啟對話方塊或顯示視窗。

## 做完長什麼樣子

- 沒有背景圖的截圖和 `../實驗/25-自訂背景/before/` 比較，只有第一次安裝的拖曳頁可以不同。逐一列出不同的檔名，並確認原因都是「變更…」。升級、結果頁和解除安裝畫面必須完全相同。
- `ui_shots` 和 `ui_background` 增加已更換位置、滑鼠移到「變更…」、不能使用（有和沒有建議的位置）的截圖。輸出到 `../實驗/25-自訂背景/shots-194/`，語言是 zh-TW、en、ja，並實際打開檢查。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p ui
cargo test --locked -p stub -- --test-threads=1 ui::
```

另外執行這張單新增和修改的測試。全部的 stub 測試由 Opus 執行。

## 不要做的事

不要 commit，不要修改文件，不要開啟視窗，不要新增 `#[allow]`。測試只能使用測試環境，不可以寫入真正的 `Program Files` 或磁碟機根目錄。單子沒有寫到、需要自行判斷的地方，在回報中逐項列出。

## 結果

- stub 的 1109 個測試和其他 crate 的測試全部通過。
- 沒有背景圖的 584 張截圖中有 72 張不同，全部是第一次安裝的拖曳頁。原因是增加了「變更…」。
- 2026-12-30 在虛擬機以滑鼠操作，10 項全部通過。內容包括兩種範圍的安裝、更新和解除安裝、另一個磁碟機、磁碟機根目錄、已有內容的資料夾、建議的位置，以及切換範圍。
- 所有使用者範圍安裝到另一個磁碟機的 `Program Files` 時，資料夾的擁有者是 Administrators，一般使用者只能讀取和執行。解除安裝之後，Dew 建立的 `Program Files` 也已刪除。
- 之前的安裝中斷而留下檔案時，選擇相同的位置會顯示已有其他內容。使用預設位置安裝時才會清除上次留下的檔案。

## 審查重點

- 系統管理員權限的行程在 `check_chosen` 和 `install_chosen` 通過之前，沒有在選擇的位置寫入或刪除任何東西。
- 已安裝時無法透過新的路徑改變安裝位置。
- 畫面顯示的路徑和實際安裝的位置在每一種操作順序之後都相同。
- 對話方塊開啟期間沒有持有借用。
