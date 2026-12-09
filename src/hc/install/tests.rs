use super::job::{Log, Splitter, Throttle, clean_line};
use super::*;
#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

fn os(s: &str) -> &OsStr {
    OsStr::new(s)
}

/// 只有 `files` 里的路径算存在。
fn only(files: &[&str]) -> impl Fn(&Path) -> bool {
    let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    move |p| files.iter().any(|f| f == p)
}

fn located(via: Via, program: &str) -> Located {
    Located {
        program: PathBuf::from(program),
        via,
        install_dir: Some(PathBuf::from("/home/u/.local/bin")),
        env_on_path: None,
        os: Platform::Unix,
    }
}

fn status_of(state: State, version: Option<&str>, via: Via) -> HcStatus {
    HcStatus {
        state,
        version: version.map(str::to_owned),
        located: located(via, "/home/u/.local/bin/hc"),
        problem: None,
    }
}

#[test]
fn locate_prefers_crew_hc_then_path_then_install_dir() {
    let home = Path::new("/home/u");
    let path = Some(os("/usr/local/bin::/usr/bin"));
    let all = only(&[
        "/usr/bin/hc",
        "/home/u/.local/bin/hc",
        "/home/u/.local/bin/herdr-core",
    ]);
    let env = locate(
        Some(os("/opt/hc")),
        path,
        Some(home),
        None,
        None,
        Platform::Unix,
        &all,
    );
    assert_eq!(
        (env.program.as_path(), env.via),
        (Path::new("/opt/hc"), Via::Env),
        "CREW_HC 原样用、不走兜底"
    );
    let on_path = locate(
        Some(os("")),
        path,
        Some(home),
        None,
        None,
        Platform::Unix,
        &all,
    );
    assert_eq!(
        (on_path.program.as_path(), on_path.via),
        (Path::new("/usr/bin/hc"), Via::Path),
        "空的 CREW_HC 当没设"
    );
    let dir = only(&["/home/u/.local/bin/hc", "/home/u/.local/bin/herdr-core"]);
    let fallback = locate(None, path, Some(home), None, None, Platform::Unix, &dir);
    assert_eq!(
        (fallback.program.as_path(), fallback.via),
        (Path::new("/home/u/.local/bin/hc"), Via::InstallDir)
    );
    let core = only(&["/srv/hc/herdr-core"]);
    let custom = locate(
        None,
        path,
        Some(home),
        None,
        Some(os("/srv/hc/")),
        Platform::Unix,
        &core,
    );
    assert_eq!(
        (
            custom.program.as_path(),
            custom.via,
            custom.install_dir.as_deref()
        ),
        (
            Path::new("/srv/hc/herdr-core"),
            Via::InstallDir,
            Some(Path::new("/srv/hc/"))
        ),
        "HC_INSTALL_DIR 优先于默认目录；只有 herdr-core 也算"
    );
    let none = locate(
        None,
        path,
        Some(home),
        None,
        None,
        Platform::Unix,
        only(&[]),
    );
    assert_eq!(
        (none.program.as_path(), none.via),
        (Path::new("hc"), Via::None)
    );
    assert_eq!(
        none.install_dir.as_deref(),
        Some(Path::new("/home/u/.local/bin"))
    );
    let homeless = locate(None, None, None, None, None, Platform::Unix, only(&[]));
    assert_eq!(homeless.install_dir, None);
}

