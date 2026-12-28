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
        parents_created: 0,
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
        Op::ReplaceFile {
            path: dir.join("bin").join("中文.exe"),
            backup: dir.join(".dew-x").join("1"),
            size: 99,
            crc32: 0x0000_00ff,
        },
        Op::RemoveFile {
            path: dir.join("old.dll"),
            backup: dir.join(".dew-x").join("2"),
        },
        Op::AddPathEntry {
            dir: dir.join("bin"),
            created_value: true,
        },
        Op::RemovePathEntry {
            dir: dir.join("old"),
            index: 3,
        },
        Op::CreateDesktopShortcut {
            name: "中文.lnk".into(),
            target: dir.join("bin").join("中文.exe"),
        },
        Op::RemoveDesktopShortcut {
            name: "Old.lnk".into(),
            target: dir.join("bin").join("old.exe"),
        },
        Op::AddFileType {
            ext: "foo".into(),
            name: "中文檔案".into(),
            exe: dir.join("bin").join("中文.exe"),
            created_ext: true,
            created_list: false,
        },
        Op::RemoveFileType {
            ext: "bar".into(),
            name: "Bar".into(),
            exe: dir.join("bin").join("old.exe"),
            listed: true,
        },
        Op::AddAppCommand {
            exe: dir.join("bin").join("中文.exe"),
        },
        Op::RemoveAppCommand {
            exe: dir.join("bin").join("old.exe"),
        },
        Op::AddSupportedType {
            ext: "c++".into(),
            exe: dir.join("bin").join("中文.exe"),
        },
        Op::RemoveSupportedType {
            ext: "a-b_c".into(),
            exe: dir.join("bin").join("old.exe"),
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
        // 跟 commit 那行同一個 seq（= ops 數 + 1），「seq 不連續」才不會先擋下來
        v["seq"] = (commit_at as u64).into()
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

#[test]
fn 取代和移除檔案的欄位() {
    let f = fixture();
    let bytes = good_journal(&f);
    // 第 8、9 行（從 0 數 7、8）是 replace_file、remove_file
    let lines = lines_of(&bytes);
    let v: serde_json::Value = serde_json::from_str(&lines[7]).unwrap();
    assert_eq!(v["op"], "replace_file");
    assert_eq!(v["crc32"], "000000ff");
    assert_eq!(v["size"], 99);
    assert!(v["backup"].as_str().unwrap().ends_with(r".dew-x\1"));
    let v: serde_json::Value = serde_json::from_str(&lines[8]).unwrap();
    assert_eq!(v["op"], "remove_file");
    assert!(v.get("size").is_none());

    assert_corrupt(&edit_line(&bytes, 7, |v| v["backup"] = "rel".into()), 8);
    assert_corrupt(&edit_line(&bytes, 8, |v| v["path"] = "rel".into()), 9);
    assert_corrupt(
        &edit_line(&bytes, 8, |v| v["backup"] = v["path"].clone()),
        9,
    );
    assert_corrupt(
        &edit_line(&bytes, 7, |v| {
            v.as_object_mut().unwrap().remove("backup");
        }),
        8,
    );
    assert_corrupt(
        &edit_line(&bytes, 8, |v| {
            v.as_object_mut().unwrap().remove("backup");
        }),
        9,
    );
}

#[test]
fn 寫入時也檢查取代的欄位() {
    let f = fixture();
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    let p = f.dir.join("a");
    assert!(
        w.record(&[Op::RemoveFile {
            path: p.clone(),
            backup: p.clone(),
        }])
        .is_err()
    );
    assert!(
        w.record(&[Op::ReplaceFile {
            path: p,
            backup: "rel".into(),
            size: 0,
            crc32: 0,
        }])
        .is_err()
    );
}

#[test]
fn abort_結尾() {
    let f = fixture();
    let ops = every_op(&f.dir);
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops[..2]).unwrap();
    w.commit().unwrap();
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops[2..4]).unwrap();
    w.abort().unwrap();

    let runs = read(&f.path).unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs[0].committed && !runs[0].aborted);
    assert!(!runs[1].committed && runs[1].aborted);
    assert_eq!(runs[1].ops, ops[2..4]);

    // abort 過的段之後還能接新的一段
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops[4..5]).unwrap();
    w.commit().unwrap();
    let runs = read(&f.path).unwrap();
    assert_eq!(runs.len(), 3);
    assert!(runs[2].committed);
}

