//! 安裝畫面：Win32 視窗加 Direct2D／DirectWrite 自己畫（ADR-0005），預設用 CPU 畫。
//!
//! 對外只有一個入口 [`run`]：呼叫的人給 [`Screen`]（畫什麼）和 [`Worker`]（做什麼事），
//! 畫面負責視窗、拖曳、動畫和結果頁，不碰檔案、登錄表，也不自己開 App 或檔案總管。
//! 圖示被收下時畫面叫 `Worker::start`，`Worker` 在自己的執行緒做事，
//! 用 [`Notifier`] 回報進度和結果（內部是 `PostMessage`，不用跟畫面搶鎖）。
//!
//! 版面照舊專案（600×420、圖示 90、三欄），文字原則見實驗 05 的 README。

mod bar;
mod clipboard;
mod gfx;
mod pick;
mod shots;
pub mod texts;
mod view;
mod window;

pub use ::ui::i18n::Lang;
pub use payload::Aspect;
pub use shots::{Scene, Shooter, Shot};
pub use window::{Notifier, RunOptions, run, run_with};

use std::path::PathBuf;

use crate::busy::BusyApp;
use crate::item::Item;

/// 這個畫面是安裝還是解除安裝（對應 ADR-0001 的兩種身分）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Install,
    Uninstall,
}

/// 畫什麼。全部是顯示用的字串和圖，畫面不會拿它們去動任何東西。
#[derive(Clone, Debug)]
pub struct Screen {
    pub mode: Mode,
    /// 畫面的語言
    pub lang: Lang,
    /// 程式名稱
    pub name: String,
    /// 版本。只有「已安裝」頁會顯示
    pub version: String,
    /// 安裝路徑。安裝畫面滑到資料夾上、或拖曳中才顯示
    pub install_path: String,
    /// App 圖示。拿不到或解不開時用 Windows 一般的程式圖示
    pub icon: AppIcon,
    /// 一開始就顯示「已安裝」頁（只對安裝畫面有意義）
    pub already_installed: bool,
    /// 安裝的種類。解除安裝畫面一律是 `InstallKind::Fresh`。
    pub kind: InstallKind,
    /// 這支安裝檔的版本。解除安裝畫面填已經安裝的版本。
    pub new_version: String,
    /// 第一次安裝、預設位置被別的資料夾使用時是 `Some`。其他情況都是 `None`。
    pub conflict: Option<ConflictPrompt>,
    /// 範圍的勾選框。解除安裝畫面只有範圍是整台電腦時是 `Some`，用來決定要不要等待權限，
    /// 不畫勾選框。
    pub scope: Option<ScopeOption>,
    /// 開啟時就不安裝。`Some` 時直接顯示不安裝的結果頁，優先於 `already_installed`。
    pub blocked: Option<Blocked>,
    /// 畫面的行程是否已經有系統管理員權限。只有解除安裝畫面使用。`true` 時不會出現權限確認
    /// 視窗，所以不顯示盾牌。
    pub elevated: bool,
    /// 視窗的比例（ADR-0023）。解除安裝畫面固定是 `Aspect::Standard`。
    pub aspect: Aspect,
    /// 背景圖。解除安裝畫面固定是 `None`。
    pub background: Option<Background>,
    /// 圖示之間的箭頭。解除安裝畫面固定是 `Arrow::Builtin`。
    pub arrow: Arrow,
}

/// 圖示之間的箭頭（ADR-0023）。
#[derive(Clone, Debug, Default)]
pub enum Arrow {
    #[default]
    Builtin,
    /// PNG 檔的內容，可以有透明的部分。
    Image(Vec<u8>),
    Hidden,
}

/// 安裝畫面的背景圖。內容是 PNG 或 JPEG 檔。
#[derive(Clone, Debug)]
pub struct Background {
    pub image: Vec<u8>,
    /// 深色模式使用的圖片。沒有時兩種模式共用 `image`。
    pub dark: Option<Vec<u8>>,
}

/// 拖曳頁下方範圍的勾選框。`Screen::scope` 是 `None` 時不畫。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScopeOption {
    /// 目前勾選的範圍。`true` 代表整台電腦。
    pub machine: bool,
    /// 能不能切換。`false` 時勾選框畫成灰色，點了沒有反應。
    pub enabled: bool,
    /// 切換到另一個範圍時，要換上的安裝路徑和撞名資訊。`enabled` 是 `false` 時是 `None`。
    pub other: Option<ScopeTarget>,
}

