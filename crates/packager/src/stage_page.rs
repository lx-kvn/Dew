//! 安裝畫面的設定：填資料頁的縮圖、選圖子頁的版面和畫畫，以及使用者的選擇和預覽的要求
//! （任務單 199、203）。換頁和鍵盤焦點的規則在 `view.rs`，系統選單和對話方塊在 `window.rs`。

use std::path::{Path, PathBuf};

use builder::{ArrowSource, UninstallBackground};
use payload::Aspect;
use stub::ui::Shot;
use ui::color::hex;
use ui::geom::{rect, wide};
use ui::i18n::{Lang, Text};
use ui::spring::Spring;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use crate::form::StageSettings;
use crate::stage::{self, StageDone, StageError, StageReq};
use crate::texts;
use crate::view::{
    App, DropdownDraw, Fonts, Gfx, Hit, Page, W, est_text_w, shade, text_button_width,
};

// ---------- 狀態 ----------

/// 使用者剛選擇、還沒有確認可以使用的設定。
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    /// `None` 代表由圖片決定。
    pub aspect: Option<Aspect>,
    pub background: Option<PathBuf>,
    pub background_dark: Option<PathBuf>,
    pub uninstall_background: UninstallBackground,
    pub arrow: ArrowSource,
}

impl From<StageSettings> for Pick {
    fn from(s: StageSettings) -> Self {
        Self {
            aspect: Some(s.aspect),
            background: s.background,
            background_dark: s.background_dark,
            uninstall_background: s.uninstall_background,
            arrow: s.arrow,
        }
    }
}

/// 一次要求的內容，用來判斷是否需要新的要求。圖示只記版本，不放 PNG 的內容。
#[derive(Clone, Debug, PartialEq)]
pub struct StageKey {
    lang: Lang,
    dark: bool,
    name: String,
    version: String,
    folder: String,
    icon: u64,
    machine: bool,
    changeable: bool,
    settings: Pick,
    uninstall: bool,
    scale: f32,
    fit: (u32, u32),
}

#[derive(Default)]
pub struct StageState {
    /// 目前顯示的預覽圖。
    pub shot: Option<Shot>,
    /// 最近一次成功的要求中，安裝畫面的比例。預覽解除安裝畫面時，預覽圖的比例可能不同。
    pub aspect: Aspect,
    /// 預覽圖更換時加一，畫圖時依此重新建立點陣圖。
    pub version: u64,
    /// 最近一次要求的編號。
    pub gen_id: u64,
    /// 最近一次要求的內容。
    pub last: Option<StageKey>,
    pub pick: Option<Pick>,
    /// 使用者剛才的選擇無法使用。
    pub error: Option<String>,
    /// 已經儲存在表單的設定無法使用。
    pub broken: Option<String>,
    /// 子頁的預覽是不是深色。
    pub dark_view: bool,
    /// 子頁的預覽是不是解除安裝畫面。
    pub uninstall_view: bool,
}

impl StageState {
    /// 恢復成初始值。兩個編號繼續往上加，舊的結果和舊的點陣圖才不會被沿用。
    pub fn reset(&mut self) {
        *self = Self {
            gen_id: self.gen_id + 1,
            version: self.version + 1,
            ..Self::default()
        };
    }
}

/// 一組切換鈕的動畫。
pub struct ToggleAnim {
    /// 選取的底色的位置。0 是左半，1 是右半。
    pub thumb: Spring,
    /// 左右兩半的游標回應，0 到 1。
    pub hot: [Spring; 2],
}

impl ToggleAnim {
    /// 底色直接放在選取的一半，沒有游標回應。`right` 代表選取右半。
    pub fn new(right: bool) -> Self {
        Self {
            thumb: Spring::new(if right { 1.0 } else { 0.0 }, 0.3, 1.0),
            hot: [Spring::new(0.0, 0.15, 1.0); 2],
        }
    }

    /// 依照選取的一半和游標停在哪一半設定目標，傳回目標有沒有改變。選取的一半按下去沒有
    /// 作用，所以沒有游標回應。
    fn aim(&mut self, right: bool, hovered: Option<usize>) -> bool {
        let selected = usize::from(right);
        let mut changed = false;
        let mut set = |spring: &mut Spring, on: bool| {
            let target = if on { 1.0 } else { 0.0 };
            changed |= spring.target != target;
            spring.target = target;
        };
        set(&mut self.thumb, right);
        for (i, hot) in self.hot.iter_mut().enumerate() {
            set(hot, i != selected && hovered == Some(i));
        }
        changed
    }

    fn settle(&mut self) {
        self.thumb.settle();
        self.hot.iter_mut().for_each(Spring::settle);
    }

    /// 推進一格，傳回還在不在動。
    pub(crate) fn run(&mut self, dt: f32, instant: bool) -> bool {
        let mut moving = self.thumb.run(dt, 0.002, instant);
        for hot in &mut self.hot {
            moving |= hot.run(dt, 0.002, instant);
        }
        moving
    }
}

/// 使用者做的一個選擇。
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Background(Option<PathBuf>),
    Dark(Option<PathBuf>),
    Uninstall(UninstallBackground),
    Aspect(Aspect),
    Arrow(ArrowSource),
}

/// 選單中一個項目的作用。
#[derive(Clone, Debug, PartialEq)]
pub enum MenuAction {
    Set(Choice),
    /// 開啟檔案對話方塊。`Dark` 代表選的是深色模式的背景圖，`Uninstall` 代表選的是解除安裝
    /// 畫面的背景圖。
    Pick(PickTarget),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickTarget {
    Background,
    Dark,
    Uninstall,
    Arrow,
}

impl PickTarget {
    /// 箭頭只能使用 PNG。
    pub fn png_only(self) -> bool {
        self == Self::Arrow
    }

