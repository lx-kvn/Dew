//! 打包工具的狀態、版面和畫畫。這裡不碰 Win32 視窗，視窗的事在 `window.rs`。
//!
//! 座標一律是 DIP（96 dpi 下的像素）。畫的時候用 `SetDpi` 讓 Direct2D 自己縮放，
//! 點擊判斷用的也是同一份 [`layout`]，不會兩邊各算一次。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use builder::{BuildConfig, IconSource, Scan, id_message};
use payload::InstallScope;
use ui::color::{DARK, LIGHT, Theme};
use ui::geom::{inside, rect, wide};
use ui::i18n::{Lang, Text};
use ui::spring::Spring;
use ui::system::system_reduced_motion;
use ui::text::{self, Align};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::Result;
use windows_numerics::{Matrix3x2, Vector2};

use crate::discard::{self, Discard, Leave};
use crate::form::Form;
use crate::make::{Built, MakeError};
use crate::settings::{LangChoice, Recent};
use crate::stage_page::{self, StageState, ToggleAnim};
use crate::texts;
use crate::update::{CheckError, Checked, Control, Event, Failure, Outcome, Scope};
use crate::update_panel::{self, Panel, State};
use crate::welcome::{self, RecentItem, Welcome};

/// 視窗內容的大小（DIP），照實驗 07。
pub const W: f32 = 560.0;
pub const H: f32 = 460.0;
/// 填資料頁的內容高度，三個分頁相同。
const FORM_H: f32 = 500.0;
/// 放得下時填資料頁底部區域的高度。捲動內容的高度是整頁的高度減去它。
pub const FOOTER_H: f32 = 80.0;
/// 能捲動時底部區域的高度。按鈕在區域中垂直置中。
const SCROLL_FOOTER_H: f32 = 84.0;
/// 能捲動而且有紅字時，底部區域增加的高度。
const ERROR_ROW: f32 = 24.0;
/// 能捲動時紅字往下多移的距離，和資料夾資訊隔開。
const ERROR_GAP: f32 = 6.0;
/// 按鈕那一列的中心。底部區域的東西以它為準，寫成 `dy` 為 0 時的位置。
const BUTTON_CENTER: f32 = 414.0;
/// Page Up、Page Down 保留上一頁的多少內容。
const PAGE_OVERLAP: f32 = 48.0;
/// 按住開關超過這段時間（秒），圓鈕才拉長。快速按一下時圓鈕不變形。
const LIFT_DELAY: f32 = 0.2;
/// 打字欄位的系統輸入框數量。
pub const EDITS: usize = 6;
/// 捲動到看不見的項目時，上下各留的距離。
const REVEAL_MARGIN: f32 = 12.0;
/// 欄位的標籤從框的上方多遠開始。
const LABEL_H: f32 = 20.0;
/// 捲動條可以按的寬度，從視窗右緣算起。
const BAR_HIT_W: f32 = 12.0;

/// 這個項目是不是在填資料頁固定的底部區域。
fn is_footer(hit: Hit) -> bool {
    matches!(hit, Hit::Reset | Hit::ChangeFolder | Hit::Make)
}

/// 填資料頁的分頁。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormTab {
    #[default]
    App,
    Stage,
    Advanced,
}

impl FormTab {
    /// 依照畫面上由左到右的順序。
    pub const ALL: [Self; 3] = [Self::App, Self::Stage, Self::Advanced];

    pub(crate) fn label(self) -> Text {
        match self {
            Self::App => texts::TAB_APP,
            Self::Stage => texts::STAGE_TITLE,
            Self::Advanced => texts::ADVANCED,
        }
    }

    /// 相鄰的分頁。`back` 是往左。`wrap` 時到頭尾之後接到另一端，否則停住。
    fn beside(self, back: bool, wrap: bool) -> Self {
        let n = Self::ALL.len();
        let i = self as usize;
        let next = match (back, wrap) {
            (false, false) => (i + 1).min(n - 1),
            (true, false) => i.saturating_sub(1),
            (false, true) => (i + 1) % n,
            (true, true) => (i + n - 1) % n,
        };
        Self::ALL[next]
    }
}

/// Tab 會走過的東西：系統的輸入框（第幾個），或自己畫的按鈕、開關、下拉。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    Edit(usize),
    Btn(Hit),
}

/// 檢查更新的狀態。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    Latest,
    Failed,
    /// 可以下載的版本。
    Newer(String),
}

/// 可以點的東西。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    PickFolder,
    /// 開啟之前存的設定檔（`.dew.json`）
    PickConfig,
    /// 歡迎頁的「設定」
    Settings,
    /// 最近使用清單的第幾列
    Recent(usize),
    /// 設定面板的語言下拉
    Language,
    /// 設定面板的「完成」
    Done,
    /// 設定面板的「自動檢查更新」開關
    AutoUpdate,
    /// 設定面板的「檢查更新」
    CheckUpdate,
    /// 有新版本時開啟下載頁。歡迎頁和設定面板各有一個位置。可以直接安裝更新時，
    /// 歡迎頁的這個項目改成開啟設定面板。
    Download,
    /// 設定面板的「更新」
    UpdateNow,
    /// 更新面板的「取消」
    UpdateCancel,
    /// 更新面板的「關閉」或「完成」
    UpdateClose,
    /// 更新面板的「再試一次」
    UpdateRetry,
    /// 更新面板的「開啟下載頁」
    UpdatePage,
    /// 設定面板以外的地方
    Backdrop,
    /// 「套用圓角」開關
    Round,
    /// 選擇圖示（選 PNG）
    IconPng,
    /// 使用主程式圖示
    IconExe,
    /// 主程式下拉
    MainExe,
    /// 填資料頁分頁列上的一個分頁
    Tab(FormTab),
    /// 「加入 PATH 的執行檔」下拉（在「進階」裡）
    PathExe,
    /// 「建立桌面捷徑」開關（在「進階」裡）
    Desktop,
    /// 「供此電腦的所有使用者使用」開關（在「進階」裡）
    ScopeMachine,
    /// 「允許在安裝時變更安裝範圍」開關（在「進階」裡）
    ScopeChangeable,
    Make,
    /// 填資料頁的「返回」：清除資料，回歡迎頁
    Reset,
    /// 填資料頁的「變更資料夾」：換要打包的資料夾，保留填寫的資料
    ChangeFolder,
    /// 在檔案總管中顯示做好的安裝檔
    Reveal,
    /// 製作另一個（回空白頁）
    Again,
    /// 失敗頁的返回（回填資料頁）
    Back,
    /// 捨棄變更警示的「取消」
    DiscardCancel,
    /// 捨棄變更警示的「捨棄變更」
    Discard,
    /// 製作中頁的「取消」
    BuildCancel,
    /// 失敗頁的「複製」
    CopyError,
    /// 「安裝畫面」的「背景圖」
    StageBackground,
    /// 「安裝畫面」的「深色模式的背景圖」
    StageDark,
    /// 「安裝畫面」的「解除安裝畫面的背景圖」
    StageUninstall,
    /// 「安裝畫面」的「視窗比例」
    StageAspect,
    /// 「安裝畫面」的「箭頭」
    StageArrow,
    /// 預覽的「安裝」
    StageInstallView,
    /// 預覽的「解除安裝」
    StageUninstallView,
    /// 預覽的「淺色」
    StageLightView,
    /// 預覽的「深色」
    StageDarkView,
}

impl Hit {
    /// 這個元件是不是開關。Enter 在開關上時改按主要按鈕。
    pub fn is_switch(self) -> bool {
        matches!(
            self,
            Self::Round
                | Self::Desktop
                | Self::ScopeMachine
                | Self::ScopeChangeable
                | Self::AutoUpdate
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    /// 歡迎頁：還沒選東西
    Empty,
    /// 背景在掃描
    Loading,
    /// 填資料
    Form,
    /// 製作中
    Working,
    /// 做好了
    Done,
    /// 沒做成
    Failed,
}

/// 按「製作安裝檔」之後要問使用者存在哪裡所需要的東西。
pub struct MakeRequest {
    pub config: BuildConfig,
    pub version: String,
    /// 存檔對話框的預設檔名
    pub file_name: String,
    /// 存檔對話框的預設資料夾
    pub dir: PathBuf,
}

/// 背景製作的結果：做好了，或要給使用者看的錯誤訊息。
pub type MakeResult = std::result::Result<Built, MakeError>;

/// 圖示預覽現在是什麼。算新的預覽時舊的留著，算好才換掉。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    /// 第一次還沒算好
    Pending,
    /// 會放進安裝檔的那張 PNG
    Png(Vec<u8>),
    /// 沒有圖示
    NoIcon,
    /// 讀不了，附原因
    Failed(String),
}

/// 要背景算預覽時需要的東西。
pub struct PreviewReq {
    pub gen_id: u64,
    pub source: PathBuf,
    pub main: String,
    pub icon: IconSource,
    pub round: bool,
}

/// 畫預覽用的來源。
pub enum PreviewSource {
    Nothing,
    Png(Vec<u8>),
    /// Windows 一般的程式圖示
    Stock,
}

/// 背景掃描的結果，用信箱交給視窗。
pub struct Loaded {
    /// 成功：掃描結果，加上（從設定檔來的話）設定檔路徑和內容。失敗：要給使用者看的訊息。
    pub result: std::result::Result<(Scan, Option<(PathBuf, BuildConfig)>), String>,
}

// ---------- 版面 ----------

/// 按鈕高度、兩個按鈕的間距、按鈕最窄多寬（同一頁的按鈕等寬，取比較寬的那個）。
pub const BTN_H: f32 = 32.0;
pub const BTN_GAP: f32 = 12.0;
pub const BTN_MIN_W: f32 = 140.0;

/// 按鈕上的字，版面算寬度和畫的時候都用同一份。
pub const LABEL_AGAIN: Text = texts::AGAIN;
pub const LABEL_REVEAL: Text = texts::REVEAL;
pub const LABEL_BACK: Text = texts::BACK;

/// 讀取中頁的框（也是整個內容區）。
pub fn zone() -> D2D_RECT_F {
    rect(32.0, 32.0, W - 32.0, H - 56.0)
}

pub fn title_rect() -> D2D_RECT_F {
    rect(48.0, 160.0, W - 48.0, 186.0)
}

/// 分頁列，三個分頁等寬。
pub fn tab_bar_rect() -> D2D_RECT_F {
    rect(100.0, 16.0, 460.0, 46.0)
}

/// 「程式」分頁右欄的四個打字欄位：標籤和標籤的 y（框在標籤下面 20 DIP）。順序是名稱、版本、
/// 發行者、可讀 ID。
pub const FIELDS: [(Text, f32); 4] = [
    (texts::FIELD_NAME, 68.0),
    (texts::FIELD_VERSION, 128.0),
    (texts::FIELD_PUBLISHER, 208.0),
    (texts::FIELD_ID, 268.0),
];
/// 第 `i` 個打字欄位是不是必填的欄位：名稱、版本和可讀 ID。
pub const fn is_required(i: usize) -> bool {
    matches!(i, 0 | 1 | 3)
}
pub const FIELD_X: f32 = 224.0;
pub const FIELD_R: f32 = W - 32.0;
pub const MAIN_Y: f32 = 364.0;
/// 「進階」分頁的欄位佔滿整個寬度。
pub const ADV_X: f32 = 32.0;
pub const ADV_R: f32 = W - 32.0;

/// 「版本」輸入框下面的提示，一行。
pub fn version_hint_rect() -> D2D_RECT_F {
    rect(FIELD_X, 182.0, FIELD_R, 198.0)
}

/// 填資料頁底下那排（返回、資料夾資訊、變更資料夾、製作、紅字）的位置，相對於高 [`H`] 的頁面
/// 往下移多少。
pub fn form_dy() -> f32 {
    form_height() - H
}

pub fn field_box(y: f32) -> D2D_RECT_F {
    rect(FIELD_X, y + 20.0, FIELD_R, y + 50.0)
}

/// 「進階」分頁中標籤的 y 是 `y` 的欄位的框。
pub fn adv_box(y: f32) -> D2D_RECT_F {
    rect(ADV_X, y + 20.0, ADV_R, y + 50.0)
}

/// 系統輸入框在框 `b` 裡面的位置。
fn edit_in(b: D2D_RECT_F) -> D2D_RECT_F {
    rect(b.left + 10.0, b.top + 6.0, b.right - 10.0, b.top + 24.0)
}

/// 第 `i` 個打字欄位的系統輸入框要放的位置（DIP）：在自己畫的框裡面。
pub fn edit_rect(i: usize) -> D2D_RECT_F {
    edit_in(field_box(FIELDS[i].1))
}

/// 可讀 ID 欄位下面的提示或錯誤，最多兩行。
pub fn hint_rect() -> D2D_RECT_F {
    rect(FIELD_X, 322.0, FIELD_R, 354.0)
}

/// 「備用資料夾名稱」標籤的 y。
pub fn adv_label_y() -> f32 {
    68.0
}

/// 備用資料夾名稱下面的提示或錯誤，最多兩行。
pub fn adv_hint_rect() -> D2D_RECT_F {
    rect(ADV_X, 122.0, ADV_R, 154.0)
}

/// 第五個（備用資料夾名稱）系統輸入框的位置。
pub fn adv_edit_rect() -> D2D_RECT_F {
    edit_in(adv_box(adv_label_y()))
}

/// 「加入 PATH 的執行檔」標籤的 y。
pub fn path_label_y() -> f32 {
    164.0
}

/// 「加入 PATH 的執行檔」的框。
pub fn path_box() -> D2D_RECT_F {
    adv_box(path_label_y())
}

/// 「加入 PATH 的執行檔」下面的提示或錯誤，一行。
pub fn path_hint_rect() -> D2D_RECT_F {
    rect(ADV_X, 218.0, ADV_R, 234.0)
}

/// 「可開啟的檔案類型」標籤的 y。
pub fn file_types_label_y() -> f32 {
    244.0
}

/// 「可開啟的檔案類型」的框。
pub fn file_types_box() -> D2D_RECT_F {
    adv_box(file_types_label_y())
}

/// 第六個（可開啟的檔案類型）系統輸入框的位置。
pub fn file_types_edit_rect() -> D2D_RECT_F {
    edit_in(file_types_box())
}

/// 「可開啟的檔案類型」下面的提示或錯誤，一行。
pub fn file_types_hint_rect() -> D2D_RECT_F {
    rect(ADV_X, 298.0, ADV_R, 314.0)
}

/// 「建立桌面捷徑」開關那一整列（點哪裡都算）。
pub fn desktop_row() -> D2D_RECT_F {
    rect(ADV_X, 326.0, ADV_R, 350.0)
}

/// 「供此電腦的所有使用者使用」開關那一整列（點哪裡都算）。
pub fn scope_machine_row() -> D2D_RECT_F {
    rect(ADV_X, 358.0, ADV_R, 382.0)
}

/// 「允許在安裝時變更安裝範圍」開關那一整列（點哪裡都算）。
pub fn scope_changeable_row() -> D2D_RECT_F {
    rect(ADV_X, 390.0, ADV_R, 414.0)
}

/// 從開關那一列的最左邊取出寬 40 的軌道。
fn switch_track_in(row: D2D_RECT_F) -> D2D_RECT_F {
    rect(row.left, row.top, row.left + 40.0, row.top + 24.0)
}

/// 填資料頁的內容高度。
pub fn form_height() -> f32 {
    FORM_H
}

/// 「程式」分頁的圖示。
pub fn preview_rect() -> D2D_RECT_F {
    rect(52.0, 68.0, 180.0, 196.0)
}

/// 圖示下方的說明。
pub fn note_rect() -> D2D_RECT_F {
    rect(24.0, 200.0, 208.0, 218.0)
}

/// 「套用圓角」文字的左緣和右緣。
const ROUND_X: f32 = 82.0;
const ROUND_R: f32 = 208.0;

/// 開關那一整列（點哪裡都算）。右緣跟著文字，在 160 到 208 之間。
pub fn switch_row(lang: Lang) -> D2D_RECT_F {
    let right = (ROUND_X + est_text_w(texts::ROUND.get(lang)) + 4.0).clamp(160.0, ROUND_R);
    rect(32.0, 222.0, right, 246.0)
}

pub fn switch_track() -> D2D_RECT_F {
    rect(32.0, 222.0, 72.0, 246.0)
}

/// 「選擇圖示」。
pub fn icon_png_rect() -> D2D_RECT_F {
    rect(32.0, 260.0, 200.0, 288.0)
}

/// 「使用主程式圖示」。
pub fn icon_exe_rect() -> D2D_RECT_F {
    rect(32.0, 296.0, 200.0, 324.0)
}

/// 填資料頁底下顯示資料夾名稱、檔案數和安裝到哪個資料夾名的地方（最多三行），
/// 左邊是「返回」，右邊是「變更資料夾」。
pub fn info_rect(dy: f32, lang: Lang) -> D2D_RECT_F {
    rect(
        reset_rect(dy, lang).right + 12.0,
        388.0 + dy,
        change_folder_rect(dy, lang).left - 12.0,
        440.0 + dy,
    )
}

/// 資料夾資訊第一行的頂端。第一行高 18，之後每行的頂端是 19、35，整段和按鈕垂直置中。
fn info_text_top(dy: f32, lines: usize) -> f32 {
    let height = 19.0 + 16.0 * lines.saturating_sub(1) as f32;
    BUTTON_CENTER + dy - height / 2.0
}

/// 填資料頁的紅字（預覽失敗、拖進不能用的東西），在按鈕下面。
pub fn form_error_rect(dy: f32) -> D2D_RECT_F {
    rect(32.0, 440.0 + dy, W - 32.0, 458.0 + dy)
}

/// 「返回」：左緣固定，寬度跟著文字，最少 64。
pub fn reset_rect(dy: f32, lang: Lang) -> D2D_RECT_F {
    let w = text_button_width(texts::BACK.get(lang), 64.0);
    rect(32.0, 398.0 + dy, 32.0 + w, 430.0 + dy)
}

/// 「變更資料夾」：在「製作安裝檔」左邊 8，寬度跟著文字，最少 64。
pub fn change_folder_rect(dy: f32, lang: Lang) -> D2D_RECT_F {
    let right = make_rect(dy, lang).left - 8.0;
    let w = text_button_width(texts::CHANGE_FOLDER.get(lang), 64.0);
    rect(right - w, 398.0 + dy, right, 430.0 + dy)
}

/// 「製作安裝檔」：右緣固定，寬度跟著文字，最少 116。
pub fn make_rect(dy: f32, lang: Lang) -> D2D_RECT_F {
    let w = text_button_width(texts::MAKE.get(lang), 116.0);
    rect(W - 32.0 - w, 398.0 + dy, W - 32.0, 430.0 + dy)
}

/// 估一行字多寬（DIP）：中文字 13、半形 7。版面不用碰 DirectWrite，單元測試也能算。
pub(crate) fn est_text_w(s: &str) -> f32 {
    s.chars()
        .map(|c| if c.is_ascii() { 7.0 } else { 13.0 })
        .sum()
}

/// 一個按鈕要多寬：字加左右各 16，最少 `min`。
pub(crate) fn text_button_width(label: &str, min: f32) -> f32 {
    (est_text_w(label) + 32.0).ceil().max(min)
}

/// 這幾個按鈕要多寬：最寬的那個字加左右各 16，最少 [`BTN_MIN_W`]。
pub fn button_width(labels: &[&str]) -> f32 {
    labels
        .iter()
        .map(|l| text_button_width(l, BTN_MIN_W))
        .fold(BTN_MIN_W, f32::max)
}

/// 一整塊內容（總高 `total`）的頂端：垂直置中再往上移 12 DIP（視覺中心比幾何中心高一點）。
fn block_top(total: f32) -> f32 {
    ((H - total) / 2.0 - 12.0).max(0.0).round()
}

/// 水平置中、寬 `w`、頂端在 `y`、高 `h` 的矩形。
fn centered(w: f32, y: f32, h: f32) -> D2D_RECT_F {
    let l = ((W - w) / 2.0).round();
    rect(l, y, l + w, y + h)
}

/// 左右兩個按鈕：（左、右），等寬、間距 [`BTN_GAP`]，整排置中。
fn button_pair(y: f32, labels: [&str; 2]) -> (D2D_RECT_F, D2D_RECT_F) {
    pair_of_width(y, button_width(&labels))
}

/// 左右兩個寬 `w` 的按鈕，間距 [`BTN_GAP`]，整排置中。
fn pair_of_width(y: f32, w: f32) -> (D2D_RECT_F, D2D_RECT_F) {
    let left = ((W - (2.0 * w + BTN_GAP)) / 2.0).round();
    (
        rect(left, y, left + w, y + BTN_H),
        rect(left + w + BTN_GAP, y, left + 2.0 * w + BTN_GAP, y + BTN_H),
    )
}

/// 製作中頁：圖示 96 → 16 → 標題 → 24 → 進度條 → 8 → 小字 → 24 → 「取消」→ 8 → 關閉提示。
/// 整塊置中的高度算到按鈕為止，關閉提示不算在內。
pub struct WorkLayout {
    pub icon: D2D_RECT_F,
    pub title: D2D_RECT_F,
    pub bar: D2D_RECT_F,
    pub bytes: D2D_RECT_F,
    pub cancel: D2D_RECT_F,
    pub hint: D2D_RECT_F,
}

pub fn work_layout(lang: Lang) -> WorkLayout {
    let total = 96.0 + 16.0 + 26.0 + 24.0 + 6.0 + 8.0 + 20.0 + 24.0 + BTN_H;
    let mut y = block_top(total);
    let icon = centered(96.0, y, 96.0);
    y += 96.0 + 16.0;
    let title = centered(W - 64.0, y, 26.0);
    y += 26.0 + 24.0;
    let bar = centered(280.0, y, 6.0);
    y += 6.0 + 8.0;
    let bytes = centered(W - 64.0, y, 20.0);
    y += 20.0 + 24.0;
    let w = button_width(&[texts::CANCEL.get(lang)]);
    let cancel = centered(w, y, BTN_H);
    y += BTN_H + 8.0;
    let hint = centered(W - 64.0, y, 20.0);
    WorkLayout {
        icon,
        title,
        bar,
        bytes,
        cancel,
        hint,
    }
}

/// 完成頁：圖示 96 → 16 → 標題 → 8 → 檔名 → 4 → 大小 →（8 → 提醒）→ 24 → 兩個按鈕。
/// 有提醒時整塊重新置中。
pub struct DoneLayout {
    pub icon: D2D_RECT_F,
    pub title: D2D_RECT_F,
    pub file: D2D_RECT_F,
    pub size: D2D_RECT_F,
    pub note: Option<D2D_RECT_F>,
    pub again: D2D_RECT_F,
    pub reveal: D2D_RECT_F,
}

/// 一行 13 pt 的字大約 18 DIP 高。
const LINE_H: f32 = 18.0;
/// 提醒的寬度，最多兩行。
const NOTE_W: f32 = W - 96.0;
pub const NOTE_LINES: usize = 2;

/// 這段字在寬 `w` 裡大概要排幾行（估的，最少 1、最多 `max`）。
pub fn est_lines(s: &str, w: f32, max: usize) -> usize {
    ((est_text_w(s) / w).ceil() as usize).clamp(1, max)
}

/// 完成頁提醒要排幾行；沒有提醒是 0。
fn note_lines(note: Option<&str>) -> usize {
    note.map_or(0, |n| est_lines(n, NOTE_W, NOTE_LINES))
}

/// `note_lines` 行提醒（0 就是沒有提醒）的完成頁版面。
pub fn done_layout(note_lines: usize, lang: Lang) -> DoneLayout {
    let note_h = note_lines as f32 * LINE_H;
    let mut total = 96.0 + 16.0 + 26.0 + 8.0 + 20.0 + 4.0 + 20.0 + 24.0 + BTN_H;
    if note_lines > 0 {
        total += 8.0 + note_h;
    }
    let mut y = block_top(total);
    let icon = centered(96.0, y, 96.0);
    y += 96.0 + 16.0;
    let title = centered(W - 64.0, y, 26.0);
    y += 26.0 + 8.0;
    let file = centered(W - 64.0, y, 20.0);
    y += 20.0 + 4.0;
    let size = centered(W - 64.0, y, 20.0);
    y += 20.0;
    let note = (note_lines > 0).then(|| {
        y += 8.0;
        let r = centered(NOTE_W, y, note_h);
        y += note_h;
        r
    });
    y += 24.0;
    let (again, reveal) = button_pair(y, [LABEL_AGAIN.get(lang), LABEL_REVEAL.get(lang)]);
    DoneLayout {
        icon,
        title,
        file,
        size,
        note,
        again,
        reveal,
    }
}

/// 失敗頁：警告圖示 48 → 16 → 標題 → 8 → 訊息 → 24 → 「複製」「返回」。
/// 訊息三行以內時直接排在頁面上（寬 400），超過時放進文字框。
pub struct FailLayout {
    pub icon: D2D_RECT_F,
    pub title: D2D_RECT_F,
    /// 訊息文字的範圍。有文字框時是文字框扣掉內距，超出的部分要裁掉。
    pub msg: D2D_RECT_F,
    /// 文字框的外框。訊息三行以內時沒有。
    pub frame: Option<D2D_RECT_F>,
    pub copy: D2D_RECT_F,
    pub back: D2D_RECT_F,
}

/// 直接排在頁面上的失敗訊息最多幾行。超過時使用文字框。
pub const MSG_LINES: usize = 3;
pub const MSG_W: f32 = 400.0;
/// 文字框最多顯示幾行，超過時捲動。
pub const MSG_BOX_LINES: usize = 6;
/// 文字框的寬度和內距。寬度扣掉左右內距等於 [`MSG_W`]。
const MSG_BOX_W: f32 = 428.0;
const MSG_PAD_X: f32 = 14.0;
const MSG_PAD_Y: f32 = 10.0;

/// 失敗訊息的捲動方式，對應鍵盤的按鍵。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FailScroll {
    Up,
    Down,
    PageUp,
    PageDown,
    Top,
    Bottom,
}

/// 訊息排 `lines` 行的失敗頁版面。
pub fn fail_layout(lines: usize, lang: Lang) -> FailLayout {
    let boxed = lines > MSG_LINES;
    let text_h = lines.min(MSG_BOX_LINES) as f32 * LINE_H;
    let msg_h = if boxed {
        text_h + 2.0 * MSG_PAD_Y
    } else {
        text_h
    };
    let total = 48.0 + 16.0 + 26.0 + 8.0 + msg_h + 24.0 + BTN_H;
    let mut y = block_top(total);
    let icon = centered(48.0, y, 48.0);
    y += 48.0 + 16.0;
    let title = centered(W - 64.0, y, 26.0);
    y += 26.0 + 8.0;
    let (msg, frame) = if boxed {
        let f = centered(MSG_BOX_W, y, msg_h);
        let inner = rect(
            f.left + MSG_PAD_X,
            f.top + MSG_PAD_Y,
            f.right - MSG_PAD_X,
            f.bottom - MSG_PAD_Y,
        );
        (inner, Some(f))
    } else {
        (centered(MSG_W, y, msg_h), None)
    };
    y += msg_h + 24.0;
    // 寬度也算進「已複製」，按鈕的文字更換時位置和寬度才不會改變
    let w = button_width(&[
        texts::COPY.get(lang),
        texts::COPIED.get(lang),
        LABEL_BACK.get(lang),
    ]);
    let (copy, back) = pair_of_width(y, w);
    FailLayout {
        icon,
        title,
        msg,
        frame,
        copy,
        back,
    }
}

/// 這一頁的視窗內容高度。
pub fn page_height(page: Page) -> f32 {
    match page {
        Page::Form => form_height(),
        _ => H,
    }
}

/// 這一頁上所有可以點的東西。完成頁有沒有提醒會影響位置，填資料頁依照分頁有不同的項目，
/// 所以要告訴它。
fn layout_with(
    page: Page,
    note_lines: usize,
    fail_lines: usize,
    tab: FormTab,
    lang: Lang,
) -> Vec<(Hit, D2D_RECT_F)> {
    match page {
        // 清單和面板跟著狀態變，`App::layout` 另外處理
        Page::Empty => welcome::layout(0, false, lang, &UpdateState::Idle),
        Page::Loading => Vec::new(),
        Page::Working => vec![(Hit::BuildCancel, work_layout(lang).cancel)],
        Page::Form => {
            let dy = form_dy();
            let mut v: Vec<(Hit, D2D_RECT_F)> = FormTab::ALL
                .map(Hit::Tab)
                .into_iter()
                .zip(stage_page::segments::<3>(tab_bar_rect()))
                .collect();
            match tab {
                FormTab::App => v.extend([
                    (Hit::Round, switch_row(lang)),
                    (Hit::IconPng, icon_png_rect()),
                    (Hit::IconExe, icon_exe_rect()),
                    (Hit::MainExe, field_box(MAIN_Y)),
                ]),
                FormTab::Stage => v.extend(stage_page::layout()),
                FormTab::Advanced => v.extend([
                    (Hit::PathExe, path_box()),
                    (Hit::Desktop, desktop_row()),
                    (Hit::ScopeMachine, scope_machine_row()),
                    (Hit::ScopeChangeable, scope_changeable_row()),
                ]),
            }
            v.push((Hit::Reset, reset_rect(dy, lang)));
            v.push((Hit::ChangeFolder, change_folder_rect(dy, lang)));
            v.push((Hit::Make, make_rect(dy, lang)));
            v
        }
        Page::Done => {
            let d = done_layout(note_lines, lang);
            vec![(Hit::Again, d.again), (Hit::Reveal, d.reveal)]
        }
        Page::Failed => {
            let f = fail_layout(fail_lines, lang);
            vec![(Hit::CopyError, f.copy), (Hit::Back, f.back)]
        }
    }
}

// ---------- 製作中 → 完成頁的接場動畫 ----------

/// 圖示從製作中的位置滑到完成頁的位置（96 DIP 不縮放）。
const SLIDE_RESPONSE: f32 = 0.4;
const SLIDE_DAMPING: f32 = 1.0;
/// 製作中才有的東西（標題、進度條、小字、提示）淡出多久（秒）。
const WORK_FADE: f32 = 0.15;
/// 完成頁的文字和按鈕從這個時間開始淡入。
const TEXT_DELAY: f32 = WORK_FADE;
const FADE_RESPONSE: f32 = 0.25;
const FADE_DAMPING: f32 = 1.0;
/// 勾等圖示差不多到位才開始。
const CHECK_DELAY: f32 = 0.3;
const CHECK_RESPONSE: f32 = 0.3;
const CHECK_DAMPING: f32 = 0.7;
/// 減少動態時的交叉淡入淡出長度（秒）。
const REDUCED_FADE: f32 = 0.15;
/// 動畫總長（秒）；過了這個時間全部都到位，不再推。
pub const DONE_POP_END: f32 = 0.8;
/// 完成頁的勾：圓直徑，圓心離圖示右下角往內多遠。
const BADGE_D: f32 = 28.0;
const BADGE_INSET: f32 = 6.0;
/// 設定面板淡入淡出多久（秒）。
const PANEL_FADE: f32 = 0.15;
/// 接場動畫在某個時間點的樣子。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DonePop {
    /// 圖示在製作中位置（0）到完成頁位置（1）之間的哪裡
    pub icon_pos: f32,
    /// 製作中才有的東西（標題、進度條、小字、提示）的透明度
    pub work_alpha: f32,
    pub check_scale: f32,
    pub check_alpha: f32,
    /// 完成頁的標題、檔名、大小、提醒、按鈕的透明度
    pub text_alpha: f32,
}

/// 彈簧從 0 追到 1（初速 0）、經過 `t` 秒的位置；跟 `ui::spring::Spring` 同一組參數。
fn spring_0_to_1(t: f32, response: f32, damping: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let w = std::f32::consts::TAU / response;
    if damping >= 1.0 {
        1.0 - (1.0 + w * t) * (-w * t).exp()
    } else {
        let decay = damping * w;
        let wd = w * (1.0 - damping * damping).sqrt();
        1.0 - (-decay * t).exp() * ((wd * t).cos() + decay / wd * (wd * t).sin())
    }
}

/// 動畫開始 `t` 秒後各部分該在哪。`reduced`（系統要求減少動態）時圖示直接在完成頁的位置，
/// 其他東西只做 150 ms 的交叉淡入淡出。
pub fn done_pop(t: f32, reduced: bool) -> DonePop {
    if t >= DONE_POP_END {
        return DonePop {
            icon_pos: 1.0,
            work_alpha: 0.0,
            check_scale: 1.0,
            check_alpha: 1.0,
            text_alpha: 1.0,
        };
    }
    if reduced {
        let a = (t / REDUCED_FADE).clamp(0.0, 1.0);
        return DonePop {
            icon_pos: 1.0,
            work_alpha: 1.0 - a,
            check_scale: 1.0,
            check_alpha: a,
            text_alpha: a,
        };
    }
    DonePop {
        icon_pos: spring_0_to_1(t, SLIDE_RESPONSE, SLIDE_DAMPING),
        work_alpha: (1.0 - t / WORK_FADE).clamp(0.0, 1.0),
        check_scale: spring_0_to_1(t - CHECK_DELAY, CHECK_RESPONSE, CHECK_DAMPING).max(0.0),
        check_alpha: 1.0,
        text_alpha: spring_0_to_1(t - TEXT_DELAY, FADE_RESPONSE, FADE_DAMPING).clamp(0.0, 1.0),
    }
}

/// 兩個矩形之間，`p`（0～1）的位置（圖示從這裡滑到那裡）。
fn lerp_rect(a: D2D_RECT_F, b: D2D_RECT_F, p: f32) -> D2D_RECT_F {
    let f = |x: f32, y: f32| x + (y - x) * p;
    rect(
        f(a.left, b.left),
        f(a.top, b.top),
        f(a.right, b.right),
        f(a.bottom, b.bottom),
    )
}

/// 檔案大小轉成人看的字（1024 進位）。
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64 / 1024.0;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    format!("{v:.1} {}", UNITS[unit])
}

// ---------- 狀態 ----------

/// 要在背景執行的一次更新。
#[derive(Debug)]
pub struct Job {
    pub id: u64,
    pub control: Arc<Control>,
    /// 沒有版本時，背景工作先查詢。
    pub version: Option<String>,
    pub scope: Scope,
}

pub struct App {
    pub dpi: f32,
    pub dark: bool,
    /// 畫面語言
    pub lang: Lang,
    pub page: Page,
    /// 視窗內容區目前的高度（DIP），由視窗更新
    pub view_h: f32,
    /// 填資料頁上面部分的捲動距離
    scroll: Spring,
    /// 拖曳捲動條中：按下的位置距離捲動條頂端多遠
    bar_drag: Option<f32>,
    /// 滑鼠停在捲動條的點擊範圍上
    bar_hover: bool,
    /// 滑鼠最後的位置。離開視窗之後沒有值
    mouse: Option<(f32, f32)>,
    /// 滑鼠停在哪個按鈕上、按下去的是哪個
    pub(crate) hover: Option<Hit>,
    pub(crate) pressed: Option<Hit>,
    /// 已經叫系統在滑鼠離開時通知
    pub tracking: bool,
    /// 紅字訊息；換頁或掃描成功就清掉
    pub error: Option<String>,
    /// 讀取中顯示的名字
    pub loading_name: String,
    /// 正在更換要打包的資料夾
    changing: bool,
    /// 填資料頁目前的分頁
    pub tab: FormTab,
    /// 掃描結果
    pub source: Option<Scan>,
    /// 從設定檔來的才有
    pub config: Option<(PathBuf, BuildConfig)>,
    /// 填資料頁的欄位，掃描成功才有
    pub form: Option<Form>,
    /// 開啟資料夾或設定檔時的 `form`，用來判斷有沒有變更。更換資料夾時不更新。
    baseline: Option<Form>,
    /// 開著的捨棄變更警示。
    pub discard: Option<Discard>,
    /// 警示和它後面遮罩的透明度。關閉之後仍然大於 0 時，警示正在消失。
    discard_alpha: f32,
    /// 哪個打字欄位有焦點（畫藍框用）
    pub focus_field: Option<usize>,
    /// 用鍵盤（Tab）移到哪個自己畫的元件上；只有 Tab 會設，滑鼠點了就清掉，所以有值才畫焦點框
    pub kfocus: Option<Hit>,
    /// 按住開關時圓鈕拉長的程度（0～1）
    lift: Spring,
    /// 最近一次拉長的是哪個開關。放開後 lift 縮回時仍然畫在這個開關上。
    lift_hit: Option<Hit>,
    /// 按住開關之後還要等待幾秒才拉長。沒有在等待時是 `None`。
    lift_wait: Option<f32>,
    /// 「套用圓角」開關的圓鈕位置（0～1）
    knob: Spring,
    /// 「建立桌面捷徑」開關的圓鈕位置（0～1）
    knob_desktop: Spring,
    /// 「供此電腦的所有使用者使用」開關的圓鈕位置（0～1）
    knob_machine: Spring,
    /// 「允許在安裝時變更安裝範圍」開關的圓鈕位置（0～1）
    knob_changeable: Spring,
    last_tick: Option<Instant>,
    preview: Preview,
    /// 每次要重算預覽就加一；舊的結果回來時對不上就丟掉
    preview_gen: u64,
    /// 預覽內容換了就加一，畫圖的人看這個決定要不要重做圖
    pub preview_version: u64,
    /// 安裝畫面的預覽和設定
    pub stage: StageState,
    /// 分頁列的動畫
    pub(crate) tab_toggle: ToggleAnim<3>,
    /// 預覽的「安裝／解除安裝」切換鈕的動畫
    pub(crate) view_toggle: ToggleAnim,
    /// 預覽的「淺色／深色」切換鈕的動畫
    pub(crate) theme_toggle: ToggleAnim,
    /// 製作中這一份的設定和版本（製作中頁的標題用）
    pub pending: Option<(BuildConfig, String)>,
    /// 進度條畫的位置（0～1），追著實際進度走
    bar: Spring,
    /// 已處理和全部的位元組（製作中頁的小字）
    bytes: (u64, u64),
    /// 還有動畫在跑（開關、進度條、關閉提示）；視窗迴圈看這個決定要不要一格一格推
    moving: bool,
    /// 系統要求減少動態：動畫直接到位
    pub(crate) reduced: bool,
    /// 讀取系統是否要求減少動態的函式。正式執行時是 `system_reduced_motion`。
    /// 測試時換成回傳固定值的函式，讓結果不受執行測試的電腦的設定影響。
    pub(crate) read_reduced: fn() -> bool,
    /// 「做完才能關閉」顯示到什麼時候
    hint_until: Option<Instant>,
    /// 「已複製」顯示到什麼時候
    copied_until: Option<Instant>,
    /// 背景做完了，等進度條跑到底再換頁
    finishing: Option<Built>,
    /// 已經要求取消，正在等背景停下來
    cancelling: bool,
    /// 失敗訊息排幾行（DirectWrite 量出）
    fail_lines: usize,
    /// 失敗訊息的文字框捲動了多少
    fail_scroll: f32,
    built: Option<Built>,
    /// 完成頁動畫播了幾秒；沒有值就是沒在播（已經播完或不在完成頁）
    done_t: Option<f32>,
    /// 失敗頁的訊息
    fail: Option<String>,
    /// 歡迎頁的最近使用清單
    pub recent: Vec<RecentItem>,
    /// 清單或圖示換了就加一，畫圖的人看這個決定要不要重做圖
    pub recent_version: u64,
    /// 目前選擇的語言
    pub lang_choice: LangChoice,
    /// 設定面板開著嗎。關閉時立刻是 `false`，面板另外淡出。
    pub settings_open: bool,
    /// 設定面板的透明度
    panel: f32,
    /// 語言或自動檢查更新的設定沒有存成功
    pub save_failed: bool,
    /// 下載頁沒有開啟成功。只用於設定面板，歡迎頁使用 `error`。
    pub open_failed: bool,
    /// 開啟視窗時自動檢查更新
    pub auto_update: bool,
    /// 「自動檢查更新」開關的圓鈕位置（0～1）
    knob_update: Spring,
    /// 檢查更新的狀態
    pub update: UpdateState,
    /// 進行中的檢查要不要顯示「已是最新版本」和失敗
    update_manual: bool,
    /// 開始檢查之前已經找到的新版本。檢查失敗時恢復。
    update_previous: Option<String>,
    /// 目前的 Dew 可以直接安裝更新時的安裝範圍。建立之後設定一次。
    pub can_install: Option<Scope>,
    /// 開著的更新面板。和設定面板不會同時開啟。
    pub update_panel: Option<Panel>,
    /// 已經關閉、正在淡出的更新面板。只用於畫畫。
    leaving: Option<Panel>,
    /// 更新面板內容的透明度
    update_alpha: f32,
    /// 背景變暗和面板外框的透明度
    surface: f32,
    /// 面板外框的大小。0 是設定面板，1 是更新面板。
    morph: Spring,
    /// 設定面板和更新面板之間切換中。減少動態時仍然保留淡入。
    crossfade: bool,
    /// 最近一次更新工作的編號
    job_id: u64,
}

