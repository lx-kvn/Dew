//! 全部使用測試用的資源回收筒：把檔案改名到測試暫存資料夾裡的另一個資料夾。
//! 不可以在這裡使用真正的資源回收筒。

use std::cell::{Cell, RefCell};
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::process::Command;

use super::*;
use crate::install::tests::Setup;
use crate::journal::{self, JournalWriter, Op, RunScope};
use crate::uninstall::{UninstallError, UninstallReport, uninstall};

/// 測試用的資源回收筒的行為。
#[derive(Clone, Copy)]
enum Act {
    /// 改名到回收筒資料夾。
    Move,
    /// 刪除檔案並回報沒有新項目。
    Vanish,
    /// 移動檔案，並刪除回收筒裡先前的全部檔案。
    MovePurging,
    /// 移動檔案，但是回傳另一個檔案的路徑。
    WrongPath,
    WouldDelete,
    Fail,
    /// 原本的檔案不見了，換成另一個檔案。
    Replace,
}

struct TestBin {
    dir: PathBuf,
    acts: Vec<Act>,
    calls: RefCell<Vec<PathBuf>>,
    /// 依照 `capacity` 被呼叫的順序回傳，超過清單長度時沿用最後一項。
    capacities: Vec<Capacity>,
    asked: Cell<usize>,
}

/// 不會限制任何測試的容量。
const ROOMY: Capacity = Capacity::Limit(1 << 30);

impl Bin for TestBin {
    fn capacity(&self, _path: &Path) -> Capacity {
        let n = self.asked.get();
        self.asked.set(n + 1);
        self.capacities[n.min(self.capacities.len() - 1)]
    }

    fn recycle(&self, path: &Path) -> Result<Recycled, BinError> {
        let n = self.calls.borrow().len();
        self.calls.borrow_mut().push(path.to_path_buf());
        // 超過清單長度時沿用最後一項。
        let act = self.acts[n.min(self.acts.len() - 1)];
        let at = self.dir.join(n.to_string());
        match act {
            Act::Move => fs::rename(path, &at).unwrap(),
            Act::Vanish => {
                fs::remove_file(path).unwrap();
                return Ok(Recycled::Vanished);
            }
            Act::MovePurging => {
                for e in fs::read_dir(&self.dir).unwrap() {
                    fs::remove_file(e.unwrap().path()).unwrap();
                }
                fs::rename(path, &at).unwrap();
            }
            Act::WrongPath => {
                fs::remove_file(path).unwrap();
                fs::write(&at, "別的檔案").unwrap();
            }
            Act::WouldDelete => return Err(BinError::WouldDelete),
            Act::Fail => return Err(BinError::Other(io::Error::other("測試的錯誤"))),
            Act::Replace => {
                fs::remove_file(path).unwrap();
                fs::write(path, "新的檔案").unwrap();
                return Ok(Recycled::Vanished);
            }
        }
        Ok(Recycled::At(at))
    }
}

fn bin(s: &Setup, acts: &[Act]) -> TestBin {
    let dir = s.t.root.join("bin");
    fs::create_dir_all(&dir).unwrap();
    TestBin {
        dir,
        acts: acts.to_vec(),
        calls: RefCell::new(Vec::new()),
        capacities: vec![ROOMY],
        asked: Cell::new(0),
    }
}

/// 指定容量的資源回收筒，移動一定成功。
fn sized_bin(s: &Setup, capacities: &[Capacity]) -> TestBin {
    TestBin {
        capacities: capacities.to_vec(),
        ..bin(s, &[Act::Move])
    }
}

/// 安裝、把檔案改成指定的大小，再解除安裝。處理的順序和 `sizes` 不一定相同。
fn sized_leftovers(sizes: &[(&str, usize)]) -> (Setup, Box<Leftovers>) {
    let s = Setup::new();
    s.plain().unwrap();
    for (name, size) in sizes {
        fs::write(file(&s, name), vec![b'x'; *size]).unwrap();
    }
    let report = uninstall(&s.t.env, &journal_of(&s)).unwrap();
    let mut l = report.leftovers.expect("要有保留的檔案");
    // 按照 `sizes` 的順序處理。
    l.files
        .sort_by_key(|f| sizes.iter().position(|(name, _)| f.path == file(&s, name)));
    (s, l)
}

