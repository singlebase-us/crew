use super::*;
use std::time::Instant;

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
    remove_stale_logs(dir.path(), "crew-hc-install-");
    assert!(!old.exists());
    assert!(fresh.exists() && other.exists());
}

/// 期限到了：任务判为超时失败（不经调用方的判定），而且整个进程组都被结束，脚本起的后台子进程不留下
/// （`kill_group` 的 TERM → KILL；hc 的安装与 crew 自更新都靠它挡住卡死的下载）。
#[cfg(unix)]
fn timeout_kills_the_whole_group(group: Group) {
    use std::sync::atomic::{AtomicBool, Ordering};

    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("grandchild.pid");
    let judged = Arc::new(AtomicBool::new(false));
    let judged_in_job = Arc::clone(&judged);
    let pid_arg = pid_file.clone();
    let setsid = (group == Group::Setsid).then(|| find_setsid().unwrap());
    let started = Instant::now();
    let job = Job::start(
        Spec {
            kind: "test",
            label: "job timeout test".to_owned(),
            script: "the test script",
            argv_for: Box::new(move |log| {
                let mut argv: Vec<OsString> = setsid.into_iter().map(OsString::from).collect();
                argv.extend(
                    [
                        "/bin/sh",
                        "-c",
                        "exec >\"$1\" 2>&1; sleep 60 & echo $! > \"$2\"; echo started; wait",
                        "sh",
                    ]
                    .map(OsString::from),
                );
                argv.push(log.into());
                argv.push(pid_arg.into());
                argv
            }),
            envs: Vec::new(),
            env_removed: &[],
            group,
            deadline: Duration::from_millis(600),
            log_dir: dir.path().to_path_buf(),
            log_prefix: "crew-job-test-",
            start_hint: "none".to_owned(),
            timeout_hint: "retry later",
            judge: Box::new(move |_| {
                judged_in_job.store(true, Ordering::SeqCst);
                Ending {
                    version: None,
                    result: Ok(None),
                }
            }),
        },
        Arc::new(|| {}),
    );
    let until = Instant::now() + Duration::from_secs(20);
    let done = loop {
        let snapshot = job.snapshot();
        if snapshot.phase != "running" {
            break snapshot;
        }
        assert!(
            Instant::now() < until,
            "the job outlived its deadline: {snapshot:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(
        !judged.load(Ordering::SeqCst),
        "a timeout is not up to the judge"
    );
    assert_eq!(done.phase, "failed");
    assert_eq!(
        done.problem,
        Some(Problem::new(
            "the test script did not finish within 1 s",
            "retry later"
        ))
    );
    assert_eq!(done.log, ["started"]);

    let pid: u32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let alive = || {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    let gone_by = Instant::now() + Duration::from_secs(5);
    while alive() && Instant::now() < gone_by {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !alive(),
        "the script's background child {pid} survived the deadline"
    );
}

#[cfg(unix)]
#[test]
fn deadline_ends_the_script_and_its_children_in_a_pgid_group() {
    timeout_kills_the_whole_group(Group::Pgid);
}

#[cfg(unix)]
#[test]
fn deadline_ends_the_script_and_its_children_in_a_setsid_group() {
    if find_setsid().is_none() {
        return;
    }
    timeout_kills_the_whole_group(Group::Setsid);
}
