use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::read::parse;
use super::*;
use crate::env::testing::TestEnv;

fn begin_info(dir: &Path) -> RunBegin {
    RunBegin {
        scope: RunScope::User,
        app_id: "0123456789abcdef0123456789abcdef".into(),
        app_version: "1.0.0".into(),
        install_dir: dir.to_path_buf(),
        install_dir_created: true,
    }
}

/// 每一種 op 各一個。
fn every_op(dir: &Path) -> Vec<Op> {
    vec![
        Op::CreateDir {
            path: dir.join("bin"),
        },
        Op::CreateFile {
            path: dir.join("bin").join("中文.exe"),
            size: 1234,
            crc32: 0x1a2b_3c4d,
        },
        Op::RegCreateKey {
            root: RegRoot::Hkcu,
            key: r"Software\DewTest\x\Uninstall\App".into(),
        },
        Op::RegSetValue {
            root: RegRoot::Hkcu,
            key: r"Software\DewTest\x\Uninstall\App".into(),
            name: "DisplayName".into(),
            prev: None,
        },
        Op::RegSetValue {
            root: RegRoot::Hkcu,
            key: r"Software\DewTest\x\Uninstall\App".into(),
            name: String::new(),
            prev: Some(RegValue {
                kind: 1,
                data: vec![0, 1, 2, 250, 255],
            }),
        },
        Op::CreateShortcut {
            path: dir.join("StartMenu").join("App.lnk"),
        },
    ]
}

struct Fixture {
    _t: TestEnv,
    dir: PathBuf,
    path: PathBuf,
}

fn fixture() -> Fixture {
    let t = TestEnv::new();
    let dir = t.root.join("install");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(FILE_NAME);
    Fixture { _t: t, dir, path }
}

#[test]
fn 來回_每種_op() {
    let f = fixture();
    let ops = every_op(&f.dir);
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    let id = w.run_id().to_string();
    w.record(&ops[..2]).unwrap();
    w.record(&ops[2..]).unwrap();
    w.commit().unwrap();

    let runs = read(&f.path).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].id, id);
    assert_eq!(runs[0].begin, begin_info(&f.dir));
    assert_eq!(runs[0].ops, ops);
    assert!(runs[0].committed);

    // 每行都是 \n 結尾的 JSON，欄位齊全
    let text = fs::read_to_string(&f.path).unwrap();
    assert!(text.ends_with('\n'));
    for (i, l) in text.lines().enumerate() {
        let v: serde_json::Value = serde_json::from_str(l).unwrap();
        assert_eq!(v["schema"], 1);
        assert_eq!(v["seq"], i as u64);
        assert!(v["at"].as_u64().unwrap() > 0);
    }
}

#[test]
fn 兩個_run_一個沒_commit() {
    let f = fixture();
    let ops = every_op(&f.dir);
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops[..1]).unwrap();
    w.commit().unwrap();
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops[1..3]).unwrap();
    drop(w);

    let runs = read(&f.path).unwrap();
    assert_eq!(runs.len(), 2);
    assert_ne!(runs[0].id, runs[1].id);
    assert!(runs[0].committed);
    assert_eq!(runs[0].ops, ops[..1]);
    assert!(!runs[1].committed);
    assert_eq!(runs[1].ops, ops[1..3]);
}

#[test]
fn 沒有_commit_就_drop() {
    let f = fixture();
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&every_op(&f.dir)).unwrap();
    drop(w);
    let runs = read(&f.path).unwrap();
    assert!(!runs[0].committed);
    assert_eq!(runs[0].ops.len(), every_op(&f.dir).len());
}

/// 寫一份正常日誌，回傳內容。
fn good_journal(f: &Fixture) -> Vec<u8> {
    let ops = every_op(&f.dir);
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops).unwrap();
    w.commit().unwrap();
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops[..3]).unwrap();
    drop(w);
    fs::read(&f.path).unwrap()
}

/// `got` 必須是 `full` 的前綴：run 數不多、每個 run 的 ops 是前綴、committed 不會無中生有。
fn assert_prefix(got: &[Run], full: &[Run]) {
    assert!(got.len() <= full.len());
    for (g, a) in got.iter().zip(full) {
        assert_eq!(g.id, a.id);
        assert_eq!(g.begin, a.begin);
        assert!(g.ops.len() <= a.ops.len());
        assert_eq!(g.ops[..], a.ops[..g.ops.len()]);
        if g.committed {
            assert!(a.committed);
            assert_eq!(g.ops.len(), a.ops.len());
        }
    }
}

