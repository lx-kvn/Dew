use std::io::{Cursor, Read, Seek, SeekFrom, Write};

use crate::format::Header;
use crate::read::{FileReader, Layout, parse};
use crate::write::write_unchecked;
use crate::*;

// ---------- 小工具 ----------

/// 假的 PE32+ exe：一個區段，檔案 0x400 bytes。`cert` 是數位簽章目錄 (位移, 長度)。
fn fake_exe(cert: Option<(u32, u32)>) -> Vec<u8> {
    let mut b = vec![0u8; 0x400];
    b[0..2].copy_from_slice(b"MZ");
    b[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    b[0x40..0x44].copy_from_slice(b"PE\0\0");
    let coff = 0x44;
    b[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
    b[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
    b[coff + 16..coff + 18].copy_from_slice(&240u16.to_le_bytes());
    let opt = coff + 20;
    b[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes());
    b[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
    if let Some((off, len)) = cert {
        let d = opt + 112 + 4 * 8;
        b[d..d + 4].copy_from_slice(&off.to_le_bytes());
        b[d + 4..d + 8].copy_from_slice(&len.to_le_bytes());
    }
    let sec = opt + 240;
    b[sec + 16..sec + 20].copy_from_slice(&0x200u32.to_le_bytes());
    b[sec + 20..sec + 24].copy_from_slice(&0x200u32.to_le_bytes());
    b
}

const STUB_LEN: u64 = 0x400;

fn manifest_for(files: &[(&str, &[u8])]) -> Manifest {
    Manifest {
        app_id: "0123456789abcdef0123456789abcdef".into(),
        app_name: "測試程式".into(),
        app_version: "1.2.3".into(),
        publisher: String::new(),
        folder_name: "TestApp".into(),
        conflict_folder_name: None,
        main_exe: files.first().map(|f| f.0).unwrap_or("app.exe").into(),
        path_exe: None,
        desktop_shortcut: false,
        file_types: Vec::new(),
        files: files
            .iter()
            .map(|(p, d)| FileEntry {
                path: (*p).into(),
                size: d.len() as u64,
                crc32: crc32fast::hash(d),
            })
            .collect(),
        icon_png: None,
        aspect: Aspect::Standard,
        background: None,
        background_dark: None,
        arrow_png: None,
        arrow_hidden: false,
        uninstall_background: None,
        uninstall_plain: false,
        scope_default: InstallScope::User,
        scope_locked: false,
    }
}

fn xz_fast() -> WriteOptions {
    WriteOptions {
        codec: Codec::Xz,
        xz_preset: 1,
        xz_threads: 0,
    }
}

fn plain() -> WriteOptions {
    WriteOptions {
        codec: Codec::None,
        xz_preset: 0,
        xz_threads: 0,
    }
}

/// 假 exe 後面接上負載。
fn build(files: &[(&str, &[u8])], opts: &WriteOptions) -> Vec<u8> {
    let m = manifest_for(files);
    let mut c = Cursor::new(fake_exe(None));
    c.seek(SeekFrom::End(0)).unwrap();
    write_payload_with(&mut c, &m, files.iter().map(|f| f.1), opts).unwrap();
    c.into_inner()
}

type Files = Vec<(String, Vec<u8>)>;

/// 解析並讀出全部檔案。
fn read_all(bytes: &[u8]) -> Result<Option<(Manifest, Files)>> {
    let mut c = Cursor::new(bytes);
    let Some(layout) = parse(&mut c, bytes.len() as u64)? else {
        return Ok(None);
    };
    let files = read_files(&layout, bytes)?;
    Ok(Some((layout.manifest, files)))
}

fn read_files(layout: &Layout, bytes: &[u8]) -> Result<Files> {
    let mut c = Cursor::new(bytes);
    c.seek(SeekFrom::Start(layout.data_offset))?;
    let mut fr = FileReader::new(layout, c)?;
    let mut out = Vec::new();
    while let Some(next) = fr.next_file() {
        let (entry, mut r) = next?;
        let mut data = Vec::new();
        r.read_to_end(&mut data)?;
        out.push((entry.path.clone(), data));
    }
    Ok(out)
}

fn assert_round_trip(files: &[(&str, &[u8])], opts: &WriteOptions) {
    let bytes = build(files, opts);
    let (m, got) = read_all(&bytes).unwrap().unwrap();
    assert_eq!(m, manifest_for(files));
    assert_eq!(got.len(), files.len());
    for ((p, d), (gp, gd)) in files.iter().zip(&got) {
        assert_eq!(p, gp);
        assert_eq!(*d, gd.as_slice());
    }
}

fn sample_files() -> Vec<(&'static str, &'static [u8])> {
    vec![
        ("app.exe", b"MZ fake main exe".as_slice()),
        ("empty.txt", b"".as_slice()),
        ("lib/data.bin", b"hello hello hello hello world".as_slice()),
        ("lib/中文 名稱.txt", "內容".as_bytes()),
    ]
}

// ---------- 寫→讀 ----------

#[test]
fn 來回_各種內容() {
    for opts in [xz_fast(), plain()] {
        assert_round_trip(&sample_files(), &opts);
        assert_round_trip(&[("app.exe", b"")], &opts);
    }
}

#[test]
fn 來回_預設選項_多核心切塊() {
    // 預設是等級 6 多核心；等級 0 字典 256 KB、區塊 768 KB，3 MB 會切成好幾塊。
    // 讀的程式還是舊的單核心解壓器，要讀得懂切了塊的 xz。
    let mut state = 1u32;
    let mut big = vec![0u8; 3 << 20];
    for b in &mut big {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        *b = (state >> 24) as u8 & 0x0f;
    }
    let files = [
        ("app.exe", big.as_slice()),
        ("b/空的", b"".as_slice()),
        ("c.bin", &big[..1_000_001]),
    ];
    for threads in [1, 2, 4] {
        let opts = WriteOptions {
            codec: Codec::Xz,
            xz_preset: 0,
            xz_threads: threads,
        };
        assert_round_trip(&files, &opts);
    }
    assert_round_trip(&sample_files(), &WriteOptions::default());
}

#[test]
fn 來回_零個檔案時清單不合法() {
    // main_exe 一定要在 files 裡，所以 0 個檔案的清單寫不出去。
    let m = manifest_for(&[]);
    let r = write_payload(Cursor::new(Vec::new()), &m, Vec::<&[u8]>::new());
    assert!(matches!(r, Err(PayloadError::ManifestInvalid(_))));
}

#[test]
fn 來回_零個檔案的資料區() {
    // 跳過清單檢查硬寫一份 0 個檔案的負載，讀的那邊也要擋下來，不能 panic。
    let m = manifest_for(&[]);
    let json = serde_json::to_vec(&m).unwrap();
    let mut c = Cursor::new(fake_exe(None));
    c.seek(SeekFrom::End(0)).unwrap();
    write_unchecked(&mut c, &m, &json, Vec::<&[u8]>::new(), &xz_fast()).unwrap();
    assert!(matches!(
        read_all(c.get_ref()),
        Err(PayloadError::ManifestInvalid(_))
    ));
}

#[test]
fn 來回_很多小檔案() {
    let data: Vec<(String, Vec<u8>)> = (0..2000)
        .map(|i| {
            (
                format!("d{}/f{i}.txt", i % 37),
                format!("file {i} ").repeat(i % 13).into_bytes(),
            )
        })
        .collect();
    let mut files: Vec<(&str, &[u8])> = vec![("app.exe", b"x")];
    files.extend(data.iter().map(|(p, d)| (p.as_str(), d.as_slice())));
    assert_round_trip(&files, &xz_fast());
}

/// 不佔記憶體地產生大檔案內容。
struct Gen {
    left: u64,
    state: u64,
}

impl Read for Gen {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = buf.len().min(self.left as usize);
        for b in &mut buf[..n] {
            // xorshift，再讓一半的 bytes 重複，壓得動但不會壓成零
            self.state ^= self.state << 13;
            self.state ^= self.state >> 7;
            self.state ^= self.state << 17;
            *b = (self.state as u8) & 0x0F;
        }
        self.left -= n as u64;
        Ok(n)
    }
}

#[test]
fn 來回_一個_50mb_檔案() {
    const SIZE: u64 = 50 << 20;
    let mut crc = crc32fast::Hasher::new();
    let mut g = Gen {
        left: SIZE,
        state: 7,
    };
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = g.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        crc.update(&buf[..n]);
    }
    let crc = crc.finalize();

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.files[0].size = SIZE;
    m.files[0].crc32 = crc;
    let mut c = Cursor::new(fake_exe(None));
    c.seek(SeekFrom::End(0)).unwrap();
    write_payload_with(
        &mut c,
        &m,
        [Gen {
            left: SIZE,
            state: 7,
        }],
        &xz_fast(),
    )
    .unwrap();
    let bytes = c.into_inner();

    let mut c = Cursor::new(bytes.as_slice());
    let layout = parse(&mut c, bytes.len() as u64).unwrap().unwrap();
    c.seek(SeekFrom::Start(layout.data_offset)).unwrap();
    let mut fr = FileReader::new(&layout, c).unwrap();
    let (_, mut r) = fr.next_file().unwrap().unwrap();
    let n = std::io::copy(&mut r, &mut std::io::sink()).unwrap();
    assert_eq!(n, SIZE);
    assert!(fr.next_file().is_none());
}

#[test]
fn 沒讀完就換下一個檔案() {
    let bytes = build(&sample_files(), &xz_fast());
    let mut c = Cursor::new(bytes.as_slice());
    let layout = parse(&mut c, bytes.len() as u64).unwrap().unwrap();
    c.seek(SeekFrom::Start(layout.data_offset)).unwrap();
    let mut fr = FileReader::new(&layout, c).unwrap();
    let mut count = 0;
    while let Some(next) = fr.next_file() {
        let (_, mut r) = next.unwrap();
        let mut one = [0u8; 1];
        let _ = r.read(&mut one).unwrap();
        count += 1;
    }
    assert_eq!(count, sample_files().len());
}

#[test]
fn 寫的時候內容跟清單不符會失敗() {
    let files = sample_files();
    let m = manifest_for(&files);
    let mut wrong: Vec<&[u8]> = files.iter().map(|f| f.1).collect();
    wrong[2] = b"hello hello hello hello WORLD";
    let r = write_payload_with(Cursor::new(Vec::new()), &m, wrong, &xz_fast());
    assert!(matches!(r, Err(PayloadError::FileMismatch { .. })));

    let short: Vec<&[u8]> = files.iter().take(2).map(|f| f.1).collect();
    let r = write_payload_with(Cursor::new(Vec::new()), &m, short, &xz_fast());
    assert!(matches!(r, Err(PayloadError::FileMismatch { .. })));
}

// ---------- 路徑規則 ----------

fn bad_path(p: &str) {
    let mut m = manifest_for(&[("app.exe", b"")]);
    m.files.push(FileEntry {
        path: p.into(),
        size: 0,
        crc32: 0,
    });
    let r = m.validate();
    assert!(
        matches!(r, Err(PayloadError::BadPath { .. })),
        "應該擋下 {p:?}，結果 {r:?}"
    );
}

#[test]
fn 路徑規則_空元件() {
    bad_path("");
    bad_path("a//b");
    bad_path("/a");
    bad_path("a/");
}

#[test]
fn 路徑規則_點和點點() {
    bad_path(".");
    bad_path("..");
    bad_path("a/../b");
    bad_path("a/./b");
}

#[test]
fn 路徑規則_不允許的字元() {
    for ch in ['\\', ':', '*', '?', '"', '<', '>', '|'] {
        bad_path(&format!("a{ch}b"));
    }
}

#[test]
fn 路徑規則_控制字元() {
    bad_path("a\0b");
    bad_path("a\nb");
    bad_path("a\u{1f}b");
}

#[test]
fn 路徑規則_結尾空白或點() {
    bad_path("a ");
    bad_path("a.");
    bad_path("dir./a");
}

#[test]
fn 路徑規則_保留名稱() {
    for n in [
        "CON",
        "con",
        "Prn.txt",
        "AUX.tar.gz",
        "nul",
        "COM0",
        "com9.log",
        "LPT1",
        "lpt0",
        "CON .txt",
        "COM¹",
    ] {
        bad_path(n);
        bad_path(&format!("dir/{n}"));
    }
    // 只是開頭一樣的不算
    let m = manifest_for(&[
        ("app.exe", b""),
        ("CONsole.txt", b""),
        ("COM10", b""),
        ("LPT", b""),
    ]);
    m.validate().unwrap();
}

#[test]
fn 路徑規則_長度() {
    bad_path(&"a".repeat(256));
    bad_path(&format!("{}/{}", "a".repeat(200), "b".repeat(200)));
    // 剛好上限可以
    let ok = "a".repeat(255);
    let m = manifest_for(&[("app.exe", b""), (ok.as_str(), b"")]);
    m.validate().unwrap();
}

#[test]
fn 路徑規則_不分大小寫重複() {
    let m = manifest_for(&[("app.exe", b""), ("Lib/A.txt", b""), ("lib/a.TXT", b"")]);
    assert!(matches!(m.validate(), Err(PayloadError::BadPath { .. })));
}

#[test]
fn 路徑規則_檔案和資料夾同名() {
    let m = manifest_for(&[("app.exe", b""), ("lib", b""), ("LIB/a.txt", b"")]);
    assert!(matches!(m.validate(), Err(PayloadError::BadPath { .. })));
    let m = manifest_for(&[("app.exe", b""), ("a/b/c.txt", b""), ("a/B", b"")]);
    assert!(matches!(m.validate(), Err(PayloadError::BadPath { .. })));
}

#[test]
fn 路徑規則_安裝資料夾名() {
    for name in ["測試", "a/b", "..", "CON", "x ", ""] {
        let mut m = manifest_for(&[("app.exe", b"")]);
        m.folder_name = name.into();
        assert!(
            matches!(m.validate(), Err(PayloadError::BadPath { .. })),
            "{name:?}"
        );
    }
}

#[test]
fn 清單其他欄位() {
    let base = manifest_for(&[("app.exe", b"")]);
    let mut cases: Vec<Manifest> = Vec::new();
    for id in [
        "",
        "0123456789ABCDEF0123456789ABCDEF",
        "0123456789abcdef0123456789abcde",
    ] {
        let mut m = base.clone();
        m.app_id = id.into();
        cases.push(m);
    }
    let mut m = base.clone();
    m.app_name = " ".into();
    cases.push(m);
    let mut m = base.clone();
    m.app_version = "1\n2".into();
    cases.push(m);
    let mut m = base.clone();
    m.main_exe = "other.exe".into();
    cases.push(m);
    let mut m = manifest_for(&[("readme.txt", b"")]);
    m.main_exe = "readme.txt".into();
    cases.push(m);
    for m in cases {
        assert!(
            matches!(m.validate(), Err(PayloadError::ManifestInvalid(_))),
            "{m:?}"
        );
    }
}

#[test]
fn 讀的時候也會檢查路徑() {
    let mut m = manifest_for(&[("app.exe", b"")]);
    m.files.push(FileEntry {
        path: "../evil.dll".into(),
        size: 0,
        crc32: 0,
    });
    let json = serde_json::to_vec(&m).unwrap();
    let mut c = Cursor::new(fake_exe(None));
    c.seek(SeekFrom::End(0)).unwrap();
    write_unchecked(
        &mut c,
        &m,
        &json,
        [b"".as_slice(), b"".as_slice()],
        &xz_fast(),
    )
    .unwrap();
    assert!(matches!(
        read_all(c.get_ref()),
        Err(PayloadError::BadPath { .. })
    ));
}

#[test]
fn 清單不認得的欄位忽略_缺欄位是錯誤() {
    let m = manifest_for(&[("app.exe", b"")]);
    let mut v = serde_json::to_value(&m).unwrap();
    v["future_field"] = serde_json::json!({ "x": 1 });
    let parsed: Manifest = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(parsed, m);
    v.as_object_mut().unwrap().remove("main_exe");
    assert!(serde_json::from_value::<Manifest>(v).is_err());
}

// ---------- 檔頭 ----------

#[test]
fn 檔頭各欄位() {
    let h = Header {
        manifest_len: 10,
        manifest_crc: 0xdead_beef,
        codec: Codec::Xz,
        data_len: 1 << 40,
    };
    let b = h.encode();
    assert_eq!(Header::decode(&b).unwrap(), h);

    let mut x = b;
    x[0] = b'X';
    assert!(matches!(Header::decode(&x), Err(PayloadError::BadMagic)));
    let mut x = b;
    x[8] = 2;
    assert!(matches!(
        Header::decode(&x),
        Err(PayloadError::VersionTooNew(2))
    ));
    let mut x = b;
    x[8] = 0;
    assert!(matches!(
        Header::decode(&x),
        Err(PayloadError::BadHeader(_))
    ));
    let mut x = b;
    x[12] = 1;
    assert!(matches!(
        Header::decode(&x),
        Err(PayloadError::BadHeader(_))
    ));
    let mut x = b;
    x[16..20].copy_from_slice(&(MAX_MANIFEST_LEN + 1).to_le_bytes());
    assert!(matches!(
        Header::decode(&x),
        Err(PayloadError::ManifestTooLarge(_))
    ));
    let mut x = b;
    x[24] = 1;
    assert!(matches!(
        Header::decode(&x),
        Err(PayloadError::BadHeader(_))
    ));
}

#[test]
fn 沒有負載和不是_exe() {
    assert!(read_all(&fake_exe(None)).unwrap().is_none());
    assert!(matches!(
        read_all(b"not an exe at all"),
        Err(PayloadError::NotExe)
    ));
    assert!(matches!(read_all(b""), Err(PayloadError::NotExe)));
    let mut x = fake_exe(None);
    x.extend_from_slice(b"something else entirely, not a payload");
    assert!(matches!(read_all(&x), Err(PayloadError::BadMagic)));
}

#[test]
fn 數位簽章不算負載() {
    // 只有簽章：沒有負載
    let mut x = fake_exe(Some((0x400, 16)));
    x.extend_from_slice(&[0xAA; 16]);
    assert!(read_all(&x).unwrap().is_none());

    // 負載後面接簽章：找得到負載，簽章不影響
    let files = sample_files();
    let mut bytes = build(&files, &xz_fast());
    let cert_at = bytes.len() as u32;
    bytes[..0x400].copy_from_slice(&fake_exe(Some((cert_at, 24))));
    bytes.extend_from_slice(&[0xBB; 24]);
    let (_, got) = read_all(&bytes).unwrap().unwrap();
    assert_eq!(got.len(), files.len());

    // 簽章位置在負載起點之前：不合法
    let mut x = fake_exe(Some((0x100, 16)));
    x.extend_from_slice(&[0; 16]);
    assert!(matches!(read_all(&x), Err(PayloadError::NotExe)));
}

#[test]
fn 檔頭記的長度超出檔案() {
    let mut bytes = build(&sample_files(), &xz_fast());
    let at = STUB_LEN as usize + 25;
    let len = u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    bytes[at..at + 8].copy_from_slice(&(len + 1).to_le_bytes());
    assert!(matches!(
        read_all(&bytes),
        Err(PayloadError::DataOutOfRange)
    ));
    bytes[at..at + 8].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(matches!(
        read_all(&bytes),
        Err(PayloadError::DataOutOfRange)
    ));
}

// ---------- 壞資料 ----------

/// 結果只能是錯誤，或是跟原本一模一樣的檔案內容。
fn check_mutant(bytes: &[u8], original: &[(&str, &[u8])]) {
    if let Ok(Some((m, got))) = read_all(bytes) {
        // 讀得出來的圖示一定符合規則。
        if let Some(icon) = &m.icon_png {
            assert!(icon.len() <= MAX_ICON_LEN && icon.starts_with(&PNG_SIGNATURE));
        }
        assert_eq!(got.len(), original.len());
        for ((_, d), (_, gd)) in original.iter().zip(&got) {
            assert_eq!(*d, gd.as_slice());
        }
    }
}

#[test]
fn 破壞_逐_byte_改掉() {
    let files = sample_files();
    for opts in [xz_fast(), plain()] {
        let good = build(&files, &opts);
        let stub = STUB_LEN as usize;
        let manifest_len =
            u32::from_le_bytes(good[stub + 16..stub + 20].try_into().unwrap()) as usize;
        let data_at = stub + HEADER_LEN + manifest_len;
        for i in stub..good.len() {
            // 檔頭和清單逐 byte；資料區全部也只有幾百 bytes，一樣逐 byte
            for flip in [0xFFu8, 0x01, 0x80] {
                let mut x = good.clone();
                x[i] ^= flip;
                check_mutant(&x, &files);

                // 清單改掉之後把 CRC 補對，讓 JSON 解析和清單檢查也被打到
                if (stub + HEADER_LEN..data_at).contains(&i) {
                    let crc = crc32fast::hash(&x[stub + HEADER_LEN..data_at]);
                    x[stub + 20..stub + 24].copy_from_slice(&crc.to_le_bytes());
                    check_mutant(&x, &files);
                }
            }
        }
    }
}

#[test]
fn 破壞_各種長度截斷() {
    let files = sample_files();
    for opts in [xz_fast(), plain()] {
        let good = build(&files, &opts);
        for len in 0..good.len() {
            let r = read_all(&good[..len]);
            if len <= STUB_LEN as usize {
                assert!(
                    matches!(r, Err(PayloadError::NotExe) | Ok(None)),
                    "{len}: {r:?}"
                );
            } else {
                assert!(r.is_err(), "截在 {len} 應該是錯誤");
            }
        }
    }
}

#[test]
fn 解壓出來比清單多() {
    // 清單少寫一個檔案，資料卻有兩個檔案的內容
    let files = sample_files();
    let m_full = manifest_for(&files);
    let mut m = m_full.clone();
    m.files.pop();
    let json = serde_json::to_vec(&m).unwrap();
    let mut c = Cursor::new(fake_exe(None));
    c.seek(SeekFrom::End(0)).unwrap();
    // 先用完整清單寫資料區，再把清單換成少一個的版本
    let mut tmp = Cursor::new(Vec::new());
    write_payload_with(&mut tmp, &m_full, files.iter().map(|f| f.1), &xz_fast()).unwrap();
    let full = tmp.into_inner();
    let old_mlen = u32::from_le_bytes(full[16..20].try_into().unwrap()) as usize;
    let data = &full[HEADER_LEN + old_mlen..];
    let h = Header {
        manifest_len: json.len() as u32,
        manifest_crc: crc32fast::hash(&json),
        codec: Codec::Xz,
        data_len: data.len() as u64,
    };
    c.write_all(&h.encode()).unwrap();
    c.write_all(&json).unwrap();
    c.write_all(data).unwrap();
    assert!(matches!(
        read_all(c.get_ref()),
        Err(PayloadError::Decompress(_))
    ));
}

#[test]
fn 壓縮資料後面有多餘的內容() {
    let mut bytes = build(&sample_files(), &xz_fast());
    let at = STUB_LEN as usize + 25;
    let len = u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    bytes[at..at + 8].copy_from_slice(&(len + 4).to_le_bytes());
    bytes.extend_from_slice(b"junk");
    assert!(matches!(read_all(&bytes), Err(PayloadError::Decompress(_))));
}

#[test]
fn 要求超大字典的壞資料會被擋() {
    // 單核心壓縮器出來的第一個區塊檔頭：大小、旗標、濾鏡 0x21（LZMA2）、屬性長度 1、
    // 字典大小代碼、補零，最後 4 bytes 是前 8 bytes 的 CRC32。
    // 把字典改成約 4 GB（代碼 40），解壓要的記憶體遠超過上限，要失敗而不是真的去要記憶體。
    let opts = WriteOptions {
        codec: Codec::Xz,
        xz_preset: 0,
        xz_threads: 0,
    };
    let mut bytes = build(&sample_files(), &opts);
    let layout = parse(&mut Cursor::new(bytes.as_slice()), bytes.len() as u64)
        .unwrap()
        .unwrap();
    let block = layout.data_offset as usize + 12;
    assert_eq!(&bytes[block..block + 4], &[0x02, 0x00, 0x21, 0x01]);
    bytes[block + 4] = 40;
    let crc = crc32fast::hash(&bytes[block..block + 8]);
    bytes[block + 8..block + 12].copy_from_slice(&crc.to_le_bytes());
    assert!(matches!(read_all(&bytes), Err(PayloadError::Decompress(_))));
}

// ---------- 真的 exe ----------

#[test]
fn 真的_exe_接上負載() {
    let me = std::env::current_exe().unwrap();
    assert!(open(&me).unwrap().is_none(), "測試程式本身沒有負載");

    let dir = std::env::temp_dir().join(format!("DewPayloadTest-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("with-payload.exe");
    std::fs::copy(&me, &exe).unwrap();
    let stub_len = std::fs::metadata(&exe).unwrap().len();

    let files = sample_files();
    let m = manifest_for(&files);
    {
        let mut f = std::fs::OpenOptions::new().write(true).open(&exe).unwrap();
        f.seek(SeekFrom::End(0)).unwrap();
        write_payload(&mut f, &m, files.iter().map(|f| f.1)).unwrap();
    }

    let p = open(&exe).unwrap().unwrap();
    assert_eq!(p.stub_len(), stub_len);
    assert_eq!(p.manifest(), &m);
    let mut fr = p.files().unwrap();
    let mut i = 0;
    while let Some(next) = fr.next_file() {
        let (entry, mut r) = next.unwrap();
        let mut d = Vec::new();
        r.read_to_end(&mut d).unwrap();
        assert_eq!(entry.path, files[i].0);
        assert_eq!(d, files[i].1);
        i += 1;
    }
    assert_eq!(i, files.len());
    drop(fr);
    drop(p);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn 錯誤從_io_error_拆回原型別() {
    let e = PayloadError::ManifestCrc.into_io();
    assert!(matches!(PayloadError::from(e), PayloadError::ManifestCrc));
    let e = std::io::Error::other("x");
    assert!(matches!(PayloadError::from(e), PayloadError::Io(_)));
}

// ---------- 程式圖示（任務單 018） ----------

/// 一張小小的假 PNG：簽名＋一些資料（只檢查簽名，不解碼）。
fn fake_png(len: usize) -> Vec<u8> {
    let mut v = PNG_SIGNATURE.to_vec();
    v.extend((0..len.saturating_sub(8)).map(|i| (i * 7 % 256) as u8));
    v.truncate(len.max(8));
    v
}

fn with_icon(files: &[(&str, &[u8])], icon: Option<Vec<u8>>) -> Manifest {
    Manifest {
        icon_png: icon,
        ..manifest_for(files)
    }
}

fn build_manifest(m: &Manifest, files: &[(&str, &[u8])], opts: &WriteOptions) -> Vec<u8> {
    let mut c = Cursor::new(fake_exe(None));
    c.seek(SeekFrom::End(0)).unwrap();
    write_payload_with(&mut c, m, files.iter().map(|f| f.1), opts).unwrap();
    c.into_inner()
}

/// 清單 JSON 直接寫字串，不經過檢查（做壞資料、舊格式用）。
fn build_raw_json(json: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let m = manifest_for(files);
    let mut c = Cursor::new(fake_exe(None));
    c.seek(SeekFrom::End(0)).unwrap();
    write_unchecked(
        &mut c,
        &m,
        json.as_bytes(),
        files.iter().map(|f| f.1),
        &plain(),
    )
    .unwrap();
    c.into_inner()
}

/// 把 `icon_png` 換成任意 JSON 值。
fn json_with_icon(files: &[(&str, &[u8])], icon_json: &str) -> String {
    let mut v = serde_json::to_value(manifest_for(files)).unwrap();
    v["icon_png"] = serde_json::from_str(icon_json).unwrap();
    v.to_string()
}

#[test]
fn 圖示_有跟沒有都能來回() {
    let files = sample_files();
    for icon in [
        None,
        Some(fake_png(8)),
        Some(fake_png(5000)),
        Some(fake_png(MAX_ICON_LEN)),
    ] {
        let m = with_icon(&files, icon);
        for opts in [xz_fast(), plain()] {
            let bytes = build_manifest(&m, &files, &opts);
            let (got, data) = read_all(&bytes).unwrap().unwrap();
            assert_eq!(got, m);
            assert_eq!(data.len(), files.len());
        }
    }
}

#[test]
fn 圖示_沒有的時候_json_裡不寫這個欄位() {
    let json = serde_json::to_string(&manifest_for(&sample_files())).unwrap();
    assert!(!json.contains("icon_png"), "{json}");
    let json = serde_json::to_string(&with_icon(&sample_files(), Some(fake_png(20)))).unwrap();
    assert!(json.contains(r#""icon_png":"iVBORw0KGgo"#), "{json}");
}

#[test]
fn 圖示_舊的清單沒有這個欄位_照樣讀得懂() {
    let files = sample_files();
    // 照 v1 一開始的樣子手寫，沒有 icon_png。
    let entries: Vec<String> = files
        .iter()
        .map(|(p, d)| {
            format!(
                r#"{{"path":{},"size":{},"crc32":"{:08x}"}}"#,
                serde_json::to_string(p).unwrap(),
                d.len(),
                crc32fast::hash(d)
            )
        })
        .collect();
    let json = format!(
        r#"{{"app_id":"0123456789abcdef0123456789abcdef","app_name":"測試程式","app_version":"1.2.3","folder_name":"TestApp","main_exe":"app.exe","files":[{}]}}"#,
        entries.join(",")
    );
    let (m, _) = read_all(&build_raw_json(&json, &files)).unwrap().unwrap();
    assert_eq!(m, manifest_for(&files));
    assert_eq!(m.icon_png, None);
}

#[test]
fn 圖示_壞資料_讀取失敗() {
    let files = sample_files();
    let too_big = b64_of(&fake_png(MAX_ICON_LEN + 1));
    let not_png = b64_of(b"GIF89a-not-a-png");
    let cases = [
        ("base64 壞掉", r#""iVBORw0KGgo!""#.to_string()),
        ("長度不是 4 的倍數", r#""iVBORw0KGgoAA""#.to_string()),
        ("多出來的位元不是 0", r#""iVBORw0KGgp=""#.to_string()),
        ("空字串", r#""""#.to_string()),
        ("超過 1 MB", format!(r#""{too_big}""#)),
        ("不是 PNG", format!(r#""{not_png}""#)),
        ("null", "null".to_string()),
        ("數字", "123".to_string()),
        ("陣列", "[137,80,78,71]".to_string()),
    ];
    for (what, icon) in cases {
        let json = json_with_icon(&files, &icon);
        let r = read_all(&build_raw_json(&json, &files));
        assert!(
            matches!(r, Err(PayloadError::ManifestInvalid(_))),
            "{what}：{r:?}"
        );
    }
}

#[test]
fn 圖示_壞資料_寫入也拒絕() {
    let files = sample_files();
    for (what, icon) in [
        ("空的", Vec::new()),
        ("不是 PNG", b"GIF89a-not-a-png".to_vec()),
        ("只差一個 byte 的簽名", {
            let mut v = fake_png(100);
            v[1] = b'p';
            v
        }),
        ("超過 1 MB", fake_png(MAX_ICON_LEN + 1)),
    ] {
        let m = with_icon(&files, Some(icon));
        let mut c = Cursor::new(Vec::new());
        let r = write_payload_with(&mut c, &m, files.iter().map(|f| f.1), &plain());
        assert!(
            matches!(r, Err(PayloadError::ManifestInvalid(_))),
            "{what}：{r:?}"
        );
        assert!(c.into_inner().is_empty(), "{what}：拒絕時不該寫出任何東西");
    }
}

fn b64_of(data: &[u8]) -> String {
    crate::manifest::b64::encode(data)
}

// ---------- 撞名時的名稱（任務單 055） ----------

/// 清單 JSON 裡的 `conflict_folder_name` 換成指定值；`None` 是拿掉這個鍵。
fn json_with_conflict(files: &[(&str, &[u8])], value: Option<&str>) -> String {
    let mut v = serde_json::to_value(manifest_for(files)).unwrap();
    match value {
        Some(name) => v["conflict_folder_name"] = serde_json::json!(name),
        None => {
            v.as_object_mut().unwrap().remove("conflict_folder_name");
        }
    }
    v.to_string()
}

#[test]
fn 撞名時的名稱_有跟沒有都能來回() {
    let files = sample_files();
    for name in [None, Some("TestApp 2"), Some("TestApp Custom")] {
        let mut m = manifest_for(&files);
        m.conflict_folder_name = name.map(str::to_string);
        for opts in [xz_fast(), plain()] {
            let bytes = build_manifest(&m, &files, &opts);
            let (got, data) = read_all(&bytes).unwrap().unwrap();
            assert_eq!(got, m);
            assert_eq!(data.len(), files.len());
        }
    }
}

#[test]
fn 撞名時的名稱_沒有的時候_json_裡不寫這個欄位() {
    let json = serde_json::to_string(&manifest_for(&sample_files())).unwrap();
    assert!(!json.contains("conflict_folder_name"), "{json}");
    let mut m = manifest_for(&sample_files());
    m.conflict_folder_name = Some("TestApp Alternative".into());
    let json = serde_json::to_string(&m).unwrap();
    assert!(
        json.contains(r#""conflict_folder_name":"TestApp Alternative""#),
        "{json}"
    );
}

#[test]
fn 撞名時的名稱_舊的清單沒有這個欄位_照樣讀得懂() {
    let files = sample_files();
    let json = json_with_conflict(&files, None);
    let (m, _) = read_all(&build_raw_json(&json, &files)).unwrap().unwrap();
    assert_eq!(m.conflict_folder_name, None);
    assert_eq!(m.conflict_folder_name_or_default(), "TestApp 2");
}

#[test]
fn 撞名時的名稱_默認值() {
    let mut m = manifest_for(&[("app.exe", b"")]);
    m.folder_name = "Haze".into();
    assert_eq!(m.conflict_folder_name_or_default(), "Haze 2");
    m.conflict_folder_name = Some("Haze Copy".into());
    assert_eq!(m.conflict_folder_name_or_default(), "Haze Copy");
}

#[test]
fn 撞名時的名稱_不合格讀取失敗() {
    let files = [("app.exe", b"".as_slice())];
    for name in ["測試", "a/b", "..", "CON", "nul.txt", "x ", "", "a:b"] {
        let json = json_with_conflict(&files, Some(name));
        let r = read_all(&build_raw_json(&json, &files));
        assert!(
            matches!(r, Err(PayloadError::BadPath { .. })),
            "{name:?}：{r:?}"
        );
    }
}

#[test]
fn 撞名時的名稱_不合格寫入拒絕() {
    let files = [("app.exe", b"".as_slice())];
    for name in ["測試", "a/b", "..", "CON", "x "] {
        let mut m = manifest_for(&files);
        m.conflict_folder_name = Some(name.into());
        let mut c = Cursor::new(Vec::new());
        let r = write_payload_with(&mut c, &m, [b"".as_slice()], &plain());
        assert!(
            matches!(r, Err(PayloadError::BadPath { .. })),
            "{name:?}：{r:?}"
        );
        assert!(
            c.into_inner().is_empty(),
            "{name:?}：拒絕時不該寫出任何東西"
        );
    }
}

#[test]
fn 破壞_有圖示的負載_逐_byte_改掉() {
    let files = sample_files();
    let m = with_icon(&files, Some(fake_png(48)));
    for opts in [xz_fast(), plain()] {
        let good = build_manifest(&m, &files, &opts);
        let stub = STUB_LEN as usize;
        let manifest_len =
            u32::from_le_bytes(good[stub + 16..stub + 20].try_into().unwrap()) as usize;
        let data_at = stub + HEADER_LEN + manifest_len;
        for i in stub..good.len() {
            for flip in [0xFFu8, 0x01, 0x80] {
                let mut x = good.clone();
                x[i] ^= flip;
                check_mutant(&x, &files);
                if (stub + HEADER_LEN..data_at).contains(&i) {
                    let crc = crc32fast::hash(&x[stub + HEADER_LEN..data_at]);
                    x[stub + 20..stub + 24].copy_from_slice(&crc.to_le_bytes());
                    check_mutant(&x, &files);
                }
            }
        }
    }
}

// ---------- 安裝資料夾名稱的規則 ----------

#[test]
fn 資料夾名稱_各種原因() {
    let long = "a".repeat(256);
    let cases: [(&str, NameError); 11] = [
        ("", NameError::Empty),
        (".", NameError::DotOrDotDot),
        ("..", NameError::DotOrDotDot),
        ("Haze\u{e9}", NameError::NonAscii),
        ("a\u{1}b", NameError::Control),
        ("a:b", NameError::BadChar),
        ("Haze.", NameError::Trailing),
        ("Haze ", NameError::Trailing),
        (long.as_str(), NameError::TooLong),
        ("CON", NameError::Reserved),
        ("conin$.txt", NameError::Reserved),
    ];
    for (name, want) in cases {
        assert_eq!(check_folder_name(name), Err(want), "{name:?}");
    }
}

#[test]
fn 資料夾名稱_合格() {
    for name in ["Haze", "Haze 2", "a\u{7f}b", "COM10", "LPT"] {
        assert_eq!(check_folder_name(name), Ok(()), "{name:?}");
    }
}

#[test]
fn 保留名稱() {
    for name in ["CON", "con.txt", "Com1", "COM\u{b9}", "LPT9.app", "CONOUT$"] {
        assert!(is_reserved_name(name), "{name:?}");
    }
    for name in ["COM10", "CONSOLE", "LPT", "AUXX"] {
        assert!(!is_reserved_name(name), "{name:?}");
    }
}

#[test]
fn 清單_撞名時的名稱跟安裝資料夾同名_拒絕() {
    let mut m = manifest_for(&[("app.exe", b"")]);
    m.folder_name = "Haze".into();
    m.conflict_folder_name = Some("haze".into());
    match m.validate() {
        Err(PayloadError::ManifestInvalid(msg)) => {
            assert!(msg.contains("conflict_folder_name"), "{msg}");
        }
        other => panic!("應該拒絕，結果 {other:?}"),
    }
}

#[test]
fn 清單_路徑錯誤訊息不變() {
    let mut m = manifest_for(&[("app.exe", b"")]);
    m.files.push(FileEntry {
        path: "a/CON".into(),
        size: 0,
        crc32: 0,
    });
    match m.validate() {
        Err(PayloadError::BadPath { reason, .. }) => {
            assert_eq!(reason, "是 Windows 保留的名稱");
        }
        other => panic!("應該回傳 BadPath，結果 {other:?}"),
    }
}

// ---------- 安裝範圍（任務單 091） ----------

#[test]
fn 沒有範圍欄位的清單讀成目前使用者而且不鎖定() {
    let mut v = serde_json::to_value(manifest_for(&[("app.exe", b"")])).unwrap();
    let obj = v.as_object_mut().unwrap();
    obj.remove("scope_default");
    obj.remove("scope_locked");
    let parsed: Manifest = serde_json::from_value(v).unwrap();
    assert_eq!(parsed.scope_default, InstallScope::User);
    assert!(!parsed.scope_locked);
}

#[test]
fn 預設值不寫進清單() {
    let m = manifest_for(&[("app.exe", b"")]);
    assert_eq!(m.scope_default, InstallScope::User);
    assert!(!m.scope_locked);
    let json = serde_json::to_string(&m).unwrap();
    assert!(!json.contains("scope_default"), "{json}");
    assert!(!json.contains("scope_locked"), "{json}");
}

#[test]
fn 整台電腦和鎖定寫得出也讀得回() {
    let mut m = manifest_for(&[("app.exe", b"")]);
    m.scope_default = InstallScope::Machine;
    m.scope_locked = true;
    let json = serde_json::to_string(&m).unwrap();
    assert!(json.contains(r#""scope_default":"machine""#), "{json}");
    assert!(json.contains(r#""scope_locked":true"#), "{json}");
    let parsed: Manifest = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, m);

    let mut v = serde_json::to_value(&m).unwrap();
    v["scope_default"] = serde_json::json!("user");
    let parsed: Manifest = serde_json::from_value(v).unwrap();
    assert_eq!(parsed.scope_default, InstallScope::User);
}

#[test]
fn 範圍寫錯是讀取錯誤() {
    let base = serde_json::to_value(manifest_for(&[("app.exe", b"")])).unwrap();
    for bad in [
        serde_json::json!("Machine"),
        serde_json::json!("everyone"),
        serde_json::json!(1),
        serde_json::Value::Null,
    ] {
        let mut v = base.clone();
        v["scope_default"] = bad.clone();
        let r = serde_json::from_value::<Manifest>(v);
        assert!(r.is_err(), "scope_default = {bad}：{r:?}");
    }
    for bad in [
        serde_json::json!("true"),
        serde_json::json!(1),
        serde_json::Value::Null,
    ] {
        let mut v = base.clone();
        v["scope_locked"] = bad.clone();
        let r = serde_json::from_value::<Manifest>(v);
        assert!(r.is_err(), "scope_locked = {bad}：{r:?}");
    }
}

#[test]
fn 帶範圍的負載寫得出也讀得回() {
    let files = sample_files();
    let mut m = manifest_for(&files);
    m.scope_default = InstallScope::Machine;
    m.scope_locked = true;
    let bytes = build_manifest(&m, &files, &xz_fast());
    let dir = std::env::temp_dir().join(format!("DewPayloadScopeTest-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("with-scope.exe");
    std::fs::write(&exe, &bytes).unwrap();
    let p = open(&exe).unwrap().unwrap();
    assert_eq!(p.manifest(), &m);
    drop(p);
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------- 加進 PATH 的執行檔（任務單 130） ----------

#[test]
fn path_exe_寫得出也讀得回() {
    let files = [
        ("app.exe", b"".as_slice()),
        ("tools/cli.EXE", b"x".as_slice()),
    ];
    for path_exe in ["app.exe", "tools/cli.EXE"] {
        let mut m = manifest_for(&files);
        m.path_exe = Some(path_exe.into());
        for opts in [xz_fast(), plain()] {
            let bytes = build_manifest(&m, &files, &opts);
            let (got, _) = read_all(&bytes).unwrap().unwrap();
            assert_eq!(got, m);
        }
    }
}

#[test]
fn path_exe_省略時是_none_而且_json_不含這個欄位() {
    let m = manifest_for(&[("app.exe", b"")]);
    let json = serde_json::to_string(&m).unwrap();
    assert!(!json.contains("path_exe"), "{json}");
    let parsed: Manifest = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed.path_exe, None);
}

#[test]
fn path_exe_不合格就拒絕() {
    let files = [
        ("app.exe", b"".as_slice()),
        ("readme.txt", b"".as_slice()),
        ("a;b/cli.exe", b"".as_slice()),
        ("100%/cli.exe", b"".as_slice()),
        ("a;b/c/cli.exe", b"".as_slice()),
    ];
    let with = |path_exe: &str| {
        let mut m = manifest_for(&files);
        m.path_exe = Some(path_exe.into());
        m
    };
    let mut percent = with("app.exe");
    percent.folder_name = "100%".into();
    let mut semicolon = with("app.exe");
    semicolon.conflict_folder_name = Some("a;b".into());
    for (what, m) in [
        ("不在 files 裡", with("nope.exe")),
        ("空字串", with("")),
        ("不是 .exe", with("readme.txt")),
        ("子資料夾含 ;", with("a;b/cli.exe")),
        ("子資料夾含 %", with("100%/cli.exe")),
        ("上層子資料夾含 ;", with("a;b/c/cli.exe")),
        ("folder_name 含 %", percent),
        ("conflict_folder_name 含 ;", semicolon),
    ] {
        let r = m.validate();
        assert!(
            matches!(r, Err(PayloadError::ManifestInvalid(_))),
            "{what}：{r:?}"
        );
    }
}

#[test]
fn path_exe_只檢查資料夾部分的字元() {
    let mut m = manifest_for(&[("app.exe", b""), ("tools/100%;.exe", b"")]);
    m.path_exe = Some("tools/100%;.exe".into());
    m.validate().unwrap();

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.folder_name = "100%;".into();
    m.validate().unwrap();
}

#[test]
fn 可以加進_path_的資料夾() {
    for ok in ["", "tools", "a b/c"] {
        assert!(path_dir_is_safe(ok), "{ok:?}");
    }
    for bad in ["a;b", "100%", "a\"b"] {
        assert!(!path_dir_is_safe(bad), "{bad:?}");
    }
}

// ---------- 桌面捷徑（任務單 149） ----------

#[test]
fn desktop_shortcut_寫得出也讀得回() {
    let files = sample_files();
    let mut m = manifest_for(&files);
    m.desktop_shortcut = true;
    for opts in [xz_fast(), plain()] {
        let bytes = build_manifest(&m, &files, &opts);
        let (got, _) = read_all(&bytes).unwrap().unwrap();
        assert_eq!(got, m);
    }
}

#[test]
fn desktop_shortcut_省略時是_false_而且_json_不含這個欄位() {
    let m = manifest_for(&[("app.exe", b"")]);
    assert!(!m.desktop_shortcut);
    let json = serde_json::to_string(&m).unwrap();
    assert!(!json.contains("desktop_shortcut"), "{json}");
    let parsed: Manifest = serde_json::from_str(&json).unwrap();
    assert!(!parsed.desktop_shortcut);
}

#[test]
fn desktop_shortcut_不是布林值就讀取失敗() {
    let mut v = serde_json::to_value(manifest_for(&[("app.exe", b"")])).unwrap();
    v["desktop_shortcut"] = serde_json::json!("yes");
    let r = serde_json::from_value::<Manifest>(v);
    assert!(r.is_err(), "{r:?}");
}

// ---------- 檔案類型（任務單 181） ----------

#[test]
fn normalize_ext_整理大小寫和開頭的點() {
    for input in [".Haze", " haze ", "HAZE"] {
        assert_eq!(normalize_ext(input).unwrap(), "haze", "{input:?}");
    }
}

#[test]
fn normalize_ext_拒絕不合格的副檔名() {
    for bad in [
        "", ".", "..haze", "tar.gz", "a b", "中文", "a\\b", "a/b", "a*",
    ] {
        let r = normalize_ext(bad);
        assert!(r.is_err(), "{bad:?} 應該失敗：{r:?}");
    }
    let long = "a".repeat(MAX_EXT_LEN + 1);
    assert!(
        matches!(normalize_ext(&long), Err(FileTypeError::ExtTooLong(_))),
        "{long}"
    );
    let ok = "a".repeat(MAX_EXT_LEN);
    assert_eq!(normalize_ext(&ok).unwrap(), ok);
}

#[test]
fn 每一個拒絕的副檔名都不可以使用() {
    const BLOCKED: &[&str] = &[
        "ade",
        "adp",
        "app",
        "appref-ms",
        "application",
        "appx",
        "appxbundle",
        "bat",
        "chm",
        "cmd",
        "com",
        "cpl",
        "desktop",
        "dll",
        "drv",
        "exe",
        "gadget",
        "hlp",
        "hta",
        "inf",
        "ins",
        "isp",
        "jar",
        "js",
        "jse",
        "lnk",
        "mmc",
        "msc",
        "msh",
        "msi",
        "msix",
        "msixbundle",
        "msp",
        "mst",
        "ocx",
        "pif",
        "ps1",
        "ps1xml",
        "ps2",
        "psc1",
        "psd1",
        "psm1",
        "reg",
        "scf",
        "scr",
        "search-ms",
        "settingcontent-ms",
        "sct",
        "shb",
        "shs",
        "sys",
        "theme",
        "themepack",
        "url",
        "vb",
        "vbe",
        "vbs",
        "website",
        "ws",
        "wsc",
        "wsf",
        "wsh",
        "xbap",
    ];
    for ext in BLOCKED {
        let r = check_file_types(&[FileType {
            ext: (*ext).into(),
            name: None,
        }]);
        assert!(
            matches!(&r, Err(FileTypeError::BlockedExt(e)) if e == ext),
            "{ext}：{r:?}"
        );
        for input in [
            ext.to_uppercase(),
            format!(".{ext}"),
            format!(".{}", ext.to_uppercase()),
        ] {
            let normalized = normalize_ext(&input).unwrap();
            let r = check_file_types(&[FileType {
                ext: normalized,
                name: None,
            }]);
            assert!(
                matches!(r, Err(FileTypeError::BlockedExt(_))),
                "{input}：{r:?}"
            );
        }
    }
}

#[test]
fn check_file_types_檢查數量和項目() {
    let many: Vec<FileType> = (0..MAX_FILE_TYPES + 1)
        .map(|i| FileType {
            ext: format!("f{i}"),
            name: None,
        })
        .collect();
    assert_eq!(check_file_types(&many), Err(FileTypeError::TooMany));
    assert_eq!(check_file_types(&many[..MAX_FILE_TYPES]), Ok(()));

    let dup = [
        FileType {
            ext: "haze".into(),
            name: None,
        },
        FileType {
            ext: "haze".into(),
            name: None,
        },
    ];
    assert_eq!(
        check_file_types(&dup),
        Err(FileTypeError::DuplicateExt("haze".into()))
    );

    let upper = [FileType {
        ext: "Haze".into(),
        name: None,
    }];
    assert_eq!(
        check_file_types(&upper),
        Err(FileTypeError::BadExt("Haze".into()))
    );

    for bad in [" ", "a\u{7}b", &"a".repeat(MAX_TYPE_NAME_LEN + 1)] {
        let item = [FileType {
            ext: "haze".into(),
            name: Some(bad.into()),
        }];
        assert_eq!(
            check_file_types(&item),
            Err(FileTypeError::BadName("haze".into())),
            "{bad:?}"
        );
    }
    let ok = [FileType {
        ext: "haze".into(),
        name: Some("a".repeat(MAX_TYPE_NAME_LEN)),
    }];
    assert_eq!(check_file_types(&ok), Ok(()));
}

#[test]
fn 檔案類型_寫得出也讀得回() {
    let files = sample_files();
    let mut m = manifest_for(&files);
    m.file_types = vec![
        FileType {
            ext: "haze".into(),
            name: Some("Haze 專案".into()),
        },
        FileType {
            ext: "hzt".into(),
            name: None,
        },
    ];
    for opts in [xz_fast(), plain()] {
        let bytes = build_manifest(&m, &files, &opts);
        let (got, _) = read_all(&bytes).unwrap().unwrap();
        assert_eq!(got, m);
    }
}

#[test]
fn 檔案類型_舊的清單沒有這個欄位_照樣讀得懂() {
    let files = sample_files();
    let entries: Vec<String> = files
        .iter()
        .map(|(p, d)| {
            format!(
                r#"{{"path":{},"size":{},"crc32":"{:08x}"}}"#,
                serde_json::to_string(p).unwrap(),
                d.len(),
                crc32fast::hash(d)
            )
        })
        .collect();
    let json = format!(
        r#"{{"app_id":"0123456789abcdef0123456789abcdef","app_name":"測試程式","app_version":"1.2.3","folder_name":"TestApp","main_exe":"app.exe","files":[{}]}}"#,
        entries.join(",")
    );
    let (m, _) = read_all(&build_raw_json(&json, &files)).unwrap().unwrap();
    assert_eq!(m, manifest_for(&files));
    assert!(m.file_types.is_empty());
}

#[test]
fn 檔案類型_空的時候_json_不含這個欄位() {
    let m = manifest_for(&[("app.exe", b"")]);
    let json = serde_json::to_string(&m).unwrap();
    assert!(!json.contains("file_types"), "{json}");
    let parsed: Manifest = serde_json::from_str(&json).unwrap();
    assert!(parsed.file_types.is_empty());
}

#[test]
fn 檔案類型_含有_exe_時讀取和寫入都失敗() {
    let files = sample_files();
    let mut m = manifest_for(&files);
    m.file_types = vec![FileType {
        ext: "exe".into(),
        name: None,
    }];
    let mut c = Cursor::new(Vec::new());
    let r = write_payload_with(&mut c, &m, files.iter().map(|f| f.1), &plain());
    let Err(PayloadError::ManifestInvalid(msg)) = r else {
        panic!("寫入應該失敗：{r:?}");
    };
    assert!(msg.starts_with("file_types "), "{msg}");
    assert!(c.into_inner().is_empty());

    let mut v = serde_json::to_value(manifest_for(&files)).unwrap();
    v["file_types"] = serde_json::json!([{ "ext": "exe" }]);
    let r = read_all(&build_raw_json(&v.to_string(), &files));
    let Err(PayloadError::ManifestInvalid(msg)) = r else {
        panic!("讀取應該失敗：{r:?}");
    };
    assert!(msg.starts_with("file_types "), "{msg}");
}

#[test]
fn 視窗比例以字串寫出和讀回() {
    for (aspect, text) in Aspect::ALL
        .into_iter()
        .zip(["10:7", "16:9", "4:3", "1:1", "3:4"])
    {
        let json = serde_json::to_string(&aspect).unwrap();
        assert_eq!(json, format!("\"{text}\""));
        assert_eq!(serde_json::from_str::<Aspect>(&json).unwrap(), aspect);
        let (w, h) = aspect.size();
        let (a, b) = text.split_once(':').unwrap();
        let (a, b): (u32, u32) = (a.parse().unwrap(), b.parse().unwrap());
        assert_eq!(w * b, h * a, "{text}");
    }
    assert!(serde_json::from_str::<Aspect>("\"3:2\"").is_err());
    assert_eq!(Aspect::default(), Aspect::Standard);
}

// ---------- 背景、比例和箭頭（任務單 196） ----------

/// 最小的假 PNG：簽名、IHDR 和補到指定長度的資料。
fn png_with_size(width: u32, height: u32, len: usize) -> Vec<u8> {
    let mut v = PNG_SIGNATURE.to_vec();
    v.extend_from_slice(&13u32.to_be_bytes());
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&width.to_be_bytes());
    v.extend_from_slice(&height.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0]);
    v.resize(len.max(v.len()), 0);
    v
}

/// 最小的假 JPEG：SOI 和指定的 SOF 標記，3 個元件。
fn jpeg_with_size(marker: u8, width: u16, height: u16) -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8, 0xFF, marker];
    v.extend_from_slice(&17u16.to_be_bytes());
    v.push(8);
    v.extend_from_slice(&height.to_be_bytes());
    v.extend_from_slice(&width.to_be_bytes());
    v.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    v
}

#[test]
fn 圖檔_讀出_png_和_jpeg_的格式和尺寸() {
    assert_eq!(
        image_info(&png_with_size(640, 480, 64)),
        Some((ImageFormat::Png, 640, 480))
    );
    assert_eq!(
        image_info(&jpeg_with_size(0xC0, 800, 600)),
        Some((ImageFormat::Jpeg, 800, 600))
    );
    assert_eq!(
        image_info(&jpeg_with_size(0xC2, 800, 600)),
        Some((ImageFormat::Jpeg, 800, 600))
    );
    for marker in 0xC0..=0xCF {
        let jpeg = jpeg_with_size(marker, 320, 240);
        let got = image_info(&jpeg);
        if matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            assert_eq!(got, None, "{marker:#x}");
        } else {
            assert_eq!(got, Some((ImageFormat::Jpeg, 320, 240)), "{marker:#x}");
        }
    }

    // SOF 之前有 APP1 和多個 FF。
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x06, 1, 2, 3, 4];
    jpeg.extend_from_slice(&[0xFF, 0xFF, 0xC0]);
    jpeg.extend_from_slice(&[
        0x00, 0x11, 8, 0, 100, 0, 200, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1,
    ]);
    assert_eq!(image_info(&jpeg), Some((ImageFormat::Jpeg, 200, 100)));

    // 沒有長度的標記可以跳過。
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xD0, 0xFF, 0x01];
    jpeg.extend_from_slice(&jpeg_with_size(0xC0, 123, 45)[2..]);
    assert_eq!(image_info(&jpeg), Some((ImageFormat::Jpeg, 123, 45)));
}

#[test]
fn 圖檔_不合格式或截斷時傳回_none() {
    assert_eq!(image_info(&[]), None);
    assert_eq!(image_info(b"GIF89a-not-an-image"), None);
    assert_eq!(image_info(b"\xFF\xD8\xFF\xD9"), None);
    assert_eq!(image_info(b"\xFF\xD8\xFF\xDA\x00\x02"), None);
    assert_eq!(image_info(&[0xFF, 0xD8, 0xFF]), None);

    assert_eq!(image_info(&png_with_size(0, 10, 64)), None);
    assert_eq!(image_info(&png_with_size(10, 0, 64)), None);
    assert_eq!(image_info(&png_with_size(0x8000_0000, 10, 64)), None);
    assert_eq!(image_info(&png_with_size(10, 0x8000_0000, 64)), None);
    assert_eq!(
        image_info(&png_with_size(0x7fff_ffff, 1, 64)),
        Some((ImageFormat::Png, 0x7fff_ffff, 1))
    );
    let mut bad_png = png_with_size(10, 10, 64);
    bad_png[8..12].copy_from_slice(&12u32.to_be_bytes());
    assert_eq!(image_info(&bad_png), None);

    assert_eq!(image_info(&jpeg_with_size(0xC0, 0, 10)), None);
    assert_eq!(image_info(&jpeg_with_size(0xC0, 10, 0)), None);

    // 長度是 0 或 1 的區段。
    for marker in [0xE0, 0xC0] {
        for len in [0u16, 1] {
            let jpeg = vec![0xFF, 0xD8, 0xFF, marker, 0, len as u8];
            assert_eq!(image_info(&jpeg), None, "{marker:#x} {len}");
        }
    }

    let png = png_with_size(10, 20, 64);
    for len in 0..24 {
        assert_eq!(image_info(&png[..len]), None, "PNG 截在 {len}");
    }
    for len in 0..png.len() {
        let _ = image_info(&png[..len]);
    }
    let jpeg = jpeg_with_size(0xC0, 10, 20);
    for len in 0..11 {
        assert_eq!(image_info(&jpeg[..len]), None, "JPEG 截在 {len}");
    }
    for len in 0..jpeg.len() {
        let _ = image_info(&jpeg[..len]);
    }
}

#[test]
fn 圖檔_隨機改位元組不會_panic() {
    let sources = [png_with_size(640, 480, 64), jpeg_with_size(0xC2, 800, 600)];
    let mut state = 0x1234_5678u32;
    let mut next = || {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        state
    };
    for source in &sources {
        for _ in 0..10_000 {
            let mut data = source.clone();
            for _ in 0..3 {
                let pos = next() as usize % data.len();
                data[pos] ^= (next() >> 16) as u8;
            }
            let _ = image_info(&data);
        }
    }
}

#[test]
fn 背景欄位_預設不寫進_json_而且舊清單讀得懂() {
    let m = manifest_for(&[("app.exe", b"")]);
    assert_eq!(m.aspect, Aspect::Standard);
    assert_eq!(m.background, None);
    assert_eq!(m.background_dark, None);
    assert_eq!(m.arrow_png, None);
    assert!(!m.arrow_hidden);
    assert_eq!(m.uninstall_background, None);
    assert!(!m.uninstall_plain);
    let json = serde_json::to_string(&m).unwrap();
    for key in [
        "aspect",
        "background",
        "background_dark",
        "arrow_png",
        "arrow_hidden",
        "uninstall_background",
        "uninstall_plain",
    ] {
        assert!(!json.contains(key), "{key}：{json}");
    }
    let parsed: Manifest = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, m);
}

#[test]
fn 背景欄位_null_是錯誤() {
    let base = serde_json::to_value(manifest_for(&[("app.exe", b"")])).unwrap();
    for key in [
        "aspect",
        "background",
        "background_dark",
        "arrow_png",
        "arrow_hidden",
        "uninstall_background",
        "uninstall_plain",
    ] {
        let mut v = base.clone();
        v[key] = serde_json::Value::Null;
        let r = serde_json::from_value::<Manifest>(v);
        assert!(r.is_err(), "{key} = null：{r:?}");
    }
}

#[test]
fn 背景欄位_太長的_base64_解碼前就拒絕() {
    let base = serde_json::to_value(manifest_for(&[("app.exe", b"")])).unwrap();
    let cases = [
        ("background", MAX_BACKGROUND_LEN.div_ceil(3) * 4 + 4),
        ("background_dark", MAX_BACKGROUND_LEN.div_ceil(3) * 4 + 4),
        ("arrow_png", MAX_ARROW_LEN.div_ceil(3) * 4 + 4),
        (
            "uninstall_background",
            MAX_BACKGROUND_LEN.div_ceil(3) * 4 + 4,
        ),
    ];
    for (field, len) in cases {
        let mut v = base.clone();
        v[field] = serde_json::json!("A".repeat(len));
        let Err(e) = serde_json::from_value::<Manifest>(v) else {
            panic!("{field} 應該失敗");
        };
        let msg = e.to_string();
        assert!(msg.contains(field), "{field}：{msg}");
        assert!(msg.contains("太大"), "{field}：{msg}");
    }
}

#[test]
fn 背景和箭頭_大小剛好上限可以_超過就拒絕() {
    let mut m = manifest_for(&[("app.exe", b"")]);
    m.background = Some(png_with_size(100, 100, MAX_BACKGROUND_LEN));
    m.validate().unwrap();
    m.background = Some(png_with_size(100, 100, MAX_BACKGROUND_LEN + 1));
    assert!(matches!(
        m.validate(),
        Err(PayloadError::ManifestInvalid(_))
    ));

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.background = Some(png_with_size(100, 100, 64));
    m.background_dark = Some(png_with_size(100, 100, MAX_BACKGROUND_LEN));
    m.validate().unwrap();
    m.background_dark = Some(png_with_size(100, 100, MAX_BACKGROUND_LEN + 1));
    assert!(matches!(
        m.validate(),
        Err(PayloadError::ManifestInvalid(_))
    ));

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.background = Some(png_with_size(100, 100, 64));
    m.uninstall_background = Some(png_with_size(100, 100, MAX_BACKGROUND_LEN));
    m.validate().unwrap();
    m.uninstall_background = Some(png_with_size(100, 100, MAX_BACKGROUND_LEN + 1));
    assert!(matches!(
        m.validate(),
        Err(PayloadError::ManifestInvalid(_))
    ));

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.arrow_png = Some(png_with_size(100, 100, MAX_ARROW_LEN));
    m.validate().unwrap();
    m.arrow_png = Some(png_with_size(100, 100, MAX_ARROW_LEN + 1));
    assert!(matches!(
        m.validate(),
        Err(PayloadError::ManifestInvalid(_))
    ));
}

#[test]
fn 背景和箭頭_寬高上限() {
    for (width, height, ok) in [
        (MAX_BACKGROUND_SIDE, MAX_BACKGROUND_SIDE, true),
        (MAX_BACKGROUND_SIDE + 1, MAX_BACKGROUND_SIDE, false),
        (MAX_BACKGROUND_SIDE, MAX_BACKGROUND_SIDE + 1, false),
    ] {
        let mut m = manifest_for(&[("app.exe", b"")]);
        m.background = Some(png_with_size(width, height, 64));
        let r = m.validate();
        assert_eq!(r.is_ok(), ok, "背景 {width}x{height}：{r:?}");

        let mut m = manifest_for(&[("app.exe", b"")]);
        m.background = Some(png_with_size(10, 10, 64));
        m.background_dark = Some(png_with_size(width, height, 64));
        let r = m.validate();
        assert_eq!(r.is_ok(), ok, "深色背景 {width}x{height}：{r:?}");

        let mut m = manifest_for(&[("app.exe", b"")]);
        m.background = Some(png_with_size(10, 10, 64));
        m.uninstall_background = Some(png_with_size(width, height, 64));
        let r = m.validate();
        assert_eq!(r.is_ok(), ok, "解除安裝背景 {width}x{height}：{r:?}");
    }

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.background = Some(jpeg_with_size(
        0xC2,
        MAX_BACKGROUND_SIDE as u16,
        MAX_BACKGROUND_SIDE as u16,
    ));
    m.validate().unwrap();

    for (width, height, ok) in [
        (MAX_ARROW_SIDE, MAX_ARROW_SIDE, true),
        (MAX_ARROW_SIDE + 1, MAX_ARROW_SIDE, false),
        (MAX_ARROW_SIDE, MAX_ARROW_SIDE + 1, false),
    ] {
        let mut m = manifest_for(&[("app.exe", b"")]);
        m.arrow_png = Some(png_with_size(width, height, 64));
        let r = m.validate();
        assert_eq!(r.is_ok(), ok, "箭頭 {width}x{height}：{r:?}");
    }

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.arrow_png = Some(jpeg_with_size(0xC0, 100, 100));
    assert!(matches!(
        m.validate(),
        Err(PayloadError::ManifestInvalid(_))
    ));

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.background = Some(b"GIF89a".to_vec());
    assert!(matches!(
        m.validate(),
        Err(PayloadError::ManifestInvalid(_))
    ));
}

#[test]
fn 背景欄位_矛盾或缺欄位是錯誤() {
    let mut m = manifest_for(&[("app.exe", b"")]);
    m.background_dark = Some(png_with_size(10, 10, 64));
    assert!(matches!(
        m.validate(),
        Err(PayloadError::ManifestInvalid(_))
    ));

    for aspect in Aspect::ALL {
        let mut m = manifest_for(&[("app.exe", b"")]);
        m.aspect = aspect;
        let r = m.validate();
        if aspect == Aspect::Standard {
            assert!(r.is_ok(), "{aspect:?}：{r:?}");
        } else {
            assert!(
                matches!(r, Err(PayloadError::ManifestInvalid(_))),
                "{aspect:?}"
            );
        }
    }

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.aspect = Aspect::Portrait;
    m.background = Some(png_with_size(10, 10, 64));
    m.validate().unwrap();

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.arrow_png = Some(png_with_size(10, 10, 64));
    m.arrow_hidden = true;
    assert!(matches!(
        m.validate(),
        Err(PayloadError::ManifestInvalid(_))
    ));

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.arrow_hidden = true;
    m.validate().unwrap();

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.arrow_png = Some(png_with_size(10, 10, 64));
    m.validate().unwrap();
}

#[test]
fn 比例背景和箭頭_寫得出也讀得回() {
    let files = [("app.exe", b"MZ".as_slice())];
    let background = png_with_size(800, 500, 128);
    let dark = jpeg_with_size(0xC2, 400, 300);
    let arrow = png_with_size(64, 64, 96);
    for aspect in Aspect::ALL {
        let mut m = manifest_for(&files);
        m.aspect = aspect;
        m.background = Some(background.clone());
        m.background_dark = Some(dark.clone());
        m.arrow_png = Some(arrow.clone());
        for opts in [xz_fast(), plain()] {
            let bytes = build_manifest(&m, &files, &opts);
            let (got, _) = read_all(&bytes).unwrap().unwrap();
            assert_eq!(got, m, "{aspect:?}");
        }
    }

    let mut m = manifest_for(&files);
    m.background = Some(background);
    m.arrow_hidden = true;
    let bytes = build_manifest(&m, &files, &plain());
    let (got, _) = read_all(&bytes).unwrap().unwrap();
    assert_eq!(got, m);

    let mut v = serde_json::to_value(manifest_for(&files)).unwrap();
    v["aspect"] = serde_json::json!("3:2");
    assert!(serde_json::from_value::<Manifest>(v).is_err());
}

#[test]
fn 三張上限背景_箭頭和_1mb_圖示的清單小於上限() {
    let mut m = manifest_for(&[("app.exe", b"")]);
    m.icon_png = Some(fake_png(MAX_ICON_LEN));
    m.background = Some(png_with_size(
        MAX_BACKGROUND_SIDE,
        MAX_BACKGROUND_SIDE,
        MAX_BACKGROUND_LEN,
    ));
    m.background_dark = Some(png_with_size(
        MAX_BACKGROUND_SIDE,
        MAX_BACKGROUND_SIDE,
        MAX_BACKGROUND_LEN,
    ));
    m.uninstall_background = Some(png_with_size(
        MAX_BACKGROUND_SIDE,
        MAX_BACKGROUND_SIDE,
        MAX_BACKGROUND_LEN,
    ));
    m.arrow_png = Some(png_with_size(MAX_ARROW_SIDE, MAX_ARROW_SIDE, MAX_ARROW_LEN));
    m.validate().unwrap();
    let len = serde_json::to_vec(&m).unwrap().len();
    assert!(len < MAX_MANIFEST_LEN as usize, "{len}");
}

// ---- 任務單 200：解除安裝畫面的背景圖和畫面設定檔 ----

#[test]
fn 解除安裝背景_矛盾的設定是錯誤() {
    let message = |m: &Manifest| match m.validate() {
        Err(PayloadError::ManifestInvalid(why)) => why,
        other => panic!("{other:?}"),
    };
    let image = png_with_size(10, 10, 64);

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.uninstall_background = Some(image.clone());
    assert_eq!(message(&m), "uninstall_background 沒有 background");

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.uninstall_plain = true;
    assert_eq!(message(&m), "uninstall_plain 沒有 background");

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.background = Some(image.clone());
    m.uninstall_background = Some(image.clone());
    m.uninstall_plain = true;
    assert_eq!(
        message(&m),
        "uninstall_background 和 uninstall_plain 不能同時設定"
    );

    m.uninstall_plain = false;
    m.validate().unwrap();
    m.uninstall_background = None;
    m.uninstall_plain = true;
    m.validate().unwrap();

    let mut m = manifest_for(&[("app.exe", b"")]);
    m.background = Some(image);
    m.uninstall_background = Some(b"GIF89a".to_vec());
    assert_eq!(message(&m), "uninstall_background 不是 PNG 或 JPEG");
}

#[test]
fn 解除安裝背景_寫得出也讀得回() {
    let files = [("app.exe", b"MZ".as_slice())];
    let mut other = manifest_for(&files);
    other.background = Some(png_with_size(800, 500, 128));
    other.uninstall_background = Some(jpeg_with_size(0xC0, 400, 300));
    let mut plain_screen = manifest_for(&files);
    plain_screen.background = Some(png_with_size(800, 500, 128));
    plain_screen.uninstall_plain = true;
    for m in [other, plain_screen] {
        let bytes = build_manifest(&m, &files, &plain());
        let (got, _) = read_all(&bytes).unwrap().unwrap();
        assert_eq!(got, m);
    }
}

#[test]
fn 畫面設定檔_依照清單的設定() {
    let light = png_with_size(800, 500, 128);
    let dark = png_with_size(400, 300, 96);
    let other = jpeg_with_size(0xC0, 400, 300);
    let arrow = png_with_size(64, 64, 96);

    let mut none = manifest_for(&[("app.exe", b"")]);
    none.validate().unwrap();
    let mut with_background = none.clone();
    with_background.aspect = Aspect::Wide;
    with_background.background = Some(light.clone());
    with_background.background_dark = Some(dark.clone());
    let mut plain_screen = with_background.clone();
    plain_screen.uninstall_plain = true;
    let mut replaced = with_background.clone();
    replaced.uninstall_background = Some(other.clone());
    none.aspect = Aspect::Standard;

    let cases = [
        ("沒有 background", none, Aspect::Standard, None, None),
        (
            "uninstall_plain",
            plain_screen,
            Aspect::Standard,
            None,
            None,
        ),
        (
            "有 uninstall_background",
            replaced,
            Aspect::Wide,
            Some(other),
            None,
        ),
        (
            "其他",
            with_background,
            Aspect::Wide,
            Some(light),
            Some(dark),
        ),
    ];
    let arrows = [(Some(arrow), false), (None, true), (None, false)];
    for (name, manifest, aspect, background, background_dark) in cases {
        for (arrow_png, arrow_hidden) in &arrows {
            let mut m = manifest.clone();
            m.arrow_png = arrow_png.clone();
            m.arrow_hidden = *arrow_hidden;
            m.validate().unwrap();
            let want = UninstallScreen {
                aspect,
                background: background.clone(),
                background_dark: background_dark.clone(),
                arrow_png: arrow_png.clone(),
                arrow_hidden: *arrow_hidden,
            };
            let got = UninstallScreen::from_manifest(&m);
            assert_eq!(got, want, "{name}");
            assert_eq!(
                got.is_default(),
                want == UninstallScreen::default(),
                "{name}"
            );
        }
    }
}

#[test]
fn 畫面設定檔_預設值的_json_是空的() {
    let screen = UninstallScreen::default();
    assert!(screen.is_default());
    let json = screen.to_json().unwrap();
    assert_eq!(json, b"{}");
    assert_eq!(UninstallScreen::from_json(&json).unwrap(), screen);
    // 不認識的欄位忽略。
    assert_eq!(
        UninstallScreen::from_json(br#"{"later":1}"#).unwrap(),
        screen
    );
}

#[test]
fn 畫面設定檔_寫得出也讀得回() {
    for aspect in Aspect::ALL {
        let screen = UninstallScreen {
            aspect,
            background: Some(png_with_size(800, 500, 128)),
            background_dark: Some(jpeg_with_size(0xC2, 400, 300)),
            arrow_png: Some(png_with_size(64, 64, 96)),
            arrow_hidden: false,
        };
        assert!(!screen.is_default());
        let json = screen.to_json().unwrap();
        assert_eq!(
            UninstallScreen::from_json(&json).unwrap(),
            screen,
            "{aspect:?}"
        );
    }
    let hidden = UninstallScreen {
        arrow_hidden: true,
        ..UninstallScreen::default()
    };
    let json = hidden.to_json().unwrap();
    assert_eq!(UninstallScreen::from_json(&json).unwrap(), hidden);
}

#[test]
fn 畫面設定檔_不合格就拒絕() {
    let rejected = |name: &str, bytes: &[u8]| {
        let r = UninstallScreen::from_json(bytes);
        assert!(
            matches!(r, Err(PayloadError::ManifestInvalid(_))),
            "{name}：{r:?}"
        );
    };
    let mut long = b"{}".to_vec();
    long.resize(MAX_SCREEN_LEN + 1, b' ');
    rejected("超過上限", &long);
    long.truncate(MAX_SCREEN_LEN);
    UninstallScreen::from_json(&long).unwrap();

    rejected("不是 JSON", b"{not json");
    rejected("空的", b"");
    for text in ["[]", "null", "1", "\"text\""] {
        rejected(text, text.as_bytes());
    }
    rejected("null 欄位", br#"{"background":null}"#);

    let json = |screen: UninstallScreen| screen.to_json().unwrap();
    let image = png_with_size(10, 10, 64);
    rejected(
        "background 不是圖片",
        &json(UninstallScreen {
            background: Some(b"GIF89a".to_vec()),
            ..UninstallScreen::default()
        }),
    );
    rejected(
        "只有 background_dark",
        &json(UninstallScreen {
            background_dark: Some(image.clone()),
            ..UninstallScreen::default()
        }),
    );
    rejected(
        "沒有背景而比例不是 10:7",
        &json(UninstallScreen {
            aspect: Aspect::Wide,
            ..UninstallScreen::default()
        }),
    );
    rejected(
        "箭頭的兩個欄位同時設定",
        &json(UninstallScreen {
            arrow_png: Some(image),
            arrow_hidden: true,
            ..UninstallScreen::default()
        }),
    );
}

#[test]
fn 畫面設定檔_上限的圖片放得下() {
    let background = png_with_size(MAX_BACKGROUND_SIDE, MAX_BACKGROUND_SIDE, MAX_BACKGROUND_LEN);
    let screen = UninstallScreen {
        aspect: Aspect::Portrait,
        background: Some(background.clone()),
        background_dark: Some(background),
        arrow_png: Some(png_with_size(MAX_ARROW_SIDE, MAX_ARROW_SIDE, MAX_ARROW_LEN)),
        arrow_hidden: false,
    };
    let json = screen.to_json().unwrap();
    assert!(json.len() <= MAX_SCREEN_LEN, "{}", json.len());
    assert_eq!(UninstallScreen::from_json(&json).unwrap(), screen);
}

#[test]
fn 壓縮的輸出和_xz_encoder_相同() {
    use liblzma::stream::{Check, MtStreamBuilder};
    use liblzma::write::XzEncoder;

    // 等級 0 的區塊是 1 MiB。
    const BLOCK: usize = 1 << 20;
    let opts = WriteOptions {
        codec: Codec::Xz,
        xz_preset: 0,
        xz_threads: 2,
    };
    for len in [0, 100_000, BLOCK, BLOCK * 3 + 123] {
        let data: Vec<u8> = (0..len as u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        let payload = build(&[("a.exe", &data)], &opts);

        let stream = MtStreamBuilder::new()
            .preset(opts.xz_preset)
            .threads(opts.xz_threads)
            .check(Check::Crc64)
            .encoder()
            .unwrap();
        let mut enc = XzEncoder::new_stream(Vec::new(), stream);
        enc.write_all(&data).unwrap();
        let want = enc.finish().unwrap();

        let json = serde_json::to_vec(&manifest_for(&[("a.exe", &data)])).unwrap();
        let start = fake_exe(None).len() + crate::format::HEADER_LEN + json.len();
        let got = &payload[start..];
        assert!(got == want, "{len}：{} 和 {}", got.len(), want.len());
    }
}

/// `flush` 一律失敗的寫入端。
struct FlushFails(Cursor<Vec<u8>>);

impl Write for FlushFails {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("停止"))
    }
}

impl Seek for FlushFails {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(pos)
    }
}

#[test]
fn flush_失敗時停止壓縮() {
    let data = vec![3u8; 3 << 20];
    let files: [(&str, &[u8]); 1] = [("a.exe", &data)];
    let err = write_payload(
        FlushFails(Cursor::new(Vec::new())),
        &manifest_for(&files),
        [&data[..]],
    )
    .unwrap_err();
    assert!(
        matches!(&err, PayloadError::Io(e) if e.to_string() == "停止"),
        "{err:?}"
    );
}
