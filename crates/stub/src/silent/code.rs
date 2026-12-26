//! 無訊息模式的結束代碼（ADR-0019 第 3 節）。數值發布之後不能改變。

/// 結束代碼。呼叫的人應該把不認得的非零代碼視為失敗。
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// 已完成。解除安裝時保留使用者修改過的檔案，也算完成。
    Done = 0,
    /// 失敗，所有變更都已還原。
    Failed = 1,
    /// 參數錯誤，或程式無法啟動。
    BadArgs = 2,
    /// 需要系統管理員權限。
    NeedsAdmin = 10,
    /// App 正在執行，或檔案正在使用中。
    InUse = 11,
    /// 已安裝的版本比較新。
    NewerInstalled = 12,
    /// 安裝資料夾已被使用。
    FolderTaken = 13,
    /// 不能使用 `/dir` 指定的位置。
    BadDir = 14,
    /// 安裝範圍不符。原因包括打包的人鎖定了另一種範圍、App 已經以另一種範圍安裝，
    /// 以及兩種範圍都已經安裝。
    WrongScope = 15,
    /// 已經安裝，但是無法辨識安裝紀錄。
    UnknownInstall = 16,
    /// 失敗，而且還有變更沒有還原，或解除安裝沒有完成。再執行一次會接著處理。
    Incomplete = 20,
}

impl Code {
    pub fn value(self) -> u8 {
        self as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 全部的數值() {
        let all = [
            (Code::Done, 0),
            (Code::Failed, 1),
            (Code::BadArgs, 2),
            (Code::NeedsAdmin, 10),
            (Code::InUse, 11),
            (Code::NewerInstalled, 12),
            (Code::FolderTaken, 13),
            (Code::BadDir, 14),
            (Code::WrongScope, 15),
            (Code::UnknownInstall, 16),
            (Code::Incomplete, 20),
        ];
        for (code, value) in all {
            assert_eq!(code.value(), value, "{code:?}");
        }
    }
}
