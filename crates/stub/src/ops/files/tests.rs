//! 全部在 TestEnv 的暫存資料夾底下。

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use payload::{Codec, Manifest};

use super::*;
use crate::env::testing::{TestEnv, fake_exe, manifest_for, write_installer};
use crate::journal::{self, JournalWriter, RunBegin, RunScope};
use crate::roots::AllowedRoots;
use crate::undo::{Mode, undo};

/// 故意失敗的位置：第 `at` 個有副作用的動作；`midway` 見 `inject`。
#[derive(Clone, Copy)]
pub(super) struct Fail {
    pub at: usize,
    pub midway: bool,
}

struct Setup {
    t: TestEnv,
    dest: PathBuf,
    journal: PathBuf,
    exe: PathBuf,
    manifest: Manifest,
}

fn sample(n: usize) -> Vec<(String, Vec<u8>)> {
    let mut v = vec![("app.exe".to_string(), b"MZ-fake".to_vec())];
    for i in 1..n {
        let path = match i % 4 {
            0 => format!("f{i}.txt"),
            1 => format!("d{}/f{i}.txt", i % 5),
            2 => format!("d{}/s{}/f{i}.bin", i % 5, i % 3),
            _ => format!("d{}/s{}/t/f{i}.dat", i % 5, i % 3),
        };
        let data = format!("內容 {i} ").repeat(i % 40 + 1).into_bytes();
        v.push((path, data));
    }
    v
}

impl Setup {
    fn new(files: &[(String, Vec<u8>)], codec: Codec) -> Setup {
        let t = TestEnv::new();
        let dest = t.env.programs_dir.join("Foo");
        fs::create_dir_all(&dest).unwrap();
        let exe = t.root.join("setup.exe");
        let refs: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(p, d)| (p.as_str(), d.as_slice()))
            .collect();
        let manifest = manifest_for(&refs);
        let contents: Vec<&[u8]> = files.iter().map(|(_, d)| d.as_slice()).collect();
        write_installer(&exe, &fake_exe(), &manifest, &contents, codec);
        Setup {
            journal: dest.join(journal::FILE_NAME),
            dest,
            exe,
            manifest,
            t,
        }
    }

    fn roots(&self) -> AllowedRoots {
        AllowedRoots::for_run(&self.t.env, &self.dest, &self.manifest.app_id).unwrap()
    }

    fn begin(&self) -> JournalWriter {
        JournalWriter::begin(
            &self.journal,
            RunBegin {
                scope: RunScope::User,
                app_id: self.manifest.app_id.clone(),
                app_version: "1.2.3".into(),
                install_dir: self.dest.clone(),
                install_dir_created: true,
                parents_created: 0,
            },
        )
        .unwrap()
    }

    /// 用 `fail` 和批次大小裝一次。回傳結果；日誌 writer 在回傳前就放掉（沒 commit）。
    fn run(
        &self,
        batch_files: usize,
        batch_bytes: u64,
        fail: Option<Fail>,
    ) -> Result<Stats, InstallError> {
        let mut w = self.begin();
        let roots = self.roots();
        let mut rec = Recorder::new(&mut w, &roots);
        let payload = payload::open(&self.exe).unwrap().unwrap();
        let mut inst =
            FileInstaller::new(&mut rec, self.dest.clone()).with_batch(batch_files, batch_bytes);
        inst.fail = fail;
        inst.install_all(&self.manifest, payload.files().unwrap())
    }

    fn rollback(&self) -> crate::undo::Report {
        let roots = AllowedRoots::for_run(&self.t.env, &self.dest, &self.manifest.app_id).unwrap();
        let runs = journal::read(&self.journal).unwrap();
        undo(&runs, Mode::Rollback, &roots)
    }

    /// 安裝目錄底下除了日誌檔之外有沒有東西。
    fn leftovers(&self) -> Vec<String> {
        fs::read_dir(&self.dest)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n != journal::FILE_NAME)
            .collect()
    }
}

fn check_installed(s: &Setup, files: &[(String, Vec<u8>)]) {
    for (p, d) in files {
        let mut path = s.dest.clone();
        path.extend(p.split('/'));
        assert_eq!(&fs::read(&path).unwrap(), d, "{p}");
    }
}

