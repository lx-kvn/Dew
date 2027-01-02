# 任務單總表

格式見 `CLAUDE.md`「任務單」。一張單 = 一個 commit 的大小。做完把該單的狀態改成「完成」並寫上 commit，這張表也一起更新。

單子照里程碑分資料夾：M1 的在 `m1/`，M2 的在 `m2/`。編號跨里程碑接著排，M2 從 030 開始、M4 從 051 開始。

## M1 第二步：安裝核心

依賴關係：001 → 002、003（可以同時做）→ 004 → 005 → 006、007、008（可以同時做）→ 009

| # | 標題 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [001](m1/001-project-skeleton.md) | 正式專案骨架 | 否 | Sonnet | Opus 看一眼 | 完成 |
| [002](m1/002-payload-format-v1.md) | 負載格式 v1：寫入、讀取、路徑檢查 | 是 | Opus | — | 完成 |
| [003](m1/003-journal.md) | 日誌：先記再做、分批、讀得懂寫一半的最後一行 | 是 | Opus | — | 完成 |
| [004](m1/004-allowed-roots.md) | 允許的根檢查 | 是 | Opus | — | 完成 |
| [005](m1/005-undo-engine.md) | 倒著還原（回滾和解除安裝共用） | 是 | Opus | — | 完成 |
| [006](m1/006-file-ops.md) | 檔案操作：建資料夾、寫檔案、CRC 驗證 | 是 | Sonnet | Opus | 完成 |
| [007](m1/007-registry-ops.md) | 登錄表操作：建機碼、寫值、記下舊值 | 是 | Sonnet | Opus | 完成 |
| [008](m1/008-shortcut.md) | 開始功能表捷徑 | 否 | Sonnet | Opus 看一眼 | 完成 |
| [009](m1/009-install-flow.md) | 串成完整安裝流程＋故意失敗的測試 | 是 | Sonnet | Opus | 完成 |

## M1 第三步：解除安裝

依賴關係：010 → 012、013（可以同時做）；011、014 隨時可以做；013＋014 → 015；012＋013＋015 → 016

| # | 標題 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [010](m1/010-uninstall-folder.md) | uninstall.exe 和日誌搬到解除安裝資料夾 | 是 | Opus | — | 完成 |
| [011](m1/011-dll-search-lockdown.md) | 鎖住 DLL 的載入位置 | 否 | Sonnet | Opus | 完成 |
| [012](m1/012-role-detection.md) | 程式自己判斷是安裝還是解除安裝 | 否 | Sonnet | Opus 看一眼 | 完成 |
| [013](m1/013-uninstall-core.md) | 解除安裝核心 | 是 | Opus | — | 完成 |
| [014](m1/014-self-delete-experiment.md) | 實驗：自我刪除怎麼做才不留垃圾 | — | Opus | — | 完成 |
| [015](m1/015-self-delete.md) | 解除安裝時刪掉自己 | 是 | Opus | — | 完成 |
| [016](m1/016-uninstall-cli.md) | 命令列接上解除安裝、裝完再拆的整合測試 | 否 | Sonnet | Opus | 完成 |

## M1 第四步：安裝畫面

依賴關係：017、018、019（可以同時做）→ 020 → 021 →（024、025 可以同時做）→ 026（等 024）→ 022

| # | 標題 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [017](m1/017-install-progress-cancel.md) | 安裝核心回報進度、可以中途取消 | 是 | Opus | — | 完成 |
| [018](m1/018-payload-icon.md) | 清單裡放程式圖示 | 是 | Opus | — | 完成 |
| [019](m1/019-ui-into-stub.md) | 把實驗 05 的畫面搬進正式專案 | 否 | Sonnet | Opus 看一眼 | 完成 |
| [020](m1/020-install-with-ui.md) | 安裝身分接上畫面 | 否 | Sonnet | Opus | 完成 |
| [021](m1/021-uninstall-with-ui.md) | 解除安裝身分接上畫面 | 是 | Opus | — | 完成 |
| [024](m1/024-uninstall-in-use.md) | 程式還開著時解除安裝：先檢查、失敗也能再拆一次 | 是 | Opus | 使用者手測 | 完成 |
| [025](m1/025-uninstall-grace-undo.md) | 解除安裝放進回收筒後，給 4 秒可以反悔 | 否 | Sonnet | Opus＋使用者手測 | 完成 |
| [026](m1/026-uninstall-stored-icon.md) | 解除安裝畫面用打包時放的那張圖示 | 是 | Opus | 使用者手測 | 完成 |
| [027](m1/027-bigger-icons.md) | 圖示從 90 放大到 128，兩邊往左右拉開 | 否 | Opus | 使用者看實際視窗挑的 | 完成 |
| [023](m1/023-resting-icon-shadow.md) | 圖示平常也有影子，由程式畫 | 否 | Sonnet | Opus 看截圖 | 完成 |
| [022](m1/022-m1-acceptance.md) | M1 驗收：正式環境裝拆一次、量體積和開啟時間 | 否 | Opus | 使用者手動裝拆 | 完成 |
| [028](m1/028-delay-load-rstrtmgr.md) | Restart Manager 改成用到時才載，補 DLL 劫持的洞 | 否 | Opus | Opus 用假 DLL 實測 | 完成 |
| [029](m1/029-folder-from-app-name.md) | 安裝資料夾改用程式名稱，不用來源資料夾的名字 | 否 | Opus | Opus | 完成 |

