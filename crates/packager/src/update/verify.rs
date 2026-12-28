//! 驗證更新用的簽章、`update.json` 和安裝檔。

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use payload::version::{VersionOrder, compare};
use serde_json::Value;
use windows::Win32::Foundation::STATUS_SUCCESS;
use windows::Win32::Security::Cryptography::*;
use windows::core::PCWSTR;

use super::version_of;

/// 產品的可讀 ID。這個值和 `packaging/dew.dew.json` 的 `readable_id` 相同。
pub(super) const PRODUCT_ID: &str = "io.github.lx-kvn.dew";
const MAX_MANIFEST: usize = 4096;
const MAX_SIGNATURE: usize = 256;
const MAX_SIZE: u64 = 64 * 1024 * 1024;
const CHUNK: usize = 64 * 1024;

/// 一把可以簽署更新的公鑰。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey {
    /// 公鑰的 SHA-256 的前 8 個位元組，以小寫十六進位表示。
    id: String,
    /// X 和 Y 各 32 個位元組。
    point: [u8; 64],
}

/// 驗證通過的更新。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    pub file: String,
    pub size: u64,
    pub sha256: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifyError {
    /// 簽章檔的格式不正確、金鑰不在清單裡，或簽章不符合。
    Signature,
    /// 簽章正確，但是內容的格式、產品或檔名不符合。
    Manifest,
    /// 版本和預期的不同，或沒有比目前的版本新。
    Version,
    /// 安裝檔的大小或 SHA-256 不符合。
    File,
    /// 讀取檔案或呼叫 Windows 的加密功能失敗。
    Io,
}

/// 內嵌的公鑰。清單的內容不正確時傳回空的清單。
pub fn keys() -> Vec<PublicKey> {
    parse_keys(include_str!(concat!(env!("OUT_DIR"), "/update-keys.txt"))).unwrap_or_default()
}

/// 依照順序驗證 `update.json`。`expected` 是發布標籤中的版本，不含 `v`。
pub fn manifest(
    keys: &[PublicKey],
    json: &[u8],
    sig: &[u8],
    expected: &str,
    current: &str,
) -> Result<Update, VerifyError> {
    if json.len() > MAX_MANIFEST {
        return Err(VerifyError::Manifest);
    }
    if sig.len() > MAX_SIGNATURE {
        return Err(VerifyError::Signature);
    }
    let (id, signature) = parse_signature(sig).ok_or(VerifyError::Signature)?;
    let key = keys
        .iter()
        .find(|key| key.id == id)
        .ok_or(VerifyError::Signature)?;
    if !verify_signature(&key.point, json, &signature)? {
        return Err(VerifyError::Signature);
    }
    parse_manifest(json, expected, current)
}

/// 從檔案的開頭讀到結尾，確認大小和 SHA-256。
pub fn setup(update: &Update, file: &mut File) -> Result<(), VerifyError> {
    file.seek(SeekFrom::Start(0)).map_err(|_| VerifyError::Io)?;
    let mut hash = Sha256::new()?;
    let mut buf = [0u8; CHUNK];
    let mut total: u64 = 0;
    loop {
        let n = match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(VerifyError::Io),
        };
        total = total.checked_add(n as u64).ok_or(VerifyError::File)?;
        if total > update.size {
            return Err(VerifyError::File);
        }
        hash.update(&buf[..n])?;
    }
    let digest = hash.finish()?;
    if total != update.size || digest != update.sha256 {
        return Err(VerifyError::File);
    }
    Ok(())
}

/// 讀取公鑰清單。任何一行不符合時傳回 `None`。
pub(super) fn parse_keys(text: &str) -> Option<Vec<PublicKey>> {
    let mut keys = Vec::new();
    let (mut has_main, mut has_backup) = (false, false);
    for raw in text.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split(' ').collect();
        if fields.len() != 3 || fields.iter().any(|field| field.is_empty()) {
            return None;
        }
        let (usage, id, public) = (fields[0], fields[1], fields[2]);
        match usage {
            "main" => {
                if has_main {
                    return None;
                }
                has_main = true;
            }
            "backup" => {
                if has_backup {
                    return None;
                }
                has_backup = true;
            }
            _ => return None,
        }
        if id.len() != 16 || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        let decoded = base64_decode(public.as_bytes())?;
        let point: [u8; 64] = decoded.try_into().ok()?;
        let digest = match sha256(&point) {
            Ok(digest) => digest,
            Err(_) => return None,
        };
        let actual = hex_string(&digest[..8]);
        if actual != id {
            return None;
        }
        if keys.iter().any(|key: &PublicKey| key.point == point) {
            return None;
        }
        keys.push(PublicKey {
            id: id.to_string(),
            point,
        });
    }
    Some(keys)
}

