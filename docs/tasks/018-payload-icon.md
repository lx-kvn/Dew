# 018：清單裡放程式圖示

- 狀態：進行中（負載那半完成，make_installer 的 --icon 還沒做）
- 危險區：是（讀的是外來檔案裡的資料，壞資料只能得到錯誤或預設圖示）
- 建議模型：Opus
- 審查：—（Opus 自己寫）
- 依賴：002
- 相關：ADR-0008（負載格式 v1：清單加欄位不用升版本）、實驗 05 README「從 exe 挖圖示要 11 ms」

## 為什麼

真的安裝檔裡，主程式壓縮在負載裡，畫面打開時拿不到它的圖示。2026-12-13 使用者決定：**打包時存一張圖進安裝檔**。畫面一開就有圖、不用解壓，也省掉開啟時從 exe 挖圖示的 11 ms。

## 要做什麼

1. 清單加一個**可以省略**的欄位 `icon_png`：PNG 檔的內容，JSON 裡用 base64 寫。讀的時候檢查：
   - base64 解得開；解出來 ≤ 1 MB；開頭是 PNG 的 8 bytes 簽名。
   - 不合格 → **整份清單讀取失敗**（跟其他欄位一樣，壞資料不猜），不是悄悄忽略。
   - 省略 → `None`，畫面用一般的程式圖示。
   - 舊的安裝檔（沒有這個欄位）照樣讀得懂；格式版本號不用升（ADR-0008「清單加欄位不用升版本」）。
2. 寫的那邊（`payload` 的寫入）照樣檢查同一套規則，不合格就拒絕寫。
3. `make_installer`（手動測試用的小工具）加 `--icon <png 檔>`：
   - 有給就直接用那張 PNG（打包的人自己準備的圖）。
   - 沒給就從主程式挖 256 px 的圖示（`SHDefExtractIconW`），用 WIC 轉成 PNG 存進去；挖不到就不放。
   - 這段只在 `make_installer` 裡，空殼本體不會有「轉 PNG」的程式碼。
4. ADR-0008 的清單欄位表補一列 `icon_png`，寫上規則和日期。

畫面怎麼解碼、解碼失敗怎麼辦，是 019／020 的事（WIC 解不開 → 一般程式圖示，不能讓畫面打不開）。

## 要改的檔案（不在這裡的不要碰）

- `crates/payload/src/manifest.rs`、`crates/payload/src/write.rs`、`crates/payload/src/tests.rs`
- `crates/payload/Cargo.toml`（如果需要 base64；能用自己寫的小函式就不要加套件，`crates/stub/src/journal/b64.rs` 可以參考）
- `crates/stub/examples/make_installer.rs`
- `crates/stub/Cargo.toml`（`make_installer` 用到的 `windows` 功能，只加在 `[dev-dependencies]` 或 example 需要的地方，不要讓空殼本體多載東西）
- `docs/adr/0008-payload-format-v1.md`

## 做完長什麼樣子

- 測試：有圖示、沒圖示的清單都能寫、能讀，讀回來一模一樣。
- 測試：base64 壞掉、解出來超過 1 MB、不是 PNG 簽名 → 讀取失敗、寫入也拒絕。
- 測試：沒有 `icon_png` 的舊清單 JSON（直接寫字串）讀得懂。
- 現有「每一個 byte 都改過」的防壞資料測試，用一份**有圖示**的負載也跑一次，還是只會得到錯誤或正確的資料。
- 手動：用 `make_installer` 打包 Haze（`../實驗/測試資料/haze-0.2.0/`），不給 `--icon`，清單裡有圖示。
- 三個自動檢查都過。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

## 不要做的事

- 不要做圓角（G3 連續曲率圓角）、縮放、裁切。那是打包工具的事（路線圖「之後」），空殼只負責把 PNG 畫出來。
- 不要升負載格式版本號。
- 不要碰畫面。
