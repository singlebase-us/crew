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
