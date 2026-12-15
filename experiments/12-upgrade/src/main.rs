//! 實驗 12：照 ADR-0013 模擬升級、重新安裝、降版。
//!
//! 不用正式程式碼，自己寫一份最小的日誌、取代、回滾、解除安裝，專門驗證規則本身：
//! - 每一步都硬關（子程式直接 `exit`）之後，收拾完是不是剛好回到舊版、或剛好完成新版。
//! - 收拾到一半又當掉，再收一次還是對的。
//! - 連升很多版之後解除安裝拆得乾淨，使用者的東西都還在。
//! - 只寫有變的檔案 vs 全部重寫，大資料夾要多久。
//!
//! 跟正式程式不同的地方（README 有寫）：日誌裡的路徑是相對安裝目錄的、沒有登錄表和捷徑、
//! 沒有允許的根檢查、當掉是「程式被關掉」不是「斷電」。

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio, exit};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

// ---------- 當掉 ----------

static STEP: AtomicU64 = AtomicU64::new(0);
/// 0 = 不當。
static CRASH_AT: AtomicU64 = AtomicU64::new(0);
const CRASH_CODE: i32 = 77;

/// 每個有副作用的動作之後叫一次；數到 `CRASH_AT` 就直接結束（不跑任何收尾）。
fn step() {
    let n = STEP.fetch_add(1, Ordering::SeqCst) + 1;
    if CRASH_AT.load(Ordering::SeqCst) == n {
        exit(CRASH_CODE);
    }
}

fn steps() -> u64 {
    STEP.load(Ordering::SeqCst)
}

// ---------- 日誌 ----------

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Op {
    Begin { version: String },
    /// `path` 空字串 = 安裝目錄本身。
    CreateDir { path: String },
    CreateFile { path: String, size: u64, crc: u32 },
    ReplaceFile { path: String, backup: String, size: u64, crc: u32 },
    RemoveFile { path: String, backup: String },
    Commit,
    /// 這一段已經回滾完。
    Abort,
}

#[derive(Serialize, Deserialize)]
struct Line {
    run: String,
    #[serde(flatten)]
    op: Op,
}

#[derive(Clone, Debug, Default)]
struct Run {
    id: String,
    version: String,
    ops: Vec<Op>,
    committed: bool,
    aborted: bool,
}

impl Run {
    fn live(&self) -> bool {
        self.committed && !self.aborted
    }
}

fn read_journal(path: &Path) -> Vec<Run> {
    let Ok(f) = File::open(path) else {
        return Vec::new();
    };
    let mut runs: Vec<Run> = Vec::new();
    for line in BufReader::new(f).lines() {
        let Ok(line) = line else { break };
        // 最後一行沒寫完就停（程式被關掉時一行是一次寫完的，實際上不會發生）。
        let Ok(l) = serde_json::from_str::<Line>(&line) else {
            break;
        };
        if runs.last().is_none_or(|r| r.id != l.run) {
            runs.push(Run {
                id: l.run.clone(),
                ..Default::default()
            });
        }
        let r = runs.last_mut().unwrap();
        match l.op {
            Op::Begin { version } => r.version = version,
            Op::Commit => r.committed = true,
            Op::Abort => r.aborted = true,
            op => r.ops.push(op),
        }
    }
    runs
}

struct Journal {
    f: File,
    run: String,
}

impl Journal {
    fn open(path: &Path, run: &str) -> io::Result<Self> {
        fs::create_dir_all(path.parent().unwrap())?;
        let f = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self {
            f,
            run: run.to_string(),
        })
    }

    /// 先記：寫進硬碟才回來。
    fn add(&mut self, op: Op) -> io::Result<()> {
        let mut s = serde_json::to_string(&Line {
            run: self.run.clone(),
            op,
        })
        .unwrap();
        s.push('\n');
        self.f.write_all(s.as_bytes())?;
        self.f.sync_data()?;
        step();
        Ok(())
    }
}

/// 照順序重播「還有效」的段，得到每個檔案最後記的大小和 CRC。
fn latest<'a>(runs: impl IntoIterator<Item = &'a Run>) -> BTreeMap<String, (u64, u32)> {
    let mut m = BTreeMap::new();
    for r in runs {
        for op in &r.ops {
            match op {
                Op::CreateFile { path, size, crc } | Op::ReplaceFile { path, size, crc, .. } => {
                    m.insert(path.clone(), (*size, *crc));
                }
                Op::RemoveFile { path, .. } => {
                    m.remove(path);
                }
                _ => {}
            }
        }
    }
    m
}

// ---------- 版本（要裝的內容） ----------

