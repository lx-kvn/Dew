//! 寫日誌：先記再做。

use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

use super::read::{parse, read_limited};
use super::{Op, RunBegin, SCHEMA};

/// 寫一個 run。用法：[`begin`](Self::begin) → 每批動作先 [`record`](Self::record) 再做 → [`commit`](Self::commit)
/// （失敗的話還原完再 [`abort`](Self::abort)）。
///
/// 沒有 commit 就 drop，這個 run 讀回來就是 `committed = false`（要回滾的那種）。
pub struct JournalWriter {
    file: File,
    run: String,
    next_seq: u64,
    /// 寫到一半失敗過：檔案尾端狀態不明，不能再接著寫。
    broken: bool,
    /// 測試用：第 N 次（從 0 數）`record` 直接失敗，什麼都不寫。
    #[cfg(test)]
    pub(crate) fail_record_at: Option<usize>,
    /// 測試用：到目前為止 `record` 被呼叫了幾次（空批次不算）。
    #[cfg(test)]
    pub(crate) record_calls: usize,
}

impl JournalWriter {
    /// 開新的 run：檔案不存在就建，存在就接在後面。寫入 `run_begin` 並確定寫進硬碟。
    ///
    /// 檔案已經存在時先整份讀過：中間壞掉就失敗（不往壞掉的日誌後面接）；
    /// 最後一行寫到一半就先截掉，讀的規則本來就會丟掉它。
    pub fn begin(path: &Path, info: RunBegin) -> io::Result<JournalWriter> {
        Self::open(path, info, false)
    }

    /// 接在一份已經裝好的日誌後面開新的一段（升級、重新安裝、降版，ADR-0013 第 2 點）。
    ///
    /// 比 [`begin`](Self::begin) 嚴格，不符合下列任何一項就失敗，而且不會改動日誌：
    /// 1. 日誌檔案必須已經存在。
    /// 2. 最後一行必須是完整的一行。寫到一半的最後一行代表上一段的收尾沒有寫完，
    ///    這時不截掉它、也不往後接，由呼叫的人先照未完成標記處理。
    /// 3. 跳過已經回滾完（`abort`）的段之後，至少剩一段，而且每一段都已經 `run_commit`。
    pub fn append_run(path: &Path, info: RunBegin) -> io::Result<JournalWriter> {
        Self::open(path, info, true)
    }

