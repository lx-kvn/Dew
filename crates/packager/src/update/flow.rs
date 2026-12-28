//! 更新的背景工作和失敗原因的分類（任務單 177）。
//!
//! 這裡的程式會建立和刪除更新資料夾，並啟動更新程式。取消和啟動更新程式使用同一個
//! 原子變數決定先後，所以只有一方會成功。

use std::fs::File;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::download::{self, DownloadError, Manifest};
use super::folder::{Folder, FolderError, MANIFEST, Place, SETUP, SIGNATURE};
use super::installed::Scope;
use super::updater::{self, LaunchError, Outcome};
use super::verify::{Update, VerifyError};
use super::{CheckError, Checked};

/// 更新資料夾忙碌時，重試的間隔。
const BUSY_INTERVAL: Duration = Duration::from_millis(200);
/// 更新資料夾忙碌時，最多等待的時間。
const BUSY_LIMIT: Duration = Duration::from_secs(25);
/// 通知下載進度的最短間隔。
const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

/// 更新失敗的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Network,
    Disk,
    Untrusted,
    Updating,
    InUse,
    Permission,
    Install,
    Incomplete,
}

/// 視窗可以使用的動作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remedy {
    Retry,
    DownloadPage,
    None,
}

impl Failure {
    pub fn remedy(self) -> Remedy {
        match self {
            // 帳號可能已經被盜用，所以不提供重試和下載頁。
            Self::Untrusted => Remedy::None,
            Self::Incomplete => Remedy::DownloadPage,
            _ => Remedy::Retry,
        }
    }

    /// 更新程式傳回的結果。更新完成時是 `None`。
    pub fn from_outcome(outcome: Outcome) -> Option<Self> {
        Some(match outcome {
            Outcome::Exit(0) => return None,
            Outcome::Verify => Self::Untrusted,
            Outcome::Exit(11) => Self::InUse,
            Outcome::Exit(10) | Outcome::Declined => Self::Permission,
            Outcome::Exit(1 | 2 | 12..=16) | Outcome::Start(_) | Outcome::Failed => Self::Install,
            Outcome::Exit(_) => Self::Incomplete,
        })
    }

    /// 下載的錯誤。取消不是失敗，傳回 `None`。
    fn from_download(error: DownloadError) -> Option<Self> {
        Some(match error {
            DownloadError::Cancelled => return None,
            DownloadError::Network(_)
            | DownloadError::Status(_)
            | DownloadError::Redirect
            | DownloadError::Size
            | DownloadError::TimedOut => Self::Network,
            DownloadError::Disk | DownloadError::Verify(VerifyError::Io) => Self::Disk,
            DownloadError::Verify(_) => Self::Untrusted,
        })
    }

    /// 建立更新資料夾的錯誤。
    fn from_folder(error: FolderError) -> Self {
        match error {
            FolderError::Busy => Self::Updating,
            FolderError::Unsafe | FolderError::Kept => Self::Install,
            FolderError::Io(error) => {
                // 畫面不顯示 Windows 的錯誤內容。
                drop(error);
                Self::Disk
            }
        }
    }
}

const CANCELLABLE: u8 = 0;
const CANCELLED: u8 = 1;
const STARTING: u8 = 2;

/// 一次工作的取消旗標和階段，視窗和背景工作共用。
#[derive(Debug, Default)]
pub struct Control {
    phase: AtomicU8,
    cancel: AtomicBool,
}

impl Control {
    /// 取消工作。已經開始啟動更新程式時傳回 `false`，不取消。
    pub fn cancel(&self) -> bool {
        match self.change_from_cancellable(CANCELLED) {
            Ok(_) | Err(CANCELLED) => {
                self.cancel.store(true, Ordering::SeqCst);
                true
            }
            Err(_) => false,
        }
    }

    /// 進入「正在啟動」。已經取消時傳回 `false`。
    fn start(&self) -> bool {
        self.change_from_cancellable(STARTING).is_ok()
    }