「Opus 看一眼」＝不是危險區，但它是後面每張單的地基，做完由 Opus 快速看過結構。

## 這一段的決定（來源）

- 同一支程式兼任安裝和解除安裝、負載接在程式本體後面：ADR-0001
- 先記再做的日誌、run、允許的根：ADR-0002
- M1 只裝給目前使用者，但程式碼要預留範圍：ADR-0006
- 當掉後靠未完成標記找回日誌：ADR-0007
- uninstall.exe 和日誌放進解除安裝資料夾：ADR-0009
- 解除安裝時，使用者改過的檔案保留，結束時列出來（2026-12-12 使用者決定，ADR-0002）
- 自我刪除：正在跑的 exe 刪不掉（實驗 04），暫存那份留著，由之後的 Dew 程式清掉（2026-12-12 使用者同意，任務單 015）
- 已經裝過同一個程式（同一個 App ID）時，M1 直接擋下來、什麼都不做（2026-12-12 使用者決定，升級／重裝／降版放到 M1 之後）
- 安裝畫面照實驗 05 的雛形（2026-12-13 使用者摸過、同意拆單）
- 程式圖示打包時存一張 PNG 進清單（2026-12-13 使用者決定，任務單 018）
- 安裝中按關閉＝取消並還原，還原完顯示「已取消安裝」頁（不直接關窗，免得以為裝好了）；解除安裝做到一半不取消，做完才關（2026-12-13 使用者決定，取消頁是 020 手動測試後改的）
- 解除安裝畫面的程式圖示從主程式挖，安裝時不另外存 PNG（2026-12-13 使用者決定，任務單 021）
- 程式還開著時解除安裝：動手前先檢查、有檔案正在使用就什麼都不動；拆的順序改成「應用程式」項目和 uninstall.exe 最後拆（2026-12-13 使用者看過 021 手動測試後決定，任務單 024）
- 解除安裝放進回收筒後先倒數 4 秒，期間可以按「復原」，倒數完才真的拆；不用確認視窗（2026-12-13 使用者決定，照舊專案的做法，任務單 025）
- 解除安裝畫面的圖示改用打包時放的那張：安裝時存成解除安裝資料夾的 `icon.png`（記日誌），沒有才從主程式挖。推翻 021「不存 PNG」的決定，因為打包的人自己放圖或套 G3 時，安裝和解除安裝兩個畫面會不一樣（2026-12-13 使用者手測 025 後決定，任務單 026）
- 拖曳頁的圖示 90 → 128，兩邊中心拉到 150／450，視窗大小不變。使用者看實際視窗挑的，截圖不準（2026-12-13，任務單 027）
- 換頁改成「先淡出、再淡入」（舊頁先消失，新頁才出來，約 0.3 秒停穩）；結果符號從 0.85 倍長到原本大小、不過頭。原本兩頁同時半透明重疊，符號從 0.5 倍彈出、過頭再回來，約 0.7 秒，使用者覺得拖泥帶水。依據：NN/g 換頁 200–300 ms、Material 的 fade through、Apple「沒有手勢動量就不彈」（2026-12-13 使用者手測 024 時提出、看過實際視窗同意）
- 安裝頁兩個圖示平常都有淡影子，由程式照形狀畫，資料夾換成無影子的圖（2026-12-13 使用者看過比較圖後決定，任務單 023）

## M2 第二步：打包核心

依賴關係：030 → 031、032（可以同時做）→ 033 → 034

| # | 標題 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [030](m2/030-builder-crate.md) | 打包核心程式庫：把 make_installer 搬成 `builder` crate | 否 | Sonnet | Opus | 完成 |
| [031](m2/031-scan-and-guess.md) | 掃描來源資料夾、猜預設值 | 否 | Sonnet | Opus | 完成 |
| [032](m2/032-readable-id.md) | 可讀 ID：檢查、建議值、算出 App ID | 否 | Opus | — | 完成 |
| [033](m2/033-build-config.md) | 打包設定檔（`.dew.json`）讀寫 | 否 | Sonnet | Opus | 完成 |
| [034](m2/034-builder-cli.md) | 打包命令列 `dew-builder` | 否 | Sonnet | Opus | 完成 |
| [035](m2/035-g3-round-icon.md) | 打包時套 G3 圓角 | 否 | Opus | Opus | 完成 |

## M2 第四步：打包畫面（`Dew.exe`）

依賴關係：036 → 037 → 038 → 039 → 040 → 041 → 042 → 043 → 044 → 045；044 → 046