    fn open(path: &Path, info: RunBegin, strict: bool) -> io::Result<JournalWriter> {
        info.check().map_err(invalid)?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(!strict)
            .truncate(false)
            .share_mode(FILE_SHARE_READ.0)
            .open(path)?;
        let len = file.metadata()?.len();
        if len > 0 {
            let bytes =
                read_limited(path).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            let (runs, valid_len) =
                parse(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            if strict {
                if valid_len as u64 != len {
                    return Err(invalid("日誌最後一行寫到一半，不能接著寫"));
                }
                let mut live = runs.iter().filter(|r| !r.aborted).peekable();
                if live.peek().is_none() || !live.all(|r| r.committed) {
                    return Err(invalid("日誌裡有還沒完成的一段，不能接著寫"));
                }
            }
            if valid_len as u64 != len {
                file.set_len(valid_len as u64)?;
            }
        } else if strict {
            return Err(invalid("日誌是空的，沒有裝好的安裝可以接"));
        }
        file.seek(SeekFrom::End(0))?;

        let mut w = JournalWriter {
            file,
            run: random_run_id()?,
            next_seq: 0,
            broken: false,
            #[cfg(test)]
            fail_record_at: None,
            #[cfg(test)]
            record_calls: 0,
        };
        let line = w.line(serde_json::to_value(&info).map_err(invalid)?, "run_begin")?;
        w.write_durable(line.as_bytes())?;
        Ok(w)
    }

    /// 這個 run 的識別碼。
    pub fn run_id(&self) -> &str {
        &self.run
    }

    /// 先記：把一批項目寫進去，確定寫進硬碟（`FlushFileBuffers`）才回傳。
    /// 呼叫的人要在這個函式成功回傳之後，才能去做那些動作。
    ///
    /// 一次寫整批（一次寫入加一次 flush）。批次多大由呼叫的人決定。
    pub fn record(&mut self, batch: &[Op]) -> io::Result<()> {
        if batch.is_empty() {
            return Ok(());
        }
        #[cfg(test)]
        {
            let n = self.record_calls;
            self.record_calls += 1;
            if self.fail_record_at == Some(n) {
                return Err(io::Error::other("測試用的故意失敗：記日誌"));
            }
        }
        let mut buf = String::new();
        let seq_before = self.next_seq;
        for op in batch {
            if let Err(why) = op.check() {
                self.next_seq = seq_before;
                return Err(invalid(why));
            }
            let value = serde_json::to_value(op).map_err(invalid)?;
            let name = op.name();
            match self.line(value, name) {
                Ok(l) => buf.push_str(&l),
                Err(e) => {
                    self.next_seq = seq_before;
                    return Err(e);
                }
            }
        }
        self.write_durable(buf.as_bytes())
    }

    /// 寫入 `run_commit` 並確定寫進硬碟。
    pub fn commit(mut self) -> io::Result<()> {
        let line = self.line(Value::Object(Map::new()), "run_commit")?;
        self.write_durable(line.as_bytes())
    }

    /// 這段回滾完了：寫入 `abort` 並確定寫進硬碟（ADR-0013 第 3 點）。
    /// 呼叫的人要在**還原全部做完之後**才寫，寫了之後讀日誌就跳過這一段。
    pub fn abort(mut self) -> io::Result<()> {
        let line = self.line(Value::Object(Map::new()), "abort")?;
        self.write_durable(line.as_bytes())
    }

    /// 組出一行（含 `\n`），並把 seq 往前推。
    fn line(&mut self, body: Value, op: &str) -> io::Result<String> {
        let s = make_line(body, op, &self.run, self.next_seq)?;
        self.next_seq += 1;
        Ok(s)
    }

    fn write_durable(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.broken {
            return Err(io::Error::other("日誌之前寫入失敗過，不能再接著寫"));
        }
        let r = self
            .file
            .write_all(bytes)
            .and_then(|()| self.file.sync_data());
        if r.is_err() {
            self.broken = true;
        }
        r
    }
}

/// 寫的那支程式已經不在了（例如當掉後由下一支安裝檔收拾）時，在日誌最後一段補一行 `abort`。
///
/// 最後一段必須就是 `run`，而且還沒 `run_commit`、還沒 `abort`，不然不寫、回錯誤。
/// 最後一行寫到一半就先截掉（讀的規則本來就會丟掉它）。呼叫的人要在還原全部做完之後才呼叫。
pub fn write_abort(path: &Path, run: &str) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(path)?;
    let bytes = read_limited(path).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let (runs, valid_len) =
        parse(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let last = runs
        .last()
        .ok_or_else(|| invalid("日誌裡沒有任何一段，不能寫 abort"))?;
    if last.id != run {
        return Err(invalid("日誌最後一段不是要 abort 的那一段"));
    }
    if last.committed {
        return Err(invalid("這一段已經完成了，不能 abort"));
    }
    if last.aborted {
        return Err(invalid("這一段已經 abort 過了"));
    }
    let seq = last.ops.len() as u64 + 1;
    let line = make_line(Value::Object(Map::new()), "abort", run, seq)?;
    if valid_len != bytes.len() {
        file.set_len(valid_len as u64)?;
    }
    file.seek(SeekFrom::End(0))?;
    file.write_all(line.as_bytes())?;
    file.sync_data()
}

/// 組出一行（含 `\n`）。
fn make_line(body: Value, op: &str, run: &str, seq: u64) -> io::Result<String> {
    let Value::Object(mut map) = body else {
        return Err(invalid("內部錯誤：項目不是 JSON 物件"));
    };
    map.insert("op".into(), op.into());
    map.insert("schema".into(), SCHEMA.into());
    map.insert("run".into(), run.into());
    map.insert("seq".into(), seq.into());
    map.insert("at".into(), now_ms().into());
    let mut s = serde_json::to_string(&Value::Object(map)).map_err(invalid)?;
    s.push('\n');
    Ok(s)
}

fn invalid(e: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, e.to_string())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 32 個十六進位字元的 run 識別碼。
fn random_run_id() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    // SAFETY: 緩衝區是我們自己的 16 bytes；用系統預設亂數器，不需要演算法控制代碼。
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(io::Error::from)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
