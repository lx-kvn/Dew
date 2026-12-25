# 128：命令列支援四種語言

- 狀態：完成（commit 訊息開頭為「feat(builder): 命令列支援四種語言」）
- 危險區：否
- 建議模型：Sonnet
- 審查：Opus
- 依賴：126、127
- 相關：路線圖的「在終端機以 `dew` 呼叫命令列」

## 要做什麼

命令列目前只有繁體中文，而且部分句子是口語。這張單讓命令列的說明和訊息支援繁體中文、簡體中文、英文和日文。打包的結果和結束代碼不變。

2026-12-25 使用者提供了 Gemini 的翻譯審查。下面的表格已經納入採用的建議。同一次審查也影響打包工具的三種文字，一起在這張單修改。

## 要改的檔案

- `crates/builder/src/bin/dew-builder.rs`，以及新增 `crates/builder/src/bin/dew-builder/` 底下的模組。改用資料夾時，`Cargo.toml` 的 `[[bin]]` 名稱必須維持 `dew-builder`
- `crates/builder/src/texts.rs`、`messages.rs`、`lib.rs`、`tests.rs`、`error.rs`（只在需要取得欄位時）
- `crates/builder/tests/cli.rs`
- `crates/packager/src/texts.rs`、`form.rs`，以及因為文字改變而失敗的測試

## 1. 語言

- 新增選項 `--lang <值>`，值是 `zh-TW`、`zh-CN`、`en` 或 `ja`，比對時不分大小寫。這個選項可以放在命令的前面或後面。
- 沒有指定時使用 `Lang::system()`。命令列不讀取 `Dew.exe` 的語言設定。
- 值不正確時，以 `Lang::system()` 的語言顯示 `USE_LANG`。`--lang` 沒有值或重複指定時，分別使用 `USE_VALUE` 和 `USE_REPEAT`，語言同樣是 `Lang::system()`。
- `--lang` 要最先處理。`dew --lang ja --help` 顯示日文說明，`dew --lang ja` 沒有命令時顯示日文的 `USE_NO_COMMAND`。

## 2. 文字

命令列的文字放在命令列自己的模組，以 `ui::texts!` 建立，逐字使用下表。表中的 `|` 分隔欄位，不屬於文字。加入測試 `翻譯表沒有問題`，並檢查英文只有 ASCII 字元。英文使用半形引號，因為 Windows PowerShell 5.1 讀取其他程式的輸出時不使用 UTF-8。

