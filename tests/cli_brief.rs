//! `crew brief` 的集成测试（PLAN §4.20）：假 hc 用 `FAKE_HC_LS_REPLY` 给在岗终端，
//! `FAKE_HC_GET_DIR` 给每个终端的 label。

mod common;

use common::Sandbox;
use serde_json::json;

/// 一行：hc 的 `--json` 输出只认最后一行 JSON。
const LS: &str = concat!(
    r#"{"terminals":["#,
    r#"{"address":"t14m","name":"fe-dev-crew","status":"working","cwd":"/w/fe","state":"live"},"#,
    r#"{"address":"wsl/t2","name":"far-crew","status":"idle","state":"live"},"#,
    r#"{"address":"t15a","name":"be-dev-crew","status":"idle","cwd":"/w/be","state":"live"}"#,
    r#"]}"#
);

fn sandbox() -> Sandbox {
    let mut sb = Sandbox::new();
    // t14m 没有 env 包装，按员工是否在本数据目录判归属。
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"前端工程师\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    let get = json!({
        "address": "t14m",
        "labels": {"crew": "1", "crew.staff": "fe-dev", "crew.task": "/runs/x/task.md",
                   "crew.report": "/runs/x/report.md", "crew.branch": "feat-x",
                   "crew.reports_to": "be-dev-crew", "crew.liaison": "ux-crew",
                   "crew.doing": "fix the tab focus"},
    });
    std::fs::write(dir.join("t14m.json"), get.to_string()).unwrap();
    // t15a 没有 get 文件：模拟 ls 之后刚好结束的终端。
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb.set_env("FAKE_HC_LS_REPLY", LS);
    sb
}