/// 解析簽章檔的內容。格式是 `<16 個小寫十六進位字元> <Base64>\n`。
fn parse_signature(sig: &[u8]) -> Option<(String, [u8; 64])> {
    if !sig.ends_with(b"\n") {
        return None;
    }
    let body = &sig[..sig.len() - 1];
    if body.contains(&b'\n') || body.contains(&b'\r') {
        return None;
    }
    let mut parts = body.split(|b| *b == b' ');
    let id = parts.next()?;
    let encoded = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if id.len() != 16 || !id.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let decoded = base64_decode(encoded)?;
    let signature: [u8; 64] = decoded.try_into().ok()?;
    let id = std::str::from_utf8(id).ok()?.to_string();
    Some((id, signature))
}

/// 簽章通過之後才解析 `update.json`。
fn parse_manifest(json: &[u8], expected: &str, current: &str) -> Result<Update, VerifyError> {
    let value: Value = serde_json::from_slice(json).map_err(|_| VerifyError::Manifest)?;
    let Value::Object(map) = value else {
        return Err(VerifyError::Manifest);
    };
    if map.get("format").and_then(Value::as_u64) != Some(1) {
        return Err(VerifyError::Manifest);
    }
    if map.get("product").and_then(Value::as_str) != Some(PRODUCT_ID) {
        return Err(VerifyError::Manifest);
    }
    let version = map
        .get("version")
        .and_then(Value::as_str)
        .ok_or(VerifyError::Manifest)?;
    let file = map
        .get("file")
        .and_then(Value::as_str)
        .ok_or(VerifyError::Manifest)?;
    if file != format!("Dew-{version}-setup.exe") {
        return Err(VerifyError::Manifest);
    }
    let size = map
        .get("size")
        .and_then(Value::as_u64)
        .ok_or(VerifyError::Manifest)?;
    if !(1..=MAX_SIZE).contains(&size) {
        return Err(VerifyError::Manifest);
    }
    let hash_text = map
        .get("sha256")
        .and_then(Value::as_str)
        .ok_or(VerifyError::Manifest)?;
    let sha256 = parse_sha256(hash_text).ok_or(VerifyError::Manifest)?;
    let tag = format!("v{version}");
    if version_of(&tag) != Some(version) {
        return Err(VerifyError::Manifest);
    }
    if version != expected || compare(version, current) != VersionOrder::Newer {
        return Err(VerifyError::Version);
    }
    Ok(Update {
        version: version.to_string(),
        file: file.to_string(),
        size,
        sha256,
    })
}

/// 64 個小寫十六進位字元轉成 32 個位元組。
fn parse_sha256(text: &str) -> Option<[u8; 32]> {
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let high = hex_nibble(bytes[i * 2])?;
        let low = hex_nibble(bytes[i * 2 + 1])?;
        *slot = (high << 4) | low;
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

/// 標準的 Base64，只接受標準字元、4 的倍數長度、結尾的補位，以及為 0 的未用位元。
fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
    if !input.len().is_multiple_of(4) {
        return None;
    }
    if input.is_empty() {
        return Some(Vec::new());
    }
    let pad = input.iter().rev().take_while(|b| **b == b'=').count();
    if pad > 2 {
        return None;
    }
    let data = &input[..input.len() - pad];
    if data.contains(&b'=') {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in data {
        let value = match c {
            b'A'..=b'Z' => u32::from(c - b'A'),
            b'a'..=b'z' => u32::from(c - b'a' + 26),
            b'0'..=b'9' => u32::from(c - b'0' + 52),
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1u32 << bits) - 1;
        }
    }
    if acc != 0 {
        return None;
    }
    Some(out)
}

fn hex_string(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[usize::from(b >> 4)] as char);
        out.push(HEX[usize::from(b & 0x0f)] as char);
    }
    out
}

