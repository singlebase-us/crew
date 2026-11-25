use super::activity::*;
use super::graph::*;
use super::locate::*;
use super::nodes::*;
use super::reader::*;
use super::*;
use crate::agent::AgentKind;
use crate::error::Error;
use crate::hc::TerminalInfo;
use crate::hc::instances;
use crate::staff::profile::Profile;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn profile(text: &str) -> Profile {
    Profile::parse_with_home(text, None).unwrap()
}

fn info(address: &str, staff: Option<&str>) -> TerminalInfo {
    let labels = staff.map(|s| json!({ "crew": "1", "crew.staff": s }));
    serde_json::from_value(json!({ "address": address, "labels": labels })).unwrap()
}

fn fill(cache: &mut LabelCache, instances: &Value, staff: &[(&str, &str)]) {
    let map: HashMap<&str, &str> = staff.iter().copied().collect();
    cache.fill(&node_set(instances), |addr| match map.get(addr) {
        Some(s) => Ok(info(addr, Some(s))),
        None => Err(Error::external("no such terminal", "test")),
    });
}

fn without_time(mut graph: Value) -> Value {
    assert!(graph["generated_ms"].as_i64().is_some_and(|t| t > 0));
    graph.as_object_mut().unwrap().remove("generated_ms");
    graph
}

fn crew_term(address: &str, name: &str, parent: Option<&str>, status: &str) -> Value {
    json!({ "address": address, "name": name, "parent": parent, "agent": "pi",
                "state": "live", "status": status, "where": "crew-rs / Leader" })
}

#[test]
fn graph_staff_from_label_not_instance_name() {
    // 实例名像别的员工（architect-…），label 说它是 senior-be：以 label 为准。
    let crew = json!({ "terminals": [crew_term("t14m", "architect-flow", None, "working")] });
    let inst = instances::with_tree(crew, None);
    let mut cache = LabelCache::new();
    fill(&mut cache, &inst, &[("t14m", "senior-be")]);
    let profiles = [
        profile("name = \"senior-be\"\ntitle = \"高级后端\"\nagent = \"pi\"\nscope = \"global\"\n"),
        profile("name = \"architect\"\ntitle = \"架构师\"\nagent = \"pi\"\nscope = \"global\"\n"),
    ];
    let g = graph(&inst, None, &mut cache, &profiles);
    assert_eq!(g["nodes"][0]["staff"], "senior-be");
    assert_eq!(g["nodes"][0]["title"], "高级后端");
}

#[test]
fn graph_model_from_profile_regardless_of_project_scope() {
    let crew = json!({ "terminals": [crew_term("t1", "fe-x", None, "idle")] });
    let inst = instances::with_tree(crew, None);
    let mut cache = LabelCache::new();
    fill(&mut cache, &inst, &[("t1", "fe")]);
    let profiles = [profile(
        "name = \"fe\"\ntitle = \"前端\"\nagent = \"claude\"\nmodel = \"claude-opus-5-5\"\nscope = \"project\"\nprojects = [\"/somewhere/else\"]\n",
    )];
    let g = graph(&inst, None, &mut cache, &profiles);
    assert_eq!(g["nodes"][0]["model"], "claude-opus-5-5");
    assert_eq!(g["nodes"][0]["title"], "前端");
}

#[test]
fn graph_missing_profile_keeps_staff_null_title() {
    let crew = json!({ "terminals": [
            crew_term("t1", "gone-x", None, "idle"),
            crew_term("t2", "nolabel-x", None, "idle"),
        ] });
    let inst = instances::with_tree(crew, None);
    let mut cache = LabelCache::new();
    // t1 的员工已归档（没有 profile）；t2 的 hc get 失败。
    fill(&mut cache, &inst, &[("t1", "gone")]);
    let profiles = [profile(
        "name = \"other\"\ntitle = \"别人\"\nagent = \"pi\"\nmodel = \"m\"\nscope = \"global\"\n",
    )];
    let g = graph(&inst, None, &mut cache, &profiles);
    assert_eq!(g["nodes"][0]["staff"], "gone");
    assert_eq!(g["nodes"][0]["title"], Value::Null);
    assert_eq!(g["nodes"][0]["model"], Value::Null);
    assert_eq!(g["nodes"][1]["staff"], Value::Null);
    assert_eq!(g["nodes"][1]["title"], Value::Null);
}

