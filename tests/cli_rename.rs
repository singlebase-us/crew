//! `crew rename`（PLAN §4.28）：员工名是数据身份，改名连带目录、`name`、`PROFILE.md` 标题、
//! 别人的 `reviews_to`、预渲染提示与 revive 要用的 label 一起换；拒绝时什么都不改。

mod common;

use common::{Sandbox, write_file};
use serde_json::json;

fn profile(name: &str, role: &str, reviews_to: Option<&str>) -> String {
    let reviews = reviews_to.map_or(String::new(), |r| format!("reviews_to = \"{r}\"\n"));
    format!(
        "name = \"{name}\"\ntitle = \"员工 {name}\"\nagent = \"pi\"\nscope = \"global\"\nrole = \"{role}\"\n{reviews}"
    )
}

fn sandbox() -> Sandbox {
    let sb = Sandbox::new();
    sb.add_staff("boss", &profile("boss", "commander", None));
    sb.add_staff("dev", &profile("dev", "staff", Some("boss")));
    sb.add_staff("lead", &profile("lead", "staff", Some("dev")));
    sb.write_crew_file(
        "staff/dev/memory.toml",
        "[[entry]]\nid = \"0001\"\ntext = \"记忆\"\ncreated = 2026-11-20\n",
    );
    sb.write_crew_file("staff/dev/memory.log", "");
    sb.write_crew_file("staff/dev/PROFILE.md", "# dev\n\n- 一句话职责：写代码。\n");
    sb
}

fn exists(sb: &Sandbox, name: &str) -> bool {
    sb.crew_home().join("staff").join(name).exists()
}

fn read(sb: &Sandbox, rel: &str) -> String {
    std::fs::read_to_string(sb.crew_home().join(rel)).unwrap()
}

/// 拒绝时三份 profile、PROFILE.md 和目录都没动。
fn assert_untouched(sb: &Sandbox) {
    assert!(exists(sb, "dev"));
    assert!(!exists(sb, "ops"));
    assert_eq!(
        read(sb, "staff/dev/profile.toml"),
        profile("dev", "staff", Some("boss"))
    );
    assert_eq!(
        read(sb, "staff/lead/profile.toml"),
        profile("lead", "staff", Some("dev"))
    );
    assert_eq!(
        read(sb, "staff/dev/PROFILE.md"),
        "# dev\n\n- 一句话职责：写代码。\n"
    );
}

#[test]
fn rename_moves_the_dir_and_rewrites_the_name() {
    let sb = sandbox();
    let out = sb.run(&["rename", "dev", "ops"]);
    out.assert_code(0);
    let dir = sb.crew_home().join("staff").join("ops");
    assert_eq!(
        out.stdout,
        format!(
            "renamed staff dev to ops ({})\nreviews_to updated in: lead\n",
            dir.display()
        )
    );
    assert!(!exists(&sb, "dev"));
    let staff = sb.run(&["staff", "ops", "--json"]);
    staff.assert_code(0);
    let detail = staff.json();
    assert_eq!(detail["name"], "ops");
    assert_eq!(detail["title"], "员工 dev");
    assert_eq!(detail["reviews_to"], "boss");
    // 记忆跟着目录走。
    assert!(read(&sb, "staff/ops/memory.toml").contains("记忆"));
    sb.run(&["staff", "dev"]).assert_refused_with_hint();
    sb.run(&["lint"]).assert_code(0);
}

#[test]
fn rename_updates_reviews_to_in_other_profiles() {
    let sb = sandbox();
    sb.run(&["rename", "dev", "ops"]).assert_code(0);
    let lead = sb.run(&["staff", "lead", "--json"]).json();
    assert_eq!(lead["reviews_to"], "ops");
    // 不指向它的不动（字节不变）。
    assert_eq!(
        read(&sb, "staff/boss/profile.toml"),
        profile("boss", "commander", None)
    );
}

#[test]
fn rename_rewrites_the_profile_md_heading() {
    let sb = sandbox();
    sb.run(&["rename", "dev", "ops"]).assert_code(0);
    assert_eq!(
        read(&sb, "staff/ops/PROFILE.md"),
        "# ops\n\n- 一句话职责：写代码。\n"
    );
    // 不是模板标题的不动。
    sb.write_crew_file("staff/lead/PROFILE.md", "# 组长 lead\n");
    sb.run(&["rename", "lead", "chief"]).assert_code(0);
    assert_eq!(read(&sb, "staff/chief/PROFILE.md"), "# 组长 lead\n");
}

