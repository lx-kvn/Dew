//! 讀 exe 的 PE 檔頭，找出負載在檔案裡的範圍。

/// 回傳負載的範圍 `(起點, 終點)`：
/// - 起點＝最後一個區段在檔案裡的結尾（ADR-0001）。
/// - 終點＝數位簽章的起點（有簽章時），不然就是檔案結尾。簽章接在檔案最後面，不算負載。
///
/// `head` 只需要是檔案開頭（含區段表）那一段，`file_len` 是整個檔案的長度。
/// 不是合法的 PE、或欄位指到檔案外面，回傳 `None`。
pub(crate) fn overlay_range(head: &[u8], file_len: u64) -> Option<(u64, u64)> {
    let bytes = |i: usize, n: usize| head.get(i..i.checked_add(n)?);
    let u16_at = |i: usize| Some(u16::from_le_bytes(bytes(i, 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_le_bytes(bytes(i, 4)?.try_into().ok()?));

    if bytes(0, 2)? != b"MZ" {
        return None;
    }
    let pe = usize::try_from(u32_at(0x3C)?).ok()?;
    if bytes(pe, 4)? != b"PE\0\0" {
        return None;
    }
    let coff = pe.checked_add(4)?;
    let sections = usize::from(u16_at(coff.checked_add(2)?)?);
    let opt_size = usize::from(u16_at(coff.checked_add(16)?)?);
    let opt = coff.checked_add(20)?;
    let table = opt.checked_add(opt_size)?;

    let mut start: u64 = 0;
    for i in 0..sections {
        let s = table.checked_add(i.checked_mul(40)?)?;
        let raw_size = u64::from(u32_at(s.checked_add(16)?)?);
        let raw_ptr = u64::from(u32_at(s.checked_add(20)?)?);
        if raw_size != 0 {
            start = start.max(raw_ptr + raw_size);
        }
    }
    if start == 0 || start > file_len {
        return None;
    }

    // 數位簽章（資料目錄第 4 項）。它記的是檔案位移，不在任何區段裡。
    let mut end = file_len;
    if opt_size >= 2 {
        let (count_at, dirs_at) = match u16_at(opt)? {
            0x10b => (92, 96),   // PE32
            0x20b => (108, 112), // PE32+
            _ => return None,
        };
        let has_security = opt_size >= dirs_at + 5 * 8 && u32_at(opt + count_at)? > 4;
        if has_security {
            let cert_off = u64::from(u32_at(opt + dirs_at + 4 * 8)?);
            let cert_size = u64::from(u32_at(opt + dirs_at + 4 * 8 + 4)?);
            if cert_size != 0 {
                if cert_off < start || cert_off + cert_size > file_len {
                    return None;
                }
                end = cert_off;
            }
        }
    }
    Some((start, end))
}