/// 日誌裡每個檔案、每個資料夾剛好一次，檔案前面一定有它的資料夾。
fn check_journal(s: &Setup, files: &[(String, Vec<u8>)]) {
    let runs = journal::read(&s.journal).unwrap();
    assert_eq!(runs.len(), 1);
    let mut dirs_seen: HashSet<PathBuf> = HashSet::new();
    dirs_seen.insert(s.dest.clone());
    let mut file_paths = Vec::new();
    for op in &runs[0].ops {
        match op {
            Op::CreateDir { path } => {
                assert!(
                    dirs_seen.contains(path.parent().unwrap()),
                    "資料夾 {path:?} 的上層還沒記"
                );
                assert!(dirs_seen.insert(path.clone()), "資料夾重複記：{path:?}");
            }
            Op::CreateFile { path, size, crc32 } => {
                assert!(
                    dirs_seen.contains(path.parent().unwrap()),
                    "檔案 {path:?} 的資料夾還沒記"
                );
                let rel = path.strip_prefix(&s.dest).unwrap();
                let rel = rel.to_string_lossy().replace('\\', "/");
                let (_, data) = files.iter().find(|(p, _)| *p == rel).unwrap();
                assert_eq!(*size, data.len() as u64);
                assert_eq!(*crc32, crc32fast::hash(data));
                file_paths.push(rel);
            }
            other => panic!("不該出現的動作：{other:?}"),
        }
    }
    let mut expected: Vec<&String> = files.iter().map(|(p, _)| p).collect();
    expected.sort();
    file_paths.sort();
    assert_eq!(file_paths.iter().collect::<Vec<_>>(), expected);
    // 每個資料夾都記過：有檔案的資料夾都在 dirs_seen 裡（上面已檢查），沒有多餘的空資料夾。
    let needed: HashSet<PathBuf> = files
        .iter()
        .flat_map(|(p, _)| {
            let mut v = Vec::new();
            let mut cur = s.dest.clone();
            let parts: Vec<&str> = p.split('/').collect();
            for part in &parts[..parts.len() - 1] {
                cur.push(part);
                v.push(cur.clone());
            }
            v
        })
        .collect();
    let mut recorded = dirs_seen;
    recorded.remove(&s.dest);
    assert_eq!(recorded, needed);
}

#[test]
fn 三百個檔案跨好幾層資料夾_內容和日誌都對() {
    let files = sample(300);
    for (bf, bb) in [(1, u64::MAX), (7, u64::MAX), (1000, u64::MAX), (256, 3000)] {
        let s = Setup::new(&files, Codec::Xz);
        let stats = s.run(bf, bb, None).unwrap();
        assert_eq!(stats.files, 300);
        assert_eq!(
            stats.bytes,
            files.iter().map(|(_, d)| d.len() as u64).sum::<u64>()
        );
        check_installed(&s, &files);
        check_journal(&s, &files);
        // 資料夾數：日誌裡的 create_dir 數
        let runs = journal::read(&s.journal).unwrap();
        let dirs = runs[0]
            .ops
            .iter()
            .filter(|o| matches!(o, Op::CreateDir { .. }))
            .count();
        assert_eq!(stats.dirs, dirs);
    }
}

#[test]
fn 原本就存在的資料夾不記() {
    let files = sample(30);
    let s = Setup::new(&files, Codec::Xz);
    fs::create_dir(s.dest.join("d1")).unwrap();
    s.run(256, u64::MAX, None).unwrap();
    let runs = journal::read(&s.journal).unwrap();
    assert!(runs[0].ops.iter().all(|o| match o {
        Op::CreateDir { path } => path != &s.dest.join("d1"),
        _ => true,
    }));
    check_installed(&s, &files);
}

#[test]
fn 目標檔案已經存在_不覆蓋() {
    let files = sample(20);
    for (bf, pre) in [(256usize, "d1/f1.txt"), (1, "app.exe"), (3, "d2/s2/f2.bin")] {
        let s = Setup::new(&files, Codec::Xz);
        let mut target = s.dest.clone();
        target.extend(pre.split('/'));
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"user data").unwrap();
        let err = s.run(bf, u64::MAX, None).unwrap_err();
        assert!(matches!(err, InstallError::AlreadyExists { .. }), "{err}");
        assert_eq!(fs::read(&target).unwrap(), b"user data");
        // 回滾也不能動到它（它沒被記進日誌）。
        let report = s.rollback();
        assert!(report.is_clean());
        assert_eq!(fs::read(&target).unwrap(), b"user data");
    }
}

#[test]
fn 日誌之後才冒出來的檔案_create_new_擋下() {
    // 直接測 write_file：檔案已經在，create_new 必須回 AlreadyExists 且不改內容。
    let files = sample(2);
    let s = Setup::new(&files, Codec::None);
    let mut w = s.begin();
    let roots = s.roots();
    let mut rec = Recorder::new(&mut w, &roots);
    let mut inst = FileInstaller::new(&mut rec, s.dest.clone());
    let target = s.dest.join("x.txt");
    fs::write(&target, b"mine").unwrap();
    let entry = &s.manifest.files[0];
    let err = inst
        .write_file(entry, &target, &b"MZ-fake"[..])
        .unwrap_err();
    assert!(matches!(err, InstallError::AlreadyExists { .. }));
    assert_eq!(fs::read(&target).unwrap(), b"mine");
}

