//! 讀日誌，依 run 分組。
//!
//! 容錯規則只有這幾種，其他一律錯誤：
//! 1. **最後一行**沒有 `\n` 結尾、或不是合法 JSON → 當作寫到一半當掉，丟掉這一行。
//! 2. 一個 run 沒有 `run_commit` → `committed = false`（就是要回滾的那種）。
//! 3. 中間某一行壞掉、`seq` 不連續、`run_begin` 不是 run 的第一行、
//!    `run_commit` 或 `abort` 後面還有同一個 run 的行、同一個 run 兩個都有
//!    → [`JournalError::Corrupt`]。

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use serde_json::{Map, Value};

use super::{MAX_JOURNAL_LEN, Op, RunBegin, SCHEMA};

/// 一次執行（一次安裝）的全部紀錄。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub begin: RunBegin,
    /// 依寫入順序。還原時倒著做。
    pub ops: Vec<Op>,
    /// 有沒有 `run_commit`。
    pub committed: bool,
    /// 有沒有 `abort`：這段已經回滾完了（ADR-0013 第 3 點）。跟 `committed` 不會同時是 `true`。
    pub aborted: bool,
}

#[derive(Debug)]
pub enum JournalError {
    Io(io::Error),
    /// 檔案超過大小上限。
    TooLarge(u64),
    /// 第 `line` 行（從 1 開始）壞掉或不合規則。
    Corrupt {
        line: usize,
        reason: String,
    },
    /// 第 `line` 行的 `schema` 比這支程式新。
    SchemaTooNew {
        line: usize,
        schema: u64,
    },
    /// 第 `line` 行的 `op` 不認得。
    UnknownOp {
        line: usize,
        op: String,
    },
}

impl fmt::Display for JournalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "讀日誌失敗：{e}"),
            Self::TooLarge(n) => write!(f, "日誌太大（{n} bytes）"),
            Self::Corrupt { line, reason } => write!(f, "日誌第 {line} 行壞掉：{reason}"),
            Self::SchemaTooNew { line, schema } => {
                write!(f, "日誌第 {line} 行的格式版本 {schema} 比這支程式新")
            }
            Self::UnknownOp { line, op } => write!(f, "日誌第 {line} 行有不認得的動作 {op:?}"),
        }
    }
}

impl std::error::Error for JournalError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for JournalError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// 讀整份日誌，依 run 分組、保持原本順序。
pub fn read(path: &Path) -> Result<Vec<Run>, JournalError> {
    let bytes = read_limited(path)?;
    Ok(parse(&bytes)?.0)
}

