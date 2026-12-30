//! 安裝畫面和解除安裝畫面的預覽圖（任務單 198、203）。預覽和安裝檔使用 `stub::ui` 的同一份畫法，圖片使用打包時的
//! 同一組處理函式。這個模組只讀取圖片和畫畫，不寫任何東西。

use std::fs;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::time::SystemTime;

use builder::{ArrowSource, BuildError, UninstallBackground, picture};
use payload::Aspect;
use stub::ui::{
    AppIcon, Arrow, Background, InstallKind, Mode, Scene, ScopeOption, ScopeTarget, Screen,
    Shooter, Shot,
};
use ui::i18n::Lang;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapInterpolationModeHighQualityCubic,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, FOLDERID_UserProgramFiles, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
};

/// 每一種快取保留的份數。
const CACHE_LEN: usize = 8;

/// 預覽需要的資料。圖片以路徑表示，由背景執行緒讀取。
#[derive(Clone, Debug, PartialEq)]
pub struct StageReq {
    /// 要求的編號。結果附上相同的編號。
    pub gen_id: u64,
    pub lang: Lang,
    pub dark: bool,
    pub name: String,
    pub version: String,
    pub install_path: String,
    /// App 圖示的 PNG。`None` 時使用 Windows 一般的程式圖示。
    pub icon: Option<Vec<u8>>,
    /// 預設安裝給所有使用者。
    pub machine: bool,
    /// 安裝的人可以變更範圍。
    pub scope_changeable: bool,
    /// `None` 代表選擇最接近背景圖的比例。沒有背景圖時使用 10:7。
    pub aspect: Option<Aspect>,
    pub background: Option<PathBuf>,
    pub background_dark: Option<PathBuf>,
    /// 解除安裝畫面的背景圖。沒有背景圖時忽略。
    pub uninstall_background: UninstallBackground,
    /// 繪製解除安裝畫面。
    pub uninstall: bool,
    pub arrow: ArrowSource,
    /// 安裝檔在這個螢幕上的倍率（dpi / 96）。畫面先以這個倍率繪製，文字顏色才和安裝檔相同。
    pub scale: f32,
    /// 預覽圖最大的寬和高（像素）。圖片等比例放進這個範圍。
    pub fit: (u32, u32),
}

/// 一次要求的結果。
#[derive(Debug)]
pub struct StageDone {
    pub gen_id: u64,
    /// 安裝畫面實際使用的比例。解除安裝畫面不使用背景圖時，預覽圖是 10:7，和這個值
    /// 可能不同。
    pub aspect: Aspect,
    pub shot: Shot,
}

#[derive(Debug)]
pub enum StageError {
    /// 圖片無法使用。
    Picture(BuildError),
    /// 畫面無法繪製。
    Draw(windows::core::Error),
}

/// 處理結果的用途。同一個檔案用在不同的地方時，結果分開保留。
#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    Background(Aspect),
    Arrow,
    Nearest,
}

/// 快取的鍵。檔案大小或修改時間改變之後，鍵就不同。
#[derive(PartialEq)]
struct Key {
    path: PathBuf,
    purpose: Purpose,
    len: u64,
    modified: SystemTime,
}

impl Key {
    /// 讀不到檔案資訊時是 `None`。
    fn new(path: &Path, purpose: Purpose) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        Some(Key {
            path: path.to_path_buf(),
            purpose,
            len: meta.len(),
            modified: meta.modified().ok()?,
        })
    }
}

/// 保留最近使用的幾份結果，最近使用的排在最前面。失敗的結果不保留。
struct Cache<V> {
    entries: Vec<(Key, V)>,
    /// 實際呼叫處理函式的次數。
    #[cfg(test)]
    runs: usize,
}

impl<V: Clone> Cache<V> {
    fn new() -> Self {
        Cache {
            entries: Vec::new(),
            #[cfg(test)]
            runs: 0,
        }
    }

    fn get(
        &mut self,
        path: &Path,
        purpose: Purpose,
        make: impl FnOnce() -> Result<V, BuildError>,
    ) -> Result<V, StageError> {
        // 檔案資訊要在處理之前讀取。處理途中檔案改變時，下一次要求會重新處理。
        let key = Key::new(path, purpose);
        if let Some(key) = &key
            && let Some(at) = self.entries.iter().position(|(k, _)| k == key)
        {
            let entry = self.entries.remove(at);
            let value = entry.1.clone();
            self.entries.insert(0, entry);
            return Ok(value);
        }
        #[cfg(test)]
        {
            self.runs += 1;
        }
        let value = make().map_err(StageError::Picture)?;
        if let Some(key) = key {
            self.entries.insert(0, (key, value.clone()));
            self.entries.truncate(CACHE_LEN);
        }
        Ok(value)
    }
}

