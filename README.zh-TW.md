<div align="center">

<img src="docs/images/dew-icon.png" alt="" width="112">

<h1>Dew</h1>

將 Windows 應用程式打包成拖曳即可安裝的安裝檔。

[![最新版本](https://img.shields.io/github/v/release/lx-kvn/Dew?include_prereleases&label=%E7%89%88%E6%9C%AC&color=1b9cc9)](https://github.com/lx-kvn/Dew/releases)
[![測試狀態](https://img.shields.io/github/actions/workflow/status/lx-kvn/Dew/ci.yml?branch=main&label=%E8%87%AA%E5%8B%95%E6%B8%AC%E8%A9%A6)](https://github.com/lx-kvn/Dew/actions/workflows/ci.yml)
[![平台：Windows 11](https://img.shields.io/badge/%E5%B9%B3%E5%8F%B0-Windows%2011-1b9cc9)](#開始使用)
[![MIT 授權條款](https://img.shields.io/badge/%E6%8E%88%E6%AC%8A-MIT-1b9cc9)](LICENSE)

[下載](https://github.com/lx-kvn/Dew/releases) • [開始使用](#開始使用) • [命令列](#命令列) • [已知限制](#已知限制)

[English](README.md) | **繁體中文**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/install-zh-TW-dark.webp">
  <img src="docs/images/install-zh-TW-light.webp" alt="將「My App」的圖示拖曳到安裝位置，接著顯示進度列和「已安裝」的訊息" width="680">
</picture>

</div>

Dew 可以將 Windows 應用程式打包成單一安裝檔。安裝時，只要將 App 圖示拖曳到資料夾，操作方式與 macOS 的磁碟映像檔相同。

> [!NOTE]
> Dew 0.3.0 是早期版本。正式發布 App 之前，請先用測試的 App 試用。

## 功能

**安裝 App 的人**

- 拖曳圖示即可安裝，拖曳到資源回收筒即可解除安裝。兩者都可以用鍵盤操作。
- 預設只為目前使用者安裝，不需要系統管理員權限。
- 第一次安裝時，可以選擇其他安裝位置。
- 安裝失敗或取消時，會還原已經做的變更。
- 更新時只取代有變更的檔案，並保留使用者修改過的檔案。
- 解除安裝之後，可以將修改過的檔案移到資源回收筒。
- 更新或解除安裝時，如果 App 正在執行，畫面會提供結束 App 的按鈕。
- 安裝檔會依照 Windows 的顯示語言，使用繁體中文、簡體中文、英文或日文，也支援淺色和深色模式。

**打包 App 的人**

- 可以用 Dew 的視窗或命令列製作安裝檔。
- 可以選擇為目前使用者或所有使用者安裝，並決定安裝時能否變更。
- 可以將 App 內的命令列工具加入 PATH。
- 可以設定 App 能開啟的檔案類型。使用者已經以其他 App 開啟的類型不會變更。
- 可以建立桌面捷徑。安裝完成之後，使用者可以取消勾選來移除它。
- 可以由指令碼或部署工具以無訊息的方式安裝和解除安裝。
- 可以使用 App 內的圖示或自己的 PNG 圖片，也可以套用圓角。
- 可以加入背景圖、選擇視窗比例，以及更換箭頭。解除安裝畫面可以使用相同的背景圖、另外選擇圖片，或不使用背景圖。
- 可以在「設定」中更新 Dew。Dew 確認更新的簽章之後才會安裝。
- 安裝檔比壓縮後的 App 約多 1.5 MB，安裝時不需要下載其他執行環境。

<table>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/packager-zh-TW-dark.png">
        <img src="docs/images/packager-zh-TW-light.png" alt="Dew 的視窗，已填入名稱、版本、發行者、可讀 ID 和主程式">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/uninstall-zh-TW-dark.png">
        <img src="docs/images/uninstall-zh-TW-light.png" alt="將「My App」的圖示拖曳到資源回收筒">
      </picture>
    </td>
  </tr>
  <tr>
    <td align="center">製作安裝檔</td>
    <td align="center">解除安裝 App</td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/packager-background-zh-TW-dark.png">
        <img src="docs/images/packager-background-zh-TW-light.png" alt="Dew 的「安裝畫面」分頁，已選擇背景圖並顯示預覽">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/background-zh-TW-dark.png">
        <img src="docs/images/background-zh-TW-light.png" alt="「My App」的安裝畫面，背景是霧中的山和湖">
      </picture>
    </td>
  </tr>
  <tr>
    <td align="center">加入背景圖</td>
    <td align="center">加入背景圖的安裝畫面</td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/icon-original-zh-TW-dark.png">
        <img src="docs/images/icon-original-zh-TW-light.png" alt="安裝檔的畫面，方形圖示比旁邊的資料夾大">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/icon-rounded-zh-TW-dark.png">
        <img src="docs/images/icon-rounded-zh-TW-light.png" alt="相同的安裝檔畫面，圖示套用圓角，四周留有邊距">
      </picture>
    </td>
  </tr>
  <tr>
    <td align="center">原始圖示</td>
    <td align="center">套用圓角</td>
  </tr>
</table>

## 開始使用

1. 從 [Releases](https://github.com/lx-kvn/Dew/releases) 下載安裝檔並安裝 Dew。不想安裝時，可以下載 ZIP 檔並解壓縮。
2. 開啟 Dew，將 App 所在的資料夾拖曳到視窗中。
3. 填寫可讀 ID，例如 `com.example.myapp`。確認其他資料，然後按一下「製作安裝檔」。

資料夾必須包含可以直接執行的 App，例如編譯完成的 `.exe` 和它需要的檔案。Dew 不會編譯原始碼。

> [!WARNING]
> Dew 會打包資料夾中的所有檔案，無法排除個別檔案。製作安裝檔之前，請先移除金鑰、密碼和測試資料。

Dew 需要 64 位元的 Windows。目前已經在 Windows 11 測試，還沒有在 Windows 10 測試。

> [!IMPORTANT]
> Dew 和它製作的安裝檔都沒有數位簽章，因此開啟時 Windows 可能會顯示安全性警告。Dew 不會替安裝檔加上簽章。

Releases 頁面的檔案由 GitHub Actions 編譯。使用 [GitHub CLI](https://cli.github.com) 可以確認檔案是由這個 repo 編譯：

```powershell
gh attestation verify Dew-0.3.0-setup.exe -R lx-kvn/Dew
```

### 發布新版本

使用相同的可讀 ID 和新的版本，再製作一次安裝檔。使用者執行新的安裝檔，就會更新已安裝的 App。

開啟之前的 `.dew.json` 設定檔，按一下「變更資料夾」選擇新版本的資料夾，其他資料會保留。

App 不會自動更新。Dew 製作的安裝檔不會連線到網路。

Dew 的視窗只有在檢查和下載 Dew 的新版本時才會連線到網路。它會從 GitHub 取得這些資料，不會傳送與使用者或 App 有關的資料。自動檢查預設為關閉，可以在「設定」中開啟，也可以在同一個位置手動檢查。按下更新的按鈕之後，Dew 才會下載更新。使用 ZIP 檔的版本時，Dew 會開啟下載頁。

## 安裝檔會變更的項目

| 項目 | 目前使用者 | 所有使用者 |
|---|---|---|
| App 的檔案 | `%LOCALAPPDATA%\Programs` | `%ProgramFiles%` |
| 解除安裝程式和安裝記錄 | `%LOCALAPPDATA%\Installer Cache` | `%ProgramFiles%\Common Files\Installer Cache` |
| 「開始」功能表捷徑 | 使用者的「開始」功能表 | 所有使用者的「開始」功能表 |
| 桌面捷徑（關閉此選項時不建立） | 使用者的桌面 | 所有使用者的桌面 |

安裝檔也會在 Windows 設定的「已安裝的應用程式」中加入 App。指定命令列工具時，還會將工具所在的資料夾加入 PATH。

指定檔案類型時，安裝檔會登錄 App 能開啟這些類型。沒有其他 App 能開啟的類型，按兩下檔案就會啟動這個 App。已經有其他 App 時，不變更使用者的預設 App，使用者可以用「開啟檔案」選擇這個 App。

解除安裝會移除上述項目，並保留以下檔案：

- 安裝之後修改過的檔案。
- 使用者或 App 在安裝資料夾中新增的檔案。
- App 儲存在其他位置的資料，例如 `%APPDATA%` 中的設定。

有修改過的檔案時，解除安裝的完成畫面會列出它們，並提供移到資源回收筒的按鈕。使用者或 App 新增的檔案不會移動。資源回收筒放不下的檔案會留在原本的位置。

## 無訊息安裝

由指令碼或部署工具安裝時，在安裝檔後面加上 `/quiet`，就不會顯示任何視窗：

```powershell
& ".\My App-1.0.0-setup.exe" /quiet | Out-Null; $LASTEXITCODE
```

PowerShell 不會自動等待安裝檔結束。加上 `| Out-Null` 之後會等待，`$LASTEXITCODE` 則會顯示結束代碼。

| 參數 | 說明 |
|---|---|
| `/quiet` | 必要。不顯示任何視窗 |
| `/currentuser` | 為目前使用者安裝 |
| `/allusers` | 為所有使用者安裝。需要以系統管理員身分執行 |
| `"/dir=D:\Apps\My App"` | 安裝到這個資料夾。只能在第一次安裝時指定 |
| `/closeapps` | App 正在執行時要求它結束，最多等待 10 秒 |
| `/forcecloseapps` | 和 `/closeapps` 相同，但是 App 沒有結束時會強制結束。未儲存的變更會遺失 |
| `/allowdowngrade` | 允許以較舊的版本取代較新的版本 |

沒有指定範圍時，已安裝的 App 沿用原本的範圍，新安裝的 App 使用製作安裝檔時設定的範圍。

使用 `/allusers` 時，Dew 會建立路徑中不存在的資料夾，並設定成只有系統管理員可以修改。路徑中已經存在的資料夾如果可以由一般使用者修改，安裝檔會停止。

部署工具如果以 `SYSTEM` 帳號執行安裝檔，必須使用 `/allusers`。這時 `/closeapps` 無法結束使用者正在執行的 App，要改用 `/forcecloseapps`。

要以無訊息的方式解除安裝，請執行 App 在登錄中的解除安裝項目所記錄的 `QuietUninstallString` 命令。這個命令也可以加上 `/closeapps` 和 `/forcecloseapps`。

| 結束代碼 | 意義 |
|---|---|
| 0 | 已完成 |
| 1 | 失敗，所有變更都已還原 |
| 2 | 參數不正確，或程式無法啟動 |
| 10 | 需要系統管理員權限 |
| 11 | App 正在執行，或檔案正在使用中 |
| 12 | 已安裝較新的版本 |
| 13 | 安裝資料夾已被使用 |
| 14 | 無法使用 `/dir` 指定的資料夾 |
| 15 | 無法以這個範圍安裝 App |
| 16 | App 已經安裝，但是無法讀取安裝記錄 |
| 20 | 沒有完成，而且還有變更沒有還原。再執行一次會接著處理 |

之後可能會新增代碼，因此請將其他非零的代碼視為失敗。

每次執行都會取代 `Installer Cache\_logs` 中的記錄檔。`Installer Cache` 的位置列在上方的表格。解除安裝 App 之後，記錄檔會留下來。

## 命令列

安裝 Dew 之後，開啟新的終端機就可以執行 `dew`。使用 ZIP 檔時，命令列工具是 `bin\dew.exe`。將 `bin` 資料夾加入 PATH 之後，就可以用 `dew` 執行。

第一次使用時，先建立設定檔：

```powershell
dew init .\MyApp -o myapp.dew.json --id com.example.myapp --name "My App"
```

之後每個版本都用這個設定檔製作安裝檔：

```powershell
dew build myapp.dew.json --version 1.0.0
```

安裝檔 `My App-1.0.0-setup.exe` 會儲存在設定檔所在的資料夾。

建議將設定檔與原始碼放在一起，並且每個版本都使用相同的可讀 ID。ID 不同時，新版本會視為不同的 App。

要設定 App 能開啟的檔案類型，在 `dew init` 加上 `--file-type`，例如 `--file-type ".myapp=My App Document"`。等號後面的名稱可以省略。有多個類型時，重複使用這個參數。

要使用背景圖，在 `--background` 指定 PNG 或 JPEG 檔案：

```powershell
dew init .\MyApp -o myapp.dew.json --id com.example.myapp --background background.jpg
```

Dew 會從 10:7、16:9、4:3、1:1 和 3:4 中選擇最接近圖片的視窗比例。要自行指定時，加上 `--aspect`。視窗下方固定有一塊顯示資料夾和進度的純色區域，因此圖片的重點要放在靠上的位置。圖片的寬度建議至少 1440 像素，3:4 則至少 960 像素，在放大顯示的螢幕上才會清楚。

執行 `dew --help` 可以查看所有選項。

## 已知限制

- 無法安裝 Visual C++、.NET 等相依元件。
- 無法設定服務或排定的工作。
- 檔案類型一律使用主程式的圖示，而且無法自訂開啟檔案的命令。
- 以 Dew 0.1.0 製作的安裝檔所安裝的 App，要先以 Dew 0.2.0 以上版本製作的安裝檔更新，才能以無訊息的方式解除安裝。
- 還沒有測試使用自己的憑證簽署安裝檔。簽署之後，解除安裝程式仍然沒有簽章。
- 還沒有測試更新時結束以 Electron 製作的 App。
- 解除安裝只為目前使用者安裝的 App 之後，暫存資料夾會留下一份解除安裝程式。以無訊息的方式解除安裝時，則留在 `Installer Cache`。下次執行任何以 Dew 製作的安裝檔或解除安裝程式時，會移除這份檔案。

考慮中的功能列在 [Issues](https://github.com/lx-kvn/Dew/labels/enhancement)。

## 回報問題或建議功能

請在 [Issues](https://github.com/lx-kvn/Dew/issues) 回報問題，並提供 Windows 版本、Dew 版本和重現問題的步驟。建議新功能也請使用 Issues。

## 從原始碼編譯

需要 Rust 1.93 以上版本、Visual Studio 的 C++ 建置工具和 PowerShell 7。

```powershell
pwsh -File scripts/dist.ps1 -Out dist
```

`Dew.exe` 和 `bin\dew.exe` 會放在 `dist` 資料夾。執行測試的指令如下：

```powershell
cargo test --locked --workspace --exclude stub
```

```powershell
cargo test --locked -p stub -- --test-threads=1
```

設計決策放在 [docs/adr](docs/adr)，路線圖是 [docs/roadmap.md](docs/roadmap.md)。

## 授權條款

Dew 採用 [MIT 授權條款](LICENSE)。以 Dew 打包的 App 要採用哪一種授權，由 App 的作者決定。

每個安裝檔都含有 Dew 的一個小程式。這個程式已經附上 Dew 的授權條款和[第三方軟體聲明](THIRD-PARTY-LICENSES.txt)，不需要另外加入。