/// 可以使用的總量剛好是 `usable` 的上限。
fn limit_for(usable: u64) -> Capacity {
    Capacity::Limit((usable * 10).div_ceil(9))
}

fn kept_no_bin(s: &Setup, r: &RecycleReport, names: &[&str]) {
    let want: Vec<(PathBuf, KeptWhy)> =
        names.iter().map(|n| (file(s, n), KeptWhy::NoBin)).collect();
    assert_eq!(r.kept_files, want);
    for name in names {
        assert!(file(s, name).is_file(), "{name}");
    }
    assert!(links(&s.dir).is_empty());
}

#[test]
fn 總量超過上限時_後面的檔案保留而且不建立連結() {
    // 每個檔案佔 8192，可用總量只放得下兩個。
    let (s, l) = sized_leftovers(&[("a.txt", 100), ("app.exe", 100), ("sub/b.txt", 100)]);
    let b = sized_bin(&s, &[limit_for(2 * 8192)]);
    let made = RefCell::new(Vec::new());
    let r = l.run(&b, &mut |_| {}, &|from, to| {
        made.borrow_mut().push(from.to_path_buf());
        fs::hard_link(from, to)
    });
    assert_eq!(r.moved, 2, "{r:?}");
    assert_eq!(*made.borrow(), [file(&s, "a.txt"), file(&s, "app.exe")]);
    assert_eq!(b.calls.borrow().len(), 2);
    assert_eq!(b.asked.get(), 3, "逐一查詢容量");
    kept_no_bin(&s, &r, &["sub/b.txt"]);
}

#[test]
fn 太大的檔案略過後_較小的檔案仍然移動() {
    let (s, l) = sized_leftovers(&[("a.txt", 100), ("app.exe", 100_000), ("sub/b.txt", 100)]);
    let b = sized_bin(&s, &[limit_for(2 * 8192)]);
    let r = go(l, &b);
    assert_eq!(r.moved, 2, "{r:?}");
    assert_eq!(
        *b.calls.borrow(),
        [file(&s, "a.txt"), file(&s, "sub/b.txt")]
    );
    kept_no_bin(&s, &r, &["app.exe"]);
}

#[test]
fn 剛好等於可用總量時移動_多一個位元組時保留() {
    // 上限 40960 bytes 的 90% 是 36864，也就是 32768 bytes 的檔案加上一個記錄檔的單位。
    let exact = Capacity::Limit(40960);
    let (s, l) = sized_leftovers(&[("a.txt", 32768)]);
    let r = go(l, &sized_bin(&s, &[exact]));
    assert_eq!(r.moved, 1, "{r:?}");
    assert!(r.kept_files.is_empty());

    let (s, l) = sized_leftovers(&[("a.txt", 32769)]);
    let b = sized_bin(&s, &[exact]);
    let r = go(l, &b);
    assert_eq!(r.moved, 0);
    assert!(b.calls.borrow().is_empty());
    kept_no_bin(&s, &r, &["a.txt"]);

    // 可用總量比需要的少一個位元組時也保留。
    let (s, l) = sized_leftovers(&[("a.txt", 32768)]);
    let r = go(l, &sized_bin(&s, &[Capacity::Limit(40959)]));
    assert_eq!(r.moved, 0);
    kept_no_bin(&s, &r, &["a.txt"]);
}

#[test]
fn 容量未設定時只送出第一個檔案() {
    let (s, l) = sized_leftovers(&[("a.txt", 100), ("app.exe", 100), ("sub/b.txt", 100)]);
    let b = sized_bin(&s, &[Capacity::Unset]);
    let r = go(l, &b);
    assert_eq!(r.moved, 1, "{r:?}");
    assert_eq!(*b.calls.borrow(), [file(&s, "a.txt")]);
    kept_no_bin(&s, &r, &["app.exe", "sub/b.txt"]);
}

