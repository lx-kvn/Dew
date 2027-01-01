//! 截圖：不開視窗，把畫面畫到圖片上存成 PNG（放大倍率由呼叫的人指定）。給 `examples/ui_shots.rs` 用，
//! 改了畫面之後拿來並排比對。圖是程式自己畫的，不是拍螢幕，不會拍到別的東西。

use std::path::Path;

use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, GENERIC_WRITE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::core::{HSTRING, Result};

use super::gfx::{BackgroundSources, Fonts, Gfx, IconSources, arrow_kind};
use super::view::{App, ICON};
use super::{Lang, LocationReason, Outcome, Recycled, Screen};
use crate::busy::BusyApp;

/// 要拍哪一格。
#[derive(Clone, Debug)]
pub enum Scene {
    /// 視窗剛開起來的樣子（拖曳頁；`Screen::already_installed` 時是「已安裝」頁）
    Initial,
    /// 拖曳到一半、已經在目的地上面
    Dragging,
    /// 做事中、進度 40%
    Working,
    /// 顯示拖曳以外操作的說明
    Hint,
    /// 安裝中，滑鼠移到「取消」上
    CancelHover,
    /// 按下「取消」之後，正在還原
    Cancelling,
    /// 解除安裝倒數中：進度條約 15%、有「復原」按鈕
    Grace,
    /// 圖示已經放進資料夾，正在等待系統管理員權限
    Waiting,
    /// 拖曳頁在原位，顯示上次沒有取得系統管理員權限的說明
    Denied,
    /// 某個結果頁
    Result(Outcome),
    /// 結果頁，用鍵盤把焦點移到第一個按鈕
    ResultKeyboard(Outcome),
    /// 撞名時的頁面（詢問頁，或找不到可用名稱時無法安裝的頁面）
    Conflict,
    /// 滑鼠在勾選框上
    ScopeHover,
    /// 滑鼠在勾選框上並按住
    ScopePressed,
    /// 第一次安裝時已經更換安裝位置，值是新的路徑
    Moved(String),
    /// 滑鼠移到「變更…」上
    ChangeHover,
    /// 不能使用選擇的位置，值是原因和建議的位置
    Unusable(LocationReason, Option<String>),
    /// 「正在結束」的頁面，帶畫面上原本列出的程式
    Ending(Vec<BusyApp>),
    /// 完成畫面，桌面捷徑的勾選框是未勾選
    DesktopOff(Outcome),
    /// 完成畫面，鍵盤焦點在桌面捷徑的勾選框
    DesktopFocus(Outcome),
    /// 拖曳頁，鍵盤焦點在安裝範圍的勾選框
    ScopeFocus,
    /// 解除安裝畫面，鍵盤焦點在 App 圖示
    IconFocus,
    /// 解除安裝完成畫面按過「移到資源回收筒」之後。`None` 是等待結果中，`Some` 是收到結果
    /// （裡面的 `None` 代表無法得知結果）。
    Recycle(Outcome, Option<Option<Recycled>>),
}

/// 畫好的一格。像素是預乘透明度的 BGRA，每一列的長度是 `width * 4`，沒有補齊的位元組。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// 畫截圖用的工具組。建好之後可以拍很多張。
pub struct Shooter {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    wic: IWICImagingFactory,
    fonts: Fonts,
    /// 放大倍率，2 代表 192 DPI。
    scale: f32,
}

