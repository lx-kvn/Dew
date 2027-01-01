//! 安裝畫面的設定：「安裝畫面」分頁的版面和畫畫，以及使用者的選擇和預覽的要求
//! （任務單 199、203、206）。分頁和鍵盤焦點的規則在 `view.rs`，系統選單和對話方塊在
//! `window.rs`。切換鈕的畫法和動畫也在這裡，分頁列和預覽的兩組切換鈕共用。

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
use windows_numerics::Vector2;

use crate::form::StageSettings;
use crate::stage::{self, StageDone, StageError, StageReq};
use crate::texts;
use crate::view::{App, DropdownDraw, Fonts, FormTab, Gfx, Hit, Page, W, shade};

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
    /// 預覽是不是深色。
    pub dark_view: bool,
    /// 預覽是不是解除安裝畫面。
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

/// 一組切換鈕的動畫。`N` 是選項的數量。
pub struct ToggleAnim<const N: usize = 2> {
    /// 選取的底色的位置，單位是選項的索引。
    pub thumb: Spring,
    /// 各個選項的游標回應，0 到 1。
    pub hot: [Spring; N],
}

impl<const N: usize> ToggleAnim<N> {
    /// 底色直接放在第 `selected` 個選項，沒有游標回應。
    pub fn new(selected: usize) -> Self {
        Self {
            thumb: Spring::new(selected as f32, 0.3, 1.0),
            hot: [Spring::new(0.0, 0.15, 1.0); N],
        }
    }

    /// 依照選取的選項和游標停在哪一個選項設定目標，傳回目標有沒有改變。選取的選項按下去
    /// 沒有作用，所以沒有游標回應。
    fn aim(&mut self, selected: usize, hovered: Option<usize>) -> bool {
        let mut changed = false;
        let mut set = |spring: &mut Spring, target: f32| {
            changed |= spring.target != target;
            spring.target = target;
        };
        set(&mut self.thumb, selected as f32);
        for (i, hot) in self.hot.iter_mut().enumerate() {
            let on = i != selected && hovered == Some(i);
            set(hot, if on { 1.0 } else { 0.0 });
        }
        changed
    }

    fn settle(&mut self) {
        self.thumb.settle();
        self.hot.iter_mut().for_each(Spring::settle);
    }