#[test]
fn locate_uses_localappdata_on_windows() {
    let lad = Some(os(r"C:\Users\u\AppData\Local"));
    let path = Some(os(r"C:\Windows\System32;C:\tools"));
    let found = locate(
        None,
        path,
        None,
        lad,
        None,
        Platform::Windows,
        only(&[r"C:\Users\u\AppData\Local\Programs\herdr-core\herdr-core.exe"]),
    );
    assert_eq!(
        (found.program.as_path(), found.via),
        (
            Path::new(r"C:\Users\u\AppData\Local\Programs\herdr-core\herdr-core.exe"),
            Via::InstallDir
        )
    );
    let on_path = locate(
        None,
        path,
        None,
        lad,
        None,
        Platform::Windows,
        only(&[r"C:\tools\hc.exe"]),
    );
    assert_eq!(
        (on_path.program.as_path(), on_path.via),
        (Path::new(r"C:\tools\hc.exe"), Via::Path),
        "PATH 按 ; 切、文件名带 .exe"
    );
    let plain = locate(
        None,
        path,
        None,
        lad,
        None,
        Platform::Windows,
        only(&[r"C:\tools\hc"]),
    );
    assert_eq!(plain.via, Via::None, "Windows 上不认没有 .exe 的 hc");
    assert_eq!(
        plain.install_dir.as_deref(),
        Some(Path::new(r"C:\Users\u\AppData\Local\Programs\herdr-core"))
    );
}

#[test]
fn fallback_dir_goes_first_on_the_child_path() {
    let dir = Path::new("/home/u/.local/bin");
    assert_eq!(
        child_path(dir, Some(os("/usr/bin:/bin")), Platform::Unix),
        OsString::from("/home/u/.local/bin:/usr/bin:/bin")
    );
    assert_eq!(
        child_path(dir, None, Platform::Unix),
        OsString::from("/home/u/.local/bin")
    );
    assert_eq!(
        child_path(
            Path::new(r"C:\hc"),
            Some(os(r"C:\Windows")),
            Platform::Windows
        ),
        OsString::from(r"C:\hc;C:\Windows")
    );
    let fallback = located(Via::InstallDir, "/home/u/.local/bin/hc");
    let command = hc_command(&fallback, Some(os("/usr/bin")));
    assert_eq!(command.program, PathBuf::from("/home/u/.local/bin/hc"));
    assert_eq!(
        command.envs(),
        [("PATH", os("/home/u/.local/bin:/usr/bin"))]
    );
    for via in [Via::Env, Via::Path, Via::None] {
        let command = hc_command(&located(via, "/usr/bin/hc"), Some(os("/usr/bin")));
        assert!(command.envs().is_empty(), "{via:?} 不改子进程的 PATH");
    }
}

#[test]
fn install_job_env_carries_the_fallback_dir() {
    let before = status_of(State::Ok, Some("0.1.21"), Via::InstallDir);
    let envs = job_envs(&before, Some(os("/usr/bin")));
    let borrowed: Vec<(&str, &OsStr)> = envs.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
    let argv = install_argv(Platform::Unix, None, "", Path::new("/tmp/x.log"));
    let cmd = command(&argv, &borrowed, Group::Pgid, None).unwrap();
    let mut seen: Vec<(String, Option<String>)> = cmd
        .get_envs()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.map(|v| v.to_string_lossy().into_owned()),
            )
        })
        .collect();
    seen.sort();
    assert_eq!(
        seen,
        [
            ("HC_BUNDLE_ONLY".to_owned(), None),
            ("HC_VERSION".to_owned(), None),
            ("HERDR_RELEASES_URL".to_owned(), None),
            (
                "PATH".to_owned(),
                Some("/home/u/.local/bin:/usr/bin".to_owned())
            ),
        ],
        "HC_INSTALL_DIR、HC_SESSION 照常继承，不出现在这里"
    );
    let on_path = status_of(State::Ok, Some("0.1.21"), Via::Path);
    assert!(job_envs(&on_path, Some(os("/usr/bin"))).is_empty());
}

