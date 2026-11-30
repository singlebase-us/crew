//! `crew delete`（PLAN §4.24，DESIGN 第 26 条）：真删除员工目录；确认名、在岗实例、
//! 最后一个 commander、越界名字都拒绝且什么都不删。

mod common;

use common::{Sandbox, write_file};
use serde_json::json;

fn profile(name: &str, role: &str) -> String {
    format!(
        "name = \"{name}\"\ntitle = \"员工 {name}\"\nagent = \"pi\"\nscope = \"global\"\nrole = \"{role}\"\n"
    )
}

fn sandbox() -> Sandbox {
    let sb = Sandbox::new();
    sb.add_staff("boss", &profile("boss", "commander"));
    sb.add_staff("dev", &profile("dev", "staff"));
    sb.write_crew_file(
        "staff/dev/memory.toml",
        "[[entry]]\nid = \"0001\"\ntext = \"记忆\"\ncreated = 2026-11-20\n",
    );
    sb.write_crew_file("staff/dev/memory.log", "");
    sb.write_crew_file("staff/dev/PROFILE.md", "# dev\n");
    sb
}

fn exists(sb: &Sandbox, name: &str) -> bool {
    sb.crew_home().join("staff").join(name).exists()
}

#[test]
fn delete_removes_the_staff_dir() {
    let sb = sandbox();
    let out = sb.run(&["delete", "dev", "--confirm", "dev"]);
    out.assert_code(0);
    let dir = sb.crew_home().join("staff").join("dev");
    assert_eq!(
        out.stdout,
        format!("deleted staff dev ({})\n", dir.display())
    );
    assert!(!exists(&sb, "dev"));
    assert!(exists(&sb, "boss"));
    let leftovers = std::fs::read_dir(sb.crew_home().join("cache").join("deleting")).unwrap();
    assert_eq!(leftovers.count(), 0);
    sb.run(&["lint"]).assert_code(0);
}

#[test]
fn delete_json_shape() {
    let sb = sandbox();
    let out = sb.run(&["delete", "dev", "--confirm", "dev", "--json"]);
    out.assert_code(0);
    let dir = sb.crew_home().join("staff").join("dev");
    assert_eq!(
        out.json(),
        json!({ "name": "dev", "dir": dir.display().to_string() })
    );
}

#[test]
fn delete_refuses_with_live_instance() {
    let mut sb = sandbox();
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"address":"t3","name":"dev-app","status":"working"}]}"#,
    );
    let out = sb.run(&["delete", "dev", "--confirm", "dev"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("dev-app"), "{}", out.stderr);
    assert!(
        out.stderr.contains("hc ls --label crew.staff=dev"),
        "{}",
        out.stderr
    );
    assert!(exists(&sb, "dev"));
    let log = std::fs::read(sb.hc_log()).expect("假 hc 有调用记录");
    assert_eq!(
        String::from_utf8_lossy(&log),
        "ls\0--json\0--label\0crew.staff=dev\0__CALL__\0"
    );
}

