//! 原生 Windows 上派活走 `hc connect`（PLAN §4.11 第 2 项），请求里的 `argv`、`env`、`labels`
//! 和 Linux 上 `hc run … -- /usr/bin/env K=V… <agent>` 的 argv 一一对应。共用的测试在 Windows 上
//! 先用这里的函数把请求**严格**换回等价的 `hc run` argv，再和同一份期望值逐字比较：
//! 字段、键、顺序有任何出入都直接 panic，而不是宽松地忽略。
//! 请求的原始 JSON 由 `cli_run::windows_connect_request_exact` 单独逐字段断言。
//! 只适用于派活（`terminal.run`，labels 按 `launch::run` 的顺序）；别的 connect 请求不要用它。
//! 只在 `cfg!(windows)` 下调用：Linux 上 crew 不该发 connect，让原样的记录去撞 Linux 的期望值。

use serde_json::{Value, json};

/// labels 在 `hc run` 里的顺序（`launch::run` 的顺序）：身份三个键与 `crew.session`（只在员工有会话 id
/// 时出现）在前，revive 带过来的旧标签（排序）居中，汇报关系三个键（`crew.reports_to`、`crew.liaison`、
/// `crew.doing`，PLAN §4.33，有就出现）在后。
const HEAD_LABELS: [&str; 4] = ["crew", "crew.staff", "crew.project", "crew.session"];
const RELATION_LABELS: [&str; 3] = ["crew.reports_to", "crew.liaison", "crew.doing"];
/// env 包装里变量的顺序（`pi::launch` 的顺序）；后两个只在部分员工上出现。
const ENV: [&str; 5] = [
    "PATH",
    "CREW_HOME",
    "CREW_STAFF",
    "PI_PROGRAM_STATUS",
    "CREW_BIN",
];

/// 只在部分员工上出现的变量：pi 有 `PI_PROGRAM_STATUS`，role = commander 的 pi 还有 `CREW_BIN`。
/// 其余三个每次都必须有。
const OPTIONAL_ENV: [&str; 2] = ["PI_PROGRAM_STATUS", "CREW_BIN"];

fn text(v: &Value, what: &str) -> String {
    v.as_str()
        .unwrap_or_else(|| panic!("{what} 应是字符串：{v}"))
        .to_owned()
}

fn keys(v: &Value, what: &str) -> Vec<String> {
    v.as_object()
        .unwrap_or_else(|| panic!("{what} 应是对象：{v}"))
        .keys()
        .cloned()
        .collect()
}

/// `terminal.run` 的 `params` → `hc run` 的参数（不含 hc 程序名）。`caller`（调用方在 hc 终端里时 crew
/// 显式传，W1c spike 第④条）只能是字符串；Linux 上 hc 从 `HC_TERMINAL_ID` 环境变量读它，argv 里没有对应项，
/// 所以这里验完形状就丢掉，值由 `cli_run::windows_connect_request_exact` 核对。
pub fn run_argv(params: &Value) -> Vec<String> {
    let mut expected_keys = vec!["argv", "cwd", "env", "labels", "name"];
    if params.get("caller").is_some() {
        text(&params["caller"], "caller");
        expected_keys.insert(1, "caller");
    }
    assert_eq!(
        keys(params, "params"),
        expected_keys,
        "terminal.run 的参数字段：{params}"
    );
    let mut argv: Vec<String> = ["run", "--bg", "--json", "--name"]
        .map(str::to_owned)
        .to_vec();
    argv.push(text(&params["name"], "name"));
    argv.push("--cwd".to_owned());
    argv.push(text(&params["cwd"], "cwd"));

    let labels = &params["labels"];
    let label_keys = keys(labels, "labels");
    let present = |key: &str| label_keys.iter().any(|k| k == key);
    for key in ["crew", "crew.staff", "crew.project"] {
        assert!(present(key), "labels 缺 {key}：{labels}");
    }
    // `params["labels"]` 是按键排序的对象，所以中间那组旧标签天然是排序的。
    let order: Vec<&String> = HEAD_LABELS
        .iter()
        .filter_map(|k| label_keys.iter().find(|l| l == k))
        .chain(label_keys.iter().filter(|k| {
            !HEAD_LABELS.contains(&k.as_str()) && !RELATION_LABELS.contains(&k.as_str())
        }))
        .chain(
            RELATION_LABELS
                .iter()
                .filter_map(|k| label_keys.iter().find(|l| l == k)),
        )
        .collect();
    if let Some(stray) = order
        .iter()
        .find(|k| !k.starts_with("crew.") && **k != "crew")
    {
        panic!("labels 里有 crew. 以外的键 {stray}：{labels}");
    }
    for key in order {
        argv.push("--label".to_owned());
        argv.push(format!("{key}={}", text(&labels[key.as_str()], key)));
    }

    argv.push("--".to_owned());
    argv.push("/usr/bin/env".to_owned());
    let env = &params["env"];
    let env_keys = keys(env, "env");
    let mut expected: Vec<String> = ENV
        .iter()
        .filter(|k| !OPTIONAL_ENV.contains(k) || env_keys.iter().any(|e| e == *k))
        .map(|k| (*k).to_owned())
        .collect();
    expected.sort();
    assert_eq!(env_keys, expected, "env：{env}");
    for key in ENV {
        if let Some(value) = env.get(key) {
            argv.push(format!("{key}={}", text(value, key)));
        }
    }

    let agent = params["argv"]
        .as_array()
        .unwrap_or_else(|| panic!("argv 应是数组：{params}"));
    argv.extend(agent.iter().map(|a| text(a, "argv 元素")));
    argv
}

/// 假 hc 的一次 `connect` 记录（`connect`、`hello` 行、`terminal.run` 行）→ 等价的 `hc run` argv。
pub fn call_argv(call: &[String]) -> Vec<String> {
    assert_eq!(
        call.len(),
        3,
        "connect 应只发 hello 和 terminal.run：{call:?}"
    );
    assert_eq!(call[0], "connect");
    let hello: Value = serde_json::from_str(&call[1]).expect("hello 请求是 JSON");
    assert_eq!(
        hello,
        json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": {}})
    );
    let run: Value = serde_json::from_str(&call[2]).expect("terminal.run 请求是 JSON");
    assert_eq!(keys(&run, "请求"), ["id", "jsonrpc", "method", "params"]);
    assert_eq!(run["jsonrpc"], "2.0");
    assert_eq!(run["id"], 2);
    assert_eq!(run["method"], "terminal.run");
    run_argv(&run["params"])
}

/// `--dry-run --json` 的 connect 形状 → `[hc 路径, "run", …]`，和 Linux 的 argv 数组对齐。
pub fn dry_run_argv(value: &Value) -> Vec<String> {
    assert_eq!(keys(value, "dry-run 输出"), ["hc", "method", "params"]);
    let hc = value["hc"]
        .as_array()
        .unwrap_or_else(|| panic!("hc 应是数组：{value}"));
    assert_eq!(hc.len(), 2, "{value}");
    assert_eq!(hc[1], "connect");
    assert_eq!(value["method"], "terminal.run");
    let mut argv = vec![text(&hc[0], "hc 路径")];
    argv.extend(run_argv(&value["params"]));
    argv
}
