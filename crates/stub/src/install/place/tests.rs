use std::process::Command;

use super::*;
use crate::env::testing::TestEnv;

/// 用 `mklink /J` 建 junction，只指向測試自己的暫存資料夾。
fn junction(link: &Path, target: &Path) {
    let out = Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(link)
        .arg(target)
        .output()
        .expect("執行 mklink 失敗");
    assert!(out.status.success(), "mklink 失敗：{out:?}");
}

/// `dir` 底下所有項目的路徑。
fn listing(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(listing(&path));
        }
        found.push(path);
    }
    found.sort();
    found
}

/// 呼叫 `create`，傳回結果、`parents` 和 `created`。
fn run_create(env: &Env, place: &Place) -> (Result<(), PlaceError>, u32, bool) {
    let mut parents = 0;
    let mut created = false;
    let result = create(env, place, &mut parents, &mut created);
    (result, parents, created)
}

#[test]
fn 目前使用者_上層存在_建立安裝資料夾() {
    let t = TestEnv::new();
    let dir = t.root.join("App");
    let place = check(&t.env, &dir).unwrap();
    assert!(place.missing.is_empty());
    let (result, parents, created) = run_create(&t.env, &place);
    result.unwrap();
    assert!(dir.is_dir());
    assert_eq!((parents, created), (0, true));
}

#[test]
fn 目前使用者_上層不存在_傳回第一個不存在的上層() {
    let t = TestEnv::new();
    let first = t.root.join("a");
    let err = check(&t.env, &first.join("b").join("App")).unwrap_err();
    assert!(
        matches!(&err, PlaceError::ParentMissing(p) if *p == first),
        "{err:?}"
    );
    assert!(!first.exists());
}

#[test]
fn 所有使用者_兩層上層不存在_全部建立() {
    let t = TestEnv::new();
    let env = &t.env_all_users;
    let a = t.root.join("a");
    let b = a.join("b");
    let dir = b.join("App");
    let place = check(env, &dir).unwrap();
    assert_eq!(place.missing, [a, b]);
    let (result, parents, created) = run_create(env, &place);
    result.unwrap();
    assert!(dir.is_dir());
    assert_eq!((parents, created), (2, true));
}

#[test]
fn 安裝資料夾已經存在_可以繼續() {
    let t = TestEnv::new();
    let dir = t.root.join("App");
    fs::create_dir(&dir).unwrap();
    for env in [&t.env, &t.env_all_users] {
        let place = check(env, &dir).unwrap();
        let (result, parents, created) = run_create(env, &place);
        result.unwrap();
        assert_eq!((parents, created), (0, false));
    }
}

#[test]
fn 中間是_junction_不接受而且目標沒有改變() {
    let t = TestEnv::new();
    let target = t.root.join("target");
    fs::create_dir(&target).unwrap();
    let link = t.root.join("link");
    junction(&link, &target);
    for env in [&t.env, &t.env_all_users] {
        for dir in [link.join("App"), link.clone()] {
            let err = check(env, &dir).unwrap_err();
            assert!(
                matches!(&err, PlaceError::NotPlainFolder(p) if *p == link),
                "{err:?}"
            );
        }
    }
    assert!(listing(&target).is_empty());
    fs::remove_dir(&link).unwrap();
}

#[test]
fn 中間是檔案_不接受() {
    let t = TestEnv::new();
    let file = t.root.join("file");
    fs::write(&file, b"x").unwrap();
    for env in [&t.env, &t.env_all_users] {
        for dir in [file.join("App"), file.clone()] {
            let err = check(env, &dir).unwrap_err();
            assert!(
                matches!(&err, PlaceError::NotPlainFolder(p) if *p == file),
                "{err:?}"
            );
        }
    }
    assert_eq!(fs::read(&file).unwrap(), b"x");
}

#[test]
fn 不存在的磁碟機_不接受() {
    let t = TestEnv::new();
    let root = ('D'..='Z')
        .rev()
        .map(|c| format!("{c}:\\"))
        .find(|root| fs::metadata(root).is_err())
        .expect("找不到沒有使用的磁碟機代號");
    let dir = Path::new(&root).join("Apps").join("App");
    for env in [&t.env, &t.env_all_users] {
        let err = check(env, &dir).unwrap_err();
        assert!(matches!(err, PlaceError::NotFixedDrive), "{err:?}");
    }
}