/// 畫預覽的工具。只能在建立它的執行緒使用。
pub struct Painter {
    /// 字型依照語言建立，所以語言改變時重新建立。
    shooter: Option<(Lang, Shooter)>,
    /// 縮小預覽圖使用。第一次需要時建立。
    wic: Option<IWICImagingFactory>,
    pictures: Cache<Vec<u8>>,
    nearest: Cache<Aspect>,
}

impl Painter {
    pub fn new() -> Self {
        Painter {
            shooter: None,
            wic: None,
            pictures: Cache::new(),
            nearest: Cache::new(),
        }
    }

    pub fn paint(&mut self, req: &StageReq) -> Result<StageDone, StageError> {
        let (screen, aspect) = self.screen(req)?;
        let shot = self.render(&screen, req).map_err(StageError::Draw)?;
        Ok(StageDone {
            gen_id: req.gen_id,
            aspect,
            shot,
        })
    }

    /// 組出要畫的畫面，圖片在這裡讀取和處理。第二個值是安裝畫面的比例。
    fn screen(&mut self, req: &StageReq) -> Result<(Screen, Aspect), StageError> {
        // 沒有背景圖時不使用深色背景圖、解除安裝畫面的設定和指定的比例，因為設定檔不接受
        // 這種組合。
        let (aspect, background, other) = match &req.background {
            None => (Aspect::Standard, None, None),
            Some(light) => {
                let aspect = match req.aspect {
                    Some(aspect) => aspect,
                    None => self
                        .nearest
                        .get(light, Purpose::Nearest, || picture::nearest_aspect(light))?,
                };
                let image = self.background(light, aspect)?;
                // 預覽淺色或安裝畫面時也要處理其他的圖片，錯誤才會立刻顯示。
                let dark = match &req.background_dark {
                    Some(path) => Some(self.background(path, aspect)?),
                    None => None,
                };
                let other = match &req.uninstall_background {
                    UninstallBackground::Image(path) => Some(self.background(path, aspect)?),
                    UninstallBackground::Same | UninstallBackground::Plain => None,
                };
                (aspect, Some(Background { image, dark }), other)
            }
        };
        let arrow = match &req.arrow {
            ArrowSource::Builtin => Arrow::Builtin,
            ArrowSource::Hidden => Arrow::Hidden,
            ArrowSource::Png(path) => Arrow::Image(self.pictures.get(
                path,
                Purpose::Arrow,
                || picture::arrow_image(path),
            )?),
        };
        let install_aspect = aspect;
        let (mode, aspect, background, scope) = if req.uninstall {
            let (aspect, background) = match &req.uninstall_background {
                UninstallBackground::Same => (aspect, background),
                UninstallBackground::Plain => (Aspect::Standard, None),
                // 另外選擇的圖片在淺色和深色模式共用
                UninstallBackground::Image(_) => {
                    (aspect, other.map(|image| Background { image, dark: None }))
                }
            };
            // 和空殼的解除安裝畫面相同，只有整台電腦範圍填入。畫面依此決定要不要顯示盾牌。
            let scope = req.machine.then_some(ScopeOption {
                machine: true,
                enabled: false,
                other: None,
            });
            (Mode::Uninstall, aspect, background, scope)
        } else {
            let scope = Some(ScopeOption {
                machine: req.machine,
                enabled: req.scope_changeable,
                other: req.scope_changeable.then(|| ScopeTarget {
                    install_path: req.install_path.clone(),
                    conflict: None,
                }),
            });
            (Mode::Install, aspect, background, scope)
        };
        let screen = Screen {
            mode,
            lang: req.lang,
            name: req.name.clone(),
            version: req.version.clone(),
            install_path: req.install_path.clone(),
            icon: req.icon.clone().map_or(AppIcon::Stock, AppIcon::Png),
            already_installed: false,
            kind: InstallKind::Fresh,
            new_version: req.version.clone(),
            conflict: None,
            scope,
            blocked: None,
            elevated: false,
            aspect,
            background,
            arrow,
        };
        Ok((screen, install_aspect))
    }