    /// 選好檔案之後的選擇。
    pub fn choice(self, path: PathBuf) -> Choice {
        match self {
            Self::Background => Choice::Background(Some(path)),
            Self::Dark => Choice::Dark(Some(path)),
            Self::Uninstall => Choice::Uninstall(UninstallBackground::Image(path)),
            Self::Arrow => Choice::Arrow(ArrowSource::Png(path)),
        }
    }
}

/// 一個下拉選單的內容。
pub struct Menu {
    pub items: Vec<(String, MenuAction)>,
    /// 打勾的項目。
    pub checked: usize,
}

fn aspect_label(aspect: Aspect) -> &'static str {
    match aspect {
        Aspect::Standard => "10:7",
        Aspect::Wide => "16:9",
        Aspect::Classic => "4:3",
        Aspect::Square => "1:1",
        Aspect::Portrait => "3:4",
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

impl App {
    /// 畫面上顯示的設定：進行中的選擇，沒有時是表單的設定。
    fn stage_shown(&self) -> Option<Pick> {
        let form = self.form.as_ref()?;
        Some(
            self.stage
                .pick
                .clone()
                .unwrap_or_else(|| form.stage().into()),
        )
    }

    /// 畫面上有沒有背景圖。沒有時，深色模式的背景圖、解除安裝畫面的背景圖和視窗比例不能
    /// 選擇。
    pub fn stage_has_background(&self) -> bool {
        self.stage_shown().is_some_and(|p| p.background.is_some())
    }

    /// 比例的框顯示的值。比例由圖片決定時仍然顯示表單的比例。
    fn stage_shown_aspect(&self) -> Aspect {
        self.stage_shown()
            .and_then(|p| p.aspect)
            .unwrap_or_else(|| {
                self.form
                    .as_ref()
                    .map_or(Aspect::Standard, |f| f.stage().aspect)
            })
    }

    /// 套用使用者的選擇。`from_file` 代表檔案來自對話方塊或拖放。這種情況即使路徑和目前
    /// 相同，檔案的內容也可能已經改變，所以仍然要重新確認。
    pub fn choose_stage(&mut self, choice: Choice, from_file: bool) {
        let Some(base) = self.stage_shown() else {
            return;
        };
        let mut pick = base.clone();
        // 選擇之後讓預覽顯示看得到變化的畫面。`None` 代表維持目前的畫面。
        let mut view = None;
        match choice {
            Choice::Background(path) => {
                if !from_file && path == base.background {
                    return;
                }
                if path.is_some() {
                    pick.aspect = None;
                } else {
                    pick.aspect = Some(Aspect::Standard);
                    pick.background_dark = None;
                    pick.uninstall_background = UninstallBackground::Same;
                }
                pick.background = path;
                view = Some(false);
            }
            Choice::Dark(path) => {
                if base.background.is_none() || (!from_file && path == base.background_dark) {
                    return;
                }
                pick.background_dark = path;
                view = Some(false);
            }
            Choice::Uninstall(setting) => {
                if base.background.is_none() || (!from_file && setting == base.uninstall_background)
                {
                    return;
                }
                pick.uninstall_background = setting;
                view = Some(true);
            }
            Choice::Aspect(aspect) => {
                if base.background.is_none() || base.aspect == Some(aspect) {
                    return;
                }
                pick.aspect = Some(aspect);
                // 解除安裝畫面不使用背景圖時固定是 10:7，看不到比例的變化
                if pick.uninstall_background == UninstallBackground::Plain {
                    view = Some(false);
                }
            }
            Choice::Arrow(arrow) => {
                if !from_file && arrow == base.arrow {
                    return;
                }
                pick.arrow = arrow;
            }
        }
        self.stage.pick = Some(pick);
        if let Some(uninstall) = view {
            self.stage.uninstall_view = uninstall;
        }
        self.stage.error = None;
        // 不清除的話，重新選擇相同的檔案時不會有新的要求，`pick` 永遠不會結束
        self.stage.last = None;
        self.sync_toggles();
    }

    /// 切換子頁的預覽是安裝畫面還是解除安裝畫面。
    pub fn set_uninstall_view(&mut self, uninstall: bool) {
        self.stage.uninstall_view = uninstall;
        self.sync_toggles();
    }

    /// 切換子頁的預覽是淺色還是深色。
    pub fn set_dark_view(&mut self, dark: bool) {
        self.stage.dark_view = dark;
        self.sync_toggles();
    }

    /// 依照目前的選取和游標位置設定兩組切換鈕的動畫目標。
    pub fn sync_toggles(&mut self) {
        let hover = self.hover.filter(|_| self.page == Page::Stage);
        let half = |hits: [Hit; 2]| hits.iter().position(|h| hover == Some(*h));
        let view = half([Hit::StageInstallView, Hit::StageUninstallView]);
        let theme = half([Hit::StageLightView, Hit::StageDarkView]);
        let mut changed = self.view_toggle.aim(self.stage.uninstall_view, view);
        changed |= self.theme_toggle.aim(self.stage.dark_view, theme);
        if changed {
            self.kick();
            if self.reduced {
                self.view_toggle.settle();
                self.theme_toggle.settle();
            }
        }
    }

    /// 把拖到子頁的圖片當作背景圖。預覽解除安裝畫面而且有背景圖時，當作解除安裝畫面的
    /// 背景圖。
    pub fn drop_on_stage(&mut self, path: PathBuf) {
        let target = if self.stage.uninstall_view && self.stage_has_background() {
            PickTarget::Uninstall
        } else {
            PickTarget::Background
        };
        self.choose_stage(target.choice(path), true);
    }

    /// 這個框的下拉選單。框不能按時是 `None`。
    pub fn stage_menu(&self, hit: Hit) -> Option<Menu> {
        if !self.enabled(hit) {
            return None;
        }
        let shown = self.stage_shown()?;
        let lang = self.lang;
        let text = |t: Text| t.get(lang).to_string();
        let mut items = Vec::new();
        let checked = match hit {
            Hit::StageBackground => {
                items.push((
                    text(texts::STAGE_NONE),
                    MenuAction::Set(Choice::Background(None)),
                ));
                if let Some(path) = &shown.background {
                    items.push((
                        file_name(path),
                        MenuAction::Set(Choice::Background(Some(path.clone()))),
                    ));
                }
                let checked = items.len() - 1;
                items.push((
                    text(texts::STAGE_PICK),
                    MenuAction::Pick(PickTarget::Background),
                ));
                checked
            }
            Hit::StageDark => {
                items.push((text(texts::STAGE_SAME), MenuAction::Set(Choice::Dark(None))));
                if let Some(path) = &shown.background_dark {
                    items.push((
                        file_name(path),
                        MenuAction::Set(Choice::Dark(Some(path.clone()))),
                    ));
                }
                let checked = items.len() - 1;
                items.push((text(texts::STAGE_PICK), MenuAction::Pick(PickTarget::Dark)));
                checked
            }
            Hit::StageUninstall => {
                let set = |u: UninstallBackground| MenuAction::Set(Choice::Uninstall(u));
                let current = &shown.uninstall_background;
                items.push((
                    text(texts::STAGE_UNINSTALL_SAME),
                    set(UninstallBackground::Same),
                ));
                if let UninstallBackground::Image(path) = current {
                    items.push((file_name(path), set(current.clone())));
                }
                items.push((text(texts::STAGE_NONE), set(UninstallBackground::Plain)));
                let checked = match current {
                    UninstallBackground::Same => 0,
                    UninstallBackground::Image(_) => 1,
                    UninstallBackground::Plain => items.len() - 1,
                };
                items.push((
                    text(texts::STAGE_PICK),
                    MenuAction::Pick(PickTarget::Uninstall),
                ));
                checked
            }
            Hit::StageAspect => {
                items.extend(Aspect::ALL.map(|a| {
                    (
                        aspect_label(a).to_string(),
                        MenuAction::Set(Choice::Aspect(a)),
                    )
                }));
                let current = self.stage_shown_aspect();
                Aspect::ALL.iter().position(|a| *a == current).unwrap_or(0)
            }
            Hit::StageArrow => {
                let set = |a: ArrowSource| MenuAction::Set(Choice::Arrow(a));
                items.push((text(texts::STAGE_ARROW_DEFAULT), set(ArrowSource::Builtin)));
                items.push((text(texts::STAGE_ARROW_HIDDEN), set(ArrowSource::Hidden)));
                if let ArrowSource::Png(path) = &shown.arrow {
                    items.push((file_name(path), set(shown.arrow.clone())));
                }
                let checked = match shown.arrow {
                    ArrowSource::Builtin => 0,
                    ArrowSource::Hidden => 1,
                    ArrowSource::Png(_) => 2,
                };
                items.push((text(texts::STAGE_PICK), MenuAction::Pick(PickTarget::Arrow)));
                checked
            }
            _ => return None,
        };
        Some(Menu { items, checked })
    }

    /// 目前頁面的預覽圖最大的寬和高（像素）。
    fn stage_fit(&self) -> (u32, u32) {
        let area = if self.page == Page::Stage {
            preview_area()
        } else {
            thumb_area()
        };
        let px = |v: f32| (v * self.dpi / 96.0).round() as u32;
        (px(area.right - area.left), px(area.bottom - area.top))
    }

    /// 需要新的預覽時傳回要求，不需要時傳回 `None`。
    pub fn stage_request(&mut self) -> Option<StageReq> {
        if !matches!(self.page, Page::Form | Page::Stage) {
            return None;
        }
        // 圖示還沒有算好時不要求，才不會先出現錯誤的圖示
        self.icon_png()?;
        let form = self.form.as_ref()?;
        let key = StageKey {
            lang: self.lang,
            dark: if self.page == Page::Stage {
                self.stage.dark_view
            } else {
                self.dark
            },
            name: form.name.trim().to_string(),
            version: form.version.clone(),
            folder: form.folder_name(),
            icon: self.preview_version,
            machine: form.scope_default() == payload::InstallScope::Machine,
            changeable: !form.scope_locked(),
            settings: self.stage_shown()?,
            // 填資料頁的縮圖一律是安裝畫面
            uninstall: self.page == Page::Stage && self.stage.uninstall_view,
            scale: self.dpi / 96.0,
            fit: self.stage_fit(),
        };
        if self.stage.last.as_ref() == Some(&key) {
            return None;
        }
        self.stage.gen_id += 1;
        let req = StageReq {
            gen_id: self.stage.gen_id,
            lang: key.lang,
            dark: key.dark,
            name: key.name.clone(),
            version: key.version.clone(),
            install_path: stage::install_path(key.machine, &key.folder),
            icon: self.icon_png().flatten().map(<[u8]>::to_vec),
            machine: key.machine,
            scope_changeable: key.changeable,
            aspect: key.settings.aspect,
            background: key.settings.background.clone(),
            background_dark: key.settings.background_dark.clone(),
            uninstall_background: key.settings.uninstall_background.clone(),
            uninstall: key.uninstall,
            arrow: key.settings.arrow.clone(),
            scale: key.scale,
            fit: key.fit,
        };
        self.stage.last = Some(key);
        Some(req)
    }

    /// 收到背景執行緒畫好的結果。
    pub fn finish_stage(&mut self, gen_id: u64, result: Result<StageDone, StageError>) {
        if gen_id != self.stage.gen_id {
            return;
        }
        let Some(form) = self.form.as_mut() else {
            return;
        };
        match result {
            Ok(done) => {
                debug_assert_eq!(done.gen_id, gen_id);
                self.stage.shot = Some(done.shot);
                self.stage.aspect = done.aspect;
                self.stage.version += 1;
                self.stage.broken = None;
                if let Some(pick) = self.stage.pick.take() {
                    form.set_stage(StageSettings {
                        aspect: done.aspect,
                        background: pick.background,
                        background_dark: pick.background_dark,
                        uninstall_background: pick.uninstall_background,
                        arrow: pick.arrow,
                    });
                    // 這張圖就是用寫進表單的設定畫的，不需要為了比例確定下來而再要求一次
                    if let Some(key) = &mut self.stage.last {
                        key.settings = form.stage().into();
                    }
                }
            }
            Err(e) => {
                let message = match e {
                    StageError::Picture(e) => builder::build_message(&e, self.lang),
                    StageError::Draw(error) => {
                        // 系統的錯誤代碼對打包的人沒有幫助，畫面只顯示固定的文字
                        debug_assert!(error.code().is_err());
                        texts::STAGE_DRAW_FAILED.get(self.lang).to_string()
                    }
                };
                if self.stage.pick.take().is_some() {
                    self.stage.error = Some(message);
                } else {
                    self.stage.broken = Some(message);
                    self.stage.shot = None;
                    self.stage.version += 1;
                }
            }
        }
    }
}

// ---------- 版面 ----------

/// 縮圖放置的範圍。
pub fn thumb_area() -> D2D_RECT_F {
    rect(32.0, 292.0, 160.0, 382.0)
}

/// 子頁的預覽放置的範圍。
pub fn preview_area() -> D2D_RECT_F {
    rect(32.0, 28.0, 336.0, 274.0)
}

/// 填資料頁的標籤「安裝畫面」。
pub fn entry_label_rect() -> D2D_RECT_F {
    rect(32.0, 272.0, 160.0, 288.0)
}

/// 「變更…」的點擊範圍：估計的文字範圍上下左右各加 4。
pub fn change_rect(lang: Lang) -> D2D_RECT_F {
    let w = est_text_w(texts::STAGE_CHANGE.get(lang));
    rect(160.0 - w - 4.0, 268.0, 164.0, 292.0)
}

/// 填資料頁上開啟子頁的兩個範圍。「變更…」要放在前面，捲動到可見時使用第一個。
pub fn entry_layout(lang: Lang) -> [(Hit, D2D_RECT_F); 2] {
    [
        (Hit::StageEdit, change_rect(lang)),
        (Hit::StageEdit, thumb_area()),
    ]
}

/// 子頁右欄各項的標籤和標籤的 y。
const LABELS: [(Text, f32); 5] = [
    (texts::STAGE_BACKGROUND, 28.0),
    (texts::STAGE_DARK, 98.0),
    (texts::STAGE_UNINSTALL, 168.0),
    (texts::STAGE_ASPECT, 238.0),
    (texts::STAGE_ARROW, 308.0),
];
const SIDE_X: f32 = 360.0;
const SIDE_R: f32 = W - 32.0;

fn label_rect(y: f32) -> D2D_RECT_F {
    rect(SIDE_X, y, SIDE_R, y + 16.0)
}

fn box_rect(label_y: f32) -> D2D_RECT_F {
    rect(SIDE_X, label_y + 20.0, SIDE_R, label_y + 50.0)
}

/// 「安裝」和「解除安裝」的切換鈕整體。寬度和預覽的範圍相同。
fn view_toggle_rect() -> D2D_RECT_F {
    rect(32.0, 290.0, 336.0, 320.0)
}

/// 「淺色」和「深色」的切換鈕整體。
fn theme_toggle_rect() -> D2D_RECT_F {
    rect(32.0, 328.0, 336.0, 358.0)
}

/// 切換鈕的左右兩半。
fn halves(r: D2D_RECT_F) -> [D2D_RECT_F; 2] {
    let middle = (r.left + r.right) / 2.0;
    [
        rect(r.left, r.top, middle, r.bottom),
        rect(middle, r.top, r.right, r.bottom),
    ]
}

/// 「完成」。`dy` 和填資料頁底部那一排的位移相同。
pub fn done_rect(lang: Lang, dy: f32) -> D2D_RECT_F {
    let w = text_button_width(texts::DONE.get(lang), 80.0);
    rect(SIDE_R - w, 398.0 + dy, SIDE_R, 430.0 + dy)
}

/// 提示或錯誤的範圍，最多兩行。
pub fn hint_rect(lang: Lang, dy: f32) -> D2D_RECT_F {
    let done = done_rect(lang, dy);
    let center = (done.top + done.bottom) / 2.0;
    rect(32.0, center - 18.0, done.left - 16.0, center + 18.0)
}

/// 子頁上可以點的東西，順序就是 Tab 的順序。
pub fn layout(lang: Lang, dy: f32) -> Vec<(Hit, D2D_RECT_F)> {
    let [install_view, uninstall_view] = halves(view_toggle_rect());
    let [light_view, dark_view] = halves(theme_toggle_rect());
    vec![
        (Hit::StageBackground, box_rect(LABELS[0].1)),
        (Hit::StageDark, box_rect(LABELS[1].1)),
        (Hit::StageUninstall, box_rect(LABELS[2].1)),
        (Hit::StageAspect, box_rect(LABELS[3].1)),
        (Hit::StageArrow, box_rect(LABELS[4].1)),
        (Hit::StageInstallView, install_view),
        (Hit::StageUninstallView, uninstall_view),
        (Hit::StageLightView, light_view),
        (Hit::StageDarkView, dark_view),
        (Hit::StageDone, done_rect(lang, dy)),
    ]
}

/// 預覽圖在 `area` 中的位置。圖片是依照 `fit` 畫的時候，一個圖片像素對一個螢幕像素。
/// 大小不符時（新的圖片還沒有畫好）等比例縮放到 `area`。
pub fn place(
    area: D2D_RECT_F,
    shot: (u32, u32),
    fit: (u32, u32),
    dpi: f32,
    center: bool,
) -> D2D_RECT_F {
    let k = dpi / 96.0;
    let (area_w, area_h) = (area.right - area.left, area.bottom - area.top);
    let (w, h) = shot;
    let exact = w <= fit.0 && h <= fit.1 && (fit.0 - w <= 1 || fit.1 - h <= 1);
    let (w, h) = if exact {
        (w as f32 / k, h as f32 / k)
    } else {
        let s = (area_w / w as f32).min(area_h / h as f32);
        (w as f32 * s, h as f32 * s)
    };
    let snap = |v: f32| (v * k).round() / k;
    let left = if center {
        area.left + (area_w - w) / 2.0
    } else {
        area.left
    };
    let (left, top) = (snap(left), snap(area.top));
    rect(left, top, left + w, top + h)
}

// ---------- 畫 ----------

/// 把預覽圖做成畫圖用的點陣圖。
pub fn bitmap(rt: &ID2D1HwndRenderTarget, shot: &Shot, dpi: f32) -> Option<ID2D1Bitmap> {
    if shot.pixels.len() != shot.width as usize * shot.height as usize * 4 {
        return None;
    }
    let size = D2D_SIZE_U {
        width: shot.width,
        height: shot.height,
    };
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
    };
    // SAFETY: 上面確認過 pixels 有 width × height × 4 個位元組，一列 width × 4，呼叫期間有效
    unsafe {
        rt.CreateBitmap(
            size,
            Some(shot.pixels.as_ptr().cast()),
            shot.width * 4,
            &props,
        )
    }
    .ok()
}

fn solid(g: &Gfx, c: D2D1_COLOR_F) -> &ID2D1SolidColorBrush {
    // SAFETY: 一般 COM 呼叫
    unsafe { g.brush.SetColor(&c) };
    &g.brush
}

fn draw_text(g: &Gfx, s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F) {
    // SAFETY: 一般 COM 呼叫
    unsafe {
        g.rt.DrawText(
            &wide(s),
            f,
            &r,
            solid(g, c),
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

fn fill_rounded(g: &Gfx, r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F) {
    let r = D2D1_ROUNDED_RECT {
        rect: r,
        radiusX: radius,
        radiusY: radius,
    };
    // SAFETY: 一般 COM 呼叫
    unsafe { g.rt.FillRoundedRectangle(&r, solid(g, c)) };
}

/// 鍵盤焦點框：2 DIP 的強調色，離元件 2 DIP。
fn ring(g: &Gfx, r: D2D_RECT_F, radius: f32, c: D2D1_COLOR_F) {
    let r = D2D1_ROUNDED_RECT {
        rect: rect(r.left - 3.0, r.top - 3.0, r.right + 3.0, r.bottom + 3.0),
        radiusX: radius + 3.0,
        radiusY: radius + 3.0,
    };
    // SAFETY: 一般 COM 呼叫
    unsafe { g.rt.DrawRoundedRectangle(&r, solid(g, c), 2.0, None) };
}

/// 畫預覽圖和外圍的細線。
fn draw_shot(app: &App, g: &Gfx, shot: &Shot, area: D2D_RECT_F, center: bool) {
    let Some(bmp) = &g.stage else {
        return;
    };
    let to = place(
        area,
        (shot.width, shot.height),
        app.stage_fit(),
        app.dpi,
        center,
    );
    let line = D2D1_COLOR_F {
        r: 128.0 / 255.0,
        g: 128.0 / 255.0,
        b: 128.0 / 255.0,
        a: 0.35,
    };
    // SAFETY: 一般 COM 呼叫
    unsafe {
        g.rt.DrawBitmap(
            bmp,
            Some(&to),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
        let around = rect(to.left - 0.5, to.top - 0.5, to.right + 0.5, to.bottom + 0.5);
        g.rt.DrawRectangle(&around, solid(g, line), 1.0, None);
    }
}

/// 填資料頁左下方的標籤、「變更…」和縮圖。
pub fn draw_entry(app: &App, g: &Gfx, fonts: &Fonts) {
    let t = app.theme();
    let lang = app.lang;
    let change = texts::STAGE_CHANGE.get(lang);
    let label = entry_label_rect();
    let left = label.right - fonts.width(change, &fonts.label);
    // 標籤和「變更…」在同一列。標籤太長時由字型格式加上「…」，兩者才不會疊在一起
    draw_text(
        g,
        texts::STAGE_TITLE.get(lang),
        &fonts.label,
        rect(label.left, label.top, left - 4.0, label.bottom),
        t.sub,
    );
    let color = if app.hover == Some(Hit::StageEdit) {
        t.accent_hover
    } else {
        t.accent
    };
    // 右邊多留 1 DIP，寬度的進位誤差才不會讓文字被截斷
    draw_text(
        g,
        change,
        &fonts.label,
        rect(left, label.top, label.right + 1.0, label.bottom),
        color,
    );
    match &app.stage.shot {
        Some(shot) => draw_shot(app, g, shot, thumb_area(), true),
        None => {
            // SAFETY: 一般 COM 呼叫
            unsafe { g.rt.FillRectangle(&thumb_area(), solid(g, t.track)) };
        }
    }
    if app.kfocus == Some(Hit::StageEdit) {
        ring(g, change_rect(lang), 6.0, t.accent);
    }
}

/// 兩個選項的切換鈕。`options` 是左右兩半的作用、文字和是否選取。
fn draw_toggle(
    app: &App,
    g: &Gfx,
    fonts: &Fonts,
    anim: &ToggleAnim,
    all: D2D_RECT_F,
    options: [(Hit, Text, bool); 2],
) {
    let t = app.theme();
    fill_rounded(g, all, 8.0, t.btn2);
    let selected = if app.dark {
        hex(0x636366, 1.0)
    } else {
        hex(0xffffff, 1.0)
    };
    let inner = |r: D2D_RECT_F| rect(r.left + 2.0, r.top + 2.0, r.right - 2.0, r.bottom - 2.0);
    // 游標回應畫在選取的底色下面
    for (((hit, _, on), r), hot) in options.into_iter().zip(halves(all)).zip(anim.hot) {
        let down = !on && app.pressed == Some(hit) && app.hover == Some(hit);
        // 按住時直接使用加強的顏色，不經過彈簧，按下的當下就看得到
        let fill = if down {
            shade(t.btn2_hover, app.dark)
        } else {
            D2D1_COLOR_F {
                a: hot.x.clamp(0.0, 1.0),
                ..t.btn2_hover
            }
        };
        if fill.a > 0.0 {
            fill_rounded(g, inner(r), 6.0, fill);
        }
    }
    let [left, right] = halves(all).map(inner);
    let shift = (right.left - left.left) * anim.thumb.x.clamp(0.0, 1.0);
    let thumb = rect(left.left + shift, left.top, left.right + shift, left.bottom);
    fill_rounded(g, thumb, 6.0, selected);
    for ((hit, label, _), r) in options.into_iter().zip(halves(all)) {
        draw_text(g, label.get(app.lang), &fonts.button, r, t.text);
        if app.kfocus == Some(hit) {
            ring(g, r, 8.0, t.accent);
        }
    }
}

/// 子頁。
pub fn draw(app: &App, g: &Gfx, fonts: &Fonts, button: &dyn Fn(Hit, &str, bool)) {
    let t = app.theme();
    let lang = app.lang;
    if let Some(shot) = &app.stage.shot {
        draw_shot(app, g, shot, preview_area(), true);
    }
    let Some(shown) = app.stage_shown() else {
        return;
    };
    let has_background = shown.background.is_some();
    for (i, (label, y)) in LABELS.iter().enumerate() {
        let dimmed = !has_background && (1..=3).contains(&i);
        let c = D2D1_COLOR_F {
            a: if dimmed { 0.4 } else { 1.0 },
            ..t.sub
        };
        draw_text(g, label.get(lang), &fonts.label, label_rect(*y), c);
    }

    let text = |t: Text| t.get(lang).to_string();
    let values = [
        (
            Hit::StageBackground,
            shown
                .background
                .as_deref()
                .map_or_else(|| text(texts::STAGE_NONE), file_name),
        ),
        (
            Hit::StageDark,
            shown
                .background_dark
                .as_deref()
                .map_or_else(|| text(texts::STAGE_SAME), file_name),
        ),
        (
            Hit::StageUninstall,
            match &shown.uninstall_background {
                UninstallBackground::Same => text(texts::STAGE_UNINSTALL_SAME),
                UninstallBackground::Plain => text(texts::STAGE_NONE),
                UninstallBackground::Image(path) => file_name(path),
            },
        ),
        (
            Hit::StageAspect,
            aspect_label(app.stage_shown_aspect()).to_string(),
        ),
        (
            Hit::StageArrow,
            match &shown.arrow {
                ArrowSource::Builtin => text(texts::STAGE_ARROW_DEFAULT),
                ArrowSource::Hidden => text(texts::STAGE_ARROW_HIDDEN),
                ArrowSource::Png(path) => file_name(path),
            },
        ),
    ];
    for ((hit, value), (_, y)) in values.iter().zip(LABELS) {
        let bx = box_rect(y);
        let value = fonts.fit(value, &fonts.field, bx.right - bx.left - 42.0, 1);
        app.draw_dropdown(
            g,
            fonts,
            &t,
            &DropdownDraw {
                hit: *hit,
                bx,
                text: &value,
                text_color: t.text,
                edge: t.box_border,
                edge_width: 1.0,
                alpha: if app.enabled(*hit) { 1.0 } else { 0.4 },
            },
        );
    }

    let uninstall = app.stage.uninstall_view;
    draw_toggle(
        app,
        g,
        fonts,
        &app.view_toggle,
        view_toggle_rect(),
        [
            (Hit::StageInstallView, texts::STAGE_VIEW_INSTALL, !uninstall),
            (
                Hit::StageUninstallView,
                texts::STAGE_VIEW_UNINSTALL,
                uninstall,
            ),
        ],
    );
    let dark = app.stage.dark_view;
    draw_toggle(
        app,
        g,
        fonts,
        &app.theme_toggle,
        theme_toggle_rect(),
        [
            (Hit::StageLightView, texts::STAGE_LIGHT, !dark),
            (Hit::StageDarkView, texts::STAGE_NIGHT, dark),
        ],
    );

    button(Hit::StageDone, texts::DONE.get(lang), true);

    let error = app.stage.error.as_ref().or(app.stage.broken.as_ref());
    let (hint, color) = match error {
        Some(e) => (e.as_str(), t.danger_text),
        None if !has_background => (texts::STAGE_DROP_HINT.get(lang), t.sub),
        None => return,
    };
    let area = hint_rect(lang, app.stage_dy());
    let width = area.right - area.left;
    let shown = fonts.fit(hint, &fonts.hint, width, 2);
    // `hint` 格式從上面開始排，所以依照行數決定上緣，整段才會和「完成」垂直置中
    let half = if fonts.fits_one_line(&shown, &fonts.hint, width) {
        8.0
    } else {
        16.0
    };
    let center = (area.top + area.bottom) / 2.0;
    draw_text(
        g,
        &shown,
        &fonts.hint,
        rect(area.left, center - half, area.right, center + half + 2.0),
        color,
    );
}

#[cfg(test)]
mod tests {
    use builder::{BuildConfig, BuildError, IconSource, Scan, ScanFile};
    use payload::InstallScope;
    use ui::text;

    use super::*;
    use crate::view::{
        FIELD_X, Loaded, Stop, adv_toggle_rect, change_folder_rect, field_box, form_dy,
        form_error_rect, form_height, info_rect, make_rect, page_height, reset_rect,
    };

    fn scan(folder: &str) -> Scan {
        Scan {
            source: PathBuf::from("Nope").join(folder),
            files: vec![ScanFile {
                path: "App.exe".into(),
                size: 1,
            }],
            total_bytes: 1,
            exes: vec!["App.exe".into()],
        }
    }

    fn give_icon(app: &mut App, png: u8) {
        let req = app.preview_request().expect("有表單");
        app.finish_preview(req.gen_id, Ok(Some(vec![png])));
    }

    /// 停在填資料頁、圖示已經算好的 App。
    fn app_with_config(config: Option<BuildConfig>) -> App {
        let mut app = App::new(96.0, false, Lang::ZhTw);
        // 不讀取執行測試的電腦的「減少動態」設定
        app.read_reduced = || false;
        app.finish_loading(Loaded {
            result: Ok((
                scan("app"),
                config.map(|c| (PathBuf::from("Nope").join("app.dew.json"), c)),
            )),
        });
        app.view_h = page_height(app.page, app.adv_open);
        give_icon(&mut app, 1);
        app
    }

    fn app() -> App {
        app_with_config(None)
    }

    fn done(gen_id: u64, aspect: Aspect) -> Result<StageDone, StageError> {
        Ok(StageDone {
            gen_id,
            aspect,
            shot: Shot {
                width: 2,
                height: 1,
                pixels: vec![0; 8],
            },
        })
    }

    fn bad_picture(name: &str, arrow: bool) -> StageError {
        StageError::Picture(BuildError::BadPicture {
            path: name.into(),
            arrow,
            detail: String::new(),
        })
    }

    /// 取出要求並回報成功。
    fn answer(app: &mut App, aspect: Aspect) -> StageReq {
        let req = app.stage_request().expect("應該有要求");
        app.finish_stage(req.gen_id, done(req.gen_id, aspect));
        req
    }

    fn background(name: &str) -> Choice {
        Choice::Background(Some(PathBuf::from(name)))
    }

    fn form_stage(app: &App) -> StageSettings {
        app.form.as_ref().unwrap().stage()
    }

    fn can_fill(app: &mut App) {
        app.user_typed(1, "1.0");
        app.user_typed(3, "com.example.app");
    }

    #[test]
    fn 選擇背景圖之後收到成功的結果才寫進表單() {
        let mut app = app();
        answer(&mut app, Aspect::Standard);
        app.open_stage(false);
        let before = form_stage(&app);
        app.choose_stage(background("a.jpg"), false);
        let req = app.stage_request().unwrap();
        assert_eq!(req.aspect, None);
        assert_eq!(req.background, Some("a.jpg".into()));
        assert_eq!(form_stage(&app), before);
        app.finish_stage(req.gen_id, done(req.gen_id, Aspect::Wide));
        assert_eq!(form_stage(&app).background, Some("a.jpg".into()));
        assert_eq!(form_stage(&app).aspect, Aspect::Wide);
        assert_eq!(app.stage.pick, None);
        assert_eq!(app.stage.aspect, Aspect::Wide);
        assert!(app.stage_request().is_none(), "不為了確定的比例再要求一次");
    }

    #[test]
    fn 選擇失敗時表單和預覽不變並以原本的設定重新要求一次() {
        let mut app = app();
        answer(&mut app, Aspect::Standard);
        app.open_stage(false);
        answer(&mut app, Aspect::Standard);
        let (before, shot, version) = (form_stage(&app), app.stage.shot.clone(), app.stage.version);
        app.choose_stage(background("掃描檔.png"), true);
        let req = app.stage_request().unwrap();
        app.finish_stage(req.gen_id, Err(bad_picture("掃描檔.png", false)));
        assert_eq!(form_stage(&app), before);
        assert_eq!((app.stage.shot.clone(), app.stage.version), (shot, version));
        assert_eq!(app.stage.pick, None);
        assert!(app.stage.error.as_ref().unwrap().contains("掃描檔.png"));
        assert_eq!(app.form_error(), app.stage.error);
        let again = app.stage_request().unwrap();
        assert_eq!(again.background, before.background);
        assert_eq!(again.aspect, Some(before.aspect));
        app.finish_stage(again.gen_id, done(again.gen_id, Aspect::Standard));
        assert!(app.stage_request().is_none());
        assert!(
            app.stage.error.is_some(),
            "重新畫好原本的設定時錯誤仍然顯示"
        );
    }

    #[test]
    fn 回到填資料頁時清除沒有套用的選擇的錯誤() {
        let mut app = app();
        answer(&mut app, Aspect::Standard);
        app.open_stage(false);
        app.choose_stage(background("a.jpg"), true);
        let req = app.stage_request().unwrap();
        app.finish_stage(req.gen_id, Err(bad_picture("a.jpg", false)));
        assert!(app.stage.error.is_some());
        app.close_stage(false);
        assert_eq!(app.stage.error, None);
        assert_eq!(app.form_error(), None);
    }

    #[test]
    fn 離開子頁之後才失敗的選擇在填資料頁顯示錯誤() {
        let mut app = app();
        answer(&mut app, Aspect::Standard);
        app.open_stage(false);
        app.choose_stage(background("a.jpg"), true);
        let before = form_stage(&app);
        app.close_stage(false);
        let req = app.stage_request().unwrap();
        app.finish_stage(req.gen_id, Err(bad_picture("a.jpg", false)));
        assert_eq!(app.page, Page::Form);
        assert_eq!(form_stage(&app), before);
        assert_eq!(app.stage.pick, None);
        assert!(app.stage.error.as_ref().unwrap().contains("a.jpg"));
        assert_eq!(app.form_error(), app.stage.error);
    }

    #[test]
    fn 連續選擇兩次時忽略第一次的結果() {
        let mut app = app();
        app.open_stage(false);
        app.choose_stage(background("a.jpg"), false);
        let first = app.stage_request().unwrap();
        app.choose_stage(Choice::Arrow(ArrowSource::Hidden), false);
        let second = app.stage_request().unwrap();
        assert_eq!(second.background, Some("a.jpg".into()));
        assert_eq!(second.arrow, ArrowSource::Hidden);
        app.finish_stage(first.gen_id, done(first.gen_id, Aspect::Wide));
        assert!(app.stage.shot.is_none() && app.stage.pick.is_some());
        app.finish_stage(second.gen_id, done(second.gen_id, Aspect::Classic));
        assert_eq!(form_stage(&app).arrow, ArrowSource::Hidden);
        assert_eq!(form_stage(&app).aspect, Aspect::Classic);
    }

    #[test]
    fn 重新選擇相同的檔案仍然產生新的要求() {
        let mut app = app();
        app.open_stage(false);
        app.choose_stage(background("a.jpg"), true);
        answer(&mut app, Aspect::Wide);
        assert!(app.stage_request().is_none());
        app.choose_stage(background("a.jpg"), true);
        answer(&mut app, Aspect::Wide);
        let arrow = Choice::Arrow(ArrowSource::Png("arrow.png".into()));
        app.choose_stage(arrow.clone(), true);
        answer(&mut app, Aspect::Wide);
        app.choose_stage(arrow, true);
        assert!(app.stage_request().is_some());
    }

    #[test]
    fn 從選單選擇目前的項目時不做任何事() {
        let mut app = app();
        app.open_stage(false);
        for choice in [
            Choice::Background(None),
            Choice::Arrow(ArrowSource::Builtin),
            Choice::Dark(None),
            Choice::Aspect(Aspect::Standard),
        ] {
            app.choose_stage(choice, false);
            assert_eq!(app.stage.pick, None);
        }
    }

    #[test]
    fn 移除背景圖之後沒有深色背景圖而且比例是_10_7() {
        let mut app = app();
        app.open_stage(false);
        app.choose_stage(background("a.jpg"), true);
        answer(&mut app, Aspect::Wide);
        app.choose_stage(Choice::Dark(Some("dark.jpg".into())), true);
        answer(&mut app, Aspect::Wide);
        assert_eq!(form_stage(&app).background_dark, Some("dark.jpg".into()));
        app.choose_stage(Choice::Background(None), false);
        let req = app.stage_request().unwrap();
        assert_eq!(req.background_dark, None);
        assert_eq!(req.aspect, Some(Aspect::Standard));
        app.finish_stage(req.gen_id, done(req.gen_id, Aspect::Standard));
        assert_eq!(form_stage(&app).background_dark, None);
        assert_eq!(form_stage(&app).aspect, Aspect::Standard);
    }

    #[test]
    fn 選擇還沒確認時不能製作_離開子頁之後的結果仍然寫進表單() {
        let mut app = app();
        can_fill(&mut app);
        assert!(app.enabled(Hit::Make));
        app.open_stage(false);
        app.choose_stage(background("a.jpg"), false);
        assert!(!app.enabled(Hit::Make));
        app.close_stage(false);
        assert!(!app.enabled(Hit::Make));
        let req = answer(&mut app, Aspect::Square);
        assert_eq!(req.fit, (128, 90), "填資料頁以縮圖的大小重新要求");
        assert!(app.enabled(Hit::Make));
        assert_eq!(form_stage(&app).aspect, Aspect::Square);
    }

    #[test]
    fn 內容沒有改變時不要求_改變時各要求一次() {
        let mut app = app();
        answer(&mut app, Aspect::Standard);
        assert!(app.stage_request().is_none());
        let changes: [fn(&mut App); 8] = [
            |a| {
                a.user_typed(0, "  New Name  ");
            },
            App::toggle_scope_machine,
            App::toggle_scope_changeable,
            |a| give_icon(a, 2),
            |a| a.dark = true,
            |a| a.dpi = 144.0,
            |a| a.lang = Lang::En,
            |a| {
                a.user_typed(1, "9.9");
            },
        ];
        for (i, change) in changes.iter().enumerate() {
            change(&mut app);
            assert!(app.stage_request().is_some(), "第 {i} 項");
            assert!(app.stage_request().is_none(), "第 {i} 項");
        }
        app.user_typed(0, "New Name");
        assert!(app.stage_request().is_none(), "只差頭尾空白");
        app.open_stage(false);
        let req = app.stage_request().unwrap();
        assert_eq!(req.fit, (456, 369));
        assert_eq!(req.scale, 1.5);
        assert_eq!(req.name, "New Name");
        assert_eq!(req.icon, Some(vec![2]));
        assert!(req.machine && !req.scope_changeable);
        app.stage.dark_view = false;
        assert!(!app.stage_request().unwrap().dark);
    }

    /// 以每格 1/60 秒推進指定的秒數。
    fn run_for(app: &mut App, seconds: f32) {
        for _ in 0..(seconds * 60.0).round() as u32 {
            app.step_dt(1.0 / 60.0, std::time::Instant::now());
        }
    }

    /// 把游標移到子頁某個項目的中心。
    fn point_at(app: &mut App, hit: Hit) {
        let r = app.layout().into_iter().find(|(h, _)| *h == hit).unwrap().1;
        app.mouse_move((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        assert_eq!(app.hover, Some(hit));
    }

    fn hot_targets(app: &App) -> [[f32; 2]; 2] {
        [&app.view_toggle, &app.theme_toggle].map(|t| t.hot.map(|h| h.target))
    }

    #[test]
    fn 游標移到沒有選取的一半才有回應() {
        let mut app = app();
        app.open_stage(false);
        let none = [[0.0, 0.0], [0.0, 0.0]];
        // 依序是游標所在的項目和預期的目標。一開始兩組都選取左半
        let left_selected = [
            (Hit::StageInstallView, none),
            (Hit::StageUninstallView, [[0.0, 1.0], [0.0, 0.0]]),
            (Hit::StageLightView, none),
            (Hit::StageDarkView, [[0.0, 0.0], [0.0, 1.0]]),
        ];
        let right_selected = [
            (Hit::StageInstallView, [[1.0, 0.0], [0.0, 0.0]]),
            (Hit::StageUninstallView, none),
            (Hit::StageLightView, [[0.0, 0.0], [1.0, 0.0]]),
            (Hit::StageDarkView, none),
        ];
        for (right, cases) in [(false, left_selected), (true, right_selected)] {
            app.set_uninstall_view(right);
            app.set_dark_view(right);
            for (hit, want) in cases {
                point_at(&mut app, hit);
                assert_eq!(hot_targets(&app), want, "{right} {hit:?}");
                assert!(want == none || app.animating(), "{right} {hit:?}");
            }
        }
        point_at(&mut app, Hit::StageInstallView);
        app.mouse_leave();
        assert_eq!(hot_targets(&app), none);
    }

    #[test]
    fn 切換時選取的底色滑到另一半() {
        let mut app = app();
        app.open_stage(false);
        app.set_uninstall_view(true);
        assert_eq!(app.view_toggle.thumb.target, 1.0);
        assert_eq!(app.view_toggle.thumb.x, 0.0);
        assert!(app.animating());
        run_for(&mut app, 1.0);
        assert_eq!(app.view_toggle.thumb.x, 1.0);
        assert!(!app.animating());
        app.set_dark_view(true);
        assert_eq!(app.theme_toggle.thumb.target, 1.0);
        assert_eq!(app.theme_toggle.thumb.x, 0.0);
        run_for(&mut app, 1.0);
        assert_eq!(app.theme_toggle.thumb.x, 1.0);
        assert!(!app.animating());
    }

    #[test]
    fn 切換途中再切換回來時從目前的位置返回() {
        let mut app = app();
        app.open_stage(false);
        app.set_uninstall_view(true);
        run_for(&mut app, 0.1);
        let x = app.view_toggle.thumb.x;
        assert!(x > 0.0 && x < 1.0);
        app.set_uninstall_view(false);
        assert_eq!(app.view_toggle.thumb.x, x);
        assert_eq!(app.view_toggle.thumb.target, 0.0);
        run_for(&mut app, 1.0 / 60.0);
        assert!((app.view_toggle.thumb.x - x).abs() < 0.15);
        run_for(&mut app, 1.0);
        assert_eq!(app.view_toggle.thumb.x, 0.0);
    }

    #[test]
    fn 選擇解除安裝的背景圖時底色一起滑過去() {
        let mut app = app_with_background();
        assert_eq!(app.view_toggle.thumb.target, 0.0);
        app.choose_stage(uninstall_image("u.jpg"), true);
        assert_eq!(app.view_toggle.thumb.target, 1.0);
        assert!(app.animating());
    }

    #[test]
    fn 開啟子頁時底色直接在定位() {
        let mut app = app();
        app.dark = true;
        app.open_stage(false);
        assert_eq!(app.theme_toggle.thumb.x, 1.0);
        assert_eq!(app.theme_toggle.thumb.target, 1.0);
        // 上一次停在解除安裝畫面，重新開啟時回到安裝畫面
        app.set_uninstall_view(true);
        run_for(&mut app, 1.0);
        app.close_stage(false);
        app.open_stage(false);
        assert_eq!(app.view_toggle.thumb.x, 0.0);
        assert_eq!(hot_targets(&app), [[0.0, 0.0], [0.0, 0.0]]);
    }

    #[test]
    fn 減少動態時底色直接到位() {
        let mut app = app();
        app.open_stage(false);
        app.read_reduced = || true;
        app.set_uninstall_view(true);
        app.set_dark_view(true);
        assert_eq!(app.view_toggle.thumb.x, 1.0);
        assert_eq!(app.theme_toggle.thumb.x, 1.0);
    }

    #[test]
    fn 圖示還沒準備好時不要求() {
        let mut app = App::new(96.0, false, Lang::ZhTw);
        assert!(app.stage_request().is_none());
        app.finish_loading(Loaded {
            result: Ok((scan("app"), None)),
        });
        assert!(app.stage_request().is_none());
        give_icon(&mut app, 1);
        assert!(app.stage_request().is_some());
    }

    #[test]
    fn 設定檔指定的圖片不存在時顯示錯誤而且不重複要求() {
        let mut cfg = config();
        cfg.background = Some("missing.jpg".into());
        let mut app = app_with_config(Some(cfg));
        let req = app.stage_request().unwrap();
        app.finish_stage(req.gen_id, Err(bad_picture("missing.jpg", false)));
        assert!(app.stage.broken.as_ref().unwrap().contains("missing.jpg"));
        assert!(app.stage.shot.is_none());
        assert_eq!(app.form_error(), app.stage.broken);
        assert!(app.stage_request().is_none());
        app.open_stage(false);
        assert!(app.stage.broken.is_some());
        app.choose_stage(Choice::Background(None), false);
        answer(&mut app, Aspect::Standard);
        assert_eq!(app.stage.broken, None);
    }

    #[test]
    fn 沒有背景圖時三個選單不能按() {
        let mut app = app();
        app.open_stage(false);
        let stops = |hits: &[Hit]| -> Vec<Stop> { hits.iter().map(|h| Stop::Btn(*h)).collect() };
        assert_eq!(
            app.tab_stops(),
            stops(&[
                Hit::StageBackground,
                Hit::StageArrow,
                Hit::StageInstallView,
                Hit::StageUninstallView,
                Hit::StageLightView,
                Hit::StageDarkView,
                Hit::StageDone,
            ])
        );
        assert!(app.stage_menu(Hit::StageDark).is_none());
        assert!(app.stage_menu(Hit::StageUninstall).is_none());
        assert!(app.stage_menu(Hit::StageAspect).is_none());
        app.choose_stage(uninstall_image("u.jpg"), true);
        app.choose_stage(Choice::Uninstall(UninstallBackground::Plain), false);
        assert_eq!(app.stage.pick, None);
        assert!(!app.stage.uninstall_view);
        app.choose_stage(background("a.jpg"), false);
        assert_eq!(
            app.tab_stops(),
            stops(&[
                Hit::StageBackground,
                Hit::StageDark,
                Hit::StageUninstall,
                Hit::StageAspect,
                Hit::StageArrow,
                Hit::StageInstallView,
                Hit::StageUninstallView,
                Hit::StageLightView,
                Hit::StageDarkView,
                Hit::StageDone,
            ])
        );
    }

    #[test]
    fn 安裝畫面的四個選單的項目和打勾的項目() {
        let mut app = app();
        app.open_stage(false);
        let labels = |app: &App, hit| {
            let menu = app.stage_menu(hit).unwrap();
            let labels: Vec<String> = menu.items.into_iter().map(|(l, _)| l).collect();
            (labels, menu.checked)
        };
        let want = |items: &[&str], checked: usize| {
            (
                items.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                checked,
            )
        };
        assert_eq!(
            labels(&app, Hit::StageBackground),
            want(&["無", "選擇圖片…"], 0)
        );
        assert_eq!(
            labels(&app, Hit::StageArrow),
            want(&["預設樣式", "不顯示", "選擇圖片…"], 0)
        );
        app.choose_stage(background("folder/a.jpg"), true);
        app.choose_stage(Choice::Arrow(ArrowSource::Png("arrow.png".into())), true);
        assert_eq!(
            labels(&app, Hit::StageBackground),
            want(&["無", "a.jpg", "選擇圖片…"], 1)
        );
        assert_eq!(
            labels(&app, Hit::StageDark),
            want(&["與背景圖相同", "選擇圖片…"], 0)
        );
        assert_eq!(
            labels(&app, Hit::StageAspect),
            want(&["10:7", "16:9", "4:3", "1:1", "3:4"], 0)
        );
        assert_eq!(
            labels(&app, Hit::StageArrow),
            want(&["預設樣式", "不顯示", "arrow.png", "選擇圖片…"], 2)
        );
    }

    fn uninstall_image(name: &str) -> Choice {
        Choice::Uninstall(UninstallBackground::Image(name.into()))
    }

    /// 停在子頁、已經選好背景圖的 App。
    fn app_with_background() -> App {
        let mut app = app();
        app.open_stage(false);
        app.choose_stage(background("a.jpg"), true);
        answer(&mut app, Aspect::Wide);
        app
    }

    #[test]
    fn 解除安裝畫面的選單在三種設定的項目和打勾的項目() {
        let mut app = app_with_background();
        let check_menu = |app: &App, items: &[&str], checked: usize| {
            let menu = app.stage_menu(Hit::StageUninstall).unwrap();
            let labels: Vec<&str> = menu.items.iter().map(|(l, _)| l.as_str()).collect();
            assert_eq!((labels.as_slice(), menu.checked), (items, checked));
        };
        check_menu(&app, &["與安裝畫面相同", "無", "選擇圖片…"], 0);
        app.choose_stage(uninstall_image("folder/u.jpg"), true);
        check_menu(&app, &["與安裝畫面相同", "u.jpg", "無", "選擇圖片…"], 1);
        app.choose_stage(Choice::Uninstall(UninstallBackground::Plain), false);
        check_menu(&app, &["與安裝畫面相同", "無", "選擇圖片…"], 1);
        let menu = app.stage_menu(Hit::StageUninstall).unwrap();
        assert_eq!(menu.items[2].1, MenuAction::Pick(PickTarget::Uninstall));
        assert!(!PickTarget::Uninstall.png_only());
    }

    #[test]
    fn 每一種選擇之後預覽顯示看得到變化的畫面() {
        let mut app = app_with_background();
        let plain = Choice::Uninstall(UninstallBackground::Plain);
        let arrow = Choice::Arrow(ArrowSource::Hidden);
        // 依序是選擇、選擇前是否預覽解除安裝畫面、選擇後是否預覽解除安裝畫面
        let steps = [
            (uninstall_image("u.jpg"), false, true),
            (arrow, true, true),
            (Choice::Arrow(ArrowSource::Builtin), false, false),
            (Choice::Aspect(Aspect::Square), true, true),
            (Choice::Dark(Some("d.jpg".into())), true, false),
            (plain, false, true),
            (Choice::Aspect(Aspect::Classic), true, false),
            (background("b.jpg"), true, false),
            (Choice::Background(None), true, false),
        ];
        for (choice, before, after) in steps {
            app.stage.uninstall_view = before;
            app.choose_stage(choice.clone(), false);
            assert_eq!(app.stage.uninstall_view, after, "{choice:?}");
            answer(&mut app, Aspect::Wide);
        }
        assert_eq!(
            form_stage(&app).uninstall_background,
            UninstallBackground::Same
        );
    }

    #[test]
    fn 選擇和目前相同時不切換預覽的畫面() {
        let mut app = app_with_background();
        for before in [false, true] {
            for choice in [
                background("a.jpg"),
                Choice::Dark(None),
                Choice::Uninstall(UninstallBackground::Same),
                Choice::Aspect(Aspect::Wide),
            ] {
                app.stage.uninstall_view = before;
                app.choose_stage(choice, false);
                assert_eq!(app.stage.pick, None);
                assert_eq!(app.stage.uninstall_view, before);
            }
        }
    }

    #[test]
    fn 切換預覽的畫面時各要求一次_回到填資料頁的縮圖是安裝畫面() {
        let mut app = app_with_background();
        for uninstall in [true, false, true] {
            app.stage.uninstall_view = uninstall;
            assert_eq!(answer(&mut app, Aspect::Wide).uninstall, uninstall);
            assert!(app.stage_request().is_none());
        }
        app.close_stage(false);
        assert!(!app.stage_request().unwrap().uninstall);
        app.open_stage(false);
        assert!(!app.stage.uninstall_view);
    }

    #[test]
    fn 解除安裝畫面的圖片無法使用時表單不變並顯示檔名() {
        let mut app = app_with_background();
        let before = form_stage(&app);
        app.choose_stage(uninstall_image("壞圖.png"), true);
        let req = app.stage_request().unwrap();
        assert!(req.uninstall);
        assert_eq!(
            req.uninstall_background,
            UninstallBackground::Image("壞圖.png".into())
        );
        app.finish_stage(req.gen_id, Err(bad_picture("壞圖.png", false)));
        assert_eq!(form_stage(&app), before);
        assert!(app.stage.error.as_ref().unwrap().contains("壞圖.png"));
    }

    #[test]
    fn 拖到子頁的圖片依照預覽的畫面和有無背景圖決定用途() {
        for (has_background, uninstall) in
            [(false, false), (false, true), (true, false), (true, true)]
        {
            let mut app = if has_background {
                app_with_background()
            } else {
                let mut app = app();
                app.open_stage(false);
                app
            };
            app.stage.uninstall_view = uninstall;
            app.drop_on_stage("drop.png".into());
            let pick = app.stage.pick.clone().unwrap();
            let what = format!("{has_background} {uninstall}");
            if has_background && uninstall {
                assert_eq!(pick.background, Some("a.jpg".into()), "{what}");
                assert_eq!(
                    pick.uninstall_background,
                    UninstallBackground::Image("drop.png".into()),
                    "{what}"
                );
                assert!(app.stage.uninstall_view, "{what}");
            } else {
                assert_eq!(pick.background, Some("drop.png".into()), "{what}");
                assert_eq!(pick.uninstall_background, UninstallBackground::Same);
                assert!(!app.stage.uninstall_view, "{what}");
            }
        }
    }

    #[test]
    fn 解除安裝畫面不使用背景圖時選擇的比例寫進表單() {
        let mut app = app_with_background();
        app.choose_stage(Choice::Uninstall(UninstallBackground::Plain), false);
        answer(&mut app, Aspect::Wide);
        app.choose_stage(Choice::Aspect(Aspect::Portrait), false);
        answer(&mut app, Aspect::Portrait);
        assert_eq!(form_stage(&app).aspect, Aspect::Portrait);
        assert_eq!(
            form_stage(&app).uninstall_background,
            UninstallBackground::Plain
        );
    }

    #[test]
    fn 進出子頁保留資料和進階狀態_焦點依照操作方式() {
        let mut app = app();
        app.open_stage(false);
        app.close_stage(false);
        app.toggle_advanced();
        app.view_h = 600.0;
        app.user_typed(2, "Lai");
        assert!(app.wheel(-240.0, 96.0));
        for _ in 0..100 {
            app.step();
            std::thread::sleep(std::time::Duration::from_millis(2));
            if !app.scrolling() {
                break;
            }
        }
        let scroll = app.scroll_x();
        assert!(scroll > 0.0);
        app.open_stage(true);
        assert_eq!(app.kfocus, Some(Hit::StageBackground));
        app.set_client_height(480);
        app.close_stage(true);
        assert_eq!(app.kfocus, Some(Hit::StageEdit));
        app.set_client_height(600);
        assert!(app.adv_open);
        assert_eq!(app.field_text(2), "Lai");
        assert_eq!(app.scroll_x(), scroll);
        app.open_stage(false);
        assert_eq!(app.kfocus, None);
        app.close_stage(false);
        assert_eq!(app.kfocus, None);
    }

    #[test]
    fn 子頁的視窗高度和完成的位置和收起的填資料頁相同() {
        assert_eq!(
            page_height(Page::Stage, true),
            page_height(Page::Form, false)
        );
        for view_h in [480.0, 450.0] {
            for lang in Lang::ALL {
                let mut app = app();
                app.lang = lang;
                can_fill(&mut app);
                app.view_h = view_h;
                let rect_of = |app: &App, hit| {
                    let r = app.layout().into_iter().find(|(h, _)| *h == hit).unwrap().1;
                    (r.top, r.bottom)
                };
                let make = rect_of(&app, Hit::Make);
                app.open_stage(false);
                // 視窗放得下時兩者完全相同；放不下時填資料頁改用捲動的底部區域，相差 4 DIP
                let done = rect_of(&app, Hit::StageDone);
                let slack = if view_h < 480.0 { 4.0 } else { 0.0 };
                assert!(
                    (done.0 - make.0).abs() <= slack,
                    "{view_h} {done:?} {make:?}"
                );
                assert!(
                    (done.1 - make.1).abs() <= slack,
                    "{view_h} {done:?} {make:?}"
                );
            }
        }
    }

    #[test]
    fn 回到歡迎頁再開啟另一個資料夾時舊的結果被忽略() {
        let mut app = app();
        answer(&mut app, Aspect::Standard);
        app.user_typed(0, "Other");
        let old = app.stage_request().unwrap();
        let version = app.stage.version;
        app.reset();
        app.finish_stage(old.gen_id, done(old.gen_id, Aspect::Wide));
        assert!(app.stage.shot.is_none());
        assert!(app.stage.version > version);
        app.finish_loading(Loaded {
            result: Ok((scan("other"), None)),
        });
        app.finish_stage(old.gen_id, done(old.gen_id, Aspect::Wide));
        assert!(app.stage.shot.is_none());
        give_icon(&mut app, 3);
        assert!(app.stage_request().unwrap().gen_id > old.gen_id);
    }

    fn config() -> BuildConfig {
        BuildConfig {
            readable_id: "com.example.app".into(),
            name: "Haze".into(),
            publisher: "Lai".into(),
            copyright: String::new(),
            folder_name: "Haze".into(),
            conflict_folder_name: None,
            main_exe: "App.exe".into(),
            path_exe: None,
            desktop_shortcut: false,
            file_types: Vec::new(),
            icon: IconSource::FromMainExe,
            round_icon: false,
            aspect: Aspect::Standard,
            background: None,
            background_dark: None,
            uninstall_background: Default::default(),
            arrow: ArrowSource::Builtin,
            scope_default: InstallScope::User,
            scope_locked: false,
            source: PathBuf::from("Nope").join("app"),
        }
    }

    #[test]
    fn 從設定檔開啟之後修改的值寫進打包設定() {
        let mut app = app_with_config(Some(config()));
        can_fill(&mut app);
        app.open_stage(false);
        app.choose_stage(background("a.jpg"), true);
        app.choose_stage(Choice::Arrow(ArrowSource::Hidden), false);
        answer(&mut app, Aspect::Portrait);
        let (saved, _) = app.form.as_ref().unwrap().build_config().unwrap();
        assert_eq!(saved.background, Some("a.jpg".into()));
        assert_eq!(saved.aspect, Aspect::Portrait);
        assert_eq!(saved.arrow, ArrowSource::Hidden);
    }

    fn overlap(a: &D2D_RECT_F, b: &D2D_RECT_F) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    fn check(what: &str, items: &[(&str, D2D_RECT_F)], height: f32) {
        for (i, (na, a)) in items.iter().enumerate() {
            assert!(
                a.left >= 0.0 && a.right <= W && a.top >= 0.0 && a.bottom <= height,
                "{what}：{na} 超出視窗"
            );
            for (nb, b) in &items[i + 1..] {
                assert!(!overlap(a, b), "{what}：{na} 跟 {nb} 重疊");
            }
        }
    }

    #[test]
    fn 兩頁的項目在四種語言都不重疊也不超出視窗() {
        for lang in Lang::ALL {
            for adv in [false, true] {
                let dy = form_dy(adv);
                let mut items = vec![
                    // 標籤和「變更…」在同一列，標籤畫到「變更…」的左邊為止
                    ("安裝畫面", rect(32.0, 272.0, change_rect(lang).left, 288.0)),
                    ("變更", change_rect(lang)),
                    ("縮圖", thumb_area()),
                    ("圖示按鈕", rect(32.0, 230.0, 160.0, 258.0)),
                    ("資料夾資訊", info_rect(dy, lang)),
                    ("返回", reset_rect(dy, lang)),
                    ("變更資料夾", change_folder_rect(dy, lang)),
                    ("製作", make_rect(dy, lang)),
                    ("紅字", form_error_rect(dy)),
                    ("主程式", field_box(crate::view::MAIN_Y)),
                    ("進階", adv_toggle_rect(lang)),
                ];
                assert!(thumb_area().right < FIELD_X);
                // 資料夾資訊和紅字的範圍上下相接，紅字在按鈕下面
                items.retain(|(n, _)| *n != "資料夾資訊" || adv);
                check(&format!("{lang:?} 填資料頁"), &items, form_height(adv));
            }
            let dy = form_dy(false);
            let mut items = vec![
                ("預覽", preview_area()),
                ("提示", hint_rect(lang, dy)),
                ("畫面切換", view_toggle_rect()),
                ("深淺色切換", theme_toggle_rect()),
                ("完成", done_rect(lang, dy)),
            ];
            for (_, y) in LABELS {
                items.push(("標籤", label_rect(y)));
            }
            for (_, y) in &LABELS {
                items.push(("框", box_rect(*y)));
            }
            check(&format!("{lang:?} 子頁"), &items, form_height(false));
        }
    }

    #[test]
    fn 每一種文字在四種語言都放得進它的位置() {
        // SAFETY: 建 DirectWrite 工廠的一般呼叫
        let dw: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap();
        let mut bad = Vec::new();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            let need = |s: &str, f: &IDWriteTextFormat| text::measure(&dw, s, f, 10_000.0).0;
            let mut one = |s: &str, f: &IDWriteTextFormat, room: f32| {
                let n = need(s, f);
                if n > room {
                    bad.push(format!("{lang:?} {s}：需要 {n}，只有 {room}"));
                }
            };
            // 標籤和「變更…」在同一列，兩者之間至少留 4
            let change = texts::STAGE_CHANGE.get(lang);
            let link = need(change, &fonts.label);
            one(
                texts::STAGE_TITLE.get(lang),
                &fonts.label,
                160.0 - 32.0 - link - 4.0,
            );
            one(
                change,
                &fonts.label,
                change_rect(lang).right - change_rect(lang).left - 8.0,
            );
            for (label, _) in LABELS {
                one(label.get(lang), &fonts.label, SIDE_R - SIDE_X);
            }
            for value in [
                texts::STAGE_NONE,
                texts::STAGE_SAME,
                texts::STAGE_UNINSTALL_SAME,
                texts::STAGE_ARROW_DEFAULT,
                texts::STAGE_ARROW_HIDDEN,
            ] {
                one(value.get(lang), &fonts.field, SIDE_R - SIDE_X - 42.0);
            }
            for (half, all) in [
                (texts::STAGE_VIEW_INSTALL, view_toggle_rect()),
                (texts::STAGE_VIEW_UNINSTALL, view_toggle_rect()),
                (texts::STAGE_LIGHT, theme_toggle_rect()),
                (texts::STAGE_NIGHT, theme_toggle_rect()),
            ] {
                let [left, _] = halves(all);
                one(half.get(lang), &fonts.button, left.right - left.left - 4.0);
            }
            let done = done_rect(lang, 0.0);
            one(
                texts::DONE.get(lang),
                &fonts.button,
                done.right - done.left - 16.0,
            );
            let hint = hint_rect(lang, 0.0);
            let width = hint.right - hint.left;
            let long = "Screenshot 2026-01-01 120000.png";
            for s in [
                texts::STAGE_DROP_HINT.get(lang).to_string(),
                texts::STAGE_DRAW_FAILED.get(lang).to_string(),
                builder::build_message(
                    &match bad_picture(long, false) {
                        StageError::Picture(e) => e,
                        StageError::Draw(_) => unreachable!(),
                    },
                    lang,
                ),
                builder::build_message(
                    &match bad_picture(long, true) {
                        StageError::Picture(e) => e,
                        StageError::Draw(_) => unreachable!(),
                    },
                    lang,
                ),
            ] {
                if fonts.fit(&s, &fonts.hint, width, 2) != s {
                    bad.push(format!("{lang:?} {s}：兩行放不下"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn 預覽圖大小相符時一個圖片像素對一個螢幕像素() {
        let r = place(thumb_area(), (192, 134), (192, 135), 144.0, true);
        assert!((r.right - r.left - 128.0).abs() < 0.001);
        assert!((r.bottom - r.top - 134.0 / 1.5).abs() < 0.001);
        assert_eq!(r.left, 32.0);
        assert_eq!((r.top * 1.5).fract(), 0.0);
        // 還在使用另一頁大小的圖片時，等比例放進目前的範圍
        let r = place(preview_area(), (128, 90), (304, 246), 96.0, true);
        assert_eq!((r.left, r.top, r.right), (32.0, 28.0, 336.0));
        // 直式的預覽圖在範圍中左右置中，上緣對齊
        let r = place(preview_area(), (185, 246), (304, 246), 96.0, true);
        assert_eq!((r.left, r.top, r.bottom), (92.0, 28.0, 274.0));
    }
}