fn sha256(data: &[u8]) -> Result<[u8; 32], VerifyError> {
    let mut hash = Sha256::new()?;
    hash.update(data)?;
    hash.finish()
}

/// 載入公鑰並確認簽章。匯入或驗證失敗時傳回 `false`。
fn verify_signature(point: &[u8; 64], data: &[u8], sig: &[u8; 64]) -> Result<bool, VerifyError> {
    let hash = sha256(data)?;
    let Some(key) = import_key(point) else {
        return Ok(false);
    };
    // SAFETY: key 和雜湊、簽章的切片在呼叫期間都有效，金鑰由 KeyHandle 釋放。
    let status = unsafe { BCryptVerifySignature(key.0, None, &hash, sig, BCRYPT_FLAGS(0)) };
    Ok(status == STATUS_SUCCESS)
}

fn import_key(point: &[u8; 64]) -> Option<KeyHandle> {
    let mut blob = Vec::with_capacity(72);
    blob.extend_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob.extend_from_slice(&32u32.to_le_bytes());
    blob.extend_from_slice(point);
    let mut key = BCRYPT_KEY_HANDLE::default();
    // SAFETY: blob 和 key 都是有效的區域變數，成功時金鑰由 KeyHandle 釋放。
    let status = unsafe {
        BCryptImportKeyPair(
            BCRYPT_ECDSA_P256_ALG_HANDLE,
            None,
            BCRYPT_ECCPUBLIC_BLOB,
            &mut key,
            &blob,
            0,
        )
    };
    if status == STATUS_SUCCESS {
        Some(KeyHandle(key))
    } else {
        None
    }
}

struct AlgHandle(BCRYPT_ALG_HANDLE);

impl Drop for AlgHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: 這個 handle 由 BCryptOpenAlgorithmProvider 取得，只在這裡關閉一次。
            unsafe {
                let _ = BCryptCloseAlgorithmProvider(self.0, 0);
            }
        }
    }
}

struct HashHandle(BCRYPT_HASH_HANDLE);

impl Drop for HashHandle {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: 這個 handle 由 BCryptCreateHash 取得，只在這裡釋放一次。
            unsafe {
                let _ = BCryptDestroyHash(self.0);
            }
        }
    }
}

struct KeyHandle(BCRYPT_KEY_HANDLE);

impl Drop for KeyHandle {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: 這個 handle 由 BCryptImportKeyPair 取得，只在這裡釋放一次。
            unsafe {
                let _ = BCryptDestroyKey(self.0);
            }
        }
    }
}

/// 分段計算 SHA-256 的內容。
struct Sha256 {
    // 欄位依照宣告的順序釋放，所以雜湊要放在演算法前面。
    hash: HashHandle,
    _alg: AlgHandle,
}

impl Sha256 {
    fn new() -> Result<Self, VerifyError> {
        let mut alg = BCRYPT_ALG_HANDLE::default();
        // SAFETY: alg 是有效的區域變數，演算法名稱是靜態的字串。
        let status = unsafe {
            BCryptOpenAlgorithmProvider(
                &mut alg,
                BCRYPT_SHA256_ALGORITHM,
                PCWSTR::null(),
                BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
            )
        };
        if status != STATUS_SUCCESS {
            return Err(VerifyError::Io);
        }
        let alg = AlgHandle(alg);
        let mut hash = BCRYPT_HASH_HANDLE::default();
        // SAFETY: alg 在呼叫期間有效，hash 是有效的區域變數。
        let status = unsafe { BCryptCreateHash(alg.0, &mut hash, None, None, 0) };
        if status != STATUS_SUCCESS {
            return Err(VerifyError::Io);
        }
        Ok(Self {
            _alg: alg,
            hash: HashHandle(hash),
        })
    }

    fn update(&mut self, data: &[u8]) -> Result<(), VerifyError> {
        if data.is_empty() {
            return Ok(());
        }
        // SAFETY: hash 在呼叫期間有效，data 的切片在呼叫期間有效。
        let status = unsafe { BCryptHashData(self.hash.0, data, 0) };
        if status == STATUS_SUCCESS {
            Ok(())
        } else {
            Err(VerifyError::Io)
        }
    }