/// 畫一個下拉選單需要的東西。所有下拉選單共用 [`App::draw_dropdown`]。
pub(crate) struct DropdownDraw<'a> {
    pub(crate) hit: Hit,
    /// 框的位置
    pub(crate) bx: D2D_RECT_F,
    /// 框裡的字和字的顏色
    pub(crate) text: &'a str,
    pub(crate) text_color: D2D1_COLOR_F,
    /// 框線的顏色和寬度
    pub(crate) edge: D2D1_COLOR_F,
    pub(crate) edge_width: f32,
    /// 整個下拉選單的透明度
    pub(crate) alpha: f32,
}

/// 畫一個開關需要的東西。五個開關共用 [`App::draw_switch`]。
struct SwitchDraw {
    /// 軌道的位置（寬 40、高 24）
    track: D2D_RECT_F,
    /// 圓鈕的位置（0～1），1 是開著
    on: f32,
    /// 滑鼠是不是停在這個開關上
    hot: bool,
    /// 是不是按住這個開關，而且游標仍在上面
    down: bool,
    /// 圓鈕拉長的程度（0～1）
    stretch: f32,
    /// 這個開關有沒有鍵盤焦點
    focus: bool,
    /// 鍵盤焦點框的範圍
    focus_rect: D2D_RECT_F,
    /// 整個開關的透明度
    alpha: f32,
}

impl App {
    pub fn new(dpi: f32, dark: bool, lang: Lang) -> Self {
        Self {
            dpi,
            dark,
            lang,
            page: Page::Empty,
            view_h: H,
            scroll: Spring::new(0.0, 0.2, 1.0),
            bar_drag: None,
            bar_hover: false,
            mouse: None,
            hover: None,
            pressed: None,
            tracking: false,
            error: None,
            loading_name: String::new(),
            changing: false,
            tab: FormTab::App,
            source: None,
            config: None,
            form: None,
            focus_field: None,
            kfocus: None,
            lift: Spring::new(0.0, 0.15, 1.0),
            lift_hit: None,
            lift_wait: None,
            knob: Spring::new(0.0, 0.25, 1.0),
            knob_desktop: Spring::new(0.0, 0.25, 1.0),
            knob_machine: Spring::new(0.0, 0.25, 1.0),
            knob_changeable: Spring::new(1.0, 0.25, 1.0),
            last_tick: None,
            preview: Preview::Pending,
            preview_gen: 0,
            preview_version: 0,
            stage: StageState::default(),
            tab_toggle: ToggleAnim::new(0),
            view_toggle: ToggleAnim::new(0),
            theme_toggle: ToggleAnim::new(0),
            pending: None,
            bar: Spring::new(0.0, 0.3, 1.0),
            bytes: (0, 0),
            moving: false,
            reduced: false,
            read_reduced: system_reduced_motion,
            hint_until: None,
            copied_until: None,
            finishing: None,
            cancelling: false,
            fail_lines: 1,
            fail_scroll: 0.0,
            built: None,
            done_t: None,
            fail: None,
            recent: Vec::new(),
            recent_version: 0,
            lang_choice: LangChoice::System,
            settings_open: false,
            panel: 0.0,
            baseline: None,
            discard: None,
            discard_alpha: 0.0,
            save_failed: false,
            open_failed: false,
            auto_update: false,
            knob_update: Spring::new(0.0, 0.25, 1.0),
            update: UpdateState::Idle,
            update_manual: false,
            update_previous: None,
            can_install: None,
            update_panel: None,
            leaving: None,
            update_alpha: 0.0,
            surface: 0.0,
            morph: Spring::new(0.0, 0.3, 1.0),
            crossfade: false,
            job_id: 0,
        }
    }

    /// 可不可以接新的拖放或選資料夾（只有歡迎頁和填資料頁收，設定面板開著時不收）。
    pub fn accepts_input(&self) -> bool {
        matches!(self.page, Page::Empty | Page::Form)
            && self.discard.is_none()
            && !self.settings_open
            && self.update_panel.is_none()
    }

    /// 這個按鈕現在能不能按。
    pub fn enabled(&self, hit: Hit) -> bool {
        match hit {
            // 選擇的圖片還沒有確認可以使用時，表單仍然是舊的設定，所以不能製作
            Hit::Make => {
                self.form.as_ref().is_some_and(Form::can_make) && self.stage.pick.is_none()
            }
            Hit::StageDark | Hit::StageUninstall | Hit::StageAspect => self.stage_has_background(),
            Hit::IconExe => self
                .form
                .as_ref()
                .is_some_and(|f| f.icon != IconSource::FromMainExe),
            Hit::MainExe => self.source.as_ref().is_some_and(|s| !s.exes.is_empty()),
            // 有舊值時也能按，使用者才能清除不存在的檔案
            Hit::PathExe => {
                self.source.as_ref().is_some_and(|s| !s.exes.is_empty())
                    || self.form.as_ref().is_some_and(|f| f.path_exe().is_some())
            }
            Hit::Recent(i) => i < self.recent.len(),
            Hit::CheckUpdate => self.update != UpdateState::Checking,
            Hit::Download => matches!(self.update, UpdateState::Newer(_)),
            Hit::UpdateNow => {
                self.can_install.is_some() && matches!(self.update, UpdateState::Newer(_))
            }
            Hit::DiscardCancel | Hit::Discard => self.discard.is_some(),
            Hit::BuildCancel => {
                self.page == Page::Working && !self.cancelling && self.finishing.is_none()
            }
            Hit::UpdateCancel | Hit::UpdateClose | Hit::UpdateRetry | Hit::UpdatePage => self
                .update_panel
                .as_ref()
                .is_some_and(|p| p.layout(self.lang).iter().any(|(h, _)| *h == hit)),
            _ => true,
        }
    }

    /// 現在可以點的東西和位置。警示開著時只有它的兩個按鈕，消失期間沒有可以點的東西。
    pub fn layout(&self) -> Vec<(Hit, D2D_RECT_F)> {
        if self.discard.is_some() {
            return discard::layout(self.view_h, self.lang).buttons().to_vec();
        }
        if self.discard_shown() {
            return Vec::new();
        }
        self.page_layout()
    }

    /// 這一頁的東西和位置（完成頁有沒有提醒會影響位置）。畫畫時使用，不受警示影響。
    fn page_layout(&self) -> Vec<(Hit, D2D_RECT_F)> {
        if let Some(panel) = &self.update_panel {
            return panel.layout(self.lang);
        }
        if self.page == Page::Empty {
            let mut v = welcome::layout(
                self.recent.len(),
                self.settings_open,
                self.lang,
                &self.update,
            );
            // 可以直接安裝更新時，設定面板的「開啟下載頁」換成「更新」
            if self.settings_open && self.can_install.is_some() {
                for item in v.iter_mut().filter(|(h, _)| *h == Hit::Download) {
                    *item = (Hit::UpdateNow, welcome::update_now_rect(self.lang));
                }
            }
            return v;
        }
        let (note, msg) = self.text_lines();
        let mut v = layout_with(self.page, note, msg, self.tab, self.lang);
        if self.page == Page::Form {
            let scroll = self.scroll_x();
            let footer = self.footer_dy() - form_dy();
            for (hit, r) in &mut v {
                let dy = if is_footer(*hit) { footer } else { -scroll };
                r.top += dy;
                r.bottom += dy;
            }
        }
        v
    }

    // ---------- 捲動 ----------

    /// 版面使用的視窗高度。視窗比內容高的時候使用內容高度。
    fn shown_h(&self) -> f32 {
        self.view_h.min(form_height())
    }

    /// 視窗比填資料頁的內容矮，上面的部分可以捲動。
    fn scrollable(&self) -> bool {
        self.page == Page::Form && self.view_h < form_height()
    }

    /// 填資料頁底部區域要往下移多少。
    fn footer_dy(&self) -> f32 {
        if self.scrollable() {
            self.scroll_area_h() + SCROLL_FOOTER_H / 2.0 - BUTTON_CENTER
        } else {
            self.shown_h() - H
        }
    }

    /// 紅字的位置。不能捲動時視窗高度固定，所以沒有多出的間隔。
    fn error_rect(&self) -> D2D_RECT_F {
        let gap = if self.scrollable() { ERROR_GAP } else { 0.0 };
        form_error_rect(self.footer_dy() + gap)
    }

    /// 捲動區的高度，也就是底部區域的頂端。
    pub fn scroll_area_h(&self) -> f32 {
        if !self.scrollable() {
            return self.shown_h() - FOOTER_H;
        }
        let error = if self.form_error().is_some() {
            ERROR_ROW
        } else {
            0.0
        };
        // 對齊實體像素，Direct2D 的裁切和輸入框的裁切才會在同一條線上
        let h = self.view_h - SCROLL_FOOTER_H - error;
        (h * self.dpi / 96.0).floor() * 96.0 / self.dpi
    }

    fn max_scroll(&self) -> f32 {
        if self.scrollable() {
            (form_height() - FOOTER_H - self.scroll_area_h()).max(0.0)
        } else {
            0.0
        }
    }

    /// 捲動中。這段期間輸入框的文字用擷取的圖片畫。拖曳捲動條是直接操作，所以減少動態時
    /// 也使用圖片。減少動態時滾輪直接到位，不會進入這個狀態。
    pub fn scrolling(&self) -> bool {
        self.page == Page::Form
            && (self.bar_drag.is_some()
                || self.scroll.x != self.scroll.target
                || self.scroll.v != 0.0)
    }

    /// 警示開著或正在消失。
    fn discard_shown(&self) -> bool {
        self.discard.is_some() || self.discard_alpha > 0.0
    }

    /// 系統的輸入框要不要換成擷取的圖片。系統的輸入框永遠顯示在自己畫的內容上方，所以
    /// 捲動中和警示顯示時都要換掉。
    pub fn edits_imaged(&self) -> bool {
        self.scrolling() || self.discard_shown()
    }

    /// 捲動中按下滑鼠時直接停在目前的位置。按在捲動條上時不處理。回傳有沒有停下來。
    pub fn halt_scroll(&mut self, x: f32, y: f32) -> bool {
        if !self.scrolling() || self.on_bar(x, y) {
            return false;
        }
        let at = self.scroll_x();
        self.scroll.x = at;
        self.scroll.target = at;
        self.scroll.v = 0.0;
        true
    }

    /// 這一頁顯示的系統輸入框和它們未捲動時的位置。
    pub fn edit_boxes(&self) -> [Option<D2D_RECT_F>; EDITS] {
        std::array::from_fn(|i| {
            let shown = self.page == Page::Form
                && match self.tab {
                    FormTab::App => i < FIELDS.len(),
                    FormTab::Stage => false,
                    FormTab::Advanced => i >= FIELDS.len(),
                };
            shown.then(|| match i {
                i if i < FIELDS.len() => edit_rect(i),
                i if i == FIELDS.len() => adv_edit_rect(),
                _ => file_types_edit_rect(),
            })
        })
    }

    /// 視窗座標的這一點在哪個輸入框上。
    pub fn edit_at(&self, x: f32, y: f32) -> Option<usize> {
        if y >= self.scroll_area_h() {
            return None;
        }
        let at = y + self.scroll_x();
        self.edit_boxes()
            .iter()
            .position(|r| r.as_ref().is_some_and(|r| inside(r, x, at)))
    }

    /// 目前的捲動距離，對齊實體像素。繪圖、點擊和輸入框的位置都使用這個值。
    pub fn scroll_x(&self) -> f32 {
        let x = self.scroll.x.clamp(0.0, self.max_scroll());
        (x * self.dpi / 96.0).round() * 96.0 / self.dpi
    }

    /// 視窗內容區的高度改變了（實體像素）。和完整內容的高度只差在換算的進位時，
    /// 使用完整內容的高度，版面才不會偏移半個像素。
    pub fn set_client_height(&mut self, px: i32) {
        let full = page_height(self.page);
        self.view_h = if (full * self.dpi / 96.0).round() as i32 == px {
            full
        } else {
            px as f32 * 96.0 / self.dpi
        };
        self.clamp_scroll();
    }

    /// 可捲動的範圍改變之後，位置直接限制在新的範圍。其他頁保留位置。
    pub fn clamp_scroll(&mut self) {
        if self.page == Page::Form {
            let max = self.max_scroll();
            self.scroll.x = self.scroll.x.clamp(0.0, max);
            self.scroll.target = self.scroll.target.clamp(0.0, max);
        }
    }

    fn scroll_to(&mut self, target: f32) {
        let target = target.clamp(0.0, self.max_scroll());
        if target == self.scroll.target {
            return;
        }
        self.scroll.target = target;
        self.kick();
        if self.reduced {
            self.jump_scroll();
        }
    }

    /// 捲動直接到目標位置。
    fn jump_scroll(&mut self) {
        let before = self.scroll_x();
        self.scroll.settle();
        if self.scroll_x() != before {
            self.rehover();
        }
    }

    /// 內容在滑鼠底下移動了，用最後的位置重新判斷反白。拖曳捲動條和按住按鈕時不判斷。
    fn rehover(&mut self) {
        if self.bar_drag.is_some() || self.pressed.is_some() {
            return;
        }
        if let Some((x, y)) = self.mouse {
            self.bar_hover = self.on_bar(x, y);
            self.hover = self.hit(x, y);
        }
    }

    /// Page Up、Page Down 移動的距離。
    fn page_step(&self) -> f32 {
        (self.scroll_area_h() - PAGE_OVERLAP).max(0.0)
    }

    /// 滑鼠滾輪。`notch` 是滾一格的距離，不超過一頁。回傳有沒有處理。
    pub fn wheel(&mut self, delta: f32, notch: f32) -> bool {
        if self.page == Page::Failed {
            let notch = notch.min((MSG_BOX_LINES - 1) as f32 * LINE_H);
            return self.fail_scroll_to(self.fail_scroll - delta / 120.0 * notch);
        }
        if self.discard_shown()
            || self.max_scroll() <= 0.0
            || self.pressed.is_some()
            || self.bar_drag.is_some()
        {
            return false;
        }
        let notch = notch.min(self.page_step());
        self.scroll_to(self.scroll.target - delta / 120.0 * notch);
        true
    }

    /// Page Up、Page Down。回傳有沒有處理。
    pub fn page_scroll(&mut self, up: bool) -> bool {
        if self.discard_shown() || self.max_scroll() <= 0.0 {
            return false;
        }
        let step = self.page_step();
        let step = if up { -step } else { step };
        self.scroll_to(self.scroll.target + step);
        true
    }

    /// 讓捲動區裡的項目完整可見。底部的項目不捲動。
    pub fn reveal_stop(&mut self, stop: Stop) {
        if self.max_scroll() <= 0.0 {
            return;
        }
        let mut r = match stop {
            Stop::Edit(i) if i < FIELDS.len() => field_box(FIELDS[i].1),
            Stop::Edit(i) if i == FIELDS.len() => adv_box(adv_label_y()),
            Stop::Edit(_) => file_types_box(),
            Stop::Btn(hit) if is_footer(hit) => return,
            Stop::Btn(hit) => {
                let items = layout_with(Page::Form, 0, 0, self.tab, self.lang);
                let Some((_, r)) = items.into_iter().find(|(h, _)| *h == hit) else {
                    return;
                };
                r
            }
        };
        // 有標籤的欄位要連標籤一起看得到，標籤在框上方
        if matches!(
            stop,
            Stop::Edit(_)
                | Stop::Btn(
                    Hit::MainExe
                        | Hit::PathExe
                        | Hit::StageBackground
                        | Hit::StageDark
                        | Hit::StageUninstall
                        | Hit::StageAspect
                        | Hit::StageArrow
                )
        ) {
            r.top -= LABEL_H;
        }
        let area = self.scroll_area_h();
        let at = self.scroll.target;
        if r.top < at {
            self.scroll_to(r.top - REVEAL_MARGIN);
        } else if r.bottom > at + area {
            self.scroll_to(r.bottom + REVEAL_MARGIN - area);
        }
    }

    /// 和 [`App::reveal_stop`] 相同，但是不使用動畫。開啟系統選單之前使用。
    pub fn reveal_now(&mut self, stop: Stop) {
        self.reveal_stop(stop);
        self.jump_scroll();
    }

    /// 捲動條的頂端和長度。內容放得下時沒有。
    fn bar_thumb(&self) -> Option<(f32, f32)> {
        let max = self.max_scroll();
        if max <= 0.0 {
            return None;
        }
        let area = self.scroll_area_h();
        let track = area - 8.0;
        let len = track * area / (area + max);
        let top = 4.0 + (track - len) * (self.scroll_x() / max).clamp(0.0, 1.0);
        Some((top, len))
    }

    fn on_bar(&self, x: f32, y: f32) -> bool {
        !self.discard_shown()
            && self.max_scroll() > 0.0
            && (W - BAR_HIT_W..W).contains(&x)
            && (0.0..self.scroll_area_h()).contains(&y)
    }

    /// 拖曳中：依照滑鼠的位置直接改變捲動距離。
    fn drag_bar(&mut self, y: f32) {
        let (Some(grab), Some((_, len))) = (self.bar_drag, self.bar_thumb()) else {
            return;
        };
        let max = self.max_scroll();
        let room = self.scroll_area_h() - 8.0 - len;
        if room > 0.0 {
            let x = ((y - grab - 4.0) / room * max).clamp(0.0, max);
            self.scroll.x = x;
            self.scroll.v = 0.0;
            self.scroll.target = x;
        }
    }

    pub fn dragging_bar(&self) -> bool {
        self.bar_drag.is_some()
    }

    /// 完成頁提醒、失敗頁訊息各排幾行（版面和畫畫都用這個）。
    fn text_lines(&self) -> (usize, usize) {
        let note = self.built.as_ref().and_then(|b| b.note.as_deref());
        (note_lines(note), self.fail_lines)
    }

    // ---------- 失敗頁的訊息 ----------

    /// 量出失敗訊息實際排幾行。收到失敗的結果和換語言之後各呼叫一次。
    pub fn measure_fail(&mut self, fonts: &Fonts) {
        if let Some(m) = &self.fail {
            self.fail_lines = fonts.line_count(m, &fonts.msg_box, MSG_W);
            self.fail_scroll = self.fail_scroll.min(self.fail_max_scroll());
        }
    }

    /// 失敗訊息可以捲動的距離。不需要捲動時是 0。
    fn fail_max_scroll(&self) -> f32 {
        if self.page != Page::Failed {
            return 0.0;
        }
        self.fail_lines.saturating_sub(MSG_BOX_LINES) as f32 * LINE_H
    }

    /// 把訊息捲到 `at`，限制在範圍內。不需要捲動或警示開著時不做任何事，傳回假。
    fn fail_scroll_to(&mut self, at: f32) -> bool {
        let max = self.fail_max_scroll();
        if max <= 0.0 || self.discard_shown() {
            return false;
        }
        self.fail_scroll = at.clamp(0.0, max);
        true
    }

    /// 失敗頁的方向鍵、Page Up、Page Down、Home、End。傳回有沒有處理。
    pub fn scroll_fail(&mut self, how: FailScroll) -> bool {
        // 換頁時保留一行，讀的人才接得上
        let page = (MSG_BOX_LINES - 1) as f32 * LINE_H;
        let at = self.fail_scroll;
        self.fail_scroll_to(match how {
            FailScroll::Up => at - LINE_H,
            FailScroll::Down => at + LINE_H,
            FailScroll::PageUp => at - page,
            FailScroll::PageDown => at + page,
            FailScroll::Top => 0.0,
            FailScroll::Bottom => f32::MAX,
        })
    }

    /// 內容已經放進剪貼簿，「複製」按鈕的文字改成「已複製」兩秒。
    pub fn copied(&mut self) {
        if self.page == Page::Failed {
            self.copied_until = Some(Instant::now() + std::time::Duration::from_secs(2));
            self.kick();
        }
    }

    /// 「複製」放進剪貼簿的內容：標題和完整的訊息。不在失敗頁時是 `None`。
    pub fn copy_text(&self) -> Option<String> {
        if self.page != Page::Failed {
            return None;
        }
        let msg = self.fail.as_deref()?.replace("\r\n", "\n");
        Some(format!(
            "{}\r\n{}",
            texts::FAIL_TITLE.get(self.lang),
            msg.replace('\n', "\r\n")
        ))
    }

    /// Tab 會依序走過的東西（Shift+Tab 反過來）。灰掉的不走。
    pub fn tab_stops(&self) -> Vec<Stop> {
        let btns = |hits: &[Hit]| {
            hits.iter()
                .filter(|h| self.enabled(**h))
                .map(|h| Stop::Btn(*h))
                .collect::<Vec<_>>()
        };
        if self.discard.is_some() {
            return btns(&[Hit::DiscardCancel, Hit::Discard]);
        }
        if let Some(panel) = &self.update_panel {
            return panel
                .layout(self.lang)
                .into_iter()
                .map(|(h, _)| Stop::Btn(h))
                .collect();
        }
        match self.page {
            Page::Empty if self.settings_open => btns(&[
                Hit::Language,
                Hit::AutoUpdate,
                self.update_action(),
                Hit::Done,
            ]),
            Page::Empty => {
                let mut v = btns(&[
                    Hit::PickFolder,
                    Hit::PickConfig,
                    Hit::Download,
                    Hit::Settings,
                ]);
                let rows = self.recent.len().min(welcome::MAX_ROWS);
                v.extend((0..rows).map(|i| Stop::Btn(Hit::Recent(i))));
                v
            }
            Page::Form => {
                let mut v = btns(&[Hit::Tab(self.tab)]);
                match self.tab {
                    FormTab::App => {
                        v.extend((0..FIELDS.len()).map(Stop::Edit));
                        v.extend(btns(&[
                            Hit::MainExe,
                            Hit::Round,
                            Hit::IconPng,
                            Hit::IconExe,
                        ]));
                    }
                    FormTab::Stage => v.extend(btns(&[
                        Hit::StageBackground,
                        Hit::StageDark,
                        Hit::StageUninstall,
                        Hit::StageAspect,
                        Hit::StageArrow,
                        Hit::StageInstallView,
                        Hit::StageUninstallView,
                        Hit::StageLightView,
                        Hit::StageDarkView,
                    ])),
                    FormTab::Advanced => {
                        v.push(Stop::Edit(FIELDS.len()));
                        v.extend(btns(&[Hit::PathExe]));
                        v.push(Stop::Edit(FIELDS.len() + 1));
                        v.extend(btns(&[
                            Hit::Desktop,
                            Hit::ScopeMachine,
                            Hit::ScopeChangeable,
                        ]));
                    }
                }
                v.extend(btns(&[Hit::Reset, Hit::ChangeFolder, Hit::Make]));
                v
            }
            Page::Done => btns(&[Hit::Again, Hit::Reveal]),
            Page::Failed => btns(&[Hit::CopyError, Hit::Back]),
            Page::Working => btns(&[Hit::BuildCancel]),
            Page::Loading => Vec::new(),
        }
    }

    /// Tab（`back` 是 Shift+Tab）要移到哪裡。`cur` 是現在的焦點。
    pub fn next_stop(&self, cur: Option<Stop>, back: bool) -> Option<Stop> {
        let stops = self.tab_stops();
        let n = stops.len();
        if n == 0 {
            return None;
        }
        // 「檢查更新」在檢查中停用，焦點仍然在它上面。從這裡按 Tab 要接著走前後的項目。
        if self.settings_open
            && cur == Some(Stop::Btn(Hit::CheckUpdate))
            && !self.enabled(Hit::CheckUpdate)
        {
            let hit = if back { Hit::AutoUpdate } else { Hit::Done };
            return Some(Stop::Btn(hit));
        }
        // 按下「使用主程式圖示」之後它會停用，焦點仍然在它上面
        if self.page == Page::Form
            && cur == Some(Stop::Btn(Hit::IconExe))
            && !self.enabled(Hit::IconExe)
        {
            let hit = if back { Hit::IconPng } else { Hit::Reset };
            return Some(Stop::Btn(hit));
        }
        let next = match stops.iter().position(|s| Some(*s) == cur) {
            Some(i) if back => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None if back => n - 1,
            None => 0,
        };
        Some(stops[next])
    }

    /// 上、下方向鍵在最近使用清單中移動，到頭尾就停住。回傳有沒有處理。
    pub fn arrow(&mut self, up: bool) -> bool {
        let rows = self.recent.len().min(welcome::MAX_ROWS);
        let Some(Hit::Recent(i)) = self.kfocus else {
            return false;
        };
        if self.page != Page::Empty
            || self.settings_open
            || self.update_panel.is_some()
            || rows == 0
        {
            return false;
        }
        let next = if up { i.saturating_sub(1) } else { i + 1 };
        self.kfocus = Some(Hit::Recent(next.min(rows - 1)));
        true
    }

    // ---------- 分頁 ----------

    /// 切換填資料頁的分頁。`by_keyboard` 決定切換之後有沒有焦點框。不在填資料頁或已經是這個
    /// 分頁時不處理。
    pub fn set_tab(&mut self, tab: FormTab, by_keyboard: bool) {
        if self.page != Page::Form || self.discard.is_some() || self.tab == tab {
            return;
        }
        self.tab = tab;
        self.clear_pointer();
        self.focus_field = None;
        self.kfocus = by_keyboard.then_some(Hit::Tab(tab));
        self.scroll = Spring::new(0.0, 0.2, 1.0);
        // 剛才的選擇沒有套用，表單的設定仍然可以使用
        self.stage.error = None;
        self.sync_toggles();
    }

    /// 焦點在分頁列時的左右方向鍵，到頭尾就停住。回傳有沒有處理。
    pub fn arrow_tab(&mut self, left: bool) -> bool {
        if self.page != Page::Form || !matches!(self.kfocus, Some(Hit::Tab(_))) {
            return false;
        }
        self.set_tab(self.tab.beside(left, false), true);
        true
    }

    /// Ctrl+Tab 和 Ctrl+Shift+Tab（`back`），到頭尾時循環。回傳有沒有處理。
    pub fn cycle_tab(&mut self, back: bool) -> bool {
        if self.page != Page::Form || self.discard.is_some() {
            return false;
        }
        self.set_tab(self.tab.beside(back, true), true);
        true
    }

    /// 主程式不在資料夾裡時，傳回主程式的檔名。資料夾中沒有任何執行檔時無法重新選擇，
    /// 所以不算。
    fn main_missing(&self) -> Option<&str> {
        let form = self.form.as_ref()?;
        let has_exe = self.source.as_ref().is_some_and(|s| !s.exes.is_empty());
        if form.main.is_empty() || form.main_ok || !has_exe {
            return None;
        }
        // 主程式是用 `/` 分隔的相對路徑
        Some(form.main.rsplit('/').next().unwrap_or(&form.main))
    }

    /// 這個分頁中有沒有錯誤。有錯誤時分頁的文字使用紅色。
    fn tab_has_error(&self, tab: FormTab) -> bool {
        let Some(form) = &self.form else {
            return false;
        };
        match tab {
            FormTab::App => form.id_error().is_some() || self.main_missing().is_some(),
            FormTab::Stage => self.stage.broken.is_some(),
            FormTab::Advanced => {
                form.conflict_error().is_some()
                    || form.path_error().is_some()
                    || form.file_types_error().is_some()
            }
        }
    }

    // ---------- 歡迎頁 ----------

    /// 換掉最近使用清單。路徑相同的項目沿用已經讀到的圖示，畫面不會閃。
    pub fn set_recent(&mut self, list: Vec<Recent>) {
        let old = std::mem::take(&mut self.recent);
        self.recent = list
            .into_iter()
            .map(|r| RecentItem {
                icon: old
                    .iter()
                    .find(|o| o.path == r.path)
                    .and_then(|o| o.icon.clone()),
                path: r.path,
                name: r.name,
            })
            .collect();
        self.recent_changed();
    }

    /// 把一個項目從清單移除。
    pub fn forget_recent(&mut self, path: &Path) {
        self.recent.retain(|r| r.path != path);
        self.recent_changed();
    }

    fn recent_changed(&mut self) {
        self.recent_version += 1;
        // 滑鼠下面的列可能換了一個項目
        self.hover = None;
        self.pressed = None;
        if let Some(Hit::Recent(i)) = self.kfocus
            && i >= self.recent.len()
        {
            self.kfocus = None;
        }
    }

    /// 背景讀好了一個設定檔的圖示。已經不在清單裡的就丟掉。
    pub fn set_recent_icon(&mut self, path: &Path, icon: Option<Vec<u8>>) {
        if let Some(item) = self.recent.iter_mut().find(|r| r.path == path) {
            item.icon = icon;
            self.recent_version += 1;
        }
    }

    pub fn open_settings(&mut self) {
        if self.page != Page::Empty || self.update_panel.is_some() {
            return;
        }
        // 畫面上沒有面板時，外框直接使用設定面板的大小
        if self.surface <= 0.0 {
            self.morph = Spring::new(0.0, 0.3, 1.0);
        }
        self.morph.target = 0.0;
        self.leaving = None;
        self.settings_open = true;
        self.save_failed = false;
        self.open_failed = false;
        // 上一次的檢查結果不保留，進行中和已經找到的新版本不受影響
        if matches!(self.update, UpdateState::Latest | UpdateState::Failed) {
            self.update = UpdateState::Idle;
        }
        self.hover = None;
        self.pressed = None;
        // 用鍵盤打開的，焦點移進面板
        self.kfocus = self.kfocus.map(|_| Hit::Language);
        self.kick_panel();
    }

    /// 關閉設定面板。用鍵盤操作時焦點回到「設定」。
    pub fn close_settings(&mut self, by_keyboard: bool) {
        if !self.settings_open {
            return;
        }
        self.settings_open = false;
        self.hover = None;
        self.pressed = None;
        self.kfocus = (by_keyboard || self.kfocus.is_some()).then_some(Hit::Settings);
        self.kick_panel();
    }

    fn kick_panel(&mut self) {
        self.kick();
        self.crossfade = false;
        if self.reduced {
            self.panel = if self.settings_open { 1.0 } else { 0.0 };
            self.surface = if self.settings_open || self.update_panel.is_some() {
                1.0
            } else {
                0.0
            };
            self.morph.settle();
        }
    }

    /// 換介面語言。舊的錯誤訊息是舊的語言，清掉。
    pub fn set_language(&mut self, choice: LangChoice) {
        self.lang_choice = choice;
        self.lang = choice.lang();
        self.error = None;
        self.save_failed = false;
        self.open_failed = false;
    }

    // ---------- 檢查更新 ----------

    /// 套用設定檔裡的自動檢查開關，圓鈕直接到位。
    pub fn init_auto_update(&mut self, on: bool) {
        self.auto_update = on;
        self.knob_update = Spring::new(if on { 1.0 } else { 0.0 }, 0.25, 1.0);
    }

    /// 切換自動檢查開關，圓鈕開始動。儲存設定由 `window.rs` 處理。
    pub fn set_auto_update(&mut self, on: bool) {
        self.auto_update = on;
        self.knob_update.target = if on { 1.0 } else { 0.0 };
        self.kick();
        if self.reduced {
            self.knob_update.settle();
        }
    }

    /// 開始檢查更新。傳回要不要真的去查詢；已經在查詢時不重複查。
    pub fn begin_update_check(&mut self, manual: bool) -> bool {
        if self.update == UpdateState::Checking {
            self.update_manual |= manual;
            return false;
        }
        self.update_previous = match std::mem::replace(&mut self.update, UpdateState::Checking) {
            UpdateState::Newer(v) => Some(v),
            _ => None,
        };
        self.update_manual = manual;
        self.move_focus(Hit::Download, Hit::CheckUpdate);
        self.move_focus(Hit::UpdateNow, Hit::CheckUpdate);
        true
    }

    /// 查詢做完了。沒有在查詢時忽略。
    pub fn finish_update_check(&mut self, result: std::result::Result<Checked, CheckError>) {
        if self.update != UpdateState::Checking {
            return;
        }
        let previous = self.update_previous.take();
        self.update = match result {
            Ok(Checked::Newer(v)) => UpdateState::Newer(v),
            Ok(Checked::Latest) if self.update_manual => UpdateState::Latest,
            Ok(Checked::Latest) => UpdateState::Idle,
            Err(_) => match previous {
                Some(v) => UpdateState::Newer(v),
                None if self.update_manual => UpdateState::Failed,
                None => UpdateState::Idle,
            },
        };
        if matches!(self.update, UpdateState::Newer(_)) {
            self.move_focus(Hit::CheckUpdate, self.update_action());
        }
    }

    /// 設定面板中檢查結果旁邊的按鈕。
    fn update_action(&self) -> Hit {
        match self.update {
            UpdateState::Newer(_) if self.can_install.is_some() => Hit::UpdateNow,
            UpdateState::Newer(_) => Hit::Download,
            _ => Hit::CheckUpdate,
        }
    }

    /// 設定面板的按鈕換成另一個時，鍵盤焦點跟著移過去。面板關閉時不處理，
    /// 因為歡迎頁的新版本也使用 `Hit::Download`。
    fn move_focus(&mut self, from: Hit, to: Hit) {
        if self.settings_open && self.kfocus == Some(from) {
            self.kfocus = Some(to);
        }
    }

    /// 下載頁開啟失敗。設定面板開著時顯示在面板裡，否則顯示在歡迎頁。
    pub fn open_download_failed(&mut self) {
        if self.settings_open {
            self.open_failed = true;
            self.save_failed = false;
        } else {
            self.reject(texts::UPDATE_OPEN_FAILED.get(self.lang));
        }
    }

    // ---------- 更新面板 ----------

    /// 歡迎頁的新版本在可以直接安裝時開啟設定面板。用鍵盤操作時焦點放在「更新」。
    pub fn open_settings_for_update(&mut self) {
        let keyboard = self.kfocus.is_some();
        self.open_settings();
        if keyboard && self.settings_open {
            self.kfocus = Some(self.update_action());
        }
    }

    /// 按下「更新」或「再試一次」。`scope` 是按下時重新檢查的結果，`None` 顯示安裝失敗。
    /// 傳回要在背景執行的工作。
    pub fn start_update(&mut self, scope: Option<Scope>) -> Option<Job> {
        let version = match (&self.update_panel, &self.update) {
            (Some(panel), _) if matches!(panel.state, State::Failed(_)) => panel.version.clone(),
            (None, UpdateState::Newer(v)) if self.settings_open => Some(v.clone()),
            _ => return None,
        };
        self.job_id += 1;
        let mut panel = Panel::new(version.clone());
        let job = match scope {
            Some(scope) => {
                let control = Arc::new(Control::default());
                panel.job = Some((self.job_id, control.clone()));
                Some(Job {
                    id: self.job_id,
                    control,
                    version,
                    scope,
                })
            }
            None => {
                panel.state = State::Failed(Failure::Install);
                None
            }
        };
        let from_settings = self.update_panel.is_none();
        self.update_panel = Some(panel);
        if from_settings {
            self.settings_open = false;
            self.panel = 0.0;
            self.update_alpha = 0.0;
            self.morph.target = 1.0;
            self.crossfade = true;
        }
        self.hover = None;
        self.pressed = None;
        self.kfocus = self.kfocus.and_then(|_| self.first_update_button());
        self.kick();
        if self.reduced {
            self.morph.settle();
        }
        job
    }

    /// 更新面板目前的主要按鈕，沒有時是第一個按鈕。
    fn first_update_button(&self) -> Option<Hit> {
        self.primary().or_else(|| {
            let panel = self.update_panel.as_ref()?;
            panel.layout(self.lang).first().map(|(h, _)| *h)
        })
    }

    /// 開啟視窗時顯示更新程式傳回的結果，沒有淡入。
    pub fn show_result(&mut self, outcome: Outcome) {
        let mut panel = Panel::new(None);
        panel.state = match Failure::from_outcome(outcome) {
            Some(failure) => State::Failed(failure),
            None => State::Done,
        };
        self.show_panel(panel);
    }

    /// 給截圖用：下載到 60% 的面板。不連線，也沒有背景工作。
    #[cfg(update_test)]
    pub fn show_downloading(&mut self) {
        const TOTAL: u64 = 3 * 1024 * 1024;
        let mut panel = Panel::new(None);
        panel.progress(TOTAL * 6 / 10, TOTAL);
        panel.bar.settle();
        self.show_panel(panel);
    }

    fn show_panel(&mut self, panel: Panel) {
        self.update_panel = Some(panel);
        self.update_alpha = 1.0;
        self.surface = 1.0;
        self.morph = Spring::new(1.0, 0.3, 1.0);
    }

