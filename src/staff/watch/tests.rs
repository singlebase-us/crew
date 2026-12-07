use super::*;
use std::io::Write;

fn home() -> (tempfile::TempDir, CrewHome) {
    let tmp = tempfile::tempdir().unwrap();
    let home = CrewHome::at(tmp.path()).unwrap();
    (tmp, home)
}

/// 造文件用 `File::create`：测试也不直接调受管写入以外的整文件覆盖。
fn put(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::File::create(path)
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
}

fn change(kind: ChangeKind, paths: &[PathBuf]) -> Change {
    Change {
        kind,
        paths: paths.to_vec(),
    }
}

/// 按事件到达的时刻（相对起点的毫秒）跑一遍去抖，返回算指纹的时刻。与 `spawn` 的循环同一规则：
/// 有一轮在等时，下一条事件在期限之前到就并进这一轮，否则先到期算一次。
fn fires(events_ms: &[u64]) -> Vec<u64> {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut round: Option<(Instant, Instant)> = None;
    let mut fired = Vec::new();
    for &ms in events_ms {
        let now = at(ms);
        if let Some((first, last)) = round
            && let None = deadline(first, last, now)
        {
            let due = (last + QUIET).min(first + MAX_DELAY);
            fired.push(due.duration_since(start).as_millis() as u64);
            round = None;
        }
        round = Some((round.map_or(now, |(first, _)| first), now));
    }
    if let Some((first, last)) = round {
        let due = deadline(first, last, first).expect("刚开始的一轮还没到期");
        fired.push(due.duration_since(start).as_millis() as u64);
    }
    fired
}

#[test]
fn access_changes_do_not_wake_the_watcher() {
    let (_tmp, home) = home();
    let scope = Scope::new(&home);
    let memory = home.staff_root().join("glob/memory.toml");
    assert!(!scope.counts(&change(ChangeKind::Access, std::slice::from_ref(&memory))));
    assert!(!scope.counts(&change(
        ChangeKind::Access,
        &[home.staff_root().join("glob/.lock")]
    )));
    assert!(scope.counts(&change(ChangeKind::Other, &[memory])));
    assert!(scope.counts(&change(ChangeKind::Rescan, &[])));
}

#[test]
fn only_staff_and_config_toml_count_at_the_root() {
    let (_tmp, home) = home();
    let scope = Scope::new(&home);
    let root = home.root();
    for counted in [
        home.staff_root(),
        home.staff_root().join("a/profile.toml"),
        home.config_toml(),
    ] {
        assert!(
            scope.counts(&change(ChangeKind::Other, std::slice::from_ref(&counted))),
            "{counted:?}"
        );
    }
    for ignored in [
        root.join("recent.json"),
        root.join("recent.lock"),
        root.join("cache/claude-plugin/a"),
        root.join("tasks/1.md"),
        root.join("staffing"),
        root.join("config.toml.bak"),
    ] {
        assert!(
            !scope.counts(&change(ChangeKind::Other, std::slice::from_ref(&ignored))),
            "{ignored:?}"
        );
    }
    // 一条事件里只要有一个路径算数就算（改名同时带新旧两个路径）。
    assert!(scope.counts(&change(
        ChangeKind::Other,
        &[root.join("tmp-x"), home.staff_root().join("b")]
    )));
}

#[test]
fn a_change_to_the_staff_dir_itself_asks_for_a_new_watch() {
    let (_tmp, home) = home();
    let scope = Scope::new(&home);
    let staff = home.staff_root();
    assert!(scope.touches_staff_dir(&change(ChangeKind::Other, std::slice::from_ref(&staff))));
    assert!(!scope.touches_staff_dir(&change(ChangeKind::Access, std::slice::from_ref(&staff))));
    assert!(!scope.touches_staff_dir(&change(ChangeKind::Other, &[staff.join("a")])));
    assert!(!scope.touches_staff_dir(&change(ChangeKind::Other, &[home.config_toml()])));
}