    fn change_from_cancellable(&self, to: u8) -> Result<u8, u8> {
        self.phase
            .compare_exchange(CANCELLABLE, to, Ordering::SeqCst, Ordering::SeqCst)
    }

    /// 讓其他模組的測試模擬背景工作進入「正在啟動」。
    #[cfg(test)]
    pub fn start_for_test(&self) {
        assert!(self.start());
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

/// 背景工作通知視窗的事件。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// 查詢到的新版本。
    Found(String),
    /// 查詢的結果是目前已經是最新版本。
    Latest,
    /// 下載進度，單位是位元組。
    Progress {
        done: u64,
        total: u64,
    },
    /// 不能再取消，即將啟動更新程式。
    Starting,
    /// 更新程式已經啟動，視窗要關閉。
    Launched,
    Failed(Failure),
}

/// 背景工作中連線和啟動程式的操作。測試以其他實作替換。
trait Steps {
    fn check(&mut self) -> Result<Checked, CheckError>;
    fn manifest(&mut self, version: &str, cancel: &AtomicBool) -> Result<Manifest, DownloadError>;
    fn setup(
        &mut self,
        update: &Update,
        file: &mut File,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), DownloadError>;
    fn launch(&mut self, folder: Folder, version: &str, scope: Scope) -> Result<(), LaunchError>;
}

struct Live {
    /// 截圖和手測用：查詢版本時讀這個檔案，不連線。
    update_json: Option<PathBuf>,
}

impl Steps for Live {
    fn check(&mut self) -> Result<Checked, CheckError> {
        let current = env!("CARGO_PKG_VERSION");
        match &self.update_json {
            Some(path) => super::check_file(path, current),
            None => super::check(current),
        }
    }

    fn manifest(&mut self, version: &str, cancel: &AtomicBool) -> Result<Manifest, DownloadError> {
        download::manifest(version, env!("CARGO_PKG_VERSION"), cancel)
    }

    fn setup(
        &mut self,
        update: &Update,
        file: &mut File,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), DownloadError> {
        download::setup(update, file, cancel, progress)
    }