    fn finish(self) -> Result<[u8; 32], VerifyError> {
        let mut out = [0u8; 32];
        // SAFETY: hash 在呼叫期間有效，out 是 32 個位元組的區域變數。
        let status = unsafe { BCryptFinishHash(self.hash.0, &mut out, 0) };
        if status == STATUS_SUCCESS {
            Ok(out)
        } else {
            Err(VerifyError::Io)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    const TESTDATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/update");

    fn test_keys_text() -> String {
        fs::read_to_string(format!("{TESTDATA}/keys.txt")).unwrap()
    }

    fn test_keys() -> Vec<PublicKey> {
        parse_keys(&test_keys_text()).unwrap()
    }

    fn read_testdir(dir: &str, name: &str) -> Vec<u8> {
        fs::read(format!("{TESTDATA}/{dir}/{name}")).unwrap()
    }

    fn base64_encode(data: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = chunk.get(1).copied().map(u32::from);
            let b2 = chunk.get(2).copied().map(u32::from);
            out.push(TABLE[(b0 >> 2) as usize] as char);
            let second = ((b0 & 0x03) << 4) | (b1.unwrap_or(0) >> 4);
            out.push(TABLE[second as usize] as char);
            match (b1, b2) {
                (Some(b1), Some(b2)) => {
                    let third = ((b1 & 0x0f) << 2) | (b2 >> 6);
                    out.push(TABLE[third as usize] as char);
                    out.push(TABLE[(b2 & 0x3f) as usize] as char);
                }
                (Some(b1), None) => {
                    let third = (b1 & 0x0f) << 2;
                    out.push(TABLE[third as usize] as char);
                    out.push('=');
                }
                (None, _) => {
                    out.push('=');
                    out.push('=');
                }
            }
        }
        out
    }

    fn sig_line(id: &str, signature: &[u8]) -> Vec<u8> {
        format!("{id} {}\n", base64_encode(signature)).into_bytes()
    }

    fn split_sig(sig: &[u8]) -> (String, Vec<u8>) {
        let text = std::str::from_utf8(sig).unwrap();
        assert!(text.ends_with('\n'));
        let mut parts = text[..text.len() - 1].split(' ');
        let id = parts.next().unwrap().to_string();
        let body = parts.next().unwrap();
        assert!(parts.next().is_none());
        (id, base64_decode(body.as_bytes()).unwrap())
    }

    /// 測試用的臨時 P-256 金鑰。只用於簽署任意的內容。
    struct Signer {
        key: Option<KeyHandle>,
        point: [u8; 64],
        id: String,
    }

    impl Signer {
        fn new() -> Self {
            let mut raw = BCRYPT_KEY_HANDLE::default();
            // SAFETY: 使用靜態的演算法 handle，raw 是有效的區域變數。
            let status =
                unsafe { BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut raw, 256, 0) };
            assert_eq!(status, STATUS_SUCCESS);
            // SAFETY: raw 是剛建立的金鑰。
            let status = unsafe { BCryptFinalizeKeyPair(raw, 0) };
            assert_eq!(status, STATUS_SUCCESS);
            let key = KeyHandle(raw);
            let mut blob = [0u8; 72];
            let mut len = 0u32;
            // SAFETY: 匯出公鑰到 72 個位元組的緩衝區。
            let status = unsafe {
                BCryptExportKey(
                    key.0,
                    None,
                    BCRYPT_ECCPUBLIC_BLOB,
                    Some(&mut blob),
                    &mut len,
                    0,
                )
            };
            assert_eq!(status, STATUS_SUCCESS);
            assert_eq!(len, 72);
            let mut point = [0u8; 64];
            point.copy_from_slice(&blob[8..72]);
            let digest = sha256(&point).unwrap();
            let id = hex_string(&digest[..8]);
            Self {
                key: Some(key),
                point,
                id,
            }
        }

        fn public(&self) -> PublicKey {
            PublicKey {
                id: self.id.clone(),
                point: self.point,
            }
        }

        fn sign(&self, data: &[u8]) -> [u8; 64] {
            let hash = sha256(data).unwrap();
            let mut sig = [0u8; 64];
            let mut len = 0u32;
            // SAFETY: 金鑰和雜湊有效，簽章寫入 64 個位元組的緩衝區。
            let status = unsafe {
                BCryptSignHash(
                    self.key.as_ref().unwrap().0,
                    None,
                    &hash,
                    Some(&mut sig),
                    &mut len,
                    BCRYPT_FLAGS(0),
                )
            };
            assert_eq!(status, STATUS_SUCCESS);
            assert_eq!(len, 64);
            sig
        }

        fn signed(&self, data: &[u8]) -> Vec<u8> {
            sig_line(&self.id, &self.sign(data))
        }
    }