#[test]
fn 全新安裝_目的地在允許的根外面_什麼都不記也不寫() {
    let files = sample(5);
    let s = Setup::new(&files, Codec::None);
    let other = s.t.env.programs_dir.join("Bar");
    fs::create_dir_all(&other).unwrap();
    let mut w = s.begin();
    let roots = s.roots();
    let err = {
        let mut rec = Recorder::new(&mut w, &roots);
        let payload = payload::open(&s.exe).unwrap().unwrap();
        let mut inst = FileInstaller::new(&mut rec, other.clone());
        inst.install_all(&s.manifest, payload.files().unwrap())
            .unwrap_err()
    };
    assert!(matches!(err, InstallError::Refused { .. }), "{err}");
    drop(w);
    assert!(journal::read(&s.journal).unwrap()[0].ops.is_empty());
    assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
}

#[test]
fn 負載壞掉_回傳錯誤_回滾後清空() {
    let files = sample(50);
    let s = Setup::new(&files, Codec::None);
    let mut bytes = fs::read(&s.exe).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xff;
    fs::write(&s.exe, bytes).unwrap();
    for bf in [1, 7, 1000] {
        let err = s.run(bf, u64::MAX, None).unwrap_err();
        assert!(matches!(err, InstallError::Payload { .. }), "{err}");
        let report = s.rollback();
        assert!(
            report.is_clean(),
            "{:?}",
            report.problems().collect::<Vec<_>>()
        );
        assert_eq!(s.leftovers(), Vec::<String>::new());
        // 下一輪要重新開日誌：清掉舊日誌。
        fs::remove_file(&s.journal).unwrap();
    }
}

#[test]
fn 故意失敗_第_n_個動作失敗_回滾後都是空的() {
    let files = sample(12);
    let s = Setup::new(&files, Codec::Xz);
    let stats = s.run(5, u64::MAX, None).unwrap();
    let total = stats.dirs + stats.files;
    assert!(s.rollback().is_clean());
    assert_eq!(s.leftovers(), Vec::<String>::new());
    fs::remove_file(&s.journal).unwrap();

    for bf in [1, 5, 1000] {
        for midway in [false, true] {
            for at in 0..=total {
                let r = s.run(bf, u64::MAX, Some(Fail { at, midway }));
                match r {
                    Err(_) => assert!(at < total, "不該失敗"),
                    // midway 只對檔案有效；碰到資料夾的 N 不會失敗，那一輪正常裝完。
                    Ok(_) => assert!(midway || at >= total, "at={at} 應該要失敗"),
                }
                let report = s.rollback();
                assert!(
                    report.is_clean(),
                    "bf={bf} at={at} midway={midway}: {:?}",
                    report.problems().collect::<Vec<_>>()
                );
                assert_eq!(
                    s.leftovers(),
                    Vec::<String>::new(),
                    "bf={bf} at={at} midway={midway}"
                );
                fs::remove_file(&s.journal).unwrap();
            }
        }
    }
}

#[test]
fn 沒有失敗點時_空的清單也能裝() {
    // 只有一個檔案、沒有資料夾。
    let files = vec![("app.exe".to_string(), b"x".to_vec())];
    let s = Setup::new(&files, Codec::Xz);
    let stats = s.run(256, u64::MAX, None).unwrap();
    assert_eq!(
        stats,
        Stats {
            dirs: 0,
            files: 1,
            bytes: 1
        }
    );
}

#[test]
fn 路徑鍵_斜線和大小寫() {
    assert_eq!(
        path_key(Path::new("C:/Foo/Bar.TXT")),
        path_key(Path::new("c:\\foo\\bar.txt"))
    );
}

#[test]
fn 路徑鍵_結尾的反斜線() {
    assert_eq!(
        path_key(Path::new("C:\\Foo\\")),
        path_key(Path::new("C:\\Foo"))
    );
}

#[test]
fn rename_new_目標已經有東西就失敗而且不覆蓋() {
    let t = TestEnv::new();
    let a = t.root.join("a.txt");
    let b = t.root.join("b.txt");
    fs::write(&a, "A").unwrap();
    fs::write(&b, "B").unwrap();
    let err = rename_new(&a, &b).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read_to_string(&a).unwrap(), "A");
    assert_eq!(fs::read_to_string(&b).unwrap(), "B");
}

#[test]
fn rename_new_目標不存在就改名() {
    let t = TestEnv::new();
    let a = t.root.join("a.txt");
    let c = t.root.join("c.txt");
    fs::write(&a, "A").unwrap();
    rename_new(&a, &c).unwrap();
    assert!(!a.exists());
    assert_eq!(fs::read_to_string(&c).unwrap(), "A");
}

#[test]
fn 兩種備份位置的檔名() {
    let mut inside = Backups::new(PathBuf::from(r"C:\x\Foo\.dew-r1"));
    assert_eq!(inside.take(), PathBuf::from(r"C:\x\Foo\.dew-r1\0"));
    assert_eq!(inside.take(), PathBuf::from(r"C:\x\Foo\.dew-r1\1"));
    let mut side = Backups::in_uninstall_dir(PathBuf::from(r"C:\x\Cache\app"), "r1");
    assert_eq!(side.take(), PathBuf::from(r"C:\x\Cache\app\.dew-r1-0"));
    assert_eq!(side.take(), PathBuf::from(r"C:\x\Cache\app\.dew-r1-1"));
}