#[test]
fn 從每一個_byte_截斷() {
    let f = fixture();
    let bytes = good_journal(&f);
    let (full, _) = parse(&bytes).unwrap();
    let line_ends: Vec<usize> = bytes
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i + 1)
        .collect();
    for len in 0..=bytes.len() {
        let (runs, valid) = parse(&bytes[..len]).unwrap();
        assert_prefix(&runs, &full);
        // 有效長度就是截斷點之前最後一個完整行的結尾
        let expect = line_ends
            .iter()
            .copied()
            .filter(|&e| e <= len)
            .max()
            .unwrap_or(0);
        assert_eq!(valid, expect, "截在 {len}");
        let lines: usize = runs
            .iter()
            .map(|r| r.ops.len() + 1 + usize::from(r.committed))
            .sum();
        assert_eq!(lines, line_ends.iter().filter(|&&e| e <= len).count());
    }
}

#[test]
fn 截斷之後接著寫() {
    let f = fixture();
    let bytes = good_journal(&f);
    // 截在最後一行中間
    let cut = bytes.len() - 5;
    fs::write(&f.path, &bytes[..cut]).unwrap();
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&every_op(&f.dir)[..1]).unwrap();
    w.commit().unwrap();
    let runs = read(&f.path).unwrap();
    assert_eq!(runs.len(), 3);
    assert!(runs[2].committed);
}

#[test]
fn 最後一行有換行但不是_json_也丟掉() {
    let f = fixture();
    let mut bytes = good_journal(&f);
    let (full, _) = parse(&bytes).unwrap();
    bytes.extend_from_slice(b"\0\0\0{garbage\n");
    let (runs, valid) = parse(&bytes).unwrap();
    assert_eq!(runs, full);
    assert_eq!(valid, bytes.len() - b"\0\0\0{garbage\n".len());
}

