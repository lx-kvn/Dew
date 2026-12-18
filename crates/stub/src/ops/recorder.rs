//! 先記再做的入口（ADR-0002）：每一項先通過允許的根檢查，整批都通過才寫進日誌。
//!
//! 正式程式裡要記日誌項目，一律透過 [`Recorder::record`]，不直接呼叫 `JournalWriter::record`。

use std::fmt;
use std::io;

use crate::journal::{JournalWriter, Op};
use crate::roots::{AllowedRoots, Reject};

/// 寫日誌項目的唯一入口。
pub struct Recorder<'j, 'r> {
    journal: &'j mut JournalWriter,
    roots: &'r AllowedRoots,
}

impl<'j, 'r> Recorder<'j, 'r> {
    pub fn new(journal: &'j mut JournalWriter, roots: &'r AllowedRoots) -> Self {
        Recorder { journal, roots }
    }

    /// 這一段的識別碼（`JournalWriter::run_id`）。
    pub fn run_id(&self) -> &str {
        self.journal.run_id()
    }

    /// 先逐項呼叫 `roots.check_op(op, run_id)`。任何一項被拒，整批都不寫，回傳
    /// `RecordError::Refused`。全部通過才呼叫 `JournalWriter::record`，它失敗時回傳
    /// `RecordError::Journal`。空的批次直接回傳 `Ok(())`，不檢查也不寫。
    pub fn record(&mut self, batch: &[Op]) -> Result<(), RecordError> {
        if batch.is_empty() {
            return Ok(());
        }
        let run_id = self.journal.run_id().to_string();
        for op in batch {
            self.roots
                .check_op(op, &run_id)
                .map_err(RecordError::Refused)?;
        }
        self.journal.record(batch).map_err(RecordError::Journal)
    }
}

#[derive(Debug)]
pub enum RecordError {
    /// 有一項沒有通過允許的根檢查。日誌沒有被寫入任何東西。
    Refused(Reject),
    /// 寫日誌失敗。
    Journal(io::Error),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(r) => write!(f, "動作沒有通過允許的根檢查：{r}"),
            Self::Journal(e) => write!(f, "記日誌失敗：{e}"),
        }
    }
}

impl std::error::Error for RecordError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Refused(_) => None,
            Self::Journal(e) => Some(e),
        }
    }
}

impl From<RecordError> for io::Error {
    fn from(e: RecordError) -> Self {
        match e {
            RecordError::Refused(r) => io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("動作沒有通過允許的根檢查：{r}"),
            ),
            RecordError::Journal(e) => e,
        }
    }
}

#[cfg(test)]
mod tests;