#[test]
fn 程式不在了才補_abort() {
    let f = fixture();
    let ops = every_op(&f.dir);
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops[..2]).unwrap();
    w.commit().unwrap();
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    let id = w.run_id().to_string();
    w.record(&ops[2..4]).unwrap();
    drop(w); // 當掉

    // 最後一行寫到一半：補 abort 時先截掉
    let mut file = fs::OpenOptions::new().append(true).open(&f.path).unwrap();
    file.write_all(b"{\"schema\":1,\"run\":").unwrap();
    drop(file);

    assert!(
        write_abort(&f.path, &"0".repeat(32)).is_err(),
        "不是最後一段"
    );
    write_abort(&f.path, &id).unwrap();
    let runs = read(&f.path).unwrap();
    assert!(runs[1].aborted);
    assert_eq!(runs[1].ops, ops[2..4]);
    assert!(!fs::read_to_string(&f.path).unwrap().contains("\"run\":{"));

    assert!(write_abort(&f.path, &id).is_err(), "abort 過了不能再 abort");
    let committed_id = runs[0].id.clone();
    assert!(write_abort(&f.path, &committed_id).is_err());
}

#[test]
fn 已經完成的段不能_abort() {
    let f = fixture();
    let w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    let id = w.run_id().to_string();
    w.commit().unwrap();
    assert!(write_abort(&f.path, &id).is_err());
    assert!(read(&f.path).unwrap()[0].committed);
}

#[test]
fn abort_的規則() {
    let f = fixture();
    let ops = every_op(&f.dir);
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops[..2]).unwrap();
    w.abort().unwrap();
    let bytes = fs::read(&f.path).unwrap();
    let lines = lines_of(&bytes);
    assert_eq!(lines.len(), 4);
    assert!(lines[3].contains("\"abort\""));

    // 下面補的行 seq 都用 3（跟 abort 那行一樣，等於 ops 數 + 1），這樣「seq 不連續」不會先擋下來，
    // 測到的是 abort／commit 本身的規則。
    // abort 後面還有同一個 run 的行
    let mut l = lines.clone();
    l.push(lines_of(&edit_line(&bytes, 1, |v| v["seq"] = 3.into()))[1].clone());
    l.push(lines[0].clone()); // 讓上一行不是最後一行
    assert_corrupt(&join(&l), 5);

    // abort 之後又 commit
    let mut l = lines.clone();
    l.push(
        lines_of(&edit_line(&bytes, 3, |v| {
            v["seq"] = 3.into();
            v["op"] = "run_commit".into();
        }))[3]
            .clone(),
    );
    l.push(lines[0].clone());
    assert_corrupt(&join(&l), 5);

    // commit 之後又 abort
    let mut l = lines.clone();
    l[3] = lines_of(&edit_line(&bytes, 3, |v| v["op"] = "run_commit".into()))[3].clone();
    l.push(lines_of(&edit_line(&bytes, 3, |v| v["seq"] = 3.into()))[3].clone());
    l.push(lines[0].clone());
    assert_corrupt(&join(&l), 5);

    // abort 寫到一半（最後一行）：照舊丟掉，這段還是「沒完成」
    let cut = bytes.len() - 5;
    let (runs, _) = parse(&bytes[..cut]).unwrap();
    assert!(!runs[0].aborted && !runs[0].committed);
}

#[test]
fn 找最後一段完成的和跳過退掉的() {
    let f = fixture();
    let ops = every_op(&f.dir);
    let mut ids = Vec::new();
    // 完成、退掉、完成、退掉、沒完成
    for (i, end) in ["commit", "abort", "commit", "abort", "none"]
        .into_iter()
        .enumerate()
    {
        let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
        ids.push(w.run_id().to_string());
        w.record(&ops[i..=i]).unwrap();
        match end {
            "commit" => w.commit().unwrap(),
            "abort" => w.abort().unwrap(),
            _ => drop(w),
        }
    }
    let runs = read(&f.path).unwrap();
    assert_eq!(last_committed(&runs).unwrap().id, ids[2]);
    let live: Vec<&str> = live_runs(&runs).map(|r| r.id.as_str()).collect();
    assert_eq!(live, [&ids[0], &ids[2], &ids[4]]);

    assert!(last_committed(&[]).is_none());
    assert!(last_committed(&runs[1..2]).is_none());
    assert_eq!(live_runs(&[]).count(), 0);
}

