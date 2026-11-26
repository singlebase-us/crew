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
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    let get = json!({
        "address": "t14m",
        "labels": {"crew": "1", "crew.staff": "fe-dev", "crew.task": "/runs/x/task.md",
                   "crew.report": "/runs/x/report.md", "crew.branch": "feat-x"},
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
        "on duty: 2\n\
         t14m  fe-dev (fe-dev-crew)  working  /w/fe\n    \
         branch feat-x\n    \
         task   /runs/x/task.md\n    \
         report /runs/x/report.md\n\
         t15a  ? (be-dev-crew)  idle  /w/be\n"
    );
}

#[test]
fn brief_json_shape() {
    let sb = sandbox();
    let out = sb.run(&["brief", "--json"]);
    out.assert_code(0);
    assert_eq!(
        out.json(),
        json!({"on_duty": [
            {"address": "t14m", "instance": "fe-dev-crew", "staff": "fe-dev", "status": "working",
             "cwd": "/w/fe", "task": "/runs/x/task.md", "report": "/runs/x/report.md", "branch": "feat-x"},
            {"address": "t15a", "instance": "be-dev-crew", "staff": null, "status": "idle",
             "cwd": "/w/be", "task": null, "report": null, "branch": null},
        ]})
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
    assert_eq!(out.stdout, "on duty: 0\n");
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
    assert_eq!(sb.run(&["brief"]).stdout.lines().next(), Some("on duty: 1"));
}