| # | 標題 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [036](m2/036-shared-ui-crate.md) | 把安裝畫面的共用畫法抽成 `crates/ui` | 否 | Sonnet | Opus | 完成 |
| [037](m2/037-packager-window.md) | 打包工具 `Dew.exe` 的視窗和第一頁 | 否 | Sonnet | Opus | 完成 |
| [038](m2/038-packager-form.md) | 打包工具的填資料頁 | 否 | Sonnet | Opus | 完成 |
| [039](m2/039-packager-build.md) | 打包工具的製作和完成頁 | 否 | Sonnet | Opus | 完成 |
| [040](m2/040-packager-polish.md) | 打包工具畫面照 Apple 準則修一輪 | 否 | Sonnet | Opus | 完成 |
| [041](m2/041-packager-done-pop.md) | 完成頁的輕量完成動畫 | 否 | Sonnet | Opus | 完成 |
| [042](m2/042-packager-feedback-2.md) | 打包工具第二輪手測回饋 | 否 | Sonnet | Opus | 完成 |
| [043](m2/043-installer-exe-resources.md) | 做出來的安裝檔帶圖示和版本資訊 | 否 | Sonnet | Opus | 完成 |
| [044](m2/044-m2-acceptance.md) | M2 驗收：用 Dew.exe 打包、正式環境裝拆一次 | 否 | Opus | — | 完成 |
| [045](m2/045-icon-sizes.md) | 安裝檔外層圖示滿版、垃圾桶縮到跟圖示一樣高 | 否 | Sonnet | — | 完成 |
| [046](m2/046-acceptance-feedback.md) | M2 驗收回饋：只有上方能拖、先查程式開著再倒數 | 是 | Opus | Opus | 完成 |

`make_installer` 在 034 被 `dew-builder` 取代（M1 單子裡提到它的地方是歷史紀錄，不改）。

## M3：體積和效能

| # | 標題 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [047](m3/047-m3-baseline.md) | 量現況：體積、開啟時間、打包和裝拆速度 | 否 | Opus | — | 完成 |
| [048](m3/048-drop-xz-extreme.md) | 打包的 xz 拿掉 extreme | 否 | Opus | — | 完成 |
| [049](m3/049-xz-level6-threads.md) | 打包改成 xz 等級 6、最多 4 核心 | 否 | Opus | — | 完成 |
| [050](m3/050-xz-threaded-decode.md) | 安裝時用多核心解壓 | 是 | Opus | Opus | 完成 |

## M4：升級、重裝、降版

依賴關係：051、052、055 隨時可以做；052 → 053 → 054；051＋054 → 057 → 058 → 059、060（可以同時做）；055 → 056；055＋057 → 061；057＋059＋060＋061 → 062 → 063；058＋059 → 064 → 063；062 → 065 → 066 → 063。067 和 068 是 M4 驗收後，CI 執行時發現的問題。067 不依賴其他單，067 → 068

| # | 標題 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [051](m4/051-version-compare.md) | 版本號比較 | 否 | DeepSeek | Opus | 完成 |
| [052](m4/052-journal-new-ops.md) | 日誌新增 replace_file、remove_file、abort | 是 | Opus | — | 完成 |
| [053](m4/053-undo-new-ops.md) | 倒著還原支援取代、移除檔案 | 是 | Opus | — | 完成 |
| [054](m4/054-multi-run-uninstall.md) | 解除安裝、判斷「裝過沒」改成看多段日誌 | 是 | Opus | — | 完成 |
| [055](m4/055-conflict-folder-name.md) | 清單和打包設定多一格「撞名時的名稱」 | 否 | DeepSeek | Opus | 完成 |
| [056](m4/056-packager-conflict-field.md) | 打包工具放「撞名時的名稱」那一格 | 否 | DeepSeek | Opus＋使用者看實際視窗 | 完成 |
| [057](m4/057-check-upgrade-kind.md) | 安裝檔開啟時判斷第一次、升級、重新安裝、降版 | 是 | Opus | — | 完成 |
| [058](m4/058-upgrade-files.md) | 升級的安裝流程：只寫有變的檔案 | 是 | Sonnet | Opus | 完成 |
| [059](m4/059-upgrade-finish.md) | 升級的收尾：刪備份、改過的留在旁邊、可以重跑 | 是 | Sonnet | Opus | 完成 |
| [060](m4/060-upgrade-in-use.md) | 升級前先查程式有沒有開著 | 是 | Sonnet | Opus | 完成 |
| [061](m4/061-conflict-folder-install.md) | 預設位置有別人的同名資料夾時，找出撞名時的名稱 | 是 | Sonnet | Opus | 完成 |
| [062](m4/062-upgrade-screens.md) | 畫面：升級、重新安裝、降版警告、撞名 | 否 | DeepSeek | Opus＋使用者看實際視窗 | 完成 |
| [064](m4/064-upgrade-shortcut.md) | 升級時更新開始功能表捷徑 | 是 | Sonnet | Opus | 完成 |
| [065](m4/065-color-tokens.md) | 顏色改為依用途分組，並符合對比標準 | 否 | DeepSeek | Opus＋使用者看截圖 | 完成 |
| [066](m4/066-open-button-label.md) | 完成頁的「開啟」按鈕寫出程式名稱 | 否 | Sonnet | Opus＋使用者看截圖 | 完成 |
| [067](m4/067-test-reduced-motion.md) | 打包工具的測試不再受電腦的動畫設定影響 | 否 | DeepSeek | Opus | 完成 |
| [068](m4/068-ci-stub-tests.md) | 系統資料夾不存在時仍取得路徑，測試的暫存資料夾改用長檔名 | 是 | Sonnet | Opus | 完成 |
| [063](m4/063-m4-acceptance.md) | M4 驗收 | 否 | Opus | 使用者手動裝拆 | 完成 |