#[test]
fn 舊版寫的日誌照樣讀得懂() {
    // M1～M3 的空殼寫的樣子：只有建立類的項目、沒有 abort
    let run = "0123456789abcdef0123456789abcdef";
    let text = format!(
        concat!(
            "{{\"schema\":1,\"run\":\"{r}\",\"seq\":0,\"at\":1,\"op\":\"run_begin\",",
            "\"scope\":\"user\",\"app_id\":\"{r}\",\"app_version\":\"1.0\",",
            "\"install_dir\":\"C:\\\\x\\\\App\",\"install_dir_created\":true}}\n",
            "{{\"schema\":1,\"run\":\"{r}\",\"seq\":1,\"at\":1,\"op\":\"create_file\",",
            "\"path\":\"C:\\\\x\\\\App\\\\a.exe\",\"size\":3,\"crc32\":\"0000abcd\"}}\n",
            "{{\"schema\":1,\"run\":\"{r}\",\"seq\":2,\"at\":1,\"op\":\"run_commit\"}}\n",
        ),
        r = run
    );
    let (runs, _) = parse(text.as_bytes()).unwrap();
    assert_eq!(runs.len(), 1);
    assert!(runs[0].committed && !runs[0].aborted);
    assert_eq!(runs[0].ops.len(), 1);
    // 沒有 `parents_created` 的日誌讀成 0。
    assert_eq!(runs[0].begin.parents_created, 0);
}

// ---- 任務單 058：接在已經裝好的日誌後面 ----

#[test]
fn append_run_接在裝好的日誌後面_前面一個_byte_都沒變() {
    let f = fixture();
    let ops = every_op(&f.dir);
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops[..2]).unwrap();
    w.commit().unwrap();
    let before = fs::read(&f.path).unwrap();

    let mut w = JournalWriter::append_run(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops[2..3]).unwrap();
    w.commit().unwrap();
    let after = fs::read(&f.path).unwrap();
    assert!(after.starts_with(&before), "只能往後加");
    let runs = read(&f.path).unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs[0].committed && runs[1].committed);
    assert_eq!(runs[1].ops, ops[2..3]);
}

#[test]
fn append_run_跳過回滾完的段() {
    let f = fixture();
    let w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.commit().unwrap();
    JournalWriter::append_run(&f.path, begin_info(&f.dir))
        .unwrap()
        .abort()
        .unwrap();
    // 最後一段是 abort，前面那段是 commit：還是可以接。
    JournalWriter::append_run(&f.path, begin_info(&f.dir))
        .unwrap()
        .commit()
        .unwrap();
    let runs = read(&f.path).unwrap();
    assert_eq!(runs.len(), 3);
    assert!(runs[1].aborted && runs[2].committed);
}

#[test]
fn append_run_不能接的情況_日誌不會被動到() {
    // 檔案不存在：不會建出一份新的。
    let f = fixture();
    assert!(JournalWriter::append_run(&f.path, begin_info(&f.dir)).is_err());
    assert!(!f.path.exists());

    // 空檔案。
    fs::write(&f.path, b"").unwrap();
    assert!(JournalWriter::append_run(&f.path, begin_info(&f.dir)).is_err());
    assert_eq!(fs::read(&f.path).unwrap(), b"");

    // 最後一段沒完成。
    let f = fixture();
    let w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    drop(w);
    let before = fs::read(&f.path).unwrap();
    assert!(JournalWriter::append_run(&f.path, begin_info(&f.dir)).is_err());
    assert_eq!(fs::read(&f.path).unwrap(), before);

    // 只剩回滾完的段（沒有任何裝好的）。
    let f = fixture();
    JournalWriter::begin(&f.path, begin_info(&f.dir))
        .unwrap()
        .abort()
        .unwrap();
    let before = fs::read(&f.path).unwrap();
    assert!(JournalWriter::append_run(&f.path, begin_info(&f.dir)).is_err());
    assert_eq!(fs::read(&f.path).unwrap(), before);

    // 前面有沒完成的段，後面雖然 commit 了也不接。
    let f = fixture();
    let w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    drop(w);
    JournalWriter::begin(&f.path, begin_info(&f.dir))
        .unwrap()
        .commit()
        .unwrap();
    let before = fs::read(&f.path).unwrap();
    assert!(JournalWriter::append_run(&f.path, begin_info(&f.dir)).is_err());
    assert_eq!(fs::read(&f.path).unwrap(), before);
}