    fn valid_value() -> Value {
        json!({
            "format": 1,
            "product": PRODUCT_ID,
            "version": "9.8.7",
            "file": "Dew-9.8.7-setup.exe",
            "size": 10,
            "sha256": "a".repeat(64),
        })
    }

    fn signed_value(signer: &Signer, value: &Value) -> (Vec<u8>, Vec<u8>) {
        let bytes = serde_json::to_vec(value).unwrap();
        let sig = signer.signed(&bytes);
        (bytes, sig)
    }

    #[test]
    fn 以_powershell_簽署的兩組檔案都通過() {
        let keys = test_keys();
        assert_eq!(keys.len(), 2);
        let setup_bytes = fs::read(format!("{TESTDATA}/Dew-9.8.7-setup.exe")).unwrap();
        assert_eq!(setup_bytes, b"test setup");
        let setup_sha = sha256(&setup_bytes).unwrap();
        let main_json = read_testdir("main", "update.json");
        let backup_json = read_testdir("backup", "update.json");
        assert_eq!(main_json, backup_json);
        for dir in ["main", "backup"] {
            let json = read_testdir(dir, "update.json");
            let sig = read_testdir(dir, "update.json.sig");
            let (id, signature) = split_sig(&sig);
            assert_eq!(signature.len(), 64);
            assert!(
                keys.iter().any(|key| key.id == id),
                "{dir} 的編號不在公鑰清單裡"
            );
            let update = manifest(&keys, &json, &sig, "9.8.7", "9.8.6").unwrap();
            assert_eq!(update.version, "9.8.7");
            assert_eq!(update.file, "Dew-9.8.7-setup.exe");
            assert_eq!(update.size, 10);
            assert_eq!(update.sha256, setup_sha);
            let mut file = File::open(format!("{TESTDATA}/Dew-9.8.7-setup.exe")).unwrap();
            assert_eq!(setup(&update, &mut file), Ok(()));
        }
    }

    #[test]
    fn json_的每一個位元組分別改變一個位元都是_signature() {
        let keys = test_keys();
        let json = read_testdir("main", "update.json");
        let sig = read_testdir("main", "update.json.sig");
        for i in 0..json.len() {
            let mut changed = json.clone();
            changed[i] ^= 1;
            assert_eq!(
                manifest(&keys, &changed, &sig, "9.8.7", "0.1.0"),
                Err(VerifyError::Signature),
                "第 {i} 個位元組"
            );
        }
    }

    #[test]
    fn 簽章的_64_個位元組分別改變一個位元都是_signature() {
        let keys = test_keys();
        let json = read_testdir("main", "update.json");
        let sig = read_testdir("main", "update.json.sig");
        let (id, original) = split_sig(&sig);
        assert_eq!(original.len(), 64);
        for i in 0..64 {
            let mut changed = original.clone();
            changed[i] ^= 1;
            let text = sig_line(&id, &changed);
            assert_eq!(
                manifest(&keys, &json, &text, "9.8.7", "0.1.0"),
                Err(VerifyError::Signature),
                "第 {i} 個位元組"
            );
        }
    }

