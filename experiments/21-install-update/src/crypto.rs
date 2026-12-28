use windows::Win32::Foundation::{NTSTATUS, STATUS_SUCCESS};
use windows::Win32::Security::Cryptography::*;

pub fn sha256(data: &[u8]) -> String {
    raw_sha256(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn raw_sha256(data: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    // SAFETY: 輸入和輸出都是有效的切片。
    let s = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) };
    assert_eq!(s, STATUS_SUCCESS);
    out
}

/// 公鑰是 X 和 Y 各 32 個位元組，簽章是 r 和 s 各 32 個位元組，都是大端序。
pub fn verify(public: &[u8; 64], data: &[u8], sig: &[u8]) -> Result<(), NTSTATUS> {
    let mut blob = Vec::with_capacity(72);
    blob.extend_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob.extend_from_slice(&32u32.to_le_bytes());
    blob.extend_from_slice(public);
    let mut key = BCRYPT_KEY_HANDLE::default();
    // SAFETY: 所有緩衝區在呼叫期間有效，金鑰在結束前釋放。
    unsafe {
        let s = BCryptImportKeyPair(
            BCRYPT_ECDSA_P256_ALG_HANDLE,
            None,
            BCRYPT_ECCPUBLIC_BLOB,
            &mut key,
            &blob,
            0,
        );
        if s != STATUS_SUCCESS {
            return Err(s);
        }
        let s = BCryptVerifySignature(key, None, &raw_sha256(data), sig, BCRYPT_FLAGS(0));
        let _ = BCryptDestroyKey(key);
        if s == STATUS_SUCCESS { Ok(()) } else { Err(s) }
    }
}

pub fn unbase64(text: &str) -> Vec<u8> {
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0);
    for c in text.bytes().filter(|c| *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => panic!("不是 Base64"),
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}