M4 的決定都在 ADR-0013（2026-12-15 使用者同意）。原本給 Sonnet 的單改給 OpenCode 的 `build`（DeepSeek V4.1 Flash，免費）跑，做完由 Opus 看 diff、跑三個檢查再 commit（2026-12-15 使用者決定）。2026-12-16 起 Opus 只審查不寫程式，危險區的單由 Claude Code 的 Sonnet 小幫手實作，Opus 逐行審查；換到 OpenCode 時要 `review` 審。

## M5 第一項：架構檢討

2026-12-18 以 `improve-codebase-architecture` 檢討架構，找出七個可以加深的模組。使用者決定先把三個建議度最高的拆成任務單：名稱與版本號的規則（069～071）、日誌項目的先記再做（072～074）、安裝狀態與收拾（075～078）。

依賴關係：069、070 可以同時做，070 → 071；072 → 073 → 074 → 075 → 076 → 077 → 078 → 079 → 080

| # | 標題 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [069](m5/069-folder-name-rules.md) | 安裝資料夾名稱的規則只留在負載一份 | 是 | Sonnet | Opus | 完成 |
| [070](m5/070-version-rules.md) | 版本號的比較搬到負載，打包時提示比不出新舊的版本號 | 否 | DeepSeek | Opus | 完成 |
| [071](m5/071-packager-version-hint.md) | 打包工具在畫面上顯示版本號的提示 | 否 | DeepSeek | Opus＋使用者看實際視窗 | 完成 |
| [072](m5/072-journal-helpers.md) | 收掉日誌相關的重複小工具 | 是 | Sonnet | Opus | 完成 |
| [073](m5/073-recorder-checks-roots.md) | 先記再做都經過同一個入口，記之前一律檢查允許的根 | 是 | Sonnet | Opus | 完成 |
| [074](m5/074-op-kind-rules.md) | 日誌項目種類共用的問題由 `Op` 回答 | 是 | Sonnet | Opus | 完成 |
| [075](m5/075-install-state.md) | 安裝前檢查和真正安裝共用同一份「安裝狀態」判斷 | 是 | Sonnet | Opus | 完成 |
| [076](m5/076-rewind.md) | 三條收拾路徑共用同一個「倒回」操作 | 是 | Sonnet | Opus | 完成 |
| [077](m5/077-install-skeleton.md) | 全新安裝和升級共用一輪安裝的骨架 | 是 | Sonnet | Opus | 完成 |
| [078](m5/078-cancel-and-stop-points.md) | 停靠點的取消與故意失敗收成一個函式，並檢查測試的停靠點清單 | 是 | Sonnet | Opus | 完成 |
| [079](m5/079-ops-remove.md) | 刪除檔案的底層工具搬到 `ops::remove`，解開 `undo` 與 `ops` 的互相依賴 | 是 | Sonnet | Opus | 完成 |
| [080](m5/080-rename-no-replace.md) | 搬檔案一律不覆蓋，`move_aside` 與收尾共用 `rename_new` | 是 | Sonnet | Opus | 完成 |
| [081](m5/081-build-uses-scan.md) | 打包時走訪來源資料夾改用 `scan`，遇到連結就停止 | 否 | DeepSeek | Opus | 完成 |
| [082](m5/082-pending-read-bound.md) | 讀未完成標記時，讀取的長度也以上限為限 | 是 | Sonnet | Opus | 完成 |
| [083](m5/083-packager-error-text.md) | 打包工具對每一種錯誤各顯示一句畫面用的文字 | 否 | DeepSeek | Opus | 完成 |
| [084](m5/084-reinstall-missing-dir.md) | 安裝資料夾被刪除時，照升級的流程重新建立並安裝 | 是 | Sonnet | Opus | 完成 |
| [085](m5/085-screen-copy.md) | 修改六句不符合規則的畫面文字 | 否 | DeepSeek | Opus＋使用者看實際視窗 | 完成 |
| [086](m5/086-folder-from-readable-id.md) | 程式名稱取不出安裝資料夾名稱時，改用可讀 ID 的最後一段 | 否 | DeepSeek | Opus | 完成 |
| [087](m5/087-m5-hand-test.md) | M5 第四項手測 | 否 | Opus | 使用者手動操作 | 完成 |
| [088](m5/088-output-file-name.md) | 預設的安裝檔名稱改為「名稱-版本-setup.exe」 | 否 | DeepSeek | Opus | 完成 |

## M6 第一項：裝給整台電腦