    #[test]
    fn 簽章檔的格式錯誤都是_signature() {
        let keys = test_keys();
        let json = read_testdir("main", "update.json");
        let sig = read_testdir("main", "update.json.sig");
        let (id, linesig) = split_sig(&sig);
        let b64 = base64_encode(&linesig);
        let mut no_newline = sig.clone();
        no_newline.pop();
        let mut crlf = sig.clone();
        crlf.pop();
        crlf.extend_from_slice(b"\r\n");
        let mut two_newlines = sig.clone();
        two_newlines.push(b'\n');
        let mut long_unknown_id = id.clone().into_bytes();
        long_unknown_id[0] = if long_unknown_id[0] == b'0' {
            b'1'
        } else {
            b'0'
        };
        let unknown_id = String::from_utf8(long_unknown_id).unwrap();
        let mut bad_base64 = b64.clone().into_bytes();
        bad_base64[0] = b'!';
        let bad_base64 = String::from_utf8(bad_base64).unwrap();
        let mut short63 = linesig.clone();
        short63.pop();
        let mut long65 = linesig.clone();
        long65.push(0);

        let cases: Vec<Vec<u8>> = vec![
            Vec::new(),
            no_newline,
            crlf,
            two_newlines,
            format!("{id}  {b64}\n").into_bytes(),
            format!(" {id} {b64}\n").into_bytes(),
            format!("{} {b64}\n", id.to_ascii_uppercase()).into_bytes(),
            format!("{unknown_id} {b64}\n").into_bytes(),
            sig_line(&id, &short63),
            sig_line(&id, &long65),
            format!("{id} {bad_base64}\n").into_bytes(),
            vec![b'A'; 257],
        ];
        for (i, text) in cases.iter().enumerate() {
            assert_eq!(
                manifest(&keys, &json, text, "9.8.7", "0.1.0"),
                Err(VerifyError::Signature),
                "第 {i} 個情況"
            );
        }
    }

    #[test]
    fn 主要金鑰的編號配上備用金鑰的簽章是_signature() {
        let keys = test_keys();
        let json = read_testdir("main", "update.json");
        let main_sig = read_testdir("main", "update.json.sig");
        let backup_sig = read_testdir("backup", "update.json.sig");
        let (main_id, _) = split_sig(&main_sig);
        let (_, backup_bytes) = split_sig(&backup_sig);
        let forged = sig_line(&main_id, &backup_bytes);
        assert_eq!(
            manifest(&keys, &json, &forged, "9.8.7", "0.1.0"),
            Err(VerifyError::Signature)
        );
    }

    #[test]
    fn 空的公鑰清單是_signature() {
        let json = read_testdir("main", "update.json");
        let sig = read_testdir("main", "update.json.sig");
        assert_eq!(
            manifest(&[], &json, &sig, "9.8.7", "0.1.0"),
            Err(VerifyError::Signature)
        );
    }

    #[test]
    fn 簽章不正確而且_json_不是_json_時先回報_signature() {
        let keys = test_keys();
        let sig = read_testdir("main", "update.json.sig");
        assert_eq!(
            manifest(&keys, b"not json", &sig, "9.8.7", "0.1.0"),
            Err(VerifyError::Signature)
        );
    }

    #[test]
    fn 簽章正確但是欄位內容錯誤都是_manifest() {
        let signer = Signer::new();
        let keys = [signer.public()];
        let check = |name: &str, value: Value| {
            let (json, sig) = signed_value(&signer, &value);
            assert_eq!(
                manifest(&keys, &json, &sig, "9.8.7", "0.1.0"),
                Err(VerifyError::Manifest),
                "{name}"
            );
        };
        let raw = b"not json".to_vec();
        let sig = signer.signed(&raw);
        assert_eq!(
            manifest(&keys, &raw, &sig, "9.8.7", "0.1.0"),
            Err(VerifyError::Manifest)
        );
        let array = json!([1, 2, 3]);
        let (bytes, sig) = signed_value(&signer, &array);
        assert_eq!(
            manifest(&keys, &bytes, &sig, "9.8.7", "0.1.0"),
            Err(VerifyError::Manifest)
        );

        let mut values = Vec::new();
        let mut format2 = valid_value();
        format2["format"] = json!(2);
        values.push(("format 是 2", format2));
        let mut format_string = valid_value();
        format_string["format"] = json!("1");
        values.push(("format 是字串", format_string));
        let mut format_float = valid_value();
        format_float["format"] = json!(1.5);
        values.push(("format 是小數", format_float));
        let mut product = valid_value();
        product["product"] = json!("other.product");
        values.push(("其他產品", product));
        let mut path_file = valid_value();
        path_file["file"] = json!("folder/Dew-9.8.7-setup.exe");
        values.push(("檔名包含路徑", path_file));
        let mut wrong_file = valid_value();
        wrong_file["file"] = json!("Dew-9.8.8-setup.exe");
        values.push(("檔名的版本不同", wrong_file));
        let mut zero = valid_value();
        zero["size"] = json!(0);
        values.push(("size 是 0", zero));
        let mut negative = valid_value();
        negative["size"] = json!(-1);
        values.push(("size 是負數", negative));
        let mut huge = valid_value();
        huge["size"] = json!(64 * 1024 * 1024 + 1);
        values.push(("size 超過上限", huge));
        let mut upper = valid_value();
        upper["sha256"] = json!("A".repeat(64));
        values.push(("sha256 是大寫", upper));
        let mut short_hash = valid_value();
        short_hash["sha256"] = json!("a".repeat(63));
        values.push(("sha256 是 63 個字元", short_hash));
        let mut short_version = valid_value();
        short_version["version"] = json!("9.8");
        short_version["file"] = json!("Dew-9.8-setup.exe");
        values.push(("版本是 9.8", short_version));
        let mut path_version = valid_value();
        path_version["version"] = json!("9.8.7/../x");
        path_version["file"] = json!("Dew-9.8.7/../x-setup.exe");
        values.push(("版本包含路徑", path_version));

        for (name, value) in values {
            check(name, value);
        }

        let base = valid_value();
        for field in ["format", "product", "version", "file", "size", "sha256"] {
            let mut value = base.clone();
            value.as_object_mut().unwrap().remove(field);
            check(field, value);
        }
    }

