use super::*;
use crate::error::ErrorKind;

fn os(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

#[test]
fn installer_argv_is_exact() {
    let argv = installer_argv(
        Platform::Unix,
        Some("/usr/bin/setsid"),
        "unused",
        Path::new("/tmp/crew-update-1-ab.log"),
        Path::new("/tmp/crew-update-script-1-cd.sh"),
        Path::new("/home/u/.local/bin"),
        "0.2.0",
    );
    assert_eq!(
        argv,
        os(&[
            "/usr/bin/setsid",
            "/bin/sh",
            "-c",
            "exec >\"$1\" 2>&1 </dev/null; shift; exec /bin/sh \"$@\"",
            "sh",
            "/tmp/crew-update-1-ab.log",
            "/tmp/crew-update-script-1-cd.sh",
            "--dir",
            "/home/u/.local/bin",
            "--version",
            "0.2.0",
        ])
    );
    // 没有 setsid（例如 macOS）：同一串，只是没有第一项。
    let plain = installer_argv(
        Platform::Unix,
        None,
        "unused",
        Path::new("/tmp/l.log"),
        Path::new("/tmp/s.sh"),
        Path::new("/d"),
        "0.2.0",
    );
    assert_eq!(plain[0], OsString::from("/bin/sh"));
    assert_eq!(plain.len(), 10);

    let win = installer_argv(
        Platform::Windows,
        None,
        r"C:\Windows",
        Path::new(r"C:\Temp\crew-update-1-ab.log"),
        Path::new(r"C:\Temp\crew-update-script-1-cd.ps1"),
        Path::new(r"C:\Users\u\AppData\Local\Programs\crew"),
        "0.2.0",
    );
    assert_eq!(
        win,
        os(&[
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            r"C:\Temp\crew-update-script-1-cd.ps1",
            "-Version",
            "0.2.0",
            "-InstallDir",
            r"C:\Users\u\AppData\Local\Programs\crew",
            "-NoModifyPath",
        ])
    );
}

#[test]
fn urls_follow_the_release_layout() {
    let base = "file:///srv/releases";
    assert_eq!(
        asset_url(base, None, "crew-release.json"),
        "file:///srv/releases/latest/download/crew-release.json"
    );
    assert_eq!(
        asset_url(base, Some("0.2.0"), "install.sh"),
        "file:///srv/releases/download/v0.2.0/install.sh"
    );
}

#[test]
fn target_version_must_be_three_numbers() {
    assert_eq!(parse_target("0.2.0").unwrap(), "0.2.0");
    for bad in ["0.2", "v0.2.0", "latest", "0.2.0-rc1"] {
        let err = parse_target(bad).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Usage, "{bad}");
        assert_eq!(err.exit_code(), 2);
    }
}

#[test]
fn verdict_needs_a_clean_exit_and_the_target_version() {
    let exe = Path::new("/home/u/.local/bin/crew");
    let ok = |exit, after: &str| verdict(Platform::Unix, exit, Ok(after.to_owned()), "0.2.0", exe);
    assert_eq!(ok(Some(0), "0.2.0"), Ok(None));

    let failed = ok(Some(7), "0.2.0").unwrap_err();
    assert_eq!(failed.error, "the install script exited with code 7");
    let signalled = ok(None, "0.2.0").unwrap_err();
    assert_eq!(
        signalled.error,
        "the install script was stopped by a signal"
    );

    // 脚本说成功，但程序还是旧版本：以 `--version` 为准。
    let stale = ok(Some(0), "0.1.0").unwrap_err();
    assert_eq!(
        stale.error,
        "the install script finished but /home/u/.local/bin/crew still reports 0.1.0"
    );
    assert!(
        stale.hint.contains("another crew may come first on PATH"),
        "{}",
        stale.hint
    );

    let broken = verdict(
        Platform::Unix,
        Some(0),
        Err("it exited with exit status: 127".to_owned()),
        "0.2.0",
        exe,
    )
    .unwrap_err();
    assert_eq!(
        broken.error,
        "the install script finished but /home/u/.local/bin/crew does not run: it exited with exit status: 127"
    );
}

#[test]
fn check_says_whether_a_newer_release_exists() {
    let manifest = |version: &str| Manifest {
        version: version.to_owned(),
        api_level: Some(9),
        notes_url: None,
        assets: Vec::new(),
        missing: Vec::new(),
    };
    let ctx = Context {
        os: Platform::Unix,
        exe: PathBuf::from("/home/u/.cargo/bin/crew"),
        build: Build::Source {
            commit: "abc1234".to_owned(),
        },
    };
    let plan = ctx.plan();
    let newer = UpdateCheck::new(&ctx, &plan, &manifest("99.0.0")).unwrap();
    assert!(newer.newer && !newer.updatable);
    assert_eq!(newer.build, "source");
    assert_eq!(
        newer.render(),
        format!(
            "crew 99.0.0 is available (you have {}); run crew update\nnote: this crew was built from source (commit abc1234)",
            current_version()
        )
    );
    let same = UpdateCheck::new(&ctx, &plan, &manifest(current_version())).unwrap();
    assert!(!same.newer);
    assert_eq!(
        same.render(),
        format!("crew {} is up to date", current_version())
    );
}

#[test]
fn restart_note_tells_windows_users_to_restart_the_app() {
    assert_eq!(
        restart_note(Platform::Unix),
        "crew serve and crew mcp processes that are already running keep the old version until they restart"
    );
    assert_eq!(
        restart_note(Platform::Windows),
        "restart crew app to run the new version; crew serve and crew mcp processes that are already running keep the old version until they restart"
    );
}