impl Shooter {
    pub fn new(lang: Lang, scale: f32) -> Result<Self> {
        // SAFETY: 一般 COM 呼叫。COM 不收掉：截圖工具用完就結束行程
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let fonts = Fonts::new(&dw, lang)?;
            Ok(Self {
                d2d,
                dw,
                wic,
                fonts,
                scale,
            })
        }
    }

    /// 畫布大小依照視窗的比例。
    fn canvas(&self, width: u32, height: u32) -> Result<(IWICBitmap, ID2D1RenderTarget)> {
        let (pw, ph) = (
            (width as f32 * self.scale) as u32,
            (height as f32 * self.scale) as u32,
        );
        if pw == 0 || ph == 0 {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: 一般 COM 呼叫
        unsafe {
            let bmp = self.wic.CreateBitmap(
                pw,
                ph,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                ..Default::default()
            };
            let rt = self.d2d.CreateWicBitmapRenderTarget(&bmp, &props)?;
            Ok((bmp, rt))
        }
    }

    /// 改變放大倍率。
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
    }

    /// 畫一格存成 `path`（PNG）。`dark` 是系統的深淺色。
    pub fn shoot(&self, screen: &Screen, scene: &Scene, dark: bool, path: &Path) -> Result<()> {
        let bmp = self.paint(screen, scene, dark)?;
        save_png(&self.wic, &bmp, path)
    }

    /// 畫一格並傳回像素。`dark` 是系統的深淺色。
    pub fn render(&self, screen: &Screen, scene: &Scene, dark: bool) -> Result<Shot> {
        let bmp = self.paint(screen, scene, dark)?;
        let (mut width, mut height) = (0u32, 0u32);
        // SAFETY: width 和 height 是本函式的輸出變數
        unsafe { bmp.GetSize(&mut width, &mut height)? };
        let stride = width * 4;
        let mut pixels = vec![0u8; stride as usize * height as usize];
        // SAFETY: pixels 的長度是 stride × height，WIC 由切片取得同一個長度
        unsafe { bmp.CopyPixels(std::ptr::null(), stride, &mut pixels)? };
        Ok(Shot {
            width,
            height,
            pixels,
        })
    }

    /// 把一格畫到新的點陣圖上。
    fn paint(&self, screen: &Screen, scene: &Scene, dark: bool) -> Result<IWICBitmap> {
        let mut app = App::new(
            96.0 * self.scale,
            self.dw.clone(),
            self.fonts.clone(),
            screen.clone(),
            dark,
            false,
        );
        let background = BackgroundSources::load(&self.wic, screen.background.as_ref());
        let picture = background.pick(dark);
        app.set_backdrop(picture.map(|p| p.luminance));
        let icons = IconSources::load(&self.wic, &screen.icon, &screen.arrow, screen.aspect);
        app.set_arrow(arrow_kind(
            &screen.arrow,
            icons.arrow.is_some(),
            false,
            screen.background.is_some(),
            picture.is_some(),
        ));
        match scene {
            Scene::Initial => {}
            Scene::Dragging => app.shot_dragging(),
            Scene::Working => app.shot_working(),
            Scene::Hint => app.shot_hint(),
            Scene::CancelHover => app.shot_cancel_hover(),
            Scene::Cancelling => app.shot_cancelling(),
            Scene::Grace => app.shot_grace(),
            Scene::Waiting => app.shot_waiting(),
            Scene::Denied => app.shot_denied(),
            Scene::Result(o) => app.show_result(o),
            Scene::ResultKeyboard(o) => {
                app.show_result(o);
                app.shot_focus();
            }
            Scene::Conflict => app.shot_conflict(),
            Scene::ScopeHover => app.shot_scope_hover(),
            Scene::ScopeFocus => app.shot_scope_focus(),
            Scene::IconFocus => app.shot_icon_focus(),
            Scene::Moved(path) => app.shot_moved(path),
            Scene::ChangeHover => app.shot_change_hover(),
            Scene::Unusable(reason, suggested) => app.shot_unusable(reason, suggested.as_deref()),
            Scene::ScopePressed => app.shot_scope_pressed(),
            Scene::Ending(apps) => app.shot_ending(apps),
            Scene::DesktopOff(o) => {
                app.show_result(o);
                app.shot_desktop_off();
            }
            Scene::DesktopFocus(o) => {
                app.show_result(o);
                app.shot_desktop_focus();
            }
            Scene::Recycle(o, result) => {
                app.show_result(o);
                app.shot_recycle(result.clone());
            }
        }
        let (width, height) = screen.aspect.size();
        let (bmp, rt) = self.canvas(width, height)?;
        let sample = app.stage_sample();
        let g = Gfx::new(
            &self.d2d,
            &self.wic,
            rt,
            &icons,
            ICON,
            96.0 * self.scale,
            picture.map(|p| (p, sample.as_ref())),
        )?;
        // SAFETY: BeginDraw/EndDraw 成對
        unsafe {
            g.rt.BeginDraw();
            app.draw(&g);
            g.rt.EndDraw(None, None)?;
        }
        Ok(bmp)
    }
}