fn lines_of(bytes: &[u8]) -> Vec<String> {
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

fn join(lines: &[String]) -> Vec<u8> {
    let mut s = lines.join("\n");
    s.push('\n');
    s.into_bytes()
}

fn edit_line(bytes: &[u8], idx: usize, f: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let mut lines = lines_of(bytes);
    let mut v: serde_json::Value = serde_json::from_str(&lines[idx]).unwrap();
    f(&mut v);
    lines[idx] = serde_json::to_string(&v).unwrap();
    join(&lines)
}

fn assert_corrupt(bytes: &[u8], line: usize) {
    match parse(bytes) {
        Err(JournalError::Corrupt { line: l, .. }) => assert_eq!(l, line),
        other => panic!("應該是第 {line} 行壞掉，結果 {other:?}"),
    }
}

#[test]
fn 中間行壞掉() {
    let f = fixture();
    let bytes = good_journal(&f);
    let mut lines = lines_of(&bytes);
    lines[2] = "{not json".into();
    assert_corrupt(&join(&lines), 3);
    lines[2] = String::new();
    assert_corrupt(&join(&lines), 3);
}

#[test]
fn seq_跳號() {
    let f = fixture();
    let bytes = good_journal(&f);
    let x = edit_line(&bytes, 3, |v| v["seq"] = 7.into());
    assert_corrupt(&x, 4);
    // 最後一行 seq 不對也一樣是錯誤（它是合法 JSON，不適用規則 1）
    let n = lines_of(&bytes).len();
    let x = edit_line(&bytes, n - 1, |v| v["seq"] = 99.into());
    assert_corrupt(&x, n);
}

#[test]
fn run_begin_位置不對() {
    let f = fixture();
    let bytes = good_journal(&f);
    // 第一行不是 run_begin
    let lines = lines_of(&bytes);
    assert_corrupt(&join(&lines[1..]), 1);
    // run 中間又出現同一個 run 的 run_begin
    let mut l = lines.clone();
    l.insert(3, lines[0].clone());
    assert_corrupt(&join(&l), 4);
}

#[test]
fn commit_之後還有同一個_run() {
    let f = fixture();
    let bytes = good_journal(&f);
    let lines = lines_of(&bytes);
    let commit_at = lines.iter().position(|l| l.contains("run_commit")).unwrap();
    let mut l = lines[..=commit_at].to_vec();
    let extra = edit_line(&join(&lines), 1, |v| {
        v["seq"] = (commit_at as u64 + 1).into()
    });
    l.push(lines_of(&extra)[1].clone());
    l.push(lines[0].clone()); // 讓上一行不是最後一行
    assert_corrupt(&join(&l), commit_at + 2);
}

#[test]
fn 不認得的_op() {
    let f = fixture();
    let bytes = good_journal(&f);
    let x = edit_line(&bytes, 1, |v| v["op"] = "delete_everything".into());
    assert!(matches!(
        parse(&x),
        Err(JournalError::UnknownOp { line: 2, .. })
    ));
}

#[test]
fn schema_太新() {
    let f = fixture();
    let bytes = good_journal(&f);
    let x = edit_line(&bytes, 1, |v| v["schema"] = 2.into());
    assert!(matches!(
        parse(&x),
        Err(JournalError::SchemaTooNew { line: 2, schema: 2 })
    ));
}

#[test]
fn 欄位不合規則() {
    let f = fixture();
    let bytes = good_journal(&f);
    assert_corrupt(
        &edit_line(&bytes, 1, |v| v["path"] = "relative\\dir".into()),
        2,
    );
    assert_corrupt(&edit_line(&bytes, 0, |v| v["install_dir"] = "x".into()), 1);
    assert_corrupt(&edit_line(&bytes, 3, |v| v["key"] = "\\Software".into()), 4);
    assert_corrupt(&edit_line(&bytes, 2, |v| v["crc32"] = 5.into()), 3);
    assert_corrupt(&edit_line(&bytes, 1, |v| v["run"] = "ABC".into()), 2);
    assert_corrupt(&edit_line(&bytes, 1, |v| v["at"] = (-1).into()), 2);
    assert_corrupt(&edit_line(&bytes, 1, |v| v["schema"] = 0.into()), 2);
    assert_corrupt(
        &edit_line(&bytes, 4, |v| v["prev"]["data"] = "AA=A".into()),
        5,
    );
}

#[test]
fn 中間壞掉的日誌不能接著寫() {
    let f = fixture();
    let bytes = good_journal(&f);
    let mut lines = lines_of(&bytes);
    lines[2] = "{broken".into();
    fs::write(&f.path, join(&lines)).unwrap();
    assert!(JournalWriter::begin(&f.path, begin_info(&f.dir)).is_err());
    // 檔案沒被動到
    assert_eq!(fs::read(&f.path).unwrap(), join(&lines));
}

#[test]
fn 寫入時也檢查欄位() {
    let f = fixture();
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    assert!(w.record(&[Op::CreateDir { path: "rel".into() }]).is_err());
    // 失敗的那批沒寫進去，seq 也沒亂
    w.record(&every_op(&f.dir)[..1]).unwrap();
    w.commit().unwrap();
    let runs = read(&f.path).unwrap();
    assert_eq!(runs[0].ops.len(), 1);

    let mut bad = begin_info(&f.dir);
    bad.install_dir = "rel".into();
    assert!(JournalWriter::begin(&f.path, bad).is_err());
}

#[test]
fn 別人不能同時寫() {
    let f = fixture();
    let w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    assert!(fs::OpenOptions::new().append(true).open(&f.path).is_err());
    // 讀可以
    assert!(read(&f.path).is_ok());
    drop(w);
    let mut other = fs::OpenOptions::new().append(true).open(&f.path).unwrap();
    other.write_all(b"").unwrap();
}

#[test]
fn 太大的日誌() {
    let f = fixture();
    let file = fs::File::create(&f.path).unwrap();
    file.set_len(MAX_JOURNAL_LEN + 1).unwrap();
    drop(file);
    assert!(matches!(read(&f.path), Err(JournalError::TooLarge(_))));
}

#[test]
fn base64_來回和嚴格解碼() {
    for n in 0..20 {
        let data: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
        assert_eq!(b64::decode(&b64::encode(&data)).unwrap(), data);
    }
    assert_eq!(b64::encode(b"Man"), "TWFu");
    assert_eq!(b64::encode(b"Ma"), "TWE=");
    for bad in ["A", "AA=A", "A===", "TWF=", "TW==TWFu", "TWE?", "TWE"] {
        assert!(b64::decode(bad).is_none(), "{bad:?}");
    }
}