    fn background(&mut self, path: &Path, aspect: Aspect) -> Result<Vec<u8>, StageError> {
        self.pictures.get(path, Purpose::Background(aspect), || {
            picture::background_image(path, aspect)
        })
    }

    /// 先以安裝檔的實際大小繪製，再縮小到 `fit`。文字顏色依照筆畫後方的像素決定，直接以
    /// 縮小的倍率繪製時，各種大小的結果會不同。
    fn render(&mut self, screen: &Screen, req: &StageReq) -> windows::core::Result<Shot> {
        if req.fit.0 == 0 || req.fit.1 == 0 || !(req.scale.is_finite() && req.scale > 0.0) {
            return Err(E_INVALIDARG.into());
        }
        let shooter = match &mut self.shooter {
            Some((lang, shooter)) if *lang == req.lang => {
                shooter.set_scale(req.scale);
                shooter
            }
            slot => {
                &mut slot
                    .insert((req.lang, Shooter::new(req.lang, req.scale)?))
                    .1
            }
        };
        let shot = shooter.render(screen, &Scene::Initial, req.dark)?;
        // 實際大小已經放得進範圍時不放大
        if shot.width <= req.fit.0 && shot.height <= req.fit.1 {
            return Ok(shot);
        }
        let wic = match &self.wic {
            Some(wic) => wic,
            // `Shooter::new` 已經在這個執行緒初始化 COM
            // SAFETY: 一般 COM 呼叫
            None => self.wic.insert(unsafe {
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?
            }),
        };
        shrink(wic, &shot, preview_size(screen.aspect, req.fit))
    }
}

/// 比例為 `aspect` 的視窗等比例放進 `fit` 之後的寬和高。
fn preview_size(aspect: Aspect, fit: (u32, u32)) -> (u32, u32) {
    let (width, height) = aspect.size();
    let scale = (fit.0 as f32 / width as f32).min(fit.1 as f32 / height as f32);
    // 大小是無條件捨去的結果。浮點數的誤差可能使整數的邊長少 1 個像素，所以倍率
    // 加上極小的量。這個量遠小於 1 個像素，結果不會超過指定的範圍。
    let scale = scale * (1.0 + 4.0 * f32::EPSILON);
    let side = |v: u32| ((v as f32 * scale) as u32).max(1);
    (side(width), side(height))
}

/// 把畫好的一格縮放成指定的大小。
fn shrink(
    wic: &IWICImagingFactory,
    shot: &Shot,
    (width, height): (u32, u32),
) -> windows::core::Result<Shot> {
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: 一般 COM 呼叫。兩個緩衝區都以切片傳入，長度由 WIC 檢查。
    unsafe {
        let source = wic.CreateBitmapFromMemory(
            shot.width,
            shot.height,
            &GUID_WICPixelFormat32bppPBGRA,
            shot.width * 4,
            &shot.pixels,
        )?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(
            &source,
            width,
            height,
            WICBitmapInterpolationModeHighQualityCubic,
        )?;
        scaler.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
    }
    Ok(Shot {
        width,
        height,
        pixels,
    })
}

/// 背景執行緒。釋放之後，執行緒在目前的工作完成之後結束。
pub struct Stage {
    requests: Sender<StageReq>,
    stopped: Arc<AtomicBool>,
}

impl Stage {
    /// `deliver` 在背景執行緒執行。
    pub fn spawn(deliver: impl Fn(u64, Result<StageDone, StageError>) + Send + 'static) -> Self {
        let (requests, received) = mpsc::channel::<StageReq>();
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&stopped);
        // 不保留 JoinHandle。視窗執行緒不需要等待背景執行緒結束。
        std::thread::spawn(move || {
            let mut painter = Painter::new();
            while let Ok(mut req) = received.recv() {
                // 只處理最後一個要求，被略過的要求不回報。
                while let Ok(newer) = received.try_recv() {
                    req = newer;
                }
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let done = painter.paint(&req);
                deliver(req.gen_id, done);
            }
        });
        Stage { requests, stopped }
    }

    pub fn request(&self, req: StageReq) {
        // 背景執行緒已經結束時不處理。
        let _ = self.requests.send(req);
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
    }
}

