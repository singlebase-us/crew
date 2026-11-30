mod common;

use common::Sandbox;

const GLOBAL: &str = r#"
name = "glob"
title = "全局员工"
agent = "pi"
scope = "global"
"#;

const MEMORY: &str = r#"
[[entry]]
id = "0001"
text = "第一条记忆"
created = 2026-11-20

[[entry]]
id = "0002"
text = "第二条记忆"
created = 2026-11-20
"#;

#[test]
fn lists_only_available_in_cwd() {
    let sb = Sandbox::new();
    sb.add_staff("glob", GLOBAL);
    sb.add_staff(
        "other",
        "name = \"other\"\ntitle = \"别的项目\"\nagent = \"pi\"\nscope = \"project\"\nprojects = [\"/tmp/elsewhere\"]\n",
    );

    let out = sb.run(&["staff"]);
    out.assert_code(0);
    assert!(out.stdout.contains("glob"), "{}", out.stdout);
    assert!(!out.stdout.contains("other"), "{}", out.stdout);
}

#[test]
fn list_aligns_rows_with_mixed_width_titles() {
    let sb = Sandbox::new();
    sb.add_staff(
        "be-dev",
        "name = \"be-dev\"\ntitle = \"后端\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.add_staff(
        "scout",
        "name = \"scout\"\ntitle = \"情报侦察兵\"\nagent = \"claude\"\nscope = \"global\"\n",
    );

    let out = sb.run(&["staff"]);
    out.assert_code(0);
    // 中文头衔占两列，英文列不能被它挤歪；末列不补空格。
    assert_eq!(
        out.stdout,
        "be-dev  后端        pi      global  0\n\
         scout   情报侦察兵  claude  global  0\n"
    );
}

#[test]
fn json_shape() {
    let sb = Sandbox::new();
    sb.add_staff("glob", GLOBAL);
    sb.write_crew_file("staff/glob/memory.toml", MEMORY);

    let out = sb.run(&["staff", "--json"]);
    out.assert_code(0);
    let rows = out.json();
    let rows = rows.as_array().expect("staff --json 应输出数组");
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row["name"], "glob");
    assert_eq!(row["title"], "全局员工");
    assert_eq!(row["agent"], "pi");
    assert_eq!(row["scope"], "global");
    assert_eq!(row["memory_entries"], 2);
}

#[test]
fn unknown_name_exits_1_with_hint() {
    let sb = Sandbox::new();
    sb.add_staff("glob", GLOBAL);
    sb.run(&["staff", "ghost"]).assert_refused_with_hint();
}

#[test]
fn lists_project_staff_in_worktree_by_main_repo_path() {
    let sb = Sandbox::new();
    sb.add_staff(
        "be-dev",
        &format!(
            "name = \"be-dev\"\ntitle = \"后端\"\nagent = \"pi\"\nscope = \"project\"\nprojects = [{}]\n",
            common::toml_str(sb.repo().display())
        ),
    );
    sb.commit_all("init");
    let worktree = sb.add_worktree("feat");

    let out = sb.run_in(&worktree, &["staff", "--json"]);
    out.assert_code(0);
    let rows = out.json();
    let rows = rows.as_array().expect("staff --json 应输出数组");
    assert!(
        rows.iter().any(|row| row["name"] == "be-dev"),
        "{}",
        out.stdout
    );
}

#[test]
fn detail_reports_memory() {
    let sb = Sandbox::new();
    sb.add_staff("glob", GLOBAL);
    sb.write_crew_file("staff/glob/memory.toml", MEMORY);

    let out = sb.run(&["staff", "glob", "--json"]);
    out.assert_code(0);
    let detail = out.json();
    assert_eq!(detail["name"], "glob");
    assert_eq!(detail["memory_entries"], 2);
    assert_eq!(detail["memory_chars"], 10);
    assert_eq!(detail["effort"], serde_json::Value::Null);
    // 键集合固定（DESIGN 第 23 条删了两个键）。
    let mut keys: Vec<&str> = detail
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "agent",
            "args",
            "effort",
            "mcp",
            "memory_chars",
            "memory_entries",
            "model",
            "name",
            "projects",
            "reviews_to",
            "role",
            "scope",
            "skills",
            "title"
        ]
    );

    let human = sb.run(&["staff", "glob"]);
    human.assert_code(0);
    assert!(
        human.stdout.contains("memory: 2 entries / 10 characters"),
        "{}",
        human.stdout
    );
    assert_eq!(detail["scope"], "global");
}

#[test]
fn detail_json_includes_mcp() {
    let sb = Sandbox::new();
    sb.add_staff("glob", GLOBAL);
    let out = sb.run(&["staff", "glob", "--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["mcp"], serde_json::json!([]));

    // 引用名按 profile.toml 的原顺序原样输出（定义是否存在由 lint 管，这里不解析）。
    sb.add_staff(
        "ops",
        "name = \"ops\"\ntitle = \"运维\"\nagent = \"pi\"\nscope = \"global\"\nmcp = [\"jira\", \"kanzo\"]\n",
    );
    let out = sb.run(&["staff", "ops", "--json"]);
    out.assert_code(0);
    let detail = out.json();
    assert_eq!(detail["mcp"], serde_json::json!(["jira", "kanzo"]));
    // 列表不含 mcp。
    let list = sb.run(&["staff", "--json"]).json();
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .all(|row| row.get("mcp").is_none()),
        "{list}"
    );
}