#[test]
fn dry_run_prints_the_fallback_path_only_for_install_dir() {
    assert_eq!(
        located(Via::Env, "tools/hc").command(),
        PathBuf::from("tools/hc")
    );
    assert_eq!(
        located(Via::Path, "/usr/bin/hc").command(),
        PathBuf::from("hc")
    );
    assert_eq!(located(Via::None, "hc").command(), PathBuf::from("hc"));
    assert_eq!(
        located(Via::InstallDir, "/home/u/.local/bin/hc").command(),
        PathBuf::from("/home/u/.local/bin/hc")
    );
    assert_eq!(
        located(Via::Path, "/usr/bin/hc").absolute(),
        PathBuf::from("/usr/bin/hc"),
        "connect 形状仍打印绝对路径"
    );
    assert!(located(Via::Env, "tools/hc").absolute().is_absolute());
    // 原生 Windows：CREW_HC 是单段名字时显示 PATH 上找到的那个（执行时也是按 PATH 找的），带引号的 PATH
    // 项也认；找不到时原样。
    let path = Some(os(r#"C:\a;"C:\Program Files\b""#));
    let bare = locate(
        Some(os("hc2")),
        path,
        None,
        None,
        None,
        Platform::Windows,
        only(&[r"C:\Program Files\b\hc2.exe"]),
    );
    assert_eq!(bare.command(), PathBuf::from("hc2"));
    assert_eq!(
        bare.absolute(),
        PathBuf::from(r"C:\Program Files\b\hc2.exe")
    );
    let nowhere = locate(
        Some(os("hc2")),
        path,
        None,
        None,
        None,
        Platform::Windows,
        only(&[]),
    );
    assert_eq!(nowhere.absolute(), PathBuf::from("hc2"));
}

#[test]
fn version_line_parses_only_herdr_core() {
    assert_eq!(version_line("hc 0.1.21\n").as_deref(), Some("0.1.21"));
    assert_eq!(
        version_line("hc 0.1.23-rc.1\r\nmore").as_deref(),
        Some("0.1.23-rc.1")
    );
    assert_eq!(version_line("hc 1.2.3+abc").as_deref(), Some("1.2.3+abc"));
    for other in [
        "",
        "hc",
        "hc 0.1",
        "hc v0.1.21",
        "hc 0.1.21 extra",
        "herbstclient 0.9.5",
        " hc 0.1.21",
        "usage: hc [options]\nhc 0.1.21",
    ] {
        assert_eq!(version_line(other), None, "{other:?}");
    }
}

#[test]
fn newer_compares_major_minor_patch() {
    assert!(newer("0.1.21", "0.1.23").unwrap());
    assert!(newer("0.1.21", "0.2.0").unwrap());
    assert!(newer("0.9.9", "1.0.0").unwrap());
    assert!(!newer("0.1.23", "0.1.23").unwrap());
    assert!(!newer("0.1.23-rc.1", "0.1.23").unwrap(), "后缀忽略");
    assert!(
        newer("1.2.3+abc", "1.2.4").unwrap(),
        "+ 后缀也忽略（version_line 认它）"
    );
    assert!(!newer("0.10.0", "0.9.0").unwrap(), "按数字比，不按文本");
    for bad in ["0.1", "a.b.c", "0.1.2.3", "", "0..1"] {
        let err = newer("0.1.21", bad).unwrap_err();
        assert!(!err.hint().is_empty());
        assert!(newer(bad, "0.1.21").is_err());
    }
}

#[test]
fn installable_is_false_for_env_and_other() {
    for (state, via, installable) in [
        (State::Ok, Via::Path, true),
        (State::Missing, Via::None, true),
        (State::Broken, Via::InstallDir, true),
        (State::Ok, Via::Env, false),
        (State::Missing, Via::Env, false),
        (State::Broken, Via::Env, false),
        (State::Other, Via::Path, false),
    ] {
        assert_eq!(
            status_of(state, None, via).installable(),
            installable,
            "{state:?} {via:?}"
        );
    }
}

#[test]
fn install_argv_is_exact() {
    let log = Path::new("/tmp/crew-hc-install-1-ab.log");
    let strings = |argv: Vec<OsString>| -> Vec<String> {
        argv.into_iter().map(|a| a.into_string().unwrap()).collect()
    };
    let run =
        "exec >\"$1\" 2>&1 </dev/null; curl -fsSL https://releases.herdr.dev/core/install.sh | sh";
    assert_eq!(
        strings(install_argv(
            Platform::Unix,
            Some("/usr/bin/setsid"),
            "",
            log
        )),
        [
            "/usr/bin/setsid",
            "/bin/sh",
            "-c",
            run,
            "sh",
            "/tmp/crew-hc-install-1-ab.log"
        ]
    );
    assert_eq!(
        strings(install_argv(Platform::Unix, None, "", log)),
        ["/bin/sh", "-c", run, "sh", "/tmp/crew-hc-install-1-ab.log"]
    );
    assert_eq!(
        strings(install_argv(Platform::Windows, None, r"C:\Windows", log)),
        [
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "irm https://releases.herdr.dev/core/install.ps1 | iex",
        ]
    );
    assert_eq!(
        INSTALL_SH,
        "curl -fsSL https://releases.herdr.dev/core/install.sh | sh"
    );
    assert_eq!(
        INSTALL_PS1,
        "powershell -c \"irm https://releases.herdr.dev/core/install.ps1 | iex\""
    );
    assert_eq!(
        latest_argv(Platform::Windows, r"C:\Windows"),
        [
            r"C:\Windows\System32\curl.exe",
            "-fsSL",
            "--max-time",
            "10",
            "https://releases.herdr.dev/core/latest.json"
        ]
    );
    assert_eq!(latest_argv(Platform::Unix, "")[0], "curl");
}

#[test]
fn latest_manifest_reads_version_and_generation() {
    let latest = parse_latest(
        br#"{"version":"0.1.23","generation":1,"notes":"x","targets":{"linux-x86_64":{"url":"u","sha256":"s"}}}"#,
    )
    .unwrap();
    assert_eq!(
        latest,
        Latest {
            version: "0.1.23".to_owned(),
            generation: Some(1)
        }
    );
    for bad in [
        &b"<html>"[..],
        br#"{"generation":1}"#,
        br#"{"version":"latest"}"#,
    ] {
        let err = parse_latest(bad).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::External);
        assert_eq!(err.hint(), NETWORK_HINT);
    }
    let huge = vec![b' '; 64 * 1024 + 1];
    assert!(parse_latest(&huge).is_err());
}

fn output(code: i32, stdout: &str, stderr: &str) -> std::process::Output {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(windows)]
    use std::os::windows::process::ExitStatusExt;
    #[cfg(unix)]
    let status = std::process::ExitStatus::from_raw(code << 8);
    #[cfg(windows)]
    let status = std::process::ExitStatus::from_raw(code as u32);
    std::process::Output {
        status,
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

#[test]
fn version_output_maps_to_the_four_states() {
    let path = located(Via::Path, "/usr/bin/hc");
    let ok = classify(path.clone(), Ok(output(0, "hc 0.1.21\n", "")));
    assert_eq!(
        (ok.state, ok.version.as_deref()),
        (State::Ok, Some("0.1.21"))
    );
    assert_eq!(ok.problem, None);

    let other = classify(path.clone(), Ok(output(0, "herbstclient 0.9.5\n", "")));
    assert_eq!(other.state, State::Other);
    assert_eq!(
        other.problem.unwrap().hint,
        "another program named hc comes first on PATH (/usr/bin/hc); install herdr-core in a terminal with curl -fsSL https://releases.herdr.dev/core/install.sh | sh, then set CREW_HC to /home/u/.local/bin/herdr-core"
    );

    let broken = classify(path.clone(), Ok(output(2, "", "boom\n")));
    assert_eq!(broken.state, State::Broken);
    assert_eq!(
        broken.problem.unwrap().error,
        "hc --version failed (/usr/bin/hc): exit code 2: boom"
    );
    let slow = classify(path.clone(), Err(Failure::Deadline));
    assert_eq!(slow.state, State::Broken);

    let not_found = || std::io::Error::from(std::io::ErrorKind::NotFound);
    let missing = classify(located(Via::None, "hc"), Err(Failure::Spawn(not_found())));
    assert_eq!((missing.state, missing.problem), (State::Missing, None));
    let env = classify(
        located(Via::Env, "/opt/none"),
        Err(Failure::Spawn(not_found())),
    );
    assert_eq!(env.state, State::Missing);
    assert_eq!(env.problem.unwrap().hint, CREW_HC_HINT);
    let denied = classify(
        path,
        Err(Failure::Spawn(std::io::Error::from(
            std::io::ErrorKind::PermissionDenied,
        ))),
    );
    assert_eq!(denied.state, State::Broken);
}

#[test]
fn view_shows_null_fields_when_hc_is_nowhere() {
    let missing = status_of(State::Missing, None, Via::None);
    let mut missing = missing;
    missing.located = located(Via::None, "hc");
    let value = serde_json::to_value(HcView::new(&missing, None)).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "state": "missing", "version": null, "path": null, "via": null,
            "installable": true, "problem": null, "job": null,
        })
    );
}