#[test]
fn graph_flattens_instances_tree_with_cycle_flag() {
    let crew = json!({ "terminals": [
            crew_term("t3", "c", Some("t2"), "idle"),
            crew_term("t2", "b", Some("t0"), "working"),
            crew_term("t5", "x", Some("t6"), "idle"),
            crew_term("t6", "y", Some("t5"), "done"),
            crew_term("t7", "z", Some("t9"), "blocked"),
        ] });
    let mut all = crew.clone();
    all["terminals"].as_array_mut().unwrap().push(json!(
        { "address": "t0", "agent": "zsh", "state": "live", "where": "crew-rs / 1" }
    ));
    let inst = instances::with_tree(crew, Some(&all));
    let mut cache = LabelCache::new();
    let g = without_time(graph(&inst, Some(&all), &mut cache, &[]));
    let brief: Vec<Value> = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            json!([
                n["address"],
                n["kind"],
                n["parent"],
                n["present"],
                n["cycle"]
            ])
        })
        .collect();
    assert_eq!(
        brief,
        vec![
            json!(["t0", "root", null, true, false]),
            json!(["t2", "staff", "t0", true, false]),
            json!(["t3", "staff", "t2", true, false]),
            json!(["t5", "staff", null, true, true]),
            json!(["t6", "staff", "t5", true, false]),
            json!(["t9", "root", null, false, false]),
            json!(["t7", "staff", "t9", true, false]),
        ]
    );
    // 不在场的根：除地址以外的终端字段都是 null。
    assert_eq!(
        g["nodes"][5],
        json!({ "address": "t9", "kind": "root", "parent": null, "present": false, "cycle": false,
                    "name": null, "where": null, "agent": null, "state": null, "status": null,
                    "staff": null, "title": null, "model": null })
    );
    assert_eq!(g["nodes"][0]["agent"], "zsh");
}

#[test]
fn others_flags_agent_without_crew_label() {
    let crew = json!({ "terminals": [crew_term("t14m", "a", Some("t12j"), "working")] });
    let mut all = crew.clone();
    for t in [
        json!({ "address": "t12j", "agent": "pi", "state": "live", "where": "crew-rs / Leader" }),
        json!({ "address": "t20a", "parent": "t14m", "name": "dev-server", "agent": "zsh", "state": "live", "where": "crew-rs / 3" }),
        json!({ "address": "t21b", "parent": "t14m", "agent": "claude", "state": "live", "where": "crew-rs / 4" }),
        json!({ "address": "t22c", "parent": "t12j", "agent": "codex", "state": "live" }),
        // 已结束的、父不是节点的、远端的都不列。
        json!({ "address": "t23d", "parent": "t14m", "agent": "pi", "state": "finished" }),
        json!({ "address": "t24e", "parent": "t99", "agent": "pi", "state": "live" }),
        json!({ "address": "wsl/t1", "parent": "t14m", "agent": "pi", "state": "live" }),
    ] {
        all["terminals"].as_array_mut().unwrap().push(t);
    }
    let inst = instances::with_tree(crew, Some(&all));
    let g = graph(&inst, Some(&all), &mut LabelCache::new(), &[]);
    assert_eq!(
        g["others"],
        json!([
            { "address": "t20a", "parent": "t14m", "kind": "terminal", "name": "dev-server", "agent": "zsh", "state": "live", "where": "crew-rs / 3" },
            { "address": "t21b", "parent": "t14m", "kind": "agent_not_crew", "name": null, "agent": "claude", "state": "live", "where": "crew-rs / 4" },
            { "address": "t22c", "parent": "t12j", "kind": "agent_not_crew", "name": null, "agent": "codex", "state": "live", "where": null },
        ])
    );
    // 全量列表拿不到：others 未知。
    let g = graph(&inst, None, &mut LabelCache::new(), &[]);
    assert_eq!(g["others"], Value::Null);
}