#[test]
fn append_run_最後一行寫到一半_不接也不截() {
    let f = fixture();
    JournalWriter::begin(&f.path, begin_info(&f.dir))
        .unwrap()
        .commit()
        .unwrap();
    let mut file = fs::OpenOptions::new().append(true).open(&f.path).unwrap();
    file.write_all(b"{\"schema\":1,\"run\":").unwrap();
    drop(file);
    let before = fs::read(&f.path).unwrap();
    assert!(JournalWriter::append_run(&f.path, begin_info(&f.dir)).is_err());
    assert_eq!(fs::read(&f.path).unwrap(), before, "不能偷偷截掉");
}

#[test]
fn append_run_中間壞掉不能接() {
    let f = fixture();
    let ops = every_op(&f.dir);
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops[..2]).unwrap();
    w.commit().unwrap();
    let bytes = fs::read(&f.path).unwrap();
    let mut lines = lines_of(&bytes);
    lines[1] = "{broken".into();
    fs::write(&f.path, join(&lines)).unwrap();
    assert!(JournalWriter::append_run(&f.path, begin_info(&f.dir)).is_err());
    assert_eq!(fs::read(&f.path).unwrap(), join(&lines));
}

/// 依序寫出幾段日誌（每一段的結尾由 `ends` 決定：`commit`、`abort` 或 `none`），再讀回來。
fn runs_ending(ends: &[&str]) -> Vec<Run> {
    let f = fixture();
    let ops = every_op(&f.dir);
    for (i, end) in ends.iter().enumerate() {
        let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
        w.record(&ops[i..=i]).unwrap();
        match *end {
            "commit" => w.commit().unwrap(),
            "abort" => w.abort().unwrap(),
            _ => drop(w),
        }
    }
    read(&f.path).unwrap()
}

#[test]
fn 已完成_一段_commit() {
    assert!(is_finished(&runs_ending(&["commit"])));
}

#[test]
fn 已完成_回滾完的段不算() {
    assert!(is_finished(&runs_ending(&["commit", "abort"])));
}

#[test]
fn 未完成_最後一段沒_commit() {
    assert!(!is_finished(&runs_ending(&["commit", "none"])));
}

#[test]
fn 未完成_全部都回滾完() {
    assert!(!is_finished(&runs_ending(&["abort"])));
}

#[test]
fn 未完成_空的() {
    assert!(!is_finished(&[]));
}

#[test]
fn 名稱清單_涵蓋每一種() {
    let dir = Path::new(if cfg!(windows) { r"C:\x" } else { "/x" });
    let mut seen: Vec<&str> = Vec::new();
    for op in every_op(dir) {
        assert!(Op::NAMES.contains(&op.name()), "{}", op.name());
        if !seen.contains(&op.name()) {
            seen.push(op.name());
        }
    }
    assert_eq!(seen.len(), 17);
    let mut a = seen.clone();
    let mut b = Op::NAMES.to_vec();
    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b);
}

#[test]
fn 名稱清單_與日誌裡寫的一樣() {
    let dir = Path::new(if cfg!(windows) { r"C:\x" } else { "/x" });
    for op in every_op(dir) {
        let v = serde_json::to_value(&op).unwrap();
        assert_eq!(v["op"].as_str().unwrap(), op.name());
    }
}