| 單 | 做什麼 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [089](m6/089-exp13-elevation-flow.md) | 實驗 13，比較三種提升權限的流程 | 否 | Sonnet | Opus＋使用者手測 | 完成 |
| [090](m6/090-scope-in-env-journal-registry.md) | 環境、日誌和登錄表操作認得整台電腦的範圍 | 是 | Sonnet | Opus | 完成 |
| [091](m6/091-scope-in-manifest-and-cli.md) | 負載清單新增預設範圍和鎖定範圍兩個欄位，命令列的打包工具可以設定 | 否 | DeepSeek | Opus | 完成 |
| [092](m6/092-packager-scope-switches.md) | 打包工具的「進階」新增範圍的兩個開關 | 否 | DeepSeek | Opus＋使用者看實際視窗 | 完成 |
| [093](m6/093-decide-scope.md) | 判斷是否已經安裝時檢查兩種範圍，並決定這次安裝的範圍 | 是 | Sonnet | Opus | 完成 |
| [094](m6/094-pipe-and-messages.md) | 安裝畫面與寫檔程式之間的具名管道和訊息格式 | 是 | Sonnet | Opus | 完成 |
| [095](m6/095-worker-mode.md) | 寫檔程式的執行模式，以及安裝畫面端的驅動函式 | 是 | Sonnet | Opus | 完成 |
| [096](m6/096-install-ui-scope.md) | 安裝畫面新增範圍的勾選框、等待權限的狀態和新的結果頁 | 否 | DeepSeek | Opus＋使用者看截圖 | 完成 |
| [097](m6/097-machine-uninstall-worker.md) | 寫檔程式可以執行整台電腦範圍的解除安裝，並把自己改名搬走 | 是 | Sonnet | Opus | 完成 |
| [098](m6/098-m6-hand-test.md) | M6 第一項手測 | 否 | Opus | 使用者手動操作 | 完成 |
| [099](m6/099-scope-switch-rename.md) | 鎖定範圍的開關改為「允許在安裝時變更安裝範圍」 | 否 | DeepSeek | Opus＋使用者看實際視窗 | 完成 |
| [100](m6/100-install-flow-scope.md) | 安裝流程改用兩種範圍的判斷，整台電腦範圍以權限確認視窗啟動寫檔程式 | 是 | Sonnet | Opus＋使用者手測 | 完成 |
| [101](m6/101-scope-checkbox-hover.md) | 加強勾選框在滑鼠移上去和按下時的變化 | 否 | DeepSeek | Opus＋使用者看截圖 | 完成 |
| [102](m6/102-scope-fixed-when-unfinished.md) | 有上次沒做完的安裝或解除安裝時，範圍固定在那個範圍 | 是 | Sonnet | Opus | 完成 |
| [103](m6/103-installer-cache-folder.md) | 本程式自己的資料夾改名為「Installer Cache」，每個程式各有一個資料夾 | 是 | Sonnet | Opus | 完成 |
| [104](m6/104-exp14-machine-self-delete.md) | 實驗 14，確認整台電腦範圍的解除安裝程式能刪除自己 | 否 | Sonnet | Opus＋使用者手測 | 完成 |
| [105](m6/105-machine-cache-permissions.md) | 整台電腦範圍的解除安裝資料夾自行設定存取權限 | 是 | Sonnet | Opus | 完成 |
| [106](m6/106-machine-uninstall-flow.md) | 解除安裝程式判斷範圍，整台電腦範圍以權限確認視窗啟動寫檔程式，並新增對應的畫面 | 是 | Sonnet | Opus＋使用者看截圖 | 完成，截圖待使用者確認 |
| [107](m6/107-uninstall-shield.md) | 整台電腦範圍的解除安裝畫面在「資源回收筒」前面顯示盾牌 | 否 | DeepSeek | Opus＋使用者看截圖 | 完成 |
| [108](m6/108-machine-shortcut-root.md) | 正式的整台電腦範圍可以使用所有人的程式集資料夾 | 是 | Sonnet | Opus | 完成 |
| [109](m6/109-machine-uninstall-in-place.md) | 整台電腦範圍的解除安裝畫面直接從解除安裝資料夾開啟，已有權限時不顯示盾牌 | 是 | Sonnet | Opus＋使用者手測 | 完成 |
| [110](m6/110-elevated-refuses-test-args.md) | 有系統管理員權限時不接受測試用的參數 | 是 | Sonnet | Opus＋使用者手測 | 完成 |
| [111](m6/111-pipe-pid-test-race.md) | 修正管道測試對順序的假設 | 否 | Sonnet | Opus | 完成 |

依賴關係如下。090 → 091 → 092。090、091 → 093。090 → 094 → 095。092 以外的單都要在 096 之前完成。096 → 100 → 102。096 → 101。102 → 103 → 104 → 105 → 097 → 106 → 107 → 108 → 098 → 109 → 110。094 → 111。092 → 099。

「待寫細」的單子要等它依賴的單子完成、簽章確定之後再補齊內容。2026-12-23 把 097 拆成 105、097 和 106 三張，依序是資料夾的存取權限、寫檔程式的解除安裝，以及判斷範圍和畫面。

## M6 第二項：多語系