#[test]
fn labels_cached_per_address() {
    let two = json!({ "terminals": [
            crew_term("t1", "a", None, "idle"),
            crew_term("t2", "b", None, "idle"),
        ] });
    let inst = instances::with_tree(two, None);
    let mut cache = LabelCache::new();
    let mut calls = Vec::new();
    // 第一次：t1 成功，t2 失败（不缓存）。
    cache.fill(&node_set(&inst), |a| {
        calls.push(a.to_owned());
        if a == "t1" {
            Ok(info(a, Some("x")))
        } else {
            Err(Error::external("down", "retry"))
        }
    });
    // 第二次：只重试 t2。
    cache.fill(&node_set(&inst), |a| {
        calls.push(a.to_owned());
        Ok(info(a, Some("y")))
    });
    assert_eq!(calls, ["t1", "t2", "t2"]);
    assert_eq!(
        cache.get("t1").and_then(|i| i.label("crew.staff")),
        Some("x")
    );
    assert_eq!(
        cache.get("t2").and_then(|i| i.label("crew.staff")),
        Some("y")
    );
    // t2 从 hc ls 里消失：graph 删掉它的缓存。
    let one = instances::with_tree(
        json!({ "terminals": [crew_term("t1", "a", None, "idle")] }),
        None,
    );
    graph(&one, None, &mut cache, &[]);
    assert_eq!(cache.len(), 1);
    assert!(cache.get("t2").is_none());
    // 根节点不问 hc get。
    let rooted = instances::with_tree(
        json!({ "terminals": [crew_term("t1", "a", Some("t0"), "idle")] }),
        None,
    );
    let mut asked = Vec::new();
    LabelCache::new().fill(&node_set(&rooted), |a| {
        asked.push(a.to_owned());
        Ok(info(a, None))
    });
    assert_eq!(asked, ["t1"]);
}

// ---- activity（PLAN §4.17） ----

const ID_A: &str = "01a20000-0000-4000-8000-00000000000a";
const ID_B: &str = "01a20000-0000-4000-8000-00000000000b";

fn ts(sec: u32) -> String {
    format!("2026-11-25T02:00:{sec:02}.000Z")
}

fn ms(sec: u32) -> i64 {
    chrono::DateTime::parse_from_rfc3339(&ts(sec))
        .unwrap()
        .timestamp_millis()
}

use crate::agent::transcript::pi::sample;

fn pi_header(cwd: &str) -> String {
    sample::header(&ts(0), cwd)
}

fn pi_bash(sec: u32, command: &str) -> String {
    sample::tool(&ts(sec), "bash", json!({ "command": command }))
}

fn pi_edit(sec: u32, path: &str) -> String {
    sample::tool(&ts(sec), "edit", json!({ "path": path }))
}

fn pi_recv(sec: u32, from: &str) -> String {
    sample::recv(&ts(sec), from)
}