// 「名稱清單_讀得回來」：既有的 `來回_每種_op` 已經把 `every_op` 全部寫進日誌再讀回來比對，所以不重複。

#[test]
fn 檔案內容_每一種() {
    let dir = Path::new(if cfg!(windows) { r"C:\x" } else { "/x" });
    for op in every_op(dir) {
        let got = op.file_content();
        match &op {
            Op::CreateFile { path, size, crc32 }
            | Op::ReplaceFile {
                path, size, crc32, ..
            } => {
                assert_eq!(got, Some((path.as_path(), Some((*size, *crc32)))));
            }
            Op::RemoveFile { path, .. } => assert_eq!(got, Some((path.as_path(), None))),
            Op::CreateDir { .. }
            | Op::RegCreateKey { .. }
            | Op::RegSetValue { .. }
            | Op::CreateShortcut { .. }
            | Op::AddPathEntry { .. }
            | Op::RemovePathEntry { .. }
            | Op::CreateDesktopShortcut { .. }
            | Op::RemoveDesktopShortcut { .. }
            | Op::AddFileType { .. }
            | Op::RemoveFileType { .. }
            | Op::AddAppCommand { .. }
            | Op::RemoveAppCommand { .. }
            | Op::AddSupportedType { .. }
            | Op::RemoveSupportedType { .. } => assert_eq!(got, None),
        }
    }
}

#[test]
fn 寫入的檔案_每一種() {
    let dir = Path::new(if cfg!(windows) { r"C:\x" } else { "/x" });
    for op in every_op(dir) {
        let got = op.written();
        match &op {
            Op::CreateFile { path, size, crc32 }
            | Op::ReplaceFile {
                path, size, crc32, ..
            } => {
                assert_eq!(got, Some((path.as_path(), *size, *crc32)));
            }
            Op::RemoveFile { .. }
            | Op::CreateDir { .. }
            | Op::RegCreateKey { .. }
            | Op::RegSetValue { .. }
            | Op::CreateShortcut { .. }
            | Op::AddPathEntry { .. }
            | Op::RemovePathEntry { .. }
            | Op::CreateDesktopShortcut { .. }
            | Op::RemoveDesktopShortcut { .. }
            | Op::AddFileType { .. }
            | Op::RemoveFileType { .. }
            | Op::AddAppCommand { .. }
            | Op::RemoveAppCommand { .. }
            | Op::AddSupportedType { .. }
            | Op::RemoveSupportedType { .. } => assert_eq!(got, None),
        }
    }
}

#[test]
fn 搬走的檔案_每一種() {
    let dir = Path::new(if cfg!(windows) { r"C:\x" } else { "/x" });
    for op in every_op(dir) {
        let got = op.moved_aside();
        match &op {
            Op::ReplaceFile { path, backup, .. } | Op::RemoveFile { path, backup } => {
                assert_eq!(got, Some((path.as_path(), backup.as_path())));
            }
            Op::CreateDir { .. }
            | Op::CreateFile { .. }
            | Op::RegCreateKey { .. }
            | Op::RegSetValue { .. }
            | Op::CreateShortcut { .. }
            | Op::AddPathEntry { .. }
            | Op::RemovePathEntry { .. }
            | Op::CreateDesktopShortcut { .. }
            | Op::RemoveDesktopShortcut { .. }
            | Op::AddFileType { .. }
            | Op::RemoveFileType { .. }
            | Op::AddAppCommand { .. }
            | Op::RemoveAppCommand { .. }
            | Op::AddSupportedType { .. }
            | Op::RemoveSupportedType { .. } => assert_eq!(got, None),
        }
    }
}

#[test]
fn run_scope_machine_序列化成_machine() {
    let json = serde_json::to_string(&RunScope::Machine).unwrap();
    assert_eq!(json, "\"machine\"");
    assert_eq!(
        serde_json::from_str::<RunScope>(&json).unwrap(),
        RunScope::Machine
    );
}

#[test]
fn reg_root_hklm_序列化成_hklm() {
    let json = serde_json::to_string(&RegRoot::Hklm).unwrap();
    assert_eq!(json, "\"HKLM\"");
    assert_eq!(
        serde_json::from_str::<RegRoot>(&json).unwrap(),
        RegRoot::Hklm
    );
}