#[test]
fn brief_lists_on_duty_staff_with_task_and_report() {
    let sb = sandbox();
    let out = sb.run(&["brief"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        "on duty: 2 (all instances)\n\
         前端工程师 · fe-dev (fe-dev-crew)  working  /w/fe    t14m\n    \
         doing  fix the tab focus\n    \
         to     → be-dev-crew\n    \
         peer   ux-crew\n    \
         branch feat-x\n    \
         task   /runs/x/task.md\n    \
         report /runs/x/report.md\n\
         ? (be-dev-crew)                    idle     /w/be    t15a\n"
    );
}

#[test]
fn brief_json_shape() {
    let sb = sandbox();
    let out = sb.run(&["brief", "--json"]);
    out.assert_code(0);
    assert_eq!(
        out.json(),
        json!({
            "on_duty": [
                {"address": "t14m", "instance": "fe-dev-crew", "staff": "fe-dev", "alias": null,
                 "title": "前端工程师", "status": "working", "cwd": "/w/fe", "task": "/runs/x/task.md",
                 "report": "/runs/x/report.md", "branch": "feat-x", "orphan": false, "interactive": false, "report_waiting": false,
                 "doing": "fix the tab focus",
                 "reports_to": {"name": "be-dev-crew", "address": "t15a", "source": "label"},
                 "liaisons": ["ux-crew"]},
                {"address": "t15a", "instance": "be-dev-crew", "staff": null, "alias": null, "title": null,
                 "status": "idle",
                 "cwd": "/w/be", "task": null, "report": null, "branch": null, "orphan": false, "interactive": false, "report_waiting": false,
                 "doing": null, "reports_to": null, "liaisons": []},
            ],
            "dispatched_by": null,
            "hidden": 0,
        })
    );
}

#[test]
fn brief_asks_hc_for_crew_terminals_only() {
    let sb = sandbox();
    sb.run(&["brief"]).assert_code(0);
    let log = std::fs::read(sb.hc_log()).unwrap();
    let calls: Vec<Vec<String>> = log
        .split(|b| *b == 0)
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect::<Vec<_>>()
        .split(|s| s == "__CALL__")
        .map(|c| c.iter().filter(|s| !s.is_empty()).cloned().collect())
        .filter(|c: &Vec<String>| !c.is_empty())
        .collect();
    assert_eq!(
        calls,
        vec![
            vec!["ls", "--json", "--label", "crew=1"],
            // 在线名单：给汇报对象按名字找人（PLAN §4.33）。
            vec!["ls", "--json"],
            vec!["get", "t14m", "--json"],
            vec!["get", "t15a", "--json"],
        ]
    );
}

#[test]
fn brief_with_nobody_on_duty() {
    let sb = Sandbox::new();
    let out = sb.run(&["brief"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "on duty: 0 (all instances)\n");
}

#[test]
fn brief_hc_failure_exits_3_with_hint() {
    let mut sb = Sandbox::new();
    sb.set_env("FAKE_HC_EXIT", "1");
    let out = sb.run(&["brief"]);
    out.assert_code(3);
    assert!(
        out.stderr
            .contains("crew: cannot list on-duty staff from hc: hc exited with code 1"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
    assert!(out.stdout.is_empty(), "{}", out.stdout);
}

/// hc 不应答（core 卡住、WSL 正在启动）：5 秒后放弃，exit 3 带 hint，不一直等（ADR 0002）。
#[test]
fn brief_times_out_with_exit_3_and_hint() {
    let mut sb = Sandbox::new();
    sb.set_env("FAKE_HC_HANG_ON", "ls");
    let started = std::time::Instant::now();
    let out = sb.run(&["brief"]);
    let took = started.elapsed();
    out.assert_code(3);
    assert!(
        out.stderr.starts_with(
            "crew: cannot list on-duty staff from hc: hc did not answer within 5 s (hc ls)\nhint: "
        ),
        "{}",
        out.stderr
    );
    assert!(out.stdout.is_empty(), "{}", out.stdout);
    assert!(
        took >= std::time::Duration::from_secs(5) && took < std::time::Duration::from_secs(8),
        "{took:?}"
    );
}

/// 别的 `CREW_HOME` 的实例不出现（PLAN §4.20 的归属判据）：env 包装的 `CREW_HOME=` 不同，
/// 或没有包装且员工不在本数据目录。
#[test]
fn brief_skips_instances_of_another_crew_home() {
    let mut sb = sandbox();
    let dir = sb.root().join("hc-get");
    let other = sb.root().join("other-crew-home");
    std::fs::create_dir_all(&other).unwrap();
    let mine = sb.crew_home().display().to_string();
    let ls = json!({"terminals": [
        {"address": "t1", "name": "mine-crew", "status": "idle"},
        {"address": "t2", "name": "wrapped-other-crew", "status": "idle"},
        {"address": "t3", "name": "unknown-staff-crew", "status": "idle"},
    ]});
    sb.set_env("FAKE_HC_LS_REPLY", ls.to_string());
    let get = |addr: &str, staff: &str, home: Option<&str>| {
        let mut argv = vec!["/usr/bin/env".to_owned()];
        argv.extend(home.map(|h| format!("CREW_HOME={h}")));
        argv.push(format!("CREW_STAFF={staff}"));
        argv.push("/n/pi".to_owned());
        let value =
            json!({"address": addr, "argv": argv, "labels": {"crew": "1", "crew.staff": staff}});
        std::fs::write(dir.join(format!("{addr}.json")), value.to_string()).unwrap();
    };
    get("t1", "fe-dev", Some(&mine));
    // 同名员工，但启动时的 CREW_HOME 是别的目录。
    get("t2", "fe-dev", Some(&other.display().to_string()));
    // 没有 CREW_HOME=，员工 be-dev 不在本数据目录。
    get("t3", "be-dev", None);
    let out = sb.run(&["brief", "--json"]);
    out.assert_code(0);
    let addresses: Vec<String> = out.json()["on_duty"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["address"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(addresses, ["t1"]);
    assert_eq!(
        sb.run(&["brief"]).stdout.lines().next(),
        Some("on duty: 1 (all instances)")
    );
}

#[test]
fn brief_outside_hc_terminal_lists_everything_with_a_note() {
    // 沙箱清空了 HC_TERMINAL_ID，祖先的终端属于别的 CREW_HOME：找不到调用者，退回列全部。
    let sb = sandbox();
    let out = sb.run(&["brief"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout.lines().next(),
        Some("on duty: 2 (all instances)")
    );
    assert!(
        out.stderr.contains(
            "crew: not inside an hc terminal of this crew home, so every on-duty instance is \
             listed (same as --all)"
        ),
        "{}",
        out.stderr
    );
}

/// 一个「调用者 t20 是 Commander」的环境：t20 自己派了 t1，t21（另一个在线 Commander）派了 t2，
/// t3 的 parent t8 已经结束，t4 没有 parent（`hc connect` 派的）。online 是 `hc ls --json` 的
/// 在线终端集合：t8 不在里面。
fn dispatched_sandbox() -> Sandbox {
    let mut sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    for address in ["t20", "t1", "t2", "t3", "t4"] {
        let get = json!({"address": address, "labels": {"crew": "1", "crew.staff": "fe-dev"}});
        std::fs::write(dir.join(format!("{address}.json")), get.to_string()).unwrap();
    }
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb.set_env("HC_TERMINAL_ID", "t20");
    sb.set_env(
        "FAKE_HC_LS_LABEL_REPLY",
        json!({"terminals": [
            {"address": "t1", "name": "mine", "parent": "t20", "status": "idle"},
            {"address": "t2", "name": "other", "parent": "t21", "status": "idle"},
            {"address": "t3", "name": "ended", "parent": "t8", "status": "idle"},
            {"address": "t4", "name": "no-parent", "status": "idle"},
        ]})
        .to_string(),
    );
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        json!({"terminals": [
            {"address": "t20", "status": "working"},
            {"address": "t21", "status": "working"},
            {"address": "t1", "status": "idle"},
            {"address": "t2", "status": "idle"},
        ]})
        .to_string(),
    );
    sb
}

#[test]
fn brief_lists_own_dispatch_and_marks_orphans() {
    let sb = dispatched_sandbox();
    let out = sb.run(&["brief"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        "on duty: 3 (dispatched by t20; --all shows 4)\n\
         fe-dev (mine)       idle              t1\n\
         fe-dev (ended)      idle    [orphan]  t3\n\
         fe-dev (no-parent)  idle    [orphan]  t4\n"
    );
    assert!(out.stderr.is_empty(), "{}", out.stderr);
}

/// 前台 `crew run` 把自己的终端标成员工（`crew.interactive=1`，PLAN §3.4）：调用者自己的终端不列，
/// 别的会话标 `[interactive]` 而不是 `[orphan]`。
#[test]
fn brief_marks_foreground_session_interactive_and_skips_the_callers_own_terminal() {
    let mut sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    for address in ["t20", "t5"] {
        // 前台是认领它的 crew run（旧认领没有 crew.pid，按 argv 认）：认领有效。
        let get = json!({"address": address,
                         "labels": {"crew": "1", "crew.staff": "fe-dev", "crew.interactive": "1"},
                         "foreground": {"pid": 4242, "argv": ["crew", "run", "fe-dev"]}});
        std::fs::write(dir.join(format!("{address}.json")), get.to_string()).unwrap();
    }
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb.set_env("HC_TERMINAL_ID", "t20");
    sb.set_env(
        "FAKE_HC_LS_LABEL_REPLY",
        json!({"terminals": [
            {"address": "t20", "name": "cmdr", "status": "working"},
            {"address": "t5", "name": "fe-dev-fg", "status": "idle"},
        ]})
        .to_string(),
    );
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        json!({"terminals": [{"address": "t20", "status": "working"}]}).to_string(),
    );

    let out = sb.run(&["brief"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        "on duty: 1 (dispatched by t20; --all shows 2)\n\
         fe-dev (fe-dev-fg)  idle    [interactive]  t5\n"
    );
    // 调用者自己的终端（t20）也是前台会话认领的：不列，只说明原因（认领有效，不教人摘）。
    assert!(
        out.stderr
            .starts_with("crew: this terminal (t20) counts as staff fe-dev from a foreground crew run, so it is not listed\nhint: crew brief --all lists it too\n"),
        "{}",
        out.stderr
    );

    let all = sb.run(&["brief", "--all"]);
    all.assert_code(0);
    assert_eq!(
        all.stdout,
        "on duty: 2 (all instances)\n\
         fe-dev (cmdr)       working    [interactive]  t20\n\
         fe-dev (fe-dev-fg)  idle       [interactive]  t5\n"
    );
}

#[test]
fn brief_json_shape_with_dispatch_filter() {
    let sb = dispatched_sandbox();
    let out = sb.run(&["brief", "--json"]);
    out.assert_code(0);
    assert_eq!(
        out.json(),
        json!({
            "on_duty": [
                {"address": "t1", "instance": "mine", "staff": "fe-dev", "alias": null, "title": null,
                 "status": "idle", "cwd": null, "task": null, "report": null, "branch": null, "orphan": false, "interactive": false, "report_waiting": false, "doing": null, "reports_to": null, "liaisons": []},
                {"address": "t3", "instance": "ended", "staff": "fe-dev", "alias": null, "title": null,
                 "status": "idle", "cwd": null, "task": null, "report": null, "branch": null, "orphan": true, "interactive": false, "report_waiting": false, "doing": null, "reports_to": null, "liaisons": []},
                {"address": "t4", "instance": "no-parent", "staff": "fe-dev", "alias": null, "title": null,
                 "status": "idle", "cwd": null, "task": null, "report": null, "branch": null, "orphan": true, "interactive": false, "report_waiting": false, "doing": null, "reports_to": null, "liaisons": []},
            ],
            "dispatched_by": "t20",
            "hidden": 1,
        })
    );
}

#[test]
fn brief_all_lists_other_commanders_staff() {
    let sb = dispatched_sandbox();
    let out = sb.run(&["brief", "--all"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        "on duty: 4 (all instances)\n\
         fe-dev (mine)       idle      t1\n\
         fe-dev (other)      idle      t2\n\
         fe-dev (ended)      idle      t3\n\
         fe-dev (no-parent)  idle      t4\n"
    );
    assert!(out.stderr.is_empty(), "{}", out.stderr);
}

#[test]
fn brief_filters_by_parent_and_lists_live_terminals_once() {
    let sb = dispatched_sandbox();
    sb.run(&["brief"]).assert_code(0);
    let log = std::fs::read(sb.hc_log()).unwrap();
    let calls: Vec<Vec<String>> = log
        .split(|b| *b == 0)
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect::<Vec<_>>()
        .split(|s| s == "__CALL__")
        .map(|c| c.iter().filter(|s| !s.is_empty()).cloned().collect())
        .filter(|c: &Vec<String>| !c.is_empty())
        .collect();
    assert_eq!(
        calls,
        vec![
            vec!["ls", "--json", "--label", "crew=1"],
            vec!["get", "t20", "--json"],
            vec!["ls", "--json"],
            vec!["get", "t1", "--json"],
            vec!["get", "t2", "--json"],
            vec!["get", "t3", "--json"],
            vec!["get", "t4", "--json"],
        ]
    );
}

#[test]
fn brief_warns_when_commander_prompt_is_stale() {
    let sb = sandbox();
    sb.add_staff(
        "boss",
        "name = \"boss\"\nrole = \"commander\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.run(&["prompt", "--write"]).assert_code(0);
    let before = sb.run(&["brief", "--json"]);
    before.assert_code(0);
    assert!(!before.stderr.contains("stale"), "{}", before.stderr);

    let boss = sb.crew_home().join("staff").join("boss");
    let profile_md = sb.write_crew_file(boss.join("PROFILE.md"), "# boss\n");
    let out = sb.run(&["brief", "--json"]);
    out.assert_code(0);
    assert_eq!(out.json(), before.json(), "--json 结构不变");
    assert!(
        out.stderr.contains(&format!(
            "crew: the pre-rendered Commander prompt is stale ({} appeared)\nhint: run crew prompt --write, then /reload in pi\n",
            profile_md.display()
        )),
        "{}",
        out.stderr
    );
}

/// 回报可能因为 Commander 开着提问对话框被拒（hc send blocked）而丢：报告文件已写好、
/// 没验收过或验收后又改过的 done / idle 实例标 `[report waiting]`（PLAN §4.20）。
#[test]
fn brief_flags_reports_waiting_for_acceptance() {
    let mut sb = Sandbox::new();
    sb.add_staff(
        "be-dev",
        "name = \"be-dev\"\ntitle = \"\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let reports = sb.root().join("reports");
    std::fs::create_dir_all(&reports).unwrap();
    let written = reports.join("written.md");
    std::fs::write(&written, "结论: PASS\n未验证项: 无\n").unwrap();
    let missing = reports.join("missing.md");
    let ls = json!({"terminals": [
        // 报告在、没验收过：标。
        {"address": "t1", "name": "new-report", "status": "done"},
        // 报告在、验收时间比它新：不标。
        {"address": "t2", "name": "accepted", "status": "idle"},
        // 还在干活：报告可能只写了一半，不标。
        {"address": "t3", "name": "busy", "status": "working"},
        // 报告还没写：不标。
        {"address": "t4", "name": "no-file", "status": "done"},
        // 验收过、之后又改了报告（返工）：标。
        {"address": "t5", "name": "reworked", "status": "idle"},
    ]});
    sb.set_env("FAKE_HC_LS_REPLY", ls.to_string());
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    let get = |addr: &str, report: &std::path::Path, accepted_at: Option<&str>| {
        let mut labels = json!({"crew": "1", "crew.staff": "be-dev",
                                "crew.report": report.display().to_string()});
        if let Some(at) = accepted_at {
            labels["crew.accepted_at"] = json!(at);
        }
        let body = json!({"address": addr, "labels": labels});
        std::fs::write(dir.join(format!("{addr}.json")), body.to_string()).unwrap();
    };
    get("t1", &written, None);
    get("t2", &written, Some("2999-01-01T00:00:00+08:00"));
    get("t3", &written, None);
    get("t4", &missing, None);
    get("t5", &written, Some("2000-01-01T00:00:00+08:00"));
    sb.set_env("FAKE_HC_GET_DIR", &dir);

    let out = sb.run(&["brief"]);
    out.assert_code(0);
    let (w, m) = (written.display(), missing.display());
    assert_eq!(
        out.stdout,
        format!(
            "on duty: 5 (all instances)\n\
             be-dev (new-report)  done       [report waiting]  t1\n    report {w}\n\
             be-dev (accepted)    idle                         t2\n    report {w}\n\
             be-dev (busy)        working                      t3\n    report {w}\n\
             be-dev (no-file)     done                         t4\n    report {m}\n\
             be-dev (reworked)    idle       [report waiting]  t5\n    report {w}\n"
        )
    );

    let out = sb.run(&["brief", "--json"]);
    out.assert_code(0);
    let flags: Vec<(String, bool)> = out.json()["on_duty"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["address"].as_str().unwrap().to_owned(),
                d["report_waiting"].as_bool().unwrap(),
            )
        })
        .collect();
    let expect = [
        ("t1", true),
        ("t2", false),
        ("t3", false),
        ("t4", false),
        ("t5", true),
    ];
    assert_eq!(
        flags,
        expect.map(|(a, w)| (a.to_owned(), w)),
        "{}",
        out.stdout
    );
}

/// 调用者自己的终端还带着前台会话的 label，但认领它的 `crew run` 已不在前台（被杀、重启后换成
/// 新 shell、被挂起）：crew 不再当它是员工，stderr 给出摘 label 的整条命令；stdout 不变。
#[test]
fn brief_notes_a_claimed_own_terminal_with_the_clear_command() {
    let sb = dispatched_sandbox();
    let dir = sb.root().join("hc-get");
    let claimed = json!({"address": "t20", "labels": {"crew": "1", "crew.staff": "fe-dev",
                         "crew.project": "w-repo", "crew.interactive": "1", "crew.pid": "4242"},
                         "foreground": {"pid": 100, "argv": ["/usr/bin/zsh"]}});
    std::fs::write(dir.join("t20.json"), claimed.to_string()).unwrap();
    let out = sb.run(&["brief"]);
    out.assert_code(0);
    assert!(
        out.stderr.contains(
            "crew: hc terminal t20 still carries the labels of a foreground crew run of fe-dev, but that crew run is no longer in the foreground, so crew ignores them\n\
             hint: if that crew run is only suspended (Ctrl-Z), resume it with fg; otherwise remove the labels with `hc label t20 crew= crew.interactive= crew.pid= crew.project= crew.staff=`"
        ),
        "{}",
        out.stderr
    );
    assert_eq!(out.stdout, sb.run(&["brief"]).stdout);
    assert!(
        out.stdout.starts_with("on duty: 3 (dispatched by t20;"),
        "{}",
        out.stdout
    );
}

/// 显示名（`crew.alias`）：`crew brief` 用它当主名，title 与实例名都保留（实例名要给
/// `crew revive` 用），JSON 里仍是两个字段各给一份。
#[test]
fn brief_shows_the_display_name_first_and_keeps_the_instance_name() {
    let mut sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"前端工程师\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    let get = json!({
        "address": "t30",
        "labels": {"crew": "1", "crew.staff": "fe-dev", "crew.alias": "构建日志"},
    });
    std::fs::write(dir.join("t30.json"), get.to_string()).unwrap();
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        json!({"terminals": [
            {"address": "t30", "name": "fe-dev-crew", "status": "working", "cwd": "/w/fe", "state": "live"},
        ]})
        .to_string(),
    );
    let out = sb.run(&["brief"]);
    out.assert_code(0);
    assert!(
        out.stdout
            .contains("构建日志 · 前端工程师 · fe-dev (fe-dev-crew)"),
        "{}",
        out.stdout
    );
    let listed = sb.run(&["brief", "--json"]);
    listed.assert_code(0);
    assert_eq!(listed.json()["on_duty"][0]["alias"], "构建日志");
    assert_eq!(listed.json()["on_duty"][0]["instance"], "fe-dev-crew");
}