    /// 取消下載，回到設定面板。已經開始啟動更新程式時不處理。
    pub fn cancel_update(&mut self, by_keyboard: bool) {
        let Some(panel) = &self.update_panel else {
            return;
        };
        if !matches!(panel.state, State::Preparing | State::Downloading) {
            return;
        }
        if let Some((_, control)) = &panel.job
            && !control.cancel()
        {
            return;
        }
        self.back_to_settings(by_keyboard);
    }

    /// 更新面板換成設定面板。更新面板的內容立即消失，設定面板的內容淡入。
    fn back_to_settings(&mut self, by_keyboard: bool) {
        let keyboard = by_keyboard || self.kfocus.is_some();
        self.update_panel = None;
        self.settings_open = true;
        self.panel = 0.0;
        self.save_failed = false;
        self.open_failed = false;
        self.hover = None;
        self.pressed = None;
        self.kfocus = keyboard.then(|| self.update_action());
        self.morph.target = 0.0;
        self.crossfade = true;
        self.kick();
        if self.reduced {
            self.morph.settle();
        }
    }

    /// 失敗和完成的面板按下「關閉」或「完成」，回到歡迎頁。
    pub fn close_update(&mut self, by_keyboard: bool) {
        let closable = self
            .update_panel
            .as_ref()
            .is_some_and(|p| matches!(p.state, State::Failed(_) | State::Done));
        if !closable {
            return;
        }
        self.leaving = self.update_panel.take();
        self.hover = None;
        self.pressed = None;
        self.kfocus = (by_keyboard || self.kfocus.is_some()).then_some(Hit::Settings);
        self.kick_panel();
        if self.surface <= 0.0 {
            self.leaving = None;
        }
    }

    /// 更新面板開著時的 Esc。面板沒有開啟時傳回 `false`。
    pub fn escape_update(&mut self) -> bool {
        let Some(panel) = &self.update_panel else {
            return false;
        };
        match panel.state {
            State::Preparing | State::Downloading => self.cancel_update(true),
            State::Failed(_) | State::Done => self.close_update(true),
            State::Starting => {}
        }
        true
    }

    /// 背景工作的事件。編號不同的事件忽略。傳回 `true` 時視窗要關閉。
    pub fn update_event(&mut self, id: u64, event: Event) -> bool {
        let Some(panel) = self.update_panel.as_mut() else {
            return false;
        };
        if panel.job.as_ref().is_none_or(|(current, _)| *current != id) {
            return false;
        }
        match event {
            Event::Found(version) => {
                panel.version = Some(version.clone());
                self.update = UpdateState::Newer(version);
            }
            Event::Latest => {
                self.update = UpdateState::Latest;
                self.back_to_settings(false);
            }
            Event::Progress { done, total } => panel.progress(done, total),
            Event::Starting => {
                panel.starting();
                self.hover = None;
                self.pressed = None;
                self.kfocus = None;
            }
            Event::Launched => return true,
            Event::Failed(failure) => {
                panel.state = State::Failed(failure);
                panel.job = None;
                self.hover = None;
                self.pressed = None;
                self.kfocus = self.kfocus.and_then(|_| self.first_update_button());
            }
        }
        self.kick();
        if self.reduced
            && let Some(panel) = self.update_panel.as_mut()
        {
            panel.bar.settle();
        }
        false
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        // 警示開著時只有它的按鈕，點其他地方沒有作用。消失期間 `layout` 是空的
        if self.discard_shown() {
            return self
                .layout()
                .into_iter()
                .find(|(_, r)| inside(r, x, y))
                .map(|(h, _)| h);
        }
        // 更新面板開著時只有它的按鈕，點面板以外的地方沒有作用
        if self.page == Page::Empty && self.settings_open && !inside(&welcome::panel_rect(), x, y) {
            return Some(Hit::Backdrop);
        }
        // 填資料頁捲到底部區域後面的項目不可以點
        let footer = (self.page == Page::Form).then(|| y >= self.scroll_area_h());
        self.layout()
            .into_iter()
            .filter(|(h, _)| footer.is_none_or(|f| is_footer(*h) == f))
            .find(|(h, r)| self.enabled(*h) && inside(r, x, y))
            .map(|(h, _)| h)
    }