fn after_of(status: HcStatus, herdr_core: Option<&str>) -> After {
    After {
        status,
        herdr_core: herdr_core.map(str::to_owned),
    }
}

#[test]
fn update_without_a_version_change_is_a_failure() {
    let before = status_of(State::Ok, Some("0.1.21"), Via::Path);
    let same = after_of(status_of(State::Ok, Some("0.1.21"), Via::Path), None);
    let problem = verdict(Purpose::Update, Some(0), &before, &same).unwrap_err();
    assert_eq!(
        problem.error,
        "the install script finished but hc still reports 0.1.21"
    );
    let changed = after_of(status_of(State::Ok, Some("0.1.23"), Via::Path), None);
    assert_eq!(
        verdict(Purpose::Update, Some(0), &before, &changed),
        Ok(None)
    );
    assert_eq!(
        verdict(Purpose::Update, Some(1), &before, &changed)
            .unwrap_err()
            .error,
        "the install script exited with code 1"
    );
    assert!(verdict(Purpose::Update, None, &before, &changed).is_err());

    let nothing = status_of(State::Missing, None, Via::None);
    let gone = after_of(status_of(State::Missing, None, Via::None), None);
    let problem = verdict(Purpose::Install, Some(0), &nothing, &gone).unwrap_err();
    assert_eq!(
        problem.error, "the install script finished but hc was not found",
        "curl 失败时 sh 仍以 0 退出"
    );
    assert!(
        problem.hint.contains("/home/u/.local/bin"),
        "{}",
        problem.hint
    );
    assert!(problem.hint.contains("CREW_HC"), "{}", problem.hint);
    let installed = after_of(status_of(State::Ok, Some("0.1.23"), Via::InstallDir), None);
    assert_eq!(
        verdict(Purpose::Install, Some(0), &nothing, &installed),
        Ok(None)
    );
}