#[test]
fn 第一個檔案之後容量有設定時繼續處理其他檔案() {
    let (s, l) = sized_leftovers(&[("a.txt", 100), ("app.exe", 100), ("sub/b.txt", 100)]);
    let r = go(l, &sized_bin(&s, &[Capacity::Unset, ROOMY]));
    assert_eq!(r.moved, 3, "{r:?}");
    assert!(r.kept_files.is_empty());
}

#[test]
fn 無法得知容量時全部保留() {
    let (s, l) = sized_leftovers(&[("a.txt", 100), ("app.exe", 100)]);
    let b = sized_bin(&s, &[Capacity::Unknown]);
    let r = go(l, &b);
    assert_eq!(r.moved, 0);
    assert!(b.calls.borrow().is_empty());
    kept_no_bin(&s, &r, &["a.txt", "app.exe"]);
}

#[test]
fn 會永久刪除而中止的檔案不計入總量() {
    // 可用總量只放得下一個檔案。第一個中止之後，第二個仍然可以送出。
    let (s, l) = sized_leftovers(&[("a.txt", 100), ("app.exe", 100)]);
    let b = TestBin {
        capacities: vec![limit_for(8192)],
        ..bin(&s, &[Act::WouldDelete, Act::Move])
    };
    let r = go(l, &b);
    assert_eq!(r.moved, 1, "{r:?}");
    assert_eq!(b.calls.borrow().len(), 2);
    kept_no_bin(&s, &r, &["a.txt"]);
}

fn journal_of(s: &Setup) -> PathBuf {
    s.udir().join(journal::FILE_NAME)
}

/// 安裝、修改 `changed` 列出的檔案，再解除安裝。
fn leftovers(changed: &[&str]) -> (Setup, Box<Leftovers>) {
    let s = Setup::new();
    s.plain().unwrap();
    for name in changed {
        fs::write(file(&s, name), format!("改過 {name}")).unwrap();
    }
    let report = uninstall(&s.t.env, &journal_of(&s)).unwrap();
    (s, report.leftovers.expect("要有保留的檔案"))
}

fn file(s: &Setup, name: &str) -> PathBuf {
    let mut p = s.dir.clone();
    p.extend(name.split('/'));
    p
}

fn go(l: Box<Leftovers>, bin: &TestBin) -> RecycleReport {
    l.recycle(bin, &mut |_| {})
}

/// 資料夾裡（含子資料夾）的永久連結。
fn links(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for e in entries {
        let e = e.unwrap();
        if e.file_type().unwrap().is_dir() {
            out.extend(links(&e.path()));
        } else if e.file_name().to_string_lossy().starts_with(LINK_PREFIX) {
            out.push(e.path());
        }
    }
    out
}

fn modified(p: &Path) -> u64 {
    fs::metadata(p).unwrap().last_write_time()
}