    /// 回傳畫面要不要重畫。
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        self.mouse = Some((x, y));
        if self.bar_drag.is_some() {
            self.drag_bar(y);
            return true;
        }
        let on_bar = self.on_bar(x, y);
        let bar_changed = on_bar != self.bar_hover;
        self.bar_hover = on_bar;
        let h = self.hit(x, y);
        let changed = h != self.hover;
        self.hover = h;
        self.sync_lift();
        self.sync_toggles();
        changed || bar_changed
    }

    pub fn mouse_leave(&mut self) {
        self.mouse = None;
        self.hover = None;
        self.bar_hover = false;
        self.tracking = false;
        self.sync_lift();
        self.sync_toggles();
    }

    /// 按下：按在按鈕上才記住，按下去的當下就會變色。滑鼠接手後，鍵盤的焦點框就收掉。
    pub fn mouse_down(&mut self, x: f32, y: f32) {
        if self.on_bar(x, y)
            && let Some((top, len)) = self.bar_thumb()
        {
            // 按在捲動條上時保持相對位置，按在其他地方時讓捲動條的中心移到滑鼠的位置
            let grab = if (top..top + len).contains(&y) {
                y - top
            } else {
                len / 2.0
            };
            self.bar_drag = Some(grab);
            self.pressed = None;
            self.hover = None;
            self.kfocus = None;
            self.drag_bar(y);
            self.sync_lift();
            self.sync_toggles();
            return;
        }
        self.pressed = self.hit(x, y);
        self.hover = self.pressed;
        self.kfocus = None;
        self.sync_lift();
        self.sync_toggles();
    }

    /// 放開：還在同一個按鈕上才算點下去。
    pub fn mouse_up(&mut self, x: f32, y: f32) -> Option<Hit> {
        if self.bar_drag.take().is_some() {
            self.bar_hover = self.on_bar(x, y);
            return None;
        }
        let down = self.pressed.take();
        let up = self.hit(x, y);
        self.hover = up;
        self.sync_lift();
        self.sync_toggles();
        if down.is_some() && down == up {
            down
        } else {
            None
        }
    }

    /// 滑鼠被搶走（跳出別的視窗）：當作取消。
    pub fn mouse_cancel(&mut self) {
        self.bar_drag = None;
        self.pressed = None;
        self.sync_lift();
        self.sync_toggles();
    }

    /// 按住開關，而且游標仍在這個開關上。
    fn switch_held(&self) -> bool {
        self.pressed == self.hover && self.pressed.is_some_and(Hit::is_switch)
    }

    /// 按住開關超過 [`LIFT_DELAY`] 之後圓鈕拉長，移開或放開就縮回去。這裡只開始或取消
    /// 等待，時間到時由 `step_dt` 設定拉長。五個開關共用同一個 `lift`，因為同一時間只能
    /// 按住一個。
    fn sync_lift(&mut self) {
        if self.switch_held() {
            if self.lift.target == 0.0 && self.lift_wait.is_none() {
                self.kick();
                // 減少動態時不拉長，所以也不需要等待
                if !self.reduced {
                    self.lift_wait = Some(LIFT_DELAY);
                }
            }
        } else {
            self.lift_wait = None;
            if self.lift.target != 0.0 {
                self.lift.target = 0.0;
                self.kick();
                if self.reduced {
                    self.lift.settle();
                }
            }
        }
    }

    /// 圖示預覽的 PNG。還沒有算好時是 `None`，沒有圖示可以用時是 `Some(None)`。
    pub(crate) fn icon_png(&self) -> Option<Option<&[u8]>> {
        match &self.preview {
            Preview::Pending => None,
            Preview::Png(b) => Some(Some(b)),
            Preview::NoIcon | Preview::Failed(_) => Some(None),
        }
    }

    /// 清掉和滑鼠有關的暫時狀態。換頁和切換分頁都使用。
    fn clear_pointer(&mut self) {
        self.hover = None;
        self.pressed = None;
        self.bar_drag = None;
        self.bar_hover = false;
        self.lift = Spring::new(0.0, 0.15, 1.0);
        self.lift_wait = None;
    }

    /// 換頁時把滑鼠和鍵盤的暫時狀態清掉。
    fn leave_page(&mut self) {
        self.clear_pointer();
        // 警示開著時換頁，焦點仍然留在警示的按鈕上
        if self.discard.is_none() {
            self.kfocus = None;
        }
        self.tab_toggle.calm();
        self.view_toggle.calm();
        self.theme_toggle.calm();
        self.settings_open = false;
        self.panel = 0.0;
        self.surface = 0.0;
        self.leaving = None;
        // 動畫還在播就換頁：直接停
        self.done_t = None;
        self.fail_scroll = 0.0;
    }

    /// 開始背景掃描，畫面換成「正在讀取…」。
    pub fn start_loading(&mut self, name: String) {
        self.changing = false;
        self.page = Page::Loading;
        self.loading_name = name;
        self.error = None;
        self.leave_page();
        self.focus_field = None;
    }

    /// 背景掃描做完了。失敗回空白頁、顯示錯誤；成功進填資料頁。
    pub fn finish_loading(&mut self, loaded: Loaded) {
        match loaded.result {
            Ok((scan, config)) => {
                let form = Form::new(&scan, config.as_ref().map(|(_, c)| c));
                let on = if form.round_icon { 1.0 } else { 0.0 };
                self.knob = Spring::new(on, 0.25, 1.0);
                let desktop = if form.desktop_shortcut() { 1.0 } else { 0.0 };
                self.knob_desktop = Spring::new(desktop, 0.25, 1.0);
                let machine = if form.scope_default() == InstallScope::Machine {
                    1.0
                } else {
                    0.0
                };
                self.knob_machine = Spring::new(machine, 0.25, 1.0);
                let changeable = if form.scope_locked() { 0.0 } else { 1.0 };
                self.knob_changeable = Spring::new(changeable, 0.25, 1.0);
                self.baseline = Some(form.clone());
                self.form = Some(form);
                self.stage.reset();
                self.stage.dark_view = self.dark;
                self.tab = FormTab::App;
                // 開啟資料夾時三組切換鈕的底色直接放在定位，不播放動畫
                self.tab_toggle = ToggleAnim::new(0);
                self.view_toggle = ToggleAnim::new(0);
                self.theme_toggle = ToggleAnim::new(usize::from(self.dark));
                self.source = Some(scan);
                self.config = config;
                self.page = Page::Form;
                self.scroll = Spring::new(0.0, 0.2, 1.0);
                self.error = None;
                self.pending = None;
                self.leave_page();
                // 舊的預覽不能留到新的資料夾上
                self.preview = Preview::Pending;
                self.preview_version += 1;
            }
            Err(msg) => {
                self.clear_data();
                self.page = Page::Empty;
                self.error = Some(msg);
            }
        }
    }

    /// 開始掃描要換上的資料夾，畫面換成「正在讀取…」。填寫的資料全部保留。
    pub fn begin_change(&mut self, name: String) {
        self.changing = true;
        self.page = Page::Loading;
        self.loading_name = name;
        self.error = None;
        self.leave_page();
        self.focus_field = None;
    }

    /// 要換上的資料夾掃描完了，回填資料頁。失敗時保留原本的資料，只顯示錯誤。
    /// 沒有在更換資料夾時忽略。
    pub fn finish_change(&mut self, result: std::result::Result<Scan, String>) {
        if !std::mem::take(&mut self.changing) {
            return;
        }
        self.page = Page::Form;
        self.leave_page();
        match result {
            Ok(scan) => {
                if let Some(form) = self.form.as_mut() {
                    form.change_source(&scan);
                }
                self.source = Some(scan);
                self.error = None;
                // 舊的預覽不能留到新的資料夾上。找不到主程式時不會要新的預覽，
                // 所以這裡也要讓還在算的舊預覽失效。
                self.preview_gen += 1;
                self.preview = Preview::Pending;
                self.preview_version += 1;
            }
            Err(msg) => self.error = Some(msg),
        }
    }

    fn clear_data(&mut self) {
        self.changing = false;
        self.source = None;
        self.config = None;
        self.form = None;
        self.baseline = None;
        self.stage.reset();
        self.pending = None;
        self.finishing = None;
        self.built = None;
        self.fail = None;
        self.focus_field = None;
        self.scroll = Spring::new(0.0, 0.2, 1.0);
        // 讓還在算的預覽回來時被丟掉
        self.preview_gen += 1;
    }

    /// 填資料頁的「返回」和完成頁的「製作另一個」：回空白頁。
    pub fn reset(&mut self) {
        self.clear_data();
        self.page = Page::Empty;
        self.error = None;
        self.leave_page();
    }

    // ---------- 捨棄變更 ----------

    /// 離開目前的資料夾會不會遺失使用者的變更。只有填資料頁、失敗頁和更換資料夾的讀取中
    /// 可能是 `true`。更換資料夾本身就是變更。
    pub fn has_changes(&self) -> bool {
        match self.page {
            Page::Form | Page::Failed => self.form != self.baseline || self.stage.pick.is_some(),
            Page::Loading => self.changing,
            Page::Empty | Page::Working | Page::Done => false,
        }
    }

    /// 要執行會清除資料的動作 `leave`。沒有變更時傳回 `false`，呼叫的人直接執行。有變更時
    /// 開啟警示並傳回 `true`。警示已經開啟時不更換動作。`focus` 是現在的焦點。
    pub fn ask_discard(&mut self, leave: Leave, focus: Option<Stop>) -> bool {
        if self.discard.is_some() {
            return true;
        }
        if !self.has_changes() {
            return false;
        }
        // 捲動停在目前的位置。其他頁的 `scroll_x` 是 0，不可以覆蓋填資料頁的位置
        if self.page == Page::Form {
            let at = self.scroll_x();
            self.scroll.x = at;
            self.scroll.target = at;
            self.scroll.v = 0.0;
        }
        self.clear_pointer();
        self.sync_toggles();
        self.kfocus = None;
        self.discard = Some(Discard { leave, focus });
        self.fade_discard();
        true
    }

    /// 按「取消」或 Esc：關閉警示，警示淡出。傳回開啟之前的焦點，自己畫的元件的焦點框在
    /// 這裡放回。
    pub fn cancel_discard(&mut self) -> Option<Stop> {
        let focus = self.discard.take()?.focus;
        self.hover = None;
        self.pressed = None;
        self.kfocus = None;
        if let Some(Stop::Btn(hit)) = focus {
            self.kfocus = Some(hit);
        }
        self.fade_discard();
        focus
    }

    /// 按「捨棄變更」：關閉警示，傳回要執行的動作。執行動作時頁面和視窗高度會同時改變，
    /// 淡出中的警示會跟著跳動，所以警示和遮罩立即消失。
    pub fn confirm_discard(&mut self) -> Option<Leave> {
        let leave = self.discard.take()?.leave;
        self.hover = None;
        self.pressed = None;
        self.kfocus = None;
        self.discard_alpha = 0.0;
        Some(leave)
    }

    /// 警示開啟或關閉之後開始淡入淡出。減少動態時直接到位。
    fn fade_discard(&mut self) {
        self.kick();
        if self.reduced {
            self.discard_alpha = if self.discard.is_some() { 1.0 } else { 0.0 };
        }
    }

    /// 拖進來的檔案要不要交給「安裝畫面」分頁當作背景圖。
    pub fn takes_stage_drop(&self) -> bool {
        self.page == Page::Form && self.tab == FormTab::Stage && self.discard.is_none()
    }

    /// 拖進來的東西不能用：不換頁，只顯示紅字。
    pub fn reject(&mut self, msg: &str) {
        self.error = Some(msg.to_string());
    }

    // ---------- 欄位 ----------

    /// 第 `i` 個打字欄位現在該顯示的字。
    pub fn field_text(&self, i: usize) -> String {
        let Some(f) = &self.form else {
            return String::new();
        };
        match i {
            0 => f.name.clone(),
            1 => f.version.clone(),
            2 => f.publisher.clone(),
            3 => f.id.text.clone(),
            4 => f.conflict_text().to_string(),
            5 => f.file_types_text().to_string(),
            _ => String::new(),
        }
    }

    /// 第 `i` 個輸入框要不要顯示「必填」：它是必填的欄位，而且沒有內容。
    pub fn required_empty(&self, i: usize) -> bool {
        is_required(i) && self.form.is_some() && self.field_text(i).is_empty()
    }

    /// 輸入框的字變了。跟狀態裡一樣的（程式自己填的、沒真的改）直接略過。
    /// 回傳要不要把別的輸入框重填（改名稱或發行者時可讀 ID 會跟著變）。
    pub fn user_typed(&mut self, i: usize, text: &str) -> bool {
        if self.field_text(i) == text {
            return false;
        }
        let Some(f) = self.form.as_mut() else {
            return false;
        };
        let before = f.id.text.clone();
        match i {
            0 => f.set_name(text),
            1 => f.version = text.to_string(),
            2 => f.set_publisher(text),
            3 => f.id.user_edit(text),
            4 => f.set_conflict(text),
            5 => f.set_file_types(text),
            _ => {}
        }
        f.id.text != before && i != 3
    }

    // ---------- 圖示 ----------

    /// 要重算預覽了：回傳背景執行緒需要的資料。主程式不在資料夾裡時不用算，直接顯示沒有圖示。
    pub fn preview_request(&mut self) -> Option<PreviewReq> {
        let f = self.form.as_ref()?;
        if f.icon == IconSource::FromMainExe && !f.main_ok {
            self.set_preview(Preview::NoIcon);
            return None;
        }
        let req = PreviewReq {
            gen_id: self.preview_gen + 1,
            source: f.source_dir().to_path_buf(),
            main: f.main.clone(),
            icon: f.icon.clone(),
            round: f.round_icon,
        };
        self.preview_gen += 1;
        Some(req)
    }

    /// 背景算好了。不是最新一次要的就丟掉。
    pub fn finish_preview(
        &mut self,
        gen_id: u64,
        result: std::result::Result<Option<Vec<u8>>, String>,
    ) {
        if gen_id != self.preview_gen || self.form.is_none() {
            return;
        }
        self.set_preview(match result {
            Ok(Some(png)) => Preview::Png(png),
            Ok(None) => Preview::NoIcon,
            Err(e) => Preview::Failed(e),
        });
    }

    fn set_preview(&mut self, p: Preview) {
        self.preview = p;
        self.preview_version += 1;
    }

    /// 填資料頁底下的紅字。依序是操作的錯誤、圖示預覽的錯誤、安裝畫面的兩種錯誤、主程式不存在。
    /// 主程式不存在的訊息由目前的狀態算出，選擇新的主程式之後就會消失。
    /// 資料夾中沒有任何執行檔時無法重新選擇，所以不顯示。
    pub fn form_error(&self) -> Option<String> {
        if let Some(e) = &self.error {
            return Some(e.clone());
        }
        if let Preview::Failed(e) = &self.preview {
            return Some(e.clone());
        }
        if let Some(e) = self.stage.error.as_ref().or(self.stage.broken.as_ref()) {
            return Some(e.clone());
        }
        let name = self.main_missing()?;
        Some(texts::MAIN_MISSING.fill(self.lang, &[("p", name)]))
    }

    /// 畫預覽要用哪張圖。
    pub fn preview_source(&self) -> PreviewSource {
        match &self.preview {
            Preview::Pending => PreviewSource::Nothing,
            Preview::Png(b) => PreviewSource::Png(b.clone()),
            Preview::NoIcon | Preview::Failed(_) => PreviewSource::Stock,
        }
    }

    /// 開關按下去（或鍵盤按空白鍵）：換圓角，圓鈕開始動。
    pub fn toggle_round(&mut self) {
        let Some(f) = self.form.as_mut() else { return };
        f.round_icon = !f.round_icon;
        self.knob.target = if f.round_icon { 1.0 } else { 0.0 };
        self.kick();
        if self.reduced {
            self.knob.settle();
        }
    }

    /// 「建立桌面捷徑」開關按下去（或鍵盤按空白鍵）：切換是否建立，圓鈕開始動。
    pub fn toggle_desktop(&mut self) {
        let Some(f) = self.form.as_mut() else { return };
        f.toggle_desktop_shortcut();
        self.knob_desktop.target = if f.desktop_shortcut() { 1.0 } else { 0.0 };
        self.kick();
        if self.reduced {
            self.knob_desktop.settle();
        }
    }

    /// 「供此電腦的所有使用者使用」開關按下去（或鍵盤按空白鍵）：切換預設範圍，圓鈕開始動。
    pub fn toggle_scope_machine(&mut self) {
        let Some(f) = self.form.as_mut() else { return };
        f.toggle_scope_machine();
        self.knob_machine.target = if f.scope_default() == InstallScope::Machine {
            1.0
        } else {
            0.0
        };
        self.kick();
        if self.reduced {
            self.knob_machine.settle();
        }
    }

    /// 「允許在安裝時變更安裝範圍」開關按下去（或鍵盤按空白鍵）：切換是否允許變更，圓鈕開始動。
    pub fn toggle_scope_changeable(&mut self) {
        let Some(f) = self.form.as_mut() else { return };
        f.toggle_scope_locked();
        self.knob_changeable.target = if f.scope_locked() { 0.0 } else { 1.0 };
        self.kick();
        if self.reduced {
            self.knob_changeable.settle();
        }
    }

    /// 有動畫要開始跑了：從靜止開始的第一格不要把閒置的時間算進去。
    pub(crate) fn kick(&mut self) {
        self.reduced = (self.read_reduced)();
        if !self.moving {
            self.last_tick = None;
            self.moving = true;
        }
    }

    /// 要不要一格一格推動畫。
    pub fn animating(&self) -> bool {
        self.moving
    }

    pub fn use_exe_icon(&mut self) {
        if let Some(f) = self.form.as_mut() {
            f.icon = IconSource::FromMainExe;
        }
    }

    pub fn set_png_icon(&mut self, path: &Path) {
        if let Some(f) = self.form.as_mut() {
            f.icon = IconSource::Png(path.to_path_buf());
        }
    }

    /// 在主程式下拉選了第 `i` 個。
    pub fn choose_main(&mut self, i: usize) {
        let (Some(scan), Some(f)) = (self.source.as_ref(), self.form.as_mut()) else {
            return;
        };
        if let Some(m) = scan.exes.get(i) {
            f.set_main(scan, m);
        }
    }

    /// 在「加入 PATH 的執行檔」下拉選了第 `i` 個：0 是「無」，之後依序是掃描到的執行檔。
    pub fn choose_path(&mut self, i: usize) {
        let (Some(scan), Some(f)) = (self.source.as_ref(), self.form.as_mut()) else {
            return;
        };
        match i.checked_sub(1) {
            None => f.set_path_exe(None),
            Some(i) => {
                if let Some(exe) = scan.exes.get(i) {
                    f.set_path_exe(Some(exe));
                }
            }
        }
    }

    /// 動畫一格（用真的經過的時間）。
    pub fn step(&mut self) {
        let now = Instant::now();
        // 掉幀時別一次積太大的步
        let dt = self
            .last_tick
            .map_or(1.0 / 60.0, |t| (now - t).as_secs_f32())
            .min(0.05);
        self.last_tick = Some(now);
        self.step_dt(dt, now);
    }

    /// 動畫一格，`dt` 秒。測試直接給時間。
    pub(crate) fn step_dt(&mut self, dt: f32, now: Instant) {
        let mut moving = self.knob.run(dt, 0.002, self.reduced);
        moving |= self.knob_desktop.run(dt, 0.002, self.reduced);
        moving |= self.knob_machine.run(dt, 0.002, self.reduced);
        moving |= self.knob_changeable.run(dt, 0.002, self.reduced);
        moving |= self.knob_update.run(dt, 0.002, self.reduced);
        // 等待拉長。每一格都重新檢查條件，因為有些地方直接清除 `pressed`
        if let Some(left) = self.lift_wait {
            let left = left - dt;
            if self.reduced || !self.switch_held() {
                self.lift_wait = None;
            } else if left <= 0.0 {
                self.lift_wait = None;
                self.lift_hit = self.pressed;
                self.lift.target = 1.0;
            } else {
                self.lift_wait = Some(left);
            }
        }
        // 等待期間要繼續推進，否則計時會停止
        moving |= self.lift_wait.is_some();
        moving |= self.lift.run(dt, 0.002, self.reduced);
        moving |= self.tab_toggle.run(dt, self.reduced);
        moving |= self.view_toggle.run(dt, self.reduced);
        moving |= self.theme_toggle.run(dt, self.reduced);
        let scrolled_from = self.scroll_x();
        moving |= self.scroll.run(dt, 0.3, self.reduced);
        if self.scroll_x() != scrolled_from {
            self.rehover();
        }
        let fade = if self.reduced && !self.crossfade {
            1.0
        } else {
            dt / PANEL_FADE
        };
        let toward = |x: f32, open: bool| {
            if open {
                (x + fade).min(1.0)
            } else {
                (x - fade).max(0.0)
            }
        };
        let panel_target = if self.settings_open { 1.0 } else { 0.0 };
        if self.panel != panel_target {
            self.panel = toward(self.panel, self.settings_open);
            moving |= self.panel != panel_target;
        }
        let open = self.settings_open || self.update_panel.is_some();
        let surface_target = if open { 1.0 } else { 0.0 };
        if self.surface != surface_target {
            self.surface = toward(self.surface, open);
            moving |= self.surface != surface_target;
        }
        if self.surface <= 0.0 {
            self.leaving = None;
        }
        if self.update_panel.is_some() && self.update_alpha < 1.0 {
            self.update_alpha = (self.update_alpha + dt / PANEL_FADE).min(1.0);
            moving |= self.update_alpha < 1.0;
        }
        let discard_target = if self.discard.is_some() { 1.0 } else { 0.0 };
        if self.discard_alpha != discard_target {
            self.discard_alpha = if self.reduced {
                discard_target
            } else if self.discard.is_some() {
                (self.discard_alpha + dt / PANEL_FADE).min(1.0)
            } else {
                (self.discard_alpha - dt / PANEL_FADE).max(0.0)
            };
            moving |= self.discard_alpha != discard_target;
            // 消失完成之後，依照滑鼠現在的位置重新判斷反白
            if self.discard_alpha <= 0.0 {
                self.rehover();
            }
        }
        moving |= self.morph.run(dt, 0.002, self.reduced);
        if let Some(panel) = self.update_panel.as_mut() {
            moving |= panel.bar.run(dt, 0.0005, self.reduced);
            // 彈簧的數值誤差不能讓進度條超過實際進度
            panel.bar.x = panel.bar.x.min(panel.bar.target);
        }
        if self.page == Page::Done
            && let Some(t) = self.done_t
        {
            let t = t + dt;
            if t >= DONE_POP_END {
                self.done_t = None;
            } else {
                self.done_t = Some(t);
                moving = true;
            }
        }
        if self.page == Page::Working {
            moving |= self.bar.run(dt, 0.0005, self.reduced);
            // 背景已經做完：進度條跑到底才換頁，不然小資料夾一閃就過去
            if self.finishing.is_some() {
                if self.bar.x >= 0.995 {
                    if let Some(b) = self.finishing.take() {
                        self.finish_to_done(b);
                        // 完成頁的動畫從下一格開始推
                        moving = true;
                    }
                } else {
                    moving = true;
                }
            }
        }
        if let Some(t) = self.hint_until {
            if now >= t {
                self.hint_until = None;
            } else {
                moving = true;
            }
        }
        if let Some(t) = self.copied_until {
            if now >= t {
                self.copied_until = None;
            } else {
                moving = true;
            }
        }
        self.moving = moving;
        if !moving {
            self.last_tick = None;
        }
    }

    // ---------- 製作 ----------

    /// 按「製作安裝檔」：組出設定，再算存檔對話框的預設檔名和資料夾。欄位不合格回 `None`。
    /// 預設資料夾：設定檔來的用設定檔所在資料夾，不然用來源資料夾的上一層。
    pub fn prepare_make(&self) -> Option<MakeRequest> {
        let (config, version) = self.form.as_ref()?.build_config()?;
        let dir = match &self.config {
            Some((p, _)) => p.parent(),
            None => config.source.parent(),
        }
        .map(Path::to_path_buf)
        .unwrap_or_default();
        Some(MakeRequest {
            file_name: builder::default_output_name(&config.name, &version),
            config,
            version,
            dir,
        })
    }

    /// 選好存哪裡了：換到製作中頁。
    pub fn begin_build(&mut self, config: BuildConfig, version: String) {
        self.pending = Some((config, version));
        self.page = Page::Working;
        self.error = None;
        self.bar = Spring::new(0.0, 0.3, 1.0);
        self.bytes = (0, 0);
        self.hint_until = None;
        self.copied_until = None;
        self.finishing = None;
        self.cancelling = false;
        self.built = None;
        self.fail = None;
        self.leave_page();
        self.focus_field = None;
    }

    /// 要求取消製作。傳回真時，呼叫的人要通知背景停止。
    /// 不在製作中、已經要求過，或安裝檔已經完成時傳回假。
    pub fn request_cancel(&mut self) -> bool {
        if !self.enabled(Hit::BuildCancel) {
            return false;
        }
        self.cancelling = true;
        // 進度條停在目前的位置
        self.bar.target = self.bar.x;
        self.bar.v = 0.0;
        true
    }

    /// 背景回報進度。
    pub fn progress(&mut self, done: u64, total: u64) {
        if self.page != Page::Working || self.cancelling {
            return;
        }
        self.bytes = (done, total);
        self.bar.target = if total == 0 {
            0.0
        } else {
            (done as f32 / total as f32).clamp(0.0, 1.0)
        };
        self.kick();
        if self.reduced {
            self.bar.settle();
        }
    }

    /// 背景做完了。失敗馬上換頁；成功等進度條跑到底再換。取消則回到填資料頁，內容都保留。
    pub fn build_finished(&mut self, result: MakeResult) {
        if self.page != Page::Working {
            return;
        }
        match result {
            Err(MakeError::Cancelled) => {
                self.cancelling = false;
                self.page = Page::Form;
                self.fail = None;
                self.leave_page();
            }
            Err(MakeError::Failed(msg)) => {
                self.fail = Some(msg);
                // 實際的行數由 `measure_fail` 量出
                self.fail_lines = 1;
                self.page = Page::Failed;
                self.leave_page();
            }
            Ok(b) => {
                // 取消來不及生效。取消之後沒有再更新進度，這裡直接補到完成
                if std::mem::take(&mut self.cancelling) {
                    self.bytes.0 = self.bytes.1;
                }
                self.finishing = Some(b);
                self.bar.target = 1.0;
                self.kick();
            }
        }
    }

    fn finish_to_done(&mut self, b: Built) {
        self.built = Some(b);
        self.page = Page::Done;
        self.leave_page();
        self.done_t = Some(0.0);
        self.kick();
    }

    /// 完成頁現在的動畫狀態；沒在播就是最後的樣子。
    fn done_now(&self) -> DonePop {
        done_pop(self.done_t.unwrap_or(DONE_POP_END), self.reduced)
    }

    /// 製作中按了關閉：不關，顯示提示。回傳要不要擋掉這次關閉。
    pub fn block_close(&mut self) -> bool {
        // 下載中先取消再關閉。已經開始啟動更新程式時忽略關閉的要求。
        if let Some((_, control)) = self.update_panel.as_ref().and_then(|p| p.job.as_ref())
            && !control.cancel()
        {
            return true;
        }
        if self.page != Page::Working {
            return false;
        }
        self.hint_until = Some(Instant::now() + std::time::Duration::from_secs(2));
        self.kick();
        true
    }

    /// 失敗頁按「返回」：回填資料頁，欄位都還在。
    pub fn back(&mut self) {
        self.page = Page::Form;
        self.fail = None;
        self.copied_until = None;
        self.leave_page();
    }

    /// 做好的安裝檔路徑（完成頁的「在檔案總管中顯示」用）。
    pub fn built_path(&self) -> Option<PathBuf> {
        self.built.as_ref().map(|b| b.out.clone())
    }

    /// 現在這一頁的主要按鈕（按 Enter 等於按它）。
    pub fn primary(&self) -> Option<Hit> {
        // 警示沒有預設按鈕
        if self.discard.is_some() {
            return None;
        }
        if let Some(panel) = &self.update_panel {
            return panel.primary();
        }
        match self.page {
            Page::Empty if self.settings_open => Some(Hit::Done),
            Page::Empty => Some(Hit::PickFolder),
            Page::Form => Some(Hit::Make),
            Page::Done => Some(Hit::Reveal),
            Page::Failed => Some(Hit::Back),
            Page::Loading | Page::Working => None,
        }
    }

    pub(crate) fn theme(&self) -> Theme {
        if self.dark { DARK } else { LIGHT }
    }

    /// 底下顯示的資料夾名稱和「N 個檔案，共 X」。
    fn source_lines(&self) -> (String, String) {
        let Some(scan) = &self.source else {
            return Default::default();
        };
        let folder = scan
            .source
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| scan.source.display().to_string());
        let stats = texts::SOURCE_STATS.fill(
            self.lang,
            &[
                ("count", &scan.files.len().to_string()),
                ("size", &format_size(scan.total_bytes)),
            ],
        );
        (folder, stats)
    }

    // ---------- 畫 ----------

    pub fn draw(&self, g: &Gfx, fonts: &Fonts) {
        let t = self.theme();
        let rt = &g.rt;
        let brush = &g.brush;
        let color = |c: D2D1_COLOR_F| {
            // SAFETY: 一般 COM 呼叫
            unsafe { brush.SetColor(&c) };
            brush
        };
        let draw_text = |s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F| {
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.DrawText(
                    &wide(s),
                    f,
                    &r,
                    color(c),
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        };
        let rounded = |r: D2D_RECT_F, radius: f32| D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        let alpha = |c: D2D1_COLOR_F, a: f32| D2D1_COLOR_F { a, ..c };
        let mut hits = self.page_layout();
        // 捲動區是在平移過的座標系畫的，所以這裡把 `page_layout` 減掉的捲動距離加回去
        if self.page == Page::Form {
            let scroll = self.scroll_x();
            for (_, r) in hits.iter_mut().filter(|(h, _)| !is_footer(*h)) {
                r.top += scroll;
                r.bottom += scroll;
            }
        }
        // 完成頁剛換過來時，文字和按鈕淡入，製作中的東西淡出
        let pop = self.done_now();
        let fade = if self.page == Page::Done {
            pop.text_alpha
        } else {
            1.0
        };
        // 鍵盤焦點框：2 DIP 的強調色，離元件 2 DIP；只有用 Tab 移過去才畫
        let ring = |r: D2D_RECT_F, radius: f32| {
            let o = 3.0; // 離 2 加上線寬的一半
            let rr = rect(r.left - o, r.top - o, r.right + o, r.bottom + o);
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.DrawRoundedRectangle(
                    &rounded(rr, radius + o),
                    color(alpha(t.accent, fade)),
                    2.0,
                    None,
                );
            }
        };
        // 按鈕：按下去的當下就變色，不是放開才變。灰掉的不理滑鼠
        let button = |hit: Hit, label: &str, primary: bool| {
            let Some((_, r)) = hits.iter().find(|(h, _)| *h == hit) else {
                return;
            };
            let enabled = self.enabled(hit);
            let hot = enabled && self.hover == Some(hit);
            let down = hot && self.pressed == Some(hit);
            let (bg, fg) = if primary {
                (if hot { t.accent_hover } else { t.accent }, rgb_white())
            } else {
                (if hot { t.btn2_hover } else { t.btn2 }, t.text)
            };
            let a = if enabled { 1.0 } else { 0.4 } * fade;
            let r2 = if down {
                rect(r.left + 1.0, r.top + 0.5, r.right - 1.0, r.bottom - 0.5)
            } else {
                *r
            };
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.FillRoundedRectangle(&rounded(r2, 8.0), color(alpha(bg, a)));
            }
            draw_text(label, &fonts.button, r2, alpha(fg, a));
            if self.kfocus == Some(hit) {
                ring(*r, 8.0);
            }
        };

        // 製作中頁的標題、進度條、小字、按鈕、關閉提示（圖示另外畫），整組乘上透明度 `a`。
        // 完成頁的接場動畫也用它把這些淡出
        let draw_work = |l: &WorkLayout, a: f32| {
            let title = self
                .pending
                .as_ref()
                .map(|(c, v)| texts::MAKING.fill(self.lang, &[("n", c.name.trim()), ("v", v)]))
                .unwrap_or_default();
            draw_text(&title, &fonts.title, l.title, alpha(t.text, a));
            let bar = l.bar;
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.FillRoundedRectangle(&rounded(bar, 3.0), color(alpha(t.track, a)));
                let w = (bar.right - bar.left) * self.bar.x.clamp(0.0, 1.0);
                if w >= 1.0 {
                    let fill = rect(bar.left, bar.top, bar.left + w, bar.bottom);
                    rt.FillRoundedRectangle(
                        &rounded(fill, 3.0f32.min(w / 2.0)),
                        color(alpha(t.progress, a)),
                    );
                }
            }
            // builder 的總量是讀兩遍來源（算雜湊、再寫進去），直接顯示會是資料夾的兩倍，
            // 使用者看不懂；照比例換回資料夾大小
            let (done, total) = self.bytes;
            let (done, total) = match &self.source {
                Some(scan) if total > 0 => (
                    (done as u128 * scan.total_bytes as u128 / total as u128) as u64,
                    scan.total_bytes,
                ),
                _ => (done, total),
            };
            let status = if self.cancelling {
                texts::CANCELING.get(self.lang).to_string()
            } else {
                texts::PROCESSED.fill(
                    self.lang,
                    &[("done", &format_size(done)), ("total", &format_size(total))],
                )
            };
            draw_text(&status, &fonts.body, l.bytes, alpha(t.sub, a));
            // 完成頁接場時按鈕也要跟著淡出，那一頁的 `hits` 裡沒有它，所以在這裡畫
            let enabled = self.enabled(Hit::BuildCancel);
            let hot = enabled && self.hover == Some(Hit::BuildCancel);
            let bg = if hot { t.btn2_hover } else { t.btn2 };
            let b = a * if enabled { 1.0 } else { 0.4 };
            let r = if hot && self.pressed == Some(Hit::BuildCancel) {
                let r = l.cancel;
                rect(r.left + 1.0, r.top + 0.5, r.right - 1.0, r.bottom - 0.5)
            } else {
                l.cancel
            };
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.FillRoundedRectangle(&rounded(r, 8.0), color(alpha(bg, b)));
            }
            draw_text(
                texts::CANCEL.get(self.lang),
                &fonts.button,
                r,
                alpha(t.text, b),
            );
            if self.kfocus == Some(Hit::BuildCancel) {
                ring(l.cancel, 8.0);
            }
            if self.hint_until.is_some() {
                draw_text(
                    texts::CLOSE_BLOCKED.get(self.lang),
                    &fonts.body,
                    l.hint,
                    alpha(t.warning_text, a),
                );
            }
        };

        // SAFETY: 以下都是一般 COM 呼叫（BeginDraw/EndDraw 由呼叫的人成對處理）
        unsafe {
            rt.Clear(Some(&t.bg));
            match self.page {
                Page::Empty => {
                    Welcome {
                        theme: t,
                        lang: self.lang,
                        recent: &self.recent,
                        error: self.error.as_deref(),
                        hover: self.hover,
                        pressed: self.pressed,
                        kfocus: self.kfocus,
                        choice: self.lang_choice,
                        panel: self.panel,
                        surface: self.surface,
                        frame: lerp_rect(
                            welcome::panel_rect(),
                            update_panel::panel_rect(),
                            self.morph.x,
                        ),
                        installable: self.can_install.is_some(),
                        save_failed: self.save_failed,
                        open_failed: self.open_failed,
                        covered: self.settings_open || self.update_panel.is_some(),
                        update: &self.update,
                    }
                    .draw(g, fonts);
                    let shown = match (&self.update_panel, &self.leaving) {
                        (Some(panel), _) => Some((panel, self.update_alpha)),
                        (None, Some(panel)) => Some((panel, self.surface)),
                        (None, None) => None,
                    };
                    if let Some((panel, alpha)) = shown {
                        update_panel::View {
                            theme: t,
                            lang: self.lang,
                            panel,
                            hover: self.hover,
                            pressed: self.pressed,
                            kfocus: self.kfocus,
                        }
                        .draw(
                            &welcome::Pen {
                                g,
                                alpha: alpha.clamp(0.0, 1.0),
                            },
                            fonts,
                        );
                    }
                    // 面板裡的開關和填資料頁的開關使用同一份畫法
                    if self.panel > 0.0 {
                        self.draw_switch(
                            g,
                            &t,
                            &SwitchDraw {
                                track: welcome::auto_update_track(),
                                on: self.knob_update.x,
                                hot: self.hover == Some(Hit::AutoUpdate),
                                down: self.pressed == Some(Hit::AutoUpdate) && self.switch_held(),
                                stretch: self.switch_stretch(Hit::AutoUpdate),
                                focus: self.kfocus == Some(Hit::AutoUpdate),
                                focus_rect: welcome::auto_update_row(),
                                alpha: self.panel.clamp(0.0, 1.0),
                            },
                        );
                    }
                }
                Page::Loading => {
                    let z = rounded(zone(), 12.0);
                    rt.FillRoundedRectangle(&z, color(alpha(t.box_bg, 0.6)));
                    rt.DrawRoundedRectangle(&z, color(t.box_border), 1.0, None);
                    draw_text(
                        &texts::LOADING.fill(self.lang, &[("p", &self.loading_name)]),
                        &fonts.title,
                        title_rect(),
                        t.text,
                    );
                }
                Page::Form => {
                    if let Some(form) = &self.form {
                        self.draw_form(g, fonts, form, &button);
                    }
                }
                Page::Working => {
                    let l = work_layout(self.lang);
                    self.draw_icon(g, l.icon, &t);
                    draw_work(&l, 1.0);
                }
                Page::Done => {
                    let l = done_layout(self.text_lines().0, self.lang);
                    let from = work_layout(self.lang);
                    // 圖示從製作中的位置滑過來；製作中的字和進度條淡出
                    let icon = lerp_rect(from.icon, l.icon, pop.icon_pos);
                    if self.done_t.is_some() && pop.work_alpha > 0.002 {
                        draw_work(&from, pop.work_alpha);
                    }
                    self.draw_icon(g, icon, &t);
                    self.draw_badge(g, icon, &t, pop.check_scale, pop.check_alpha);
                    draw_text(
                        texts::DONE_TITLE.get(self.lang),
                        &fonts.title,
                        l.title,
                        alpha(t.text, fade),
                    );
                    if let Some(b) = &self.built {
                        let file = b
                            .out
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        draw_text(&file, &fonts.body, l.file, alpha(t.text, fade));
                        draw_text(
                            &format_size(b.size),
                            &fonts.body,
                            l.size,
                            alpha(t.sub, fade),
                        );
                        if let (Some(n), Some(r)) = (&b.note, l.note) {
                            let shown = fonts.fit(n, &fonts.error, r.right - r.left, 2);
                            draw_text(&shown, &fonts.error, r, alpha(t.warning_text, fade));
                        }
                    }
                    button(Hit::Again, LABEL_AGAIN.get(self.lang), false);
                    button(Hit::Reveal, LABEL_REVEAL.get(self.lang), true);
                }
                Page::Failed => {
                    let l = fail_layout(self.text_lines().1, self.lang);
                    self.draw_cross(g, l.icon, &t);
                    draw_text(
                        texts::FAIL_TITLE.get(self.lang),
                        &fonts.title,
                        l.title,
                        t.text,
                    );
                    match (&self.fail, l.frame) {
                        (Some(m), None) => draw_text(m, &fonts.msg, l.msg, t.text),
                        (Some(m), Some(frame)) => {
                            let lines = self.fail_lines;
                            let max = self.fail_max_scroll();
                            // 對齊實體像素，字才不會糊掉
                            let at = (self.fail_scroll * self.dpi / 96.0).round() * 96.0 / self.dpi;
                            let all = rect(
                                l.msg.left,
                                l.msg.top - at,
                                l.msg.right,
                                l.msg.top - at + lines as f32 * LINE_H,
                            );
                            rt.FillRoundedRectangle(&rounded(frame, 8.0), color(t.box_bg));
                            rt.DrawRoundedRectangle(
                                &rounded(frame, 8.0),
                                color(t.box_border),
                                1.0,
                                None,
                            );
                            rt.PushAxisAlignedClip(&l.msg, D2D1_ANTIALIAS_MODE_ALIASED);
                            draw_text(m, &fonts.msg_box, all, t.text);
                            rt.PopAxisAlignedClip();
                            // 捲軸只顯示位置，樣式和填資料頁相同
                            if max > 0.0 {
                                let area = l.msg.bottom - l.msg.top;
                                let track = frame.bottom - frame.top - 8.0;
                                let len = track * area / (area + max);
                                let top = frame.top + 4.0 + (track - len) * (at / max).min(1.0);
                                let bar =
                                    rect(frame.right - 7.0, top, frame.right - 4.0, top + len);
                                rt.FillRoundedRectangle(
                                    &rounded(bar, 1.5),
                                    color(alpha(t.sub, 0.5)),
                                );
                            }
                        }
                        (None, _) => {}
                    }
                    let copy = if self.copied_until.is_some() {
                        texts::COPIED
                    } else {
                        texts::COPY
                    };
                    button(Hit::CopyError, copy.get(self.lang), false);
                    button(Hit::Back, LABEL_BACK.get(self.lang), true);
                }
            }
        }
        // 警示蓋在任何一頁的上面
        if self.discard_alpha > 0.0 {
            discard::View {
                theme: t,
                lang: self.lang,
                view_h: self.view_h,
                hover: self.hover,
                pressed: self.pressed,
                kfocus: self.kfocus,
            }
            .draw(
                &welcome::Pen {
                    g,
                    alpha: self.discard_alpha.clamp(0.0, 1.0),
                },
                fonts,
            );
        }
    }

    /// 圖示在目前這一頁顯示的邊長（DIP）。填資料頁是 128，製作中和完成頁是 96。
    pub(crate) fn icon_side(&self) -> u32 {
        let r = if self.page == Page::Form {
            preview_rect()
        } else {
            work_layout(self.lang).icon
        };
        (r.right - r.left) as u32
    }

    /// 畫圖示（沒算好之前先留空）。
    fn draw_icon(&self, g: &Gfx, r: D2D_RECT_F, t: &Theme) {
        match &g.icon {
            // SAFETY: 一般 COM 呼叫
            Some(bmp) => unsafe {
                g.rt.DrawBitmap(
                    bmp,
                    Some(&r),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            },
            // SAFETY: 一般 COM 呼叫
            None => unsafe {
                g.brush.SetColor(&t.track);
                g.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: r,
                        radiusX: 20.0,
                        radiusY: 20.0,
                    },
                    &g.brush,
                );
            },
        }
    }

    /// 失敗頁的圖示：紅色圓形加白色叉，畫法跟安裝檔失敗頁的叉一樣（那邊是 44 DIP），等比放大到 `r` 的大小。
    fn draw_cross(&self, g: &Gfx, r: D2D_RECT_F, t: &Theme) {
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let radius = (r.right - r.left) / 2.0;
        let k = (r.right - r.left) / 44.0;
        let p = |x: f32, y: f32| Vector2 {
            X: cx + x * k,
            Y: cy + y * k,
        };
        // SAFETY: 一般 COM 呼叫
        unsafe {
            g.brush.SetColor(&t.danger);
            g.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: p(0.0, 0.0),
                    radiusX: radius,
                    radiusY: radius,
                },
                &g.brush,
            );
            g.brush.SetColor(&rgb_white());
            g.rt.DrawLine(p(-6.0, -6.0), p(6.0, 6.0), &g.brush, 2.5 * k, &g.round);
            g.rt.DrawLine(p(-6.0, 6.0), p(6.0, -6.0), &g.brush, 2.5 * k, &g.round);
        }
    }

    /// 完成頁圖示右下角的綠色勾（28 DIP 的圓，圓心離圖示角落往內 6 DIP）。
    /// 畫法和安裝檔結果頁的勾一樣，只是縮小；`scale` 以圓心縮放。
    fn draw_badge(&self, g: &Gfx, icon: D2D_RECT_F, t: &Theme, scale: f32, alpha: f32) {
        if scale <= 0.001 || alpha <= 0.0 {
            return;
        }
        let (cx, cy) = (icon.right - BADGE_INSET, icon.bottom - BADGE_INSET);
        let radius = BADGE_D / 2.0 * scale;
        // 安裝檔結果頁的勾是照 44 DIP 的圓畫的，這裡等比縮到 28
        let k = BADGE_D / 44.0 * scale;
        let p = |x: f32, y: f32| Vector2 {
            X: cx + x * k,
            Y: cy + y * k,
        };
        // SAFETY: 一般 COM 呼叫
        unsafe {
            g.brush.SetColor(&D2D1_COLOR_F {
                a: alpha,
                ..t.success
            });
            g.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: p(0.0, 0.0),
                    radiusX: radius,
                    radiusY: radius,
                },
                &g.brush,
            );
            g.brush.SetColor(&D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: alpha,
            });
            let w = 2.5 * k.max(0.01) * 1.4;
            g.rt.DrawLine(p(-8.0, 0.5), p(-3.0, 5.5), &g.brush, w, &g.round);
            g.rt.DrawLine(p(-3.0, 5.5), p(8.0, -5.5), &g.brush, w, &g.round);
        }
    }

    /// 這個開關現在圓鈕拉長多少。最近一次拉長的那一個在縮回時也有拉長量，其他四個是 0。
    fn switch_stretch(&self, hit: Hit) -> f32 {
        if self.lift_hit == Some(hit) {
            self.lift.x
        } else {
            0.0
        }
    }

    /// 畫一個開關：軌道、圓鈕和鍵盤焦點框。五個開關共用。
    fn draw_switch(&self, g: &Gfx, t: &Theme, s: &SwitchDraw) {
        let rt = &g.rt;
        let brush = &g.brush;
        let rounded = |r: D2D_RECT_F, radius: f32| D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        let on = s.on.clamp(0.0, 1.0);
        let mix = |a: D2D1_COLOR_F, b: D2D1_COLOR_F| D2D1_COLOR_F {
            r: a.r + (b.r - a.r) * on,
            g: a.g + (b.g - a.g) * on,
            b: a.b + (b.b - a.b) * on,
            a: 1.0,
        };
        // 滑過：軌道顏色變一點（淺色暗 6%、深色亮 8%）。按住時再變一次
        let mut track = mix(t.track, t.accent);
        if s.hot {
            track = shade(track, self.dark);
        }
        if s.down {
            track = shade(track, self.dark);
        }
        // SAFETY: 一般 COM 呼叫
        unsafe {
            brush.SetColor(&D2D1_COLOR_F {
                a: s.alpha,
                ..track
            });
            rt.FillRoundedRectangle(&rounded(s.track, 12.0), brush);
            // 圓鈕：20 DIP 高、沒按時是正圓
            let ky = (s.track.top + s.track.bottom) / 2.0;
            let (kl, kr) = knob_span(s.track.left, on, s.stretch);
            brush.SetColor(&D2D1_COLOR_F {
                a: s.alpha,
                ..rgb_white()
            });
            rt.FillRoundedRectangle(&rounded(rect(kl, ky - 10.0, kr, ky + 10.0), 10.0), brush);
        }
        if s.focus {
            let r = s.focus_rect;
            // SAFETY: 一般 COM 呼叫
            unsafe {
                brush.SetColor(&D2D1_COLOR_F {
                    a: s.alpha,
                    ..t.accent
                });
                rt.DrawRoundedRectangle(
                    &rounded(
                        rect(r.left - 3.0, r.top - 3.0, r.right + 3.0, r.bottom + 3.0),
                        15.0,
                    ),
                    brush,
                    2.0,
                    None,
                );
            }
        }
    }

    /// 畫一個下拉選單：底色、外框、鍵盤焦點框、字和箭頭。
    pub(crate) fn draw_dropdown(&self, g: &Gfx, fonts: &Fonts, t: &Theme, d: &DropdownDraw) {
        let rt = &g.rt;
        let brush = &g.brush;
        let color = |c: D2D1_COLOR_F| {
            // SAFETY: 一般 COM 呼叫
            unsafe {
                brush.SetColor(&D2D1_COLOR_F {
                    a: c.a * d.alpha,
                    ..c
                });
            }
            brush
        };
        let rounded = |r: D2D_RECT_F, radius: f32| D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        let bx = d.bx;
        let hot = self.hover == Some(d.hit);
        let down = hot && self.pressed == Some(d.hit);
        let fill = if down {
            t.btn2_hover
        } else if hot {
            t.btn2
        } else {
            t.box_bg
        };
        // SAFETY: 一般 COM 呼叫
        unsafe {
            rt.FillRoundedRectangle(&rounded(bx, 6.0), color(fill));
            rt.DrawRoundedRectangle(&rounded(bx, 6.0), color(d.edge), d.edge_width, None);
            if self.kfocus == Some(d.hit) {
                rt.DrawRoundedRectangle(
                    &rounded(
                        rect(bx.left - 3.0, bx.top - 3.0, bx.right + 3.0, bx.bottom + 3.0),
                        9.0,
                    ),
                    color(t.accent),
                    2.0,
                    None,
                );
            }
            rt.DrawText(
                &wide(d.text),
                &fonts.field,
                &rect(bx.left + 10.0, bx.top, bx.right - 32.0, bx.bottom),
                color(d.text_color),
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            // 下拉箭頭
            rt.DrawText(
                &wide("▾"),
                &fonts.arrow,
                &rect(bx.right - 30.0, bx.top, bx.right - 6.0, bx.bottom),
                color(t.sub),
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// 填資料頁。
    fn draw_form(&self, g: &Gfx, fonts: &Fonts, form: &Form, button: &dyn Fn(Hit, &str, bool)) {
        let t = self.theme();
        let lang = self.lang;
        let rt = &g.rt;
        let brush = &g.brush;
        let color = |c: D2D1_COLOR_F| {
            // SAFETY: 一般 COM 呼叫
            unsafe { brush.SetColor(&c) };
            brush
        };
        let draw_text = |s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F| {
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.DrawText(
                    &wide(s),
                    f,
                    &r,
                    color(c),
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        };
        let rounded = |r: D2D_RECT_F, radius: f32| D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: radius,
            radiusY: radius,
        };
        let alpha = |c: D2D1_COLOR_F, a: f32| D2D1_COLOR_F { a, ..c };

        // 內容放不下時，上面的部分裁切到底部區域以上，再往上移動
        let scrollable = self.max_scroll() > 0.0;
        if scrollable {
            // SAFETY: 一般 COM 呼叫；在底部區域之前成對還原
            unsafe {
                rt.PushAxisAlignedClip(
                    &rect(0.0, 0.0, W, self.scroll_area_h()),
                    D2D1_ANTIALIAS_MODE_ALIASED,
                );
                rt.SetTransform(&Matrix3x2::translation(0.0, -self.scroll_x()));
            }
        }

        stage_page::draw_toggle(
            self,
            g,
            fonts,
            &self.tab_toggle,
            tab_bar_rect(),
            self.tab as usize,
            FormTab::ALL.map(|tab| (Hit::Tab(tab), tab.label(), self.tab_has_error(tab))),
        );
        // 打字欄位的框。字由系統輸入框處理
        let field = |i: usize, b: D2D_RECT_F, bad: bool| {
            let bx = rounded(b, 6.0);
            let (edge, width) = if bad {
                (t.danger, 1.5)
            } else if self.focus_field == Some(i) {
                (t.accent, 2.0)
            } else {
                (t.box_border, 1.0)
            };
            // SAFETY: 一般 COM 呼叫
            unsafe {
                rt.FillRoundedRectangle(&bx, color(t.box_bg));
                rt.DrawRoundedRectangle(&bx, color(edge), width, None);
            }
        };
        match self.tab {
            FormTab::Stage => stage_page::draw(self, g, fonts),
            FormTab::App => {
                // 圖示預覽（沒算好之前先留空）
                self.draw_icon(g, preview_rect(), &t);
                let note = match &self.preview {
                    Preview::NoIcon => Some(if form.icon == IconSource::None {
                        texts::NO_ICON.get(lang)
                    } else {
                        texts::EXE_NO_ICON.get(lang)
                    }),
                    Preview::Failed(_) => Some(texts::ICON_UNREADABLE.get(lang)),
                    _ => None,
                };
                if let Some(n) = note {
                    draw_text(n, &fonts.note, note_rect(), t.sub);
                }

                // 「套用圓角」開關
                let sw = switch_track();
                self.draw_switch(
                    g,
                    &t,
                    &SwitchDraw {
                        track: sw,
                        on: self.knob.x,
                        hot: self.hover == Some(Hit::Round),
                        down: self.pressed == Some(Hit::Round) && self.switch_held(),
                        stretch: self.switch_stretch(Hit::Round),
                        focus: self.kfocus == Some(Hit::Round),
                        focus_rect: switch_row(lang),
                        alpha: 1.0,
                    },
                );
                draw_text(
                    texts::ROUND.get(lang),
                    &fonts.field,
                    rect(ROUND_X, sw.top, ROUND_R, sw.bottom),
                    t.text,
                );
                button(Hit::IconPng, texts::PICK_ICON.get(lang), false);
                button(Hit::IconExe, texts::USE_EXE_ICON.get(lang), false);

                let id_error = form.id_error();
                for (i, (label, y)) in FIELDS.iter().enumerate() {
                    draw_text(
                        label.get(lang),
                        &fonts.label,
                        rect(FIELD_X, *y, FIELD_R, y + 16.0),
                        t.sub,
                    );
                    field(i, field_box(*y), i == 3 && id_error.is_some());
                }
                if form.version_warning() {
                    draw_text(
                        texts::VERSION_NOT_COMPARABLE.get(lang),
                        &fonts.hint,
                        version_hint_rect(),
                        t.warning_text,
                    );
                }
                match &id_error {
                    Some(e) => draw_text(
                        &id_message(e, lang),
                        &fonts.hint,
                        hint_rect(),
                        t.danger_text,
                    ),
                    None => {
                        let hint = if form.id.text.trim().is_empty() {
                            texts::ID_HINT_EMPTY
                        } else {
                            texts::ID_HINT
                        };
                        draw_text(hint.get(lang), &fonts.hint, hint_rect(), t.sub);
                    }
                }

                // 主程式（下拉）
                draw_text(
                    texts::FIELD_MAIN.get(lang),
                    &fonts.label,
                    rect(FIELD_X, MAIN_Y, FIELD_R, MAIN_Y + 16.0),
                    t.sub,
                );
                let (shown, shown_color) = if form.main.is_empty() {
                    (texts::NO_EXE.get(lang), t.sub)
                } else if !form.main_ok {
                    (form.main.as_str(), t.danger_text)
                } else {
                    (form.main.as_str(), t.text)
                };
                self.draw_dropdown(
                    g,
                    fonts,
                    &t,
                    &DropdownDraw {
                        hit: Hit::MainExe,
                        bx: field_box(MAIN_Y),
                        text: shown,
                        text_color: shown_color,
                        edge: t.box_border,
                        edge_width: 1.0,
                        alpha: 1.0,
                    },
                );
            }
            FormTab::Advanced => {
                let label = |text: Text, y: f32| {
                    draw_text(
                        text.get(lang),
                        &fonts.label,
                        rect(ADV_X, y, ADV_R, y + 16.0),
                        t.sub,
                    );
                };
                // 超過 `lines` 行的部分截短。只有備用資料夾名稱有兩行
                let hint_line = |s: &str, r: D2D_RECT_F, lines: usize, c: D2D1_COLOR_F| {
                    let shown = fonts.fit(s, &fonts.hint, r.right - r.left, lines);
                    draw_text(&shown, &fonts.hint, r, c);
                };

                label(texts::FIELD_CONFLICT, adv_label_y());
                let conflict_error = form.conflict_error();
                field(4, adv_box(adv_label_y()), conflict_error.is_some());
                let (hint, hint_color) = match &conflict_error {
                    Some(e) => (e.text(lang), t.danger_text),
                    None => (
                        texts::CONFLICT_HINT.fill(lang, &[("p", &form.conflict_default())]),
                        t.sub,
                    ),
                };
                hint_line(&hint, adv_hint_rect(), 2, hint_color);

                // 加入 PATH 的執行檔
                label(texts::FIELD_PATH, path_label_y());
                let bx = path_box();
                let path_error = form.path_error();
                let shown = match form.path_exe() {
                    Some(exe) => fonts.fit(exe, &fonts.field, bx.right - bx.left - 42.0, 1),
                    None => texts::PATH_NONE.get(lang).to_string(),
                };
                let (text_color, edge, edge_width) = if path_error.is_some() {
                    (t.danger_text, t.danger, 1.5)
                } else {
                    (t.text, t.box_border, 1.0)
                };
                self.draw_dropdown(
                    g,
                    fonts,
                    &t,
                    &DropdownDraw {
                        hit: Hit::PathExe,
                        bx,
                        text: &shown,
                        text_color,
                        edge,
                        edge_width,
                        alpha: 1.0,
                    },
                );
                let (hint, hint_color) = match path_error {
                    Some(e) => (e.text(lang), t.danger_text),
                    None => (texts::PATH_HINT.get(lang), t.sub),
                };
                hint_line(hint, path_hint_rect(), 1, hint_color);

                // 可開啟的檔案類型
                label(texts::FIELD_FILE_TYPES, file_types_label_y());
                let file_types_error = form.file_types_error();
                field(5, file_types_box(), file_types_error.is_some());
                let (hint, hint_color) = match &file_types_error {
                    Some(e) => (e.text(lang), t.danger_text),
                    None => (texts::FILE_TYPES_HINT.get(lang).to_string(), t.sub),
                };
                hint_line(&hint, file_types_hint_rect(), 1, hint_color);

                for (hit, row, on, text) in [
                    (
                        Hit::Desktop,
                        desktop_row(),
                        self.knob_desktop.x,
                        texts::DESKTOP_SHORTCUT,
                    ),
                    (
                        Hit::ScopeMachine,
                        scope_machine_row(),
                        self.knob_machine.x,
                        texts::SCOPE_MACHINE,
                    ),
                    (
                        Hit::ScopeChangeable,
                        scope_changeable_row(),
                        self.knob_changeable.x,
                        texts::SCOPE_CHANGE,
                    ),
                ] {
                    self.draw_switch(
                        g,
                        &t,
                        &SwitchDraw {
                            track: switch_track_in(row),
                            on,
                            hot: self.hover == Some(hit),
                            down: self.pressed == Some(hit) && self.switch_held(),
                            stretch: self.switch_stretch(hit),
                            focus: self.kfocus == Some(hit),
                            focus_rect: row,
                            alpha: 1.0,
                        },
                    );
                    draw_text(
                        text.get(lang),
                        &fonts.field,
                        rect(row.left + 50.0, row.top, row.right, row.bottom),
                        t.text,
                    );
                }
            }
        }

        // 捲動中系統的輸入框看不到，用擷取的圖片畫。位置對齊實體像素，不縮放
        let k = self.dpi / 96.0;
        let snap = |v: f32| (v * k).round() / k;
        for (bmp, r) in g.edit_images.iter().zip(self.edit_boxes()) {
            let (Some(bmp), Some(r)) = (bmp, r) else {
                continue;
            };
            // SAFETY: 一般 COM 呼叫
            unsafe {
                let size = bmp.GetPixelSize();
                let (left, top) = (snap(r.left), snap(r.top));
                let to = rect(
                    left,
                    top,
                    left + size.width as f32 / k,
                    top + size.height as f32 / k,
                );
                rt.DrawBitmap(
                    bmp,
                    Some(&to),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                );
            }
        }

        if scrollable {
            // SAFETY: 還原上面的平移和裁切
            unsafe {
                rt.SetTransform(&Matrix3x2::identity());
                rt.PopAxisAlignedClip();
            }
        }

        // 底下：返回、資料夾資訊、變更資料夾、製作
        let dy = self.footer_dy();
        // 下面還有內容時畫一條分隔線。系統輸入框無法淡出，所以不使用漸層
        if scrollable && self.scroll_x() < self.max_scroll() - 0.5 {
            let y = self.scroll_area_h();
            // SAFETY: 一般 COM 呼叫
            unsafe { rt.FillRectangle(&rect(0.0, y, W, y + 1.0), color(t.box_border)) };
        }
        let (folder, stats) = self.source_lines();
        let info = info_rect(dy, lang);
        let info_w = info.right - info.left;
        // 「N 個檔案，共 X」後面接「安裝到「資料夾名」」，一行放不下就換到第二行
        let install = texts::INSTALL_TO.fill(lang, &[("p", &form.folder_name())]);
        let joined = format!("{stats}　{install}");
        let rows = if fonts.fits_one_line(&joined, &fonts.hint, info_w) {
            vec![joined]
        } else {
            vec![
                fonts.fit(&stats, &fonts.hint, info_w, 1),
                fonts.fit(&install, &fonts.hint, info_w, 1),
            ]
        };
        let top = info_text_top(dy, rows.len() + 1);
        // 名稱太長時，`field` 格式本身在畫的時候加上「…」
        draw_text(
            &fonts.fit(&folder, &fonts.field, info_w, 1),
            &fonts.field,
            rect(info.left, top, info.right, top + 18.0),
            t.text,
        );
        for (i, row) in rows.iter().enumerate() {
            let y = top + 19.0 + 16.0 * i as f32;
            draw_text(
                row,
                &fonts.hint,
                rect(info.left, y, info.right, y + 16.0),
                t.sub,
            );
        }
        button(Hit::Reset, texts::BACK.get(lang), false);
        button(Hit::ChangeFolder, texts::CHANGE_FOLDER.get(lang), false);
        button(Hit::Make, texts::MAKE.get(lang), true);

        if let Some(mut e) = self.form_error() {
            // 圖片的錯誤訊息包含檔名，可能很長。紅字只有一行的高度，所以截短。
            if [&self.stage.error, &self.stage.broken].contains(&&Some(e.clone())) {
                let r = self.error_rect();
                e = fonts.fit_line(&e, &fonts.error, r.right - r.left);
            }
            draw_text(&e, &fonts.error, self.error_rect(), t.danger_text);
        }

        if let Some((top, len)) = self.bar_thumb() {
            let hot = self.bar_hover || self.bar_drag.is_some();
            let bar = D2D1_ROUNDED_RECT {
                rect: rect(W - 7.0, top, W - 4.0, top + len),
                radiusX: 1.5,
                radiusY: 1.5,
            };
            let c = alpha(t.sub, if hot { 0.8 } else { 0.5 });
            // SAFETY: 一般 COM 呼叫
            unsafe { rt.FillRoundedRectangle(&bar, color(c)) };
        }
    }
}

/// 開關圓鈕的左緣和右緣。`left` 是軌道的左緣，`on` 是圓鈕的位置（0～1），`stretch` 是
/// 拉長的程度（0～1），最多拉長 4 DIP。關閉時向右拉長，開啟時向左拉長，兩者之間隨 `on`
/// 連續變化，所以圓鈕不會跳動，也不會超出軌道。
fn knob_span(left: f32, on: f32, stretch: f32) -> (f32, f32) {
    let on = on.clamp(0.0, 1.0);
    let stretch = 4.0 * stretch.clamp(0.0, 1.0);
    let kx = left + 2.0 + on * 16.0;
    (kx - stretch * on, kx + 20.0 + stretch * (1.0 - on))
}

/// 滑過時把顏色調一點：淺色暗 6%、深色亮 8%。
pub(crate) fn shade(c: D2D1_COLOR_F, dark: bool) -> D2D1_COLOR_F {
    let f = |v: f32| {
        if dark { v + (1.0 - v) * 0.08 } else { v * 0.94 }
    };
    D2D1_COLOR_F {
        r: f(c.r),
        g: f(c.g),
        b: f(c.b),
        a: c.a,
    }
}

fn rgb_white() -> D2D1_COLOR_F {
    ui::color::hex(0xffffff, 1.0)
}

// ---------- 畫圖資源 ----------

/// 跟視窗綁在一起的畫圖資源，視窗大小或 DPI 變了就整個重建。
pub struct Gfx {
    pub rt: ID2D1HwndRenderTarget,
    pub brush: ID2D1SolidColorBrush,
    /// 捲動中各個輸入框的擷取圖片，其他時候是 `None`
    pub edit_images: [Option<ID2D1Bitmap>; EDITS],
    /// 兩端、轉角都圓的線（完成頁的勾、失敗頁的叉）
    pub round: ID2D1StrokeStyle,
    /// 安裝畫面的預覽圖，跟著 `StageState::version` 重做
    pub stage: Option<ID2D1Bitmap>,
    pub stage_ver: Option<u64>,
    /// 圖示預覽，跟著 `App::preview_version` 和顯示的大小重做；`icon_ver` 是做這張時的版本和
    /// 邊長（DIP）
    pub icon: Option<ID2D1Bitmap>,
    pub icon_ver: Option<(u64, u32)>,
    /// 歡迎頁的 Dew 圖示
    pub logo: Option<ID2D1Bitmap>,
    /// 更新面板的 Dew 圖示
    pub logo_small: Option<ID2D1Bitmap>,
    /// Windows 一般的應用程式圖示，清單的圖示還沒讀到時使用
    pub stock: Option<ID2D1Bitmap>,
    /// 清單各列的圖示，跟著 `App::recent_version` 重做
    pub recent: Vec<Option<ID2D1Bitmap>>,
    pub recent_ver: Option<u64>,
}

pub struct Fonts {
    pub title: IDWriteTextFormat,
    /// 更新面板的標題（靠左）
    pub heading: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub button: IDWriteTextFormat,
    pub error: IDWriteTextFormat,
    /// 欄位上面的小標籤（靠左）
    pub label: IDWriteTextFormat,
    /// 欄位裡的字、開關旁的字（靠左）
    pub field: IDWriteTextFormat,
    /// 預覽下面的小字（置中）
    pub note: IDWriteTextFormat,
    /// 可讀 ID 下面的提示（靠左、可以換行、從上面開始排）
    pub hint: IDWriteTextFormat,
    /// 主程式下拉右邊的小箭頭（置中）
    pub arrow: IDWriteTextFormat,
    /// 失敗訊息（置中、可以換行、從上面開始排）
    pub msg: IDWriteTextFormat,
    /// 文字框裡的失敗訊息（靠左、固定行高）
    pub msg_box: IDWriteTextFormat,
    dw: IDWriteFactory,
    /// 系統輸入框用的字型家族名，要跟 `field` 一致
    pub family: &'static str,
}

impl Fonts {
    pub fn new(dw: &IDWriteFactory, lang: Lang) -> Result<Self> {
        let family = if text::has_family(dw, "Segoe UI Variable Text") {
            "Segoe UI Variable Text"
        } else {
            "Segoe UI"
        };
        let face = text::Face {
            family,
            locale: lang.locale(),
        };
        // 垂直置中的格式
        let centered = |size: f32,
                        weight: DWRITE_FONT_WEIGHT,
                        align: Align,
                        wrap: bool,
                        line: Option<(f32, f32)>|
         -> Result<_> {
            let f = text::format(dw, face, size, weight, align, wrap, line)?;
            // SAFETY: 一般 COM 呼叫
            unsafe { f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)? };
            Ok(f)
        };
        // 單行的字固定行高和基線，基線不會跟著實際用到的字型改變
        let line = |size: f32| (size * 1.27, size * 1.0156);
        let one_line = |size: f32, weight: DWRITE_FONT_WEIGHT, align: Align| {
            centered(size, weight, align, false, Some(line(size)))
        };
        let (button_line, button_base) = line(13.0);
        // 英文沒有漢字，按鈕上的字往上 0.5 DIP 才置中
        let button_base = if lang == Lang::En {
            button_base - 0.5
        } else {
            button_base
        };
        // 失敗訊息可能是沒有空白的長路徑，放不下時要在字中間換行
        let message = |align: Align, line: Option<(f32, f32)>| -> Result<_> {
            let f = text::format(dw, face, 13.0, DWRITE_FONT_WEIGHT_NORMAL, align, true, line)?;
            // SAFETY: 一般 COM 呼叫
            unsafe { f.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK)? };
            Ok(f)
        };
        let hint = text::format(
            dw,
            face,
            12.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            Align::Leading,
            true,
            None,
        )?;
        Ok(Self {
            title: one_line(20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, Align::Center)?,
            heading: one_line(16.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, Align::Leading)?,
            body: one_line(13.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Center)?,
            button: centered(
                13.0,
                DWRITE_FONT_WEIGHT_MEDIUM,
                Align::Center,
                false,
                Some((button_line, button_base)),
            )?,
            error: centered(13.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Center, true, None)?,
            label: one_line(12.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Leading)?,
            field: one_line(13.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Leading)?,
            note: one_line(12.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Center)?,
            arrow: centered(12.0, DWRITE_FONT_WEIGHT_NORMAL, Align::Center, false, None)?,
            msg: message(Align::Center, None)?,
            // 固定行高是版面的一行，捲動的距離和顯示的行數才會準確
            msg_box: message(
                Align::Leading,
                Some((LINE_H, 13.0 * 1.0156 + (LINE_H - 13.0 * 1.27) / 2.0)),
            )?,
            dw: dw.clone(),
            hint,
            family,
        })
    }

    /// 這段字排成一行時的寬和高。
    pub fn measure(&self, s: &str, f: &IDWriteTextFormat) -> (f32, f32) {
        text::measure(&self.dw, s, f, 10_000.0)
    }

    /// 這段字在寬 `w` 裡實際排幾行，最少 1。
    pub fn line_count(&self, s: &str, f: &IDWriteTextFormat, w: f32) -> usize {
        // SAFETY: 一般 COM 呼叫，輸出參數是本函式擁有的
        unsafe {
            let Ok(layout) = self.dw.CreateTextLayout(&wide(s), f, w, 100_000.0) else {
                return 1;
            };
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_err() {
                return 1;
            }
            (m.lineCount as usize).max(1)
        }
    }
}

impl Fonts {
    /// 可以換行的字型要排成一行時使用：太長就截斷，結尾加「…」。
    pub fn fit_line(&self, s: &str, f: &IDWriteTextFormat, width: f32) -> String {
        self.fit(s, f, width, 1)
    }

    /// 這段字在寬 `width` 裡排得進一行嗎（`f` 要是可以換行的字型）。
    pub fn fits_one_line(&self, s: &str, f: &IDWriteTextFormat, width: f32) -> bool {
        let (_, line_h) = text::measure(&self.dw, "Ag字", f, width);
        line_h > 0.0 && text::measure(&self.dw, s, f, width).1 <= line_h + 0.5
    }

    /// 字太長排不進 `max_lines` 行就截斷，結尾加「…」。
    pub fn fit(&self, s: &str, f: &IDWriteTextFormat, width: f32, max_lines: usize) -> String {
        // 中英文混排的一行比純中文高一點，用混排的量
        let (_, line_h) = text::measure(&self.dw, "Ag字", f, width);
        let max_h = line_h * max_lines as f32 + 0.5;
        if line_h <= 0.0 || text::measure(&self.dw, s, f, width).1 <= max_h {
            return s.to_string();
        }
        let chars: Vec<char> = s.chars().collect();
        let with_dots = |n: usize| {
            let mut t: String = chars[..n].iter().collect();
            t.push('…');
            t
        };
        // 找最長、排得進去的前綴
        let (mut lo, mut hi) = (0, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if text::measure(&self.dw, &with_dots(mid), f, width).1 <= max_h {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        with_dots(lo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage_page::Choice;

    /// 沒有提醒、在「程式」分頁時這一頁的按鈕。
    fn layout(page: Page) -> Vec<(Hit, D2D_RECT_F)> {
        layout_with(page, 0, 1, FormTab::App, Lang::ZhTw)
    }

    fn overlap(a: &D2D_RECT_F, b: &D2D_RECT_F) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    #[test]
    fn 歡迎頁的按鈕在視窗內且在左欄() {
        let btns = layout(Page::Empty);
        assert_eq!(btns.len(), 3);
        for (hit, r) in &btns {
            assert!(in_window(r), "{hit:?}");
            assert!(r.left >= 0.0 && r.right <= welcome::SIDE_W, "{hit:?}");
        }
    }

    #[test]
    fn 歡迎頁的按鈕不壓到字和錯誤訊息() {
        for (hit, r) in layout(Page::Empty) {
            for other in [
                welcome::logo_rect(),
                welcome::name_rect(),
                welcome::hint_rect(),
                welcome::error_rect(),
            ] {
                assert!(!overlap(&r, &other), "{hit:?}");
            }
        }
        assert!(welcome::error_rect().bottom <= H);
    }

    #[test]
    fn 點擊判斷跟版面同一份() {
        let app = new_app();
        let (hit, r) = layout(Page::Empty)[0];
        assert_eq!(
            app.hit((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0),
            Some(hit)
        );
        assert_eq!(app.hit(1.0, 1.0), None);
    }

    #[test]
    fn 按下後在別處放開不算點擊() {
        let mut app = new_app();
        let (hit, r) = layout(Page::Empty)[0];
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        app.mouse_down(cx, cy);
        assert_eq!(app.mouse_up(1.0, 1.0), None);
        app.mouse_down(cx, cy);
        assert_eq!(app.mouse_up(cx, cy), Some(hit));
    }

    #[test]
    fn 檔案大小的字() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1536 * 1024), "1.5 MB");
        assert_eq!(format_size(5 * 1024 * 1024 * 1024), "5.0 GB");
    }

    #[test]
    fn 失敗回空白頁並留下訊息() {
        let mut app = new_app();
        app.start_loading("x".into());
        assert_eq!(app.page, Page::Loading);
        assert!(!app.accepts_input());
        app.finish_loading(Loaded {
            result: Err("壞了".into()),
        });
        assert_eq!(app.page, Page::Empty);
        assert_eq!(app.error.as_deref(), Some("壞了"));
    }

    /// 一個分頁上全部的元件，包含不能點的標籤框和提示。
    fn tab_items(tab: FormTab, lang: Lang) -> Vec<(String, D2D_RECT_F)> {
        let mut items: Vec<(String, D2D_RECT_F)> = layout_with(Page::Form, 0, 0, tab, lang)
            .into_iter()
            // 主程式、PATH 和「安裝畫面」的框在下面另外列出或由這裡列出，各只列一次
            .map(|(h, r)| (format!("{h:?}"), r))
            .collect();
        match tab {
            FormTab::App => {
                for (i, (_, y)) in FIELDS.iter().enumerate() {
                    items.push((format!("欄位{i}"), field_box(*y)));
                }
                items.push(("圖示".into(), preview_rect()));
                items.push(("圖示說明".into(), note_rect()));
                items.push(("版本提示".into(), version_hint_rect()));
                items.push(("ID 提示".into(), hint_rect()));
            }
            FormTab::Stage => {}
            FormTab::Advanced => {
                items.push(("備用名稱框".into(), adv_box(adv_label_y())));
                items.push(("檔案類型框".into(), file_types_box()));
                items.push(("備用名稱提示".into(), adv_hint_rect()));
                items.push(("PATH 提示".into(), path_hint_rect()));
                items.push(("檔案類型提示".into(), file_types_hint_rect()));
            }
        }
        items.push(("紅字".into(), form_error_rect(form_dy())));
        items
    }

    #[test]
    fn 三個分頁的項目都在視窗內且彼此不重疊() {
        for lang in Lang::ALL {
            for tab in FormTab::ALL {
                let items = tab_items(tab, lang);
                for (i, (na, a)) in items.iter().enumerate() {
                    assert!(
                        a.left >= 0.0 && a.right <= W && a.top >= 0.0 && a.bottom <= form_height(),
                        "{lang:?} {tab:?}：{na} 超出視窗"
                    );
                    for (nb, b) in &items[i + 1..] {
                        assert!(!overlap(a, b), "{lang:?} {tab:?}：{na} 跟 {nb} 重疊");
                    }
                }
                let info = info_rect(form_dy(), lang);
                assert!(info.right > info.left, "{lang:?}：資料夾資訊沒有寬度");
            }
        }
    }

    #[test]
    fn 切換分頁時底部的按鈕不移動() {
        for view_h in [form_height(), 400.0] {
            let mut app = app_with_form();
            app.view_h = view_h;
            let footer = |app: &App| {
                let items: Vec<_> = app
                    .layout()
                    .into_iter()
                    .filter(|(h, _)| is_footer(*h))
                    .collect();
                assert_eq!(items.len(), 3);
                rect_values(&items)
            };
            let first = footer(&app);
            for tab in FormTab::ALL {
                app.set_tab(tab, false);
                assert_eq!(footer(&app), first, "{view_h} {tab:?}");
            }
        }
    }

    #[test]
    fn 三個分頁的第一列和最後一列對齊() {
        let mut app = app_with_form();
        let stage = |app: &App, hit| hit_rect(&app.layout(), hit);
        assert_eq!(field_box(FIELDS[0].1).top, 88.0);
        assert_eq!(field_box(MAIN_Y).bottom, 414.0);
        assert_eq!(adv_box(adv_label_y()).top, 88.0);
        assert_eq!(scope_changeable_row().bottom, 414.0);
        app.set_tab(FormTab::Stage, false);
        assert_eq!(stage(&app, Hit::StageBackground).top, 88.0);
        assert_eq!(stage_page::preview_area().top, 88.0);
        assert_eq!(stage(&app, Hit::StageArrow).bottom, 414.0);
        assert_eq!(stage(&app, Hit::StageDarkView).bottom, 414.0);
    }

    #[test]
    fn 程式和安裝畫面使用相同的欄線() {
        for r in [icon_png_rect(), icon_exe_rect()] {
            assert_eq!((r.left, r.right), (32.0, 200.0));
        }
        assert_eq!((FIELD_X, FIELD_R), (224.0, 528.0));
        let mut app = app_with_form();
        app.set_tab(FormTab::Stage, false);
        let hits = app.layout();
        for hit in [Hit::StageBackground, Hit::StageArrow] {
            let r = hit_rect(&hits, hit);
            assert_eq!((r.left, r.right), (32.0, 200.0), "{hit:?}");
        }
        assert_eq!(hit_rect(&hits, Hit::StageInstallView).left, 224.0);
        assert_eq!(hit_rect(&hits, Hit::StageUninstallView).right, 528.0);
        let preview = stage_page::preview_area();
        assert_eq!((preview.left, preview.right), (224.0, 528.0));
    }

    #[test]
    fn 分頁的文字放得進去() {
        let dw = factory();
        let mut bad = Vec::new();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let parts: [D2D_RECT_F; 3] = stage_page::segments(tab_bar_rect());
            for (tab, r) in FormTab::ALL.into_iter().zip(parts) {
                let s = tab.label().get(lang);
                let need = text::measure(&dw, s, &fonts.button, 10_000.0).0 + 4.0;
                if need > width(&r) {
                    bad.push(format!("{lang:?} {s}：需要 {need}，只有 {}", width(&r)));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// 列出放不進指定行數的文字。
    fn cut_off(
        dw: &IDWriteFactory,
        fonts: &Fonts,
        lang: Lang,
        items: &[(String, D2D_RECT_F, usize)],
    ) -> Vec<String> {
        items
            .iter()
            .filter(|(s, r, lines)| fonts.fit(s, &fonts.hint, width(r), *lines) != *s)
            .map(|(s, r, lines)| {
                let need = text::measure(dw, s, &fonts.hint, 10_000.0).0;
                format!(
                    "{lang:?} {s:?}：{lines} 行放不下，最寬 {need}，欄寬 {}",
                    width(r)
                )
            })
            .collect()
    }

    #[test]
    fn 備用資料夾的固定提示最多兩行_另外兩項一行() {
        let dw = factory();
        let mut bad = Vec::new();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let items = [
                (
                    texts::CONFLICT_HINT.fill(lang, &[("p", "Haze 2")]),
                    adv_hint_rect(),
                    2,
                ),
                (texts::PATH_HINT.get(lang).to_string(), path_hint_rect(), 1),
                (
                    texts::FILE_TYPES_HINT.get(lang).to_string(),
                    file_types_hint_rect(),
                    1,
                ),
            ];
            bad.extend(cut_off(&dw, &fonts, lang, &items));
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn 進階三個欄位的錯誤訊息不被截短() {
        use crate::form::PathError;
        let dw = factory();
        let mut bad = Vec::new();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let mut items = Vec::new();
            // 備用資料夾名稱：斜線、非英數字元、系統保留的名稱、結尾的句點、和安裝資料夾相同
            for input in ["my/app", "我的程式", "con", "app.", "app"] {
                let mut app = app_with_form();
                app.user_typed(4, input);
                let e = app.form.as_ref().unwrap().conflict_error().expect(input);
                items.push((e.text(lang), adv_hint_rect(), 2));
            }
            for e in [PathError::Missing, PathError::Unsafe] {
                items.push((e.text(lang).to_string(), path_hint_rect(), 1));
            }
            // 檔案類型：不能使用的字元、不允許的類型、重複、超過數量
            let many = (0..40).map(|i| format!(".a{i}")).collect::<Vec<_>>();
            for input in ["my/app", ".exe", ".haze, .haze", &many.join(", ")] {
                let mut app = app_with_form();
                app.user_typed(5, input);
                let e = app.form.as_ref().unwrap().file_types_error().expect(input);
                items.push((e.text(lang), file_types_hint_rect(), 1));
            }
            bad.extend(cut_off(&dw, &fonts, lang, &items));
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn 系統深淺色改變時預覽跟著改變() {
        for was_dark in [false, true] {
            // 預覽和 App 的深淺色相同時一起改變，切換鈕直接到位
            let mut app = app_with_form();
            app.dark = was_dark;
            app.set_dark_view(was_dark);
            app.set_system_dark(!was_dark);
            assert_eq!((app.dark, app.stage.dark_view), (!was_dark, !was_dark));
            let end = if was_dark { 0.0 } else { 1.0 };
            assert_eq!(app.theme_toggle.thumb.x, end);
            assert_eq!(app.theme_toggle.thumb.target, end);
            // 使用者已經切到另一種時不改變
            let mut app = app_with_form();
            app.dark = was_dark;
            app.set_dark_view(!was_dark);
            app.set_system_dark(!was_dark);
            assert_eq!((app.dark, app.stage.dark_view), (!was_dark, !was_dark));
            app.set_system_dark(was_dark);
            assert_eq!(app.stage.dark_view, was_dark, "相同之後又會跟著改變");
            let mut app = app_with_form();
            app.dark = was_dark;
            app.set_dark_view(!was_dark);
            app.set_system_dark(was_dark);
            assert_eq!(app.stage.dark_view, !was_dark, "深淺色沒有改變");
        }
    }

    #[test]
    fn 切換分頁只留下該分頁的輸入框() {
        let mut app = app_with_form();
        let shown = |app: &App| app.edit_boxes().map(|b| b.is_some());
        assert_eq!(shown(&app), [true, true, true, true, false, false]);
        app.user_typed(2, "Lai");
        app.set_tab(FormTab::Stage, false);
        assert_eq!(shown(&app), [false; EDITS]);
        app.set_tab(FormTab::Advanced, false);
        assert_eq!(shown(&app), [false, false, false, false, true, true]);
        app.set_tab(FormTab::App, false);
        assert_eq!(app.field_text(2), "Lai");
    }

    #[test]
    fn 切換分頁時清除暫時的狀態並回到最上方() {
        let mut app = app_with_form();
        app.view_h = 400.0;
        scroll_to_bottom(&mut app);
        assert!(app.scroll_x() > 0.0);
        let r = hit_rect(&app.layout(), Hit::Round);
        let (x, y) = center(&r);
        app.mouse_down(x, y);
        run_for(&mut app, 0.3);
        assert_eq!(app.pressed, Some(Hit::Round));
        assert!(app.lift.x > 0.0);
        app.focus_field = Some(1);
        app.kfocus = Some(Hit::Round);
        app.stage.error = Some("沒有套用".into());
        app.stage.broken = Some("不能使用".into());
        app.set_tab(FormTab::Advanced, false);
        assert_eq!((app.hover, app.pressed), (None, None));
        assert_eq!(
            (app.lift.x, app.lift.target, app.lift_wait),
            (0.0, 0.0, None)
        );
        assert_eq!(app.bar_drag, None);
        assert_eq!((app.focus_field, app.kfocus), (None, None));
        assert_eq!((app.scroll.x, app.scroll.target), (0.0, 0.0));
        assert_eq!(app.stage.error, None);
        assert_eq!(app.stage.broken.as_deref(), Some("不能使用"));
        // 拖曳捲動條時切換也結束拖曳
        app.mouse_down(W - 5.0, 100.0);
        assert!(app.dragging_bar());
        app.set_tab(FormTab::App, true);
        assert!(!app.dragging_bar());
        assert_eq!(app.kfocus, Some(Hit::Tab(FormTab::App)));
        // 已經是這個分頁時不做任何事
        app.stage.error = Some("保留".into());
        app.set_tab(FormTab::App, false);
        assert_eq!(app.stage.error.as_deref(), Some("保留"));
        assert_eq!(app.kfocus, Some(Hit::Tab(FormTab::App)));
        // 不在填資料頁時不處理
        app.page = Page::Working;
        app.set_tab(FormTab::Stage, false);
        assert_eq!(app.tab, FormTab::App);
    }

    fn errors(app: &App) -> [bool; 3] {
        FormTab::ALL.map(|t| app.tab_has_error(t))
    }

    #[test]
    fn 有錯誤的分頁顯示紅字() {
        let app = app_with_form();
        assert_eq!(errors(&app), [false; 3]);

        let mut app = app_with_form();
        app.user_typed(3, "bad id");
        assert_eq!(errors(&app), [true, false, false]);

        let mut app = app_with_form();
        app.form.as_mut().unwrap().main = "bin/Old.exe".into();
        app.form.as_mut().unwrap().main_ok = false;
        assert_eq!(errors(&app), [true, false, false]);

        let mut app = app_with_form();
        app.stage.error = Some("沒有套用".into());
        assert_eq!(errors(&app), [false; 3], "沒有套用的選擇不算");
        app.stage.broken = Some("不能使用".into());
        assert_eq!(errors(&app), [false, true, false]);

        let mut app = app_with_form();
        app.user_typed(4, "a/b");
        assert_eq!(errors(&app), [false, false, true]);

        let app = app_with_path(&["App.exe"], Some("gone.exe"));
        assert_eq!(errors(&app), [false, false, true]);

        let mut app = app_with_form();
        app.user_typed(5, ".exe");
        assert_eq!(errors(&app), [false, false, true]);
    }

    #[test]
    fn 更換資料夾和製作失敗之後保留分頁() {
        for tab in FormTab::ALL {
            let mut app = app_with_form();
            app.set_tab(tab, false);
            app.begin_change("moved".into());
            app.finish_change(Ok(moved_scan()));
            assert_eq!((app.page, app.tab), (Page::Form, tab));
            app.begin_change("moved".into());
            app.finish_change(Err("讀不到".into()));
            assert_eq!((app.page, app.tab), (Page::Form, tab));
            app.begin_build(crate_config(), "1.0".into());
            app.build_finished(Err(MakeError::Failed("失敗".into())));
            app.back();
            assert_eq!((app.page, app.tab), (Page::Form, tab));
        }
    }

    /// 製作時需要的打包設定。
    fn crate_config() -> BuildConfig {
        let mut app = app_with_form();
        app.user_typed(1, "1.0");
        app.user_typed(3, "com.x.app");
        app.prepare_make().unwrap().config
    }

    #[test]
    fn 開啟新的資料夾時回到程式分頁() {
        let mut app = app_with_form();
        app.dark = true;
        app.set_tab(FormTab::Stage, false);
        app.set_uninstall_view(true);
        app.set_tab(FormTab::Advanced, false);
        app.start_loading("app".into());
        app.finish_loading(Loaded {
            result: Ok((moved_scan(), None)),
        });
        assert_eq!(app.tab, FormTab::App);
        assert!(app.stage.dark_view);
        assert!(!app.stage.uninstall_view);
        assert_eq!(app.tab_toggle.thumb.x, 0.0);
        assert_eq!(app.view_toggle.thumb.x, 0.0);
        assert_eq!(app.theme_toggle.thumb.x, 1.0);
    }

    #[test]
    fn 分頁的底色滑到新的位置() {
        let mut app = app_with_form();
        app.set_tab(FormTab::Advanced, false);
        assert_eq!(app.tab_toggle.thumb.target, 2.0);
        assert_eq!(app.tab_toggle.thumb.x, 0.0);
        assert!(app.animating());
        run_for(&mut app, 0.1);
        let x = app.tab_toggle.thumb.x;
        assert!(x > 0.0 && x < 2.0, "{x}");
        // 途中再次切換時從目前的位置出發
        app.set_tab(FormTab::Stage, false);
        assert_eq!(app.tab_toggle.thumb.x, x);
        assert_eq!(app.tab_toggle.thumb.target, 1.0);
        run_for(&mut app, 1.0 / 60.0);
        assert!((app.tab_toggle.thumb.x - x).abs() < 0.3);
        run_for(&mut app, 1.0);
        assert_eq!(app.tab_toggle.thumb.x, 1.0);
        assert!(!app.animating());
        app.read_reduced = || true;
        app.set_tab(FormTab::App, false);
        assert_eq!(app.tab_toggle.thumb.x, 0.0);
    }

    #[test]
    fn 方向鍵和ctrl_tab切換分頁() {
        use FormTab::{Advanced, App as Program, Stage};
        for (tab, back, wrap, want) in [
            (Program, false, false, Stage),
            (Stage, false, false, Advanced),
            (Advanced, false, false, Advanced),
            (Advanced, true, false, Stage),
            (Program, true, false, Program),
            (Advanced, false, true, Program),
            (Program, true, true, Advanced),
        ] {
            assert_eq!(tab.beside(back, wrap), want, "{tab:?} {back} {wrap}");
        }
        let mut app = app_with_form();
        assert!(!app.arrow_tab(false), "焦點不在分頁列");
        app.kfocus = Some(Hit::Tab(Program));
        for want in [Stage, Advanced, Advanced] {
            assert!(app.arrow_tab(false));
            assert_eq!((app.tab, app.kfocus), (want, Some(Hit::Tab(want))));
        }
        assert!(app.arrow_tab(true));
        assert_eq!(app.tab, Stage);
        // Ctrl+Tab 不需要焦點在分頁列，到頭尾時循環
        app.kfocus = None;
        for want in [Advanced, Program] {
            assert!(app.cycle_tab(false));
            assert_eq!((app.tab, app.kfocus), (want, Some(Hit::Tab(want))));
        }
        assert!(app.cycle_tab(true));
        assert_eq!(app.tab, Advanced);
        app.page = Page::Empty;
        assert!(!app.cycle_tab(false));
        assert!(!app.arrow_tab(false));
        assert_eq!(app.tab, Advanced);
    }

    #[test]
    fn 視窗太矮時三個分頁都能捲動到最後一項() {
        let mut app = app_with_form();
        app.view_h = 400.0;
        for tab in FormTab::ALL {
            app.set_tab(tab, false);
            assert!(app.max_scroll() > 0.0, "{tab:?}");
            scroll_to_bottom(&mut app);
            let last = app
                .layout()
                .into_iter()
                .filter(|(h, _)| !is_footer(*h))
                .map(|(_, r)| r.bottom)
                .fold(0.0, f32::max);
            assert!(last <= app.scroll_area_h(), "{tab:?} {last}");
        }
    }

    #[test]
    fn 輸入框在自己畫的框裡面() {
        for (i, (_, y)) in FIELDS.iter().enumerate() {
            let (e, b) = (edit_rect(i), field_box(*y));
            assert!(e.left >= b.left && e.right <= b.right);
            assert!(e.top >= b.top && e.bottom <= b.bottom);
        }
        for (e, b) in [
            (adv_edit_rect(), adv_box(adv_label_y())),
            (file_types_edit_rect(), file_types_box()),
        ] {
            assert!(e.left >= b.left && e.right <= b.right);
            assert!(e.top >= b.top && e.bottom <= b.bottom);
            assert_eq!(e.bottom - e.top, 18.0);
        }
    }

    #[test]
    fn 灰掉的按鈕點不到() {
        let mut app = new_app();
        app.page = Page::Form;
        app.view_h = form_height();
        // 還沒有表單：製作和「用主程式的」都不能按
        let center = |h: Hit| {
            let r = layout(Page::Form)
                .into_iter()
                .find(|(x, _)| *x == h)
                .unwrap()
                .1;
            ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
        };
        let (x, y) = center(Hit::Make);
        assert_eq!(app.hit(x, y), None);
        let (x, y) = center(Hit::Reset);
        assert_eq!(app.hit(x, y), Some(Hit::Reset));
    }

    #[test]
    fn 舊的預覽結果回來時丟掉() {
        use builder::ScanFile;
        let scan = builder::Scan {
            source: PathBuf::from("Nope").join("app"),
            files: vec![ScanFile {
                path: "App.exe".into(),
                size: 1,
            }],
            total_bytes: 1,
            exes: vec!["App.exe".into()],
        };
        let mut app = new_app();
        app.finish_loading(Loaded {
            result: Ok((scan, None)),
        });
        assert_eq!(app.page, Page::Form);
        let first = app.preview_request().unwrap();
        let second = app.preview_request().unwrap();
        assert!(second.gen_id > first.gen_id);
        app.finish_preview(first.gen_id, Ok(Some(vec![1])));
        assert_eq!(app.preview, Preview::Pending, "舊的不收");
        app.finish_preview(second.gen_id, Ok(None));
        assert_eq!(app.preview, Preview::NoIcon);
        // 重選之後，還在算的結果回來也不收
        let third = app.preview_request().unwrap();
        app.reset();
        app.finish_preview(third.gen_id, Ok(Some(vec![1])));
        assert_eq!(app.preview, Preview::NoIcon);
    }

    #[test]
    fn 輸入框的字沒變就略過() {
        use builder::ScanFile;
        let scan = builder::Scan {
            source: PathBuf::from("Nope").join("app"),
            files: vec![ScanFile {
                path: "App.exe".into(),
                size: 1,
            }],
            total_bytes: 1,
            exes: vec!["App.exe".into()],
        };
        let mut app = new_app();
        app.finish_loading(Loaded {
            result: Ok((scan, None)),
        });
        assert!(!app.user_typed(0, "App"), "跟狀態一樣就不算打字");
        assert!(!app.form.as_ref().unwrap().id.touched);
        // 改發行者，可讀 ID 跟著變，要叫視窗重填那一格
        assert!(app.user_typed(2, "Lai"));
        assert_eq!(app.field_text(3), "com.lai.app");
        // 使用者改可讀 ID
        assert!(!app.user_typed(3, "org.x.app"));
        assert!(app.form.as_ref().unwrap().id.touched);
        assert!(!app.user_typed(2, "Other"));
        assert_eq!(app.field_text(3), "org.x.app");
    }

    /// 測試用的 App。動畫一律照常播放，不讀取執行測試的電腦的系統設定。
    fn new_app() -> App {
        let mut app = App::new(96.0, false, Lang::ZhTw);
        app.read_reduced = || false;
        app
    }

    /// 一個有表單的 App（假的掃描結果）。
    fn app_with_form() -> App {
        use builder::ScanFile;
        let scan = builder::Scan {
            source: PathBuf::from("Nope").join("app"),
            files: vec![ScanFile {
                path: "App.exe".into(),
                size: 1,
            }],
            total_bytes: 1,
            exes: vec!["App.exe".into()],
        };
        let mut app = new_app();
        app.finish_loading(Loaded {
            result: Ok((scan, None)),
        });
        // 多數測試看的是沒有捲動的版面，所以給足夠的視窗高度
        app.view_h = form_height();
        app
    }

    fn made(name: &str) -> Built {
        Built {
            out: PathBuf::from("Out").join(name),
            size: 5,
            note: None,
            config: None,
        }
    }

    fn in_window(r: &D2D_RECT_F) -> bool {
        r.left >= 0.0 && r.right <= W && r.top >= 0.0 && r.bottom <= H
    }

    /// 檢查一組東西都在視窗內、彼此不重疊。
    fn check_block(page: &str, items: &[(&str, D2D_RECT_F)]) {
        for (n, r) in items {
            assert!(in_window(r), "{page}：{n} 超出視窗");
        }
        for (i, (na, a)) in items.iter().enumerate() {
            for (nb, b) in &items[i + 1..] {
                assert!(!overlap(a, b), "{page}：{na} 跟 {nb} 重疊");
            }
        }
    }

    fn width(r: &D2D_RECT_F) -> f32 {
        r.right - r.left
    }

    #[test]
    fn 製作中頁的東西都在視窗內且不重疊() {
        let l = work_layout(Lang::ZhTw);
        check_block(
            "製作中",
            &[
                ("圖示", l.icon),
                ("標題", l.title),
                ("進度條", l.bar),
                ("小字", l.bytes),
                ("關閉提示", l.hint),
            ],
        );
        assert_eq!(width(&l.bar), 280.0);
        assert_eq!(l.bar.bottom - l.bar.top, 6.0);
    }

    #[test]
    fn 製作中的內容不重疊() {
        for lang in Lang::ALL {
            let l = work_layout(lang);
            check_block(
                &format!("{lang:?} 製作中"),
                &[
                    ("圖示", l.icon),
                    ("標題", l.title),
                    ("進度條", l.bar),
                    ("小字", l.bytes),
                    ("取消", l.cancel),
                    ("關閉提示", l.hint),
                ],
            );
            assert_eq!(l.cancel.top - l.bytes.bottom, 24.0);
            assert_eq!(l.hint.top - l.cancel.bottom, 8.0);
        }
    }

    /// 進到製作中頁的 App。
    fn app_working() -> App {
        let mut app = app_with_form();
        app.form.as_mut().unwrap().version = "1.0".into();
        app.form.as_mut().unwrap().id.user_edit("com.x.app");
        let req = app.prepare_make().unwrap();
        app.begin_build(req.config, req.version);
        app
    }

    #[test]
    fn 取消之後回到填資料頁並保留內容() {
        let mut app = app_with_form();
        app.form.as_mut().unwrap().version = "1.0".into();
        app.form.as_mut().unwrap().id.user_edit("com.x.app");
        app.tab = FormTab::Advanced;
        app.view_h = 360.0;
        app.scroll.x = 20.0;
        app.scroll.target = 20.0;
        let scrolled = app.scroll_x();
        assert!(scrolled > 0.0);
        let before = app.prepare_make().unwrap();
        app.begin_build(before.config.clone(), before.version.clone());
        app.set_client_height(460);
        assert!(app.request_cancel());
        app.build_finished(Err(MakeError::Cancelled));
        app.set_client_height(360);
        assert_eq!(app.page, Page::Form);
        assert_eq!(app.tab, FormTab::Advanced);
        assert_eq!(app.scroll_x(), scrolled);
        let after = app.prepare_make().unwrap();
        assert_eq!(after.config, before.config);
        assert_eq!(after.version, before.version);
        assert_eq!(app.fail, None);
        assert_eq!(app.error, None);
        assert!(app.enabled(Hit::Make));
    }

    #[test]
    fn 取消只會要求一次() {
        let mut app = app_working();
        app.progress(50, 100);
        for _ in 0..10 {
            app.step_dt(1.0 / 60.0, Instant::now());
        }
        let at = app.bar.x;
        assert!(app.request_cancel());
        assert!(!app.request_cancel());
        assert!(!app.enabled(Hit::BuildCancel));
        // 進度條停在原位，之後回報的進度不再移動它
        app.progress(100, 100);
        app.step_dt(1.0 / 60.0, Instant::now());
        assert_eq!(app.bar.x, at);
        // 下一次製作重新開始
        app.build_finished(Err(MakeError::Cancelled));
        let req = app.prepare_make().unwrap();
        app.begin_build(req.config, req.version);
        assert!(app.request_cancel());
    }

    #[test]
    fn 已經完成時不能取消() {
        let mut app = app_working();
        assert!(app.enabled(Hit::BuildCancel));
        app.build_finished(Ok(made("x.exe")));
        assert!(!app.request_cancel());
        assert!(!app.enabled(Hit::BuildCancel));
        assert!(app.tab_stops().is_empty());
        let l = work_layout(Lang::ZhTw);
        let (cx, cy) = center(&l.cancel);
        assert_eq!(app.hit(cx, cy), None);
    }

    #[test]
    fn 取消來不及時進入完成頁() {
        let mut app = app_working();
        app.progress(50, 100);
        assert!(app.request_cancel());
        app.build_finished(Ok(made("x.exe")));
        assert_eq!(app.bytes, (100, 100));
        let mut frames = 0;
        while app.page == Page::Working && frames < 600 {
            app.step_dt(1.0 / 60.0, Instant::now());
            frames += 1;
        }
        assert_eq!(app.page, Page::Done);
    }

    #[test]
    fn 完成頁有沒有提醒都在視窗內且不重疊_按鈕等寬() {
        for note in [0, 1, 2] {
            let l = done_layout(note, Lang::ZhTw);
            let mut items = vec![
                ("圖示", l.icon),
                ("標題", l.title),
                ("檔名", l.file),
                ("大小", l.size),
                ("再做一個", l.again),
                ("顯示", l.reveal),
            ];
            if let Some(n) = l.note {
                items.push(("提醒", n));
            }
            assert_eq!(l.note.is_some(), note > 0);
            check_block("完成", &items);
            assert_eq!(width(&l.again), width(&l.reveal), "按鈕等寬");
            assert!(width(&l.again) >= BTN_MIN_W);
            assert_eq!(l.reveal.left - l.again.right, BTN_GAP, "間距 12");
            assert!(l.reveal.left > l.again.left, "主要按鈕在右邊");
        }
    }

    #[test]
    fn 完成頁有提醒時整塊重新置中() {
        let (a, b) = (done_layout(0, Lang::ZhTw), done_layout(2, Lang::ZhTw));
        assert!(b.icon.top < a.icon.top, "多一行字，整塊往上");
        // 兩種情況上下留白差不多（差在往上移 12 的取整）
        let (top, bottom) = (b.icon.top, H - b.reveal.bottom);
        assert!((bottom - top - 24.0).abs() <= 1.0, "{top} {bottom}");
    }

    #[test]
    fn 失敗頁的東西都在視窗內且不重疊() {
        for lines in 1..=MSG_LINES {
            let l = fail_layout(lines, Lang::ZhTw);
            check_block(
                "失敗",
                &[
                    ("圖示", l.icon),
                    ("標題", l.title),
                    ("訊息", l.msg),
                    ("返回", l.back),
                ],
            );
            assert_eq!(width(&l.icon), 48.0);
            assert_eq!(width(&l.msg), 400.0);
            assert!(width(&l.back) >= BTN_MIN_W);
        }
    }

    /// 停在失敗頁、訊息已經量好的 App。
    fn app_failed(msg: &str) -> (App, Fonts) {
        let fonts = Fonts::new(&factory(), Lang::ZhTw).unwrap();
        let mut app = app_with_form();
        app.begin_build(crate_config(), "1.0".into());
        app.build_finished(Err(MakeError::Failed(msg.into())));
        app.measure_fail(&fonts);
        (app, fonts)
    }

    /// `n` 行的訊息。
    fn lines_of(n: usize) -> String {
        (1..=n)
            .map(|i| format!("第 {i} 行"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn 短訊息的版面沒有外框() {
        for n in 1..=3 {
            let (app, fonts) = app_failed(&lines_of(n));
            assert_eq!(app.fail_lines, n);
            let l = fail_layout(app.fail_lines, Lang::ZhTw);
            assert!(l.frame.is_none());
            assert_eq!(width(&l.msg), 400.0);
            assert_eq!(l.msg.bottom - l.msg.top, n as f32 * LINE_H);
            assert_eq!(l.msg.top, l.title.bottom + 8.0);
            // SAFETY: 一般 COM 呼叫
            let (size, align) = unsafe { (fonts.msg.GetFontSize(), fonts.msg.GetTextAlignment()) };
            assert_eq!(size, 13.0);
            assert_eq!(align, DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }

    #[test]
    fn 長訊息使用可以捲動的文字框() {
        for (n, max) in [(4, 0.0), (6, 0.0), (10, 4.0 * LINE_H)] {
            let (app, fonts) = app_failed(&lines_of(n));
            assert_eq!(app.fail_lines, n);
            assert_eq!(app.fail_max_scroll(), max, "{n}");
            let l = fail_layout(n, Lang::ZhTw);
            let frame = l.frame.unwrap();
            assert_eq!(width(&frame), 428.0);
            assert_eq!(width(&l.msg), MSG_W);
            assert_eq!(l.msg.bottom - l.msg.top, n.min(6) as f32 * LINE_H);
            // 排好的高度就是行數乘上版面的行高，最後一行不會被切掉
            let (_, h) = text::measure(&factory(), &lines_of(n), &fonts.msg_box, MSG_W);
            assert!((h - n as f32 * LINE_H).abs() < 0.01, "{h}");
        }
    }

    #[test]
    fn 沒有空白的長路徑不超出文字框() {
        let path = format!("C:\\{}", "a".repeat(297));
        assert_eq!(path.len(), 300);
        for lang in Lang::ALL {
            let fonts = Fonts::new(&factory(), lang).unwrap();
            for f in [&fonts.msg, &fonts.msg_box] {
                let (w, _) = text::measure(&factory(), &path, f, MSG_W);
                assert!(w <= MSG_W, "{lang:?}：{w}");
                assert!(fonts.line_count(&path, f, MSG_W) > 3);
            }
        }
    }

    #[test]
    fn 鍵盤和滾輪可以捲動訊息() {
        use FailScroll::*;
        let (mut app, _) = app_failed(&lines_of(20));
        let max = 14.0 * LINE_H;
        for (how, at) in [
            (Up, 0.0),
            (Down, LINE_H),
            (PageDown, 6.0 * LINE_H),
            (PageUp, LINE_H),
            (Bottom, max),
            (Down, max),
            (PageDown, max),
            (Top, 0.0),
            (PageUp, 0.0),
        ] {
            assert!(app.scroll_fail(how));
            assert_eq!(app.fail_scroll, at, "{how:?}");
        }
        assert!(app.wheel(-120.0, 54.0));
        assert_eq!(app.fail_scroll, 54.0);
        assert!(app.wheel(120.0 * 10.0, 54.0));
        assert_eq!(app.fail_scroll, 0.0);
        assert!(app.wheel(-120.0, f32::MAX));
        assert_eq!(app.fail_scroll, 5.0 * LINE_H, "一次最多一頁");
        for _ in 0..10 {
            app.wheel(-120.0, f32::MAX);
        }
        assert_eq!(app.fail_scroll, max);

        let (mut short, _) = app_failed(&lines_of(6));
        assert!(!short.scroll_fail(Down) && !short.wheel(-120.0, 54.0));
        assert_eq!(short.fail_scroll, 0.0);
    }

    #[test]
    fn 複製的內容是標題和完整的訊息() {
        let long = "很長的訊息".repeat(200);
        let (app, _) = app_failed(&format!("{long}\n第二行\r\n第三行"));
        assert_eq!(
            app.copy_text().unwrap(),
            format!("無法製作安裝檔\r\n{long}\r\n第二行\r\n第三行")
        );
        assert_eq!(app_with_form().copy_text(), None);
    }

    #[test]
    fn 失敗頁的內容不重疊() {
        for lang in Lang::ALL {
            for lines in 1..=20 {
                let l = fail_layout(lines, lang);
                check_block(
                    &format!("{lang:?} 失敗 {lines}"),
                    &[
                        ("圖示", l.icon),
                        ("標題", l.title),
                        ("訊息", l.frame.unwrap_or(l.msg)),
                        ("複製", l.copy),
                        ("返回", l.back),
                    ],
                );
                assert_eq!(width(&l.copy), width(&l.back));
                assert!(l.copy.right < l.back.left);
            }
        }
    }

    #[test]
    fn 複製成功顯示兩秒() {
        let (mut app, _) = app_failed("失敗");
        app.copied();
        assert!(app.copied_until.is_some());
        assert!(app.animating());
        let later = Instant::now() + std::time::Duration::from_secs(3);
        app.step_dt(1.0 / 60.0, later);
        assert_eq!(app.copied_until, None);
        assert!(!app.animating());
    }

    #[test]
    fn 不在失敗頁時不顯示已複製() {
        let mut app = app_with_form();
        app.copied();
        assert_eq!(app.copied_until, None);
    }

    #[test]
    fn 返回之後不再顯示已複製() {
        let (mut app, _) = app_failed("失敗");
        app.copied();
        app.back();
        assert_eq!(app.copied_until, None);
    }

    #[test]
    fn 複製按鈕放得下兩種文字() {
        for lang in Lang::ALL {
            let fonts = Fonts::new(&factory(), lang).unwrap();
            let room = width(&fail_layout(1, lang).copy);
            for label in [texts::COPY, texts::COPIED, LABEL_BACK] {
                let need = fonts.measure(label.get(lang), &fonts.button).0;
                assert!(need < room, "{lang:?}：需要 {need}，只有 {room}");
            }
        }
    }

    #[test]
    fn 返回之後捲動位置歸零() {
        let (mut app, fonts) = app_failed(&lines_of(20));
        assert!(app.scroll_fail(FailScroll::Bottom));
        app.back();
        assert_eq!(app.fail_scroll, 0.0);
        app.begin_build(crate_config(), "1.0".into());
        app.build_finished(Err(MakeError::Failed(lines_of(20))));
        app.measure_fail(&fonts);
        assert_eq!(app.fail_scroll, 0.0);
    }

    #[test]
    fn 必填的欄位沒有內容時才標示() {
        let mut app = app_with_form();
        let f = app.form.as_mut().unwrap();
        f.set_name("");
        f.version = String::new();
        f.publisher = String::new();
        f.id.user_edit("");
        f.set_conflict("");
        f.set_file_types("");
        for i in 0..EDITS {
            assert_eq!(app.required_empty(i), [0, 1, 3].contains(&i), "{i}");
        }
        for i in [0, 1, 3] {
            // 只有空白也是有內容
            for text in [" ", "a"] {
                app.user_typed(i, text);
                assert!(!app.required_empty(i), "{i} {text:?}");
                app.user_typed(i, "");
                assert!(app.required_empty(i), "{i}");
            }
        }
        app.form = None;
        assert!((0..EDITS).all(|i| !app.required_empty(i)));
    }

    #[test]
    fn 必填的文字在輸入框中完整顯示() {
        let app = app_with_form();
        let boxes = app.edit_boxes();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&factory(), lang).unwrap();
            let need = text::measure(&factory(), texts::REQUIRED.get(lang), &fonts.field, 1000.0).0;
            for i in [0, 1, 3] {
                let room = width(&boxes[i].unwrap());
                assert!(need <= room, "{lang:?} {i}：需要 {need}，只有 {room}");
            }
        }
    }

    #[test]
    fn 歡迎頁兩個按鈕等寬且主要在上面() {
        let (folder, config) = (welcome::folder_rect(), welcome::config_rect());
        assert_eq!(width(&config), width(&folder));
        assert_eq!((width(&folder), folder.bottom - folder.top), (186.0, BTN_H));
        assert!(folder.bottom < config.top);
        let hits = layout(Page::Empty);
        assert_eq!(hits[0].0, Hit::PickFolder);
        assert_eq!(new_app().primary(), Some(Hit::PickFolder));
    }

    #[test]
    fn 太長的訊息截成三行並加刪節號_短的不動() {
        // SAFETY: 建 DirectWrite 工廠的一般呼叫
        let dw: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap();
        let fonts = Fonts::new(&dw, Lang::ZhTw).unwrap();
        let short = "安裝檔不能儲存在來源資料夾「x」中。";
        assert_eq!(fonts.fit(short, &fonts.msg, MSG_W, MSG_LINES), short);
        let long = "很長的訊息".repeat(80);
        let shown = fonts.fit(&long, &fonts.msg, MSG_W, MSG_LINES);
        assert!(shown.ends_with('…'));
        assert!(shown.chars().count() < long.chars().count());
        let (_, one) = text::measure(&dw, "Ag字", &fonts.msg, MSG_W);
        let (_, h) = text::measure(&dw, &shown, &fonts.msg, MSG_W);
        assert!(h <= one * MSG_LINES as f32 + 1.0, "{h} {one}");
    }

    #[test]
    fn 一行放不放得下() {
        // SAFETY: 建 DirectWrite 工廠的一般呼叫
        let dw: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap();
        let fonts = Fonts::new(&dw, Lang::ZhTw).unwrap();
        let w = 245.0;
        assert!(fonts.fits_one_line("5 個檔案，共 1.0 MB　安裝到「Haze」", &fonts.hint, w));
        let long = format!(
            "5 個檔案，共 1.0 MB　安裝到「{}」",
            "Very Long Name ".repeat(6)
        );
        assert!(!fonts.fits_one_line(&long, &fonts.hint, w));
    }

    #[test]
    fn 檔案數的文字一行放得進資料夾資訊() {
        let dw = factory();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let s = texts::SOURCE_STATS.fill(lang, &[("count", "12345"), ("size", "999.9 MB")]);
            let need = text::measure(&dw, &s, &fonts.hint, 10_000.0).0;
            let room = width(&info_rect(0.0, lang));
            assert!(need <= room, "{lang:?} {s}：需要 {need}，只有 {room}");
        }
    }

    /// 換上的資料夾的掃描結果。
    fn moved_scan() -> Scan {
        Scan {
            source: PathBuf::from("Nope").join("moved"),
            files: vec![builder::ScanFile {
                path: "App.exe".into(),
                size: 2,
            }],
            total_bytes: 2,
            exes: vec!["App.exe".into()],
        }
    }

    #[test]
    fn 更換資料夾成功後保留資料() {
        let mut app = app_with_form();
        app.user_typed(2, "Lai");
        app.error = Some("舊的錯誤".into());
        let old_gen = app.preview_request().unwrap().gen_id;
        app.begin_change("moved".into());
        assert_eq!(app.page, Page::Loading);
        assert!(app.form.is_some() && app.source.is_some());
        app.finish_change(Ok(moved_scan()));
        assert_eq!(app.page, Page::Form);
        assert_eq!(app.field_text(2), "Lai");
        assert_eq!(app.error, None);
        let dir = moved_scan().source;
        assert_eq!(app.source.as_ref().unwrap().source, dir);
        assert_eq!(app.form.as_ref().unwrap().source_dir(), dir);
        app.finish_preview(old_gen, Ok(Some(vec![1])));
        assert_eq!(app.preview, Preview::Pending, "舊的預覽要丟掉");
    }

    #[test]
    fn 換到沒有主程式的資料夾後舊的預覽丟掉() {
        let mut app = app_with_form();
        let old_gen = app.preview_request().unwrap().gen_id;
        app.begin_change("empty".into());
        app.finish_change(Ok(Scan {
            files: Vec::new(),
            exes: Vec::new(),
            total_bytes: 0,
            ..moved_scan()
        }));
        assert!(app.preview_request().is_none());
        app.finish_preview(old_gen, Ok(Some(vec![1])));
        assert_eq!(app.preview, Preview::NoIcon);
    }

    #[test]
    fn 更換資料夾失敗時保留原本的資料() {
        let mut app = app_with_form();
        app.set_tab(FormTab::Advanced, false);
        app.user_typed(1, "3.0");
        let dir = app.source.as_ref().unwrap().source.clone();
        app.begin_change("moved".into());
        app.finish_change(Err("讀不到".into()));
        assert_eq!(app.page, Page::Form);
        assert_eq!(app.tab, FormTab::Advanced);
        assert_eq!(app.error.as_deref(), Some("讀不到"));
        assert_eq!(app.field_text(1), "3.0");
        assert_eq!(app.source.as_ref().unwrap().source, dir);
        assert_eq!(app.form.as_ref().unwrap().source_dir(), dir);
    }

    #[test]
    fn 沒有在更換資料夾時忽略結果() {
        let mut app = app_with_form();
        let dir = app.source.as_ref().unwrap().source.clone();
        app.finish_change(Ok(moved_scan()));
        app.finish_change(Err("讀不到".into()));
        assert_eq!(app.page, Page::Form);
        assert_eq!(app.error, None);
        assert_eq!(app.source.as_ref().unwrap().source, dir);

        let mut app = new_app();
        app.finish_change(Ok(moved_scan()));
        assert_eq!(app.page, Page::Empty);
        assert!(app.source.is_none());
    }

    #[test]
    fn 紅字的順序和主程式不存在的訊息() {
        let mut app = app_with_form();
        assert_eq!(app.form_error(), None);
        let mut scan = moved_scan();
        scan.files[0].path = "bin/New.exe".into();
        scan.exes = vec!["bin/New.exe".into()];
        app.begin_change("moved".into());
        app.finish_change(Ok(scan));
        let missing = texts::MAIN_MISSING.fill(app.lang, &[("p", "App.exe")]);
        assert_eq!(app.form_error(), Some(missing.clone()));

        app.preview = Preview::Failed("預覽".into());
        assert_eq!(app.form_error().as_deref(), Some("預覽"));
        app.error = Some("操作".into());
        assert_eq!(app.form_error().as_deref(), Some("操作"));
        app.error = None;
        app.preview = Preview::NoIcon;
        assert_eq!(app.form_error(), Some(missing));

        app.choose_main(0);
        assert_eq!(app.form_error(), None);
    }

    #[test]
    fn 主程式訊息只顯示檔名_沒有執行檔時不顯示() {
        let mut app = app_with_form();
        app.form.as_mut().unwrap().main = "bin/Old.exe".into();
        app.form.as_mut().unwrap().main_ok = false;
        assert_eq!(
            app.form_error(),
            Some(texts::MAIN_MISSING.fill(app.lang, &[("p", "Old.exe")]))
        );
        app.source.as_mut().unwrap().exes.clear();
        assert_eq!(app.form_error(), None);

        // 原本就沒有主程式時也不顯示
        app.source.as_mut().unwrap().exes = vec!["App.exe".into()];
        app.form.as_mut().unwrap().main.clear();
        assert_eq!(app.form_error(), None);
    }

    #[test]
    fn 主程式不存在的訊息一行放得下() {
        let dw = factory();
        let mut bad = Vec::new();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let s = texts::MAIN_MISSING.fill(lang, &[("p", "DewTestEnd.exe")]);
            let need = text::measure(&dw, &s, &fonts.error, 10_000.0).0;
            let room = width(&form_error_rect(0.0));
            if need > room {
                bad.push(format!("{lang:?} {s}：需要 {need}，只有 {room}"));
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn 估行數_最少一行最多不超過上限() {
        assert_eq!(est_lines("短", 400.0, 3), 1);
        assert_eq!(est_lines(&"字".repeat(40), 400.0, 3), 2);
        assert_eq!(est_lines(&"字".repeat(500), 400.0, 3), 3);
    }

    #[test]
    fn 按鈕寬度取最寬的但最少_140() {
        assert_eq!(button_width(&["返回"]), BTN_MIN_W);
        assert!(button_width(&["很長很長很長很長很長很長的按鈕"]) > BTN_MIN_W);
    }

    #[test]
    fn 按住開關圓鈕拉長_移開就縮回去() {
        let mut app = app_with_form();
        let r = layout(Page::Form)
            .into_iter()
            .find(|(h, _)| *h == Hit::Round)
            .unwrap()
            .1;
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        app.mouse_move(cx, cy);
        assert_eq!(app.hover, Some(Hit::Round));
        assert_eq!(app.lift.target, 0.0, "只是滑過還不拉長");
        app.mouse_down(cx, cy);
        assert_eq!(app.lift.target, 0.0, "按下的當下還不拉長");
        run_for(&mut app, 0.3);
        assert_eq!(app.lift.target, 1.0);
        app.mouse_move(1.0, 1.0);
        assert_eq!(app.lift.target, 0.0, "移出開關就縮回去");
        app.mouse_move(cx, cy);
        assert_eq!(app.lift.target, 0.0, "移回來要重新等待");
        run_for(&mut app, 0.3);
        assert_eq!(app.lift.target, 1.0, "還按著，移回來又拉長");
        assert_eq!(app.mouse_up(cx, cy), Some(Hit::Round));
        assert_eq!(app.lift.target, 0.0);
    }

    /// 以每格 1/60 秒推進指定的秒數。
    fn run_for(app: &mut App, seconds: f32) {
        for _ in 0..(seconds * 60.0).round() as u32 {
            app.step_dt(1.0 / 60.0, Instant::now());
        }
    }

    /// 「套用圓角」開關可以按的範圍的中心。
    fn round_center() -> (f32, f32) {
        let r = layout(Page::Form)
            .into_iter()
            .find(|(h, _)| *h == Hit::Round)
            .unwrap()
            .1;
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }

    #[test]
    fn 快速按一下開關時圓鈕不拉長() {
        let mut app = app_with_form();
        let (cx, cy) = round_center();
        app.mouse_down(cx, cy);
        for _ in 0..6 {
            run_for(&mut app, 1.0 / 60.0);
            assert_eq!(app.lift.x, 0.0);
        }
        assert_eq!(app.mouse_up(cx, cy), Some(Hit::Round));
        app.toggle_round();
        for _ in 0..30 {
            run_for(&mut app, 1.0 / 60.0);
            assert_eq!(app.lift.x, 0.0);
        }
    }

    #[test]
    fn 按住開關一段時間後圓鈕才拉長() {
        let mut app = app_with_form();
        let (cx, cy) = round_center();
        app.mouse_down(cx, cy);
        run_for(&mut app, 0.1);
        assert_eq!(app.lift.target, 0.0);
        run_for(&mut app, LIFT_DELAY);
        assert_eq!(app.lift.target, 1.0);
        assert_eq!(app.lift_wait, None);
        run_for(&mut app, 0.5);
        assert_eq!(app.lift.x, 1.0);
        assert!(!app.moving, "拉長到位之後停止推進");
    }

    #[test]
    fn 等待拉長時移開就不拉長() {
        let mut app = app_with_form();
        let (cx, cy) = round_center();
        app.mouse_down(cx, cy);
        run_for(&mut app, 0.1);
        app.mouse_move(1.0, 1.0);
        assert_eq!(app.lift_wait, None);
        run_for(&mut app, 0.5);
        assert_eq!(app.lift.x, 0.0);
        // 直接清除 `pressed` 的地方沒有呼叫 `sync_lift`，推進時也不可以拉長
        app.mouse_down(cx, cy);
        app.pressed = None;
        run_for(&mut app, 0.5);
        assert_eq!(app.lift.x, 0.0);
        assert_eq!(app.lift_wait, None);
        assert!(!app.moving);
    }

    #[test]
    fn 等待拉長時moving是真() {
        let mut app = app_with_form();
        let (cx, cy) = round_center();
        app.mouse_down(cx, cy);
        run_for(&mut app, 1.0 / 60.0);
        assert!(app.moving);
    }

    #[test]
    fn 圓鈕的左右邊緣連續而且不超出軌道() {
        let left = 100.0;
        for j in 0..=20 {
            let stretch = j as f32 * 0.05;
            let mut last: Option<(f32, f32)> = None;
            for i in 0..=20 {
                let (l, r) = knob_span(left, i as f32 * 0.05, stretch);
                assert!(l >= left && r <= left + 40.0, "{i} {j}");
                if let Some((pl, pr)) = last {
                    assert!((l - pl).abs() <= 1.1 && (r - pr).abs() <= 1.1, "{i} {j}");
                }
                last = Some((l, r));
            }
        }
        assert_eq!(knob_span(left, 0.0, 1.0), (102.0, 126.0));
        assert_eq!(knob_span(left, 1.0, 1.0), (114.0, 138.0));
    }

    #[test]
    fn 長按後放開時圓鈕不跳動() {
        let mut app = app_with_form();
        let (cx, cy) = round_center();
        let left = switch_track().left;
        app.mouse_down(cx, cy);
        run_for(&mut app, 0.8);
        assert_eq!(app.lift.x, 1.0);
        let before = knob_span(left, app.knob.x, app.lift.x);
        assert_eq!(app.mouse_up(cx, cy), Some(Hit::Round));
        app.toggle_round();
        assert_eq!(knob_span(left, app.knob.x, app.lift.x), before);
        run_for(&mut app, 1.0 / 60.0);
        let after = knob_span(left, app.knob.x, app.lift.x);
        assert!(
            (after.0 - before.0).abs() < 1.5 && (after.1 - before.1).abs() < 1.5,
            "{before:?} {after:?}"
        );
    }

    #[test]
    fn 減少動態時開關不拉長() {
        let mut app = app_with_form();
        app.read_reduced = || true;
        let (cx, cy) = round_center();
        app.mouse_down(cx, cy);
        assert_eq!(app.lift_wait, None);
        run_for(&mut app, 0.5);
        assert_eq!(app.lift.x, 0.0);
        assert_eq!(app.lift_wait, None);
    }

    #[test]
    fn 滑過的顏色_淺色變暗_深色變亮() {
        let c = LIGHT.track;
        assert!(shade(c, false).r < c.r);
        let d = DARK.track;
        assert!(shade(d, true).r > d.r);
    }

    #[test]
    fn 每個分頁的tab順序() {
        let mut app = app_with_form();
        let footer = [Stop::Btn(Hit::Reset), Stop::Btn(Hit::ChangeFolder)];
        let want = |tab: FormTab, middle: &[Stop]| {
            let mut v = vec![Stop::Btn(Hit::Tab(tab))];
            v.extend_from_slice(middle);
            v.extend(footer);
            v
        };
        // 還沒填版本和可讀 ID：製作是灰的，不走。圖示已經來自主程式，所以另一個也不走
        let program = [
            Stop::Edit(0),
            Stop::Edit(1),
            Stop::Edit(2),
            Stop::Edit(3),
            Stop::Btn(Hit::MainExe),
            Stop::Btn(Hit::Round),
            Stop::Btn(Hit::IconPng),
        ];
        assert_eq!(app.tab_stops(), want(FormTab::App, &program));
        app.set_png_icon(Path::new("a.png"));
        let mut with_exe = program.to_vec();
        with_exe.push(Stop::Btn(Hit::IconExe));
        assert_eq!(app.tab_stops(), want(FormTab::App, &with_exe));

        app.set_tab(FormTab::Stage, false);
        let stage: Vec<Stop> = [
            Hit::StageBackground,
            Hit::StageArrow,
            Hit::StageInstallView,
            Hit::StageUninstallView,
            Hit::StageLightView,
            Hit::StageDarkView,
        ]
        .map(Stop::Btn)
        .to_vec();
        assert_eq!(app.tab_stops(), want(FormTab::Stage, &stage));

        app.set_tab(FormTab::Advanced, false);
        let advanced = [
            Stop::Edit(4),
            Stop::Btn(Hit::PathExe),
            Stop::Edit(5),
            Stop::Btn(Hit::Desktop),
            Stop::Btn(Hit::ScopeMachine),
            Stop::Btn(Hit::ScopeChangeable),
        ];
        assert_eq!(app.tab_stops(), want(FormTab::Advanced, &advanced));

        app.form.as_mut().unwrap().version = "1.0".into();
        app.form.as_mut().unwrap().id.user_edit("com.x.app");
        assert_eq!(app.tab_stops().last(), Some(&Stop::Btn(Hit::Make)));
        assert_eq!(app.primary(), Some(Hit::Make));
        app.page = Page::Empty;
        assert_eq!(
            app.tab_stops(),
            vec![
                Stop::Btn(Hit::PickFolder),
                Stop::Btn(Hit::PickConfig),
                Stop::Btn(Hit::Settings),
            ]
        );
        app.page = Page::Working;
        assert_eq!(app.tab_stops(), vec![Stop::Btn(Hit::BuildCancel)]);
    }

    #[test]
    fn 停用的使用主程式圖示上按tab走前後的項目() {
        let app = app_with_form();
        let cur = Some(Stop::Btn(Hit::IconExe));
        assert_eq!(app.next_stop(cur, false), Some(Stop::Btn(Hit::Reset)));
        assert_eq!(app.next_stop(cur, true), Some(Stop::Btn(Hit::IconPng)));
    }

    #[test]
    fn 滑鼠按下就收掉鍵盤焦點框() {
        let mut app = app_with_form();
        app.kfocus = Some(Hit::Round);
        app.mouse_down(1.0, 1.0);
        assert_eq!(app.kfocus, None);
        app.kfocus = Some(Hit::Round);
        app.reset();
        assert_eq!(app.kfocus, None, "換頁也清掉");
    }

    #[test]
    fn 預設存檔位置_設定檔來的用設定檔旁邊_不然用來源的上一層() {
        let mut app = app_with_form();
        let f = app.form.as_mut().unwrap();
        f.version = "1.2".into();
        f.id.user_edit("com.x.app");
        let req = app.prepare_make().unwrap();
        assert_eq!(req.file_name, "App-1.2-setup.exe");
        assert_eq!(req.dir, PathBuf::from("Nope"));
        // 有設定檔：用設定檔所在的資料夾
        let cfg_path = PathBuf::from("Cfg").join("a.dew.json");
        app.config = Some((cfg_path, req.config.clone()));
        assert_eq!(app.prepare_make().unwrap().dir, PathBuf::from("Cfg"));
    }

    #[test]
    fn 製作中_進度條追上進度_做完等跑到底才換頁() {
        let mut app = app_with_form();
        app.form.as_mut().unwrap().version = "1.0".into();
        app.form.as_mut().unwrap().id.user_edit("com.x.app");
        let req = app.prepare_make().unwrap();
        app.begin_build(req.config, req.version);
        assert_eq!(app.page, Page::Working);
        assert!(app.hit(300.0, 300.0).is_none());
        let t0 = Instant::now();
        app.progress(50, 100);
        assert!(app.animating());
        // 進度條追到一半附近，還沒到
        for _ in 0..120 {
            app.step_dt(1.0 / 60.0, t0);
        }
        assert!((app.bar.x - 0.5).abs() < 0.01, "{}", app.bar.x);
        // 背景做完：不馬上換頁，進度條跑到底才換
        app.build_finished(Ok(made("x.exe")));
        assert_eq!(app.page, Page::Working);
        let mut frames = 0;
        while app.page == Page::Working && frames < 600 {
            app.step_dt(1.0 / 60.0, t0);
            frames += 1;
        }
        assert_eq!(app.page, Page::Done);
        assert!(app.built_path().is_some());
        assert!(app.animating(), "完成頁的動畫要接著推");
        let mut frames = 0;
        while app.animating() && frames < 600 {
            app.step_dt(1.0 / 60.0, t0);
            frames += 1;
        }
        assert!(!app.animating(), "動畫播完就停");
        assert_eq!(app.done_now(), done_pop(DONE_POP_END, false));
    }

    #[test]
    fn 完成頁動畫_換頁就停() {
        let mut app = app_with_form();
        app.page = Page::Working;
        app.finish_to_done(made("x.exe"));
        assert!(app.done_t.is_some());
        app.reset();
        assert!(app.done_t.is_none());
        app.step_dt(1.0 / 60.0, Instant::now());
        assert!(!app.animating());
    }

    #[test]
    fn 完成頁動畫_一開始和播完() {
        let p0 = done_pop(0.0, false);
        assert_eq!(p0.icon_pos, 0.0, "圖示一開始在製作中的位置");
        assert_eq!(p0.work_alpha, 1.0);
        assert_eq!(p0.check_scale, 0.0);
        assert_eq!(p0.text_alpha, 0.0);
        // 圖示一路往完成頁的位置滑，不會衝過頭
        let mut last = 0.0;
        for i in 0..200 {
            let p = done_pop(i as f32 * 0.004, false).icon_pos;
            assert!(p >= last && p <= 1.0, "{p}");
            last = p;
        }
        // 製作中的東西 0.15 秒內淡完
        assert_eq!(done_pop(0.15, false).work_alpha, 0.0);
        assert!(done_pop(0.075, false).work_alpha > 0.4);
        // 製作中的字淡完（0.15 秒）才開始淡入，兩頁標題不會疊出重影
        assert_eq!(done_pop(0.15, false).text_alpha, 0.0);
        assert!(done_pop(0.2, false).text_alpha > 0.0);
        // 勾在 0.3 秒前是 0
        assert_eq!(done_pop(0.29, false).check_scale, 0.0);
        assert_eq!(done_pop(0.3, false).check_scale, 0.0);
        assert!(done_pop(0.34, false).check_scale > 0.0);
        // 勾會稍微衝過頭，但不會多太多
        let peak = (0..200)
            .map(|i| done_pop(i as f32 * 0.004, false).check_scale)
            .fold(0.0, f32::max);
        assert!(peak > 1.0 && peak < 1.2, "{peak}");
        // 夠久之後全部到位
        let end = done_pop(DONE_POP_END, false);
        assert_eq!(end.icon_pos, 1.0);
        assert_eq!(end.work_alpha, 0.0);
        assert_eq!(end.check_scale, 1.0);
        assert_eq!(end.text_alpha, 1.0);
        // 播完前一刻也已經貼近最後的樣子
        let near = done_pop(DONE_POP_END - 0.001, false);
        assert!((near.icon_pos - 1.0).abs() < 0.005);
        assert!((near.check_scale - 1.0).abs() < 0.005);
        assert!(near.text_alpha > 0.99);
    }

    #[test]
    fn 完成頁動畫_減少動態只交叉淡入淡出() {
        let p0 = done_pop(0.0, true);
        assert_eq!(p0.icon_pos, 1.0, "圖示直接在完成頁的位置");
        assert_eq!(p0.work_alpha, 1.0);
        assert_eq!(p0.check_scale, 1.0);
        assert_eq!(p0.check_alpha, 0.0);
        assert_eq!(p0.text_alpha, 0.0);
        let half = done_pop(0.075, true);
        assert!((half.text_alpha - 0.5).abs() < 1e-5);
        assert!((half.work_alpha - 0.5).abs() < 1e-5);
        assert_eq!(half.icon_pos, 1.0);
        let done = done_pop(0.15, true);
        assert_eq!(done.work_alpha, 0.0);
        assert_eq!(done.check_alpha, 1.0);
        assert_eq!(done.text_alpha, 1.0);
    }

    #[test]
    fn 圖示的位置在兩頁之間() {
        let (w, d) = (
            work_layout(Lang::ZhTw).icon,
            done_layout(0, Lang::ZhTw).icon,
        );
        assert_eq!(width(&w), width(&d), "兩頁的圖示一樣大，不縮放");
        assert_eq!(lerp_rect(w, d, 0.0).top, w.top);
        assert_eq!(lerp_rect(w, d, 1.0).top, d.top);
        let mid = lerp_rect(w, d, 0.5);
        assert!((mid.top - (w.top + d.top) / 2.0).abs() < 1e-3);
        assert_eq!(width(&mid), width(&w));
    }

    #[test]
    fn 失敗馬上換頁_返回後欄位還在() {
        let mut app = app_with_form();
        app.form.as_mut().unwrap().version = "1.0".into();
        app.form.as_mut().unwrap().id.user_edit("com.x.app");
        app.form.as_mut().unwrap().set_name("My Name");
        let req = app.prepare_make().unwrap();
        app.begin_build(req.config, req.version);
        app.build_finished(Err(MakeError::Failed("壞了".into())));
        assert_eq!(app.page, Page::Failed);
        assert_eq!(app.fail.as_deref(), Some("壞了"));
        app.back();
        assert_eq!(app.page, Page::Form);
        assert_eq!(app.field_text(0), "My Name");
        assert_eq!(app.field_text(3), "com.x.app");
        assert!(app.prepare_make().is_some());
    }

    #[test]
    fn 製作中按關閉會擋住並顯示提示兩秒() {
        let mut app = app_with_form();
        assert!(!app.block_close(), "不是製作中不擋");
        app.form.as_mut().unwrap().version = "1.0".into();
        app.form.as_mut().unwrap().id.user_edit("com.x.app");
        let req = app.prepare_make().unwrap();
        app.begin_build(req.config, req.version);
        assert!(app.block_close());
        assert!(app.hint_until.is_some());
        assert!(app.animating());
        // 兩秒後提示收掉、動畫停
        let later = Instant::now() + std::time::Duration::from_secs(3);
        app.step_dt(1.0 / 60.0, later);
        assert!(app.hint_until.is_none());
        assert!(!app.animating());
    }

    #[test]
    fn 主要按鈕和接不接拖放() {
        let mut app = app_with_form();
        assert_eq!(app.primary(), Some(Hit::Make));
        assert!(app.accepts_input());
        app.page = Page::Working;
        assert_eq!(app.primary(), None);
        assert!(!app.accepts_input());
        app.page = Page::Done;
        assert_eq!(app.primary(), Some(Hit::Reveal));
        app.page = Page::Failed;
        assert_eq!(app.primary(), Some(Hit::Back));
    }

    fn assert_rect(r: D2D_RECT_F, want: [f32; 4]) {
        assert_eq!(
            (r.left, r.top, r.right, r.bottom),
            (want[0], want[1], want[2], want[3])
        );
    }

    fn hit_rect(hits: &[(Hit, D2D_RECT_F)], hit: Hit) -> D2D_RECT_F {
        hits.iter().find(|(h, _)| *h == hit).unwrap().1
    }

    #[test]
    fn 填資料頁的固定位置() {
        assert_eq!(page_height(Page::Form), 500.0);
        let hits = layout_with(Page::Form, 0, 1, FormTab::App, Lang::ZhTw);
        assert_rect(hit_rect(&hits, Hit::Reset), [32.0, 438.0, 96.0, 470.0]);
        assert_rect(
            hit_rect(&hits, Hit::ChangeFolder),
            [307.0, 438.0, 404.0, 470.0],
        );
        assert_rect(hit_rect(&hits, Hit::Make), [412.0, 438.0, 528.0, 470.0]);
        assert_rect(
            info_rect(form_dy(), Lang::ZhTw),
            [108.0, 428.0, 295.0, 480.0],
        );
        assert_rect(form_error_rect(form_dy()), [32.0, 480.0, 528.0, 498.0]);
        assert_rect(
            hit_rect(&hits, Hit::Tab(FormTab::App)),
            [100.0, 16.0, 220.0, 46.0],
        );
        assert_rect(
            hit_rect(&hits, Hit::Tab(FormTab::Advanced)),
            [340.0, 16.0, 460.0, 46.0],
        );
        assert_rect(preview_rect(), [52.0, 68.0, 180.0, 196.0]);
        let mut app = app_with_form();
        assert_eq!(app.icon_side(), 128);
        app.page = Page::Working;
        assert_eq!(app.icon_side(), 96);
    }

    #[test]
    fn 版本提示在版本框和下一個標籤之間() {
        let hint = version_hint_rect();
        assert!(hint.top > field_box(FIELDS[1].1).bottom);
        assert!(hint.bottom <= FIELDS[2].1);
    }

    #[test]
    fn 點分頁會切換() {
        let mut app = app_with_form();
        let hit = Hit::Tab(FormTab::Advanced);
        let (cx, cy) = center(&hit_rect(&app.layout(), hit));
        app.mouse_down(cx, cy);
        assert_eq!(app.mouse_up(cx, cy), Some(hit));
    }

    #[test]
    fn 有撞名錯誤時製作按不了() {
        let mut app = app_with_form();
        {
            let f = app.form.as_mut().unwrap();
            f.version = "1.0".into();
            f.id.user_edit("com.x.app");
        }
        assert!(app.enabled(Hit::Make));
        let f = app.form.as_mut().unwrap();
        f.set_conflict("a/b");
        assert!(f.conflict_error().is_some());
        assert!(!app.enabled(Hit::Make));
        assert!(app.prepare_make().is_none());
        for tab in FormTab::ALL {
            app.set_tab(tab, false);
            let (cx, cy) = center(&hit_rect(&app.layout(), Hit::Make));
            assert_eq!(app.hit(cx, cy), None);
        }
    }

    #[test]
    fn 檔案類型的輸入框可以讀寫() {
        let mut app = app_with_form();
        app.user_typed(4, "App 2");
        assert_eq!(app.field_text(4), "App 2");
        assert!(!app.user_typed(5, ".haze"));
        assert_eq!(app.field_text(5), ".haze");
        assert_eq!(app.field_text(4), "App 2");
    }

    #[test]
    fn 其他分頁的檔案類型錯誤仍然不能製作() {
        let mut app = app_with_form();
        {
            let f = app.form.as_mut().unwrap();
            f.version = "1.0".into();
            f.id.user_edit("com.x.app");
        }
        assert!(app.enabled(Hit::Make));
        app.user_typed(5, ".exe");
        assert_eq!(app.tab, FormTab::App);
        assert!(!app.enabled(Hit::Make));
    }

    #[test]
    fn 設定檔的檔案類型填入欄位() {
        use builder::ScanFile;
        let scan = builder::Scan {
            source: PathBuf::from("Nope").join("app"),
            files: vec![ScanFile {
                path: "App.exe".into(),
                size: 1,
            }],
            total_bytes: 1,
            exes: vec!["App.exe".into()],
        };
        let cfg = builder::BuildConfig {
            readable_id: "com.x.app".into(),
            name: "App".into(),
            publisher: String::new(),
            copyright: String::new(),
            folder_name: "App".into(),
            conflict_folder_name: None,
            main_exe: "App.exe".into(),
            path_exe: None,
            desktop_shortcut: false,
            file_types: vec![
                payload::FileType {
                    ext: "haze".into(),
                    name: None,
                },
                payload::FileType {
                    ext: "hzt".into(),
                    name: None,
                },
            ],
            icon: IconSource::None,
            round_icon: false,
            aspect: builder::Aspect::Standard,
            background: None,
            background_dark: None,
            uninstall_background: Default::default(),
            arrow: builder::ArrowSource::Builtin,
            scope_default: payload::InstallScope::User,
            scope_locked: false,
            source: PathBuf::from("Nope").join("app"),
        };
        let mut app = new_app();
        app.finish_loading(Loaded {
            result: Ok((scan, Some((PathBuf::from("a.dew.json"), cfg)))),
        });
        assert_eq!(app.tab, FormTab::App);
        assert_eq!(app.field_text(5), ".haze, .hzt");
    }

    #[test]
    fn 設定檔的撞名時的名稱填入欄位() {
        use builder::ScanFile;
        let scan = builder::Scan {
            source: PathBuf::from("Nope").join("app"),
            files: vec![ScanFile {
                path: "App.exe".into(),
                size: 1,
            }],
            total_bytes: 1,
            exes: vec!["App.exe".into()],
        };
        let cfg = |conflict: Option<&str>| builder::BuildConfig {
            readable_id: "com.x.app".into(),
            name: "App".into(),
            publisher: String::new(),
            copyright: String::new(),
            folder_name: "App".into(),
            conflict_folder_name: conflict.map(str::to_string),
            main_exe: "App.exe".into(),
            path_exe: None,
            desktop_shortcut: false,
            file_types: Vec::new(),
            icon: IconSource::None,
            round_icon: false,
            aspect: builder::Aspect::Standard,
            background: None,
            background_dark: None,
            uninstall_background: Default::default(),
            arrow: builder::ArrowSource::Builtin,
            scope_default: payload::InstallScope::User,
            scope_locked: false,
            source: PathBuf::from("Nope").join("app"),
        };
        let mut app = new_app();
        app.finish_loading(Loaded {
            result: Ok((
                scan.clone(),
                Some((PathBuf::from("a.dew.json"), cfg(Some("App 2")))),
            )),
        });
        assert_eq!(app.tab, FormTab::App);
        assert_eq!(app.field_text(4), "App 2");
        app.reset();
        app.finish_loading(Loaded {
            result: Ok((scan.clone(), Some((PathBuf::from("a.dew.json"), cfg(None))))),
        });
        assert_eq!(app.field_text(4), "");
        app.finish_loading(Loaded {
            result: Ok((scan, None)),
        });
        assert_eq!(app.field_text(4), "");
    }

    #[test]
    fn 其他分頁點不到進階的開關() {
        let app = app_with_form();
        let hits = app.layout();
        let stops = app.tab_stops();
        for (hit, r) in [
            (Hit::Desktop, desktop_row()),
            (Hit::ScopeMachine, scope_machine_row()),
            (Hit::ScopeChangeable, scope_changeable_row()),
        ] {
            assert!(hits.iter().all(|(h, _)| *h != hit), "{hit:?}");
            assert!(!stops.contains(&Stop::Btn(hit)), "{hit:?}");
            let (cx, cy) = center(&r);
            assert_ne!(app.hit(cx, cy), Some(hit));
        }
    }

    #[test]
    fn 進階分頁的開關在欄位下面() {
        let hits = layout_with(Page::Form, 0, 1, FormTab::Advanced, Lang::ZhTw);
        let desktop = hit_rect(&hits, Hit::Desktop);
        let machine = hit_rect(&hits, Hit::ScopeMachine);
        let changeable = hit_rect(&hits, Hit::ScopeChangeable);
        assert_eq!(desktop, desktop_row());
        assert_eq!(desktop, rect(32.0, 326.0, 528.0, 350.0));
        assert_eq!(machine, scope_machine_row());
        assert_eq!(machine, rect(32.0, 358.0, 528.0, 382.0));
        assert_eq!(changeable, scope_changeable_row());
        assert_eq!(changeable, rect(32.0, 390.0, 528.0, 414.0));
        assert!(file_types_box().top > path_hint_rect().bottom);
        assert!(desktop.top > file_types_hint_rect().bottom);
        assert!(machine.top > desktop.bottom);
        assert!(changeable.top > machine.bottom);
        assert!(make_rect(form_dy(), Lang::ZhTw).top > changeable.bottom + 12.0);
        assert!(info_rect(form_dy(), Lang::ZhTw).top >= changeable.bottom + 12.0);
    }

    #[test]
    fn 點範圍開關會切換() {
        let mut app = app_with_form();
        app.set_tab(FormTab::Advanced, false);
        let click = |app: &mut App, hit: Hit| {
            let r = hit_rect(&app.layout(), hit);
            let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
            app.mouse_down(cx, cy);
            assert_eq!(app.pressed, Some(hit));
            assert_eq!(app.mouse_up(cx, cy), Some(hit));
        };
        click(&mut app, Hit::ScopeMachine);
        app.toggle_scope_machine();
        assert_eq!(
            app.form.as_ref().unwrap().scope_default(),
            InstallScope::Machine
        );
        assert_eq!(app.knob_machine.target, 1.0);
        click(&mut app, Hit::ScopeChangeable);
        app.toggle_scope_changeable();
        assert!(app.form.as_ref().unwrap().scope_locked());
        assert_eq!(app.knob_changeable.target, 0.0);
        // 再點一次收回
        click(&mut app, Hit::ScopeMachine);
        app.toggle_scope_machine();
        assert_eq!(
            app.form.as_ref().unwrap().scope_default(),
            InstallScope::User
        );
        assert_eq!(app.knob_machine.target, 0.0);
        click(&mut app, Hit::ScopeChangeable);
        app.toggle_scope_changeable();
        assert!(!app.form.as_ref().unwrap().scope_locked());
        assert_eq!(app.knob_changeable.target, 1.0);
    }

    #[test]
    fn 點桌面捷徑開關會切換() {
        let mut app = app_with_form();
        app.set_tab(FormTab::Advanced, false);
        let click = |app: &mut App, hit: Hit| {
            let r = hit_rect(&app.layout(), hit);
            let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
            app.mouse_down(cx, cy);
            assert_eq!(app.pressed, Some(hit));
            assert_eq!(app.mouse_up(cx, cy), Some(hit));
        };
        click(&mut app, Hit::Desktop);
        app.toggle_desktop();
        assert!(!app.form.as_ref().unwrap().desktop_shortcut());
        assert_eq!(app.knob_desktop.target, 0.0);
        click(&mut app, Hit::Desktop);
        app.toggle_desktop();
        assert!(app.form.as_ref().unwrap().desktop_shortcut());
        assert_eq!(app.knob_desktop.target, 1.0);
    }

    #[test]
    fn 減少動態時桌面捷徑開關直接到位() {
        let mut app = app_with_form();
        app.read_reduced = || true;
        app.toggle_desktop();
        assert!(!app.form.as_ref().unwrap().desktop_shortcut());
        assert_eq!(app.knob_desktop.target, 0.0);
        assert_eq!(app.knob_desktop.x, 0.0);
        app.toggle_desktop();
        assert!(app.form.as_ref().unwrap().desktop_shortcut());
        assert_eq!(app.knob_desktop.target, 1.0);
        assert_eq!(app.knob_desktop.x, 1.0);
    }

    #[test]
    fn 按住桌面捷徑開關時只有它拉長() {
        let mut app = app_with_form();
        app.set_tab(FormTab::Advanced, false);
        let r = hit_rect(&app.layout(), Hit::Desktop);
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        app.mouse_move(cx, cy);
        assert_eq!(app.hover, Some(Hit::Desktop));
        assert_eq!(app.lift.target, 0.0, "只是滑過還不拉長");
        app.mouse_down(cx, cy);
        assert_eq!(app.pressed, Some(Hit::Desktop));
        run_for(&mut app, 0.3);
        assert_eq!(app.lift.target, 1.0);
        app.lift.settle();
        assert_eq!(app.switch_stretch(Hit::Desktop), 1.0);
        assert_eq!(app.switch_stretch(Hit::ScopeMachine), 0.0);
        assert_eq!(app.switch_stretch(Hit::ScopeChangeable), 0.0);
        assert_eq!(app.switch_stretch(Hit::Round), 0.0);
        assert_eq!(app.mouse_up(cx, cy), Some(Hit::Desktop));
        assert_eq!(app.lift.target, 0.0);
        assert_eq!(
            app.switch_stretch(Hit::Desktop),
            1.0,
            "放開後開始縮回，還沒跑彈簧前仍是拉長的"
        );
        assert_eq!(app.switch_stretch(Hit::ScopeMachine), 0.0);
        assert_eq!(app.switch_stretch(Hit::ScopeChangeable), 0.0);
        assert_eq!(app.switch_stretch(Hit::Round), 0.0);
    }

    #[test]
    fn 按住開關時只有那一個拉長() {
        let mut app = app_with_form();
        app.set_tab(FormTab::Advanced, false);
        let r = hit_rect(&app.layout(), Hit::ScopeMachine);
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        app.mouse_move(cx, cy);
        assert_eq!(app.hover, Some(Hit::ScopeMachine));
        assert_eq!(app.lift.target, 0.0, "只是滑過還不拉長");
        app.mouse_down(cx, cy);
        assert_eq!(app.pressed, Some(Hit::ScopeMachine));
        run_for(&mut app, 0.3);
        assert_eq!(app.lift.target, 1.0);
        // 讓彈簧直接到位：只有按著的那一個有拉長量
        app.lift.settle();
        assert_eq!(app.switch_stretch(Hit::ScopeMachine), 1.0);
        assert_eq!(app.switch_stretch(Hit::ScopeChangeable), 0.0);
        assert_eq!(app.switch_stretch(Hit::Round), 0.0);
        assert_eq!(app.mouse_up(cx, cy), Some(Hit::ScopeMachine));
        assert_eq!(app.lift.target, 0.0);
        assert_eq!(
            app.switch_stretch(Hit::ScopeMachine),
            1.0,
            "放開後開始縮回，還沒跑彈簧前仍是拉長的"
        );
        assert_eq!(app.switch_stretch(Hit::ScopeChangeable), 0.0);
        assert_eq!(app.switch_stretch(Hit::Round), 0.0);
    }

    #[test]
    fn 放開開關後圓鈕仍然縮回() {
        let mut app = app_with_form();
        app.set_tab(FormTab::Advanced, false);
        let r = hit_rect(&app.layout(), Hit::ScopeMachine);
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        app.mouse_down(cx, cy);
        assert_eq!(app.pressed, Some(Hit::ScopeMachine));
        run_for(&mut app, 0.5);
        assert_eq!(app.mouse_up(cx, cy), Some(Hit::ScopeMachine));
        assert_eq!(app.lift_hit, Some(Hit::ScopeMachine));
        assert_eq!(app.lift.target, 0.0);
        run_for(&mut app, 1.0 / 60.0);
        let x = app.switch_stretch(Hit::ScopeMachine);
        assert!(x > 0.0 && x < 1.0, "逐漸縮回：{x}");
    }

    #[test]
    fn 設定檔的範圍設定決定開關位置() {
        use builder::ScanFile;
        let scan = builder::Scan {
            source: PathBuf::from("Nope").join("app"),
            files: vec![ScanFile {
                path: "App.exe".into(),
                size: 1,
            }],
            total_bytes: 1,
            exes: vec!["App.exe".into()],
        };
        let cfg = |scope_default: InstallScope, scope_locked: bool| builder::BuildConfig {
            readable_id: "com.x.app".into(),
            name: "App".into(),
            publisher: String::new(),
            copyright: String::new(),
            folder_name: "App".into(),
            conflict_folder_name: None,
            main_exe: "App.exe".into(),
            path_exe: None,
            desktop_shortcut: false,
            file_types: Vec::new(),
            icon: IconSource::None,
            round_icon: false,
            aspect: builder::Aspect::Standard,
            background: None,
            background_dark: None,
            uninstall_background: Default::default(),
            arrow: builder::ArrowSource::Builtin,
            scope_default,
            scope_locked,
            source: PathBuf::from("Nope").join("app"),
        };
        for (scope_default, scope_locked, want_machine, want_changeable) in [
            (InstallScope::Machine, false, 1.0, 1.0),
            (InstallScope::User, true, 0.0, 0.0),
        ] {
            let mut app = new_app();
            app.finish_loading(Loaded {
                result: Ok((
                    scan.clone(),
                    Some((
                        PathBuf::from("a.dew.json"),
                        cfg(scope_default, scope_locked),
                    )),
                )),
            });
            assert_eq!(app.knob_machine.x, want_machine);
            assert_eq!(app.knob_changeable.x, want_changeable);
        }
    }

    #[test]
    fn 設定檔的桌面捷徑決定開關位置() {
        use builder::ScanFile;
        let scan = builder::Scan {
            source: PathBuf::from("Nope").join("app"),
            files: vec![ScanFile {
                path: "App.exe".into(),
                size: 1,
            }],
            total_bytes: 1,
            exes: vec!["App.exe".into()],
        };
        let cfg = |desktop_shortcut: bool| builder::BuildConfig {
            readable_id: "com.x.app".into(),
            name: "App".into(),
            publisher: String::new(),
            copyright: String::new(),
            folder_name: "App".into(),
            conflict_folder_name: None,
            main_exe: "App.exe".into(),
            path_exe: None,
            desktop_shortcut,
            file_types: Vec::new(),
            icon: IconSource::None,
            round_icon: false,
            aspect: builder::Aspect::Standard,
            background: None,
            background_dark: None,
            uninstall_background: Default::default(),
            arrow: builder::ArrowSource::Builtin,
            scope_default: InstallScope::User,
            scope_locked: false,
            source: PathBuf::from("Nope").join("app"),
        };
        let mut app = new_app();
        app.finish_loading(Loaded {
            result: Ok((scan.clone(), Some((PathBuf::from("a.dew.json"), cfg(true))))),
        });
        assert_eq!(app.knob_desktop.x, 1.0);
        app.reset();
        app.finish_loading(Loaded {
            result: Ok((
                scan.clone(),
                Some((PathBuf::from("a.dew.json"), cfg(false))),
            )),
        });
        assert_eq!(app.knob_desktop.x, 0.0);
        app.reset();
        app.finish_loading(Loaded {
            result: Ok((scan, None)),
        });
        assert_eq!(app.knob_desktop.x, 1.0);
    }

    #[test]
    fn 新的表單允許在安裝時變更範圍() {
        let app = app_with_form();
        assert!(!app.form.as_ref().unwrap().scope_locked());
        assert_eq!(app.knob_changeable.x, 1.0);
    }

    fn factory() -> IDWriteFactory {
        // SAFETY: 建 DirectWrite 工廠的一般呼叫
        unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap()
    }

    const PAGES: [Page; 6] = [
        Page::Empty,
        Page::Loading,
        Page::Form,
        Page::Working,
        Page::Done,
        Page::Failed,
    ];

    #[test]
    fn 按鈕在四種語言都不重疊也不超出視窗() {
        for lang in Lang::ALL {
            for page in PAGES {
                for tab in FormTab::ALL {
                    let height = page_height(page);
                    for (note, lines) in [(0, 1), (1, 2), (2, 3)] {
                        let hits = layout_with(page, note, lines, tab, lang);
                        for (i, (ha, a)) in hits.iter().enumerate() {
                            assert!(
                                a.left >= 0.0 && a.right <= W && a.top >= 0.0 && a.bottom <= height,
                                "{lang:?} {page:?}：{ha:?} 超出視窗"
                            );
                            for (hb, b) in &hits[i + 1..] {
                                assert!(!overlap(a, b), "{lang:?} {page:?}：{ha:?} 跟 {hb:?} 重疊");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn 按鈕放得下文字() {
        let dw = factory();
        let mut bad = Vec::new();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            for page in PAGES {
                for (hit, r) in layout_with(page, 0, 1, FormTab::App, lang) {
                    let label = match hit {
                        Hit::PickConfig => texts::PICK_CONFIG,
                        Hit::PickFolder => texts::WELCOME_FOLDER,
                        Hit::Settings => texts::SETTINGS,
                        Hit::IconPng => texts::PICK_ICON,
                        Hit::IconExe => texts::USE_EXE_ICON,
                        Hit::Reset => texts::BACK,
                        Hit::ChangeFolder => texts::CHANGE_FOLDER,
                        Hit::Make => texts::MAKE,
                        Hit::Again => LABEL_AGAIN,
                        Hit::Reveal => LABEL_REVEAL,
                        Hit::Back => LABEL_BACK,
                        _ => continue,
                    }
                    .get(lang);
                    let need = text::measure(&dw, label, &fonts.button, 10_000.0).0 + 16.0;
                    if need > width(&r) {
                        bad.push(format!("{lang:?} {label}：需要 {need}，只有 {}", width(&r)));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn 一行的文字放得下() {
        let dw = factory();
        let mut bad = Vec::new();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let row = |r: D2D_RECT_F| r.right - (r.left + 50.0);
            let mut items = vec![
                (
                    texts::VERSION_NOT_COMPARABLE,
                    &fonts.hint,
                    width(&version_hint_rect()),
                ),
                (texts::ROUND, &fonts.field, ROUND_R - ROUND_X),
                (texts::DESKTOP_SHORTCUT, &fonts.field, row(desktop_row())),
                (texts::SCOPE_MACHINE, &fonts.field, row(scope_machine_row())),
                (
                    texts::SCOPE_CHANGE,
                    &fonts.field,
                    row(scope_changeable_row()),
                ),
                (texts::NO_ICON, &fonts.note, width(&note_rect())),
                (texts::EXE_NO_ICON, &fonts.note, width(&note_rect())),
                (texts::ICON_UNREADABLE, &fonts.note, width(&note_rect())),
                (texts::FIELD_MAIN, &fonts.label, FIELD_R - FIELD_X),
                (texts::FIELD_CONFLICT, &fonts.label, ADV_R - ADV_X),
                (texts::FIELD_PATH, &fonts.label, ADV_R - ADV_X),
                (texts::FIELD_FILE_TYPES, &fonts.label, ADV_R - ADV_X),
                // 框內左邊留 10，右邊扣掉箭頭的 32
                (texts::PATH_NONE, &fonts.field, width(&path_box()) - 42.0),
                (
                    texts::FILE_TYPES_EXAMPLE,
                    &fonts.field,
                    width(&file_types_edit_rect()),
                ),
            ];
            for (label, _) in FIELDS {
                items.push((label, &fonts.label, FIELD_R - FIELD_X));
            }
            for (item, format, room) in items {
                let s = item.get(lang);
                let need = text::measure(&dw, s, format, 10_000.0).0;
                if need > room {
                    bad.push(format!("{lang:?} {s}：需要 {need}，只有 {room}"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn 可讀_id_的提示不超過兩行() {
        use builder::IdError;
        let dw = factory();
        let mut bad = Vec::new();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let room = width(&hint_rect());
            let (_, one) = text::measure(&dw, "Ag字", &fonts.hint, room);
            let mut shown = vec![
                texts::ID_HINT_EMPTY.get(lang).to_string(),
                texts::ID_HINT.get(lang).to_string(),
            ];
            shown.extend(
                [
                    IdError::Empty,
                    IdError::TooShort,
                    IdError::TooLong,
                    IdError::BadChar('_'),
                    IdError::NoDot,
                    IdError::BadEdge,
                    IdError::DoubleDot,
                ]
                .iter()
                .map(|e| id_message(e, lang)),
            );
            for s in shown {
                let h = text::measure(&dw, &s, &fonts.hint, room).1;
                if h > one * 2.0 + 0.5 {
                    let widest = s
                        .lines()
                        .map(|l| text::measure(&dw, l, &fonts.hint, 10_000.0).0)
                        .fold(0.0, f32::max);
                    bad.push(format!(
                        "{lang:?} {s}：高 {h}（一行 {one}），最長的一段寬 {widest}，欄寬 {room}"
                    ));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// 一個有表單的 App，來源資料夾有指定的執行檔，設定檔的 `path_exe` 是 `path_exe`。
    fn app_with_path(exes: &[&str], path_exe: Option<&str>) -> App {
        use builder::ScanFile;
        let source = PathBuf::from("Nope").join("app");
        let scan = builder::Scan {
            source: source.clone(),
            files: exes
                .iter()
                .map(|p| ScanFile {
                    path: (*p).to_string(),
                    size: 1,
                })
                .collect(),
            total_bytes: exes.len() as u64,
            exes: exes.iter().map(|p| (*p).to_string()).collect(),
        };
        let config = path_exe.map(|p| {
            let config = BuildConfig {
                readable_id: "com.x.app".into(),
                name: "App".into(),
                publisher: String::new(),
                copyright: String::new(),
                folder_name: "App".into(),
                conflict_folder_name: None,
                main_exe: "App.exe".into(),
                path_exe: Some(p.to_string()),
                desktop_shortcut: false,
                file_types: Vec::new(),
                icon: IconSource::None,
                round_icon: false,
                aspect: builder::Aspect::Standard,
                background: None,
                background_dark: None,
                uninstall_background: Default::default(),
                arrow: builder::ArrowSource::Builtin,
                scope_default: InstallScope::User,
                scope_locked: false,
                source,
            };
            (PathBuf::from("a.dew.json"), config)
        });
        let mut app = new_app();
        app.finish_loading(Loaded {
            result: Ok((scan, config)),
        });
        app.view_h = form_height();
        app
    }

    fn path_of(app: &App) -> Option<&str> {
        app.form.as_ref().unwrap().path_exe()
    }

    #[test]
    fn 選擇加入_path_的執行檔() {
        let mut app = app_with_path(&["App.exe", "bin/Tool.exe"], None);
        app.choose_path(1);
        assert_eq!(path_of(&app), Some("App.exe"));
        app.choose_path(2);
        assert_eq!(path_of(&app), Some("bin/Tool.exe"));
        app.choose_path(3);
        assert_eq!(path_of(&app), Some("bin/Tool.exe"), "超出範圍不做任何事");
        app.choose_path(0);
        assert_eq!(path_of(&app), None);
    }

    #[test]
    fn 開啟設定檔時_path_exe_填入欄位() {
        for path_exe in ["App.exe", "gone.exe"] {
            let app = app_with_path(&["App.exe"], Some(path_exe));
            assert_eq!(path_of(&app), Some(path_exe));
            assert_eq!(app.tab, FormTab::App, "{path_exe}");
        }
    }

    #[test]
    fn 沒有執行檔時_path_選單不能按_有舊值時可以按() {
        let mut app = app_with_path(&[], None);
        app.set_tab(FormTab::Advanced, false);
        assert!(!app.enabled(Hit::PathExe));
        assert!(!app.tab_stops().contains(&Stop::Btn(Hit::PathExe)));
        let (x, y) = center(&path_box());
        assert_eq!(app.hit(x, y), None);

        let mut app = app_with_path(&[], Some("gone.exe"));
        app.set_tab(FormTab::Advanced, false);
        assert!(app.enabled(Hit::PathExe));
        assert_eq!(app.hit(x, y), Some(Hit::PathExe));
        app.choose_path(0);
        assert_eq!(path_of(&app), None);
        assert!(!app.enabled(Hit::PathExe));
    }

    fn recent_list(n: usize) -> Vec<Recent> {
        (0..n)
            .map(|i| Recent {
                path: PathBuf::from(format!("C:\\範例\\專案{i}\\App{i}.dew.json")),
                name: format!("App {i}"),
            })
            .collect()
    }

    /// 歡迎頁上有 `n` 筆最近使用的 App。
    fn welcome_app(n: usize) -> App {
        let mut app = new_app();
        app.set_recent(recent_list(n));
        app
    }

    fn center(r: &D2D_RECT_F) -> (f32, f32) {
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }

    #[test]
    fn 歡迎頁的項目在視窗內且不重疊() {
        for lang in Lang::ALL {
            for n in [0, 1, 6] {
                let mut items = vec![
                    ("圖示".to_string(), welcome::logo_rect()),
                    ("名稱".to_string(), welcome::name_rect()),
                    ("標籤".to_string(), welcome::recent_label_rect()),
                    ("說明".to_string(), welcome::hint_rect()),
                ];
                items.extend(
                    welcome::layout(n, false, lang, &UpdateState::Newer("0.2.0".into()))
                        .into_iter()
                        .map(|(h, r)| (format!("{h:?}"), r)),
                );
                if n == 0 {
                    items.push(("空清單".to_string(), welcome::list_rect()));
                }
                let items: Vec<(&str, D2D_RECT_F)> =
                    items.iter().map(|(n, r)| (n.as_str(), *r)).collect();
                check_block(&format!("歡迎頁 {lang:?} {n}"), &items);
            }
            let panel = welcome::panel_rect();
            let items = [
                ("標題", welcome::panel_title_rect()),
                ("語言", welcome::language_label_rect()),
                ("下拉", welcome::language_rect()),
                ("自動檢查", welcome::auto_update_row()),
                ("版本", welcome::version_rect()),
                ("檢查更新", welcome::check_update_rect(lang)),
                ("檢查結果", welcome::update_result_rect()),
                ("儲存失敗", welcome::save_failed_rect(lang)),
                ("完成", welcome::done_rect(lang)),
            ];
            check_block("設定面板", &items);
            // 開關那一列包含文字和軌道，這兩個另外檢查
            let parts = [
                ("自動檢查的文字", welcome::auto_update_label_rect()),
                ("軌道", welcome::auto_update_track()),
            ];
            check_block("開關列", &parts);
            let row = welcome::auto_update_row();
            for (name, r) in parts {
                assert!(
                    r.left >= row.left
                        && r.right <= row.right
                        && r.top >= row.top
                        && r.bottom <= row.bottom,
                    "{name} 超出開關那一列"
                );
            }
            for (name, r) in items {
                assert!(
                    r.left >= panel.left
                        && r.right <= panel.right
                        && r.top >= panel.top
                        && r.bottom <= panel.bottom,
                    "{lang:?} {name} 超出面板"
                );
            }
        }
        assert_eq!(welcome::row_rect(5).bottom, 360.0);
    }

    #[test]
    fn 歡迎頁的文字放得下() {
        let dw = factory();
        let mut bad = Vec::new();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let w = |r: D2D_RECT_F| width(&r);
            let dropdown = w(welcome::language_rect()) - 42.0;
            let mut items = vec![
                (
                    texts::WELCOME_FOLDER.get(lang),
                    &fonts.button,
                    w(welcome::folder_rect()) - 16.0,
                ),
                (
                    texts::PICK_CONFIG.get(lang),
                    &fonts.button,
                    w(welcome::config_rect()) - 16.0,
                ),
                (
                    texts::SETTINGS.get(lang),
                    &fonts.button,
                    w(welcome::settings_rect()) - 16.0,
                ),
                (
                    texts::RECENT.get(lang),
                    &fonts.label,
                    w(welcome::recent_label_rect()),
                ),
                (
                    texts::RECENT_EMPTY.get(lang),
                    &fonts.body,
                    w(welcome::list_rect()),
                ),
                (
                    texts::SETTINGS.get(lang),
                    &fonts.title,
                    w(welcome::panel_title_rect()),
                ),
                (
                    texts::LANGUAGE.get(lang),
                    &fonts.field,
                    w(welcome::language_label_rect()),
                ),
                (
                    texts::DONE.get(lang),
                    &fonts.button,
                    w(welcome::done_rect(lang)) - 16.0,
                ),
                (
                    texts::SETTINGS_SAVE_FAILED.get(lang),
                    &fonts.label,
                    w(welcome::save_failed_rect(lang)),
                ),
                (
                    texts::UPDATE_OPEN_FAILED.get(lang),
                    &fonts.label,
                    w(welcome::save_failed_rect(lang)),
                ),
                (
                    texts::AUTO_UPDATE.get(lang),
                    &fonts.field,
                    w(welcome::auto_update_label_rect()),
                ),
                (
                    texts::CHECK_UPDATE.get(lang),
                    &fonts.button,
                    w(welcome::check_update_rect(lang)) - 16.0,
                ),
                (
                    texts::OPEN_DOWNLOAD.get(lang),
                    &fonts.button,
                    w(welcome::open_download_rect(lang)) - 16.0,
                ),
            ];
            let version = texts::VERSION_LABEL.fill(lang, &[("v", env!("CARGO_PKG_VERSION"))]);
            // 版本文字靠左，實際的右緣不可以碰到右邊的按鈕
            let version_right = welcome::version_rect().left
                + text::measure(&dw, &version, &fonts.field, 10_000.0).0;
            let button = welcome::open_download_rect(lang);
            if version_right > button.left {
                bad.push(format!(
                    "{lang:?} 版本文字的右緣 {version_right} 超過按鈕的左緣 {}",
                    button.left
                ));
            }
            items.push((&version, &fonts.field, w(welcome::version_rect())));
            let results = [
                UpdateState::Checking,
                UpdateState::Latest,
                UpdateState::Failed,
                UpdateState::Newer("10.20.30".into()),
            ]
            .map(|s| welcome::update_text(&s, lang).unwrap());
            for s in &results {
                items.push((s, &fonts.label, w(welcome::update_result_rect())));
            }
            // 歡迎頁的新版本。更長的版本號由文字格式截斷並加上「…」
            let link = welcome::update_text(&UpdateState::Newer("0.10.0".into()), lang).unwrap();
            items.push((&link, &fonts.button, w(welcome::download_rect()) - 4.0));
            for choice in welcome::LANG_CHOICES {
                items.push((welcome::choice_label(choice, lang), &fonts.field, dropdown));
            }
            for (s, format, room) in items {
                let need = text::measure(&dw, s, format, 10_000.0).0;
                if need > room {
                    bad.push(format!("{lang:?} {s}：需要 {need}，只有 {room}"));
                }
            }
            let r = welcome::hint_rect();
            let (_, one) = text::measure(&dw, "Ag字", &fonts.hint, width(&r));
            for s in [
                texts::WELCOME_DROP_HINT.get(lang).to_string(),
                texts::RECENT_MISSING.fill(lang, &[("p", "Haze.dew.json")]),
            ] {
                let h = text::measure(&dw, &s, &fonts.hint, width(&r)).1;
                if h > one * 2.0 + 0.5 || h > r.bottom - r.top {
                    bad.push(format!("{lang:?} {s}：高 {h}（一行 {one}）"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn 歡迎視窗的中文說明只有一行() {
        let dw = factory();
        for lang in [Lang::ZhTw, Lang::ZhCn] {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let s = texts::WELCOME_DROP_HINT.get(lang);
            let need = text::measure(&dw, s, &fonts.hint, 10_000.0).0;
            let room = width(&welcome::hint_rect());
            println!("{lang:?} {s}：寬 {need}，欄寬 {room}");
            assert!(need <= room, "{lang:?} {s}：需要 {need}，只有 {room}");
        }
    }

    #[test]
    fn 點選清單回傳對應的項目() {
        let mut app = welcome_app(6);
        for i in 0..6 {
            let (x, y) = center(&welcome::row_rect(i));
            app.mouse_down(x, y);
            assert_eq!(app.mouse_up(x, y), Some(Hit::Recent(i)));
        }
        let first = welcome::row_rect(0);
        let last = welcome::row_rect(5);
        for (x, y) in [
            (300.0, first.top - 1.0),
            (300.0, last.bottom + 1.0),
            (first.left - 1.0, first.top + 1.0),
            (first.right + 1.0, first.top + 1.0),
        ] {
            assert_eq!(app.hit(x, y), None, "{x} {y}");
        }
        // 只有兩筆時，第三列的位置點不到東西
        let app = welcome_app(2);
        let (x, y) = center(&welcome::row_rect(2));
        assert_eq!(app.hit(x, y), None);
    }

    #[test]
    fn 面板開啟時後面的按鈕沒有反應() {
        let mut app = welcome_app(6);
        let behind = app.layout();
        app.open_settings();
        assert!(!app.accepts_input());
        for (hit, r) in behind {
            let (x, y) = center(&r);
            assert_ne!(app.hit(x, y), Some(hit), "{hit:?}");
        }
        app.close_settings(false);
        assert!(app.accepts_input());
    }

    #[test]
    fn 面板以外的地方會關閉面板() {
        let mut app = welcome_app(0);
        app.open_settings();
        let p = welcome::panel_rect();
        // 面板內的空白處
        assert_eq!(app.hit(p.left + 4.0, p.top + 4.0), None);
        for (x, y) in [(1.0, 1.0), (p.right + 1.0, p.top), (300.0, p.bottom + 1.0)] {
            app.mouse_down(x, y);
            assert_eq!(app.mouse_up(x, y), Some(Hit::Backdrop), "{x} {y}");
        }
        // 在面板裡按下、外面放開不算
        let (x, y) = center(&welcome::language_rect());
        app.mouse_down(x, y);
        assert_eq!(app.mouse_up(1.0, 1.0), None);
        app.close_settings(false);
        assert_eq!(app.hit(1.0, 1.0), None);
    }

    #[test]
    fn 鍵盤順序() {
        let mut app = welcome_app(2);
        let order = [
            Stop::Btn(Hit::PickFolder),
            Stop::Btn(Hit::PickConfig),
            Stop::Btn(Hit::Settings),
            Stop::Btn(Hit::Recent(0)),
            Stop::Btn(Hit::Recent(1)),
        ];
        assert_eq!(app.tab_stops(), order);
        let mut cur = None;
        for want in order.into_iter().chain([order[0]]) {
            cur = app.next_stop(cur, false);
            assert_eq!(cur, Some(want));
        }
        assert_eq!(app.next_stop(cur, true), Some(order[4]));
        assert_eq!(app.next_stop(None, true), Some(order[4]));

        // 方向鍵只在清單中移動，到頭尾停住
        app.kfocus = Some(Hit::Settings);
        assert!(!app.arrow(false));
        app.kfocus = Some(Hit::Recent(0));
        assert!(app.arrow(false));
        assert_eq!(app.kfocus, Some(Hit::Recent(1)));
        assert!(app.arrow(false));
        assert_eq!(app.kfocus, Some(Hit::Recent(1)));
        assert!(app.arrow(true));
        assert!(app.arrow(true));
        assert_eq!(app.kfocus, Some(Hit::Recent(0)));

        // 面板開啟時只有語言欄位和「完成」
        app.kfocus = Some(Hit::Settings);
        app.open_settings();
        assert_eq!(app.kfocus, Some(Hit::Language));
        assert_eq!(
            app.tab_stops(),
            [
                Stop::Btn(Hit::Language),
                Stop::Btn(Hit::AutoUpdate),
                Stop::Btn(Hit::CheckUpdate),
                Stop::Btn(Hit::Done)
            ]
        );
        assert_eq!(app.primary(), Some(Hit::Done));
        app.close_settings(true);
        assert_eq!(app.kfocus, Some(Hit::Settings), "焦點回到「設定」");
        // 用滑鼠打開和關閉時不畫焦點框
        app.kfocus = None;
        app.open_settings();
        app.close_settings(false);
        assert_eq!(app.kfocus, None);
    }

    #[test]
    fn 更換語言後清除舊的錯誤() {
        let mut app = welcome_app(0);
        app.reject("舊的錯誤");
        app.open_settings();
        app.save_failed = true;
        app.set_language(LangChoice::Fixed(Lang::Ja));
        assert_eq!(app.lang, Lang::Ja);
        assert_eq!(app.lang_choice, LangChoice::Fixed(Lang::Ja));
        assert_eq!(app.error, None);
        assert!(!app.save_failed);
        assert!(app.settings_open, "面板留著");
    }

    #[test]
    fn 設定檔的位置只顯示上層資料夾和檔名() {
        for (path, want) in [
            ("C:\\a\\b\\專案\\Haze.dew.json", "專案\\Haze.dew.json"),
            ("C:\\Haze.dew.json", "C:\\Haze.dew.json"),
            (
                "\\\\server\\share\\Haze.dew.json",
                "\\\\server\\share\\Haze.dew.json",
            ),
            ("Haze.dew.json", "Haze.dew.json"),
        ] {
            assert_eq!(welcome::location(Path::new(path)), want, "{path}");
        }
    }

    #[test]
    fn 面板淡入淡出() {
        let mut app = welcome_app(0);
        let t0 = Instant::now();
        app.open_settings();
        assert!(app.animating());
        app.step_dt(PANEL_FADE / 3.0, t0);
        assert!(app.panel > 0.0 && app.panel < 1.0);
        app.step_dt(PANEL_FADE, t0);
        assert_eq!(app.panel, 1.0);
        app.close_settings(false);
        app.step_dt(PANEL_FADE, t0);
        assert_eq!(app.panel, 0.0);
        // 減少動態時直接切換
        app.read_reduced = || true;
        app.open_settings();
        assert_eq!(app.panel, 1.0);
        app.close_settings(false);
        assert_eq!(app.panel, 0.0);
    }

    #[test]
    fn 清單換掉時沿用圖示() {
        let mut app = welcome_app(2);
        let path = app.recent[1].path.clone();
        app.set_recent_icon(&path, Some(vec![1]));
        app.kfocus = Some(Hit::Recent(1));
        app.set_recent(recent_list(2));
        assert_eq!(app.recent[1].icon, Some(vec![1]));
        app.forget_recent(&path);
        assert_eq!(app.recent.len(), 1);
        assert_eq!(app.kfocus, None, "焦點指到的列不在了");
    }

    fn newer(v: &str) -> std::result::Result<Checked, CheckError> {
        Ok(Checked::Newer(v.into()))
    }

    const FAIL: std::result::Result<Checked, CheckError> = Err(CheckError::Network(0));

    /// 每一種檢查更新的狀態。
    fn update_states() -> [UpdateState; 5] {
        [
            UpdateState::Idle,
            UpdateState::Checking,
            UpdateState::Latest,
            UpdateState::Failed,
            UpdateState::Newer("0.2.0".into()),
        ]
    }

    #[test]
    fn 檢查更新的結果依照自動或手動決定狀態() {
        let found = UpdateState::Newer("0.2.0".into());
        for (manual, result, want) in [
            (false, newer("0.2.0"), found.clone()),
            (true, newer("0.2.0"), found.clone()),
            (false, Ok(Checked::Latest), UpdateState::Idle),
            (true, Ok(Checked::Latest), UpdateState::Latest),
            (false, FAIL, UpdateState::Idle),
            (true, FAIL, UpdateState::Failed),
        ] {
            // 從每一種不是檢查中、也沒有新版本的狀態開始
            for start in [UpdateState::Idle, UpdateState::Latest, UpdateState::Failed] {
                let mut app = welcome_app(0);
                app.update = start;
                assert!(app.begin_update_check(manual));
                assert_eq!(app.update, UpdateState::Checking);
                app.finish_update_check(result.clone());
                assert_eq!(app.update, want, "{manual} {result:?}");
            }
        }
    }

    #[test]
    fn 自動檢查進行中按下手動檢查會顯示結果() {
        for (result, want) in [
            (Ok(Checked::Latest), UpdateState::Latest),
            (FAIL, UpdateState::Failed),
            (newer("0.2.0"), UpdateState::Newer("0.2.0".into())),
        ] {
            let mut app = welcome_app(0);
            assert!(app.begin_update_check(false));
            assert!(!app.begin_update_check(true), "不重複查詢");
            // 之後的自動檢查不可以把手動的要求蓋掉
            assert!(!app.begin_update_check(false));
            app.finish_update_check(result);
            assert_eq!(app.update, want);
        }
    }

    #[test]
    fn 已經有新版本時檢查的結果() {
        let old = UpdateState::Newer("0.2.0".into());
        for (manual, result, want) in [
            (true, FAIL, old.clone()),
            (false, FAIL, old.clone()),
            (true, newer("0.3.0"), UpdateState::Newer("0.3.0".into())),
            (true, Ok(Checked::Latest), UpdateState::Latest),
            (false, Ok(Checked::Latest), UpdateState::Idle),
        ] {
            let mut app = welcome_app(0);
            app.update = old.clone();
            assert!(app.begin_update_check(manual));
            app.finish_update_check(result.clone());
            assert_eq!(app.update, want, "{manual} {result:?}");
        }
        // 記住的版本只用一次
        let mut app = welcome_app(0);
        app.update = old.clone();
        app.begin_update_check(true);
        app.finish_update_check(Ok(Checked::Latest));
        app.begin_update_check(true);
        app.finish_update_check(FAIL);
        assert_eq!(app.update, UpdateState::Failed);
    }

    #[test]
    fn 沒有開始就收到的檢查結果忽略() {
        for start in update_states() {
            if start == UpdateState::Checking {
                continue;
            }
            for result in [newer("9.0.0"), Ok(Checked::Latest), FAIL] {
                let mut app = welcome_app(0);
                app.update = start.clone();
                app.finish_update_check(result);
                assert_eq!(app.update, start);
            }
        }
    }

    #[test]
    fn 開啟面板時清除上一次的檢查結果() {
        for start in update_states() {
            let mut app = welcome_app(0);
            app.update = start.clone();
            app.open_settings();
            let want = match start {
                UpdateState::Latest | UpdateState::Failed => UpdateState::Idle,
                other => other,
            };
            assert_eq!(app.update, want);
        }
        // 換語言不改變狀態
        let mut app = welcome_app(0);
        app.update = UpdateState::Failed;
        app.set_language(LangChoice::Fixed(Lang::Ja));
        assert_eq!(app.update, UpdateState::Failed);
    }

    #[test]
    fn 兩種頁面在每一種狀態的版面和_tab_順序() {
        for state in update_states() {
            let found = matches!(state, UpdateState::Newer(_));
            let mut app = welcome_app(1);
            app.update = state.clone();

            let mut page = vec![Hit::PickFolder, Hit::PickConfig, Hit::Settings];
            if found {
                page.push(Hit::Download);
            }
            page.push(Hit::Recent(0));
            let hits: Vec<Hit> = app.layout().into_iter().map(|(h, _)| h).collect();
            assert_eq!(hits, page, "{state:?}");
            let mut order = vec![Hit::PickFolder, Hit::PickConfig];
            if found {
                order.push(Hit::Download);
            }
            order.extend([Hit::Settings, Hit::Recent(0)]);
            let order: Vec<Stop> = order.into_iter().map(Stop::Btn).collect();
            assert_eq!(app.tab_stops(), order, "{state:?}");
            let (x, y) = center(&welcome::download_rect());
            assert_eq!(app.hit(x, y), found.then_some(Hit::Download), "{state:?}");

            // 直接開啟面板，不經過會清除結果的 `open_settings`
            app.settings_open = true;
            let action = if found {
                Hit::Download
            } else {
                Hit::CheckUpdate
            };
            let mut panel = vec![Hit::Language, Hit::AutoUpdate, action, Hit::Done];
            let hits: Vec<Hit> = app.layout().into_iter().map(|(h, _)| h).collect();
            assert_eq!(hits, panel, "{state:?}");
            if state == UpdateState::Checking {
                panel.retain(|h| *h != Hit::CheckUpdate);
            }
            let order: Vec<Stop> = panel.into_iter().map(Stop::Btn).collect();
            assert_eq!(app.tab_stops(), order, "{state:?}");
            // 面板開啟時歡迎頁的位置不能點
            assert_ne!(app.hit(x, y), Some(Hit::Download), "{state:?}");
            let (x, y) = center(&welcome::open_download_rect(app.lang));
            if found {
                assert_eq!(app.hit(x, y), Some(Hit::Download), "{state:?}");
            }
            let (x, y) = center(&welcome::update_result_rect());
            assert_eq!(app.hit(x, y), None, "{state:?}");
        }
    }

    #[test]
    fn 查到新版本時焦點移到開啟下載頁() {
        for (result, want) in [
            (newer("0.2.0"), Hit::Download),
            (Ok(Checked::Latest), Hit::CheckUpdate),
            (FAIL, Hit::CheckUpdate),
        ] {
            let mut app = welcome_app(0);
            app.open_settings();
            app.kfocus = Some(Hit::CheckUpdate);
            app.begin_update_check(true);
            app.finish_update_check(result);
            assert_eq!(app.kfocus, Some(want));
            assert!(app.tab_stops().contains(&Stop::Btn(want)));
        }
        // 再檢查一次時，「開啟下載頁」換回「檢查更新」，焦點跟著回去
        let mut app = welcome_app(0);
        app.open_settings();
        app.update = UpdateState::Newer("0.2.0".into());
        app.kfocus = Some(Hit::Download);
        app.begin_update_check(true);
        assert_eq!(app.kfocus, Some(Hit::CheckUpdate));
        // 面板關閉時焦點不變
        for focus in [Hit::CheckUpdate, Hit::Download] {
            let mut app = welcome_app(0);
            app.kfocus = Some(focus);
            app.begin_update_check(true);
            assert_eq!(app.kfocus, Some(focus));
            app.finish_update_check(newer("0.2.0"));
            assert_eq!(app.kfocus, Some(focus));
        }
    }

    #[test]
    fn 檢查中不能按檢查更新_焦點留在原位() {
        let mut app = welcome_app(0);
        app.open_settings();
        app.kfocus = Some(Hit::CheckUpdate);
        app.begin_update_check(true);
        assert!(!app.enabled(Hit::CheckUpdate));
        assert_eq!(app.kfocus, Some(Hit::CheckUpdate));
        let (x, y) = center(&welcome::check_update_rect(app.lang));
        assert_eq!(app.hit(x, y), None);
        let cur = Some(Stop::Btn(Hit::CheckUpdate));
        assert_eq!(app.next_stop(cur, false), Some(Stop::Btn(Hit::Done)));
        assert_eq!(app.next_stop(cur, true), Some(Stop::Btn(Hit::AutoUpdate)));
        app.finish_update_check(FAIL);
        assert!(app.enabled(Hit::CheckUpdate), "檢查結束後可以再按一次");
        assert_eq!(app.kfocus, Some(Hit::CheckUpdate));
        assert_eq!(app.hit(x, y), Some(Hit::CheckUpdate));
    }

    #[test]
    fn 自動檢查開關的點擊範圍是整列_按住時拉長() {
        let mut app = welcome_app(0);
        app.open_settings();
        assert!(Hit::AutoUpdate.is_switch());
        let row = welcome::auto_update_row();
        for x in [row.left + 1.0, row.right - 1.0] {
            assert_eq!(app.hit(x, row.top + 1.0), Some(Hit::AutoUpdate));
        }
        let (x, y) = center(&row);
        app.mouse_move(x, y);
        app.mouse_down(x, y);
        run_for(&mut app, 0.3);
        assert_eq!(app.lift.target, 1.0);
        app.step_dt(1.0, Instant::now());
        assert!(app.switch_stretch(Hit::AutoUpdate) > 0.0);
        assert_eq!(app.mouse_up(x, y), Some(Hit::AutoUpdate));
        assert_eq!(app.lift.target, 0.0);
    }

    #[test]
    fn 自動檢查開關的圓鈕() {
        let mut app = welcome_app(0);
        app.init_auto_update(true);
        assert!(app.auto_update);
        assert_eq!(app.knob_update.x, 1.0);
        app.set_auto_update(false);
        assert!(!app.auto_update);
        assert_eq!(app.knob_update.target, 0.0);
        assert!(app.animating());
        app.step_dt(1.0 / 60.0, Instant::now());
        assert!(app.knob_update.x < 1.0 && app.knob_update.x > 0.0);
        app.read_reduced = || true;
        app.set_auto_update(true);
        app.set_auto_update(false);
        assert_eq!(app.knob_update.x, 0.0);
    }

    #[test]
    fn 下載頁開啟失敗的訊息依照頁面顯示() {
        let mut app = welcome_app(0);
        app.open_download_failed();
        assert_eq!(
            app.error.as_deref(),
            Some(texts::UPDATE_OPEN_FAILED.get(app.lang))
        );
        assert!(!app.open_failed);

        let mut app = welcome_app(0);
        app.open_settings();
        app.save_failed = true;
        app.open_download_failed();
        assert!(app.open_failed && !app.save_failed);
        assert_eq!(app.error, None);
        app.close_settings(false);
        app.open_settings();
        assert!(!app.open_failed);
    }

    // ---------- 更新面板 ----------

    /// 設定面板開著、查到新版本的 App。
    fn settings_with_newer(installable: bool) -> App {
        let mut app = welcome_app(2);
        app.can_install = installable.then_some(Scope::CurrentUser);
        app.update = UpdateState::Newer("9.8.7".into());
        app.open_settings();
        app
    }

    fn press(app: &mut App, hit: Hit) -> Option<Hit> {
        let (x, y) = center(&hit_rect(&app.layout(), hit));
        app.mouse_down(x, y);
        app.mouse_up(x, y)
    }

    /// 按下「更新」，傳回背景工作。
    fn start_job(app: &mut App) -> Job {
        app.start_update(Some(Scope::CurrentUser)).unwrap()
    }

    fn state_of(app: &App) -> Option<State> {
        app.update_panel.as_ref().map(|p| p.state)
    }

    fn settle(app: &mut App) {
        let now = Instant::now();
        for _ in 0..240 {
            app.step_dt(1.0 / 60.0, now);
        }
    }

    #[test]
    fn 可以安裝時設定面板和歡迎頁的文字和按鈕() {
        let mut app = settings_with_newer(true);
        let hits: Vec<Hit> = app.layout().iter().map(|(h, _)| *h).collect();
        assert_eq!(
            hits,
            [Hit::Language, Hit::AutoUpdate, Hit::UpdateNow, Hit::Done]
        );
        assert_eq!(
            app.tab_stops(),
            [Hit::Language, Hit::AutoUpdate, Hit::UpdateNow, Hit::Done].map(Stop::Btn)
        );
        assert_eq!(app.primary(), Some(Hit::Done));
        assert_eq!(press(&mut app, Hit::UpdateNow), Some(Hit::UpdateNow));
        assert_eq!(
            welcome::shown_update_text(&app.update, Lang::ZhTw, true).as_deref(),
            Some("可以更新至 9.8.7")
        );

        // 歡迎頁的新版本開啟設定面板，不開始下載。滑鼠操作不顯示焦點框
        let mut app = welcome_app(0);
        app.can_install = Some(Scope::CurrentUser);
        app.update = UpdateState::Newer("9.8.7".into());
        assert_eq!(press(&mut app, Hit::Download), Some(Hit::Download));
        app.open_settings_for_update();
        assert!(app.settings_open && app.update_panel.is_none());
        assert_eq!(app.kfocus, None);
        app.close_settings(false);
        app.kfocus = Some(Hit::Download);
        app.open_settings_for_update();
        assert_eq!(app.kfocus, Some(Hit::UpdateNow));
    }

    #[test]
    fn 不可以安裝時和原本相同() {
        let app = settings_with_newer(false);
        let hits: Vec<Hit> = app.layout().iter().map(|(h, _)| *h).collect();
        assert_eq!(
            hits,
            [Hit::Language, Hit::AutoUpdate, Hit::Download, Hit::Done]
        );
        assert!(!app.enabled(Hit::UpdateNow));
        assert_eq!(
            welcome::shown_update_text(&app.update, Lang::ZhTw, false).as_deref(),
            Some("可以下載 9.8.7")
        );
    }

    #[test]
    fn 檢查結果讓按鈕換成更新時焦點跟著移動() {
        let mut app = welcome_app(0);
        app.can_install = Some(Scope::CurrentUser);
        app.open_settings();
        app.kfocus = Some(Hit::CheckUpdate);
        assert!(app.begin_update_check(true));
        app.finish_update_check(newer("9.8.7"));
        assert_eq!(app.kfocus, Some(Hit::UpdateNow));
    }

    #[test]
    fn 按下更新換成更新面板() {
        let mut app = settings_with_newer(true);
        let job = start_job(&mut app);
        assert_eq!(job.version.as_deref(), Some("9.8.7"));
        assert!(!app.settings_open);
        assert_eq!(app.panel, 0.0, "舊的內容立即消失");
        assert_eq!(state_of(&app), Some(State::Preparing));
        assert!(!app.accepts_input());
        let hits: Vec<Hit> = app.layout().iter().map(|(h, _)| *h).collect();
        assert_eq!(hits, [Hit::UpdateCancel]);
        assert_eq!(app.tab_stops(), [Stop::Btn(Hit::UpdateCancel)]);
        assert_eq!(app.primary(), None, "取消不是主要按鈕");
        assert_eq!(app.hit(1.0, 1.0), None, "面板以外的地方沒有作用");
        // 沒有開啟設定面板時不能開始
        assert!(
            welcome_app(0)
                .start_update(Some(Scope::CurrentUser))
                .is_none()
        );
        // 下載中不能重新開始
        assert!(app.start_update(Some(Scope::CurrentUser)).is_none());
        app.open_settings();
        assert!(!app.settings_open);
    }

    #[test]
    fn 取消回到設定面板() {
        for keyboard in [false, true] {
            let mut app = settings_with_newer(true);
            settle(&mut app);
            app.kfocus = keyboard.then_some(Hit::UpdateNow);
            let job = start_job(&mut app);
            assert_eq!(app.kfocus, keyboard.then_some(Hit::UpdateCancel));
            settle(&mut app);
            assert_eq!(app.morph.x, 1.0);
            assert!(app.escape_update());
            assert!(job.control.cancelled());
            assert!(app.settings_open && app.update_panel.is_none());
            assert_eq!(app.panel, 0.0);
            assert_eq!(app.surface, 1.0, "背景和外框保留");
            assert_eq!(app.kfocus, Some(Hit::UpdateNow));
            settle(&mut app);
            assert_eq!((app.panel, app.morph.x), (1.0, 0.0));
            assert!(!app.animating());
        }
    }

    #[test]
    fn 外框的動畫可以反轉_減少動態時直接到位() {
        let mut app = settings_with_newer(true);
        settle(&mut app);
        start_job(&mut app);
        let now = Instant::now();
        for _ in 0..4 {
            app.step_dt(1.0 / 60.0, now);
        }
        let mid = app.morph.x;
        assert!(mid > 0.0 && mid < 1.0);
        app.cancel_update(false);
        assert_eq!(app.morph.x, mid, "反轉時不跳動");
        settle(&mut app);
        assert_eq!(app.morph.x, 0.0);

        app.read_reduced = || true;
        start_job(&mut app);
        assert_eq!(app.morph.x, 1.0);
        // 減少動態時內容仍然淡入
        assert_eq!(app.update_alpha, 0.0);
        app.step_dt(PANEL_FADE / 3.0, now);
        assert!(app.update_alpha > 0.0 && app.update_alpha < 1.0);
        app.cancel_update(false);
        assert_eq!(app.morph.x, 0.0);
        app.step_dt(PANEL_FADE / 3.0, now);
        assert!(app.panel > 0.0 && app.panel < 1.0);
    }

    #[test]
    fn 編號不同的事件忽略() {
        let mut app = settings_with_newer(true);
        let old = start_job(&mut app);
        app.cancel_update(false);
        let job = start_job(&mut app);
        assert_ne!(old.id, job.id);
        for event in [
            Event::Progress { done: 1, total: 2 },
            Event::Starting,
            Event::Launched,
            Event::Latest,
            Event::Found("1.0.0".into()),
            Event::Failed(Failure::Network),
        ] {
            assert!(!app.update_event(old.id, event));
        }
        assert_eq!(state_of(&app), Some(State::Preparing));
        assert_eq!(app.update, UpdateState::Newer("9.8.7".into()));
    }

    #[test]
    fn 正在啟動時不能取消_也不能關閉() {
        let mut app = settings_with_newer(true);
        app.kfocus = Some(Hit::UpdateNow);
        let job = start_job(&mut app);
        app.update_event(job.id, Event::Progress { done: 0, total: 10 });
        assert_eq!(state_of(&app), Some(State::Downloading));
        // 背景工作已經進入「正在啟動」，事件還沒送到視窗
        job.control.start_for_test();
        app.cancel_update(true);
        assert!(app.update_panel.is_some());
        assert!(app.block_close());
        app.update_event(job.id, Event::Starting);
        assert_eq!(state_of(&app), Some(State::Starting));
        assert!(app.layout().is_empty() && app.tab_stops().is_empty());
        assert_eq!((app.primary(), app.kfocus), (None, None));
        assert!(app.escape_update());
        assert_eq!(state_of(&app), Some(State::Starting));
        assert!(app.block_close());
        assert!(app.update_event(job.id, Event::Launched));
    }

    #[test]
    fn 下載中關閉視窗先取消() {
        let mut app = settings_with_newer(true);
        let job = start_job(&mut app);
        assert!(!app.block_close());
        assert!(job.control.cancelled());
        assert!(!app.block_close());
    }

    #[test]
    fn 失敗時的按鈕_enter_和_esc() {
        let mut app = settings_with_newer(true);
        app.kfocus = Some(Hit::UpdateNow);
        let job = start_job(&mut app);
        app.update_event(job.id, Event::Failed(Failure::Network));
        assert_eq!(app.primary(), Some(Hit::UpdateRetry));
        assert_eq!(app.kfocus, Some(Hit::UpdateRetry));
        assert_eq!(
            app.tab_stops(),
            [Stop::Btn(Hit::UpdateClose), Stop::Btn(Hit::UpdateRetry)]
        );
        assert!(!app.block_close(), "失敗之後可以關閉視窗");

        // 「再試一次」使用原本的版本
        app.update = UpdateState::Idle;
        let retry = start_job(&mut app);
        assert_eq!(retry.version.as_deref(), Some("9.8.7"));
        assert_eq!(state_of(&app), Some(State::Preparing));
        app.update_event(retry.id, Event::Failed(Failure::Untrusted));
        assert_eq!(app.primary(), Some(Hit::UpdateClose));
        assert!(!app.enabled(Hit::UpdateRetry) && !app.enabled(Hit::UpdatePage));

        assert!(app.escape_update());
        assert!(app.update_panel.is_none() && !app.settings_open);
        assert_eq!(app.kfocus, Some(Hit::Settings));
        assert!(app.accepts_input());
        settle(&mut app);
        assert!(app.leaving.is_none() && app.surface == 0.0 && !app.animating());
        assert!(!app.escape_update());
    }

    #[test]
    fn 按下時無法安裝顯示安裝失敗() {
        let mut app = settings_with_newer(true);
        assert!(app.start_update(None).is_none());
        assert_eq!(state_of(&app), Some(State::Failed(Failure::Install)));
    }

    #[test]
    fn 查詢的結果是最新版本() {
        let mut app = welcome_app(0);
        app.can_install = Some(Scope::CurrentUser);
        app.show_result(Outcome::Exit(11));
        assert_eq!(state_of(&app), Some(State::Failed(Failure::InUse)));
        // 更新結果的面板沒有版本，所以從查詢開始
        let job = start_job(&mut app);
        assert_eq!(job.version, None);
        app.update_event(job.id, Event::Latest);
        assert!(app.settings_open && app.update_panel.is_none());
        assert_eq!(app.update, UpdateState::Latest);
    }

    #[test]
    fn 開啟視窗時顯示更新結果_沒有淡入() {
        for (outcome, state) in [
            (Outcome::Exit(0), State::Done),
            (Outcome::Declined, State::Failed(Failure::Permission)),
        ] {
            let mut app = welcome_app(0);
            app.show_result(outcome);
            assert_eq!(state_of(&app), Some(state));
            assert_eq!(
                (app.update_alpha, app.surface, app.morph.x),
                (1.0, 1.0, 1.0)
            );
            assert!(!app.animating() && !app.accepts_input());
            app.close_update(false);
            assert!(app.update_panel.is_none());
        }
    }

    // ---------- 捲動 ----------

    /// 停在「進階」分頁、視窗高度 400 的填資料頁。
    fn short_app() -> App {
        let mut app = app_with_form();
        app.set_tab(FormTab::Advanced, false);
        app.tab_toggle.calm();
        app.view_h = 400.0;
        app
    }

    fn settle_scroll(app: &mut App) {
        app.scroll.settle();
    }

    fn scroll_to_bottom(app: &mut App) {
        app.wheel(-120.0 * 100.0, 48.0);
        settle_scroll(app);
    }

    fn rect_values(items: &[(Hit, D2D_RECT_F)]) -> Vec<(Hit, [f32; 4])> {
        items
            .iter()
            .map(|(h, r)| (*h, [r.left, r.top, r.right, r.bottom]))
            .collect()
    }

    #[test]
    fn 放得下時不能捲動() {
        let mut app = app_with_form();
        for tab in FormTab::ALL {
            app.set_tab(tab, false);
            assert_eq!(app.max_scroll(), 0.0);
            assert_eq!(
                rect_values(&app.layout()),
                rect_values(&layout_with(Page::Form, 0, 0, tab, Lang::ZhTw))
            );
            assert!(!app.wheel(-120.0, 96.0));
            assert_eq!(app.scroll_x(), 0.0);
        }
    }

    #[test]
    fn 放不下時底部固定在視窗底部() {
        let mut app = short_app();
        for bottom in [false, true] {
            if bottom {
                scroll_to_bottom(&mut app);
                assert!(app.scroll_x() > 0.0);
            }
            let items = app.layout();
            // 按鈕在底部區域中上下留白相同
            let area = app.scroll_area_h();
            assert_eq!(area, 400.0 - SCROLL_FOOTER_H);
            for (_, r) in items.iter().filter(|(h, _)| is_footer(*h)) {
                assert_eq!(r.top - area, 400.0 - r.bottom);
            }
        }
    }

    #[test]
    fn 捲動後點擊的位置跟著移動() {
        let mut app = short_app();
        let old = scope_changeable_row();
        scroll_to_bottom(&mut app);
        let new = hit_rect(&app.layout(), Hit::ScopeChangeable);
        assert_eq!(
            app.hit(new.left + 1.0, new.top + 1.0),
            Some(Hit::ScopeChangeable)
        );
        assert_eq!(app.hit(old.left + 1.0, old.top + 1.0), None);
    }

    #[test]
    fn 底部區域後面的項目點不到() {
        let app = short_app();
        let row = desktop_row();
        assert_eq!(app.hit(row.right - 1.0, row.top + 1.0), None);
    }

    #[test]
    fn 滾輪不會超出範圍() {
        let mut app = short_app();
        for _ in 0..50 {
            app.wheel(120.0, 48.0);
        }
        settle_scroll(&mut app);
        assert_eq!(app.scroll_x(), 0.0);
        app.wheel(-30.0, 48.0);
        assert_eq!(app.scroll.target, 12.0);
        for _ in 0..50 {
            app.wheel(-120.0, 48.0);
        }
        settle_scroll(&mut app);
        assert_eq!(app.scroll.x, app.max_scroll());
        assert_eq!(app.scroll_x(), app.max_scroll());
    }

    #[test]
    fn 按住開關時不處理滾輪() {
        let mut app = short_app();
        app.set_tab(FormTab::App, false);
        let row = switch_row(Lang::ZhTw);
        app.mouse_down(row.left + 1.0, row.top + 1.0);
        assert!(!app.wheel(-120.0, 96.0));
    }

    #[test]
    fn page_鍵移動一頁() {
        let mut app = short_app();
        assert!(app.page_scroll(false));
        assert_eq!(app.scroll.target, app.max_scroll().min(app.page_step()));
        assert!(app.page_scroll(true));
        assert_eq!(app.scroll.target, 0.0);
    }

    #[test]
    fn tab_到看不見的項目會捲動到可見() {
        for tab in FormTab::ALL {
            let mut app = short_app();
            app.set_tab(tab, false);
            let stops = app.tab_stops();
            // 往下走時從最上面開始，往上走時從最下面開始
            for down in [true, false] {
                let mut order = stops.clone();
                if down {
                    app.wheel(120.0 * 100.0, 48.0);
                } else {
                    order.reverse();
                    app.wheel(-120.0 * 100.0, 48.0);
                }
                settle_scroll(&mut app);
                for stop in order {
                    app.reveal_stop(stop);
                    settle_scroll(&mut app);
                    let s = app.scroll_x();
                    let shifted = |b: D2D_RECT_F| rect(b.left, b.top - s, b.right, b.bottom - s);
                    let (r, label) = match stop {
                        Stop::Btn(h) if is_footer(h) => continue,
                        Stop::Btn(
                            h @ (Hit::MainExe
                            | Hit::PathExe
                            | Hit::StageBackground
                            | Hit::StageArrow),
                        ) => (hit_rect(&app.layout(), h), 20.0),
                        Stop::Btn(h) => (hit_rect(&app.layout(), h), 0.0),
                        Stop::Edit(i) => {
                            let b = match i {
                                0..4 => field_box(FIELDS[i].1),
                                4 => adv_box(adv_label_y()),
                                _ => file_types_box(),
                            };
                            (shifted(b), 20.0)
                        }
                    };
                    assert!(
                        r.top - label >= 0.0 && r.bottom <= app.scroll_area_h(),
                        "{tab:?} {stop:?} {down}"
                    );
                }
            }
        }
    }

    #[test]
    fn 捲動之後反白跟著滑鼠的位置更新() {
        for reduced in [false, true] {
            let mut app = short_app();
            app.read_reduced = if reduced { || true } else { || false };
            let hit = Hit::Tab(FormTab::Stage);
            let (x, y) = center(&hit_rect(&app.layout(), hit));
            app.mouse_move(x, y);
            assert_eq!(app.hover, Some(hit));
            app.wheel(-120.0, 48.0);
            let now = Instant::now();
            for _ in 0..200 {
                app.step_dt(1.0 / 60.0, now);
            }
            assert_eq!(app.scroll_x(), 48.0);
            assert_eq!(app.hover, app.hit(x, y));
            assert_ne!(app.hover, Some(hit));
            // 滑鼠離開之後沒有位置
            app.mouse_leave();
            app.wheel(120.0, 48.0);
            for _ in 0..200 {
                app.step_dt(1.0 / 60.0, now);
            }
            assert_eq!(app.hover, None);
        }
    }

    #[test]
    fn 視窗高度改變後位置限制在新的範圍() {
        let mut app = short_app();
        scroll_to_bottom(&mut app);
        app.set_client_height(450);
        assert_eq!((app.scroll.x, app.scroll.target), (54.0, 54.0));
    }

    #[test]
    fn 視窗高度和內容只差進位時使用內容高度() {
        let mut app = short_app();
        app.dpi = 120.0;
        app.set_client_height(625);
        assert_eq!(app.view_h, form_height());
        assert_eq!(app.max_scroll(), 0.0);
    }

    #[test]
    fn 開啟新的資料夾後回到最上面() {
        let mut app = short_app();
        scroll_to_bottom(&mut app);
        app.start_loading("app".into());
        app.finish_loading(Loaded {
            result: Ok((moved_scan(), None)),
        });
        assert_eq!((app.scroll.x, app.scroll.target), (0.0, 0.0));
    }

    #[test]
    fn 更換資料夾時保留位置() {
        let mut app = short_app();
        scroll_to_bottom(&mut app);
        let at = app.scroll_x();
        app.begin_change("app".into());
        app.finish_change(Ok(moved_scan()));
        assert_eq!(app.scroll_x(), at);
    }

    #[test]
    fn 拖曳捲動條() {
        let mut app = short_app();
        app.wheel(-120.0, 96.0);
        settle_scroll(&mut app);
        let (top, _) = app.bar_thumb().unwrap();
        // 按在捲動條上不會跳動
        app.mouse_down(W - 5.0, top + 3.0);
        assert!(app.dragging_bar());
        assert!((app.scroll_x() - 96.0).abs() < 0.01);
        app.mouse_move(W - 100.0, 2000.0);
        assert_eq!(app.scroll_x(), app.max_scroll());
        assert_eq!(app.mouse_up(W - 5.0, 2000.0), None);
        app.mouse_move(W - 5.0, 0.0);
        assert_eq!(app.scroll_x(), app.max_scroll());
        // 按在空白處時捲動條的中心移到滑鼠的位置。視窗更矮時捲動條才夠短
        app.view_h = 200.0;
        app.scroll = Spring::new(0.0, 0.2, 1.0);
        let (_, len) = app.bar_thumb().unwrap();
        let y = 70.0;
        app.mouse_down(W - 5.0, y);
        let (top, _) = app.bar_thumb().unwrap();
        assert!((top + len / 2.0 - y).abs() < 1.0);
        app.mouse_cancel();
        assert!(!app.dragging_bar());
    }

    #[test]
    fn 減少動態時捲動直接到位() {
        let mut app = short_app();
        app.read_reduced = || true;
        app.wheel(-120.0, 48.0);
        assert_eq!(app.scroll_x(), 48.0);
    }

    #[test]
    fn 捲動距離對齊實體像素() {
        for dpi in [96.0, 120.0, 144.0, 168.0] {
            let mut app = short_app();
            app.dpi = dpi;
            app.wheel(-31.0, 96.0);
            settle_scroll(&mut app);
            let px = app.scroll_x() * dpi / 96.0;
            assert!((px - px.round()).abs() < 0.001, "{dpi}: {px}");
        }
    }

    #[test]
    fn 捲動中的狀態() {
        let mut app = short_app();
        assert!(!app.scrolling());
        app.wheel(-120.0, 96.0);
        assert!(app.scrolling());
        let now = Instant::now();
        for _ in 0..200 {
            app.step_dt(1.0 / 60.0, now);
        }
        assert!(!app.scrolling());
        app.mouse_down(W - 5.0, 100.0);
        assert!(app.scrolling());
        app.mouse_up(W - 5.0, 100.0);
        assert!(!app.scrolling());
        app.read_reduced = || true;
        app.wheel(-120.0, 96.0);
        assert!(!app.scrolling());
        app.mouse_down(W - 5.0, 100.0);
        assert!(app.scrolling());
        app.mouse_up(W - 5.0, 100.0);
        assert!(!app.scrolling());
    }

    #[test]
    fn 捲動中按下滑鼠就停在目前的位置() {
        let mut app = short_app();
        app.set_tab(FormTab::App, false);
        app.wheel(-120.0, 96.0);
        app.step_dt(1.0 / 60.0, Instant::now());
        let at = app.scroll_x();
        assert!(!app.halt_scroll(W - 5.0, 100.0));
        assert!(app.halt_scroll(100.0, 100.0));
        assert!(!app.scrolling());
        assert_eq!(app.scroll_x(), at);
        let r = edit_rect(3);
        assert_eq!(app.edit_at(r.left + 1.0, r.top + 1.0 - at), Some(3));
        assert_eq!(app.edit_at(r.left + 1.0, app.scroll_area_h() + 1.0), None);
    }

    #[test]
    fn 滾輪每格的距離() {
        let mut app = short_app();
        app.wheel(-120.0, 96.0);
        assert_eq!(app.scroll.target, 96.0);
        // 一頁，內容較短時停在底端
        app.scroll = Spring::new(0.0, 0.2, 1.0);
        app.wheel(-120.0, f32::MAX);
        assert_eq!(app.scroll.target, app.page_step().min(app.max_scroll()));
        app.scroll = Spring::new(0.0, 0.2, 1.0);
        app.wheel(-120.0, 0.0);
        assert_eq!(app.scroll.target, 0.0);
    }

    #[test]
    fn 紅字只讓底部區域變高() {
        let mut app = short_app();
        let gap = |app: &App| hit_rect(&app.layout(), Hit::Make).top - app.scroll_area_h();
        let (area, above, max) = (app.scroll_area_h(), gap(&app), app.max_scroll());
        app.reject("紅字");
        assert_eq!(app.scroll_area_h(), area - ERROR_ROW);
        assert_eq!(app.max_scroll(), max + ERROR_ROW);
        assert_eq!(gap(&app), above);
        let red = app.error_rect();
        assert!(red.top >= hit_rect(&app.layout(), Hit::Make).bottom);
        assert!(red.top - info_rect(app.footer_dy(), app.lang).bottom >= 6.0);
        assert!(red.top >= app.scroll_area_h() && red.bottom <= 400.0);
        // 紅字消失後位置限制在新的範圍
        app.wheel(-120.0 * 100.0, 96.0);
        settle_scroll(&mut app);
        app.error = None;
        app.clamp_scroll();
        assert_eq!(app.scroll.x, max);
    }

    #[test]
    fn 資料夾資訊和按鈕垂直置中() {
        let button = make_rect(0.0, Lang::ZhTw);
        let center = (button.top + button.bottom) / 2.0;
        for (lines, height) in [(2, 35.0), (3, 51.0)] {
            let top = info_text_top(0.0, lines);
            assert_eq!(top + height / 2.0, center);
            let info = info_rect(0.0, Lang::ZhTw);
            assert!(top >= info.top && top + height <= info.bottom);
        }
    }

    #[test]
    fn 紅字在四種語言都放得下() {
        let dw = factory();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let r = form_error_rect(0.0);
            for s in [
                texts::DROP_REJECTED.get(lang).to_string(),
                texts::MAIN_MISSING.fill(lang, &[("p", "App.exe")]),
            ] {
                let (_, h) = text::measure(&dw, &s, &fonts.error, width(&r));
                assert!(h <= r.bottom - r.top, "{s}: {h}");
            }
        }
    }

    // ---------- 捨棄變更 ----------

    /// 回答目前的預覽要求，讓選擇的圖片寫進表單。
    fn answer_stage(app: &mut App) {
        // 圖示算好之後才會要求安裝畫面的預覽
        if app.icon_png().is_none() {
            let req = app.preview_request().expect("應該有表單");
            app.finish_preview(req.gen_id, Ok(Some(vec![1])));
        }
        let req = app.stage_request().expect("應該有要求");
        app.finish_stage(
            req.gen_id,
            Ok(crate::stage::StageDone {
                gen_id: req.gen_id,
                // 沒有指定比例時，比例由背景圖決定
                aspect: req.aspect.unwrap_or(builder::Aspect::Wide),
                shot: stub::ui::Shot {
                    width: 2,
                    height: 1,
                    pixels: vec![0; 8],
                },
            }),
        );
    }

    /// 改過發行者的 App，離開時需要詢問。
    fn changed_app() -> App {
        let mut app = app_with_form();
        app.user_typed(2, "Lai");
        app
    }

    fn leaves() -> [Leave; 3] {
        [
            Leave::Back,
            Leave::Close,
            Leave::Open(PathBuf::from("Nope").join("other")),
        ]
    }

    #[test]
    fn 剛開啟時沒有變更() {
        let exes = ["App.exe"];
        for mut app in [
            app_with_path(&exes, None),
            app_with_path(&exes, Some("App.exe")),
        ] {
            assert!(!app.has_changes());
            let req = app.preview_request().unwrap();
            app.finish_preview(req.gen_id, Ok(Some(vec![1])));
            answer_stage(&mut app);
            // 同步輸入框時，輸入框會回頭通知目前的文字
            for i in 0..EDITS {
                let text = app.field_text(i);
                app.user_typed(i, &text);
            }
            assert!(!app.has_changes());
        }
    }

    #[test]
    fn 每一種設定變更之後都算有變更() {
        let fresh = || app_with_path(&["App.exe", "Tool.exe"], None);
        type Change = fn(&mut App);
        let changes: [(&str, Change); 14] = [
            ("名稱", |a| {
                a.user_typed(0, "新名稱");
            }),
            ("版本", |a| {
                a.user_typed(1, "9.9");
            }),
            ("發行者", |a| {
                a.user_typed(2, "Lai");
            }),
            ("ID", |a| {
                a.user_typed(3, "com.new.id");
            }),
            ("主程式", |a| a.choose_main(1)),
            ("PATH", |a| a.choose_path(1)),
            ("備用資料夾", |a| {
                a.user_typed(4, "Other");
            }),
            ("檔案類型", |a| {
                a.user_typed(5, "abc");
            }),
            ("圖示", |a| a.set_png_icon(Path::new("icon.png"))),
            ("圓角", |a| a.toggle_round()),
            ("桌面捷徑", |a| a.toggle_desktop()),
            ("所有使用者", |a| a.toggle_scope_machine()),
            ("變更範圍", |a| a.toggle_scope_changeable()),
            ("更換資料夾", |a| {
                a.begin_change("moved".into());
                assert!(a.has_changes(), "讀取中");
                a.finish_change(Ok(moved_scan()));
            }),
        ];
        for (name, change) in changes {
            let mut app = fresh();
            assert!(!app.has_changes(), "{name}");
            change(&mut app);
            assert!(app.has_changes(), "{name}");
        }

        use builder::{ArrowSource, Aspect, UninstallBackground};
        let stage: [(&str, Choice); 5] = [
            ("背景圖", Choice::Background(Some("a.jpg".into()))),
            ("深色背景圖", Choice::Dark(Some("b.jpg".into()))),
            (
                "解除安裝背景圖",
                Choice::Uninstall(UninstallBackground::Plain),
            ),
            ("比例", Choice::Aspect(Aspect::Square)),
            ("箭頭", Choice::Arrow(ArrowSource::Hidden)),
        ];
        for (name, choice) in stage {
            let mut app = fresh();
            answer_stage(&mut app);
            // 深色背景圖、解除安裝背景圖和比例要先有背景圖才能選
            if name != "背景圖" {
                app.choose_stage(Choice::Background(Some("a.jpg".into())), false);
                answer_stage(&mut app);
                app.baseline = app.form.clone();
            }
            assert!(!app.has_changes(), "{name}");
            app.choose_stage(choice, false);
            answer_stage(&mut app);
            assert_eq!(app.stage.pick, None, "{name}");
            assert!(app.has_changes(), "{name}");
        }
    }

    #[test]
    fn 確認中的圖片算有變更() {
        let mut app = app_with_form();
        answer_stage(&mut app);
        app.choose_stage(Choice::Background(Some("a.jpg".into())), false);
        assert!(app.stage.pick.is_some());
        assert_eq!(app.form, app.baseline);
        assert!(app.has_changes());
    }

    #[test]
    fn 沒有變更時直接離開() {
        for leave in leaves() {
            let mut app = app_with_form();
            assert!(!app.ask_discard(leave.clone(), None), "{leave:?}");
            assert_eq!(app.discard, None, "{leave:?}");
        }
    }

    #[test]
    fn 有變更時先詢問() {
        for leave in leaves() {
            let mut app = changed_app();
            let form = app.form.clone();
            assert!(app.ask_discard(leave.clone(), None), "{leave:?}");
            assert_eq!(app.page, Page::Form);
            assert_eq!(app.form, form);
            assert!(app.source.is_some());
            assert_eq!(app.confirm_discard(), Some(leave));
            // 確認本身不清除資料，由呼叫的人執行動作
            assert_eq!(app.form, form);
            assert_eq!(app.discard, None);
        }
    }

    #[test]
    fn 製作完成之後不詢問() {
        let mut app = changed_app();
        app.page = Page::Done;
        assert!(!app.has_changes());
        assert!(!app.ask_discard(Leave::Close, None));
    }

    #[test]
    fn 失敗頁關閉時詢問() {
        let mut app = changed_app();
        app.begin_build(crate_config(), "1.0".into());
        assert!(!app.has_changes(), "製作中由 `block_close` 處理");
        app.build_finished(Err(MakeError::Failed("失敗".into())));
        assert_eq!(app.page, Page::Failed);
        assert!(app.ask_discard(Leave::Close, None));
    }

    #[test]
    fn 取消之後資料和分頁不變() {
        for focus in [None, Some(Stop::Btn(Hit::Reset)), Some(Stop::Edit(4))] {
            let mut app = short_app();
            app.user_typed(4, "Other");
            scroll_to_bottom(&mut app);
            let (form, at) = (app.form.clone(), app.scroll_x());
            assert!(app.ask_discard(Leave::Back, focus));
            assert_eq!(app.kfocus, None, "開啟時沒有焦點框");
            assert_eq!(app.cancel_discard(), focus);
            assert_eq!(app.form, form);
            assert_eq!((app.page, app.tab), (Page::Form, FormTab::Advanced));
            assert_eq!(app.scroll_x(), at);
            let ring = match focus {
                Some(Stop::Btn(hit)) => Some(hit),
                _ => None,
            };
            assert_eq!(app.kfocus, ring);
        }
    }

    #[test]
    fn 警示開著時只能操作兩個按鈕() {
        let mut app = short_app();
        app.user_typed(4, "Other");
        let make = center(&hit_rect(&app.layout(), Hit::Make));
        let desktop = center(&hit_rect(&app.layout(), Hit::Desktop));
        assert!(app.ask_discard(Leave::Back, None));

        let hits: Vec<Hit> = app.layout().iter().map(|(h, _)| *h).collect();
        assert_eq!(hits, [Hit::DiscardCancel, Hit::Discard]);
        for (x, y) in [make, desktop, (5.0, 5.0), (W - 4.0, 100.0)] {
            assert_eq!(app.hit(x, y), None, "{x} {y}");
            app.mouse_down(x, y);
            assert!(!app.dragging_bar());
            assert_eq!(app.mouse_up(x, y), None, "{x} {y}");
        }
        for (hit, r) in app.layout() {
            let (x, y) = center(&r);
            app.mouse_down(x, y);
            assert_eq!(app.mouse_up(x, y), Some(hit));
        }

        // Tab 和 Enter
        assert_eq!(app.primary(), None);
        let cancel = Some(Stop::Btn(Hit::DiscardCancel));
        let discard = Some(Stop::Btn(Hit::Discard));
        assert_eq!(app.next_stop(None, false), cancel);
        assert_eq!(app.next_stop(cancel, false), discard);
        assert_eq!(app.next_stop(discard, false), cancel);
        assert_eq!(app.next_stop(cancel, true), discard);

        // 滾輪、翻頁、拖放和分頁
        assert!(!app.wheel(-120.0, 48.0));
        assert!(!app.page_scroll(false));
        assert!(!app.accepts_input());
        assert!(!app.cycle_tab(false));
        app.set_tab(FormTab::Stage, false);
        app.kfocus = Some(Hit::Tab(FormTab::Advanced));
        app.arrow_tab(true);
        assert_eq!(app.tab, FormTab::Advanced);
        app.confirm_discard();
        app.tab = FormTab::Stage;
        assert!(app.takes_stage_drop());
        assert!(app.ask_discard(Leave::Back, None));
        assert!(!app.takes_stage_drop());
    }

    #[test]
    fn 警示開著時再次關閉不更換動作() {
        let mut app = changed_app();
        assert!(app.ask_discard(Leave::Back, Some(Stop::Edit(0))));
        assert!(app.ask_discard(Leave::Close, None));
        let discard = app.discard.clone().unwrap();
        assert_eq!(
            (discard.leave, discard.focus),
            (Leave::Back, Some(Stop::Edit(0)))
        );
    }

    #[test]
    fn 警示開著時收到背景結果仍然保留警示() {
        let mut app = changed_app();
        app.begin_change("moved".into());
        assert!(app.ask_discard(Leave::Close, None));
        app.kfocus = Some(Hit::DiscardCancel);
        app.finish_change(Ok(moved_scan()));
        assert_eq!(app.page, Page::Form);
        assert!(app.discard.is_some());
        assert_eq!(app.kfocus, Some(Hit::DiscardCancel));
    }

    #[test]
    fn 警示淡入淡出期間輸入框使用圖片() {
        let mut app = changed_app();
        let now = Instant::now();
        assert!(!app.edits_imaged());
        app.ask_discard(Leave::Back, None);
        assert!(app.edits_imaged() && app.animating());
        app.step_dt(PANEL_FADE / 3.0, now);
        assert!(app.discard_alpha > 0.0 && app.discard_alpha < 1.0);
        run_for(&mut app, 1.0);
        assert_eq!(app.discard_alpha, 1.0);
        assert!(app.edits_imaged() && !app.animating());
        app.cancel_discard();
        app.step_dt(PANEL_FADE / 3.0, now);
        // 消失期間不接受點擊，輸入框仍然使用圖片
        assert!(app.edits_imaged() && app.layout().is_empty());
        let (x, y) = center(&hit_rect(&app.page_layout(), Hit::Reset));
        assert_eq!(app.hit(x, y), None);
        run_for(&mut app, 1.0);
        assert!(!app.edits_imaged() && !app.animating());
        assert_eq!(app.hit(x, y), Some(Hit::Reset));

        // 減少動態時直接到位
        app.read_reduced = || true;
        app.ask_discard(Leave::Back, None);
        assert_eq!(app.discard_alpha, 1.0);
        app.cancel_discard();
        assert_eq!(app.discard_alpha, 0.0);
        assert!(!app.edits_imaged());
    }

    #[test]
    fn 確認之後警示立即消失() {
        let mut app = changed_app();
        app.ask_discard(Leave::Back, None);
        run_for(&mut app, 1.0);
        assert_eq!(app.confirm_discard(), Some(Leave::Back));
        assert!(!app.discard_shown());
        assert!(!app.edits_imaged());
        app.reset();
        assert!(!app.discard_shown() && !app.edits_imaged());
        assert!(app.edit_boxes().iter().all(Option::is_none));

        // 重新開啟資料夾之後，輸入框照常顯示
        app.start_loading("app".into());
        app.finish_loading(Loaded {
            result: Ok((moved_scan(), None)),
        });
        assert!(!app.edits_imaged());
        assert!(app.edit_boxes()[..FIELDS.len()].iter().all(Option::is_some));
    }

    #[test]
    fn 警示的文字和按鈕放得下() {
        let dw = factory();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            for view_h in [500.0, 400.0] {
                let l = discard::layout(view_h, lang);
                let frame = l.frame;
                assert!(frame.top >= 0.0 && frame.bottom <= view_h, "{lang:?}");
                assert!(frame.left >= 0.0 && frame.right <= W, "{lang:?}");
                assert!(l.title.bottom <= l.note.top && l.note.bottom <= l.cancel.top);
                assert!(l.cancel.right <= l.discard.left, "{lang:?}");
                assert!(l.cancel.left >= l.title.left, "{lang:?}");
                assert_eq!(l.discard.right, l.title.right);
                assert!(l.discard.bottom <= frame.bottom);

                let title = texts::DISCARD_TITLE.get(lang);
                let need = text::measure(&dw, title, &fonts.heading, 10_000.0).0;
                assert!(need <= width(&l.title), "{lang:?} 標題 {need}");

                // 四種語言的說明都只有一行
                assert_eq!(l.note.bottom - l.note.top, 18.0, "{lang:?}");

                let note = texts::DISCARD_NOTE.get(lang);
                let (_, height) = text::measure(&dw, note, &fonts.hint, width(&l.note));
                let room = l.note.bottom - l.note.top;
                assert!(
                    height <= room + 0.5,
                    "{lang:?} 說明高 {height}，只有 {room}"
                );

                for (s, r) in [
                    (texts::CANCEL.get(lang), l.cancel),
                    (texts::DISCARD.get(lang), l.discard),
                ] {
                    let need = text::measure(&dw, s, &fonts.button, 10_000.0).0;
                    assert!(need <= width(&r), "{lang:?} {s} {need}");
                }
            }
        }
    }
}