#[test]
fn 讀得懂含_machine_和_hklm_的日誌() {
    let f = fixture();
    let begin = RunBegin {
        scope: RunScope::Machine,
        ..begin_info(&f.dir)
    };
    let ops = vec![Op::RegCreateKey {
        root: RegRoot::Hklm,
        key: r"Software\DewTest\x\Uninstall\App".into(),
    }];
    let mut w = JournalWriter::begin(&f.path, begin.clone()).unwrap();
    w.record(&ops).unwrap();
    w.commit().unwrap();

    let runs = read(&f.path).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].begin, begin);
    assert_eq!(runs[0].ops, ops);
    assert!(runs[0].committed);
}

#[test]
fn path_項目寫入再讀出相同() {
    let f = fixture();
    let ops = vec![
        Op::AddPathEntry {
            dir: f.dir.join("中文 bin"),
            created_value: false,
        },
        Op::RemovePathEntry {
            dir: f.dir.clone(),
            index: u32::MAX,
        },
    ];
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&ops).unwrap();
    w.commit().unwrap();
    assert_eq!(read(&f.path).unwrap()[0].ops, ops);
}

#[test]
fn path_項目的_dir_是相對路徑時拒絕() {
    let relative = [
        Op::AddPathEntry {
            dir: PathBuf::from("bin"),
            created_value: false,
        },
        Op::RemovePathEntry {
            dir: PathBuf::from("bin"),
            index: 0,
        },
    ];
    for op in relative {
        assert!(op.check().is_err(), "{op:?}");
        let f = fixture();
        let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
        assert!(w.record(std::slice::from_ref(&op)).is_err(), "{op:?}");
        drop(w);
        assert!(read(&f.path).unwrap()[0].ops.is_empty());
    }
}

#[test]
fn path_項目的名稱排在最後() {
    assert_eq!(Op::NAMES[7..9], ["add_path_entry", "remove_path_entry"]);
    assert_eq!(
        Op::NAMES[9..11],
        ["create_desktop_shortcut", "remove_desktop_shortcut"]
    );
}

#[test]
fn 檔案關聯項目的欄位不合規則時_寫入和讀取都失敗() {
    let f = fixture();
    let exe = f.dir.join("app.exe");
    let file_type = |ext: &str, name: &str, exe: PathBuf| Op::AddFileType {
        ext: ext.into(),
        name: name.into(),
        exe,
        created_ext: true,
        created_list: true,
    };
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&[file_type("foo", &"a".repeat(512), exe.clone())])
        .unwrap();
    for ext in ["", "exe", "FOO", ".foo", r"a\b", "a b"] {
        assert!(
            w.record(&[file_type(ext, "n", exe.clone())]).is_err(),
            "{ext}"
        );
        for op in [
            Op::AddSupportedType {
                ext: ext.into(),
                exe: exe.clone(),
            },
            Op::RemoveSupportedType {
                ext: ext.into(),
                exe: exe.clone(),
            },
        ] {
            assert!(w.record(&[op]).is_err(), "{ext}");
        }
    }
    for name in [String::new(), "  ".into(), "a\nb".into(), "a".repeat(513)] {
        assert!(w.record(&[file_type("foo", &name, exe.clone())]).is_err());
    }
    for bad in [
        PathBuf::from("app.exe"),
        f.dir.join("app.dll"),
        f.dir.join("100%.exe"),
        f.dir.join("a\"b.exe"),
    ] {
        for op in [
            file_type("foo", "n", bad.clone()),
            Op::AddAppCommand { exe: bad.clone() },
            Op::RemoveAppCommand { exe: bad.clone() },
        ] {
            assert!(w.record(&[op]).is_err(), "{}", bad.display());
        }
    }
    w.commit().unwrap();

    let good = fs::read(&f.path).unwrap();
    assert!(read(&f.path).is_ok());
    for (field, value) in [
        ("ext", "exe"),
        ("ext", r"a\b"),
        ("name", ""),
        ("exe", "app.exe"),
    ] {
        let mut lines = lines_of(&good);
        let mut v: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
        v[field] = value.into();
        lines[1] = v.to_string();
        fs::write(&f.path, join(&lines)).unwrap();
        assert!(read(&f.path).is_err(), "{field} = {value}");
    }
}

