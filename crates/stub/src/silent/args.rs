//! 無訊息模式的參數（ADR-0019 第 2 節）。
//!
//! 錯誤訊息使用英文，因為它會寫入記錄檔或顯示給系統管理員。

use std::path::PathBuf;

use payload::InstallScope;

/// 這次執行的工作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    Install,
    Uninstall,
}

/// 正在使用檔案的 App 要怎麼處理。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseApps {
    /// 不處理。
    No,
    /// `/closeapps`：要求 App 結束。
    Ask,
    /// `/forcecloseapps`：要求之後仍未結束時強制結束。
    Force,
}

/// 解析後的參數。
#[derive(Debug, PartialEq, Eq)]
pub struct Silent {
    /// 沒有指定範圍時是 `None`。
    pub scope: Option<InstallScope>,
    /// `/dir` 指定的安裝資料夾，結尾沒有 `\`。位置是否可以使用不在這裡檢查。
    pub dir: Option<PathBuf>,
    pub close_apps: CloseApps,
    pub allow_downgrade: bool,
}

/// 有任何一個以 `/` 開頭的參數。
pub fn is_silent(args: &[String]) -> bool {
    args.iter().any(|a| a.starts_with('/'))
}

/// 解析以 `/` 開頭的參數。測試用的參數要由呼叫的人先取出。
pub fn parse(job: Job, args: &[String]) -> Result<Silent, String> {
    let mut seen: Vec<String> = Vec::new();
    let mut quiet = false;
    let mut scope = None;
    let mut dir = None;
    let mut close = false;
    let mut force = false;
    let mut allow_downgrade = false;

    for arg in args {
        if !arg.starts_with('/') {
            return Err(format!("unknown argument: {arg}"));
        }
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (arg.as_str(), None),
        };
        // 只有參數名稱不分大小寫，值保留原本的大小寫。
        let name = name.to_ascii_lowercase();
        if seen.contains(&name) {
            return Err(format!("argument used more than once: {name}"));
        }
        let takes_value = match name.as_str() {
            "/dir" => true,
            "/quiet" | "/currentuser" | "/allusers" | "/closeapps" | "/forcecloseapps"
            | "/allowdowngrade" => false,
            _ => return Err(format!("unknown argument: {arg}")),
        };
        if !takes_value && value.is_some() {
            return Err(format!("argument does not take a value: {name}"));
        }
        let install_only = matches!(
            name.as_str(),
            "/currentuser" | "/allusers" | "/dir" | "/allowdowngrade"
        );
        if install_only && job == Job::Uninstall {
            return Err(format!("argument cannot be used to uninstall: {name}"));
        }
        match name.as_str() {
            "/quiet" => quiet = true,
            "/currentuser" | "/allusers" => {
                if scope.is_some() {
                    return Err("/currentuser and /allusers cannot be used together".to_string());
                }
                scope = Some(if name == "/allusers" {
                    InstallScope::Machine
                } else {
                    InstallScope::User
                });
            }
            "/dir" => dir = Some(parse_dir(value.unwrap_or_default())?),
            "/closeapps" => close = true,
            "/forcecloseapps" => force = true,
            _ => allow_downgrade = true,
        }
        seen.push(name);
    }

    if !quiet {
        return Err("/quiet is required".to_string());
    }
    Ok(Silent {
        scope,
        dir,
        close_apps: if force {
            CloseApps::Force
        } else if close {
            CloseApps::Ask
        } else {
            CloseApps::No
        },
        allow_downgrade,
    })
}