#[test]
fn a_burst_fires_once_after_the_quiet_window() {
    // 一次原子写：4 条事件相隔不到 1 ms，最后一条之后安静 150 ms 才算。
    assert_eq!(fires(&[0, 0, 1, 1]), [151]);
    // 两次写相隔超过安静窗口：各算一次。
    assert_eq!(fires(&[0, 1, 400, 401]), [151, 551]);
    // 刚好在窗口内的下一条并进同一轮。
    assert_eq!(fires(&[0, 149, 298]), [448]);
}

#[test]
fn a_steady_stream_fires_within_the_max_delay() {
    // 每 100 ms 一条、一直不安静：从第一条算起 1 s 时算一次，之后另起一轮。
    let events: Vec<u64> = (0..25).map(|i| i * 100).collect();
    let fired = fires(&events);
    assert_eq!(fired[0], 1000);
    assert_eq!(fired[1], 2000);
    assert!(fired.windows(2).all(|w| w[1] - w[0] <= 1000), "{fired:?}");
    let start = Instant::now();
    assert_eq!(deadline(start, start + MAX_DELAY, start + MAX_DELAY), None);
}

#[test]
fn fingerprint_skips_dot_entries_and_directory_times() {
    let (_tmp, home) = home();
    let empty = fingerprint(&home).unwrap();
    assert_eq!(empty, Fingerprint::default(), "没有 staff/ 与 config.toml");
    let profile = home.staff_root().join("glob/profile.toml");
    put(&profile, "name = \"glob\"\n");
    let base = fingerprint(&home).unwrap();
    assert_ne!(base, empty);
    assert_eq!(
        base.0.keys().collect::<Vec<_>>(),
        ["staff", "staff/glob", "staff/glob/profile.toml"]
    );

    // 锁文件、原子写的临时文件不算；子项变化引起的目录时间变化也不算。
    put(&home.staff_root().join("glob/.lock"), "");
    put(&home.staff_root().join("glob/.memory.toml.tmp-1-ab"), "x");
    // 原生 Windows 上 `File::open` 打不开目录；目录时间由 Windows 自己滞后改，同样不该算。
    #[cfg(unix)]
    std::fs::File::open(home.staff_root().join("glob"))
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1))
        .unwrap();
    assert_eq!(fingerprint(&home).unwrap(), base);

    // 内容长度、新文件、config.toml 都算。
    put(&profile, "name = \"glob\"\ntitle = \"t\"\n");
    let longer = fingerprint(&home).unwrap();
    assert_ne!(longer, base);
    put(&home.config_toml(), "[mcp.x]\n");
    assert!(fingerprint(&home).unwrap().0.contains_key("config.toml"));
}

#[test]
fn an_unchanged_fingerprint_sends_nothing() {
    let (_tmp, home) = home();
    put(&home.staff_root().join("glob/profile.toml"), "a");
    let mut baseline = Baseline::new(fingerprint(&home));
    // serve 自己读文件之后再算：没变，不推。
    let _ = std::fs::read_to_string(home.staff_root().join("glob/profile.toml")).unwrap();
    assert!(!baseline.should_send(fingerprint(&home)));
    put(&home.staff_root().join("glob/profile.toml"), "ab");
    assert!(baseline.should_send(fingerprint(&home)));
    assert!(!baseline.should_send(fingerprint(&home)), "推过一次就记下");
}

#[test]
fn a_failed_walk_sends_and_forgets_the_baseline() {
    let (_tmp, home) = home();
    put(&home.staff_root().join("glob/profile.toml"), "a");
    let mut baseline = Baseline::new(fingerprint(&home));
    assert!(baseline.should_send(Err(std::io::Error::other("moved away"))));
    // 基准是「未知」：下一次算成功的哪怕和原来一样也再推一次。
    assert!(baseline.should_send(fingerprint(&home)));
    assert!(!baseline.should_send(fingerprint(&home)));
    // 起步就算失败：第一次成功一定推。
    let mut unknown = Baseline::new(Err(std::io::Error::other("no")));
    assert!(unknown.should_send(fingerprint(&home)));
}