/// Windows 上一份 `ok` 状态：hc 在 `program`，安装目录是 `%LOCALAPPDATA%\Programs\herdr-core`。
fn windows_ok(program: &str, version: &str) -> HcStatus {
    HcStatus {
        state: State::Ok,
        version: Some(version.to_owned()),
        located: Located {
            program: PathBuf::from(program),
            via: Via::Path,
            install_dir: Some(PathBuf::from(
                r"C:\Users\u\AppData\Local\Programs\herdr-core",
            )),
            env_on_path: None,
            os: Platform::Windows,
        },
        problem: None,
    }
}

#[test]
fn stale_hc_exe_link_is_success_with_a_warning() {
    // 安装脚本建的 hc.exe（herdr-core.exe 的硬链接）还是旧版、herdr-core.exe 已是新版：成功，带警告。
    let link = r"C:\Users\u\AppData\Local\Programs\herdr-core\hc.exe";
    let before = windows_ok(link, "0.1.21");
    let now = windows_ok(link, "0.1.21");
    assert!(now.located.is_install_dir_hc_exe());
    let warning = verdict(
        Purpose::Update,
        Some(0),
        &before,
        &after_of(now.clone(), Some("0.1.23")),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        warning,
        Problem::new(
            r"hc.exe in C:\Users\u\AppData\Local\Programs\herdr-core still runs the old build (it is a hard link to the replaced file)",
            r"delete C:\Users\u\AppData\Local\Programs\herdr-core\hc.exe and run the install again; the script recreates the link",
        )
    );
    assert!(
        verdict(
            Purpose::Update,
            Some(0),
            &before,
            &after_of(now, Some("0.1.21"))
        )
        .is_err(),
        "herdr-core 也没变就是失败"
    );

    // PATH 上的 hc.exe 来自包管理器（不在安装目录里）：脚本装了新 herdr-core 也算失败（ADR 第 5 节）。
    let shim = r"C:\Users\u\scoop\shims\hc.exe";
    let before = windows_ok(shim, "0.1.21");
    let now = windows_ok(shim, "0.1.21");
    assert!(!now.located.is_install_dir_hc_exe());
    let problem = verdict(
        Purpose::Update,
        Some(0),
        &before,
        &after_of(now, Some("0.1.23")),
    )
    .unwrap_err();
    assert_eq!(
        problem.error,
        "the install script finished but hc still reports 0.1.21"
    );
    assert!(problem.hint.contains("package manager"), "{}", problem.hint);
}