/// 原地截断后重写（同一个 inode；测试造文件用，`flow` 本身从不写文件）。
fn put(path: &Path, text: &str) {
    use std::io::Write;
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

fn append(path: &Path, text: &str) {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

fn big() -> Limits {
    Limits {
        first_tail: MIB,
        per_file: MIB,
        per_request: 8 * MIB,
        jump: MIB,
        ..Limits::default()
    }
}

fn read(fs: &mut FileState, limits: &Limits) {
    let mut budget = limits.per_request;
    fs.read(AgentKind::Pi, limits, &mut budget).unwrap();
}

fn sends(fs: &FileState, to: &str) -> u64 {
    fs.sends.get(to).map_or(0, |s| s.0)
}

fn tools(fs: &FileState) -> Vec<(String, Option<String>, u64)> {
    fs.activity
        .iter()
        .filter_map(|i| match &i.kind {
            ItemKind::Tool { tool, hint } => Some((tool.clone(), hint.clone(), i.repeat)),
            _ => None,
        })
        .collect()
}

#[test]
fn first_read_tail_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    let mut text = pi_header("/p");
    for i in 0..20 {
        text += &pi_bash(i, &format!("hc send t{i} x"));
    }
    append(&path, &text);
    let line = pi_bash(30, "hc send t30 x");
    let limits = Limits {
        first_tail: line.len() as u64 * 3 + 5,
        ..big()
    };
    let mut fs = FileState::new(path);
    read(&mut fs, &limits);
    // 尾部 3 行多 5 字节：从其后的第一个换行起，只读到最后 3 行。
    assert_eq!(sends(&fs, "t16"), 0);
    assert_eq!(
        (sends(&fs, "t17"), sends(&fs, "t18"), sends(&fs, "t19")),
        (1, 1, 1)
    );
    let len = text.len() as u64;
    let last3: u64 = (17..20)
        .map(|i| pi_bash(i, &format!("hc send t{i} x")).len() as u64)
        .sum();
    assert_eq!(fs.read_bytes, last3);
    assert_eq!(fs.skipped_bytes, len - last3);
    assert_eq!(fs.offset, len);
    // 头部的版本照样读出来（尾部看不到第一行）。
    assert_eq!(fs.format.as_deref(), Some("pi session v3"));
    assert_eq!(fs.known_format, Some(true));
}

#[test]
fn incremental_read_from_offset() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    append(&path, &(pi_header("/p") + &pi_bash(1, "hc send t1 x")));
    let mut fs = FileState::new(path.clone());
    read(&mut fs, &big());
    let first = fs.offset;
    append(&path, &pi_bash(2, "hc send t1 y"));
    read(&mut fs, &big());
    assert_eq!(fs.sends["t1"], (2, ms(2)));
    assert_eq!(fs.read_bytes, fs.offset);
    assert!(fs.offset > first);
    // 没有新内容：不变。
    read(&mut fs, &big());
    assert_eq!(fs.sends["t1"], (2, ms(2)));
    // 一次追加超过 jump：跳到尾部，跳过的计入 skipped_bytes。
    let limits = Limits { jump: 300, ..big() };
    let before = fs.offset;
    let mut more = String::new();
    for i in 10..20 {
        more += &pi_bash(i, &format!("hc send t{i} x"));
    }
    append(&path, &more);
    read(&mut fs, &limits);
    assert_eq!(sends(&fs, "t10"), 0);
    assert_eq!(sends(&fs, "t19"), 1);
    assert_eq!(fs.skipped_bytes + fs.read_bytes, fs.offset);
    assert!(fs.skipped_bytes >= more.len() as u64 - 300 && fs.offset > before);
}

#[test]
fn partial_last_line_not_consumed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    let done = pi_header("/p") + &pi_bash(1, "hc send t1 x");
    let half = pi_bash(2, "hc send t2 x");
    let (head, tail) = half.split_at(half.len() / 2);
    append(&path, &(done.clone() + head));
    let mut fs = FileState::new(path.clone());
    read(&mut fs, &big());
    assert_eq!(fs.offset, done.len() as u64);
    assert_eq!(sends(&fs, "t2"), 0);
    assert_eq!(fs.check.as_ref().map(|c| c.bad_rows), Some(0));
    append(&path, tail);
    read(&mut fs, &big());
    assert_eq!(sends(&fs, "t2"), 1);
    assert_eq!(fs.offset, (done.len() + half.len()) as u64);
    // 一行比 per_file 还长：放弃这一行，后面的照读，不卡住。
    let limits = Limits {
        per_file: 300,
        ..big()
    };
    append(&path, &pi_bash(3, &format!("echo {}", "y".repeat(600))));
    append(&path, &pi_bash(4, "hc send t4 x"));
    for _ in 0..10 {
        read(&mut fs, &limits);
    }
    assert_eq!(sends(&fs, "t4"), 1);
}