#[derive(Clone)]
enum Src {
    Bytes(Vec<u8>),
    /// 來源檔，後面可以再接一點東西（模擬新版改了這個檔案）。
    File(PathBuf, Vec<u8>),
}

impl Src {
    fn data(&self) -> Vec<u8> {
        match self {
            Src::Bytes(b) => b.clone(),
            Src::File(p, extra) => {
                let mut d = fs::read(p).unwrap();
                d.extend_from_slice(extra);
                d
            }
        }
    }
}

#[derive(Clone)]
struct Ver {
    name: String,
    /// 路徑（`/` 分隔）→ 內容、大小、CRC。
    files: BTreeMap<String, (Src, u64, u32)>,
}

impl Ver {
    fn from_bytes(name: &str, list: &[(&str, &str)]) -> Self {
        let files = list
            .iter()
            .map(|(p, c)| {
                let b = c.as_bytes().to_vec();
                let m = meta(&b);
                (p.to_string(), (Src::Bytes(b), m.0, m.1))
            })
            .collect();
        Self {
            name: name.into(),
            files,
        }
    }
}

fn meta(b: &[u8]) -> (u64, u32) {
    (b.len() as u64, crc32fast::hash(b))
}

fn file_meta(p: &Path) -> Option<(u64, u32)> {
    let mut f = File::open(p).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut n = 0u64;
    loop {
        let k = f.read(&mut buf).ok()?;
        if k == 0 {
            break;
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
    Some((n, h.finalize()))
}

// ---------- 安裝、升級 ----------

struct Ctx {
    inst: PathBuf,
    journal: PathBuf,
    marker: PathBuf,
}

impl Ctx {
    fn new(root: &Path) -> Self {
        Self {
            inst: root.join("install"),
            journal: root.join("uninstall").join("journal.jsonl"),
            marker: root.join("pending"),
        }
    }
    fn p(&self, rel: &str) -> PathBuf {
        if rel.is_empty() {
            self.inst.clone()
        } else {
            self.inst.join(rel.replace('/', "\\"))
        }
    }
}

#[derive(Default, Debug)]
struct Report {
    written: usize,
    replaced: usize,
    skipped: usize,
    removed: usize,
    bytes_written: u64,
    /// 舊版有、新版沒有，但被改過：留在原處。
    kept_modified: Vec<String>,
    /// 被蓋掉的改過的檔案，改名留在旁邊。
    kept_beside: Vec<String>,
    t_scan: Duration,
    t_total: Duration,
}

fn write_halves(p: &Path, data: &[u8]) -> io::Result<()> {
    let mut f = OpenOptions::new().write(true).create_new(true).open(p)?;
    let half = data.len() / 2;
    f.write_all(&data[..half])?;
    step(); // 寫了一半
    f.write_all(&data[half..])?;
    drop(f);
    step();
    Ok(())
}

fn ancestors(path: &str) -> Vec<String> {
    let parts: Vec<&str> = path.split('/').collect();
    (1..parts.len()).map(|i| parts[..i].join("/")).collect()
}

/// `force_full`：不跳過內容一樣的檔案（量「全部重寫」用）。
fn install(ctx: &Ctx, ver: &Ver, force_full: bool) -> io::Result<Report> {
    let t0 = Instant::now();
    let mut rep = Report::default();
    recover(ctx)?;

    let runs = read_journal(&ctx.journal);
    let last = latest(runs.iter().filter(|r| r.live()));
    let run_id = format!("r{}", runs.len() + 1);

    fs::write(&ctx.marker, &run_id)?;
    step();
    let mut j = Journal::open(&ctx.journal, &run_id)?;
    j.add(Op::Begin {
        version: ver.name.clone(),
    })?;

    if !ctx.inst.exists() {
        j.add(Op::CreateDir { path: String::new() })?;
        fs::create_dir(&ctx.inst)?;
        step();
    }
    let bdir = format!(".dew-{run_id}");
    let mut bdir_made = false;
    let mut nb = 0usize;
    let mut new_backup = |j: &mut Journal| -> io::Result<String> {
        if !bdir_made {
            j.add(Op::CreateDir { path: bdir.clone() })?;
            fs::create_dir(ctx.p(&bdir))?;
            step();
            bdir_made = true;
        }
        nb += 1;
        Ok(format!("{bdir}/{nb}"))
    };

    // 資料夾
    let mut dirs = BTreeSet::new();
    for path in ver.files.keys() {
        dirs.extend(ancestors(path));
    }
    for d in &dirs {
        if !ctx.p(d).is_dir() {
            j.add(Op::CreateDir { path: d.clone() })?;
            fs::create_dir(ctx.p(d))?;
            step();
        }
    }

    // 檔案
    for (path, (src, size, crc)) in &ver.files {
        let p = ctx.p(path);
        let ts = Instant::now();
        let on_disk = file_meta(&p);
        rep.t_scan += ts.elapsed();
        match on_disk {
            None => {
                j.add(Op::CreateFile {
                    path: path.clone(),
                    size: *size,
                    crc: *crc,
                })?;
                write_halves(&p, &src.data())?;
                rep.written += 1;
                rep.bytes_written += size;
            }
            Some(m) if !force_full && m == (*size, *crc) && last.get(path) == Some(&m) => {
                rep.skipped += 1;
            }
            Some(_) => {
                let backup = new_backup(&mut j)?;
                j.add(Op::ReplaceFile {
                    path: path.clone(),
                    backup: backup.clone(),
                    size: *size,
                    crc: *crc,
                })?;
                fs::rename(&p, ctx.p(&backup))?;
                step();
                write_halves(&p, &src.data())?;
                rep.replaced += 1;
                rep.bytes_written += size;
            }
        }
    }

    // 舊版有、新版沒有
    for (path, m) in &last {
        if ver.files.contains_key(path) {
            continue;
        }
        let p = ctx.p(path);
        match file_meta(&p) {
            Some(d) if d == *m => {
                let backup = new_backup(&mut j)?;
                j.add(Op::RemoveFile {
                    path: path.clone(),
                    backup: backup.clone(),
                })?;
                fs::rename(&p, ctx.p(&backup))?;
                step();
                rep.removed += 1;
            }
            Some(_) => rep.kept_modified.push(path.clone()),
            None => {}
        }
    }

    j.add(Op::Commit)?;
    drop(j);
    rep.kept_beside = cleanup(ctx, &run_id)?;
    fs::remove_file(&ctx.marker)?;
    step();
    rep.t_total = t0.elapsed();
    Ok(rep)
}

/// 改過的舊檔案留在旁邊時的名字：`config.ini` → `config (1.0).ini`，撞到就 `config (1.0) 2.ini`。
fn keep_name(ctx: &Ctx, path: &str, version: &str) -> String {
    let (dir, name) = match path.rsplit_once('/') {
        Some((d, n)) => (format!("{d}/"), n),
        None => (String::new(), path),
    };
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    let v: String = version
        .chars()
        .map(|c| {
            if c.is_control() || r#"\/:*?"<>|"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut n = 1;
    loop {
        let cand = if n == 1 {
            format!("{dir}{stem} ({v}){ext}")
        } else {
            format!("{dir}{stem} ({v}) {n}{ext}")
        };
        if !ctx.p(&cand).exists() {
            return cand;
        }
        n += 1;
    }
}

/// 完成之後的收尾：刪沒改過的備份、改過的改名留在旁邊、刪用不到的空資料夾、刪備份資料夾。
/// 可以重跑（當掉後由 `recover` 再叫一次）。
fn cleanup(ctx: &Ctx, run_id: &str) -> io::Result<Vec<String>> {
    let runs = read_journal(&ctx.journal);
    let idx = runs.iter().position(|r| r.id == run_id).unwrap();
    let before: Vec<&Run> = runs[..idx].iter().filter(|r| r.live()).collect();
    let prev = latest(before.iter().copied());
    let old_version = before.last().map_or("舊版".to_string(), |r| r.version.clone());
    let now = latest(runs[..=idx].iter().filter(|r| r.live()));
    let run = &runs[idx];
    let mut kept = Vec::new();

    for op in &run.ops {
        let (path, backup) = match op {
            Op::ReplaceFile { path, backup, .. } | Op::RemoveFile { path, backup } => (path, backup),
            _ => continue,
        };
        let b = ctx.p(backup);
        let Some(bm) = file_meta(&b) else { continue };
        // 跟上次記的一樣（沒改過）、或剛好跟新版一樣（留著也沒多資訊）：刪。
        if prev.get(path) == Some(&bm) || now.get(path) == Some(&bm) {
            fs::remove_file(&b)?;
        } else {
            let dest = keep_name(ctx, path, &old_version);
            fs::rename(&b, ctx.p(&dest))?;
            kept.push(dest);
        }
        step();
    }

    // 用不到的空資料夾（舊版建的、新版沒有檔案在裡面），由深到淺。
    let mut needed = BTreeSet::new();
    for path in now.keys() {
        needed.extend(ancestors(path));
    }
    let mut dirs: Vec<String> = runs[..=idx]
        .iter()
        .filter(|r| r.live())
        .flat_map(|r| r.ops.iter())
        .filter_map(|op| match op {
            Op::CreateDir { path } if !path.is_empty() && !path.starts_with(".dew-") => {
                Some(path.clone())
            }
            _ => None,
        })
        .filter(|d| !needed.contains(d))
        .collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
    dirs.dedup();
    for d in dirs {
        if fs::remove_dir(ctx.p(&d)).is_ok() {
            step();
        }
    }

    let bdir = ctx.p(&format!(".dew-{run_id}"));
    if bdir.exists() {
        fs::remove_dir(&bdir)?;
        step();
    }
    Ok(kept)
}

/// 回滾沒完成的一段（只退這一段）。可以重跑。
fn rollback(ctx: &Ctx, run: &Run) -> io::Result<()> {
    for op in run.ops.iter().rev() {
        match op {
            Op::CreateFile { path, .. } => {
                let p = ctx.p(path);
                if p.exists() {
                    fs::remove_file(&p)?;
                    step();
                }
            }
            Op::ReplaceFile { path, backup, .. } => {
                let (p, b) = (ctx.p(path), ctx.p(backup));
                if b.exists() {
                    if p.exists() {
                        fs::remove_file(&p)?;
                        step();
                    }
                    fs::rename(&b, &p)?;
                    step();
                }
            }
            Op::RemoveFile { path, backup } => {
                let b = ctx.p(backup);
                if b.exists() {
                    fs::rename(&b, ctx.p(path))?;
                    step();
                }
            }
            Op::CreateDir { path } => {
                if fs::remove_dir(ctx.p(path)).is_ok() {
                    step();
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// 啟動時先收拾上次的（ADR-0007 的未完成標記）。標記在 = 上次沒走到最後一步。
fn recover(ctx: &Ctx) -> io::Result<&'static str> {
    let Ok(id) = fs::read_to_string(&ctx.marker) else {
        return Ok("沒有");
    };
    let runs = read_journal(&ctx.journal);
    let what = match runs.iter().find(|r| r.id == id) {
        None => "標記在、日誌沒這段：直接刪標記",
        Some(r) if r.committed => {
            cleanup(ctx, &id)?;
            "已完成、收尾沒做完：接著收"
        }
        Some(r) if !r.aborted => {
            rollback(ctx, r)?;
            let mut j = Journal::open(&ctx.journal, &id)?;
            j.add(Op::Abort)?;
            "沒完成：回滾"
        }
        Some(_) => "已經回滾：刪標記",
    };
    // 回滾完沒有任何一段有效（第一次安裝就失敗）：日誌也不要了。
    if !read_journal(&ctx.journal).iter().any(Run::live) {
        let _ = fs::remove_file(&ctx.journal);
    }
    fs::remove_file(&ctx.marker)?;
    step();
    Ok(what)
}

/// 解除安裝：倒著退全部有效的段。回傳留下的檔案、資料夾。
fn uninstall(ctx: &Ctx) -> io::Result<(BTreeSet<String>, BTreeSet<String>)> {
    recover(ctx)?;
    let runs = read_journal(&ctx.journal);
    let mut kept = BTreeSet::new();
    let mut kept_dirs = BTreeSet::new();
    for r in runs.iter().filter(|r| r.live()).rev() {
        for op in r.ops.iter().rev() {
            match op {
                Op::CreateFile { path, size, crc } | Op::ReplaceFile { path, size, crc, .. } => {
                    let p = ctx.p(path);
                    match file_meta(&p) {
                        Some(m) if m == (*size, *crc) => fs::remove_file(&p)?,
                        Some(_) => {
                            kept.insert(path.clone());
                        }
                        None => {}
                    }
                }
                Op::CreateDir { path } => {
                    let p = ctx.p(path);
                    if p.exists() && fs::remove_dir(&p).is_err() {
                        kept_dirs.insert(path.clone());
                    }
                }
                _ => {}
            }
        }
    }
    // 後面的段留下、前面的段又刪掉的資料夾：只算還在的。
    kept_dirs.retain(|d| ctx.p(d).exists());
    let _ = fs::remove_file(&ctx.journal);
    let _ = fs::remove_dir(ctx.journal.parent().unwrap());
    Ok((kept, kept_dirs))
}

// ---------- 檢查用 ----------

type Snap = BTreeMap<String, String>;

fn snapshot(root: &Path) -> Snap {
    let ctx = Ctx::new(root);
    let mut m = Snap::new();
    fn walk(base: &Path, dir: &Path, m: &mut Snap) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let rel = p
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if p.is_dir() {
                m.insert(format!("{rel}/"), "dir".into());
                walk(base, &p, m);
            } else {
                m.insert(rel, String::from_utf8_lossy(&fs::read(&p).unwrap()).into());
            }
        }
    }
    if ctx.inst.exists() {
        m.insert("#install".into(), "dir".into());
    }
    walk(&ctx.inst, &ctx.inst, &mut m);
    if ctx.marker.exists() {
        m.insert("#pending".into(), "x".into());
    }
    m
}

fn show_diff(a: &Snap, b: &Snap) -> String {
    let mut s = String::new();
    for (k, v) in a {
        match b.get(k) {
            None => s += &format!("  只在前：{k} = {v}\n"),
            Some(w) if w != v => s += &format!("  不同：{k}：{v} → {w}\n"),
            _ => {}
        }
    }
    for (k, v) in b {
        if !a.contains_key(k) {
            s += &format!("  只在後：{k} = {v}\n");
        }
    }
    s
}

fn reset(root: &Path) {
    let _ = fs::remove_dir_all(root);
    fs::create_dir_all(root).unwrap();
}

fn put(ctx: &Ctx, rel: &str, content: &str) {
    let p = ctx.p(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, content).unwrap();
}

// ---------- 情境 ----------

fn v1() -> Ver {
    Ver::from_bytes(
        "1.0",
        &[
            ("app.exe", "EXE1"),
            ("a.txt", "A1"),
            ("b.txt", "B1"),
            ("c.txt", "C1"),
            ("d/config.ini", "CFG1"),
            ("e/old.txt", "E1"),
            ("m.txt", "M1"),
            ("n.txt", "N1"),
        ],
    )
}

fn v2() -> Ver {
    Ver::from_bytes(
        "1.1",
        &[
            ("app.exe", "EXE2"),
            ("a.txt", "A1"),
            ("b.txt", "B2"),
            ("d/config.ini", "CFG1"),
            ("f/new.txt", "F2"),
            ("g.txt", "G2"),
            ("n.txt", "N2"),
        ],
    )
}

/// 裝 v1，再模擬使用者動過：改了 config.ini、m.txt，把 n.txt 剛好改成新版的內容，自己放了兩個檔案。
fn setup(root: &Path) {
    reset(root);
    let ctx = Ctx::new(root);
    install(&ctx, &v1(), false).unwrap();
    put(&ctx, "d/config.ini", "CFG-user");
    put(&ctx, "m.txt", "M-user");
    put(&ctx, "n.txt", "N2");
    put(&ctx, "notes.txt", "mine");
    put(&ctx, "d/user.dat", "mine2");
}

fn check(name: &str, ok: bool, detail: &str, fails: &mut u32) {
    if ok {
        println!("  ✓ {name}");
    } else {
        *fails += 1;
        println!("  ✗ {name}\n{detail}");
    }
}

fn expect(pairs: &[(&str, &str)]) -> Snap {
    let mut m: Snap = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    m.insert("#install".into(), "dir".into());
    m
}

fn scenarios(root: &Path, fails: &mut u32) {
    let ctx = Ctx::new(root);

    println!("情境 1：升級 1.0 → 1.1");
    setup(root);
    let rep = install(&ctx, &v2(), false).unwrap();
    let want = expect(&[
        ("app.exe", "EXE2"),
        ("a.txt", "A1"),
        ("b.txt", "B2"),
        ("d/", "dir"),
        ("d/config.ini", "CFG1"),
        ("d/config (1.0).ini", "CFG-user"),
        ("d/user.dat", "mine2"),
        ("f/", "dir"),
        ("f/new.txt", "F2"),
        ("g.txt", "G2"),
        ("m.txt", "M-user"),
        ("n.txt", "N2"),
        ("notes.txt", "mine"),
    ]);
    let got = snapshot(root);
    check("裝完的樣子", got == want, &show_diff(&want, &got), fails);
    println!(
        "    新寫 {}、取代 {}、跳過 {}、移除 {}；改過留在原處 {:?}；改過留在旁邊 {:?}",
        rep.written, rep.replaced, rep.skipped, rep.removed, rep.kept_modified, rep.kept_beside
    );
    let (kept, kd) = uninstall(&ctx).unwrap();
    let want_u = expect(&[
        ("d/", "dir"),
        ("d/config (1.0).ini", "CFG-user"),
        ("d/user.dat", "mine2"),
        ("m.txt", "M-user"),
        ("notes.txt", "mine"),
    ]);
    let got = snapshot(root);
    check(
        "解除安裝後只剩使用者的",
        got == want_u,
        &show_diff(&want_u, &got),
        fails,
    );
    println!("    回報留下：檔案 {kept:?}、資料夾 {kd:?}");

    println!("情境 2：同版重新安裝（修復）：刪掉 g.txt、b.txt 壞掉");
    setup(root);
    install(&ctx, &v2(), false).unwrap();
    fs::remove_file(ctx.p("g.txt")).unwrap();
    put(&ctx, "b.txt", "B2-broken");
    let rep = install(&ctx, &v2(), false).unwrap();
    let got = snapshot(root);
    check(
        "g.txt、b.txt 補回來",
        got.get("g.txt").map(String::as_str) == Some("G2")
            && got.get("b.txt").map(String::as_str) == Some("B2"),
        &format!("{got:?}"),
        fails,
    );
    println!(
        "    新寫 {}、取代 {}、跳過 {}；壞掉的那份留在旁邊 {:?}（分不出是壞掉還是使用者改的）",
        rep.written, rep.replaced, rep.skipped, rep.kept_beside
    );
    let (_, _) = uninstall(&ctx).unwrap();
    let got = snapshot(root);
    let leftover_ok = got.keys().all(|k| {
        [
            "#install",
            "d/",
            "d/config (1.0).ini",
            "d/user.dat",
            "m.txt",
            "notes.txt",
            "b (1.1).txt",
        ]
        .contains(&k.as_str())
    });
    check(
        "解除安裝後只剩使用者的和留在旁邊的",
        leftover_ok,
        &format!("{got:?}"),
        fails,
    );

    println!("情境 3：降版 1.1 → 1.0，再升回 1.1，再拆");
    setup(root);
    install(&ctx, &v2(), false).unwrap();
    let rep = install(&ctx, &v1(), false).unwrap();
    let got = snapshot(root);
    check(
        "降版後是 1.0 的內容（使用者改過的 m.txt 被蓋掉、留在旁邊）",
        got.get("app.exe").map(String::as_str) == Some("EXE1")
            && got.get("c.txt").map(String::as_str) == Some("C1")
            && got.get("e/old.txt").map(String::as_str) == Some("E1")
            && got.get("m.txt").map(String::as_str) == Some("M1")
            && got.get("m (1.1).txt").map(String::as_str) == Some("M-user")
            && !got.contains_key("g.txt")
            && !got.contains_key("f/"),
        &format!("{got:?}"),
        fails,
    );
    println!(
        "    新寫 {}、取代 {}、跳過 {}、移除 {}；改過留在原處 {:?}、旁邊 {:?}",
        rep.written, rep.replaced, rep.skipped, rep.removed, rep.kept_modified, rep.kept_beside
    );
    install(&ctx, &v2(), false).unwrap();
    uninstall(&ctx).unwrap();
    let got = snapshot(root);
    let dew_left: Vec<_> = got
        .iter()
        .filter(|(_, v)| ["EXE1", "EXE2", "A1", "B1", "B2", "C1", "CFG1", "E1", "M1", "N1", "N2", "F2", "G2"].contains(&v.as_str()))
        .collect();
    check(
        "拆完沒有 Dew 裝的檔案",
        dew_left.is_empty(),
        &format!("{dew_left:?}"),
        fails,
    );

    println!("情境 4：留在旁邊的名字");
    reset(root);
    fs::create_dir_all(&ctx.inst).unwrap();
    put(&ctx, "x/config (1.0).ini", "");
    for (path, ver) in [
        ("x/config.ini", "1.0"),
        ("README", "1.0"),
        (".env", "1.0"),
        ("lib.tar.gz", "1.0"),
        ("a.txt", "2.0/beta:1"),
    ] {
        println!("    {path}（{ver}）→ {}", keep_name(&ctx, path, ver));
    }
}

// ---------- 每一步都當一次 ----------

fn child(root: &Path, mode: &str, crash_at: u64) -> i32 {
    let exe = std::env::current_exe().unwrap();
    Command::new(exe)
        .args(["child", &root.to_string_lossy(), mode, &crash_at.to_string()])
        .status()
        .unwrap()
        .code()
        .unwrap_or(-1)
}

fn crash_matrix(root: &Path, fails: &mut u32) {
    let ctx = Ctx::new(root);
    // 參考答案
    setup(root);
    let before = snapshot(root);
    let s0 = steps();
    install(&ctx, &v2(), false).unwrap();
    let total = steps() - s0;
    let after = snapshot(root);
    // commit 是第幾步：再跑一次，看日誌什麼時候出現 commit 的那一步最早
    let mut commit_at = 0;
    for k in 1..=total {
        setup(root);
        assert_eq!(child(root, "upgrade", k), CRASH_CODE);
        if read_journal(&ctx.journal).iter().any(|r| r.id != "r1" && r.committed) {
            commit_at = k;
            break;
        }
    }
    println!("升級一共 {total} 步，第 {commit_at} 步寫下完成");

    let mut single_ok = 0;
    let mut double_runs = 0;
    let mut double_ok = 0;
    for k in 1..=total {
        setup(root);
        let code = child(root, "upgrade", k);
        if code != CRASH_CODE {
            *fails += 1;
            println!("  ✗ 第 {k} 步沒當（結束代碼 {code}）");
            continue;
        }
        let want = if k >= commit_at { &after } else { &before };
        // 收拾一次
        recover(&ctx).unwrap();
        let got = snapshot(root);
        if &got == want {
            single_ok += 1;
        } else {
            *fails += 1;
            println!("  ✗ 第 {k} 步當掉、收拾後不對：\n{}", show_diff(want, &got));
        }

        // 收拾到一半又當：每一步都試
        let mut j = 1;
        loop {
            setup(root);
            child(root, "upgrade", k);
            let code = child(root, "recover", j);
            if code != CRASH_CODE {
                break; // 收拾的步數比 j 少，這個 k 試完了
            }
            double_runs += 1;
            recover(&ctx).unwrap();
            let got = snapshot(root);
            if &got == want {
                double_ok += 1;
            } else {
                *fails += 1;
                println!(
                    "  ✗ 第 {k} 步當、收拾第 {j} 步又當，再收拾後不對：\n{}",
                    show_diff(want, &got)
                );
            }
            j += 1;
        }
    }
    println!("  單次當掉：{single_ok}／{total} 對");
    println!("  收拾到一半又當：{double_ok}／{double_runs} 對");
}

// ---------- 連升很多版 ----------

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn many(root: &Path, n_versions: u32, fails: &mut u32) {
    let ctx = Ctx::new(root);
    reset(root);
    let mut rng = Lcg(12);
    let pool = 24u64;
    let mut era = vec![0u32; pool as usize];
    // 使用者寫過、應該要留在某處的內容
    let mut must_keep: BTreeSet<String> = BTreeSet::new();
    let mut user_n = 0;
    for v in 1..=n_versions {
        let mut list = Vec::new();
        for i in 0..pool {
            if rng.below(10) < 7 {
                if rng.below(4) == 0 {
                    era[i as usize] = v;
                }
                let dir = ["", "bin/", "res/", "res/img/"][(i % 4) as usize];
                list.push((format!("{dir}f{i}.dat"), format!("f{i}-g{}", era[i as usize])));
            }
        }
        let refs: Vec<(&str, &str)> = list.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let ver = Ver::from_bytes(&format!("{v}.0"), &refs);
        install(&ctx, &ver, false).unwrap();
        // 使用者動一下
        for _ in 0..rng.below(3) {
            user_n += 1;
            let content = format!("user{user_n}");
            if rng.below(2) == 0 {
                // 改一個 Dew 的檔案
                let (p, _) = &list[rng.below(list.len() as u64) as usize];
                if let Ok(old) = fs::read_to_string(ctx.p(p))
                    && old.starts_with("user")
                {
                    must_keep.remove(&old);
                }
                put(&ctx, p, &content);
            } else {
                put(&ctx, &format!("u/mine{user_n}.txt"), &content);
            }
            must_keep.insert(content);
        }
    }
    let jlen = fs::metadata(&ctx.journal).unwrap().len();
    let (kept, _) = uninstall(&ctx).unwrap();
    let got = snapshot(root);
    let files: Vec<(&String, &String)> = got
        .iter()
        .filter(|(k, v)| !k.ends_with('/') && !k.starts_with('#') && v.as_str() != "dir")
        .collect();
    let dew_left: Vec<_> = files.iter().filter(|(_, v)| !v.starts_with("user")).collect();
    let present: BTreeSet<String> = files.iter().map(|(_, v)| v.to_string()).collect();
    let lost: Vec<_> = must_keep.difference(&present).collect();
    let empty_dirs: Vec<_> = got
        .keys()
        .filter(|k| k.ends_with('/'))
        .filter(|k| fs::read_dir(ctx.p(k.trim_end_matches('/'))).unwrap().next().is_none())
        .collect();
    println!(
        "連升 {n_versions} 版：日誌 {jlen} bytes，拆完留下 {} 個檔案（回報 {} 個改過的）",
        files.len(),
        kept.len()
    );
    check("拆完沒有 Dew 裝的檔案", dew_left.is_empty(), &format!("{dew_left:?}"), fails);
    check("使用者寫的東西都還在", lost.is_empty(), &format!("{lost:?}"), fails);
    check("沒有留下空資料夾", empty_dirs.is_empty(), &format!("{empty_dirs:?}"), fails);
}

// ---------- 量時間 ----------

fn list_dir(src: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    fn walk(base: &Path, d: &Path, out: &mut Vec<(String, PathBuf)>) {
        for e in fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                out.push((rel, p));
            }
        }
    }
    walk(src, src, &mut out);
    out.sort();
    out
}

fn bench(src: &Path, root: &Path, rounds: u32) {
    let files = list_dir(src);
    let mut v1 = Ver {
        name: "1.0".into(),
        files: BTreeMap::new(),
    };
    for (rel, p) in &files {
        let m = file_meta(p).unwrap();
        v1.files.insert(rel.clone(), (Src::File(p.clone(), Vec::new()), m.0, m.1));
    }
    // 1.1：平均挑 5 個檔案改掉（後面接 1 byte）
    let mut v2 = v1.clone();
    v2.name = "1.1".into();
    let step_n = (files.len() / 5).max(1);
    let mut changed_bytes = 0;
    for (rel, p) in files.iter().step_by(step_n).take(5) {
        let mut d = fs::read(p).unwrap();
        d.push(b'x');
        changed_bytes += d.len() as u64;
        let m = meta(&d);
        v2.files.insert(rel.clone(), (Src::Bytes(d), m.0, m.1));
    }
    let total: u64 = v1.files.values().map(|f| f.1).sum();
    println!(
        "資料夾：{} 個檔案、{:.1} MB；1.1 改了 5 個（{:.1} MB）",
        files.len(),
        total as f64 / 1e6,
        changed_bytes as f64 / 1e6
    );
    let ctx = Ctx::new(root);
    println!("| 回合 | 裝 1.0 | 升 1.1（只寫有變的） | 其中比對 | 升 1.1（全部重寫） | 拆 |");
    println!("|---|---|---|---|---|---|");
    for r in 1..=rounds {
        reset(root);
        let a = install(&ctx, &v1, false).unwrap();
        let b = install(&ctx, &v2, false).unwrap();
        let t = Instant::now();
        uninstall(&ctx).unwrap();
        let u = t.elapsed();
        reset(root);
        install(&ctx, &v1, false).unwrap();
        let c = install(&ctx, &v2, true).unwrap();
        println!(
            "| {r} | {:.2} 秒 | {:.2} 秒（寫 {:.1} MB、跳過 {}） | {:.2} 秒 | {:.2} 秒（寫 {:.1} MB） | {:.2} 秒 |",
            a.t_total.as_secs_f64(),
            b.t_total.as_secs_f64(),
            b.bytes_written as f64 / 1e6,
            b.skipped,
            b.t_scan.as_secs_f64(),
            c.t_total.as_secs_f64(),
            c.bytes_written as f64 / 1e6,
            u.as_secs_f64()
        );
    }
    reset(root);
}

// ---------- 程式開著時改名 ----------

fn inuse(root: &Path) {
    reset(root);
    let exe = root.join("app.exe");
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    fs::copy(Path::new(&sys).join(r"System32\PING.EXE"), &exe).unwrap();
    let mut ch = Command::new(&exe)
        .args(["-n", "30", "127.0.0.1"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let backup = root.join("app.exe.bak");
    let r1 = fs::rename(&exe, &backup);
    println!("開著的 exe 改名搬走：{:?}", r1.as_ref().map(|_| "成功"));
    let r2 = fs::write(&exe, b"new");
    println!("原位置寫新的：{:?}", r2.as_ref().map(|_| "成功"));
    let r3 = fs::remove_file(&backup);
    println!("刪掉搬走的那份（程式還開著）：{:?}", r3.as_ref().map(|_| "成功"));
    let _ = ch.kill();
    let _ = ch.wait();
    std::thread::sleep(Duration::from_millis(300));
    let r4 = fs::remove_file(&backup);
    println!("程式關掉後再刪：{:?}", r4.as_ref().map(|_| "成功"));
    reset(root);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("");
    match cmd {
        "selftest" => {
            let root = PathBuf::from(&args[2]);
            let mut fails = 0;
            scenarios(&root, &mut fails);
            println!();
            crash_matrix(&root, &mut fails);
            println!();
            many(&root, 50, &mut fails);
            reset(&root);
            println!("\n失敗 {fails} 項");
            exit(if fails == 0 { 0 } else { 1 });
        }
        "child" => {
            let root = PathBuf::from(&args[2]);
            let ctx = Ctx::new(&root);
            CRASH_AT.store(args[4].parse().unwrap(), Ordering::SeqCst);
            match args[3].as_str() {
                "upgrade" => {
                    install(&ctx, &v2(), false).unwrap();
                }
                "recover" => {
                    recover(&ctx).unwrap();
                }
                _ => unreachable!(),
            }
            exit(0);
        }
        "bench" => bench(
            Path::new(&args[2]),
            Path::new(&args[3]),
            args.get(4).map_or(3, |s| s.parse().unwrap()),
        ),
        "inuse" => inuse(Path::new(&args[2])),
        _ => {
            eprintln!("用法：upgrade12 selftest <根> | bench <來源資料夾> <根> [回合] | inuse <根>");
            exit(2);
        }
    }
}