#[test]
fn 移動成功時_檔案在回收筒_連結和空資料夾都移除() {
    let (s, l) = leftovers(&["a.txt", "sub/deep/c.dat"]);
    let b = bin(&s, &[Act::Move]);
    let r = go(l, &b);
    assert_eq!(r.moved, 2, "{r:?}");
    assert!(r.kept_files.is_empty() && r.kept_dirs.is_empty(), "{r:?}");
    assert!(!s.dir.exists(), "連結、子資料夾和安裝資料夾都要移除");
    let mut contents: Vec<String> = fs::read_dir(&b.dir)
        .unwrap()
        .map(|e| fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    contents.sort();
    assert_eq!(contents, ["改過 a.txt", "改過 sub/deep/c.dat"]);
}

#[test]
fn 使用者新增的檔案和它的資料夾保留() {
    let s = Setup::new();
    s.plain().unwrap();
    fs::write(file(&s, "a.txt"), "改過").unwrap();
    let mine = file(&s, "sub/mine.txt");
    fs::write(&mine, "我的").unwrap();
    let report = uninstall(&s.t.env, &journal_of(&s)).unwrap();
    let r = go(report.leftovers.unwrap(), &bin(&s, &[Act::Move]));
    assert_eq!(r.moved, 1);
    assert!(r.kept_files.is_empty());
    assert_eq!(r.kept_dirs, [file(&s, "sub"), s.dir.clone()]);
    assert_eq!(fs::read_to_string(&mine).unwrap(), "我的");
    assert!(!file(&s, "sub/deep").exists());
    assert!(links(&s.dir).is_empty());
}

#[test]
fn windows回報成功但永久刪除時_以連結恢復() {
    let (s, l) = leftovers(&["a.txt"]);
    let a = file(&s, "a.txt");
    let (before, time) = (fs::read(&a).unwrap(), modified(&a));
    let r = go(l, &bin(&s, &[Act::Vanish]));
    assert_eq!(r.moved, 0);
    assert_eq!(r.kept_files, [(a.clone(), KeptWhy::NoBin)]);
    assert!(r.kept_dirs.is_empty(), "因為保留檔案才在的資料夾不列出");
    assert_eq!(fs::read(&a).unwrap(), before);
    assert_eq!(fs::metadata(&a).unwrap().len(), before.len() as u64);
    assert_eq!(modified(&a), time);
    assert!(links(&s.dir).is_empty());
}

#[test]
fn 後面的檔案讓前面的檔案從回收筒消失時_恢復前面的檔案() {
    let (s, l) = leftovers(&["a.txt", "app.exe"]);
    let r = go(l, &bin(&s, &[Act::Move, Act::MovePurging]));
    assert_eq!(r.moved, 1, "{r:?}");
    assert_eq!(r.kept_files.len(), 1);
    let (path, why) = &r.kept_files[0];
    assert_eq!(*why, KeptWhy::NoBin);
    let name = path.file_name().unwrap().to_str().unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), format!("改過 {name}"));
    assert!(links(&s.dir).is_empty());
}

#[test]
fn 回收筒傳回的路徑是另一個檔案時_恢復原本的檔案() {
    let (s, l) = leftovers(&["a.txt"]);
    let a = file(&s, "a.txt");
    let r = go(l, &bin(&s, &[Act::WrongPath]));
    assert_eq!(r.moved, 0);
    assert_eq!(r.kept_files, [(a.clone(), KeptWhy::NoBin)]);
    assert_eq!(fs::read_to_string(&a).unwrap(), "改過 a.txt");
    assert!(links(&s.dir).is_empty());
}

/// 回收筒沒有移動檔案時，檔案不變、連結移除。
fn 沒有移動(act: Act, why: KeptWhy) {
    let (s, l) = leftovers(&["a.txt"]);
    let a = file(&s, "a.txt");
    let time = modified(&a);
    let r = go(l, &bin(&s, &[act]));
    assert_eq!(r.moved, 0);
    assert_eq!(r.kept_files, [(a.clone(), why)]);
    assert_eq!(fs::read_to_string(&a).unwrap(), "改過 a.txt");
    assert_eq!(modified(&a), time);
    assert!(links(&s.dir).is_empty());
}

#[test]
fn 會永久刪除時中止_檔案不變_連結移除() {
    沒有移動(Act::WouldDelete, KeptWhy::NoBin);
}

#[test]
fn 回收筒發生錯誤_檔案不變_連結移除() {
    沒有移動(Act::Fail, KeptWhy::Failed);
}

#[test]
fn 原本的路徑已有另一個檔案時_兩個都保留() {
    let (s, l) = leftovers(&["a.txt"]);
    let a = file(&s, "a.txt");
    let r = go(l, &bin(&s, &[Act::Replace]));
    assert_eq!(r.moved, 0);
    let left = links(&s.dir);
    assert_eq!(left.len(), 1);
    assert_eq!(r.kept_files, [(left[0].clone(), KeptWhy::NoBin)]);
    assert_eq!(fs::read_to_string(&a).unwrap(), "新的檔案");
    assert_eq!(fs::read_to_string(&left[0]).unwrap(), "改過 a.txt");
}