#[test]
fn rename_keeps_the_commander_role_and_moves_its_prompt() {
    let sb = sandbox();
    sb.run(&["prompt", "--write"]).assert_code(0);
    let index = sb.crew_home().join("cache/pi-commander/prompts/index.json");
    assert!(
        std::fs::read_to_string(&index)
            .unwrap()
            .contains("\"boss\"")
    );
    sb.run(&["rename", "boss", "chief"]).assert_code(0);
    let chief = sb.run(&["staff", "chief", "--json"]).json();
    assert_eq!(chief["role"], "commander");
    assert_eq!(
        sb.run(&["staff", "dev", "--json"]).json()["reviews_to"],
        "chief"
    );
    let text = std::fs::read_to_string(&index).unwrap();
    assert!(!text.contains("\"boss\""), "{text}");
    assert!(text.contains("\"chief\""), "{text}");
    sb.run(&["lint"]).assert_code(0);
}

#[test]
fn rename_relabels_revivable_terminals() {
    let mut sb = sandbox();
    sb.set_env(
        "FAKE_HC_LS_ALL_REPLY",
        json!({"terminals": [
            {"address": "t7", "reason": "stopped_by_restart"},
            {"address": "t8", "reason": "stopped_by_restart"},
            {"address": "t9", "reason": "killed"},
        ]})
        .to_string(),
    );
    let dir = sb.root().join("hc-get");
    let stopped = |address: &str, labels: serde_json::Value| {
        json!({
            "address": address, "name": format!("dev-{address}"), "argv": ["/n/pi"],
            "cwd": "/w", "reason": "stopped_by_restart", "labels": labels,
        })
        .to_string()
    };
    write_file(
        &dir.join("t7.json"),
        &stopped("t7", json!({ "crew": "1", "crew.staff": "dev" })),
    );
    // 已经 revive 过的不改。
    write_file(
        &dir.join("t8.json"),
        &stopped(
            "t8",
            json!({ "crew": "1", "crew.staff": "dev", "crew.revived": "t20" }),
        ),
    );
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    let out = sb.run(&["rename", "dev", "ops", "--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["relabeled"], json!(["t7"]));
    let log = std::fs::read(sb.hc_log()).expect("假 hc 有调用记录");
    assert_eq!(
        String::from_utf8_lossy(&log),
        "ls\0--json\0--label\0crew.staff=dev\0__CALL__\0\
         ls\0--json\0--all\0__CALL__\0\
         get\0t7\0--json\0__CALL__\0\
         get\0t8\0--json\0__CALL__\0\
         label\0t7\0crew.staff=ops\0__CALL__\0"
    );
}

#[test]
fn rename_warns_when_relabeling_fails() {
    let mut sb = sandbox();
    sb.set_env(
        "FAKE_HC_LS_ALL_REPLY",
        r#"{"terminals":[{"address":"t7","reason":"stopped_by_restart"}]}"#,
    );
    let dir = sb.root().join("hc-get");
    write_file(
        &dir.join("t7.json"),
        &json!({
            "address": "t7", "name": "dev-a", "argv": ["/n/pi"], "cwd": "/w",
            "reason": "stopped_by_restart", "labels": { "crew.staff": "dev" },
        })
        .to_string(),
    );
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb.set_env("FAKE_HC_EXIT", "3");
    sb.set_env("FAKE_HC_EXIT_ON", "label");
    let out = sb.run(&["rename", "dev", "ops", "--json"]);
    // 改名已经提交：label 失败只提醒，不回滚。
    out.assert_code(0);
    assert!(exists(&sb, "ops"));
    let value = out.json();
    assert_eq!(value["relabeled"], json!([]));
    let warning = value["warnings"][0].as_str().unwrap();
    assert!(
        warning.contains("hint: run hc label t7 crew.staff=ops"),
        "{warning}"
    );
    assert!(
        out.stderr.contains("hc label t7 crew.staff=ops"),
        "{}",
        out.stderr
    );
}

#[test]
fn rename_json_shape() {
    let sb = sandbox();
    let out = sb.run(&["rename", "dev", "ops", "--json"]);
    out.assert_code(0);
    let dir = sb.crew_home().join("staff").join("ops");
    assert_eq!(
        out.json(),
        json!({
            "from": "dev",
            "name": "ops",
            "dir": dir.display().to_string(),
            "reviews_to_updated": ["lead"],
            "relabeled": [],
            "warnings": [],
        })
    );
}

#[test]
fn rename_refuses_with_live_instance() {
    let mut sb = sandbox();
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"address":"t3","name":"dev-app","status":"working"}]}"#,
    );
    let out = sb.run(&["rename", "dev", "ops"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("dev-app"), "{}", out.stderr);
    assert!(
        out.stderr.contains("hc ls --label crew.staff=dev"),
        "{}",
        out.stderr
    );
    assert_untouched(&sb);
}