#[test]
fn throttle_sends_a_trailing_event() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let mut throttle = Throttle::new(ms(200));
    assert!(throttle.poke(t0), "第一条立即发");
    assert!(!throttle.poke(t0 + ms(50)), "窗口里的变化先记着");
    assert!(!throttle.due(t0 + ms(150)));
    assert!(throttle.due(t0 + ms(250)), "窗口结束时补发");
    assert!(!throttle.due(t0 + ms(600)), "补发过就不再发");
    assert!(throttle.poke(t0 + ms(700)));
    assert_eq!(throttle.wait(t0 + ms(750)), ms(150));
    assert_eq!(throttle.wait(t0 + ms(1000)), Duration::ZERO);
}

#[test]
fn log_lines_with_credentials_are_hidden() {
    assert_eq!(
        clean_line(b"export API_KEY=abcdefgh12345678").as_deref(),
        Some("[line hidden: looks like API key/token/secret/password assignment]")
    );
    assert_eq!(
        clean_line(b"\x1b[1;32mInstalled\x1b[0m hc 0.1.23 \x1b]0;title\x07ok").as_deref(),
        Some("Installed hc 0.1.23 ok")
    );
    assert_eq!(clean_line(b"   "), None);
    let long = vec![b'x'; 10_000];
    assert_eq!(clean_line(&long).unwrap().len(), 4096);

    let mut splitter = Splitter::default();
    assert_eq!(splitter.feed(b"one\r\ntwo\rthr"), ["one", "two"]);
    assert_eq!(splitter.feed(b"ee\n"), ["three"]);
    assert_eq!(splitter.feed(b"tail"), Vec::<String>::new());
    assert_eq!(splitter.finish(), ["tail"]);

    let mut log = Log::default();
    for i in 0..205 {
        log.push(format!("line {i}"));
    }
    let lines = log.lines();
    assert_eq!(lines[0], "… 5 lines dropped");
    assert_eq!(lines[1], "line 5");
    assert_eq!(lines.len(), 201);
}

/// unix 上测任务用的 argv：`[setsid?, /bin/sh, -c, <REDIRECT + body>, sh, <log>, extra…]`。
#[cfg(unix)]
fn script_argv(body: &str, extra: Vec<OsString>) -> ArgvFor {
    let text = format!("{}{body}", redirect!());
    Box::new(move |log| {
        let mut argv: Vec<OsString> = find_setsid().into_iter().map(OsString::from).collect();
        argv.extend(["/bin/sh", "-c", text.as_str(), "sh"].map(OsString::from));
        argv.push(log.as_os_str().to_os_string());
        argv.extend(extra);
        argv
    })
}