/// 某一個範圍的安裝位置（顯示用）。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ScopeTarget {
    pub install_path: String,
    pub conflict: Option<ConflictPrompt>,
}

/// 開啟時就不安裝的原因（ADR-0015 第 5 節）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Blocked {
    /// 已安裝給目前使用者，此版本鎖定整台電腦
    LockedToMachine,
    /// 已安裝給整台電腦，此版本鎖定目前使用者
    LockedToUser,
    /// 兩種範圍都已安裝
    InstalledInBoth,
}

/// 這次安裝是哪一種（ADR-0013 第 1 點）。只影響畫面上的字。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum InstallKind {
    /// 第一次安裝。解除安裝畫面也用這個值。
    Fresh,
    /// 新版比已經安裝的版本新。
    Upgrade { from: String },
    /// 版本比不出新舊，流程與升級相同，畫面不說哪一版比較新。
    Unordered { from: String },
    /// 同一版。
    Reinstall { from: String },
    /// 新版比已經安裝的版本舊。
    Downgrade { from: String },
}

/// 撞名時要問的內容（顯示用）。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ConflictPrompt {
    /// 預設位置上已經存在的資料夾名稱，例如「Haze」。
    pub existing: String,
    /// 改裝的資料夾名稱，例如「Haze 2」。找不到可用的名稱時是 `None`。
    pub proposed: Option<String>,
    /// 改裝位置的完整路徑（顯示用）。`proposed` 是 `None` 時也是 `None`。
    pub proposed_path: Option<String>,
}

/// App 圖示從哪裡來。
#[derive(Clone, Debug, Default)]
pub enum AppIcon {
    /// Windows 一般的程式圖示
    #[default]
    Stock,
    /// PNG 檔的內容（安裝檔的清單裡帶的）
    Png(Vec<u8>),
    /// 從這支 exe 挖第一個圖示（解除安裝時用主程式的；安裝時沒把 PNG 存下來）
    Exe(PathBuf),
}

/// 安裝失敗並已還原時，內文要說的原因。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cause {
    DiskFull,
    /// 檔案寫不進去（被別的程式或防毒軟體擋住、沒有權限）
    Blocked,
    /// 沒有特別的說法，只告訴使用者「所有變更都已還原」
    Other,
}

/// `Worker` 做完的結果。清單裡的 [`Item`] 由畫面轉成目前語言的文字。`apps` 類的清單是程式名稱。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// 安裝完成。`kept` 是升級時改名保留的檔案（相對安裝資料夾的路徑），
    /// `left_behind` 表示有刪不掉、留到下次處理的暫存檔。
    Installed {
        kept: Vec<Item>,
        left_behind: bool,
        /// 這一次安裝建立了桌面捷徑，完成畫面顯示勾選框。
        desktop_shortcut: bool,
    },
    /// 安裝失敗，已全部還原
    InstallRolledBack(Cause),
    /// 安裝失敗，還有沒拆掉的東西
    InstallIncomplete(Vec<Item>),
    /// 開畫面之後才發現已經有人裝好了：改顯示「已安裝」頁
    AlreadyInstalled,
    /// 使用者中途取消，而且已全部還原：顯示「已取消安裝」頁，講清楚什麼都沒裝
    Cancelled,
    /// 解除安裝完成。`kept` 是因為安裝後被改過而保留的檔案（沒有就空的）
    Uninstalled {
        kept: Vec<Item>,
        /// 清單放不進管道訊息而省略的項目數。目前使用者範圍一律是 0。
        more: usize,
        /// 完成畫面顯示「移到資源回收筒」按鈕。
        can_recycle: bool,
    },
    /// 解除安裝沒做完，列出還在的東西
    UninstallIncomplete(Vec<Item>),
    /// 有程式開著要刪的檔案，什麼都沒動（任務單 024）
    UninstallInUse(Vec<BusyApp>),
    /// 有程式開著升級要取代或搬走的檔案，什麼都沒動（任務單 060）
    InstallInUse(Vec<BusyApp>),
    /// 使用者在權限確認視窗按了「否」：回到拖曳頁，勾選框下方顯示說明
    ElevationDenied,
    /// 寫檔程式在安裝途中意外結束：未完成的變更要等下次執行安裝程式時還原
    InstallInterrupted,
    /// 寫檔程式沒有啟動，或啟動後沒有連上：沒有變更任何檔案
    InstallNotStarted,
    /// 解除安裝失敗，沒有清單可列。`removed`：程式本身已經拆掉，只剩收尾沒做完
    /// （剩下空資料夾或紀錄）；`false` 是什麼都還沒動
    UninstallFailed { removed: bool },
    /// 寫檔程式在解除安裝途中意外結束：有些項目可能已經移除，再解除安裝一次會接著做完
    UninstallInterrupted,
    /// 要求結束或強制結束之後，已經沒有程式正在使用檔案（ADR-0018）
    AppsEnded,
    /// 要求結束或強制結束之後，仍有程式在執行。`forced` 代表剛才的動作是強制結束
    AppsLeft { apps: Vec<BusyApp>, forced: bool },
}