#[test]
fn delete_refuses_the_last_commander() {
    let sb = sandbox();
    let out = sb.run(&["delete", "boss", "--confirm", "boss"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("only commander"), "{}", out.stderr);
    assert!(exists(&sb, "boss"));
}

#[test]
fn delete_one_of_two_commanders() {
    let sb = sandbox();
    sb.add_staff("boss-2", &profile("boss-2", "commander"));
    sb.run(&["delete", "boss", "--confirm", "boss"])
        .assert_code(0);
    assert!(!exists(&sb, "boss"));
    // 剩下的那个就是最后一个了。
    sb.run(&["delete", "boss-2", "--confirm", "boss-2"])
        .assert_refused_with_hint();
    assert!(exists(&sb, "boss-2"));
}

#[test]
fn delete_refuses_a_wrong_confirmation() {
    let sb = sandbox();
    let out = sb.run(&["delete", "dev", "--confirm", "de"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("nothing deleted"), "{}", out.stderr);
    assert!(exists(&sb, "dev"));
    // 不传 --confirm 是用法错误。
    sb.run(&["delete", "dev"]).assert_code(2);
    assert!(exists(&sb, "dev"));
}

#[test]
fn delete_refuses_a_bad_name() {
    let sb = sandbox();
    // staff/ 的兄弟目录：名字越界时它不能被删。
    sb.write_crew_file("victim/profile.toml", &profile("victim", "staff"));
    for name in ["../victim", "..", "dev/..", "/tmp"] {
        sb.run(&["delete", name, "--confirm", name])
            .assert_refused_with_hint();
    }
    assert!(sb.crew_home().join("victim/profile.toml").is_file());
    assert!(exists(&sb, "dev"));
    // 不存在的员工：exit 1 + hint。
    sb.run(&["delete", "ghost", "--confirm", "ghost"])
        .assert_refused_with_hint();
}

#[test]
fn delete_refuses_a_reviews_to_target() {
    let sb = sandbox();
    sb.add_staff(
        "lead",
        "name = \"lead\"\ntitle = \"lead\"\nagent = \"pi\"\nscope = \"global\"\nreviews_to = \"dev\"\n",
    );
    let out = sb.run(&["delete", "dev", "--confirm", "dev"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("lead"), "{}", out.stderr);
    assert!(exists(&sb, "dev"));
}

/// 旧的 `archive/` 目录 crew 不读、不删，`crew lint` 不报（DESIGN 第 26 条）。
#[test]
fn delete_ignores_old_archive_dir() {
    let sb = sandbox();
    let old = sb.write_crew_file(
        "archive/staff/old-20261120-101010/profile.toml",
        &profile("old", "staff"),
    );
    sb.run(&["delete", "dev", "--confirm", "dev"])
        .assert_code(0);
    assert!(old.is_file());
    let lint = sb.run(&["lint"]);
    lint.assert_code(0);
    assert!(!lint.stderr.contains("archive"), "{}", lint.stderr);
    assert!(!lint.stdout.contains("archive"), "{}", lint.stdout);
}

/// 员工会话里 CLI 只读：删除被拒。
#[test]
fn delete_refused_in_a_staff_session() {
    let mut sb = sandbox();
    let dir = sb.root().join("hc-get");
    let reply = json!({
        "address": "t5",
        "argv": ["/n/pi"],
        "labels": { "crew": "1", "crew.staff": "dev" },
    });
    write_file(&dir.join("t5.json"), &reply.to_string());
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb.set_env("HC_TERMINAL_ID", "t5");
    sb.set_env("CREW_STAFF", "dev");
    let out = sb.run(&["delete", "boss", "--confirm", "boss"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("crew delete is not allowed"),
        "{}",
        out.stderr
    );
    assert!(exists(&sb, "boss"));
}

#[test]
fn delete_refuses_the_last_commander_with_mismatched_name() {
    // profile 里的 name 和目录名不符（lint 会报），身份仍按目录名：boss 仍是唯一的 commander。
    let sb = sandbox();
    sb.write_crew_file("staff/boss/profile.toml", &profile("chief", "commander"));
    let out = sb.run(&["delete", "boss", "--confirm", "boss"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("only commander"), "{}", out.stderr);
    assert!(exists(&sb, "boss"));
}

#[cfg(unix)]
#[test]
fn delete_refuses_a_symlinked_staff_dir() {
    let sb = sandbox();
    let target = sb.root().join("outside");
    write_file(&target.join("profile.toml"), &profile("evil", "staff"));
    let link = sb.crew_home().join("staff").join("evil");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let out = sb.run(&["delete", "evil", "--confirm", "evil"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("symbolic link"), "{}", out.stderr);
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    assert!(target.join("profile.toml").is_file());
    // 加锁之前就拒绝，链接目标里不留 `.lock`。
    let names: Vec<_> = std::fs::read_dir(&target)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("profile.toml")]);
}

#[cfg(unix)]
#[test]
fn delete_leftover_failure_says_no_retry_and_refreshes_prompt() {
    use std::os::unix::fs::PermissionsExt;
    let sb = sandbox();
    sb.add_staff("boss-2", &profile("boss-2", "commander"));
    sb.run(&["prompt", "--write"]).assert_code(0);
    let index = sb.crew_home().join("cache/pi-commander/prompts/index.json");
    assert!(
        std::fs::read_to_string(&index)
            .unwrap()
            .contains("\"boss\"")
    );
    // 只读子目录里有文件：整体改名能成，删除会在半路失败。
    let locked = sb.write_crew_file("staff/boss/skills/x/SKILL.md", "s\n");
    let locked = locked.parent().unwrap().to_path_buf();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
    let out = sb.run(&["delete", "boss", "--confirm", "boss"]);
    let leftovers: Vec<_> = std::fs::read_dir(sb.crew_home().join("cache/deleting"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    for dir in &leftovers {
        let x = dir.join("skills/x");
        std::fs::set_permissions(&x, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    out.assert_code(1);
    assert!(
        out.stderr.contains("staff boss is deleted"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr
            .contains("there is no need to run crew delete again"),
        "{}",
        out.stderr
    );
    assert_eq!(leftovers.len(), 1);
    assert!(
        out.stderr.contains(&leftovers[0].display().to_string()),
        "{}",
        out.stderr
    );
    assert!(!exists(&sb, "boss"));
    let text = std::fs::read_to_string(&index).unwrap();
    assert!(!text.contains("\"boss\""), "{text}");
    assert!(text.contains("\"boss-2\""), "{text}");
}