| 單 | 做什麼 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [112](m6/112-i18n-base.md) | `ui` 新增語言、翻譯表的格式和依語言選字型 | 否 | DeepSeek | Opus | 完成 |
| [113](m6/113-setup-texts.md) | 安裝和解除安裝畫面的文字改用翻譯表 | 否 | DeepSeek | Opus | 完成 |
| [114](m6/114-setup-layout.md) | 修正安裝畫面在四種語言下的排版 | 否 | Sonnet | Opus＋使用者看截圖 | 完成 |
| [115](m6/115-worker-items.md) | 寫檔程式回報的項目改由畫面翻譯 | 是 | Sonnet | Opus | 完成 |
| [116](m6/116-message-boxes.md) | 系統訊息框的文字翻譯，並開始使用系統的語言 | 否 | Sonnet | Opus | 完成 |
| [117](m6/117-packager-texts.md) | 打包工具的文字改用翻譯表 | 否 | Sonnet | Opus＋使用者看截圖 | 完成 |
| [118](m6/118-packager-settings.md) | 打包工具儲存語言和最近使用的設定檔 | 否 | Sonnet | Opus | 完成 |
| [119](m6/119-welcome-window.md) | 打包工具的歡迎視窗和語言設定 | 否 | Sonnet | Opus＋使用者看實際視窗 | 完成 |
| [120](m6/120-i18n-hand-test.md) | M6 第二項手測 | 否 | Opus | 使用者手動操作 | 完成 |
| [121](m6/121-japanese-font.md) | 日文文字使用 BIZ UDPGothic | 否 | Sonnet | Opus＋使用者看截圖 | 完成 |
| [122](m6/122-break-at-punctuation.md) | 安裝畫面的說明文字優先在標點後面換行 | 否 | Sonnet | Opus＋使用者看截圖 | 完成 |
| [123](m6/123-text-tweaks.md) | 檔案說明改用英文、更新畫面的進度往下移、縮短歡迎視窗的說明 | 否 | Sonnet | Opus＋使用者看截圖 | 完成 |
| [124](m6/124-translation-review.md) | 依照翻譯審查修改文字 | 否 | DeepSeek、Sonnet | Opus＋使用者看截圖 | 完成 |
| [125](m6/125-dew-command.md) | 命令列放在 `bin` 資料夾，以 `dew` 呼叫 | 否 | Sonnet | Opus | 完成 |
| [126](m6/126-shared-messages.md) | 打包錯誤的翻譯移到 `builder` | 否 | Sonnet | Opus | 完成 |
| [127](m6/127-embed-stub.md) | 把空殼放進 `Dew.exe` 和命令列 | 否 | Sonnet | Opus | 完成 |
| [128](m6/128-cli-languages.md) | 命令列支援四種語言 | 否 | Sonnet | Opus＋使用者看翻譯 | 完成 |
| [129](m6/129-cli-text-tweaks.md) | 依照第二次翻譯審查修改命令列的文字 | 否 | Sonnet | Opus | 完成 |
| [130](m6/130-path-exe-config.md) | 負載、設定檔和命令列新增 `path_exe` | 否 | Sonnet | Opus | 完成 |
| [131](m6/131-path-journal.md) | 讀寫 PATH、兩種日誌項目、允許的根和還原 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [132](m6/132-path-install-flow.md) | 安裝、升級、解除安裝時處理 PATH，並通知其他視窗 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [133](m6/133-packager-path-dropdown.md) | 打包工具的「加入 PATH 的執行檔」下拉選單 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [134](m6/134-path-vm-test.md) | 在虛擬機自動測試 PATH | 否 | Opus | 不需要 | 完成 |
| [135](m6/135-busy-app-kinds.md) | 正在使用檢查傳回程式的種類 | 是 | Sonnet | Opus 逐行 | 完成 |
| [136](m6/136-end-apps-core.md) | 結束程式的核心 | 是 | Sonnet | Opus 逐行 | 完成 |
| [137](m6/137-end-apps-pages.md) | 結束程式的畫面 | 否 | Sonnet | Opus，文字和畫面由使用者確認 | 完成 |
| [138](m6/138-end-apps-flow.md) | 把結束程式接到更新和解除安裝 | 是 | Sonnet | Opus 逐行 | 完成 |
| [139](m6/139-end-apps-vm-test.md) | 在虛擬機測試結束程式 | 否 | Opus | 不需要 | 完成 |
| [140](m6/140-protected-app-kind.md) | 分辨以系統管理員權限執行的程式 | 是 | Sonnet | Opus 逐行 | 完成 |
| [141](m6/141-wait-for-services.md) | 等待短暫使用檔案的系統服務 | 是 | Sonnet | Opus 逐行 | 完成 |
| [142](m6/142-third-party-licenses.md) | 第三方套件的授權聲明 | 否 | Sonnet | Opus | 完成 |
| [143](m6/143-version-0-1-0.md) | 版本 0.1.0 和下載用的壓縮檔 | 否 | Sonnet | Opus | 完成 |
| [144](m6/144-readme-images.md) | README 的截圖和拖曳動畫 | 否 | Opus | 使用者看畫面 | 完成 |
| [145](m6/145-readme.md) | 英文和繁體中文的 README | 否 | Opus | 使用者看文字 | 完成 |
| [146](m6/146-go-public.md) | 公開前的最後檢查和發布 0.1.0 | 否 | Opus | 使用者逐項同意 | 完成 |
| [147](m6/147-remove-local-paths.md) | 移除成品中的本機路徑 | 否 | Sonnet | Opus | 完成 |
| [148](m6/148-release-workflow.md) | 由 GitHub Actions 編譯並發布 | 否 | Sonnet | Opus | 完成 |

依賴關係如下。112 → 113 → 114、115 → 116。112 → 117 → 118 → 119。116、119 → 120。120 的 B2 → 121 → 122 → 123。135 → 136、137 → 138 → 140 → 141 → 139。142 → 143。142、143、144 → 145 → 146。143 → 147 → 148 → 146。

## M7 第一項：桌面捷徑

設計見 ADR-0020。