/// 檢查 `/dir=` 的值，回傳移除結尾 `\` 之後的路徑。
fn parse_dir(value: &str) -> Result<PathBuf, String> {
    if value.is_empty() {
        return Err("/dir requires a folder: /dir=<folder>".to_string());
    }
    // 只接受磁碟機代號開頭的完整路徑。UNC 路徑和 `\\?\`、`\\.\` 開頭的路徑都不符合。
    if !matches!(value.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic()) {
        return Err(format!(
            "/dir must be a full path with a drive letter: {value}"
        ));
    }
    if value
        .chars()
        .any(|c| c == '/' || c == '"' || c.is_control())
    {
        return Err(format!(
            "/dir contains characters that are not allowed: {value}"
        ));
    }
    // 只有整層的名稱是 `..` 才拒絕，`My..App` 這種名稱可以使用。
    if value.split('\\').any(|part| part == "..") {
        return Err(format!("/dir cannot contain a \"..\" folder: {value}"));
    }
    let trimmed = value.trim_end_matches('\\');
    // 移除之後只剩磁碟機代號和冒號。
    if trimmed.len() <= 2 {
        return Err(format!("/dir cannot be the root of a drive: {value}"));
    }
    Ok(PathBuf::from(trimmed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOBS: [Job; 2] = [Job::Install, Job::Uninstall];

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|a| a.to_string()).collect()
    }

    fn run(job: Job, args: &[&str]) -> Result<Silent, String> {
        parse(job, &strings(args))
    }

    fn assert_err(job: Job, args: &[&str]) {
        let got = run(job, args);
        assert!(got.is_err(), "{job:?} {args:?}：{got:?}");
    }

    fn defaults() -> Silent {
        Silent {
            scope: None,
            dir: None,
            close_apps: CloseApps::No,
            allow_downgrade: false,
        }
    }

    fn dir_of(value: &str) -> Option<PathBuf> {
        run(Job::Install, &["/quiet", &format!("/dir={value}")])
            .unwrap()
            .dir
    }

    #[test]
    fn 是否為無訊息模式() {
        assert!(!is_silent(&[]));
        assert!(!is_silent(&strings(&["--log", r"C:\x"])));
        assert!(is_silent(&strings(&["--log", "/quiet"])));
        assert!(is_silent(&strings(&["/unknown"])));
    }

    #[test]
    fn 只有_quiet_使用預設值() {
        for job in JOBS {
            assert_eq!(run(job, &["/quiet"]), Ok(defaults()));
        }
    }

    #[test]
    fn 全部的參數一起使用() {
        let got = run(
            Job::Install,
            &[
                r"/dir=D:\Apps\My App",
                "/allusers",
                "/closeapps",
                "/forcecloseapps",
                "/allowdowngrade",
                "/quiet",
            ],
        );
        assert_eq!(
            got,
            Ok(Silent {
                scope: Some(InstallScope::Machine),
                dir: Some(PathBuf::from(r"D:\Apps\My App")),
                close_apps: CloseApps::Force,
                allow_downgrade: true,
            })
        );
        let got = run(Job::Uninstall, &["/quiet", "/closeapps", "/forcecloseapps"]);
        assert_eq!(got.unwrap().close_apps, CloseApps::Force);
        let got = run(Job::Install, &["/quiet", "/currentuser"]);
        assert_eq!(got.unwrap().scope, Some(InstallScope::User));
    }

    #[test]
    fn 結束_app_的參數() {
        for job in JOBS {
            for (arg, expected) in [
                ("/closeapps", CloseApps::Ask),
                ("/forcecloseapps", CloseApps::Force),
            ] {
                assert_eq!(run(job, &["/quiet", arg]).unwrap().close_apps, expected);
            }
            let got = run(job, &["/forcecloseapps", "/closeapps", "/quiet"]);
            assert_eq!(got.unwrap().close_apps, CloseApps::Force);
        }
    }

    #[test]
    fn 名稱不分大小寫而路徑保留大小寫() {
        for job in JOBS {
            assert_eq!(run(job, &["/QUIET"]), Ok(defaults()));
        }
        let got = run(Job::Install, &["/Quiet", r"/DiR=c:\MyApp", "/AllUsers"]).unwrap();
        assert_eq!(got.dir.unwrap().as_os_str(), r"c:\MyApp");
        assert_eq!(got.scope, Some(InstallScope::Machine));
    }

    #[test]
    fn 沒有_quiet() {
        for job in JOBS {
            assert_err(job, &[]);
            assert_err(job, &["/closeapps"]);
        }
        assert_err(Job::Install, &[r"/dir=C:\a"]);
    }

    #[test]
    fn 同一個參數出現兩次() {
        for job in JOBS {
            assert_err(job, &["/quiet", "/quiet"]);
            assert_err(job, &["/quiet", "/QUIET"]);
            assert_err(job, &["/quiet", "/closeapps", "/CloseApps"]);
        }
        assert_err(Job::Install, &["/quiet", r"/dir=C:\a", r"/DIR=C:\b"]);
        assert_err(Job::Install, &["/quiet", "/allusers", "/allusers"]);
    }

    #[test]
    fn 不認得的內容() {
        for job in JOBS {
            for bad in ["/s", "/", "/quiet2", "quiet", "--log", "", "/x=1"] {
                assert_err(job, &["/quiet", bad]);
            }
        }
    }

    #[test]
    fn 不接受值的參數帶有等號() {
        for job in JOBS {
            assert_err(job, &["/quiet=1"]);
            assert_err(job, &["/quiet="]);
            for arg in ["/closeapps=1", "/forcecloseapps="] {
                assert_err(job, &["/quiet", arg]);
            }
        }
        for arg in ["/currentuser=1", "/allusers=", "/allowdowngrade=yes"] {
            assert_err(Job::Install, &["/quiet", arg]);
        }
    }

    #[test]
    fn 解除安裝不接受安裝專用的參數() {
        for arg in ["/currentuser", "/allusers", r"/dir=C:\a", "/allowdowngrade"] {
            assert!(run(Job::Install, &["/quiet", arg]).is_ok(), "{arg}");
            assert_err(Job::Uninstall, &["/quiet", arg]);
        }
    }

    #[test]
    fn 兩種範圍同時使用() {
        for job in JOBS {
            assert_err(job, &["/quiet", "/currentuser", "/allusers"]);
            assert_err(job, &["/quiet", "/allusers", "/currentuser"]);
        }
    }

    #[test]
    fn dir_沒有值() {
        for job in JOBS {
            assert_err(job, &["/quiet", "/dir"]);
            assert_err(job, &["/quiet", "/dir="]);
        }
    }

    #[test]
    fn dir_不是磁碟機代號開頭的完整路徑() {
        for job in JOBS {
            for bad in [
                "C:foo",
                "C:",
                r"\foo",
                "foo",
                r"\\server\share\x",
                r"\\?\C:\x",
                r"\\.\C:\x",
                r"1:\x",
                r"中:\x",
            ] {
                assert_err(job, &["/quiet", &format!("/dir={bad}")]);
            }
        }
    }

    #[test]
    fn dir_含有不可以使用的內容() {
        for job in JOBS {
            for bad in [
                r"C:\a\..\b",
                r"C:\a\..",
                r"C:\..\a",
                r"C:\a\..\",
                r"C:\a/b",
                "C:/a",
                "C:\\a\"",
                "C:\\a\nb",
                "C:\\a\0",
                "C:\\a\u{7f}",
            ] {
                assert_err(job, &["/quiet", &format!("/dir={bad}")]);
            }
        }
    }

    #[test]
    fn dir_名稱裡有連續的點() {
        for value in [r"C:\My..App", r"C:\..a\b", r"C:\a..\b", r"C:\a\..."] {
            assert_eq!(dir_of(value).unwrap().as_os_str(), value);
        }
    }

    #[test]
    fn dir_結尾的反斜線() {
        for value in [r"C:\a", r"C:\a\", r"C:\a\\\"] {
            assert_eq!(dir_of(value).unwrap().as_os_str(), r"C:\a", "{value}");
        }
        // 只以第一個 `=` 分開名稱和值。
        assert_eq!(dir_of(r"C:\a=b").unwrap().as_os_str(), r"C:\a=b");
        for job in JOBS {
            assert_err(job, &["/quiet", r"/dir=C:\"]);
            assert_err(job, &["/quiet", r"/dir=C:\\\"]);
        }
    }
}