pub(crate) fn read_limited(path: &Path) -> Result<Vec<u8>, JournalError> {
    let f = File::open(path)?;
    let len = f.metadata()?.len();
    if len > MAX_JOURNAL_LEN {
        return Err(JournalError::TooLarge(len));
    }
    // 讀的過程中檔案變大也不會超過上限
    let mut bytes = Vec::with_capacity(len as usize);
    f.take(MAX_JOURNAL_LEN + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_JOURNAL_LEN {
        return Err(JournalError::TooLarge(bytes.len() as u64));
    }
    Ok(bytes)
}

/// 一行解出來的東西。
enum Body {
    Begin(RunBegin),
    Action(Op),
    Commit,
    Abort,
}

struct Line {
    run: String,
    seq: u64,
    body: Body,
}

/// 解析整份日誌。另外回傳「有效內容」的長度：丟掉的最後一行不算在內，
/// 寫入端接著寫之前要截掉它。
pub(crate) fn parse(bytes: &[u8]) -> Result<(Vec<Run>, usize), JournalError> {
    let mut runs: Vec<Run> = Vec::new();
    let mut valid_len = 0;
    let mut start = 0;
    let mut line_no = 0;
    while start < bytes.len() {
        line_no += 1;
        let (text, end, has_newline) = match bytes[start..].iter().position(|&b| b == b'\n') {
            Some(i) => (&bytes[start..start + i], start + i + 1, true),
            None => (&bytes[start..], bytes.len(), false),
        };
        let is_last = end == bytes.len();
        let corrupt = |reason: &str| JournalError::Corrupt {
            line: line_no,
            reason: reason.to_string(),
        };

        // 規則 1：最後一行寫到一半
        if !has_newline {
            break;
        }
        let value: Value = match serde_json::from_slice(text) {
            Ok(v) => v,
            Err(_) if is_last => break,
            Err(e) => return Err(corrupt(&format!("不是合法的 JSON：{e}"))),
        };
        let line = interpret(value, line_no)?;
        apply(&mut runs, line).map_err(corrupt)?;

        valid_len = end;
        start = end;
    }
    Ok((runs, valid_len))
}

/// 把一行 JSON 轉成 [`Line`]。
fn interpret(value: Value, line_no: usize) -> Result<Line, JournalError> {
    let corrupt = |reason: String| JournalError::Corrupt {
        line: line_no,
        reason,
    };
    let Value::Object(map) = value else {
        return Err(corrupt("不是 JSON 物件".into()));
    };
    let uint = |map: &Map<String, Value>, k: &str| {
        map.get(k)
            .and_then(Value::as_u64)
            .ok_or_else(|| corrupt(format!("缺少 {k} 或不是非負整數")))
    };

    let schema = uint(&map, "schema")?;
    if schema > SCHEMA {
        return Err(JournalError::SchemaTooNew {
            line: line_no,
            schema,
        });
    }
    if schema == 0 {
        return Err(corrupt("schema 是 0".into()));
    }
    let seq = uint(&map, "seq")?;
    uint(&map, "at")?;
    let run = match map.get("run").and_then(Value::as_str) {
        Some(r) if r.len() == 32 && r.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) => {
            r.to_string()
        }
        _ => return Err(corrupt("run 要是 32 個小寫十六進位字元".into())),
    };
    let op = map
        .get("op")
        .and_then(Value::as_str)
        .ok_or_else(|| corrupt("缺少 op".into()))?
        .to_string();

    let bad_fields = |e: serde_json::Error| corrupt(format!("{op} 的欄位不對：{e}"));
    let body = match op.as_str() {
        "run_begin" => {
            let b: RunBegin = serde_json::from_value(Value::Object(map)).map_err(bad_fields)?;
            b.check().map_err(|r| corrupt(r.into()))?;
            Body::Begin(b)
        }
        "run_commit" => Body::Commit,
        "abort" => Body::Abort,
        "create_dir" | "create_file" | "reg_create_key" | "reg_set_value" | "create_shortcut"
        | "replace_file" | "remove_file" => {
            let o: Op = serde_json::from_value(Value::Object(map)).map_err(bad_fields)?;
            o.check().map_err(|r| corrupt(r.into()))?;
            Body::Action(o)
        }
        _ => return Err(JournalError::UnknownOp { line: line_no, op }),
    };
    Ok(Line { run, seq, body })
}

/// 把一行放進對應的 run，檢查順序規則。
fn apply(runs: &mut Vec<Run>, line: Line) -> Result<(), &'static str> {
    if let Body::Begin(begin) = line.body {
        if line.seq != 0 {
            return Err("run_begin 的 seq 不是 0");
        }
        if runs.iter().any(|r| r.id == line.run) {
            return Err("同一個 run 出現兩次 run_begin");
        }
        runs.push(Run {
            id: line.run,
            begin,
            ops: Vec::new(),
            committed: false,
            aborted: false,
        });
        return Ok(());
    }

    let Some(cur) = runs.last_mut() else {
        return Err("第一行不是 run_begin");
    };
    if cur.id != line.run {
        return Err("run 跟目前這一輪不同，又不是 run_begin");
    }
    if cur.committed {
        return Err("run_commit 後面還有同一個 run 的行");
    }
    if cur.aborted {
        return Err("abort 後面還有同一個 run 的行");
    }
    // seq：run_begin 是 0，之後每行加 1
    if line.seq != cur.ops.len() as u64 + 1 {
        return Err("seq 不連續");
    }
    match line.body {
        Body::Action(op) => cur.ops.push(op),
        Body::Commit => cur.committed = true,
        Body::Abort => cur.aborted = true,
        Body::Begin(_) => return Err("run_begin 不是 run 的第一行"),
    }
    Ok(())
}