#[test]
fn truncated_file_rereads_tail() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    append(
        &path,
        &(pi_header("/p") + &pi_bash(1, "hc send t1 x") + &pi_bash(2, "hc send t1 x")),
    );
    let mut fs = FileState::new(path.clone());
    read(&mut fs, &big());
    assert_eq!(sends(&fs, "t1"), 2);
    // 变短：当作新文件，计数从新内容重来。
    put(&path, &(pi_header("/p") + &pi_bash(3, "hc send t3 x")));
    read(&mut fs, &big());
    assert_eq!((sends(&fs, "t1"), sends(&fs, "t3")), (0, 1));
    // 被替换（新 inode）且不比原来短：同样重读。
    let tmp = dir.path().join("new.jsonl");
    put(
        &tmp,
        &(pi_header("/p") + &pi_bash(4, "hc send t4 x") + &pi_bash(5, "echo padding padding")),
    );
    std::fs::rename(&tmp, &path).unwrap();
    read(&mut fs, &big());
    assert_eq!((sends(&fs, "t3"), sends(&fs, "t4")), (0, 1));
}

#[test]
fn per_request_byte_cap() {
    let dir = tempfile::tempdir().unwrap();
    let mut text = pi_header("/p");
    for i in 0..10 {
        text += &pi_bash(i, &format!("hc send t{i} x"));
    }
    let a = dir.path().join("a.jsonl");
    let b = dir.path().join("b.jsonl");
    append(&a, &text);
    append(&b, &text);
    let limits = Limits {
        per_request: text.len() as u64 / 2,
        ..big()
    };
    let (mut fa, mut fb) = (FileState::new(a), FileState::new(b));
    let mut budget = limits.per_request;
    fa.read(AgentKind::Pi, &limits, &mut budget).unwrap();
    fb.read(AgentKind::Pi, &limits, &mut budget).unwrap();
    // 第一个文件用完了这次的预算：只读到一半，第二个文件这次一个字节都没读。
    assert_eq!(budget, 0);
    assert!(fa.offset > 0 && fa.offset < text.len() as u64);
    assert_eq!(fb.offset, 0);
    // 下次请求接着读，不丢不重。
    for _ in 0..4 {
        let mut budget = limits.per_request;
        fa.read(AgentKind::Pi, &limits, &mut budget).unwrap();
        fb.read(AgentKind::Pi, &limits, &mut budget).unwrap();
    }
    for i in 0..10 {
        assert_eq!(sends(&fa, &format!("t{i}")), 1);
        assert_eq!(sends(&fb, &format!("t{i}")), 1);
    }
    // 每个文件每次也有上限。
    let mut fc = FileState::new(dir.path().join("a.jsonl"));
    let per_file = Limits {
        per_file: 100,
        ..big()
    };
    let mut budget = per_file.per_request;
    fc.read(AgentKind::Pi, &per_file, &mut budget).unwrap();
    assert_eq!(budget, per_file.per_request - 100);
}

#[test]
fn repeat_folds_consecutive_same_tool() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    append(
        &path,
        &(pi_edit(1, "/p/a.md")
            + &pi_edit(2, "/q/a.md")
            + &pi_edit(3, "/p/a.md")
            + &pi_bash(4, "cargo test")
            + &pi_edit(5, "/p/a.md")
            + &pi_edit(6, "/p/b.md")),
    );
    let mut fs = FileState::new(path);
    read(&mut fs, &big());
    let some = |s: &str| Some(s.to_owned());
    assert_eq!(
        tools(&fs),
        [
            ("edit".to_owned(), some("a.md"), 3),
            ("bash".to_owned(), some("cargo test"), 1),
            ("edit".to_owned(), some("a.md"), 1),
            ("edit".to_owned(), some("b.md"), 1),
        ]
    );
    assert_eq!(fs.activity[0].ts_ms, ms(3));
    // 每节点上限：只留最新的。
    let limits = Limits {
        per_node: 2,
        ..big()
    };
    let mut capped = FileState::new(fs.path.clone());
    read(&mut capped, &limits);
    assert_eq!(tools(&capped).len(), 2);
    assert_eq!(tools(&capped)[1].1, some("b.md"));
}