/// 安裝檔預設的安裝路徑，只用於顯示。
pub fn install_path(machine: bool, folder: &str) -> String {
    let (id, fallback) = if machine {
        (&FOLDERID_ProgramFiles, "%ProgramFiles%")
    } else {
        (&FOLDERID_UserProgramFiles, r"%LOCALAPPDATA%\Programs")
    };
    // SAFETY: 回傳的字串由系統配置，讀完立刻用 CoTaskMemFree 釋放。
    let known = unsafe {
        SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None)
            .ok()
            .map(|pwstr| {
                let path = std::ffi::OsString::from_wide(pwstr.as_wide());
                CoTaskMemFree(Some(pwstr.0 as *const _));
                path.to_string_lossy().into_owned()
            })
    };
    format!(r"{}\{folder}", known.as_deref().unwrap_or(fallback))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU32;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::GENERIC_WRITE;
    use windows::Win32::Graphics::Imaging::{
        GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, WICBitmapEncoderNoCache,
    };
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::core::HSTRING;

    use super::*;

    /// 顏色以 BGRA 表示。
    const RED: [u8; 4] = [20, 20, 220, 255];
    const BLUE: [u8; 4] = [220, 20, 20, 255];

    /// 測試自己的暫存資料夾，結束時刪掉。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "DewStageTest-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        /// 寫入單一顏色的 PNG。
        fn png(&self, name: &str, w: u32, h: u32, color: [u8; 4]) -> PathBuf {
            let path = self.0.join(name);
            let pixels = color.repeat((w * h) as usize);
            // SAFETY: 一般 COM 呼叫。pixels 的長度是 w × 4 × h。
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let wic: IWICImagingFactory =
                    CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
                let stream = wic.CreateStream().unwrap();
                stream
                    .InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)
                    .unwrap();
                let enc = wic
                    .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
                    .unwrap();
                enc.Initialize(&stream, WICBitmapEncoderNoCache).unwrap();
                let mut frame = None;
                enc.CreateNewFrame(&mut frame, std::ptr::null_mut())
                    .unwrap();
                let frame = frame.unwrap();
                frame.Initialize(None).unwrap();
                frame.SetSize(w, h).unwrap();
                let mut format = GUID_WICPixelFormat32bppBGRA;
                frame.SetPixelFormat(&mut format).unwrap();
                assert_eq!(format, GUID_WICPixelFormat32bppBGRA);
                frame.WritePixels(h, w * 4, &pixels).unwrap();
                frame.Commit().unwrap();
                enc.Commit().unwrap();
            }
            path
        }

        fn broken(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, b"not a picture").unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn request() -> StageReq {
        StageReq {
            gen_id: 1,
            lang: Lang::ZhTw,
            dark: false,
            name: "Haze".into(),
            version: "0.2.0".into(),
            install_path: r"C:\Users\x\AppData\Local\Programs\Haze".into(),
            icon: None,
            machine: false,
            scope_changeable: true,
            aspect: None,
            background: None,
            background_dark: None,
            uninstall_background: UninstallBackground::Same,
            uninstall: false,
            arrow: ArrowSource::Builtin,
            scale: 1.0,
            fit: (600, 420),
        }
    }

    /// 圖片區左上角附近的像素。
    fn corner(shot: &Shot) -> [u8; 4] {
        let at = ((4 * shot.width + 4) * 4) as usize;
        shot.pixels[at..at + 4].try_into().unwrap()
    }

    fn close(a: [u8; 4], b: [u8; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3)
    }

    fn assert_bad_picture(result: Result<StageDone, StageError>, arrow: bool) {
        match result {
            Err(StageError::Picture(BuildError::BadPicture { arrow: got, .. })) => {
                assert_eq!(got, arrow);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn 五種比例都放進指定的範圍() {
        let t = TempDir::new();
        let mut painter = Painter::new();
        let mut req = request();
        req.background = Some(t.png("a.png", 100, 100, RED));
        for (fit_w, fit_h) in [(304, 336), (128, 90)] {
            req.fit = (fit_w, fit_h);
            for aspect in Aspect::ALL {
                req.aspect = Some(aspect);
                let done = painter.paint(&req).unwrap();
                assert_eq!((done.gen_id, done.aspect), (1, aspect));
                let (w, h) = (done.shot.width, done.shot.height);
                assert!(w <= fit_w && h <= fit_h, "{aspect:?} {w}x{h}");
                assert!(w == fit_w || h == fit_h, "{aspect:?} {w}x{h}");
                assert_eq!(done.shot.pixels.len(), (w * h * 4) as usize);
                let (aw, ah) = aspect.size();
                let error = f64::from(h) - f64::from(w) * f64::from(ah) / f64::from(aw);
                assert!(error.abs() <= 1.0, "{aspect:?} {w}x{h}");
            }
        }
    }

    /// 以 `scale` 直接用 `Shooter` 繪製 `req` 的畫面。
    fn actual(req: &StageReq) -> (Screen, Shot) {
        let (screen, _) = Painter::new().screen(req).unwrap();
        let shot = Shooter::new(req.lang, req.scale)
            .unwrap()
            .render(&screen, &Scene::Initial, req.dark)
            .unwrap();
        (screen, shot)
    }

    #[test]
    fn 縮圖和子頁都是由實際大小縮小() {
        let t = TempDir::new();
        let mut painter = Painter::new();
        let mut req = request();
        req.background = Some(t.png("a.png", 600, 420, RED));
        req.scale = 1.5;
        let (screen, full) = actual(&req);
        assert_eq!((full.width, full.height), (900, 630));
        // SAFETY: 一般 COM 呼叫。`actual` 已經初始化 COM。
        let wic: IWICImagingFactory = unsafe {
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap()
        };
        for fit in [(192, 135), (456, 504)] {
            req.fit = fit;
            let want = shrink(&wic, &full, preview_size(screen.aspect, fit)).unwrap();
            assert_eq!(painter.paint(&req).unwrap().shot, want, "{fit:?}");
        }
    }

    #[test]
    fn 範圍不小於實際大小時不縮放() {
        let mut painter = Painter::new();
        let mut req = request();
        req.scale = 1.5;
        let (_, full) = actual(&req);
        for fit in [(900, 630), (2000, 2000)] {
            req.fit = fit;
            assert_eq!(painter.paint(&req).unwrap().shot, full, "{fit:?}");
        }
    }

    #[test]
    fn 倍率不是有限的正數時傳回錯誤() {
        let mut painter = Painter::new();
        let mut req = request();
        for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            req.scale = scale;
            match painter.paint(&req) {
                Err(StageError::Draw(e)) => assert_eq!(e.code(), E_INVALIDARG),
                other => panic!("{scale} {other:?}"),
            }
        }
    }

    #[test]
    fn 沒有背景圖時使用_10_7() {
        let t = TempDir::new();
        let mut req = request();
        req.aspect = Some(Aspect::Portrait);
        req.background_dark = Some(t.0.join("missing.png"));
        let done = Painter::new().paint(&req).unwrap();
        assert_eq!(done.aspect, Aspect::Standard);
        assert_eq!((done.shot.width, done.shot.height), (600, 420));
    }

    #[test]
    fn 沒有指定比例時選擇最接近的() {
        let t = TempDir::new();
        let mut painter = Painter::new();
        let mut req = request();
        for (name, w, h, want) in [
            ("wide.png", 1600, 900, Aspect::Wide),
            ("tall.png", 900, 1200, Aspect::Portrait),
        ] {
            req.background = Some(t.png(name, w, h, RED));
            assert_eq!(painter.paint(&req).unwrap().aspect, want);
        }
    }

    #[test]
    fn 深色背景圖只在深色預覽使用() {
        let t = TempDir::new();
        let mut painter = Painter::new();
        let mut req = request();
        req.background = Some(t.png("light.png", 600, 420, RED));
        req.background_dark = Some(t.png("dark.png", 600, 420, BLUE));
        for (dark, want) in [(false, RED), (true, BLUE)] {
            req.dark = dark;
            let got = corner(&painter.paint(&req).unwrap().shot);
            assert!(close(got, want), "{dark} {got:?}");
        }
    }

    const GREEN: [u8; 4] = [20, 200, 20, 255];

    #[test]
    fn 解除安裝畫面依照設定使用背景圖和比例() {
        let t = TempDir::new();
        let mut painter = Painter::new();
        let mut req = request();
        req.uninstall = true;
        req.aspect = Some(Aspect::Wide);
        // 範圍大於每一種比例的實際大小，預覽圖不縮放
        req.fit = (2000, 2000);
        let light = t.png("light.png", 600, 420, RED);
        let dark = t.png("dark.png", 600, 420, BLUE);
        let other = t.png("other.png", 600, 420, GREEN);
        let image = UninstallBackground::Image(other);
        // 沒有背景圖、與安裝畫面相同、另外選擇圖片、不使用背景圖。顏色是 `None` 時，
        // 預覽要和沒有任何圖片的畫面相同。
        let cases = [
            (false, image.clone(), Aspect::Standard, [None, None]),
            (
                true,
                UninstallBackground::Same,
                Aspect::Wide,
                [Some(RED), Some(BLUE)],
            ),
            (true, image, Aspect::Wide, [Some(GREEN), Some(GREEN)]),
            (
                true,
                UninstallBackground::Plain,
                Aspect::Standard,
                [None, None],
            ),
        ];
        for (with_background, setting, aspect, colors) in cases {
            req.background = with_background.then(|| light.clone());
            req.background_dark = with_background.then(|| dark.clone());
            req.uninstall_background = setting.clone();
            for (is_dark, color) in [false, true].into_iter().zip(colors) {
                req.dark = is_dark;
                let what = format!("{with_background} {setting:?} 深色 {is_dark}");
                let (screen, install) = painter.screen(&req).unwrap();
                assert_eq!(
                    (screen.mode, screen.aspect),
                    (Mode::Uninstall, aspect),
                    "{what}"
                );
                let shot = painter.paint(&req).unwrap().shot;
                assert_eq!((shot.width, shot.height), aspect.size(), "{what}");
                match color {
                    Some(color) => {
                        assert!(close(corner(&shot), color), "{what} {:?}", corner(&shot));
                    }
                    None => {
                        let mut bare = req.clone();
                        bare.background = None;
                        bare.background_dark = None;
                        assert_eq!(shot, painter.paint(&bare).unwrap().shot, "{what}");
                    }
                }
                let want = if with_background {
                    Aspect::Wide
                } else {
                    Aspect::Standard
                };
                assert_eq!(install, want, "{what}");
            }
        }
    }

    #[test]
    fn 解除安裝畫面不使用背景圖時回報的仍是安裝畫面的比例() {
        let t = TempDir::new();
        let mut req = request();
        req.background = Some(t.png("a.png", 600, 420, RED));
        req.aspect = Some(Aspect::Portrait);
        req.uninstall_background = UninstallBackground::Plain;
        req.uninstall = true;
        let done = Painter::new().paint(&req).unwrap();
        assert_eq!(done.aspect, Aspect::Portrait);
        assert_eq!(
            (done.shot.width, done.shot.height),
            preview_size(Aspect::Standard, req.fit)
        );
    }

    #[test]
    fn 解除安裝畫面只在整台電腦範圍填入範圍() {
        let mut req = request();
        req.uninstall = true;
        for machine in [false, true] {
            req.machine = machine;
            let (screen, _) = Painter::new().screen(&req).unwrap();
            assert_eq!(
                screen
                    .scope
                    .map(|s| (s.machine, s.enabled, s.other.is_some())),
                machine.then_some((true, false, false))
            );
        }
    }

    #[test]
    fn 解除安裝畫面的圖片損壞時安裝畫面的預覽也傳回錯誤() {
        let t = TempDir::new();
        let mut req = request();
        req.background = Some(t.png("light.png", 600, 420, RED));
        req.uninstall_background = UninstallBackground::Image(t.broken("other.png"));
        assert_bad_picture(Painter::new().paint(&req), false);
    }

    #[test]
    fn 沒有背景圖時不讀取解除安裝畫面的圖片() {
        let t = TempDir::new();
        let mut painter = Painter::new();
        let mut req = request();
        req.uninstall_background = UninstallBackground::Image(t.broken("other.png"));
        for uninstall in [false, true] {
            req.uninstall = uninstall;
            painter.paint(&req).unwrap();
        }
        assert_eq!(painter.pictures.runs, 0);
    }

    #[test]
    fn 切換預覽的畫面時不重新處理圖片() {
        let t = TempDir::new();
        let mut painter = Painter::new();
        let mut req = request();
        req.background = Some(t.png("light.png", 600, 420, RED));
        req.background_dark = Some(t.png("dark.png", 600, 420, BLUE));
        req.uninstall_background = UninstallBackground::Image(t.png("other.png", 600, 420, GREEN));
        req.arrow = ArrowSource::Png(t.png("arrow.png", 40, 40, RED));
        painter.paint(&req).unwrap();
        assert_eq!(painter.pictures.runs, 4);
        for uninstall in [true, false, true] {
            req.uninstall = uninstall;
            painter.paint(&req).unwrap();
        }
        assert_eq!(painter.pictures.runs, 4);
    }

    #[test]
    fn 深色背景圖損壞時淺色預覽也傳回錯誤() {
        let t = TempDir::new();
        let mut req = request();
        req.background = Some(t.png("light.png", 600, 420, RED));
        req.background_dark = Some(t.broken("dark.png"));
        assert_bad_picture(Painter::new().paint(&req), false);
    }

    #[test]
    fn 箭頭圖片損壞時傳回錯誤() {
        let t = TempDir::new();
        let mut req = request();
        req.arrow = ArrowSource::Png(t.broken("arrow.png"));
        assert_bad_picture(Painter::new().paint(&req), true);
    }

    #[test]
    fn 箭頭不顯示時畫面不同() {
        let mut painter = Painter::new();
        let mut req = request();
        let shown = painter.paint(&req).unwrap().shot;
        req.arrow = ArrowSource::Hidden;
        let hidden = painter.paint(&req).unwrap().shot;
        assert_ne!(shown.pixels, hidden.pixels);
    }

    #[test]
    fn 圖片內容改變之後重新處理() {
        let t = TempDir::new();
        let mut painter = Painter::new();
        let mut req = request();
        let path = t.png("a.png", 60, 42, RED);
        let before = fs::metadata(&path).unwrap().len();
        req.background = Some(path.clone());
        assert!(close(corner(&painter.paint(&req).unwrap().shot), RED));
        t.png("a.png", 600, 420, BLUE);
        assert_ne!(fs::metadata(&path).unwrap().len(), before);
        assert!(close(corner(&painter.paint(&req).unwrap().shot), BLUE));
    }

    #[test]
    fn 相同的圖片不重複處理() {
        let t = TempDir::new();
        let mut painter = Painter::new();
        let mut req = request();
        req.background = Some(t.png("light.png", 60, 42, RED));
        req.background_dark = Some(t.png("dark.png", 60, 42, BLUE));
        req.arrow = ArrowSource::Png(t.png("arrow.png", 32, 20, BLUE));
        painter.paint(&req).unwrap();
        assert_eq!((painter.pictures.runs, painter.nearest.runs), (3, 1));
        painter.paint(&req).unwrap();
        assert_eq!((painter.pictures.runs, painter.nearest.runs), (3, 1));
    }

    #[test]
    fn 改變範圍時畫面不同() {
        let mut painter = Painter::new();
        let mut req = request();
        let base = painter.paint(&req).unwrap().shot;
        req.machine = true;
        let machine = painter.paint(&req).unwrap().shot;
        assert_ne!(base.pixels, machine.pixels);
        req.machine = false;
        req.scope_changeable = false;
        let locked = painter.paint(&req).unwrap().shot;
        assert_ne!(base.pixels, locked.pixels);
    }

    #[test]
    fn fit_是零時傳回錯誤() {
        let mut painter = Painter::new();
        let mut req = request();
        for fit in [(0, 420), (600, 0), (0, 0)] {
            req.fit = fit;
            match painter.paint(&req) {
                Err(StageError::Draw(e)) => assert_eq!(e.code(), E_INVALIDARG),
                other => panic!("{fit:?} {other:?}"),
            }
        }
    }

    #[test]
    fn 背景執行緒傳回最後一個要求() {
        let (tx, rx) = mpsc::channel();
        let stage = Stage::spawn(move |id, done| {
            let _ = tx.send((id, done.is_ok()));
        });
        for gen_id in 1..=20 {
            stage.request(StageReq {
                gen_id,
                ..request()
            });
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut last = 0;
        while last != 20 {
            let (id, ok) = rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            assert!(ok && id > last, "{id} {last}");
            last = id;
        }
    }

    #[test]
    fn 釋放_stage_之後執行緒結束() {
        let (tx, rx) = mpsc::channel();
        let stage = Stage::spawn(move |id, _| {
            let _ = tx.send(id);
        });
        stage.request(request());
        drop(stage);
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => break,
                Err(e) => panic!("{e}"),
            }
        }
    }

    #[test]
    fn 安裝路徑以資料夾名稱結尾() {
        let user = install_path(false, "Haze");
        let machine = install_path(true, "Haze");
        assert_ne!(user, machine);
        assert!(user.ends_with(r"\Haze") && machine.ends_with(r"\Haze"));
    }
}
