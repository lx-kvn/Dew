//! 安裝畫面、解除安裝畫面和系統訊息框的翻譯表。畫面的項目以
//! `experiments/15-i18n-shots/strings.tsv` 為起點。任務單 115 和 116 另外新增的項目不在該檔案中。

ui::texts! {
    // 通用按鈕
    CLOSE { tw: "關閉", cn: "关闭", en: "Close", ja: "閉じる" },
    CANCEL { tw: "取消", cn: "取消", en: "Cancel", ja: "キャンセル" },
    UNDO { tw: "復原", cn: "撤消", en: "Undo", ja: "元に戻す" },
    SHOW_IN_EXPLORER { tw: "在檔案總管中顯示", cn: "在文件资源管理器中显示", en: "Show in File Explorer", ja: "エクスプローラーで表示" },
    MOVE_TO_BIN { tw: "移到資源回收筒", cn: "移到回收站", en: "Move to Recycle Bin", ja: "ごみ箱に移動" },
    MORE_ITEMS { tw: "另外 {c} 個項目", cn: "另外 {c} 个项目", en: "And {c} more", ja: "ほか {c} 項目" },
    OPEN_NAMED { tw: "開啟「{n}」", cn: "打开“{n}”", en: "Open “{n}”", ja: "「{n}」を開く" },
    OPEN_APP { tw: "開啟應用程式", cn: "打开应用", en: "Open app", ja: "アプリを開く" },
    INSTALL_TO { tw: "安裝到「{p}」", cn: "安装到“{p}”", en: "Install to “{p}”", ja: "「{p}」にインストール" },

    // 拖曳頁
    TARGET_INSTALL { tw: "安裝位置", cn: "安装位置", en: "Install location", ja: "インストール先" },
    HINT { tw: "拖曳圖示或按 Enter 鍵安裝", cn: "拖动图标或按 Enter 键安装", en: "Drag the icon or press Enter to install", ja: "ドラッグまたは Enter キーでインストール" },
    TARGET_TRASH { tw: "資源回收筒", cn: "回收站", en: "Recycle Bin", ja: "ごみ箱" },
    SCOPE_OPTION { tw: "供此電腦的所有使用者使用", cn: "供此电脑的所有用户使用", en: "Install for all users of this PC", ja: "この PC のすべてのユーザー用にインストール" },
    DESKTOP_OPTION { tw: "建立桌面捷徑", cn: "创建桌面快捷方式", en: "Create a desktop shortcut", ja: "デスクトップのショートカットを作成" },
    WAITING_ELEVATION { tw: "正在等待系統管理員權限…", cn: "正在等待管理员权限…", en: "Waiting for administrator permission…", ja: "管理者の許可を待っています…" },
    DENIED { tw: "未取得系統管理員權限。", cn: "未获得管理员权限。", en: "Administrator permission wasn’t granted.", ja: "管理者の許可が得られませんでした。" },
    INSTALLED_VERSION { tw: "已安裝 {from}", cn: "已安装 {from}", en: "Installed: {from}", ja: "インストール済み: {from}" },
    DOWNGRADE_WARNING { tw: "安裝後會以 {v} 取代較新的版本 {from}。", cn: "安装后将以 {v} 替换较新的版本 {from}。", en: "Installing will replace the newer version {from} with {v}.", ja: "インストールすると、新しいバージョン {from} が {v} に置き換えられます。" },

    // 更換安裝位置（任務單 194）
    CHANGE { tw: "變更…", cn: "更改…", en: "Change…", ja: "変更…" },
    PICK_TITLE { tw: "選擇安裝位置", cn: "选择安装位置", en: "Choose an install location", ja: "インストール先を選択" },
    TITLE_BAD_LOCATION { tw: "無法使用此安裝位置", cn: "无法使用此安装位置", en: "This install location can’t be used", ja: "このインストール先は使用できません" },
    TITLE_LOC_ROOT { tw: "無法安裝到磁碟機的最上層", cn: "无法安装到磁盘的根目录", en: "Can’t install at the top level of a drive", ja: "ドライブの最上位にはインストールできません" },
    TITLE_LOC_SHARED { tw: "無法安裝到他人可變更的資料夾", cn: "无法安装到他人可更改的文件夹", en: "Can’t install where others can make changes", ja: "ほかのユーザーが変更できるフォルダーです" },
    USE_SUGGESTED { tw: "使用建議的位置", cn: "使用建议的位置", en: "Use suggested location", ja: "推奨の場所を使用" },
    CHOOSE_OTHER { tw: "選擇其他資料夾", cn: "选择其他文件夹", en: "Choose another folder", ja: "別のフォルダーを選択" },
    LOC_NO_ROOT { tw: "請選擇磁碟機中的資料夾。", cn: "请选择磁盘中的文件夹。", en: "Choose a folder on a drive.", ja: "ドライブ内のフォルダーを選択してください。" },
    LOC_DRIVE { tw: "不支援網路磁碟機和卸除式磁碟機。", cn: "不支持网络驱动器和可移动磁盘。", en: "Network drives and removable drives aren’t supported.", ja: "ネットワークドライブとリムーバブルドライブには対応していません。" },
    LOC_FILESYSTEM { tw: "供所有使用者使用時，磁碟機必須支援存取權限，例如 NTFS。", cn: "供所有用户使用时，磁盘必须支持访问权限，例如 NTFS。", en: "To install for all users, the drive must support access permissions, such as NTFS.", ja: "すべてのユーザー用にインストールするには、NTFS などのアクセス許可に対応したドライブが必要です。" },
    LOC_OCCUPIED { tw: "「{existing}」資料夾已有其他內容。", cn: "“{existing}”文件夹中已有其他内容。", en: "The folder “{existing}” already contains other items.", ja: "「{existing}」フォルダーには既にほかの項目があります。" },
    LOC_SHARED { tw: "其他使用者可以變更此資料夾，因此無法供此電腦的所有使用者使用。", cn: "其他用户可以更改此文件夹，因此无法供此电脑的所有用户使用。", en: "Other users can change this folder, so it can’t be used to install for all users of this PC.", ja: "ほかのユーザーがこのフォルダーを変更できるため、すべてのユーザー用には使用できません。" },
    LOC_OTHER { tw: "無法安裝到此資料夾。", cn: "无法安装到此文件夹。", en: "The app can’t be installed in this folder.", ja: "このフォルダーにはインストールできません。" },
    LOC_SUGGEST { tw: "可改用「{path}」。", cn: "可改用“{path}”。", en: "Use “{path}” instead.", ja: "代わりに「{path}」を使用できます。" },

    // 背景圖畫面的資訊區（任務單 192）
    BAR_UPGRADE { tw: "從 {from} 更新到 {v}", cn: "从 {from} 更新到 {v}", en: "Update from {from} to {v}", ja: "{from} から {v} に更新" },
    BAR_REINSTALL { tw: "重新安裝 {v}", cn: "重新安装 {v}", en: "Reinstall {v}", ja: "{v} を再インストール" },
    BAR_UNORDERED { tw: "以 {v} 取代已安裝的 {from}", cn: "以 {v} 替换已安装的 {from}", en: "Replace the installed version {from} with {v}", ja: "インストール済みの {from} を {v} に置き換え" },

    // 進度文字
    PROGRESS_INSTALL { tw: "正在安裝「{n}」…", cn: "正在安装“{n}”…", en: "Installing “{n}”…", ja: "「{n}」をインストールしています…" },
    PROGRESS_UPDATE { tw: "正在更新「{n}」…", cn: "正在更新“{n}”…", en: "Updating “{n}”…", ja: "「{n}」を更新しています…" },
    PROGRESS_REINSTALL { tw: "正在重新安裝「{n}」…", cn: "正在重新安装“{n}”…", en: "Reinstalling “{n}”…", ja: "「{n}」を再インストールしています…" },
    PROGRESS_UNINSTALL { tw: "正在解除安裝「{n}」…", cn: "正在卸载“{n}”…", en: "Uninstalling “{n}”…", ja: "「{n}」をアンインストールしています…" },
    PROGRESS_CANCEL { tw: "正在取消…", cn: "正在取消…", en: "Canceling…", ja: "キャンセルしています…" },

    // 完成頁
    DONE_INSTALL { tw: "已安裝「{n}」", cn: "已安装“{n}”", en: "“{n}” was installed", ja: "「{n}」をインストールしました" },
    DONE_INSTALL_VERSION { tw: "已安裝「{n}」{v}", cn: "已安装“{n}”{v}", en: "“{n}” {v} was installed", ja: "「{n}」{v} をインストールしました" },
    DONE_UPDATE { tw: "已更新「{n}」", cn: "已更新“{n}”", en: "“{n}” was updated", ja: "「{n}」を更新しました" },
    DONE_REINSTALL { tw: "已重新安裝「{n}」", cn: "已重新安装“{n}”", en: "“{n}” was reinstalled", ja: "「{n}」を再インストールしました" },
    DONE_UNINSTALL { tw: "已解除安裝「{n}」", cn: "已卸载“{n}”", en: "“{n}” was uninstalled", ja: "「{n}」をアンインストールしました" },

    // 無法安裝與失敗
    CANNOT_INSTALL { tw: "無法安裝「{n}」", cn: "无法安装“{n}”", en: "“{n}” can’t be installed", ja: "「{n}」をインストールできません" },
    FAIL_INSTALL { tw: "無法安裝「{n}」", cn: "无法安装“{n}”", en: "“{n}” couldn’t be installed", ja: "「{n}」をインストールできませんでした" },
    FAIL_UPDATE { tw: "無法更新「{n}」", cn: "无法更新“{n}”", en: "“{n}” couldn’t be updated", ja: "「{n}」を更新できませんでした" },
    FAIL_REINSTALL { tw: "無法重新安裝「{n}」", cn: "无法重新安装“{n}”", en: "“{n}” couldn’t be reinstalled", ja: "「{n}」を再インストールできませんでした" },
    FAIL_UNINSTALL { tw: "無法解除安裝「{n}」", cn: "无法卸载“{n}”", en: "“{n}” couldn’t be uninstalled", ja: "「{n}」をアンインストールできませんでした" },
    FAIL_UNINSTALL_PARTIAL { tw: "無法完整解除安裝「{n}」", cn: "无法完全卸载“{n}”", en: "“{n}” couldn’t be completely uninstalled", ja: "「{n}」を完全にはアンインストールできませんでした" },

    // 取消
    CANCELLED_INSTALL { tw: "已取消安裝「{n}」", cn: "已取消安装“{n}”", en: "Installation of “{n}” was canceled", ja: "「{n}」のインストールをキャンセルしました" },
    CANCELLED_UPDATE { tw: "已取消更新「{n}」", cn: "已取消更新“{n}”", en: "Update of “{n}” was canceled", ja: "「{n}」の更新をキャンセルしました" },
    CANCELLED_REINSTALL { tw: "已取消重新安裝「{n}」", cn: "已取消重新安装“{n}”", en: "Reinstallation of “{n}” was canceled", ja: "「{n}」の再インストールをキャンセルしました" },

    // 結果說明
    MSG_NOTHING_INSTALLED { tw: "未安裝任何項目。", cn: "未安装任何项目。", en: "Nothing was installed.", ja: "何もインストールされていません。" },
    MSG_NOTHING_CHANGED { tw: "未變更任何項目。", cn: "未更改任何项目。", en: "Nothing was changed.", ja: "何も変更されていません。" },
    MSG_NO_FILE_CHANGED { tw: "未變更任何檔案。", cn: "未更改任何文件。", en: "No files were changed.", ja: "ファイルは変更されていません。" },
    MSG_NOTHING_REMOVED { tw: "未移除任何項目。", cn: "未移除任何项目。", en: "Nothing was removed.", ja: "何も削除されていません。" },

    // 保留與還原的說明
    MSG_TEMP_LEFT { tw: "部分暫存檔案無法刪除，下次執行安裝程式時會再試一次。", cn: "部分临时文件无法删除，下次运行安装程序时将重试。", en: "Some temporary files couldn’t be deleted. Setup will try again the next time it runs.", ja: "一部の一時ファイルを削除できませんでした。次回セットアップを実行したときに再試行します。" },
    MSG_KEPT_INSTALL { tw: "下列檔案在安裝後有變更，已重新命名並保留：", cn: "以下文件在安装后有更改，已重命名并保留：", en: "These files were modified after installation, so they were renamed and kept:", ja: "次のファイルはインストール後に変更されていたため、名前を変更して残しました:" },
    MSG_TEMP_LEFT_KEPT { tw: "部分暫存檔案無法刪除，下次執行安裝程式時會再試一次。下列檔案在安裝後有變更，已重新命名並保留：", cn: "部分临时文件无法删除，下次运行安装程序时将重试。以下文件在安装后有更改，已重命名并保留：", en: "Some temporary files couldn’t be deleted. Setup will try again the next time it runs. These files were modified after installation, so they were renamed and kept:", ja: "一部の一時ファイルを削除できませんでした。次回セットアップを実行したときに再試行します。次のファイルはインストール後に変更されていたため、名前を変更して残しました:" },
    MSG_DISK_FULL { tw: "磁碟空間不足。所有變更都已還原。", cn: "磁盘空间不足。所有更改均已还原。", en: "There isn’t enough disk space. All changes were undone.", ja: "ディスクの空き領域が不足しています。すべての変更を元に戻しました。" },
    MSG_BLOCKED { tw: "有檔案無法寫入，可能被防毒軟體或其他程式封鎖。所有變更都已還原。", cn: "有文件无法写入，可能被防病毒软件或其他程序阻止。所有更改均已还原。", en: "A file couldn’t be written. Antivirus software or another program may be blocking it. All changes were undone.", ja: "ファイルに書き込めませんでした。ウイルス対策ソフト、または別のプログラムがブロックしている可能性があります。すべての変更を元に戻しました。" },
    MSG_ROLLED_BACK { tw: "所有變更都已還原。", cn: "所有更改均已还原。", en: "All changes were undone.", ja: "すべての変更を元に戻しました。" },
    MSG_INSTALL_INCOMPLETE { tw: "下列項目無法移除，下次執行安裝程式時會再試一次。", cn: "以下项目无法移除，下次运行安装程序时将重试。", en: "These items couldn’t be removed. Setup will try again the next time it runs.", ja: "次の項目を削除できませんでした。次回セットアップを実行したときに再試行します。" },
    MSG_UNINSTALL_KEPT { tw: "下列項目在安裝後有變更，為避免遺失資料而保留：", cn: "以下项目在安装后有更改，为避免丢失数据而保留：", en: "These items were modified after installation and were kept to avoid data loss:", ja: "次の項目はインストール後に変更されていたため、データを失わないように残しました:" },
    MSG_UNINSTALL_INCOMPLETE { tw: "下列檔案無法移除，可能正在使用中。請結束「{n}」後再試一次。", cn: "以下文件无法移除，可能正在使用中。请退出“{n}”后重试。", en: "These files couldn’t be removed and may be in use. Close “{n}”, and then try again.", ja: "次のファイルを削除できませんでした。使用中の可能性があります。「{n}」を終了してから、もう一度お試しください。" },

    // 移到資源回收筒的結果。名稱以 `_ONE` 結尾的版本在移走 1 個檔案時使用。
    MSG_RECYCLED { tw: "已將 {c} 個檔案移到資源回收筒。", cn: "已将 {c} 个文件移到回收站。", en: "{c} files were moved to the Recycle Bin.", ja: "{c} 個のファイルをごみ箱に移動しました。" },
    MSG_RECYCLED_ONE { tw: "已將 1 個檔案移到資源回收筒。", cn: "已将 1 个文件移到回收站。", en: "1 file was moved to the Recycle Bin.", ja: "1 個のファイルをごみ箱に移動しました。" },
    MSG_RECYCLED_KEPT { tw: "已將 {c} 個檔案移到資源回收筒。下列項目無法移動，因此保留：", cn: "已将 {c} 个文件移到回收站。以下项目无法移动，因此保留：", en: "{c} files were moved to the Recycle Bin. These items couldn’t be moved, so they were kept:", ja: "{c} 個のファイルをごみ箱に移動しました。次の項目は移動できなかったため、残しました:" },
    MSG_RECYCLED_KEPT_ONE { tw: "已將 1 個檔案移到資源回收筒。下列項目無法移動，因此保留：", cn: "已将 1 个文件移到回收站。以下项目无法移动，因此保留：", en: "1 file was moved to the Recycle Bin. These items couldn’t be moved, so they were kept:", ja: "1 個のファイルをごみ箱に移動しました。次の項目は移動できなかったため、残しました:" },
    MSG_RECYCLED_DIRS { tw: "已將 {c} 個檔案移到資源回收筒。下列資料夾含有其他檔案，因此保留：", cn: "已将 {c} 个文件移到回收站。以下文件夹包含其他文件，因此保留：", en: "{c} files were moved to the Recycle Bin. These folders contain other files, so they were kept:", ja: "{c} 個のファイルをごみ箱に移動しました。次のフォルダーにはほかのファイルがあるため、残しました:" },
    MSG_RECYCLED_DIRS_ONE { tw: "已將 1 個檔案移到資源回收筒。下列資料夾含有其他檔案，因此保留：", cn: "已将 1 个文件移到回收站。以下文件夹包含其他文件，因此保留：", en: "1 file was moved to the Recycle Bin. These folders contain other files, so they were kept:", ja: "1 個のファイルをごみ箱に移動しました。次のフォルダーにはほかのファイルがあるため、残しました:" },
    MSG_RECYCLE_FAILED { tw: "下列項目無法移到資源回收筒，因此保留：", cn: "以下项目无法移到回收站，因此保留：", en: "These items couldn’t be moved to the Recycle Bin, so they were kept:", ja: "次の項目はごみ箱に移動できなかったため、残しました:" },
    MSG_RECYCLE_UNKNOWN { tw: "無法確認下列項目是否已移到資源回收筒：", cn: "无法确认以下项目是否已移到回收站：", en: "Couldn’t confirm whether these items were moved to the Recycle Bin:", ja: "次の項目がごみ箱に移動されたかどうかを確認できませんでした:" },

    // 程式正在執行或使用中
    TITLE_RUNNING { tw: "「{p}」正在執行", cn: "“{p}”正在运行", en: "“{p}” is running", ja: "「{p}」が実行中です" },
    TITLE_IN_USE { tw: "有程式正在使用「{n}」", cn: "有程序正在使用“{n}”", en: "“{n}” is in use by other programs", ja: "「{n}」は他のプログラムで使用されています" },
    END_CONTINUE { tw: "結束並繼續", cn: "退出并继续", en: "Close and continue", ja: "終了して続行" },
    RETRY { tw: "再試一次", cn: "重试", en: "Try again", ja: "再試行" },
    FORCE_END { tw: "強制結束", cn: "强制结束", en: "Force close", ja: "強制終了" },
    MSG_MUST_END { tw: "必須結束「{p}」才能繼續。", cn: "必须退出“{p}”才能继续。", en: "“{p}” must be closed before you can continue.", ja: "続行するには、「{p}」を終了する必要があります。" },
    MSG_MUST_END_MANY { tw: "必須結束下列程式才能繼續：", cn: "必须退出以下程序才能继续：", en: "These programs must be closed before you can continue:", ja: "続行するには、次のプログラムを終了する必要があります:" },
    TITLE_ENDING { tw: "正在結束「{p}」", cn: "正在退出“{p}”", en: "Closing “{p}”", ja: "「{p}」を終了しています" },
    TITLE_ENDING_MANY { tw: "正在結束程式", cn: "正在退出程序", en: "Closing programs", ja: "プログラムを終了しています" },
    MSG_ENDING { tw: "如果「{p}」詢問是否儲存變更，請先回應。", cn: "如果“{p}”询问是否保存更改，请先响应。", en: "If “{p}” asks whether to save changes, respond to it first.", ja: "「{p}」に変更の保存を確認するメッセージが表示された場合は、先に応答してください。" },
    MSG_ENDING_MANY { tw: "如果程式詢問是否儲存變更，請先回應。", cn: "如果程序询问是否保存更改，请先响应。", en: "If a program asks whether to save changes, respond to it first.", ja: "変更の保存を確認するメッセージが表示された場合は、先に応答してください。" },
    TITLE_END_FAILED { tw: "無法結束「{p}」", cn: "无法退出“{p}”", en: "“{p}” couldn’t be closed", ja: "「{p}」を終了できませんでした" },
    TITLE_END_FAILED_MANY { tw: "無法結束部分程式", cn: "无法退出部分程序", en: "Some programs couldn’t be closed", ja: "一部のプログラムを終了できませんでした" },
    MSG_END_FAILED { tw: "請儲存變更並結束「{p}」，然後再試一次。強制結束會遺失未儲存的變更。", cn: "请保存更改并退出“{p}”，然后重试。强制结束会丢失未保存的更改。", en: "Save your changes and close “{p}”, and then try again. Force closing discards unsaved changes.", ja: "変更を保存して「{p}」を終了してから、もう一度お試しください。強制終了すると、保存されていない変更は失われます。" },
    MSG_END_FAILED_MANY { tw: "請儲存變更並結束下列程式，然後再試一次。強制結束會遺失未儲存的變更。", cn: "请保存更改并退出以下程序，然后重试。强制结束会丢失未保存的更改。", en: "Save your changes and close these programs, and then try again. Force closing discards unsaved changes.", ja: "変更を保存して次のプログラムを終了してから、もう一度お試しください。強制終了すると、保存されていない変更は失われます。" },
    MSG_NO_WINDOW { tw: "請結束「{p}」，然後再試一次。強制結束會遺失未儲存的變更。", cn: "请退出“{p}”，然后重试。强制结束会丢失未保存的更改。", en: "Close “{p}”, and then try again. Force closing discards unsaved changes.", ja: "「{p}」を終了してから、もう一度お試しください。強制終了すると、保存されていない変更は失われます。" },
    MSG_NO_WINDOW_MANY { tw: "請結束下列程式，然後再試一次。強制結束會遺失未儲存的變更。", cn: "请退出以下程序，然后重试。强制结束会丢失未保存的更改。", en: "Close these programs, and then try again. Force closing discards unsaved changes.", ja: "次のプログラムを終了してから、もう一度お試しください。強制終了すると、保存されていない変更は失われます。" },
    MSG_FORCE_FAILED { tw: "「{p}」可能以系統管理員權限執行，或由其他使用者開啟。請結束「{p}」，然後再試一次。", cn: "“{p}”可能以管理员权限运行，或由其他用户打开。请退出“{p}”，然后重试。", en: "“{p}” may be running as administrator or opened by another user. Close “{p}”, and then try again.", ja: "「{p}」は管理者権限で実行されているか、別のユーザーが開いている可能性があります。「{p}」を終了してから、もう一度お試しください。" },
    MSG_FORCE_FAILED_MANY { tw: "下列程式可能以系統管理員權限執行，或由其他使用者開啟。請結束這些程式，然後再試一次。", cn: "以下程序可能以管理员权限运行，或由其他用户打开。请退出这些程序，然后重试。", en: "These programs may be running as administrator or opened by another user. Close them, and then try again.", ja: "次のプログラムは管理者権限で実行されているか、別のユーザーが開いている可能性があります。終了してから、もう一度お試しください。" },
    TITLE_EXPLORER { tw: "檔案總管正在使用「{n}」", cn: "文件资源管理器正在使用“{n}”", en: "“{n}” is in use by File Explorer", ja: "「{n}」はエクスプローラーで使用されています" },
    MSG_EXPLORER { tw: "請關閉「{n}」的資料夾視窗，然後再試一次。如果仍然無法繼續，請重新啟動電腦。", cn: "请关闭“{n}”的文件夹窗口，然后重试。如果仍然无法继续，请重新启动电脑。", en: "Close the “{n}” folder windows, and then try again. If you still can’t continue, restart your PC.", ja: "「{n}」のフォルダーウィンドウを閉じてから、もう一度お試しください。それでも続行できない場合は、PC を再起動してください。" },
    TITLE_SYSTEM { tw: "系統服務正在使用「{n}」", cn: "系统服务正在使用“{n}”", en: "“{n}” is in use by a system service", ja: "「{n}」はシステムサービスで使用されています" },
    MSG_SYSTEM { tw: "請停止「{p}」，或重新啟動電腦，然後再試一次。", cn: "请停止“{p}”，或重新启动电脑，然后重试。", en: "Stop “{p}” or restart your PC, and then try again.", ja: "「{p}」を停止するか、PC を再起動してから、もう一度お試しください。" },
    MSG_SYSTEM_MANY { tw: "請停止下列項目，或重新啟動電腦，然後再試一次。", cn: "请停止以下项目，或重新启动电脑，然后重试。", en: "Stop these items or restart your PC, and then try again.", ja: "次の項目を停止するか、PC を再起動してから、もう一度お試しください。" },

    // 中斷
    MSG_INSTALL_INTERRUPTED { tw: "安裝已中斷。下次執行安裝程式時，會還原未完成的變更。", cn: "安装已中断。下次运行安装程序时，将还原未完成的更改。", en: "Installation was interrupted. Setup will undo the unfinished changes the next time it runs.", ja: "インストールが中断されました。未完了の変更は、次回セットアップを実行したときに元に戻します。" },
    MSG_UNINSTALL_LEFTOVER { tw: "「{n}」已移除，但部分資料夾無法刪除。", cn: "“{n}”已移除，但部分文件夹无法删除。", en: "“{n}” was removed, but some folders couldn’t be deleted.", ja: "「{n}」は削除されましたが、一部のフォルダーを削除できませんでした。" },
    MSG_UNINSTALL_INTERRUPTED { tw: "解除安裝已中斷。請再試一次，以移除其餘項目。", cn: "卸载已中断。请重试以移除其余项目。", en: "Uninstallation was interrupted. Try again to remove the remaining items.", ja: "アンインストールが中断されました。残りの項目を削除するには、もう一度アンインストールしてください。" },

    // 已安裝
    TITLE_ALREADY { tw: "「{n}」{v} 已安裝", cn: "“{n}”{v} 已安装", en: "“{n}” {v} is already installed", ja: "「{n}」{v} は既にインストールされています" },
    MSG_ALREADY { tw: "若要重新安裝，請先解除安裝目前的版本。", cn: "若要重新安装，请先卸载当前版本。", en: "To reinstall, uninstall the current version first.", ja: "再インストールするには、先に現在のバージョンをアンインストールしてください。" },

    // 範圍衝突
    MSG_LOCKED_MACHINE { tw: "已安裝的「{n}」僅供目前使用者使用，此版本僅供此電腦的所有使用者使用。請先解除安裝目前的版本，再安裝一次。", cn: "“{n}”已为当前用户安装，而此版本只能为此电脑的所有用户安装。请先卸载当前版本，然后再次安装。", en: "“{n}” is installed for the current user, but this version can only be installed for all users of this PC. Uninstall the current version, and then install again.", ja: "「{n}」は現在のユーザー用にインストール済みです。このバージョンは、この PC のすべてのユーザー専用です。現在のバージョンをアンインストールしてから、もう一度インストールしてください。" },
    MSG_LOCKED_USER { tw: "已安裝的「{n}」供此電腦的所有使用者使用，此版本僅供目前使用者使用。請先解除安裝目前的版本，再安裝一次。", cn: "“{n}”已为此电脑的所有用户安装，而此版本只能为当前用户安装。请先卸载当前版本，然后再次安装。", en: "“{n}” is installed for all users of this PC, but this version can only be installed for the current user. Uninstall the current version, and then install again.", ja: "「{n}」はすべてのユーザー用にインストール済みです。このバージョンは、現在のユーザー専用です。現在のバージョンをアンインストールしてから、もう一度インストールしてください。" },
    MSG_BOTH { tw: "已安裝兩個「{n}」，分別供目前使用者和此電腦的所有使用者使用。請先解除安裝其中一個，再安裝一次。", cn: "已安装两个“{n}”，分别供当前用户和此电脑的所有用户使用。请先卸载其中一个，然后再次安装。", en: "Two copies of “{n}” are installed: one for the current user and one for all users of this PC. Uninstall one of them, and then install again.", ja: "「{n}」は現在のユーザー用と、この PC のすべてのユーザー用の両方にインストールされています。どちらか一方をアンインストールしてから、もう一度インストールしてください。" },

    // 撞名
    TITLE_CONFLICT { tw: "已有名為「{existing}」的資料夾", cn: "已存在名为“{existing}”的文件夹", en: "A folder named “{existing}” already exists", ja: "「{existing}」という名前のフォルダーが既に存在します" },
    MSG_CONFLICT { tw: "此資料夾不是由「{n}」安裝的，不會變更其中的檔案。", cn: "此文件夹不是由“{n}”安装的，其中的文件不会更改。", en: "This folder wasn’t installed by “{n}”. The files in it won’t be changed.", ja: "このフォルダーは「{n}」によってインストールされたものではありません。中のファイルは変更されません。" },
    MSG_CONFLICT_FULL { tw: "安裝位置已有名為「{existing}」的資料夾，替代的名稱也都已使用。未安裝任何項目。", cn: "安装位置已存在名为“{existing}”的文件夹，替代名称也均已被占用。未安装任何项目。", en: "A folder named “{existing}” already exists in the install location, and all alternative names are also in use. Nothing was installed.", ja: "インストール先に「{existing}」という名前のフォルダーが既に存在し、代わりの名前もすべて使用されています。何もインストールされていません。" },

    // 結果頁清單中的固定名稱
    ITEM_INSTALL_DIR { tw: "安裝資料夾", cn: "安装文件夹", en: "Install folder", ja: "インストール先のフォルダー" },
    ITEM_SHORTCUT { tw: "「開始」功能表的捷徑", cn: "“开始”菜单快捷方式", en: "Start menu shortcut", ja: "スタート メニューのショートカット" },
    ITEM_DESKTOP { tw: "桌面捷徑", cn: "桌面快捷方式", en: "Desktop shortcut", ja: "デスクトップのショートカット" },
    ITEM_REGISTRY { tw: "登錄中的項目", cn: "注册表中的项目", en: "Registry entries", ja: "レジストリの項目" },
    ITEM_UNKNOWN { tw: "部分已安裝的項目", cn: "部分已安装的项目", en: "Some installed items", ja: "インストールされた項目の一部" },

    // 視窗標題
    WINDOW_INSTALL { tw: "安裝「{n}」", cn: "安装“{n}”", en: "Install “{n}”", ja: "「{n}」のインストール" },
    WINDOW_UNINSTALL { tw: "解除安裝「{n}」", cn: "卸载“{n}”", en: "Uninstall “{n}”", ja: "「{n}」のアンインストール" },

    // 系統訊息框（main.rs）
    ERR_SYSTEM_FOLDERS { tw: "無法取得系統資料夾。", cn: "无法获取系统文件夹。", en: "The system folders couldn’t be found.", ja: "システム フォルダーを取得できませんでした。" },
    ERR_NO_PAYLOAD { tw: "此安裝檔不含要安裝的內容。請重新下載。", cn: "此安装包不包含要安装的内容。请重新下载。", en: "This installer contains nothing to install. Download it again.", ja: "このインストーラーにはインストールする内容が含まれていません。もう一度ダウンロードしてください。" },
    ERR_PAYLOAD { tw: "安裝檔已損毀或不完整。請重新下載。", cn: "安装包已损坏或不完整。请重新下载。", en: "This installer is damaged or incomplete. Download it again.", ja: "このインストーラーは破損しているか、不完全です。もう一度ダウンロードしてください。" },
    ERR_PENDING { tw: "無法讀取上次安裝的紀錄。為避免損壞檔案，已停止安裝。", cn: "无法读取上次安装的记录。为避免损坏文件，安装已停止。", en: "The record of the previous installation couldn’t be read. Installation was stopped to avoid damaging files.", ja: "前回のインストールの記録を読み込めませんでした。ファイルの破損を防ぐため、インストールを中止しました。" },
    ERR_ROOTS { tw: "無法使用預設的安裝位置。", cn: "无法使用默认的安装位置。", en: "The default install location can’t be used.", ja: "既定のインストール先を使用できません。" },
    ERR_START { tw: "無法開始安裝。", cn: "无法开始安装。", en: "Installation couldn’t be started.", ja: "インストールを開始できませんでした。" },
    ERR_OPEN_INSTALL { tw: "無法開啟安裝畫面。", cn: "无法打开安装窗口。", en: "The installation window couldn’t be opened.", ja: "インストール画面を開けませんでした。" },
    ERR_UNINSTALL_START { tw: "無法開始解除安裝。未變更任何項目。", cn: "无法开始卸载。未更改任何项目。", en: "Uninstallation couldn’t be started. Nothing was changed.", ja: "アンインストールを開始できませんでした。何も変更されていません。" },
    ERR_UNINSTALL_RECORD { tw: "無法讀取解除安裝紀錄。為避免損壞檔案，未變更任何項目。", cn: "无法读取卸载记录。为避免损坏文件，未更改任何项目。", en: "The uninstallation record couldn’t be read. To avoid damaging files, nothing was changed.", ja: "アンインストールの記録を読み込めませんでした。ファイルの破損を防ぐため、何も変更していません。" },
    ERR_OPEN_UNINSTALL { tw: "無法開啟解除安裝畫面。未變更任何項目。", cn: "无法打开卸载窗口。未更改任何项目。", en: "The uninstallation window couldn’t be opened. Nothing was changed.", ja: "アンインストール画面を開けませんでした。何も変更されていません。" },
    NAME_UNKNOWN { tw: "此程式", cn: "此程序", en: "This program", ja: "このプログラム" },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 翻譯表沒有問題() {
        let found = ui::i18n::problems(ALL);
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
}