#[test]
fn 解除安裝之後又修改的檔案保留() {
    let (s, l) = leftovers(&["a.txt"]);
    let a = file(&s, "a.txt");
    fs::write(&a, "解除安裝之後又改了一次").unwrap();
    let b = bin(&s, &[Act::Move]);
    let r = go(l, &b);
    assert_eq!(r.kept_files, [(a.clone(), KeptWhy::Changed)]);
    assert!(b.calls.borrow().is_empty());
    assert_eq!(fs::read_to_string(&a).unwrap(), "解除安裝之後又改了一次");
    assert!(links(&s.dir).is_empty());
}

#[test]
fn 換成同名的另一個檔案時保留() {
    let (s, l) = leftovers(&["a.txt"]);
    let a = file(&s, "a.txt");
    // 大小和修改時間都相同，只有識別碼不同。
    let other = file(&s, "other.tmp");
    fs::copy(&a, &other).unwrap();
    assert_eq!(modified(&other), modified(&a));
    fs::remove_file(&a).unwrap();
    fs::rename(&other, &a).unwrap();
    let b = bin(&s, &[Act::Move]);
    let r = go(l, &b);
    assert_eq!(r.kept_files, [(a.clone(), KeptWhy::Changed)]);
    assert!(b.calls.borrow().is_empty());
    assert!(a.is_file());
}

#[test]
fn 檔案已經不存在時略過() {
    let (s, l) = leftovers(&["a.txt"]);
    fs::remove_file(file(&s, "a.txt")).unwrap();
    let b = bin(&s, &[Act::Move]);
    let r = go(l, &b);
    assert_eq!(r.moved, 0);
    assert!(r.kept_files.is_empty() && r.kept_dirs.is_empty(), "{r:?}");
    assert!(b.calls.borrow().is_empty());
    assert!(!s.dir.exists());
}

#[test]
fn 路徑上的資料夾換成junction時不處理() {
    let (s, l) = leftovers(&["sub/b.txt"]);
    let sub = file(&s, "sub");
    let target = s.t.root.join("elsewhere");
    fs::rename(&sub, &target).unwrap();
    let status = Command::new("cmd")
        .arg("/c")
        .arg("mklink")
        .arg("/J")
        .arg(&sub)
        .arg(&target)
        .output()
        .unwrap()
        .status;
    assert!(status.success());
    let b = bin(&s, &[Act::Move]);
    let r = go(l, &b);
    assert_eq!(r.kept_files, [(sub.join("b.txt"), KeptWhy::Refused)]);
    assert!(b.calls.borrow().is_empty());
    assert_eq!(
        fs::read_to_string(target.join("b.txt")).unwrap(),
        "改過 sub/b.txt"
    );
    assert!(links(&target).is_empty());
    fs::remove_dir(&sub).unwrap();
}

#[test]
fn 無法建立連結時不移動() {
    let (s, l) = leftovers(&["a.txt"]);
    let a = file(&s, "a.txt");
    let b = bin(&s, &[Act::Vanish]);
    let r = l.run(&b, &mut |_| {}, &|_, _| {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    });
    assert_eq!(r.kept_files, [(a.clone(), KeptWhy::NoLink)]);
    assert!(b.calls.borrow().is_empty());
    assert_eq!(fs::read_to_string(&a).unwrap(), "改過 a.txt");
}

#[test]
fn 連結的檔名已存在時改用下一個_不覆寫() {
    let (s, l) = leftovers(&["a.txt"]);
    let taken = s.dir.join(format!("{LINK_PREFIX}{}-0", std::process::id()));
    fs::write(&taken, "別人的檔案").unwrap();
    let r = go(l, &bin(&s, &[Act::Move]));
    assert_eq!(r.moved, 1, "{r:?}");
    assert_eq!(fs::read_to_string(&taken).unwrap(), "別人的檔案");
    assert_eq!(links(&s.dir), [taken]);
}

#[test]
fn 唯讀檔案移動後仍然是唯讀() {
    let s = Setup::new();
    s.plain().unwrap();
    let a = file(&s, "a.txt");
    fs::write(&a, "改過").unwrap();
    let mut perms = fs::metadata(&a).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&a, perms).unwrap();
    let report = uninstall(&s.t.env, &journal_of(&s)).unwrap();
    let b = bin(&s, &[Act::Move]);
    let r = go(report.leftovers.unwrap(), &b);
    assert_eq!(r.moved, 1, "{r:?}");
    assert!(r.kept_files.is_empty());
    assert!(!s.dir.exists());
    assert!(
        fs::metadata(b.dir.join("0"))
            .unwrap()
            .permissions()
            .readonly()
    );
}