| 單 | 做什麼 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [149](m7/149-desktop-shortcut-config.md) | 負載、設定檔和命令列新增 `desktop_shortcut` | 否 | DeepSeek | Opus | 完成 |
| [150](m7/150-desktop-shortcut-journal.md) | 桌面的位置、兩種日誌項目、允許的根和還原 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [151](m7/151-desktop-shortcut-install.md) | 安裝和更新時處理桌面捷徑 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [152](m7/152-packager-desktop-switch.md) | 打包工具的「建立桌面捷徑」開關 | 否 | DeepSeek | Opus，畫面由使用者確認 | 完成 |
| [153](m7/153-desktop-shortcut-test.md) | 虛擬機測試、畫面確認和 README | 否 | Opus | 畫面由使用者確認 | 完成 |

依賴關係是 149 → 150 → 151。149 → 152。153 依賴 151 和 152。

### M7 第二項：無訊息安裝（0.2.0）

設計在 ADR-0019。其他單子在前一張完成後依序撰寫。

| 編號 | 內容 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [154](m7/154-cross-volume-update.md) | App 安裝在其他磁碟機時也能更新 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [155](m7/155-silent-args-codes-log.md) | 無訊息模式的參數、結束代碼和記錄檔 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [156](m7/156-silent-uninstall.md) | 無訊息解除安裝 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [157](m7/157-silent-install.md) | 無訊息安裝，使用預設位置 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [158](m7/158-chosen-folder-checks.md) | 檢查和建立自訂的安裝資料夾 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [159](m7/159-chosen-folder-install.md) | 開放 `/dir` 並移除空的上層資料夾 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [160](m7/160-desktop-shortcut-default-on.md) | 新的設定預設建立桌面捷徑 | 否 | DeepSeek | Opus | 完成 |
| [161](m7/161-desktop-shortcut-after-install.md) | 安裝完成之後移除或重新建立桌面捷徑 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [162](m7/162-desktop-shortcut-checkbox.md) | 安裝完成畫面的「建立桌面捷徑」勾選框 | 否 | Sonnet | Opus 逐行審查 | 完成 |
| [163](m7/163-silent-vm-test-and-readme.md) | 無訊息安裝的虛擬機測試和 README | 否 | Opus | README 由使用者確認 | 完成 |
| [164](m7/164-silent-system-account.md) | 以 `SYSTEM` 帳號執行無訊息安裝 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [165](m7/165-packager-dll-protection.md) | `Dew.exe` 和命令列只從 System32 載入 DLL | 否 | DeepSeek | Opus，並以假 DLL 測試 | 完成 |
| [166](m7/166-update-check-core.md) | 檢查更新的查詢和設定 | 否 | DeepSeek | Opus 逐行審查 | 完成 |
| [167](m7/167-update-check-ui.md) | 檢查更新的畫面 | 否 | Sonnet | Opus 逐行審查，畫面由使用者確認 | 完成 |
| [168](m7/168-ime-space-key.md) | 輸入法為中文模式時，空白鍵沒有作用 | 否 | Sonnet | Opus，並在虛擬機測試 | 完成 |
| [169](m7/169-download-page-button.md) | 設定面板以按鈕開啟下載頁 | 否 | Sonnet | Opus 逐行審查，畫面由使用者確認 | 完成 |
| [170](m7/170-change-source-folder.md) | 更換要打包的資料夾並保留其他資料 | 否 | Sonnet | Opus 逐行審查，畫面由使用者確認 | 完成 |
| [171](m7/171-folder-error-text.md) | 來源資料夾的錯誤文字 | 否 | Sonnet | Opus 逐行審查 | 完成 |

## M8：0.3.0