/// 移到資源回收筒的結果。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Recycled {
    /// 移走的檔案數。
    pub moved: usize,
    /// 沒有移走的檔案。
    pub files: Vec<Item>,
    /// 仍有內容的資料夾。已經因為 `files` 而存在的資料夾不列入。
    pub dirs: Vec<Item>,
    /// 省略的項目數。
    pub more: usize,
}

/// 更換安裝位置的檢查結果（ADR-0025）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    /// 可以使用，值是完整的安裝路徑。
    Ready(String),
    /// 不能使用。`suggested` 是可以改用的位置的完整路徑。
    Refused {
        reason: LocationReason,
        suggested: Option<String>,
    },
}

/// 位置不能使用的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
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

/// 呼叫的人實際做事的地方。所有方法都在畫面執行緒被呼叫，要馬上回來，
/// 費時的事自己開執行緒做。
pub trait Worker {
    /// 圖示被收下了。開一條執行緒做事，用 `notify` 回報；最後一定要呼叫一次 `notify.done`。
    fn start(&mut self, notify: Notifier);
    /// 解除安裝的圖示被收下、4 秒倒數剛開始：開一條執行緒查有沒有程式開著要刪的檔案，
    /// 有就呼叫 `notify.in_use`，讓人不用等倒數完才知道。只能查，不能動任何東西；
    /// 倒數完真的開始時 `start` 的核心還要再查一次（倒數中可能又被打開）。安裝不會呼叫。
    fn check(&mut self, _notify: Notifier) {}
    /// 使用者要求結束正在使用檔案的程式（ADR-0018）。`force` 代表強制結束，`shown` 是畫面上
    /// 列出的程式名稱。這個方法必須立刻返回，實際的工作在背景執行緒進行，最後以 `notify.done`
    /// 送出 [`Outcome::AppsEnded`]、[`Outcome::AppsLeft`]、[`Outcome::InstallInUse`] 或
    /// [`Outcome::UninstallInUse`]。
    fn end_apps(&mut self, _force: bool, _shown: Vec<String>, _notify: Notifier) {}
    /// 安裝中使用者按了關閉（只會呼叫一次）：請設取消旗標，核心還原完會以
    /// [`Outcome::Cancelled`] 或別的結果收尾。解除安裝不能取消，不會呼叫。
    fn cancel(&mut self) {}
    /// 按了「開啟」。呼叫完畫面會關閉。
    fn open_app(&mut self) {}
    /// 撞名時使用者選了改裝的位置。之後一定緊接著呼叫 `start`。
    fn use_proposed(&mut self) {}
    /// 使用者選擇了資料夾。立即檢查並傳回結果，只讀取，不寫入任何東西。
    fn choose_location(&mut self, _picked: &std::path::Path) -> Location {
        Location::Refused {
            reason: LocationReason::Other,
            suggested: None,
        }
    }
    /// 使用者採用建議的位置。
    fn use_suggested(&mut self) -> Location {
        Location::Refused {
            reason: LocationReason::Other,
            suggested: None,
        }
    }
    /// 使用者切換了範圍。`machine` 是切換後的值。之後的 `start` 要用這個範圍安裝。
    fn set_scope(&mut self, _machine: bool) {}
    /// 按了「在檔案總管中顯示」。
    fn show_folder(&mut self) {}
    /// 完成畫面的勾選框改變了。必須立刻返回，實際的工作在背景執行緒進行，
    /// 最後以 `notify.desktop_shortcut` 回報一次。前一次還沒有回報時不會再次呼叫。
    fn set_desktop_shortcut(&mut self, _present: bool, _notify: Notifier) {}
    /// 按了「移到資源回收筒」。必須立刻返回，實際的工作在背景執行緒進行，
    /// 最後以 `notify.recycled` 回報一次。只會呼叫一次。
    fn recycle_kept(&mut self, _notify: Notifier) {}
}