    fn launch(&mut self, folder: Folder, version: &str, scope: Scope) -> Result<(), LaunchError> {
        updater::launch(folder, version, scope)
    }
}

/// 背景工作需要的資料。
struct Work {
    place: Option<Place>,
    /// 更新資料夾忙碌時最多等待多久。
    busy_limit: Duration,
    /// 沒有指定版本時先查詢。
    version: Option<String>,
    scope: Scope,
}

/// 在背景執行緒下載更新並啟動更新程式。`report` 在那個執行緒上呼叫。
pub fn start(
    control: Arc<Control>,
    version: Option<String>,
    scope: Scope,
    update_json: Option<PathBuf>,
    report: impl FnMut(Event) + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .spawn(move || {
            let work = Work {
                place: Place::for_user(),
                busy_limit: BUSY_LIMIT,
                version,
                scope,
            };
            let mut report = report;
            run(&mut Live { update_json }, work, &control, &mut report);
        })
        .map(drop)
}

/// 背景工作沒有完成的原因。
enum Stop {
    Cancelled,
    Failed(Failure),
}

impl From<DownloadError> for Stop {
    fn from(error: DownloadError) -> Self {
        Failure::from_download(error).map_or(Self::Cancelled, Self::Failed)
    }
}

/// 背景工作的全部流程。取消時不通知任何事件。
fn run(steps: &mut impl Steps, work: Work, control: &Control, report: &mut dyn FnMut(Event)) {
    match download_and_launch(steps, work, control, report) {
        Ok(()) => report(Event::Launched),
        Err(Stop::Failed(failure)) if !control.cancelled() => report(Event::Failed(failure)),
        Err(_) => {}
    }
}

fn download_and_launch(
    steps: &mut impl Steps,
    work: Work,
    control: &Control,
    report: &mut dyn FnMut(Event),
) -> Result<(), Stop> {
    let version = match work.version {
        Some(version) => version,
        None => match steps.check() {
            Ok(Checked::Newer(version)) => {
                report(Event::Found(version.clone()));
                version
            }
            Ok(Checked::Latest) => {
                if !control.cancelled() {
                    report(Event::Latest);
                }
                return Err(Stop::Cancelled);
            }
            Err(_) => return Err(Stop::Failed(Failure::Network)),
        },
    };
    let place = work.place.ok_or(Stop::Failed(Failure::Install))?;
    let folder = create_folder(&place, work.busy_limit, control)?;
    // 從這裡開始，任何失敗和取消都要刪除更新資料夾。`prepare` 傳回時，它開啟的檔案
    // 都已經關閉。
    let prepared = prepare(steps, &folder, &version, control, report).and_then(|()| {
        if control.start() {
            Ok(())
        } else {
            Err(Stop::Cancelled)
        }
    });
    if let Err(stop) = prepared {
        // 刪除失敗時留到下次開啟時處理。
        let _ = folder.remove();
        return Err(stop);
    }
    report(Event::Starting);
    match steps.launch(folder, &version, work.scope) {
        Ok(()) => Ok(()),
        Err(LaunchError { folder, error }) => {
            // 畫面不顯示 Windows 的錯誤內容。
            drop(error);
            let _ = folder.remove();
            Err(Stop::Failed(Failure::Install))
        }
    }
}

/// 建立更新資料夾。其他工作正在使用時等待。
fn create_folder(place: &Place, limit: Duration, control: &Control) -> Result<Folder, Stop> {
    let start = Instant::now();
    loop {
        if control.cancelled() {
            return Err(Stop::Cancelled);
        }
        match place.create() {
            Ok(folder) => return Ok(folder),
            Err(FolderError::Busy) if start.elapsed() < limit => thread::sleep(BUSY_INTERVAL),
            Err(error) => return Err(Stop::Failed(Failure::from_folder(error))),
        }
    }
}

/// 下載並驗證，把三個檔案寫進更新資料夾。
fn prepare(
    steps: &mut impl Steps,
    folder: &Folder,
    version: &str,
    control: &Control,
    report: &mut dyn FnMut(Event),
) -> Result<(), Stop> {
    let disk = |_: io::Error| Stop::Failed(Failure::Disk);
    let manifest = steps.manifest(version, &control.cancel)?;
    for (name, content) in [(MANIFEST, &manifest.json), (SIGNATURE, &manifest.sig)] {
        let mut file = folder.create_file(name).map_err(disk)?;
        file.write_all(content).map_err(disk)?;
        file.sync_all().map_err(disk)?;
    }
    let mut setup = folder.create_file(SETUP).map_err(disk)?;
    let total = manifest.update.size;
    report(Event::Progress { done: 0, total });
    let mut last = Instant::now();
    steps.setup(&manifest.update, &mut setup, &control.cancel, &mut |done| {
        if done >= total || last.elapsed() >= PROGRESS_INTERVAL {
            last = Instant::now();
            report(Event::Progress { done, total });
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::Path;
    use std::sync::atomic::AtomicU64;
    use std::sync::mpsc;
    use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

    /// 暫存資料夾，離開範圍時清除。
    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("dew-flow-test-{}-{n}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn place(&self) -> Place {
            Place::at(&self.0.join("Dew"))
        }

        fn update_dir(&self) -> PathBuf {
            self.0.join("Dew").join("Update")
        }

        /// 資料夾已經刪除，而且鎖定已經釋放。
        fn assert_removed(&self) {
            assert!(!self.update_dir().exists());
            let folder = self.place().create().unwrap();
            assert!(folder.remove().is_ok());
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const JSON: &[u8] = b"{\"json\":1}";
    const SIG: &[u8] = b"sig\n";
    const SETUP_BYTES: &[u8] = b"0123456789";

    fn manifest_of(version: &str) -> Manifest {
        Manifest {
            update: Update {
                version: version.into(),
                file: format!("Dew-{version}-setup.exe"),
                size: SETUP_BYTES.len() as u64,
                sha256: [0; 32],
            },
            json: JSON.to_vec(),
            sig: SIG.to_vec(),
        }
    }

    /// 三個檔案可以用只允許其他程式讀取的方式開啟，代表沒有保留寫入的 handle。
    fn assert_readable(dir: &Path) {
        for name in [MANIFEST, SIGNATURE, SETUP] {
            OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ.0)
                .open(dir.join(name))
                .unwrap_or_else(|e| panic!("{name}：{e}"));
        }
    }

    struct Fake {
        checked: Result<Checked, CheckError>,
        manifest_error: Option<DownloadError>,
        setup_error: Option<DownloadError>,
        launch_fails: bool,
        /// 下載安裝檔的期間執行的操作。
        during_setup: Option<Box<dyn FnMut()>>,
        launches: Vec<(String, Scope)>,
    }

    impl Default for Fake {
        fn default() -> Self {
            Self {
                checked: Ok(Checked::Newer("9.8.7".into())),
                manifest_error: None,
                setup_error: None,
                launch_fails: false,
                during_setup: None,
                launches: Vec::new(),
            }
        }
    }

    impl Steps for Fake {
        fn check(&mut self) -> Result<Checked, CheckError> {
            self.checked.clone()
        }

        fn manifest(&mut self, version: &str, _: &AtomicBool) -> Result<Manifest, DownloadError> {
            match self.manifest_error {
                Some(error) => Err(error),
                None => Ok(manifest_of(version)),
            }
        }

        fn setup(
            &mut self,
            _: &Update,
            file: &mut File,
            cancel: &AtomicBool,
            progress: &mut dyn FnMut(u64),
        ) -> Result<(), DownloadError> {
            file.write_all(&SETUP_BYTES[..5]).unwrap();
            progress(5);
            if let Some(action) = &mut self.during_setup {
                action();
            }
            if cancel.load(Ordering::SeqCst) {
                return Err(DownloadError::Cancelled);
            }
            if let Some(error) = self.setup_error {
                return Err(error);
            }
            file.write_all(&SETUP_BYTES[5..]).unwrap();
            progress(10);
            Ok(())
        }

        fn launch(
            &mut self,
            folder: Folder,
            version: &str,
            scope: Scope,
        ) -> Result<(), LaunchError> {
            self.launches.push((version.into(), scope));
            let dir = folder.path(SETUP).parent().unwrap().to_path_buf();
            assert_readable(&dir);
            assert_eq!(fs::read(folder.path(MANIFEST)).unwrap(), JSON);
            assert_eq!(fs::read(folder.path(SIGNATURE)).unwrap(), SIG);
            assert_eq!(fs::read(folder.path(SETUP)).unwrap(), SETUP_BYTES);
            if self.launch_fails {
                return Err(LaunchError {
                    folder,
                    error: io::ErrorKind::PermissionDenied.into(),
                });
            }
            Ok(())
        }
    }

    fn work(temp: &Temp, version: Option<&str>) -> Work {
        Work {
            place: Some(temp.place()),
            busy_limit: Duration::from_secs(10),
            version: version.map(str::to_string),
            scope: Scope::CurrentUser,
        }
    }

    fn events(fake: &mut Fake, work: Work, control: &Control) -> Vec<Event> {
        let mut events = Vec::new();
        run(fake, work, control, &mut |event| events.push(event));
        events
    }

    #[test]
    fn 成功時三個檔案正確_啟動剛好一次() {
        let temp = Temp::new();
        let mut fake = Fake::default();
        let got = events(&mut fake, work(&temp, Some("9.8.7")), &Control::default());
        assert_eq!(fake.launches, [("9.8.7".to_string(), Scope::CurrentUser)]);
        assert_eq!(got.first(), Some(&Event::Progress { done: 0, total: 10 }));
        assert_eq!(
            got[got.len() - 3..],
            [
                Event::Progress {
                    done: 10,
                    total: 10
                },
                Event::Starting,
                Event::Launched,
            ]
        );
    }

    #[test]
    fn 沒有版本時先查詢() {
        let temp = Temp::new();
        let mut fake = Fake::default();
        let got = events(&mut fake, work(&temp, None), &Control::default());
        assert_eq!(got.first(), Some(&Event::Found("9.8.7".into())));
        assert_eq!(fake.launches.len(), 1);

        for (checked, expected) in [
            (Ok(Checked::Latest), Event::Latest),
            (Err(CheckError::TimedOut), Event::Failed(Failure::Network)),
        ] {
            let temp = Temp::new();
            let mut fake = Fake {
                checked,
                ..Fake::default()
            };
            let got = events(&mut fake, work(&temp, None), &Control::default());
            assert_eq!(got, [expected]);
            assert!(fake.launches.is_empty());
            assert!(!temp.0.join("Dew").exists());
        }
    }

    #[test]
    fn 下載的失敗刪除資料夾_不啟動() {
        for (manifest_error, setup_error, failure) in [
            (
                Some(DownloadError::Verify(VerifyError::Signature)),
                None,
                Failure::Untrusted,
            ),
            (Some(DownloadError::Network(1)), None, Failure::Network),
            (None, Some(DownloadError::Network(1)), Failure::Network),
            (
                None,
                Some(DownloadError::Verify(VerifyError::File)),
                Failure::Untrusted,
            ),
            (None, Some(DownloadError::Disk), Failure::Disk),
        ] {
            let temp = Temp::new();
            let mut fake = Fake {
                manifest_error,
                setup_error,
                ..Fake::default()
            };
            let got = events(&mut fake, work(&temp, Some("9.8.7")), &Control::default());
            assert_eq!(got.last(), Some(&Event::Failed(failure)));
            assert!(fake.launches.is_empty());
            temp.assert_removed();
        }
    }

    #[test]
    fn 下載中取消刪除資料夾_不通知失敗() {
        let temp = Temp::new();
        let control = Arc::new(Control::default());
        let inner = control.clone();
        let mut fake = Fake {
            during_setup: Some(Box::new(move || assert!(inner.cancel()))),
            ..Fake::default()
        };
        let got = events(&mut fake, work(&temp, Some("9.8.7")), &control);
        assert!(
            got.iter().all(|e| matches!(e, Event::Progress { .. })),
            "{got:?}"
        );
        assert!(fake.launches.is_empty());
        temp.assert_removed();
    }

    /// 下載完成之後、啟動之前取消。
    #[test]
    fn 下載完成之後取消不啟動() {
        let temp = Temp::new();
        let control = Control::default();
        let mut fake = Fake::default();
        let mut got = Vec::new();
        run(&mut fake, work(&temp, Some("9.8.7")), &control, &mut |e| {
            if matches!(e, Event::Progress { done: 10, .. }) {
                assert!(control.cancel());
            }
            got.push(e);
        });
        assert!(!got.contains(&Event::Starting));
        assert!(!got.contains(&Event::Launched));
        assert!(fake.launches.is_empty());
        temp.assert_removed();
    }

    #[test]
    fn 啟動失敗時刪除資料夾() {
        let temp = Temp::new();
        let mut fake = Fake {
            launch_fails: true,
            ..Fake::default()
        };
        let got = events(&mut fake, work(&temp, Some("9.8.7")), &Control::default());
        assert_eq!(got.last(), Some(&Event::Failed(Failure::Install)));
        assert_eq!(fake.launches.len(), 1);
        temp.assert_removed();
    }

    #[test]
    fn 取消和啟動只有一方成功() {
        let control = Control::default();
        assert!(control.cancel());
        assert!(!control.start());
        assert!(control.cancel(), "重複取消仍然算成功");

        let control = Control::default();
        assert!(control.start());
        assert!(!control.cancel());
        assert!(!control.cancelled());
    }

    #[test]
    fn 資料夾忙碌時等待_釋放之後繼續() {
        let temp = Temp::new();
        let held = temp.place().create().unwrap();
        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(600));
            drop(held);
        });
        let mut fake = Fake::default();
        let got = events(&mut fake, work(&temp, Some("9.8.7")), &Control::default());
        release.join().unwrap();
        assert_eq!(got.last(), Some(&Event::Launched));
    }

    #[test]
    fn 資料夾忙碌超過時間() {
        let temp = Temp::new();
        let held = temp.place().create().unwrap();
        let mut fake = Fake::default();
        let mut limited = work(&temp, Some("9.8.7"));
        limited.busy_limit = Duration::from_millis(300);
        let got = events(&mut fake, limited, &Control::default());
        assert_eq!(got, [Event::Failed(Failure::Updating)]);
        assert!(temp.update_dir().is_dir(), "其他工作的資料夾保留");
        drop(held);
    }

    #[test]
    fn 資料夾忙碌的等待期間可以取消() {
        let temp = Temp::new();
        let held = temp.place().create().unwrap();
        let control = Arc::new(Control::default());
        let (tx, rx) = mpsc::channel();
        let waiting = work(&temp, Some("9.8.7"));
        let inner = control.clone();
        let worker = thread::spawn(move || {
            let mut fake = Fake::default();
            let got = events(&mut fake, waiting, &inner);
            tx.send((got, fake.launches.len())).unwrap();
        });
        thread::sleep(Duration::from_millis(300));
        assert!(control.cancel());
        let (got, launches) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        worker.join().unwrap();
        assert!(got.is_empty());
        assert_eq!(launches, 0);
        assert!(temp.update_dir().is_dir(), "其他工作的資料夾保留");
        drop(held);
    }

    #[test]
    fn 資料夾不安全或有其他項目() {
        let temp = Temp::new();
        fs::create_dir_all(temp.update_dir()).unwrap();
        fs::write(temp.update_dir().join("other.txt"), "x").unwrap();
        let mut fake = Fake::default();
        let got = events(&mut fake, work(&temp, Some("9.8.7")), &Control::default());
        assert_eq!(got, [Event::Failed(Failure::Install)]);
        assert!(temp.update_dir().join("other.txt").is_file());

        let mut no_place = work(&temp, Some("9.8.7"));
        no_place.place = None;
        let got = events(&mut fake, no_place, &Control::default());
        assert_eq!(got, [Event::Failed(Failure::Install)]);
    }

    #[test]
    fn 結果的對照表() {
        let table = [
            (Outcome::Verify, Some(Failure::Untrusted)),
            (Outcome::Exit(0), None),
            (Outcome::Exit(11), Some(Failure::InUse)),
            (Outcome::Exit(10), Some(Failure::Permission)),
            (Outcome::Declined, Some(Failure::Permission)),
            (Outcome::Exit(1), Some(Failure::Install)),
            (Outcome::Exit(2), Some(Failure::Install)),
            (Outcome::Exit(12), Some(Failure::Install)),
            (Outcome::Exit(13), Some(Failure::Install)),
            (Outcome::Exit(14), Some(Failure::Install)),
            (Outcome::Exit(15), Some(Failure::Install)),
            (Outcome::Exit(16), Some(Failure::Install)),
            (Outcome::Start(5), Some(Failure::Install)),
            (Outcome::Failed, Some(Failure::Install)),
            (Outcome::Exit(20), Some(Failure::Incomplete)),
            (Outcome::Exit(3), Some(Failure::Incomplete)),
            (Outcome::Exit(17), Some(Failure::Incomplete)),
            (Outcome::Exit(0xC000_0005), Some(Failure::Incomplete)),
        ];
        for (outcome, failure) in table {
            assert_eq!(Failure::from_outcome(outcome), failure, "{outcome:?}");
        }
    }

    #[test]
    fn 下載和資料夾錯誤的對照表() {
        use DownloadError as D;
        for error in [
            D::Network(1),
            D::Status(500),
            D::Redirect,
            D::Size,
            D::TimedOut,
        ] {
            assert_eq!(Failure::from_download(error), Some(Failure::Network));
        }
        for error in [D::Disk, D::Verify(VerifyError::Io)] {
            assert_eq!(Failure::from_download(error), Some(Failure::Disk));
        }
        for error in [
            VerifyError::Signature,
            VerifyError::Manifest,
            VerifyError::Version,
            VerifyError::File,
        ] {
            assert_eq!(
                Failure::from_download(D::Verify(error)),
                Some(Failure::Untrusted)
            );
        }
        assert_eq!(Failure::from_download(D::Cancelled), None);
        for (error, failure) in [
            (FolderError::Busy, Failure::Updating),
            (FolderError::Unsafe, Failure::Install),
            (FolderError::Kept, Failure::Install),
            (FolderError::Io(io::ErrorKind::Other.into()), Failure::Disk),
        ] {
            assert_eq!(Failure::from_folder(error), failure);
        }
    }

    #[test]
    fn 失敗原因的動作() {
        use Failure::*;
        for failure in [Network, Disk, Updating, InUse, Permission, Install] {
            assert_eq!(failure.remedy(), Remedy::Retry, "{failure:?}");
        }
        assert_eq!(Untrusted.remedy(), Remedy::None);
        assert_eq!(Incomplete.remedy(), Remedy::DownloadPage);
    }

    /// 以本機伺服器執行實際的下載。只有使用測試金鑰和連接埠編譯時，下載才會連到本機。
    #[cfg(update_test)]
    mod server {
        use super::*;
        use std::io::Read;
        use std::net::{TcpListener, TcpStream};
        use std::sync::Mutex;

        const TESTDATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/update");
        /// 全部的測試使用同一個連接埠，所以一次只執行一個。
        static PORT_LOCK: Mutex<()> = Mutex::new(());

        #[derive(Clone, Copy, PartialEq)]
        enum Serve {
            Good,
            BadSignature,
            Interrupted,
            /// 傳送安裝檔的一部分之後停住，直到連線中斷。
            Stall,
        }

        fn read_head(stream: &mut TcpStream) -> String {
            let mut bytes = Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                bytes.extend_from_slice(&buf[..n]);
                if bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            String::from_utf8_lossy(&bytes).into_owned()
        }

        /// 回應指定次數的要求。
        fn serve(listener: TcpListener, mode: Serve) -> thread::JoinHandle<()> {
            thread::spawn(move || {
                for _ in 0..3 {
                    let (mut stream, _) = listener.accept().unwrap();
                    let head = read_head(&mut stream);
                    let path = head.split(' ').nth(1).unwrap_or_default();
                    let read = |name: &str| fs::read(format!("{TESTDATA}/{name}")).unwrap();
                    let mut body = if path.ends_with("update.json.sig") {
                        read("main/update.json.sig")
                    } else if path.ends_with("update.json") {
                        read("main/update.json")
                    } else {
                        read("Dew-9.8.7-setup.exe")
                    };
                    let length = body.len();
                    let setup = path.ends_with("setup.exe");
                    if mode == Serve::BadSignature && path.ends_with("update.json") {
                        let last = body.len() - 2;
                        body[last] ^= 1;
                    }
                    if setup && matches!(mode, Serve::Interrupted | Serve::Stall) {
                        body.truncate(length / 2);
                    }
                    let text = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(text.as_bytes());
                    let _ = stream.write_all(&body);
                    if setup && mode == Serve::Stall {
                        let mut buf = [0u8; 16];
                        while matches!(stream.read(&mut buf), Ok(n) if n > 0) {}
                    }
                    // 簽章不符時不會要求安裝檔。
                    if mode == Serve::BadSignature && path.ends_with("update.json") {
                        break;
                    }
                }
            })
        }

        /// 下載使用正式的實作，只替換啟動更新程式的操作。
        struct Download {
            live: Live,
            fake: Fake,
        }

        impl Steps for Download {
            fn check(&mut self) -> Result<Checked, CheckError> {
                unreachable!("指定了版本時不查詢")
            }

            fn manifest(
                &mut self,
                version: &str,
                cancel: &AtomicBool,
            ) -> Result<Manifest, DownloadError> {
                self.live.manifest(version, cancel)
            }

            fn setup(
                &mut self,
                update: &Update,
                file: &mut File,
                cancel: &AtomicBool,
                progress: &mut dyn FnMut(u64),
            ) -> Result<(), DownloadError> {
                self.live.setup(update, file, cancel, progress)
            }

            fn launch(
                &mut self,
                folder: Folder,
                version: &str,
                _: Scope,
            ) -> Result<(), LaunchError> {
                self.fake
                    .launches
                    .push((version.into(), Scope::CurrentUser));
                assert_readable(folder.path(SETUP).parent().unwrap());
                for (from, to) in [
                    ("main/update.json", MANIFEST),
                    ("main/update.json.sig", SIGNATURE),
                    ("Dew-9.8.7-setup.exe", SETUP),
                ] {
                    assert_eq!(
                        fs::read(folder.path(to)).unwrap(),
                        fs::read(format!("{TESTDATA}/{from}")).unwrap(),
                        "{to}"
                    );
                }
                if self.fake.launch_fails {
                    return Err(LaunchError {
                        folder,
                        error: io::ErrorKind::PermissionDenied.into(),
                    });
                }
                Ok(())
            }
        }

        /// 傳回事件和啟動的次數。`cancel` 為真時，收到第一個進度之後取消。
        fn download(mode: Serve, launch_fails: bool, cancel: bool) -> (Vec<Event>, usize, Temp) {
            let _guard = PORT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let port: u16 = env!("DEW_UPDATE_TEST_PORT_VALUE").parse().unwrap();
            let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
            let server = serve(listener, mode);
            let temp = Temp::new();
            let control = Arc::new(Control::default());
            let mut steps = Download {
                live: Live { update_json: None },
                fake: Fake {
                    launch_fails,
                    ..Fake::default()
                },
            };
            let mut got = Vec::new();
            let canceller = control.clone();
            let mut cancelling = None;
            run(
                &mut steps,
                work(&temp, Some("9.8.7")),
                &control,
                &mut |event| {
                    if cancel && cancelling.is_none() && matches!(event, Event::Progress { .. }) {
                        let control = canceller.clone();
                        cancelling = Some(thread::spawn(move || {
                            thread::sleep(Duration::from_millis(200));
                            assert!(control.cancel());
                        }));
                    }
                    got.push(event);
                },
            );
            if let Some(handle) = cancelling {
                handle.join().unwrap();
            }
            server.join().unwrap();
            (got, steps.fake.launches.len(), temp)
        }

        #[test]
        fn 下載成功() {
            let (got, launches, _temp) = download(Serve::Good, false, false);
            assert_eq!(got.last(), Some(&Event::Launched));
            assert_eq!(launches, 1);
        }

        #[test]
        fn 簽章錯誤() {
            let (got, launches, temp) = download(Serve::BadSignature, false, false);
            assert_eq!(got, [Event::Failed(Failure::Untrusted)]);
            assert_eq!(launches, 0);
            temp.assert_removed();
        }

        #[test]
        fn 下載中斷() {
            let (got, launches, temp) = download(Serve::Interrupted, false, false);
            assert_eq!(got.last(), Some(&Event::Failed(Failure::Network)));
            assert_eq!(launches, 0);
            temp.assert_removed();
        }

        #[test]
        fn 下載中取消() {
            let (got, launches, temp) = download(Serve::Stall, false, true);
            assert!(
                got.iter().all(|e| matches!(e, Event::Progress { .. })),
                "{got:?}"
            );
            assert_eq!(launches, 0);
            temp.assert_removed();
        }

        #[test]
        fn 啟動失敗() {
            let (got, launches, temp) = download(Serve::Good, true, false);
            assert_eq!(got.last(), Some(&Event::Failed(Failure::Install)));
            assert_eq!(launches, 1);
            temp.assert_removed();
        }
    }
}