| 項目 | 繁體中文 | 简体中文 | English | 日本語 |
|---|---|---|---|---|
| `USE_NO_COMMAND` | 未指定命令。 | 未指定命令。 | No command was specified. | コマンドが指定されていません。 |
| `USE_UNKNOWN_COMMAND` | 無法辨識命令「{c}」。 | 无法识别命令“{c}”。 | Unknown command "{c}". | コマンド「{c}」を認識できません。 |
| `USE_UNKNOWN_OPTION` | 無法辨識選項「{o}」。 | 无法识别选项“{o}”。 | Unknown option "{o}". | オプション「{o}」を認識できません。 |
| `USE_VALUE` | {o} 需要指定值。 | {o} 需要指定值。 | {o} requires a value. | {o} には値を指定してください。 |
| `USE_REPEAT` | {o} 只能指定一次。 | {o} 只能指定一次。 | {o} can only be specified once. | {o} は 1 回だけ指定できます。 |
| `USE_SCOPE` | --scope 只能是 user 或 machine。 | --scope 只能是 user 或 machine。 | --scope must be user or machine. | --scope には user または machine を指定してください。 |
| `USE_LANG` | --lang 只能是 zh-TW、zh-CN、en 或 ja。 | --lang 只能是 zh-TW、zh-CN、en 或 ja。 | --lang must be zh-TW, zh-CN, en, or ja. | --lang には zh-TW、zh-CN、en、ja のいずれかを指定してください。 |
| `USE_ONE_SOURCE` | 請指定一個來源資料夾。 | 请指定一个源文件夹。 | Specify exactly one source folder. | ソースフォルダーを 1 つ指定してください。 |
| `USE_ONE_CONFIG` | 請指定一個設定檔。 | 请指定一个配置文件。 | Specify exactly one configuration file. | 設定ファイルを 1 つ指定してください。 |
| `USE_INIT_OUT` | 請以 -o 指定設定檔的儲存位置。 | 请使用 -o 指定配置文件的保存位置。 | Use -o to specify where to save the configuration file. | -o で設定ファイルの保存先を指定してください。 |
| `USE_HINT` | 執行 dew --help 可查看用法。 | 运行 dew --help 可查看用法。 | Run dew --help to see how to use this command. | 使い方を確認するには dew --help を実行してください。 |
| `CONFIG_EXISTS` | 設定檔「{p}」已存在，未覆寫。請刪除該檔案，或指定其他位置。 | 配置文件“{p}”已存在，未覆盖。请删除该文件，或指定其他位置。 | The configuration file "{p}" already exists and wasn't overwritten. Delete it or specify another location. | 設定ファイル「{p}」は既に存在するため、上書きしませんでした。ファイルを削除するか、別の場所を指定してください。 |
| `MAIN_NOT_FOUND` | 來源資料夾中找不到主程式「{p}」。 | 源文件夹中找不到主程序“{p}”。 | The main program "{p}" wasn't found in the source folder. | ソースフォルダー内にメインプログラム「{p}」が見つかりません。 |
| `NO_EXE` | 來源資料夾中找不到 .exe 檔案。請以 --main 指定主程式。 | 源文件夹中找不到 .exe 文件。请使用 --main 指定主程序。 | No .exe file was found in the source folder. Use --main to specify the main program. | ソースフォルダー内に .exe ファイルが見つかりません。--main でメインプログラムを指定してください。 |
| `NO_ID` | 無法從名稱產生可讀 ID。請以 --id 指定。例如：--id com.yourname.app | 无法从名称生成可读 ID。请使用 --id 指定。例如：--id com.yourname.app | An app ID couldn't be created from the name. Use --id to specify one. Example: --id com.yourname.app | 名前からアプリ ID を作成できませんでした。--id で指定してください。例: --id com.yourname.app |
| `FOLDER_FALLBACK` | 無法從名稱產生安裝資料夾名稱，已改用「{p}」。若要變更，請以 --folder 指定。 | 无法从名称生成安装文件夹名称，已改用“{p}”。若要更改，请使用 --folder 指定。 | An install folder name couldn't be created from the app name, so "{p}" was used. Use --folder to change it. | 名前からインストール先のフォルダー名を作成できなかったため、「{p}」を使用します。変更するには --folder を使用してください。 |
| `INIT_DONE` | 已儲存設定檔「{p}」。 | 已保存配置文件“{p}”。 | The configuration file "{p}" was saved. | 設定ファイル「{p}」を保存しました。 |
| `ID_NOTE` | 之後的每個版本都要使用相同的可讀 ID，否則會視為不同的 App。 | 后续每个版本都要使用相同的可读 ID，否则将视为不同的应用。 | Use the same app ID for all future versions. A version with a different ID is treated as a different app. | 以降のすべてのバージョンで同じアプリ ID を使用してください。異なる場合は別のアプリとして扱われます。 |
| `FIELD` | {k}：{v} | {k}：{v} | {k}: {v} | {k}: {v} |
| `K_ID` | 可讀 ID | 可读 ID | App ID | アプリ ID |
| `K_NAME` | 名稱 | 名称 | Name | 名前 |
| `K_PUBLISHER` | 發行者 | 发布者 | Publisher | 発行元 |
| `K_FOLDER` | 安裝資料夾 | 安装文件夹 | Install folder | インストール先のフォルダー |
| `K_CONFLICT` | 備用資料夾名稱 | 备用文件夹名称 | Alternative folder name | 代わりのフォルダー名 |
| `K_MAIN` | 主程式 | 主程序 | Main program | メインプログラム |
| `K_SCOPE` | 安裝範圍 | 安装范围 | Install scope | インストールの対象 |
| `K_ICON` | 圖示 | 图标 | Icon | アイコン |
| `K_ROUND` | 圓角 | 圆角 | Rounded corners | 角丸 |
| `K_SOURCE` | 來源資料夾 | 源文件夹 | Source folder | ソースフォルダー |
| `V_USER` | 目前使用者 | 当前用户 | Current user | 現在のユーザー |
| `V_USER_LOCKED` | 目前使用者（安裝時無法變更） | 当前用户（安装时无法更改） | Current user (can't be changed during installation) | 現在のユーザー（インストール時の変更不可） |
| `V_MACHINE` | 此電腦的所有使用者 | 此电脑的所有用户 | All users of this PC | この PC のすべてのユーザー |
| `V_MACHINE_LOCKED` | 此電腦的所有使用者（安裝時無法變更） | 此电脑的所有用户（安装时无法更改） | All users of this PC (can't be changed during installation) | この PC のすべてのユーザー（インストール時の変更不可） |
| `V_NONE` | 無 | 无 | None | なし |
| `V_FROM_MAIN` | 使用主程式圖示 | 使用主程序图标 | From the main program | メインプログラムのアイコン |
| `V_ON` | 開啟 | 开启 | On | オン |
| `VERSION_MISSING` | 無法讀取主程式「{p}」的版本。請以 --version 指定。 | 无法读取主程序“{p}”的版本。请使用 --version 指定。 | The version of the main program "{p}" couldn't be read. Use --version to specify it. | メインプログラム「{p}」のバージョンを読み取れませんでした。--version で指定してください。 |
| `VERSION_NOT_COMPARABLE` | 無法比較版本號 {v} 的新舊。安裝時一律視為更新。 | 无法比较版本号 {v} 的新旧。安装时一律视为更新。 | Version {v} can't be compared with other versions. Installing it is always treated as an update. | バージョン {v} では新旧を比較できないため、常に更新として扱われます。 |
| `STUB_MISSING` | 找不到 stub.exe。請以 --stub 指定位置。 | 找不到 stub.exe。请使用 --stub 指定位置。 | stub.exe wasn't found. Use --stub to specify its location. | stub.exe が見つかりません。--stub で場所を指定してください。 |
| `STUB_UNREADABLE` | 無法讀取 --stub 指定的檔案「{p}」。 | 无法读取 --stub 指定的文件“{p}”。 | The file "{p}" specified by --stub couldn't be read. | --stub で指定されたファイル「{p}」を読み込めませんでした。 |
| `BUILDING` | 正在製作「{n}」{v} 的安裝檔… | 正在制作“{n}”{v} 的安装包… | Creating the installer for "{n}" {v}... | 「{n}」{v} のインストーラーを作成しています… |
| `PROGRESS` | 已完成 {pct}% | 已完成 {pct}% | {pct}% complete | {pct}% 完了 |
| `NO_ICON` | 沒有可用的圖示。安裝檔會使用預設圖示。 | 没有可用的图标。安装包将使用默认图标。 | No icon is available. The installer will use a default icon. | 使用できるアイコンがありません。インストーラーでは既定のアイコンが使用されます。 |
| `BUILD_DONE` | 已製作安裝檔「{p}」。 | 已制作安装包“{p}”。 | The installer "{p}" was created. | インストーラー「{p}」を作成しました。 |
| `STATS` | 檔案數：{count}，安裝檔大小：{size} | 文件数：{count}，安装包大小：{size} | Files: {count}, installer size: {size} | ファイル数: {count}、インストーラーのサイズ: {size} |
| `ERROR` | 錯誤：{m} | 错误：{m} | Error: {m} | エラー: {m} |
| `WARNING` | 警告：{m} | 警告：{m} | Warning: {m} | 警告: {m} |
| `DETAILS` | 詳細資料：{m} | 详细信息：{m} | Details: {m} | 詳細: {m} |
| `H_USAGE` | 用法 | 用法 | Usage | 使い方 |
| `H_OPTIONS` | 選項 | 选项 | options | オプション |
| `H_INIT` | 從來源資料夾建立設定檔。不會覆寫已存在的檔案。 | 从源文件夹创建配置文件。不会覆盖已存在的文件。 | Create a configuration file from a source folder. Existing files are never overwritten. | ソースフォルダーから設定ファイルを作成します。既存のファイルは上書きしません。 |
| `H_INIT_OUT` | 設定檔的儲存位置（必須指定） | 配置文件的保存位置（必须指定） | Where to save the configuration file (required) | 設定ファイルの保存先（必須） |
| `H_ID` | 可讀 ID，例如 com.yourname.app | 可读 ID，例如 com.yourname.app | App ID, such as com.yourname.app | アプリ ID（例: com.yourname.app） |
| `H_NAME` | 名稱 | 名称 | Name | 名前 |
| `H_PUBLISHER` | 發行者 | 发布者 | Publisher | 発行元 |
| `H_MAIN` | 主程式在來源資料夾中的相對路徑 | 主程序在源文件夹中的相对路径 | Path of the main program, relative to the source folder | メインプログラムのパス（ソースフォルダーからの相対パス） |
| `H_ICON` | PNG 格式的圖示。未指定時使用主程式圖示 | PNG 格式的图标。未指定时使用主程序图标 | Icon in PNG format. Default: the icon of the main program | PNG 形式のアイコン。省略時はメインプログラムのアイコンを使用 |
| `H_ROUND` | 將圖示套用圓角 | 为图标应用圆角 | Round the corners of the icon | アイコンを角丸にする |
| `H_FOLDER` | 安裝資料夾名稱 | 安装文件夹名称 | Install folder name | インストール先のフォルダー名 |
| `H_CONFLICT` | 安裝資料夾已被其他程式使用時的備用資料夾名稱 | 安装文件夹已被其他程序使用时的备用文件夹名称 | Alternative folder name if another program uses the install folder | インストール先に別のプログラムがある場合のフォルダー名 |
| `H_SCOPE` | 安裝範圍。user 是目前使用者（預設），machine 是此電腦的所有使用者 | 安装范围。user 为当前用户（默认），machine 为此电脑的所有用户 | Install scope: user for the current user (default), machine for all users of this PC | インストールの対象。user は現在のユーザー（既定）、machine はこの PC のすべてのユーザー |
| `H_LOCK` | 不允許在安裝時變更安裝範圍 | 不允许在安装时更改安装范围 | Don't allow changing the install scope during setup | インストール時に対象ユーザーの変更を許可しない |
| `H_BUILD` | 使用設定檔製作安裝檔。 | 使用配置文件制作安装包。 | Create an installer from a configuration file. | 設定ファイルからインストーラーを作成します。 |
| `H_SOURCE` | 來源資料夾。未指定時使用設定檔中的資料夾 | 源文件夹。未指定时使用配置文件中的文件夹 | Source folder. Default: the folder in the configuration file | ソースフォルダー。省略時は設定ファイル内のフォルダーを使用 |
| `H_VERSION` | 版本。未指定時使用主程式的版本 | 版本。未指定时使用主程序的版本 | Version. Default: the version of the main program | バージョン。省略時はメインプログラムのバージョンを使用 |
| `H_BUILD_OUT` | 安裝檔的儲存位置。未指定時儲存在設定檔所在的資料夾 | 安装包的保存位置。未指定时保存在配置文件所在的文件夹 | Where to save the installer. Default: the folder of the configuration file | インストーラーの保存先。省略時は設定ファイルと同じフォルダーに保存 |
| `H_STUB` | 替代內建的 stub.exe。一般不需要指定 | 替代内置的 stub.exe。一般无需指定 | Replacement for the built-in stub.exe. Not usually needed | 内蔵の stub.exe の代わりに使用するファイル。通常は指定不要 |
| `H_COMMON` | 共用選項 | 通用选项 | Common options | 共通オプション |
| `H_LANG` | 訊息的語言。未指定時使用 Windows 的顯示語言 | 消息的语言。未指定时使用 Windows 的显示语言 | Language of messages. Default: the Windows display language | メッセージの言語。省略時は Windows の表示言語を使用 |
| `H_HELP` | 顯示這份說明 | 显示此说明 | Show this help | このヘルプを表示 |
| `H_EXIT` | 結束代碼 | 退出代码 | Exit codes | 終了コード |
| `H_EXIT_0` | 成功 | 成功 | Success | 成功 |
| `H_EXIT_1` | 作業失敗 | 操作失败 | The operation failed | 処理に失敗 |
| `H_EXIT_2` | 命令或選項不正確 | 命令或选项不正确 | Incorrect command or option | コマンドまたはオプションが正しくない |

## 3. 輸出的格式

- 結果和進度寫到標準輸出，錯誤和警告寫到標準錯誤。
- 使用錯誤顯示兩行，第一行是 `ERROR`，`{m}` 是該項 `USE_` 文字，第二行是 `USE_HINT`。不再顯示整份說明。結束代碼是 2。
- 其他錯誤顯示 `ERROR`。有詳細資料時，下一行顯示 `DETAILS`。結束代碼是 1。
- 警告顯示 `WARNING`。`VERSION_NOT_COMPARABLE`、`FOLDER_FALLBACK` 和 `NO_ICON` 使用警告。

`init` 成功時的輸出如下。沒有值的發行者和備用資料夾名稱不顯示。圓角只在開啟而且有圖示時顯示。每個欄位縮排兩個空格，使用 `FIELD`，不補空格對齊。

```
已儲存設定檔「<完整路徑>」。
  可讀 ID：com.dewtest.myapp
  名稱：DewTest MyApp
  （發行者、安裝資料夾、備用資料夾名稱、主程式、安裝範圍、圖示、圓角、來源資料夾，依照這個順序）
之後的每個版本都要使用相同的可讀 ID，否則會視為不同的 App。
```

- 安裝範圍的值是四個 `V_USER`、`V_USER_LOCKED`、`V_MACHINE`、`V_MACHINE_LOCKED` 其中之一。圖示的值是 `V_NONE`、PNG 的路徑或 `V_FROM_MAIN`。圓角的值是 `V_ON`。
- 程式名稱和可讀 ID 都不能產生安裝資料夾名稱時，仍然使用 `App`。兩種改用其他名稱的情況都顯示同一句 `FOLDER_FALLBACK`，`{p}` 是實際使用的名稱。

`build` 的輸出依序是 `BUILDING`、終端機才有的 `PROGRESS`、`BUILD_DONE`、`STATS`。`{p}` 是安裝檔的完整路徑。沒有圖示時，在 `BUILD_DONE` 前面顯示 `NO_ICON`。原本顯示圖示位元組數的那一行移除。`PROGRESS` 在同一行更新，結束時以空格覆蓋，覆蓋的寬度必須足夠清除四種語言中最長的一句。一個中文或日文字元佔兩格。

## 4. 錯誤

- `BuildError`、`ConfigError` 和 `IdError` 使用 `build_message`、`config_message` 和 `id_message`。語言是英文時，把這三個函式的結果裡的 `“`、`”` 換成 `"`，`’` 換成 `'`，`…` 換成 `...`。命令列自己的文字不經過這個轉換。
- 指定 `--stub` 而且發生 `BuildError::ReadStub` 時，改用 `STUB_UNREADABLE`，`{p}` 是使用者指定的檔案的完整路徑。
- 在 `messages.rs` 新增兩個公開函式，`lib.rs` 一併公開。

```rust
/// 完整路徑和系統的原始錯誤。沒有可以提供的資料時是 `None`。
pub fn build_details(e: &BuildError, lang: Lang) -> Option<String>
pub fn config_details(e: &ConfigError, lang: Lang) -> Option<String>
```

| 錯誤 | 詳細資料 |
|---|---|
| 帶有路徑和 `io::Error` 的錯誤 | `<路徑>: <io::Error 的文字>` |
| `BuildError::OutputInsideSource` | 輸出檔的路徑 |
| `BuildError::Payload(PayloadError::Io(e))` | `io::Error` 的文字 |
| `ConfigError::Parse` | `<路徑>: <剖析錯誤的文字>`，剖析錯誤來自 `serde_json` 時才附上 |
| `BuildError::Link`、`TooLarge`、`ConfigError::NewerFormat`、`BadFormat` | `None` |
| 其他只帶有本專案繁體中文說明的錯誤 | 語言是繁體中文時是該說明，其他語言是 `None` |

- `absolute` 失敗時，使用 `CFG_PATH` 和 `io_reason` 的組合，做法和 `config_message` 處理 `ConfigError::BadPath` 相同，可以直接建立 `ConfigError::BadPath`。
- `builder::scan` 的錯誤也是 `BuildError`，使用相同的處理。
- 確認 `BuildError`、`ConfigError` 和 `IdError` 的 `Display` 還有沒有其他呼叫端。沒有刪除的必要，這張單保留它們。

## 5. `dew --help`

說明的結構固定，只有 `H_` 的文字和部分標籤隨語言改變。角括號裡的名稱在四種語言都使用英文大寫。選項縮排四個空格，說明從第 37 欄開始，選項的部分只有 ASCII 字元，所以四種語言都能對齊。`--conflict-folder-name <NAME>` 必須放得下。

```
<H_USAGE>：
  dew init <SOURCE> -o <CONFIG> [H_OPTIONS]
  dew build <CONFIG> [H_OPTIONS]

init
  <H_INIT>
    -o, --output <CONFIG>           <H_INIT_OUT>
    --id <ID>                       <H_ID>
    --name <NAME>                   <H_NAME>
    --publisher <NAME>              <H_PUBLISHER>
    --main <PATH>                   <H_MAIN>
    --icon <PNG>                    <H_ICON>
    --round-icon                    <H_ROUND>
    --folder <NAME>                 <H_FOLDER>
    --conflict-folder-name <NAME>   <H_CONFLICT>
    --scope <user|machine>          <H_SCOPE>
    --lock-scope                    <H_LOCK>

build
  <H_BUILD>
    --source <SOURCE>               <H_SOURCE>
    --version <VERSION>             <H_VERSION>
    -o, --output <EXE>              <H_BUILD_OUT>
    --stub <EXE>                    <H_STUB>

<H_COMMON>：
    --lang <zh-TW|zh-CN|en|ja>      <H_LANG>
    -h, --help                      <H_HELP>

<H_EXIT>：
    0  <H_EXIT_0>
    1  <H_EXIT_1>
    2  <H_EXIT_2>
```

標題後面的冒號在中文是「：」，在英文和日文是「:」。`<H_INIT>` 和 `H_OPTIONS` 這類名稱要換成表中的文字，`<SOURCE>` 這類大寫名稱照樣顯示。

## 6. 主要文字以外的修改

| 位置 | 語言 | 修改 |
|---|---|---|
| `crates/packager/src/texts.rs` 的 `VERSION_NOT_COMPARABLE` | tw | 句尾的「視為升級」改為「視為更新」 |
| 同上 | cn | 句尾的「视为升级」改為「视为更新」 |
| `crates/builder/src/texts.rs` 的 `ERR_OUT_IN_SOURCE`、`ERR_READ_SOURCE`、`ERR_LINK`、`ERR_TOO_LARGE` | ja | 「元のフォルダー」改為「ソースフォルダー」，其他文字不變 |

安裝畫面使用「更新」，所以打包工具也改用同一個詞。日文的「元のフォルダー」容易理解成移動之前的資料夾。

`builder::VERSION_NOT_COMPARABLE` 移除，`version_warning` 改為 `pub fn version_is_comparable(version: &str) -> bool`。空的版本號回傳 `true`，其他判斷不變。`packager` 的 `form.rs` 跟著修改呼叫方式，畫面行為不變。

## 測試

`crates/builder/tests/cli.rs` 現有的測試都加上 `--lang zh-TW`，因為 GitHub 的執行環境是英文。可以在共用的 `cli` 函式裡加入。預期文字依照上表修改，每個測試檢查的行為不變。另外新增下列測試。

- `四種語言的說明`：四種 `--lang` 的 `--help` 都成功，各自包含該語言的 `H_INIT`，而且都包含 `dew init` 和 `--conflict-folder-name`。
- `說明的選項對齊`：四種語言的每一個選項說明都從第 37 欄開始。
- `英文的輸出只有_ascii`：英文的 `--help`、使用錯誤、`init` 和 `build` 的輸出都只有 ASCII。暫存資料夾的路徑含有其他字元時，先把路徑從輸出移除再檢查。
- `lang_可以放在命令前後`：放在 `init` 前面和最後面，結果都是日文。
- `lang_寫錯是使用錯誤`：值錯誤、沒有值、重複指定，結束代碼都是 2。
- `錯誤附上完整路徑和系統錯誤`：設定檔不存在時，標準錯誤有兩行，第一行只有檔名，第二行有完整路徑。
- `指定的空殼讀不到時說明是_stub`：標準錯誤包含 `--stub` 和檔名，結束代碼是 1。

`messages.rs` 以單元測試檢查第 4 節表格的每一列。

## 要跑的指令

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked -p builder -p packager
```

在回報中附上四種語言的 `--help`、一次 `init` 和一次 `build` 的實際輸出，App 的名稱使用 `DewTest` 開頭。完整測試由 Opus 執行。

## 不要做的事

- 不要修改表中的文字。發現錯字或不通順的地方時，寫在回報裡。
- 不要執行任何安裝檔、解除安裝程式或 `Dew.exe`，不要觸發權限確認視窗，不要使用 `runas` 或 `--cleanup`。
- 不要讀寫登錄表和 `Program Files`，不要修改 PATH。
- 不要加入新的套件。不要修改 `docs/`、`CLAUDE.md` 和 `CONTEXT.md`。
- 不要 commit，也不要推送。

單子沒有寫到、需要自行判斷的地方，要在回報中逐項列出。

## 沒有採用的審查建議

- 中文的「可讀 ID」沒有改成「App ID」。`CONTEXT.md` 的 App ID 是從可讀 ID 算出來的另一個值，打包工具也使用「可讀 ID」。
- 「製作」和英文的「Creating」沒有改成「建置」或「Building」，因為要和打包工具的畫面一致。
- 「備用資料夾名稱」和英文的「All users of this PC」與打包工具相同，所以保留。
- 英文的完成訊息保留完整句子，和打包工具的寫法一致。

## 結果

- 2026-12-25 完成。Opus 以程式核對，74 項文字都和上表逐字相同。
- 完整測試列出 933 個，通過 932 個，略過 1 個。
- Opus 以成品的 `dew.exe` 用四種語言各執行一次 `init`、`build` 和兩種錯誤，文字和結束代碼都正確。四個安裝檔的內容完全相同。
- 「詳細資料」裡的系統錯誤使用 Windows 的顯示語言，不受 `--lang` 影響。
- 這次測試沒有經過互動的終端機，所以尚未看過進度那一行的實際顯示。`dew --help` 的文字在同日經過 Gemini 審查，由任務單 129 修改。