    #[test]
    fn 多一個不認得的欄位時通過() {
        let signer = Signer::new();
        let keys = [signer.public()];
        let mut value = valid_value();
        value["extra"] = json!({"anything": true});
        let (json, sig) = signed_value(&signer, &value);
        let update = manifest(&keys, &json, &sig, "9.8.7", "0.1.0").unwrap();
        assert_eq!(update.version, "9.8.7");
        assert_eq!(update.file, "Dew-9.8.7-setup.exe");
        assert_eq!(update.size, 10);
        assert_eq!(update.sha256, [0xaa; 32]);
    }

    #[test]
    fn 版本不符合時是_version() {
        let signer = Signer::new();
        let keys = [signer.public()];
        let value = valid_value();
        let (json, sig) = signed_value(&signer, &value);
        assert_eq!(
            manifest(&keys, &json, &sig, "9.8.8", "0.1.0"),
            Err(VerifyError::Version)
        );
        assert_eq!(
            manifest(&keys, &json, &sig, "9.8.7", "9.8.7"),
            Err(VerifyError::Version)
        );
        assert_eq!(
            manifest(&keys, &json, &sig, "9.8.7", "9.8.8"),
            Err(VerifyError::Version)
        );
        let mut suffix = valid_value();
        suffix["version"] = json!("9.8.7-alpha");
        suffix["file"] = json!("Dew-9.8.7-alpha-setup.exe");
        let (json, sig) = signed_value(&signer, &suffix);
        assert_eq!(
            manifest(&keys, &json, &sig, "9.8.7-alpha", "9.8.7-beta"),
            Err(VerifyError::Version)
        );
    }