fn save_png(wic: &IWICImagingFactory, bmp: &IWICBitmap, path: &Path) -> Result<()> {
    // SAFETY: 一般 COM 呼叫
    unsafe {
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        frame.Initialize(None)?;
        frame.WriteSource(bmp, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use windows::Win32::Foundation::GENERIC_READ;

    use super::*;
    use crate::ui::{AppIcon, Arrow, Aspect, InstallKind, Mode};

    /// 測試自己的暫存資料夾，結束時刪掉。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("DewShotsTest-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn screen() -> Screen {
        Screen {
            mode: Mode::Install,
            lang: Lang::ZhTw,
            name: "Haze".into(),
            version: "0.2.0".into(),
            install_path: "C:\\Users\\x\\AppData\\Local\\Programs\\Haze".into(),
            icon: AppIcon::Stock,
            already_installed: false,
            kind: InstallKind::Fresh,
            new_version: "0.2.0".into(),
            conflict: None,
            scope: None,
            blocked: None,
            elevated: false,
            aspect: Aspect::Standard,
            background: None,
            arrow: Arrow::Builtin,
        }
    }

    /// 把 PNG 解碼成預乘透明度的 BGRA。
    fn decode(wic: &IWICImagingFactory, path: &Path) -> Shot {
        // SAFETY: 一般 COM 呼叫。pixels 的長度是 width × 4 × height
        unsafe {
            let dec = wic
                .CreateDecoderFromFilename(
                    &HSTRING::from(path.as_os_str()),
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnLoad,
                )
                .unwrap();
            let frame = dec.GetFrame(0).unwrap();
            let conv = wic.CreateFormatConverter().unwrap();
            conv.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeMedianCut,
            )
            .unwrap();
            let (mut width, mut height) = (0u32, 0u32);
            conv.GetSize(&mut width, &mut height).unwrap();
            let mut pixels = vec![0u8; (width * height * 4) as usize];
            conv.CopyPixels(std::ptr::null(), width * 4, &mut pixels)
                .unwrap();
            Shot {
                width,
                height,
                pixels,
            }
        }
    }

    #[test]
    fn render_的像素和_shoot_的檔案相同() {
        let t = TempDir::new();
        let shooter = Shooter::new(Lang::ZhTw, 1.5).unwrap();
        let path = t.0.join("shot.png");
        for dark in [false, true] {
            shooter
                .shoot(&screen(), &Scene::Initial, dark, &path)
                .unwrap();
            let shot = shooter.render(&screen(), &Scene::Initial, dark).unwrap();
            let file = decode(&shooter.wic, &path);
            assert_eq!((shot.width, shot.height), (900, 630));
            assert_eq!((file.width, file.height), (shot.width, shot.height));
            assert_eq!(file.pixels.len(), shot.pixels.len());
            let worst = shot
                .pixels
                .iter()
                .zip(&file.pixels)
                .map(|(a, b)| a.abs_diff(*b))
                .max();
            assert!(worst <= Some(1), "{worst:?}");
        }
    }

    #[test]
    fn 倍率太小時傳回錯誤() {
        let mut shooter = Shooter::new(Lang::ZhTw, 1.0).unwrap();
        shooter.set_scale(0.0001);
        let error = shooter
            .render(&screen(), &Scene::Initial, false)
            .unwrap_err();
        assert_eq!(error.code(), E_INVALIDARG);
    }
}