#[test]
fn consecutive_sends_fold_into_repeat() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    append(
        &path,
        &(pi_bash(1, "hc send t2 a")
            + &pi_bash(2, "hc send --if idle t2 b")
            + &pi_bash(3, "hc send t2 c")
            + &pi_bash(4, "cargo test")),
    );
    // 每节点只留 2 条：含 hc send 的命令不再多记一条工具条目，三次发送只占一条。
    let limits = Limits {
        per_node: 2,
        ..big()
    };
    let mut fs = FileState::new(path);
    read(&mut fs, &limits);
    let rows: Vec<_> = fs
        .activity
        .iter()
        .map(|i| (i.kind.clone(), i.repeat, i.ts_ms))
        .collect();
    assert_eq!(
        rows,
        [
            (ItemKind::Send { to: "t2".into() }, 3, ms(3)),
            (
                ItemKind::Tool {
                    tool: "bash".into(),
                    hint: Some("cargo test".into())
                },
                1,
                ms(4)
            ),
        ]
    );
    assert_eq!(fs.sends["t2"], (3, ms(3)));
}

#[test]
fn format_changed_threshold() {
    let dir = tempfile::tempdir().unwrap();
    let broken = sample::tool(&ts(0), "bash", json!({ "cmd": "x" }));
    let run = |bad: usize, good: usize, header: &str| {
        let path = dir
            .path()
            .join(format!("{bad}-{good}-{}.jsonl", header.len()));
        let mut text = header.to_owned();
        text += &broken.repeat(bad);
        for i in 0..good {
            text += &pi_bash(1, &format!("echo {i}"));
        }
        append(&path, &text);
        let mut fs = FileState::new(path);
        read(&mut fs, &big());
        fs
    };
    let header = pi_header("/p");
    // 10 行缺字段，共 50 行（头一行 + 39 行正常）：正好 20%。
    let fs = run(10, 39, &header);
    let check = fs.check.clone().unwrap();
    assert!(check.changed);
    assert_eq!((check.bad_rows, check.rows), (10, 50));
    assert_eq!(check.missing, ["message.content[].arguments.command"]);
    assert!(!run(9, 0, &header).format_changed());
    assert!(!run(10, 40, &header).format_changed());
    // 非 JSON 的整行也算 bad_rows。
    let path = dir.path().join("garbage.jsonl");
    append(&path, &(header.clone() + &"not json\n".repeat(10)));
    let mut fs = FileState::new(path);
    read(&mut fs, &big());
    assert!(fs.format_changed());
    assert!(fs.check.unwrap().missing.is_empty());
    // 版本不认识，且有缺字段的行：哪怕只有一行。
    let v4 = header.replace("\"version\":3", "\"version\":4");
    let fs = run(1, 30, &v4);
    assert_eq!(fs.format.as_deref(), Some("pi session v4"));
    assert!(fs.format_changed());
    assert!(!run(0, 30, &v4).format_changed());
}

fn session_file(home: &Path, cwd_dir: &str, id: &str, text: &str) -> PathBuf {
    let dir = home.join(".pi/agent/sessions").join(cwd_dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("2026-11-25T02-00-00-000Z_{id}.jsonl"));
    put(&path, text);
    path
}

fn terminal_info(address: &str, labels: Value, cwd: &str, created_ms: i64) -> TerminalInfo {
    serde_json::from_value(json!({ "address": address, "labels": labels,
            "cwd": cwd, "created_ms": created_ms, "argv": ["pi"] }))
    .unwrap()
}

fn locate_in(home: &Path, all: &Value, info: &TerminalInfo) -> Location {
    let node = NodeRef {
        address: info.address.clone(),
        kind: NodeKind::Staff,
        parent: None,
        cycle: false,
        present: Some(true),
        terminal: Value::Null,
    };
    let mut labels = LabelCache::new();
    let input = ActivityInput {
        instances: &Value::Null,
        all: Some(all),
        labels: &mut labels,
        user_home: Some(home),
        now_ms: 0,
    };
    locate(AgentKind::Pi, &node, Some(info), &input, &Limits::default())
}