#[test]
fn 檔案正在使用時不建立連結() {
    let (s, l) = leftovers(&["a.txt"]);
    let a = file(&s, "a.txt");
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .open(&a)
        .unwrap();
    let b = bin(&s, &[Act::Move]);
    let r = go(l, &b);
    assert_eq!(r.kept_files, [(a.clone(), KeptWhy::Failed)]);
    assert!(b.calls.borrow().is_empty());
    assert!(links(&s.dir).is_empty());
    drop(locked);
}

#[test]
fn capture_只列出安裝資料夾裡修改過的檔案() {
    let (s, l) = leftovers(&["a.txt", "sub/b.txt"]);
    let outside = s.t.root.join("outside.txt");
    fs::write(&outside, "外面").unwrap();
    let mut paths: Vec<PathBuf> = l.files.iter().map(|f| f.path.clone()).collect();
    paths.sort();
    assert_eq!(paths, [file(&s, "a.txt"), file(&s, "sub/b.txt")]);
    assert!(l.dirs.iter().all(|d| d.starts_with(&s.dir) && *d != s.dir));
    let mut kept = paths;
    kept.push(outside);
    kept.push(file(&s, "沒有這個檔案"));
    let again = Leftovers::capture(&kept, l.dirs.clone(), &l.begin, l.roots.clone()).unwrap();
    assert_eq!(again.files.len(), 2);
}

#[test]
fn 沒有保留檔案時沒有leftovers() {
    let s = Setup::new();
    s.plain().unwrap();
    fs::write(file(&s, "mine.txt"), "我的").unwrap();
    let r: UninstallReport = uninstall(&s.t.env, &journal_of(&s)).unwrap();
    assert!(r.leftovers.is_none());
}

#[test]
fn 解除安裝沒有做完時沒有leftovers() {
    let s = Setup::new();
    s.plain().unwrap();
    fs::write(file(&s, "a.txt"), "改過").unwrap();
    // 允許讀取、寫入，不允許刪除：問得到內容，但是刪不掉。
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .open(file(&s, "app.exe"))
        .unwrap();
    let hooks = crate::uninstall::Hooks {
        skip_in_use_check: true,
        ..Default::default()
    };
    let err =
        crate::uninstall::uninstall_with(&s.t.env, &journal_of(&s), &hooks, None).unwrap_err();
    let UninstallError::Incomplete(r) = err else {
        panic!("{err:?}");
    };
    assert!(!r.kept_files.is_empty());
    assert!(r.leftovers.is_none());
    drop(locked);
}

#[test]
fn 升級過的安裝_同一個檔案只處理一次() {
    let s = Setup::new();
    s.plain().unwrap();
    let exe = file(&s, "app.exe");
    // 在日誌後面接一段，再記一次同一個檔案。
    let mut begin = journal::read(&journal_of(&s)).unwrap()[0].begin.clone();
    assert_eq!(begin.scope, RunScope::User);
    begin.install_dir_created = false;
    let mut w = JournalWriter::begin(&journal_of(&s), begin).unwrap();
    let data = b"MZ 2.0";
    w.record(&[Op::CreateFile {
        path: exe.clone(),
        size: data.len() as u64,
        crc32: crc32fast::hash(data),
    }])
    .unwrap();
    w.commit().unwrap();
    fs::write(&exe, "改過").unwrap();

    let report = uninstall(&s.t.env, &journal_of(&s)).unwrap();
    let l = report.leftovers.unwrap();
    assert_eq!(l.files.len(), 1);
    let b = bin(&s, &[Act::Move]);
    let r = go(l, &b);
    assert_eq!(r.moved, 1, "{r:?}");
    assert_eq!(b.calls.borrow().len(), 1);
    assert!(!s.dir.exists(), "安裝資料夾是不是這次建的要看第一段");
}
