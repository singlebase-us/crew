use super::*;

const URL: &str =
    "https://github.com/singlebase-us/crew/releases/latest/download/crew-release.json";

#[test]
fn curl_argv_is_https_only() {
    assert_eq!(
        argv(Platform::Unix, "", URL, 20, 262_144, false),
        [
            "curl",
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "20",
            "--max-filesize",
            "262144",
            URL,
        ]
    );
    assert_eq!(
        argv(Platform::Windows, r"C:\Windows", URL, 10, 65_536, false),
        [
            r"C:\Windows\System32\curl.exe",
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "10",
            "--max-filesize",
            "65536",
            URL,
        ]
    );
}

#[test]
fn file_urls_only_from_the_override() {
    let file = "file:///srv/releases/latest/download/crew-release.json";
    let override_file = Some("file:///srv/releases");
    // 地址是 file:// 且覆盖也是 file://：才放行。
    assert!(allow_file(file, override_file));
    // 没有覆盖、覆盖是 https、覆盖为空：file:// 地址一律不放行（curl 自己会拒绝）。
    assert!(!allow_file(file, None));
    assert!(!allow_file(file, Some("https://mirror.example/releases")));
    assert!(!allow_file(file, Some("")));
    // 有 file 覆盖时，别的 https 地址（hc 的 latest.json）仍只许 https。
    assert!(!allow_file(URL, override_file));
    assert_eq!(
        argv(
            Platform::Unix,
            "",
            URL,
            20,
            1024,
            allow_file(URL, override_file)
        ),
        [
            "curl",
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "20",
            "--max-filesize",
            "1024",
            URL,
        ]
    );
    assert_eq!(
        argv(
            Platform::Unix,
            "",
            file,
            20,
            1024,
            allow_file(file, override_file)
        ),
        [
            "curl",
            "-fsSL",
            "--proto",
            "=file",
            "--max-time",
            "20",
            "--max-filesize",
            "1024",
            file,
        ]
    );
}