#[test]
fn owned_file_types_的每一種情況() {
    let dir = Path::new(r"C:\x");
    let exe = dir.join("a.exe");
    let upper = PathBuf::from(r"C:\X\A.EXE");
    let add = |ext: &str, name: &str| Op::AddFileType {
        ext: ext.into(),
        name: name.into(),
        exe: exe.clone(),
        created_ext: true,
        created_list: true,
    };
    let remove = |ext: &str| Op::RemoveFileType {
        ext: ext.into(),
        name: "n".into(),
        exe: exe.clone(),
        listed: true,
    };
    let supported = |ext: &str, exe: &Path| Op::AddSupportedType {
        ext: ext.into(),
        exe: exe.to_path_buf(),
    };
    let unsupported = |ext: &str, exe: &Path| Op::RemoveSupportedType {
        ext: ext.into(),
        exe: exe.to_path_buf(),
    };
    let command = |exe: &Path| Op::AddAppCommand {
        exe: exe.to_path_buf(),
    };
    let uncommand = |exe: &Path| Op::RemoveAppCommand {
        exe: exe.to_path_buf(),
    };
    let run = |ops: Vec<Op>, aborted: bool| Run {
        id: "r".into(),
        begin: begin_info(dir),
        ops,
        committed: !aborted,
        aborted,
    };

    assert_eq!(owned_file_types(&[]), OwnedFileTypes::default());
    let owned = owned_file_types(&[
        run(
            vec![
                add("a", "舊"),
                add("b", "B"),
                command(&exe),
                supported("c", &exe),
                supported("d", &exe),
            ],
            false,
        ),
        run(
            vec![
                add("a", "新"),
                remove("b"),
                supported("c", &upper),
                unsupported("d", &upper),
                command(&upper),
            ],
            false,
        ),
        run(vec![add("z", "Z"), uncommand(&exe)], true),
    ]);
    assert_eq!(owned.types, [("a".into(), "新".into(), exe.clone())]);
    assert_eq!(owned.supported, [("c".into(), upper.clone())]);
    assert_eq!(owned.commands, std::slice::from_ref(&upper));

    let gone = owned_file_types(&[
        run(vec![command(&exe)], false),
        run(vec![uncommand(&upper)], false),
    ]);
    assert!(gone.commands.is_empty());
}

#[test]
fn owned_path_entry_的五種情況() {
    let dir = Path::new(r"C:\x");
    let add = |name: &str| Op::AddPathEntry {
        dir: dir.join(name),
        created_value: false,
    };
    let remove = |name: &str| Op::RemovePathEntry {
        dir: dir.join(name),
        index: 0,
    };
    let run = |ops: Vec<Op>, aborted: bool| Run {
        id: "r".into(),
        begin: begin_info(dir),
        ops,
        committed: !aborted,
        aborted,
    };

    assert_eq!(owned_path_entry(&[run(vec![], false)]), None);
    assert_eq!(
        owned_path_entry(&[run(vec![add("a")], false)]),
        Some(dir.join("a"))
    );
    assert_eq!(
        owned_path_entry(&[run(vec![add("a")], false), run(vec![remove("a")], false)]),
        None
    );
    assert_eq!(
        owned_path_entry(&[
            run(vec![add("a")], false),
            run(vec![remove("a"), add("b")], false),
        ]),
        Some(dir.join("b"))
    );
    assert_eq!(owned_path_entry(&[run(vec![add("a")], true)]), None);
}