#[test]
fn rename_refuses_when_hc_fails() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_EXIT", "1");
    let out = sb.run(&["rename", "dev", "ops"]);
    out.assert_code(3);
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
    assert_untouched(&sb);
}

#[test]
fn rename_refuses_an_existing_name() {
    let sb = sandbox();
    let out = sb.run(&["rename", "dev", "lead"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("already taken"), "{}", out.stderr);
    assert_untouched(&sb);
    // 已有的不是员工目录（普通文件）也算占用。
    sb.write_crew_file("staff/ops", "x");
    sb.run(&["rename", "dev", "ops"]).assert_refused_with_hint();
    assert!(exists(&sb, "dev"));
}

#[test]
fn rename_refuses_a_bad_new_name() {
    let sb = sandbox();
    for name in ["Ops", "../ops", "1ops", "a-very-long-staff-name", ""] {
        sb.run(&["rename", "dev", name]).assert_refused_with_hint();
    }
    assert_untouched(&sb);
}

#[test]
fn rename_refuses_the_same_name() {
    let sb = sandbox();
    let out = sb.run(&["rename", "dev", "dev"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("same as the current name"),
        "{}",
        out.stderr
    );
    assert_untouched(&sb);
}

#[test]
fn rename_refuses_a_missing_staff() {
    let sb = sandbox();
    let out = sb.run(&["rename", "ghost", "ops"]);
    out.assert_refused_with_hint();
    assert!(!exists(&sb, "ops"));
}

/// 员工会话里 CLI 只读：改名被拒。
#[test]
fn rename_refuses_inside_a_staff_session() {
    let mut sb = sandbox();
    let dir = sb.root().join("hc-get");
    let reply = json!({
        "address": "t5",
        "argv": ["/n/pi"],
        "labels": { "crew": "1", "crew.staff": "lead" },
    });
    write_file(&dir.join("t5.json"), &reply.to_string());
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb.set_env("HC_TERMINAL_ID", "t5");
    sb.set_env("CREW_STAFF", "lead");
    let out = sb.run(&["rename", "dev", "ops"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("crew rename is not allowed"),
        "{}",
        out.stderr
    );
    assert_untouched(&sb);
}

/// 自己的两份文件写好之后，别人的 profile 写不进去：自己的写回原样，目录不改名。
#[cfg(unix)]
#[test]
fn rename_rolls_back_when_a_referrer_cannot_be_written() {
    use std::os::unix::fs::PermissionsExt;
    let sb = sandbox();
    // 锁文件先建好：目录只读后员工锁仍能打开，失败落在写 profile.toml 上。
    sb.write_crew_file("staff/lead/.lock", "");
    let lead = sb.crew_home().join("staff/lead");
    std::fs::set_permissions(&lead, std::fs::Permissions::from_mode(0o500)).unwrap();
    let out = sb.run(&["rename", "dev", "ops"]);
    std::fs::set_permissions(&lead, std::fs::Permissions::from_mode(0o700)).unwrap();
    out.assert_refused_with_hint();
    assert_untouched(&sb);
    sb.run(&["lint"]).assert_code(0);
}

#[cfg(unix)]
#[test]
fn rename_refuses_a_symlinked_staff_dir() {
    let sb = sandbox();
    let target = sb.root().join("outside");
    write_file(
        &target.join("profile.toml"),
        &profile("evil", "staff", None),
    );
    let link = sb.crew_home().join("staff").join("evil");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let out = sb.run(&["rename", "evil", "ops"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("symbolic link"), "{}", out.stderr);
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    assert!(!exists(&sb, "ops"));
    let names: Vec<_> = std::fs::read_dir(&target)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("profile.toml")]);
}

/// 复审 P1：只改 `name` / `reviews_to` 那一行，注释、`~` 写法和其余字节原样保留。
#[test]
fn rename_changes_only_the_name_lines_and_keeps_comments_and_tilde() {
    let sb = sandbox();
    let lead = "# 组长的档案\nname = \"lead\"\ntitle = \"组长\"\nagent = \"pi\"\nscope = \"project\"\nprojects = [\"~/repo\"]  # 各机器的 home 不同\nreviews_to = 'dev' # 评审线\n";
    sb.write_crew_file("staff/lead/profile.toml", lead);
    let dev = "name = \"dev\" # 员工名\ntitle = \"员工 dev\"\nagent = \"pi\"\nscope = \"global\"\nrole = \"staff\"\nreviews_to = \"boss\"\n";
    sb.write_crew_file("staff/dev/profile.toml", dev);
    sb.run(&["rename", "dev", "ops"]).assert_code(0);
    assert_eq!(
        read(&sb, "staff/lead/profile.toml"),
        lead.replace("reviews_to = 'dev'", "reviews_to = \"ops\"")
    );
    assert_eq!(
        read(&sb, "staff/ops/profile.toml"),
        dev.replace("name = \"dev\"", "name = \"ops\"")
    );
    sb.run(&["lint"]).assert_code(0);
}

/// 写法改不了一行（多行字符串）时拒绝，什么都不写，hint 说怎么改写。
#[test]
fn rename_refuses_a_profile_it_cannot_change_by_one_line() {
    let sb = sandbox();
    let lead = "name = \"lead\"\ntitle = \"员工 lead\"\nagent = \"pi\"\nscope = \"global\"\nrole = \"staff\"\nreviews_to = \"\"\"dev\"\"\"\n";
    sb.write_crew_file("staff/lead/profile.toml", lead);
    let out = sb.run(&["rename", "dev", "ops"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/lead/profile.toml"),
        "{}",
        out.stderr
    );
    assert_eq!(read(&sb, "staff/lead/profile.toml"), lead);
    assert!(exists(&sb, "dev"));
    assert!(read(&sb, "staff/dev/profile.toml").contains("name = \"dev\""));
}

/// 复审 P2：前台 `crew run` 被杀后残留的认领 label 不算在岗，只提醒怎么摘掉。
#[test]
fn rename_ignores_a_stale_foreground_claim() {
    let mut sb = sandbox();
    sb.set_env(
        "FAKE_HC_LS_LABEL_REPLY",
        r#"{"terminals":[{"address":"t4","name":"","status":"idle"}]}"#,
    );
    let dir = sb.root().join("hc-get");
    write_file(
        &dir.join("t4.json"),
        &json!({
            "address": "t4", "argv": ["/bin/bash"],
            "labels": { "crew": "1", "crew.staff": "dev", "crew.interactive": "1", "crew.pid": "999" },
            "foreground": { "pid": 5, "argv": ["/bin/bash"] },
        })
        .to_string(),
    );
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    let out = sb.run(&["rename", "dev", "ops", "--json"]);
    out.assert_code(0);
    assert!(exists(&sb, "ops"));
    let warning = out.json()["warnings"][0].as_str().unwrap().to_owned();
    assert!(warning.contains("no longer in the foreground"), "{warning}");
    // 认领还在前台时照旧拒绝。
    write_file(
        &dir.join("t4.json"),
        &json!({
            "address": "t4", "argv": ["/bin/bash"],
            "labels": { "crew": "1", "crew.staff": "ops", "crew.interactive": "1", "crew.pid": "5" },
            "foreground": { "pid": 5, "argv": ["crew", "run", "ops"] },
        })
        .to_string(),
    );
    sb.run(&["rename", "ops", "dev"]).assert_refused_with_hint();
    assert!(exists(&sb, "ops"));
}

/// 复审 P2：文件已写、目录还没改名时进程被杀；原样重跑同一条命令就补完。
#[test]
fn rename_finishes_after_an_interrupted_run() {
    let sb = sandbox();
    // 造出中断现场：自己的 name 与别人的 reviews_to 已是新名，目录还叫旧名。
    sb.write_crew_file(
        "staff/dev/profile.toml",
        &profile("ops", "staff", Some("boss")),
    );
    sb.write_crew_file(
        "staff/lead/profile.toml",
        &profile("lead", "staff", Some("ops")),
    );
    let lint = sb.run(&["lint"]);
    lint.assert_code(1);
    assert!(
        lint.stderr.contains("crew rename dev ops"),
        "{}",
        lint.stderr
    );
    sb.run(&["rename", "dev", "ops"]).assert_code(0);
    assert!(!exists(&sb, "dev"));
    assert_eq!(
        read(&sb, "staff/lead/profile.toml"),
        profile("lead", "staff", Some("ops"))
    );
    sb.run(&["lint"]).assert_code(0);
}

/// 复审 P2：文件都写好了、目录改名失败（`staff/` 只读）：自己的两份文件写回原样。
#[cfg(unix)]
#[test]
fn rename_rolls_back_when_the_directory_cannot_be_renamed() {
    use std::os::unix::fs::PermissionsExt;
    let sb = sandbox();
    // 锁文件先建好：`staff/` 只读后员工锁仍能打开。
    for name in ["boss", "dev", "lead"] {
        sb.write_crew_file(format!("staff/{name}/.lock"), "");
    }
    let root = sb.crew_home().join("staff");
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o500)).unwrap();
    let out = sb.run(&["rename", "dev", "ops"]);
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    out.assert_refused_with_hint();
    assert_untouched(&sb);
    sb.run(&["lint"]).assert_code(0);
}