#[cfg(unix)]
fn spec(
    dir: &Path,
    before: HcStatus,
    argv_for: ArgvFor,
    deadline: Duration,
    after: HcStatus,
) -> Spec {
    Spec {
        purpose: Purpose::Install,
        argv_for,
        envs: Vec::new(),
        group: if find_setsid().is_some() {
            Group::Setsid
        } else {
            Group::Pgid
        },
        deadline,
        log_dir: dir.to_path_buf(),
        before,
        after: Box::new(move |_| After {
            status: after,
            herdr_core: None,
        }),
    }
}

#[cfg(unix)]
fn wait_done(installer: &Installer) -> JobView {
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        let view = installer.job_view().unwrap();
        if view.phase != "running" {
            return view;
        }
        assert!(Instant::now() < until, "job still running: {view:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(unix)]
fn counting() -> (Installer, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    let installer = Installer::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
    });
    (installer, count)
}

#[cfg(unix)]
#[test]
fn log_file_is_removed_after_the_job() {
    let dir = tempfile::tempdir().unwrap();
    let (installer, events) = counting();
    let missing = status_of(State::Missing, None, Via::None);
    let ok = status_of(State::Ok, Some("0.1.23"), Via::InstallDir);
    let started = installer
        .start_with(spec(
            dir.path(),
            missing.clone(),
            script_argv(
                "echo downloading; echo 'token: abcdefgh12345' >&2; echo done",
                Vec::new(),
            ),
            Duration::from_secs(20),
            ok,
        ))
        .unwrap();
    assert_eq!(started.job.as_ref().unwrap().phase, "running");
    let err = installer
        .start_with(spec(
            dir.path(),
            missing,
            script_argv("true", Vec::new()),
            Duration::from_secs(20),
            status_of(State::Ok, Some("0.1.23"), Via::InstallDir),
        ))
        .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert_eq!(err.hint(), BUSY_HINT);
    let view = wait_done(&installer);
    assert_eq!(
        view,
        JobView {
            purpose: "install",
            phase: "done",
            log: vec![
                "downloading".to_owned(),
                "[line hidden: looks like API key/token/secret/password assignment]".to_owned(),
                "done".to_owned(),
            ],
            exit_code: Some(0),
            version: Some("0.1.23".to_owned()),
            problem: None,
        }
    );
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "日志文件删掉了"
    );
    let until = Instant::now() + Duration::from_secs(5);
    while events.load(Ordering::SeqCst) < 2 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(events.load(Ordering::SeqCst) >= 2, "开始与结束都通知");
}

#[cfg(unix)]
#[test]
fn stale_logs_older_than_an_hour_are_removed_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("crew-hc-install-1-old.log");
    let fresh = dir.path().join("crew-hc-install-1-new.log");
    let other = dir.path().join("keep.log");
    for p in [&old, &fresh, &other] {
        std::fs::write(p, "x").unwrap();
    }
    let two_hours = std::time::SystemTime::now() - Duration::from_secs(7200);
    for p in [&old, &other] {
        std::fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(two_hours)
            .unwrap();
    }
    remove_stale_logs(dir.path());
    assert!(!old.exists());
    assert!(fresh.exists() && other.exists());
}

