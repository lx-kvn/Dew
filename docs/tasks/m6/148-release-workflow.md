# 148：由 GitHub Actions 編譯並發布

- 狀態：完成（`d085485`）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：143、147
- 相關：任務單 146、`docs/releases/`

## 為什麼要做

使用者在 2026-12-26 決定從 0.1.0 開始由 GitHub Actions 編譯，並附上產出證明（artifact attestation）。產出證明記錄檔案由哪一個 repo、commit 和流程編譯，下載的人可以自行檢查。免費方案只有公開的 repo 可以使用。

## 要做什麼

新增 `.github/workflows/release.yml`。

### 啟動方式

- 推送 `v` 開頭的標籤時，執行完整的發布流程。
- 手動啟動（`workflow_dispatch`）時只編譯和上傳成品，不建立產出證明，也不建立發布頁。這個方式供公開之前試跑。

### 權限

整個流程的預設權限是 `contents: read`。各工作只加上需要的權限。

### 工作 `test`

執行和 `ci.yml` 相同的檢查，步驟和順序都不變。`CARGO_TARGET_DIR` 同樣設為 `target`。

### 工作 `build`

依賴 `test`，在 `windows-latest` 執行。權限是 `contents: read`、`id-token: write` 和 `attestations: write`。

1. 取出原始碼，安裝 Rust 1.93，不需要 `rustfmt` 和 `clippy`。`CARGO_TARGET_DIR` 設為 `target`，和 `ci.yml` 相同。
2. 以 `cargo metadata --no-deps --format-version 1 --locked` 取得 `builder` 套件的版本，寫入工作的輸出 `version`。由標籤啟動時，標籤必須等於 `v` 加上版本，不相等時停止並說明兩者的值。同時確認 `docs/releases/<版本>.md` 存在，手動啟動時也要確認。
3. 執行 `scripts/dist.ps1 -Out dist -Zip out/Dew-<版本>.zip`。
4. 執行 `dist/bin/dew.exe build packaging/dew.dew.json --version <版本> -o out/Dew-<版本>-setup.exe`。結束代碼不是 0 時停止。
5. 產生 `out/SHA256SUMS.txt`。每行是小寫的雜湊、兩個空格和檔名，換行使用 LF，編碼是不含 BOM 的 UTF-8。
6. 由標籤啟動時，以 `actions/attest` 對 `out/` 中的壓縮檔和安裝檔建立產出證明。
7. 上傳 `out/` 的三個檔案，名稱是 `release`。找不到檔案時要失敗。

### 工作 `draft`

依賴 `build`，只在由標籤啟動時執行，使用 `ubuntu-latest`。權限是 `contents: write`。

1. 取出原始碼，下載 `release` 的檔案。
2. 以 `sha256sum -c` 核對檔案。
3. 以 `gh release create` 建立草稿，附上三個檔案。使用 `--draft`、`--prerelease`、`--verify-tag`，標題是 `Dew <版本>`，內容來自 `docs/releases/<版本>.md`。建立之前先以 `gh release list` 確認沒有相同標籤的發布頁或草稿，已經存在時停止。`gh release create --draft` 不檢查相同標籤的草稿，所以不能只依賴它失敗。

流程不會自動公開草稿。由使用者確認之後再手動發布。

### 安全要求

- 所有 `uses` 都固定到完整的 commit SHA，後面以注釋寫上版本。SHA 由 `gh api repos/<擁有者>/<名稱>/commits/<版本> -q .sha` 取得，版本依序是 `actions/checkout` 的 `v4`、`dtolnay/rust-toolchain` 的 `1.93`、`actions/attest` 的 `v4`、`actions/upload-artifact` 的 `v4` 和 `actions/download-artifact` 的 `v4`。
- `dtolnay/rust-toolchain` 的 Rust 版本由固定的 SHA 決定，目前是 1.93.1。這個動作沒有 `toolchain` 參數，所以在 SHA 後面的注釋寫明版本。
- `actions/checkout` 設定 `persist-credentials: false`。
- 不可以在 `run` 的內容中直接插入 `${{ github.ref_name }}` 這類由外部決定的值。先放進 `env`，再由環境變數讀取。
- 不使用快取，避免成品受到其他流程的內容影響。

## 要改的檔案

- `.github/workflows/release.yml`

## 做完長什麼樣子

- YAML 可以正確解析。`build` 的 PowerShell 步驟在本機以相同的內容執行成功。
- 本機模擬標籤和版本不相等時會停止。
- 注釋以書面中文說明原因。

## 不要做的事

- 不要 commit、推送、建立標籤、啟動流程或建立發布頁。
- 不要修改 `ci.yml`、`scripts/dist.ps1` 和任何 Rust 程式。
- 不要執行 `Dew.exe` 和任何安裝檔，只可以執行 `dew.exe build` 和 `dew.exe --help`。

## 結果

- 2026-12-26 在私人 repo 手動啟動流程，檢查和編譯都成功，共約 11 分鐘。下載的檔案和 `SHA256SUMS.txt` 一致，成品不含本機路徑，也不含 GitHub 編譯環境的路徑。
- 試跑的壓縮檔在虛擬機測試 15 項，全部通過。
- 試跑的安裝檔第一次測試 10 項，有 1 項失敗。測試在開啟新的終端機之後最多等待 10 秒，當時沒有等到 `dew` 的輸出。測試加上時間紀錄並將等待時間延長到 60 秒之後，10 項全部通過。兩次啟動分別花費 8.8 秒和 6.0 秒，其中 `dew` 本身都不到 1 秒，其餘時間大多用在虛擬機啟動終端機。原本的等待時間因此過短。失敗的那一次沒有時間紀錄，所以這個原因是由重測結果推論。
- 使用者詢問流程是否使用快取。發布流程不使用快取，原因寫在安全要求。使用者決定在 `ci.yml` 使用快取，只保存相依套件，並且只有 `main` 可以寫入。同一個 commit 執行三次，第一次沒有快取，clippy 和 stub 以外的測試共 119 秒，整個檢查 383 秒。後兩次使用快取，這兩步分別共 33 秒和 37 秒，整個檢查是 298 秒和 293 秒。快取大小約 161 MB，讀取需要 8 秒。stub 的測試一次只執行一個，三次都約 220 秒，不受快取影響。
- repo 公開之後推送 `v0.1.0` 標籤，流程的三個工作都成功，草稿附有壓縮檔、安裝檔和雜湊清單。
- `gh attestation verify` 確認兩個檔案都由 `v0.1.0` 對應的 commit 在 GitHub 的機器上編譯。內容改過的安裝檔無法通過驗證。
- 草稿的安裝檔在虛擬機測試 10 項，壓縮檔測試 9 項，全部通過。