| # | 標題 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [172](m8/172-update-key-scripts.md) | 產生金鑰、確認備份和簽署更新的指令碼 | 否 | DeepSeek | Opus 逐行審查 | 完成 |
| [173](m8/173-update-verify.md) | 驗證更新的簽章和內容 | 否 | DeepSeek | Opus 逐行審查 | 完成 |
| [174](m8/174-update-download.md) | 下載更新 | 否 | DeepSeek、Sonnet | Opus 逐行審查 | 完成 |
| [175](m8/175-update-folder.md) | 更新資料夾和安裝範圍 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [176](m8/176-updater.md) | 更新程式和重新開啟 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [177](m8/177-update-panel.md) | 打包工具的更新畫面 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [178](m8/178-installing-window.md) | 安裝更新時的小視窗 | 是 | Sonnet | Opus 逐行審查 | 完成 |
| [179](m8/179-dist-update-keys.md) | 檢查成品中的更新公鑰 | 否 | DeepSeek | Opus | 完成 |
| [180](m8/180-update-foreground.md) | 更新之後讓 Dew 顯示在最前方 | 否 | DeepSeek | Opus | 完成 |
| [181](m8/181-file-types-config.md) | 設定檔和負載的檔案類型 | 否 | DeepSeek | Opus | 完成 |
| [182](m8/182-file-types-registry.md) | 檔案關聯的登錄表、日誌和還原 | 是 | Sonnet | Opus | 完成 |
| [183](m8/183-file-types-install.md) | 安裝和升級時登錄檔案關聯 | 是 | Sonnet | Opus | 完成 |
| [184](m8/184-recycle-core.md) | 把修改過的檔案移到資源回收筒的核心 | 是 | Sonnet | Opus | 完成 |
| [185](m8/185-recycle-button.md) | 解除安裝完成畫面的「移到資源回收筒」按鈕 | 是 | Sonnet | Opus | 完成 |
| [186](m8/186-file-types-field.md) | 打包工具的檔案類型欄位 | 否 | DeepSeek | Opus | 完成 |
| [187](m8/187-form-scroll.md) | 填資料頁放不下時可以捲動 | 否 | Sonnet | Opus，手感由使用者確認 | 完成 |
| [188](m8/188-quiet-tests.md) | 執行測試時不跳出視窗 | 是，只改測試 | Sonnet | Opus | 完成 |
| [189](m8/189-background-view.md) | 安裝畫面的四種比例和背景圖 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [190](m8/190-path-plate.md) | 安裝路徑使用獨立而且較不明顯的底色 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [191](m8/191-arrow-and-portrait.md) | 可以替換的箭頭和上下排列的直式視窗 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [192](m8/192-stage-and-bar.md) | 背景圖畫面改成圖片區和下方的資訊區 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [193](m8/193-fixed-bar.md) | 下方的資訊區使用固定的高度 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [194](m8/194-choose-location.md) | 在安裝畫面更換安裝位置 | 是 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [195](m8/195-suggested-location-height.md) | 建議其他安裝位置的頁面使用一般的高度 | 否 | DeepSeek | Opus，畫面由使用者確認 | 完成 |
| [196](m8/196-background-payload.md) | 安裝檔可以包含背景、比例和箭頭 | 否 | DeepSeek | Opus | 完成 |
| [197](m8/197-background-build.md) | 打包時處理背景圖和箭頭 | 否 | DeepSeek、Sonnet | Opus | 完成 |
| [198](m8/198-stage-preview.md) | 打包工具在背景畫出安裝畫面的預覽 | 否 | Sonnet | Opus | 完成 |
| [199](m8/199-stage-page.md) | 在打包工具選擇安裝畫面的背景圖、比例和箭頭 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [200](m8/200-uninstall-screen-file.md) | 安裝時保存解除安裝畫面的背景圖 | 是 | Sonnet | Opus | 完成 |
| [201](m8/201-uninstall-stage.md) | 解除安裝畫面顯示背景圖 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [202](m8/202-uninstall-background-build.md) | 打包時指定解除安裝畫面的背景圖 | 否 | Sonnet | Opus | 完成 |
| [203](m8/203-uninstall-background-packager.md) | 在打包工具選擇解除安裝畫面的背景圖 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [204](m8/204-toggle-feedback.md) | 切換鈕的游標回應和過渡動畫，以及開關的按壓動畫 | 否 | Sonnet | Opus，動畫由使用者操作確認 | 完成 |
| [205](m8/205-uninstall-done.md) | 解除安裝完成時資源回收筒淡出 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [206](m8/206-form-tabs.md) | 填資料頁分成三個分頁 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [207](m8/207-confirm-discard.md) | 離開填資料頁之前確認要不要捨棄變更 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [208](m8/208-keyboard-focus.md) | 安裝範圍的勾選框可以用鍵盤操作，Shift+Tab 反向移動 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [209](m8/209-uninstall-enter.md) | 解除安裝畫面按 Enter 不再直接開始 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [210](m8/210-force-end-cancel.md) | 強制結束程式的頁面加上「取消」 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |

## M9：0.4.0

| # | 標題 | 危險區 | 建議模型 | 審查 | 狀態 |
|---|---|---|---|---|---|
| [211](m9/211-signing-password-lock.md) | 以 Windows Hello 保護主要金鑰的密碼 | 否 | Sonnet | Opus 逐行審查 | 完成 |
| [212](m9/212-sign-release.md) | 只能簽署新版本草稿的工具 | 否 | Sonnet | Opus 逐行審查，視窗由使用者確認 | 完成 |
| [213](m9/213-result-page-keys.md) | 結果頁的「取消」、Esc、鍵盤捲動和複製 | 否 | DeepSeek、Sonnet | Opus | 完成 |
| [214](m9/214-cancel-link.md) | 安裝中的「取消」和緩慢前進的進度條 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [215](m9/215-drag-hint.md) | 需要時才提示拖曳以外的操作 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [216](m9/216-cancel-build.md) | 製作期間可以取消 | 否 | Sonnet | Opus 逐行審查，畫面由使用者確認 | 完成 |
| [217](m9/217-fail-message.md) | 失敗的訊息可以完整閱讀和複製 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [218](m9/218-required-and-tab-error.md) | 標示必填的欄位和有錯誤的分頁 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |
| [219](m9/219-copy-feedback.md) | 複製成功時按鈕顯示「已複製」 | 否 | Sonnet | Opus，畫面由使用者確認 | 完成 |

## 全部單子共用的規定

- 程式碼放 `crates/` 底下，見 001。
- **測試絕對不碰使用者真的東西**：檔案一律在測試自己建的暫存資料夾；登錄表一律在 `HKCU\Software\DewTest\<每個測試自己的隨機名稱>` 底下，測完刪掉。做法見 001 的「環境 (Env)」。
- commit 前 `cargo fmt --check`、`cargo clippy --all-targets --locked -- -D warnings`、`cargo test --locked` 都要過。
- 有 `unsafe` 的地方，上面寫 `// SAFETY:` 說明為什麼安全。
- 錯誤訊息、註解用繁體中文。