#[cfg(unix)]
#[test]
fn install_refuses_when_crew_hc_is_set_or_hc_is_another_program() {
    let dir = tempfile::tempdir().unwrap();
    let (installer, _) = counting();
    let env = status_of(State::Ok, Some("0.1.21"), Via::Env);
    let err = installer
        .start_with(spec(
            dir.path(),
            env.clone(),
            script_argv("true", Vec::new()),
            Duration::from_secs(5),
            env,
        ))
        .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert_eq!(err.hint(), CREW_HC_HINT);
    let mut other = status_of(State::Other, None, Via::Path);
    other.problem = Some(Problem::new("x", "another program named hc comes first"));
    let err = installer
        .start_with(spec(
            dir.path(),
            other.clone(),
            script_argv("true", Vec::new()),
            Duration::from_secs(5),
            other,
        ))
        .unwrap_err();
    assert_eq!(err.hint(), "another program named hc comes first");
    assert!(installer.job_view().is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn job_times_out_and_kills_the_group() {
    if find_setsid().is_some() {
        times_out_and_kills_the_group(Group::Setsid);
    }
    // 没有 setsid（macOS）时的兜底：`process_group(0)`。
    times_out_and_kills_the_group(Group::Pgid);
}

#[cfg(target_os = "linux")]
fn times_out_and_kills_the_group(group: Group) {
    let dir = tempfile::tempdir().unwrap();
    let pidfile = dir.path().join("pid");
    let logs = dir.path().join("logs");
    std::fs::create_dir(&logs).unwrap();
    let (installer, _) = counting();
    let text = format!(
        "{}echo start; sleep 30 & echo $! > \"$2\"; wait",
        redirect!()
    );
    let extra = pidfile.clone().into_os_string();
    let argv: ArgvFor = Box::new(move |log| {
        let mut argv: Vec<OsString> = match group {
            Group::Setsid => find_setsid().into_iter().map(OsString::from).collect(),
            _ => Vec::new(),
        };
        argv.extend(["/bin/sh", "-c", text.as_str(), "sh"].map(OsString::from));
        argv.push(log.as_os_str().to_os_string());
        argv.push(extra);
        argv
    });
    let mut spec = spec(
        &logs,
        status_of(State::Missing, None, Via::None),
        argv,
        Duration::from_millis(600),
        status_of(State::Ok, Some("0.1.23"), Via::InstallDir),
    );
    spec.group = group;
    installer.start_with(spec).unwrap();
    let view = wait_done(&installer);
    assert_eq!(view.phase, "failed", "{group:?}");
    assert_eq!(
        view.problem.unwrap().error,
        "the install script did not finish within 1 s"
    );
    assert_eq!(view.log, ["start"]);
    let pid = std::fs::read_to_string(&pidfile).unwrap();
    let proc = PathBuf::from(format!("/proc/{}", pid.trim()));
    let until = Instant::now() + Duration::from_secs(5);
    while proc.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!proc.exists(), "{group:?}：脚本起的子进程也结束了");
    assert_eq!(std::fs::read_dir(&logs).unwrap().count(), 0);
}

/// 只验 `exec >"$1"` 这句重定向（评审 P0-1）：脚本继承的 stdout 是一根读端已关的管道时，输出写进日志文件，
/// 不会被 SIGPIPE 杀掉。用一个中间 shell 起 argv 后立即退出，再把它的 stdout 读端关掉。整个 serve 被杀掉后
/// 脚本照样跑完，由 `tests/serve_hc.rs` 的 `install_finishes_after_serve_is_killed` 验。
#[cfg(unix)]
#[test]
fn job_survives_the_reader_going_away() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("crew-hc-install-test.log");
    let marker = dir.path().join("linked");
    let body = "i=0; while [ $i -lt 20 ]; do echo line $i; i=$((i+1)); sleep 0.02; done; echo linked > \"$2\"";
    let argv = script_argv(body, vec![marker.clone().into_os_string()])(&log);
    std::fs::write(&log, "").unwrap();
    let mut parent = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg("\"$@\" & exit 0")
        .arg("sh")
        .args(&argv)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(parent.stdout.take());
    drop(parent.stderr.take());
    parent.wait().unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while !marker.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(marker.exists(), "脚本跑完了最后一步");
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(
        text.starts_with("line 0\n") && text.ends_with("line 19\n"),
        "{text}"
    );
}