    /// 底色直接到位，游標回應歸零。換頁時使用。
    pub(crate) fn calm(&mut self) {
        self.thumb.settle();
        self.hot = [Spring::new(0.0, 0.15, 1.0); N];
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

    /// 切換預覽是安裝畫面還是解除安裝畫面。
    pub fn set_uninstall_view(&mut self, uninstall: bool) {
        self.stage.uninstall_view = uninstall;
        self.sync_toggles();
    }

    /// 切換預覽是淺色還是深色。
    pub fn set_dark_view(&mut self, dark: bool) {
        self.stage.dark_view = dark;
        self.sync_toggles();
    }

    /// 系統的深淺色改變。預覽原本和 App 的深淺色相同時跟著改變，切換鈕直接到位。使用者
    /// 已經把預覽切到另一種時不變。
    pub fn set_system_dark(&mut self, dark: bool) {
        if dark == self.dark {
            return;
        }
        let follow = self.stage.dark_view == self.dark;
        self.dark = dark;
        if follow {
            self.set_dark_view(dark);
            self.theme_toggle.thumb.settle();
        }
    }

    /// 依照目前的選取和游標位置設定分頁列和兩組切換鈕的動畫目標。
    pub fn sync_toggles(&mut self) {
        let hover = self.hover.filter(|_| self.page == Page::Form);
        let index = |hits: &[Hit]| hits.iter().position(|h| hover == Some(*h));
        let tab = index(&FormTab::ALL.map(Hit::Tab));
        let view = index(&[Hit::StageInstallView, Hit::StageUninstallView]);
        let theme = index(&[Hit::StageLightView, Hit::StageDarkView]);
        let mut changed = self.tab_toggle.aim(self.tab as usize, tab);
        changed |= self
            .view_toggle
            .aim(usize::from(self.stage.uninstall_view), view);
        changed |= self
            .theme_toggle
            .aim(usize::from(self.stage.dark_view), theme);
        if changed {
            self.kick();
            if self.reduced {
                self.tab_toggle.settle();
                self.view_toggle.settle();
                self.theme_toggle.settle();
            }
        }
    }

    /// 把拖到「安裝畫面」分頁的圖片當作背景圖。預覽解除安裝畫面而且有背景圖時，當作解除安裝畫面的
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

    /// 預覽圖最大的寬和高（像素）。
    fn stage_fit(&self) -> (u32, u32) {
        let area = preview_area();
        let px = |v: f32| (v * self.dpi / 96.0).round() as u32;
        (px(area.right - area.left), px(area.bottom - area.top))
    }

    /// 需要新的預覽時傳回要求，不需要時傳回 `None`。
    pub fn stage_request(&mut self) -> Option<StageReq> {
        // 在其他分頁也要求預覽。切換到「安裝畫面」時可以立刻看到，不能使用的圖片也能在
        // 其他分頁發現
        if self.page != Page::Form {
            return None;
        }
        // 圖示還沒有算好時不要求，才不會先出現錯誤的圖示
        self.icon_png()?;
        let form = self.form.as_ref()?;
        let key = StageKey {
            lang: self.lang,
            dark: self.stage.dark_view,
            name: form.name.trim().to_string(),
            version: form.version.clone(),
            folder: form.folder_name(),
            icon: self.preview_version,
            machine: form.scope_default() == payload::InstallScope::Machine,
            changeable: !form.scope_locked(),
            settings: self.stage_shown()?,
            uninstall: self.stage.uninstall_view,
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

/// 左欄五個選單的左緣和右緣。
const LIST_X: f32 = 32.0;
const LIST_R: f32 = 200.0;
/// 右欄預覽的左緣和右緣。
const PREVIEW_X: f32 = 224.0;
const PREVIEW_R: f32 = W - 32.0;

/// 預覽放置的範圍。
pub fn preview_area() -> D2D_RECT_F {
    rect(PREVIEW_X, 88.0, PREVIEW_R, 334.0)
}

/// 左欄各項的標籤和標籤的 y。
const LABELS: [(Text, f32); 5] = [
    (texts::STAGE_BACKGROUND, 68.0),
    (texts::STAGE_DARK, 142.0),
    (texts::STAGE_UNINSTALL, 216.0),
    (texts::STAGE_ASPECT, 290.0),
    (texts::STAGE_ARROW, 364.0),
];

fn label_rect(y: f32) -> D2D_RECT_F {
    rect(LIST_X, y, LIST_R, y + 16.0)
}

fn box_rect(label_y: f32) -> D2D_RECT_F {
    rect(LIST_X, label_y + 20.0, LIST_R, label_y + 50.0)
}

/// 右欄的標籤「預覽」。
fn preview_label_rect() -> D2D_RECT_F {
    rect(PREVIEW_X, 68.0, PREVIEW_R, 84.0)
}

/// 沒有背景圖時顯示拖放提示的範圍。這時預覽是 10:7，下緣在提示的上面。
fn drop_hint_rect() -> D2D_RECT_F {
    rect(PREVIEW_X, 308.0, PREVIEW_R, 324.0)
}

/// 「安裝」和「解除安裝」的切換鈕整體。寬度和預覽的範圍相同。
fn view_toggle_rect() -> D2D_RECT_F {
    rect(PREVIEW_X, 346.0, PREVIEW_R, 376.0)
}

/// 「淺色」和「深色」的切換鈕整體。
fn theme_toggle_rect() -> D2D_RECT_F {
    rect(PREVIEW_X, 384.0, PREVIEW_R, 414.0)
}

/// 把切換鈕由左到右分成 `N` 等分。
pub(crate) fn segments<const N: usize>(r: D2D_RECT_F) -> [D2D_RECT_F; N] {
    let step = (r.right - r.left) / N as f32;
    std::array::from_fn(|i| {
        let left = r.left + step * i as f32;
        rect(left, r.top, left + step, r.bottom)
    })
}

/// 「安裝畫面」分頁上可以點的東西，順序就是 Tab 的順序。
pub fn layout() -> Vec<(Hit, D2D_RECT_F)> {
    let [install_view, uninstall_view] = segments(view_toggle_rect());
    let [light_view, dark_view] = segments(theme_toggle_rect());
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
    ]
}

/// 預覽圖在 `area` 中的位置。圖片是依照 `fit` 畫的時候，一個圖片像素對一個螢幕像素。
/// 大小不符時（新的圖片還沒有畫好）等比例縮放到 `area`。
pub fn place(area: D2D_RECT_F, shot: (u32, u32), fit: (u32, u32), dpi: f32) -> D2D_RECT_F {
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
    // 左右置中，上緣對齊
    let (left, top) = (snap(area.left + (area_w - w) / 2.0), snap(area.top));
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
fn draw_shot(app: &App, g: &Gfx, shot: &Shot, area: D2D_RECT_F) {
    let Some(bmp) = &g.stage else {
        return;
    };
    let to = place(area, (shot.width, shot.height), app.stage_fit(), app.dpi);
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

/// 有錯誤的項目在文字左邊的驚嘆號圖示：直徑和它到文字的距離。
const BADGE: f32 = 13.0;
const BADGE_GAP: f32 = 5.0;

/// 圖示和寬 `text_w` 的文字當成一組，在 `r` 中水平置中。`cy` 是文字筆畫的中心。
/// 傳回圖示的範圍和文字的範圍。
fn badge_layout(r: D2D_RECT_F, text_w: f32, cy: f32) -> (D2D_RECT_F, D2D_RECT_F) {
    let left = (r.left + r.right - (BADGE + BADGE_GAP + text_w)) / 2.0;
    let icon = rect(left, cy - BADGE / 2.0, left + BADGE, cy + BADGE / 2.0);
    let text = rect(
        icon.right + BADGE_GAP,
        r.top,
        icon.right + BADGE_GAP + text_w,
        r.bottom,
    );
    (icon, text)
}

/// 按鈕文字在 `r` 中置中時，筆畫中心的 y。漢字和大寫字母的中心大約在基線上方 0.36 個字級。
fn stroke_center(f: &IDWriteTextFormat, r: D2D_RECT_F) -> f32 {
    let mut method = DWRITE_LINE_SPACING_METHOD_DEFAULT;
    let (mut line, mut baseline) = (0.0, 0.0);
    // SAFETY: 一般 COM 呼叫，輸出參數是本函式擁有的
    unsafe {
        if f.GetLineSpacing(&mut method, &mut line, &mut baseline)
            .is_err()
        {
            return (r.top + r.bottom) / 2.0;
        }
        (r.top + r.bottom - line) / 2.0 + baseline - 0.36 * f.GetFontSize()
    }
}

/// 圓形的驚嘆號圖示。以圖形繪製，`mark` 是驚嘆號的顏色。
fn draw_badge(
    rt: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    icon: D2D_RECT_F,
    fill: D2D1_COLOR_F,
    mark: D2D1_COLOR_F,
) {
    let (cx, cy) = (
        (icon.left + icon.right) / 2.0,
        (icon.top + icon.bottom) / 2.0,
    );
    let dot = |y: f32, radius: f32| D2D1_ELLIPSE {
        point: Vector2 { X: cx, Y: y },
        radiusX: radius,
        radiusY: radius,
    };
    let bar = D2D1_ROUNDED_RECT {
        rect: rect(cx - 1.0, cy - 3.75, cx + 1.0, cy + 1.25),
        radiusX: 1.0,
        radiusY: 1.0,
    };
    // SAFETY: 一般 COM 呼叫
    unsafe {
        brush.SetColor(&fill);
        rt.FillEllipse(&dot(cy, BADGE / 2.0), brush);
        brush.SetColor(&mark);
        rt.FillRoundedRectangle(&bar, brush);
        rt.FillEllipse(&dot(cy + 3.25, 1.15), brush);
    }
}

/// 切換鈕選取中項目的底色。
fn thumb_color(dark: bool) -> D2D1_COLOR_F {
    if dark {
        hex(0x636366, 1.0)
    } else {
        hex(0xffffff, 1.0)
    }
}

/// 兩個或三個選項的切換鈕。`options` 是由左到右各個選項的作用、文字，以及文字要不要使用
/// 紅色。使用紅色的項目在文字左邊加上驚嘆號圖示。`selected` 是選取的選項。
pub(crate) fn draw_toggle<const N: usize>(
    app: &App,
    g: &Gfx,
    fonts: &Fonts,
    anim: &ToggleAnim<N>,
    all: D2D_RECT_F,
    selected: usize,
    options: [(Hit, Text, bool); N],
) {
    let t = app.theme();
    fill_rounded(g, all, 8.0, t.btn2);
    let thumb_color = thumb_color(app.dark);
    let inner = |r: D2D_RECT_F| rect(r.left + 2.0, r.top + 2.0, r.right - 2.0, r.bottom - 2.0);
    let parts: [D2D_RECT_F; N] = segments(all);
    // 游標回應畫在選取的底色下面
    for (i, (((hit, ..), r), hot)) in options.iter().zip(parts).zip(&anim.hot).enumerate() {
        let down = i != selected && app.pressed == Some(*hit) && app.hover == Some(*hit);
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
    let first = inner(parts[0]);
    let step = (all.right - all.left) / N as f32;
    let shift = step * anim.thumb.x.clamp(0.0, (N - 1) as f32);
    let thumb = rect(
        first.left + shift,
        first.top,
        first.right + shift,
        first.bottom,
    );
    fill_rounded(g, thumb, 6.0, thumb_color);
    for (i, ((hit, label, bad), r)) in options.into_iter().zip(parts).enumerate() {
        let color = if bad { t.danger_button } else { t.text };
        let label = label.get(app.lang);
        if bad {
            let (text_w, _) = fonts.measure(label, &fonts.button);
            let (icon, mut text) = badge_layout(r, text_w, stroke_center(&fonts.button, r));
            // 多留一點寬度，文字才不會因為小數誤差被截成刪節號。中心不變
            text.left -= 2.0;
            text.right += 2.0;
            let mark = if i == selected { thumb_color } else { t.btn2 };
            draw_badge(&g.rt, &g.brush, icon, t.danger_button, mark);
            draw_text(g, label, &fonts.button, text, color);
        } else {
            draw_text(g, label, &fonts.button, r, color);
        }
        if app.kfocus == Some(hit) {
            ring(g, r, 8.0, t.accent);
        }
    }
}

/// 「安裝畫面」分頁。
pub fn draw(app: &App, g: &Gfx, fonts: &Fonts) {
    let t = app.theme();
    let lang = app.lang;
    draw_text(
        g,
        texts::STAGE_PREVIEW.get(lang),
        &fonts.label,
        preview_label_rect(),
        t.sub,
    );
    if let Some(shot) = &app.stage.shot {
        draw_shot(app, g, shot, preview_area());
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

    draw_toggle(
        app,
        g,
        fonts,
        &app.view_toggle,
        view_toggle_rect(),
        usize::from(app.stage.uninstall_view),
        [
            (Hit::StageInstallView, texts::STAGE_VIEW_INSTALL, false),
            (Hit::StageUninstallView, texts::STAGE_VIEW_UNINSTALL, false),
        ],
    );
    draw_toggle(
        app,
        g,
        fonts,
        &app.theme_toggle,
        theme_toggle_rect(),
        usize::from(app.stage.dark_view),
        [
            (Hit::StageLightView, texts::STAGE_LIGHT, false),
            (Hit::StageDarkView, texts::STAGE_NIGHT, false),
        ],
    );

    // 錯誤顯示在底部的紅字，這裡只有拖放的提示
    if !has_background {
        draw_text(
            g,
            texts::STAGE_DROP_HINT.get(lang),
            &fonts.hint,
            drop_hint_rect(),
            t.sub,
        );
    }
}

#[cfg(test)]
mod tests {
    use builder::{BuildConfig, BuildError, IconSource, Scan, ScanFile};
    use payload::InstallScope;
    use ui::text;

    use super::*;
    use crate::view::{FormTab, Loaded, Stop, form_height};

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
        app.view_h = form_height();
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

    /// 切換到「安裝畫面」分頁。
    fn open_stage(app: &mut App) {
        app.set_tab(FormTab::Stage, false);
    }

    /// 切換回「程式」分頁。
    fn leave_stage(app: &mut App) {
        app.set_tab(FormTab::App, false);
    }

    fn can_fill(app: &mut App) {
        app.user_typed(1, "1.0");
        app.user_typed(3, "com.example.app");
    }

    #[test]
    fn 選擇背景圖之後收到成功的結果才寫進表單() {
        let mut app = app();
        answer(&mut app, Aspect::Standard);
        open_stage(&mut app);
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
        open_stage(&mut app);
        assert!(app.stage_request().is_none());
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
    fn 切換分頁時清除沒有套用的選擇的錯誤() {
        let mut app = app();
        answer(&mut app, Aspect::Standard);
        open_stage(&mut app);
        app.choose_stage(background("a.jpg"), true);
        let req = app.stage_request().unwrap();
        app.finish_stage(req.gen_id, Err(bad_picture("a.jpg", false)));
        assert!(app.stage.error.is_some());
        leave_stage(&mut app);
        assert_eq!(app.stage.error, None);
        assert_eq!(app.form_error(), None);
    }

    #[test]
    fn 離開安裝畫面分頁之後才失敗的選擇仍然顯示錯誤() {
        let mut app = app();
        answer(&mut app, Aspect::Standard);
        open_stage(&mut app);
        app.choose_stage(background("a.jpg"), true);
        let before = form_stage(&app);
        leave_stage(&mut app);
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
        open_stage(&mut app);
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
        open_stage(&mut app);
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
        open_stage(&mut app);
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
        open_stage(&mut app);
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
    fn 選擇還沒確認時不能製作_切換分頁之後的結果仍然寫進表單() {
        let mut app = app();
        can_fill(&mut app);
        assert!(app.enabled(Hit::Make));
        open_stage(&mut app);
        app.choose_stage(background("a.jpg"), false);
        assert!(!app.enabled(Hit::Make));
        leave_stage(&mut app);
        assert!(!app.enabled(Hit::Make));
        let req = answer(&mut app, Aspect::Square);
        assert_eq!(req.fit, (304, 246), "在其他分頁以相同的大小要求預覽");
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
            |a| a.set_dark_view(true),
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
        app.stage.last = None;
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

    /// 把游標移到目前分頁某個項目的中心。
    fn point_at(app: &mut App, hit: Hit) {
        let r = app.layout().into_iter().find(|(h, _)| *h == hit).unwrap().1;
        app.mouse_move((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        assert_eq!(app.hover, Some(hit));
    }

    #[test]
    fn 切換分頁不要求新的預覽() {
        let mut app = app();
        answer(&mut app, Aspect::Standard);
        for tab in [FormTab::Stage, FormTab::Advanced, FormTab::App] {
            app.set_tab(tab, false);
            assert!(app.stage_request().is_none(), "{tab:?}");
        }
    }

    #[test]
    fn 不在安裝畫面分頁也會發現不能使用的圖片() {
        let mut cfg = config();
        cfg.background = Some("missing.jpg".into());
        let mut app = app_with_config(Some(cfg));
        assert_eq!(app.tab, FormTab::App);
        let req = app.stage_request().unwrap();
        app.finish_stage(req.gen_id, Err(bad_picture("missing.jpg", false)));
        assert!(app.stage.broken.as_ref().unwrap().contains("missing.jpg"));
        assert_eq!(app.form_error(), app.stage.broken);
    }

    fn hot_targets(app: &App) -> [[f32; 2]; 2] {
        [&app.view_toggle, &app.theme_toggle].map(|t| t.hot.map(|h| h.target))
    }

    #[test]
    fn 游標移到沒有選取的一半才有回應() {
        let mut app = app();
        open_stage(&mut app);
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
        open_stage(&mut app);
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
        open_stage(&mut app);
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
    fn 開啟資料夾時切換鈕的底色直接在定位() {
        let mut app = App::new(96.0, true, Lang::ZhTw);
        app.read_reduced = || false;
        app.finish_loading(Loaded {
            result: Ok((scan("app"), None)),
        });
        assert_eq!(app.theme_toggle.thumb.x, 1.0);
        assert_eq!(app.theme_toggle.thumb.target, 1.0);
        assert_eq!(app.view_toggle.thumb.x, 0.0);
        assert_eq!(hot_targets(&app), [[0.0, 0.0], [0.0, 0.0]]);
    }

    #[test]
    fn 減少動態時底色直接到位() {
        let mut app = app();
        open_stage(&mut app);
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
        open_stage(&mut app);
        assert!(app.stage.broken.is_some());
        app.choose_stage(Choice::Background(None), false);
        answer(&mut app, Aspect::Standard);
        assert_eq!(app.stage.broken, None);
    }

    #[test]
    fn 沒有背景圖時三個選單不能按() {
        let mut app = app();
        open_stage(&mut app);
        // 中間是傳入的項目，前面是分頁列，後面是底部的按鈕。製作是灰的，不走
        let stops = |hits: &[Hit]| -> Vec<Stop> {
            std::iter::once(Hit::Tab(FormTab::Stage))
                .chain(hits.iter().copied())
                .chain([Hit::Reset, Hit::ChangeFolder])
                .map(Stop::Btn)
                .collect()
        };
        assert_eq!(
            app.tab_stops(),
            stops(&[
                Hit::StageBackground,
                Hit::StageArrow,
                Hit::StageInstallView,
                Hit::StageUninstallView,
                Hit::StageLightView,
                Hit::StageDarkView,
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
            ])
        );
    }

    #[test]
    fn 安裝畫面的四個選單的項目和打勾的項目() {
        let mut app = app();
        open_stage(&mut app);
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

    /// 停在「安裝畫面」分頁、已經選好背景圖的 App。
    fn app_with_background() -> App {
        let mut app = app();
        open_stage(&mut app);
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
    fn 切換預覽的畫面時各要求一次_切換分頁之後維持() {
        let mut app = app_with_background();
        for uninstall in [true, false, true] {
            app.stage.uninstall_view = uninstall;
            assert_eq!(answer(&mut app, Aspect::Wide).uninstall, uninstall);
            assert!(app.stage_request().is_none());
        }
        leave_stage(&mut app);
        assert!(app.stage_request().is_none());
        open_stage(&mut app);
        assert!(app.stage.uninstall_view);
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
    fn 拖到安裝畫面的圖片依照預覽的畫面和有無背景圖決定用途() {
        for (has_background, uninstall) in
            [(false, false), (false, true), (true, false), (true, true)]
        {
            let mut app = if has_background {
                app_with_background()
            } else {
                let mut app = app();
                open_stage(&mut app);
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
    fn 切換分頁保留資料_焦點依照操作方式() {
        let mut app = app();
        app.user_typed(2, "Lai");
        app.set_tab(FormTab::Stage, true);
        assert_eq!(app.kfocus, Some(Hit::Tab(FormTab::Stage)));
        app.set_tab(FormTab::App, false);
        assert_eq!(app.kfocus, None);
        assert_eq!(app.field_text(2), "Lai");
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
        open_stage(&mut app);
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
    fn 安裝畫面分頁的標籤和預覽不重疊() {
        let mut items = vec![
            ("預覽標籤", preview_label_rect()),
            ("預覽", preview_area()),
            ("畫面切換", view_toggle_rect()),
            ("深淺色切換", theme_toggle_rect()),
        ];
        for (_, y) in LABELS {
            items.push(("標籤", label_rect(y)));
            items.push(("框", box_rect(y)));
        }
        check("安裝畫面", &items, form_height());
        // 提示在預覽的範圍內。沒有背景圖時預覽是 10:7，下緣在提示的上面
        let shot = place(preview_area(), (304, 213), (304, 246), 96.0);
        assert!(shot.bottom <= drop_hint_rect().top);
        assert!(drop_hint_rect().bottom <= view_toggle_rect().top);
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
            for (label, y) in LABELS {
                let r = label_rect(y);
                one(label.get(lang), &fonts.label, r.right - r.left);
            }
            let r = preview_label_rect();
            one(
                texts::STAGE_PREVIEW.get(lang),
                &fonts.label,
                r.right - r.left,
            );
            for value in [
                texts::STAGE_NONE,
                texts::STAGE_SAME,
                texts::STAGE_UNINSTALL_SAME,
                texts::STAGE_ARROW_DEFAULT,
                texts::STAGE_ARROW_HIDDEN,
            ] {
                one(value.get(lang), &fonts.field, LIST_R - LIST_X - 42.0);
            }
            for (half, all) in [
                (texts::STAGE_VIEW_INSTALL, view_toggle_rect()),
                (texts::STAGE_VIEW_UNINSTALL, view_toggle_rect()),
                (texts::STAGE_LIGHT, theme_toggle_rect()),
                (texts::STAGE_NIGHT, theme_toggle_rect()),
            ] {
                let [left, _] = segments(all);
                one(half.get(lang), &fonts.button, left.right - left.left - 4.0);
            }
            let r = drop_hint_rect();
            one(
                texts::STAGE_DROP_HINT.get(lang),
                &fonts.hint,
                r.right - r.left,
            );
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn 預覽圖大小相符時一個圖片像素對一個螢幕像素() {
        let r = place(preview_area(), (456, 368), (456, 369), 144.0);
        assert!((r.right - r.left - 304.0).abs() < 0.001);
        assert!((r.bottom - r.top - 368.0 / 1.5).abs() < 0.001);
        assert_eq!(r.left, 224.0);
        assert_eq!((r.top * 1.5).fract(), 0.0);
        // 大小不符時（新的圖片還沒有畫好）等比例放進目前的範圍
        let r = place(preview_area(), (128, 90), (304, 246), 96.0);
        assert_eq!((r.left, r.top, r.right), (224.0, 88.0, 528.0));
        // 直式的預覽圖在範圍中左右置中，上緣對齊
        let r = place(preview_area(), (185, 246), (304, 246), 96.0);
        assert_eq!((r.left, r.top, r.bottom), (284.0, 88.0, 334.0));
    }

    fn factory() -> IDWriteFactory {
        // SAFETY: 建 DirectWrite 工廠的一般呼叫
        unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap()
    }

    /// 分頁中可以放文字和圖示的範圍。
    fn tab_inners() -> [D2D_RECT_F; 3] {
        segments::<3>(crate::view::tab_bar_rect())
            .map(|r| rect(r.left + 2.0, r.top + 2.0, r.right - 2.0, r.bottom - 2.0))
    }

    #[test]
    fn 有錯誤的分頁放得下圖示() {
        let dw = factory();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            for (tab, r) in FormTab::ALL.into_iter().zip(tab_inners()) {
                let need =
                    BADGE + BADGE_GAP + fonts.measure(tab.label().get(lang), &fonts.button).0;
                let room = r.right - r.left;
                assert!(need < room, "{lang:?} {tab:?}：需要 {need}，只有 {room}");
            }
        }
    }

    #[test]
    fn 圖示和文字置中() {
        let dw = factory();
        for lang in Lang::ALL {
            let fonts = Fonts::new(&dw, lang).unwrap();
            for (tab, r) in FormTab::ALL.into_iter().zip(tab_inners()) {
                let w = fonts.measure(tab.label().get(lang), &fonts.button).0;
                let cy = stroke_center(&fonts.button, r);
                let (icon, text) = badge_layout(r, w, cy);
                let (left, right) = (icon.left - r.left, r.right - text.right);
                assert!(
                    (left - right).abs() < 1.0,
                    "{lang:?} {tab:?}：{left} {right}"
                );
                assert_eq!(text.left - icon.right, BADGE_GAP);
                assert!(((icon.top + icon.bottom) / 2.0 - cy).abs() < 0.01);
                assert!(icon.top >= r.top && icon.bottom <= r.bottom, "{cy}");
            }
        }
    }

    #[test]
    fn 分頁的圖示對比足夠() {
        // WCAG 的相對亮度
        let light = |c: D2D1_COLOR_F| {
            let f = |v: f32| {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
        };
        use ui::color::{DARK, LIGHT};
        let mut low = Vec::new();
        for (name, t, dark) in [("淺色", LIGHT, false), ("深色", DARK, true)] {
            for (state, bg) in [("選取", thumb_color(dark)), ("沒有選取", t.btn2)] {
                let (a, b) = (light(t.danger_button), light(bg));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                if ratio < 3.0 {
                    low.push(format!("{name}{state} {ratio:.2}"));
                }
            }
        }
        assert!(low.is_empty(), "{low:?}");
    }
}