#[test]
fn 不是磁碟機開頭或含有上一層的路徑_不接受() {
    let t = TestEnv::new();
    for dir in [r"\\server\share\App", r"Apps\App", r"\\?\C:\Apps\App"] {
        let err = check(&t.env, Path::new(dir)).unwrap_err();
        assert!(matches!(err, PlaceError::NotFixedDrive), "{dir}：{err:?}");
    }
    let dots = t.root.join("a").join("..").join("App");
    for dir in [dots.as_path(), Path::new(r"C:\"), Path::new("C:App")] {
        let err = check(&t.env, dir).unwrap_err();
        assert!(
            matches!(err, PlaceError::NotPlainFolder(_)),
            "{}：{err:?}",
            dir.display()
        );
    }
}

#[test]
fn 檢查之後上層被建立_create_失敗() {
    let t = TestEnv::new();
    let env = &t.env_all_users;
    let a = t.root.join("a");
    let b = a.join("b");
    let place = check(env, &b.join("App")).unwrap();
    fs::create_dir(&a).unwrap();
    let (result, parents, created) = run_create(env, &place);
    let err = result.unwrap_err();
    assert!(
        matches!(&err, PlaceError::Io(p, e)
            if *p == a && e.kind() == io::ErrorKind::AlreadyExists),
        "{err:?}"
    );
    assert_eq!((parents, created), (0, false));
    // 別的程式建立的資料夾不刪除。
    assert!(a.is_dir());
    assert!(listing(&a).is_empty());
}

#[test]
fn 第二層建立失敗_第一層刪除() {
    let t = TestEnv::new();
    let env = &t.env_all_users;
    let a = t.root.join("a");
    let other = t.root.join("other");
    let mut place = check(env, &a.join("b").join("App")).unwrap();
    // 第二層換成別的程式已經建立的資料夾，讓它在第一層建立之後失敗。
    fs::create_dir(&other).unwrap();
    place.missing = vec![a.clone(), other.clone()];
    let (result, parents, created) = run_create(env, &place);
    let err = result.unwrap_err();
    assert!(
        matches!(&err, PlaceError::Io(p, e)
            if *p == other && e.kind() == io::ErrorKind::AlreadyExists),
        "{err:?}"
    );
    assert_eq!((parents, created), (0, false));
    assert!(!a.exists());
    assert!(other.is_dir());
}

#[test]
fn 安裝資料夾被其他程式建立_刪除這次建立的上層() {
    let t = TestEnv::new();
    let env = &t.env_all_users;
    let a = t.root.join("a");
    let b = a.join("b");
    let other = t.root.join("other");
    let mut place = check(env, &b.join("App")).unwrap();
    // 安裝資料夾換成別的程式在檢查之後建立的資料夾。
    fs::create_dir(&other).unwrap();
    fs::write(other.join("file"), b"x").unwrap();
    place.dir = other.clone();
    let (result, parents, created) = run_create(env, &place);
    let err = result.unwrap_err();
    assert!(
        matches!(&err, PlaceError::Io(p, e)
            if *p == other && e.kind() == io::ErrorKind::AlreadyExists),
        "{err:?}"
    );
    assert_eq!((parents, created), (0, false));
    assert!(!a.exists());
    assert_eq!(fs::read(other.join("file")).unwrap(), b"x");
}

#[test]
fn 上層放入其他檔案_不刪除() {
    let t = TestEnv::new();
    let a = t.root.join("a");
    let b = a.join("b");
    fs::create_dir_all(&b).unwrap();
    let file = a.join("file");
    fs::write(&file, b"x").unwrap();
    let mut parents = 2;
    remove_made(&[a.clone(), b.clone()], &mut parents);
    // 下層是空的，所以刪除；上層含有檔案，所以停止。
    assert_eq!(parents, 1);
    assert!(!b.exists());
    assert_eq!(fs::read(&file).unwrap(), b"x");
}

#[test]
fn 檢查之後安裝資料夾被建立_create_失敗() {
    let t = TestEnv::new();
    let dir = t.root.join("App");
    for env in [&t.env, &t.env_all_users] {
        let place = check(env, &dir).unwrap();
        fs::create_dir(&dir).unwrap();
        let (result, parents, created) = run_create(env, &place);
        assert!(matches!(result, Err(PlaceError::Io(..))));
        assert_eq!((parents, created), (0, false));
        fs::remove_dir(&dir).unwrap();
    }
}

#[test]
fn 檢查之後安裝資料夾換成_junction_create_失敗() {
    let t = TestEnv::new();
    let dir = t.root.join("App");
    let target = t.root.join("target");
    fs::create_dir(&dir).unwrap();
    fs::create_dir(&target).unwrap();
    let place = check(&t.env, &dir).unwrap();
    fs::remove_dir(&dir).unwrap();
    junction(&dir, &target);
    let (result, _, created) = run_create(&t.env, &place);
    assert!(matches!(result, Err(PlaceError::NotPlainFolder(_))));
    assert!(!created);
    assert!(listing(&target).is_empty());
    fs::remove_dir(&dir).unwrap();
}

#[test]
fn check_不改變任何東西() {
    let t = TestEnv::new();
    fs::create_dir(t.root.join("a")).unwrap();
    let before = listing(&t.root);
    check(&t.env, &t.root.join("a").join("App")).unwrap();
    check(&t.env_all_users, &t.root.join("b").join("App")).unwrap();
    assert!(check(&t.env, &t.root.join("b").join("App")).is_err());
    assert_eq!(listing(&t.root), before);
}

// 下面兩項使用正式的所有使用者環境，只能呼叫唯讀的 `check`。

#[test]
fn 正式環境_暫存資料夾底下_不受保護() {
    let env = Env::all_users().unwrap();
    let t = TestEnv::new();
    let err = check(&env, &t.root.join("App")).unwrap_err();
    assert!(matches!(err, PlaceError::NotProtected(_)), "{err:?}");
}

#[test]
fn 正式環境_program_files_底下兩層不存在_可以建立() {
    let env = Env::all_users().unwrap();
    let t = TestEnv::new();
    // 暫存根目錄的名稱是隨機的，拿來避免和真的資料夾同名。
    let parent = env.programs_dir.join(t.root.file_name().unwrap());
    let dir = parent.join("App");
    let place = check(&env, &dir).unwrap();
    assert_eq!(place.missing, [parent.as_path()]);
    assert!(!place.existed);
    assert!(!parent.exists());
}