    #[test]
    fn 大小超過限制時依照順序回傳錯誤() {
        let keys = test_keys();
        let json = read_testdir("main", "update.json");
        let sig = read_testdir("main", "update.json.sig");
        assert_eq!(
            manifest(&keys, &vec![b' '; MAX_MANIFEST + 1], &sig, "9.8.7", "0.1.0"),
            Err(VerifyError::Manifest)
        );
        assert_eq!(
            manifest(
                &keys,
                &json,
                &vec![b'A'; MAX_SIGNATURE + 1],
                "9.8.7",
                "0.1.0"
            ),
            Err(VerifyError::Signature)
        );
    }

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    fn temp_path(tag: &str) -> PathBuf {
        let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "dew-update-verify-{}-{tag}-{n}.bin",
            std::process::id()
        ))
    }

    fn update_for(data: &[u8]) -> Update {
        Update {
            version: "9.8.7".to_string(),
            file: "Dew-9.8.7-setup.exe".to_string(),
            size: data.len() as u64,
            sha256: sha256(data).unwrap(),
        }
    }

    #[test]
    fn setup_檢查大小和雜湊() {
        let original = b"test setup".to_vec();
        let update = update_for(&original);

        let mut changed = original.clone();
        changed[0] ^= 1;
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("改變一個位元組", changed),
            ("少一個位元組", original[..original.len() - 1].to_vec()),
            (
                "多一個位元組",
                original.iter().copied().chain([0]).collect(),
            ),
            ("空的檔案", Vec::new()),
        ];
        for (name, data) in cases {
            let path = temp_path("bad");
            fs::write(&path, &data).unwrap();
            let mut file = File::open(&path).unwrap();
            assert_eq!(setup(&update, &mut file), Err(VerifyError::File), "{name}");
            let _ = fs::remove_file(&path);
        }

        let path = temp_path("eof");
        fs::write(&path, &original).unwrap();
        let mut file = File::open(&path).unwrap();
        file.seek(SeekFrom::End(0)).unwrap();
        assert_eq!(setup(&update, &mut file), Ok(()));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn setup_大於_64_kib_的檔案也通過() {
        let data: Vec<u8> = (0..70 * 1024).map(|i| (i % 251) as u8).collect();
        let update = update_for(&data);
        let path = temp_path("large");
        fs::write(&path, &data).unwrap();
        let mut file = File::open(&path).unwrap();
        assert_eq!(setup(&update, &mut file), Ok(()));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn 公鑰清單的格式() {
        let text = test_keys_text();
        let parsed = parse_keys(&text).unwrap();
        assert_eq!(parsed.len(), 2);
        let crlf = text.replace('\n', "\r\n");
        assert_eq!(parse_keys(&crlf).as_ref(), Some(&parsed));
        assert_eq!(parse_keys("# 只有注釋\n\n# 另一行\n"), Some(Vec::new()));
        assert_eq!(parse_keys("   \n\t\n"), Some(Vec::new()));

        let main_line = text.lines().next().unwrap();
        let backup_line = text.lines().nth(1).unwrap();
        let main_fields: Vec<&str> = main_line.split(' ').collect();
        let backup_fields: Vec<&str> = backup_line.split(' ').collect();
        let (main_id, main_pub) = (main_fields[1], main_fields[2]);
        let (backup_id, backup_pub) = (backup_fields[1], backup_fields[2]);
        let wrong_id = if let Some(rest) = main_id.strip_prefix('0') {
            format!("1{rest}")
        } else {
            format!("0{}", &main_id[1..])
        };
        assert_eq!(
            parse_keys(&format!("main {wrong_id} {main_pub}\n")),
            None,
            "編號不正確"
        );
        assert_eq!(
            parse_keys(&format!(
                "main {main_id} {main_pub}\nmain {backup_id} {backup_pub}\n"
            )),
            None,
            "用途重複"
        );
        assert_eq!(
            parse_keys(&format!(
                "main {main_id} {main_pub}\nbackup {main_id} {main_pub}\n"
            )),
            None,
            "公鑰重複"
        );
        assert_eq!(
            parse_keys(&format!("main {main_id} {main_pub} extra\n")),
            None,
            "多一個欄位"
        );
        assert_eq!(
            parse_keys(&format!("other {main_id} {main_pub}\n")),
            None,
            "不認得的用途"
        );
    }

    #[test]
    fn base64_的格式() {
        assert_eq!(base64_decode(b"AA=="), Some(vec![0]));
        for bad in [
            b"AB==".as_slice(),
            b"A===",
            b"AA=",
            b"A A=",
            b"AA==\n",
            b"AA\n==",
        ] {
            assert_eq!(base64_decode(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn 內嵌的公鑰清單可以解析() {
        let embedded = include_str!(concat!(env!("OUT_DIR"), "/update-keys.txt"));
        let parsed = parse_keys(embedded);
        assert!(parsed.is_some(), "內嵌的公鑰清單無法解析");
        let keys = keys();
        assert_eq!(Some(keys.clone()), parsed);
        if !keys.is_empty() {
            let lines: Vec<&str> = embedded
                .lines()
                .map(|line| line.trim_end_matches('\r'))
                .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
                .collect();
            assert_eq!(lines.len(), 2, "清單不是空的時候要有主要和備用各一把");
            assert!(lines.iter().any(|line| line.starts_with("main ")));
            assert!(lines.iter().any(|line| line.starts_with("backup ")));
        }
        #[cfg(update_test)]
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn 產品的可讀_id_和_packaging_的設定相同() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packaging/dew.dew.json");
        let text = fs::read_to_string(path).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["readable_id"].as_str(), Some(PRODUCT_ID));
    }
}