#[test]
fn guess_only_when_single_candidate() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let created = modified_ms(home).unwrap() - 60_000;
    let one = session_file(home, "--p--", ID_A, &pi_header("/p"));
    // 别的目录的会话不是候选。
    session_file(home, "--q--", ID_B, &pi_header("/q"));
    let live = |n: usize| {
        let t = json!({ "address": "t1", "agent": "pi", "state": "live", "cwd": "/p" });
        json!({ "terminals": vec![t; n] })
    };
    let info = terminal_info("t1", json!({ "crew": "1" }), "/p", created);
    assert_eq!(
        locate_in(home, &live(1), &info),
        Location::Found {
            file: one.clone(),
            matched: "guess",
            by: "cwd"
        }
    );
    // 同目录两个 pi 终端：不猜。
    assert!(
        matches!(locate_in(home, &live(2), &info), Location::None { hint, .. } if hint.contains("2 pi terminals"))
    );
    // 文件比终端早得多（mtime < created − 5 s）：不是候选。
    let later = terminal_info("t1", json!({ "crew": "1" }), "/p", created + 3_600_000);
    assert!(matches!(
        locate_in(home, &live(1), &later),
        Location::None { .. }
    ));
    // 同目录两个会话：不猜。
    session_file(home, "--p--", ID_B, &pi_header("/p"));
    assert!(
        matches!(locate_in(home, &live(1), &info), Location::None { hint, .. } if hint.contains("2 pi sessions"))
    );
    // 有 crew.session label 就按 ID 精确找。
    let labeled = terminal_info("t1", json!({ "crew.session": ID_A }), "/p", created);
    assert_eq!(
        locate_in(home, &live(2), &labeled),
        Location::Found {
            file: one,
            matched: "exact",
            by: "label"
        }
    );
}

#[test]
fn edge_counted_once_when_both_ends_read() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    // t1 给 t2 发了两次，t2 的会话里也看到两次收到：只算两次。
    session_file(
        home,
        "--p--",
        ID_A,
        &(pi_header("/p")
            + &pi_bash(1, "hc send t2 x")
            + &pi_bash(3, "hc send --if idle b-name y")),
    );
    let b = session_file(
        home,
        "--p--",
        ID_B,
        &(pi_header("/p") + &pi_recv(2, "t1") + &pi_recv(4, "t1 a-name")),
    );
    let crew = json!({ "terminals": [crew_term("t1", "a-name", None, "idle"), crew_term("t2", "b-name", None, "idle")] });
    let inst = instances::with_tree(crew, None);
    let mut labels = LabelCache::new();
    labels.fill_present(&node_set(&inst), |a| {
        let id = if a == "t1" { ID_A } else { ID_B };
        Ok(terminal_info(a, json!({ "crew.session": id }), "/p", 0))
    });
    let mut state = State::new();
    let run = |state: &mut State, labels: &mut LabelCache| {
        activity(
            state,
            ActivityInput {
                instances: &inst,
                all: None,
                labels,
                user_home: Some(home),
                now_ms: 1,
            },
        )
    };
    let out = run(&mut state, &mut labels);
    assert_eq!(
        out["edges"],
        json!([{ "from": "t1", "to": "t2", "count": 2, "last_ms": ms(3), "seen_by": "sender" }])
    );
    // 再请求一次不重复计数。
    let out = run(&mut state, &mut labels);
    assert_eq!(out["edges"][0]["count"], 2);
    // 发送方读不出（文件被删）：改用接收方的 recv。
    std::fs::remove_file(
        home.join(".pi/agent/sessions/--p--")
            .join(format!("2026-11-25T02-00-00-000Z_{ID_A}.jsonl")),
    )
    .unwrap();
    let out = run(&mut state, &mut labels);
    assert_eq!(
        out["edges"],
        json!([{ "from": "t1", "to": "t2", "count": 2, "last_ms": ms(4), "seen_by": "receiver" }])
    );
    assert_eq!(out["sessions"][0]["parse"]["status"], "not_located");
    assert_eq!(
        out["sessions"][1]["session"]["file"],
        b.display().to_string()
    );
}