#[test]
fn 桌面捷徑檔名的每一項規則() {
    for ok in ["a.lnk", "中文 名稱.LNK", "..x.Lnk", "a.b.lnk"] {
        assert!(desktop_name_ok(ok), "{ok:?}");
    }
    for bad in [
        "",
        ".lnk",
        "a",
        "a.lnkx",
        "a.lnk ",
        "a.lnk.",
        "..",
        r"sub\a.lnk",
        "sub/a.lnk",
        r"..\x.lnk",
        "C:a.lnk",
        "a:b.lnk",
        "a*.lnk",
        "a?.lnk",
        "a\".lnk",
        "a<.lnk",
        "a>.lnk",
        "a|.lnk",
        "a\0.lnk",
        "a\u{1f}.lnk",
    ] {
        assert!(!desktop_name_ok(bad), "{bad:?}");
    }
    // 上限以 UTF-16 單位計算。
    assert!(desktop_name_ok(&format!("{}.lnk", "a".repeat(251))));
    assert!(!desktop_name_ok(&format!("{}.lnk", "a".repeat(252))));
    assert!(!desktop_name_ok(&format!(
        "{}.lnk",
        "\u{1F600}".repeat(126)
    )));
}

#[test]
fn 桌面捷徑項目的欄位不合規則時_寫入和讀取都失敗() {
    let f = fixture();
    let target = f.dir.join("app.exe");
    let mut w = JournalWriter::begin(&f.path, begin_info(&f.dir)).unwrap();
    w.record(&[Op::CreateDesktopShortcut {
        name: "App.lnk".into(),
        target: target.clone(),
    }])
    .unwrap();
    for op in [
        Op::CreateDesktopShortcut {
            name: r"..\x.lnk".into(),
            target: target.clone(),
        },
        Op::RemoveDesktopShortcut {
            name: "App.lnk".into(),
            target: PathBuf::from("app.exe"),
        },
    ] {
        assert!(w.record(&[op]).is_err());
    }
    w.commit().unwrap();

    let good = fs::read(&f.path).unwrap();
    for (field, value) in [
        ("name", r"sub\x.lnk"),
        ("name", r"..\x.lnk"),
        ("target", "app.exe"),
    ] {
        let mut lines = lines_of(&good);
        let mut v: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
        v[field] = value.into();
        lines[1] = v.to_string();
        fs::write(&f.path, join(&lines)).unwrap();
        assert!(read(&f.path).is_err(), "{field} = {value}");
    }
}

#[test]
fn owned_desktop_shortcut_的每一種情況() {
    let dir = Path::new(r"C:\x");
    let create = |name: &str| Op::CreateDesktopShortcut {
        name: name.into(),
        target: dir.join("a.exe"),
    };
    let remove = |name: &str| Op::RemoveDesktopShortcut {
        name: name.into(),
        target: dir.join("a.exe"),
    };
    let run = |ops: Vec<Op>, aborted: bool| Run {
        id: "r".into(),
        begin: begin_info(dir),
        ops,
        committed: !aborted,
        aborted,
    };
    let owned = |name: &str| Some((name.to_string(), dir.join("a.exe")));

    assert_eq!(owned_desktop_shortcut(&[run(vec![], false)]), None);
    assert_eq!(
        owned_desktop_shortcut(&[run(vec![create("a.lnk")], false)]),
        owned("a.lnk")
    );
    assert_eq!(
        owned_desktop_shortcut(&[
            run(vec![create("a.lnk")], false),
            run(vec![remove("a.lnk")], false),
        ]),
        None
    );
    assert_eq!(
        owned_desktop_shortcut(&[
            run(vec![create("a.lnk")], false),
            run(vec![remove("a.lnk"), create("b.lnk")], false),
        ]),
        owned("b.lnk")
    );
    assert_eq!(
        owned_desktop_shortcut(&[
            run(vec![create("a.lnk")], false),
            run(vec![create("b.lnk")], false),
        ]),
        owned("b.lnk")
    );
    assert_eq!(
        owned_desktop_shortcut(&[run(vec![create("a.lnk")], true)]),
        None
    );
}

#[test]
fn parents_created_是_0_時不寫入_其他值可以讀回() {
    for parents_created in [0, 2] {
        let f = fixture();
        let begin = RunBegin {
            parents_created,
            ..begin_info(&f.dir)
        };
        let w = JournalWriter::begin(&f.path, begin).unwrap();
        w.commit().unwrap();
        let text = std::fs::read_to_string(&f.path).unwrap();
        assert_eq!(text.contains("parents_created"), parents_created != 0);
        assert_eq!(
            read(&f.path).unwrap()[0].begin.parents_created,
            parents_created
        );
    }
}
