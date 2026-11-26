//! `crew mem` 的集成测试：参数、退出码、stdout/stderr、`--json` 结构与文件副作用。

mod common;

use common::{RunOutput, Sandbox};

const FE_DEV: &str = "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n";

fn sandbox() -> Sandbox {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", FE_DEV);
    sb
}

fn memory_toml(sb: &Sandbox) -> String {
    std::fs::read_to_string(sb.crew_home().join("staff/fe-dev/memory.toml")).unwrap_or_default()
}

fn memory_log(sb: &Sandbox) -> String {
    std::fs::read_to_string(sb.crew_home().join("staff/fe-dev/memory.log")).unwrap_or_default()
}

/// 写操作的 stdout 只有一行 op id：`YYYYMMDD-HHMMSS-xxxx`。
fn op_id(out: &RunOutput) -> String {
    out.assert_code(0);
    let op = out.stdout.trim_end_matches('\n');
    let b = op.as_bytes();
    assert!(
        op.len() == 20
            && !op.contains('\n')
            && b[8] == b'-'
            && b[15] == b'-'
            && b[..8].iter().chain(&b[9..15]).all(u8::is_ascii_digit)
            && b[16..]
                .iter()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c)),
        "stdout 应只有 op id：{:?}",
        out.stdout
    );
    op.to_owned()
}

/// `list --all --json` 里唯一一条的 id。
fn only_id(sb: &Sandbox) -> String {
    let rows = sb.run(&["mem", "fe-dev", "list", "--all", "--json"]).json();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    rows[0]["id"].as_str().unwrap().to_owned()
}

#[test]
fn add_list_roundtrip() {
    let sb = sandbox();
    let out = sb.run(&[
        "mem",
        "fe-dev",
        "add",
        "脚本里用 command ls",
        "--source",
        "fe-dev, repo, 2026-11-22",
    ]);
    let op = op_id(&out);
    assert!(out.stderr.contains(&op), "{}", out.stderr);

    let id = only_id(&sb);
    let out = sb.run(&["mem", "fe-dev", "list"]);
    out.assert_code(0);
    assert_eq!(out.stdout, format!("{id}\t脚本里用 command ls\n"));

    let out = sb.run(&["mem", "fe-dev", "list", "--json"]);
    out.assert_code(0);
    let rows = out.json();
    let row = &rows.as_array().unwrap()[0];
    let mut keys: Vec<&str> = row
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "created", "id", "injected", "pinned", "project", "source", "text", "until"
        ]
    );
    assert_eq!(row["text"], "脚本里用 command ls");
    assert_eq!(row["source"], "fe-dev, repo, 2026-11-22");
    assert_eq!(row["project"], serde_json::Value::Null);
    assert_eq!(row["injected"], true);
    assert_eq!(row["pinned"], false);

    let toml = memory_toml(&sb);
    assert!(toml.contains("text = \"脚本里用 command ls\""), "{toml}");
    assert_eq!(memory_log(&sb).lines().count(), 1);
}

#[test]
fn list_filters_by_project_and_expiry() {
    let sb = sandbox();
    let repo = sb.repo().display().to_string();
    let repo_toml = common::toml_str(&repo);
    let elsewhere = common::toml_str(common::ELSEWHERE);
    sb.write_crew_file(
        "staff/fe-dev/memory.toml",
        &format!(
            "[[entry]]\nid = \"0001\"\ntext = \"所有项目\"\ncreated = 2026-11-20\n\n\
             [[entry]]\nid = \"0002\"\ntext = \"本仓库\"\nproject = {repo_toml}\ncreated = 2026-11-20\n\n\
             [[entry]]\nid = \"0003\"\ntext = \"别的项目\"\nproject = {elsewhere}\ncreated = 2026-11-20\n\n\
             [[entry]]\nid = \"0004\"\ntext = \"已过期\"\ncreated = 2026-11-20\nuntil = 2000-01-01\n"
        ),
    );

    let out = sb.run(&["mem", "fe-dev", "list"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        format!("0001\t所有项目\n0002\t本仓库\t(project {repo})\n")
    );

    // worktree 里，写主仓库路径的条目照样注入（Q1）。
    sb.commit_all("init");
    let wt = sb.add_worktree("feat");
    let out = sb.run_in(&wt, &["mem", "fe-dev", "list", "--json"]);
    out.assert_code(0);
    let ids: Vec<String> = out
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, ["0001", "0002"]);

    let out = sb.run(&["mem", "fe-dev", "list", "--all", "--json"]);
    out.assert_code(0);
    let flags: Vec<(String, bool)> = out
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["id"].as_str().unwrap().to_owned(),
                r["injected"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        flags,
        [
            ("0001".to_owned(), true),
            ("0002".to_owned(), true),
            ("0003".to_owned(), false),
            ("0004".to_owned(), false),
        ]
    );
}

#[test]
fn update_unknown_id_exit1() {
    let sb = sandbox();
    let out = sb.run(&["mem", "fe-dev", "update", "ffff", "新内容"]);
    out.assert_refused_with_hint();
    assert_eq!(out.stdout, "");
    assert!(out.stderr.contains("ffff"), "{}", out.stderr);
    assert!(out.stderr.contains("list --all"), "{}", out.stderr);
    assert_eq!(memory_log(&sb), "");
}

#[test]
fn undo_last() {
    let sb = sandbox();
    op_id(&sb.run(&["mem", "fe-dev", "add", "原文"]));
    let id = only_id(&sb);
    let update_op = op_id(&sb.run(&["mem", "fe-dev", "update", &id, "改过"]));

    let undo_op = op_id(&sb.run(&["mem", "fe-dev", "undo"]));
    assert_ne!(undo_op, update_op);
    let out = sb.run(&["mem", "fe-dev", "list"]);
    assert_eq!(out.stdout, format!("{id}\t原文\n"));

    // 连续 undo 往回退：撤销 add。
    op_id(&sb.run(&["mem", "fe-dev", "undo"]));
    assert_eq!(sb.run(&["mem", "fe-dev", "list", "--all"]).stdout, "");

    let out = sb.run(&["mem", "fe-dev", "undo"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("crew mem fe-dev log"), "{}", out.stderr);

    // 显式 undo 最后那条 undo（撤销 add 的那条），条目回来。
    let log = sb.run(&["mem", "fe-dev", "log", "--json"]).json();
    let last_undo = log.as_array().unwrap().last().unwrap()["op"]
        .as_str()
        .unwrap()
        .to_owned();
    op_id(&sb.run(&["mem", "fe-dev", "undo", &last_undo]));
    assert_eq!(
        sb.run(&["mem", "fe-dev", "list"]).stdout,
        format!("{id}\t原文\n")
    );
    assert_eq!(memory_log(&sb).lines().count(), 5);
}

#[test]
fn log_json_shape() {
    let sb = sandbox();
    let add_op = op_id(&sb.run(&["mem", "fe-dev", "add", "原文"]));
    let id = only_id(&sb);
    let update_op = op_id(&sb.run(&["mem", "fe-dev", "update", &id, "改过"]));
    let undo_op = op_id(&sb.run(&["mem", "fe-dev", "undo"]));

    let out = sb.run(&["mem", "fe-dev", "log", "--json"]);
    out.assert_code(0);
    let rows = out.json();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 3);
    for row in rows {
        let mut keys: Vec<&str> = row
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "action", "after", "before", "by", "id", "op", "ts", "undo_of", "undone"
            ]
        );
        assert_eq!(row["by"], "human");
        assert_eq!(row["id"], id.as_str());
    }
    let ops: Vec<&str> = rows.iter().map(|r| r["op"].as_str().unwrap()).collect();
    assert_eq!(ops, [add_op.as_str(), update_op.as_str(), undo_op.as_str()]);
    let actions: Vec<&str> = rows.iter().map(|r| r["action"].as_str().unwrap()).collect();
    assert_eq!(actions, ["add", "update", "undo"]);
    let undone: Vec<bool> = rows
        .iter()
        .map(|r| r["undone"].as_bool().unwrap())
        .collect();
    assert_eq!(undone, [false, true, false]);
    assert_eq!(rows[0]["before"], serde_json::Value::Null);
    assert_eq!(rows[1]["after"]["text"], "改过");
    assert_eq!(rows[2]["undo_of"], update_op.as_str());
    assert_eq!(rows[2]["after"]["text"], "原文");

    let out = sb.run(&["mem", "fe-dev", "log", "--json", "-n", "1"]);
    let rows = out.json();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["op"], undo_op.as_str());

    let out = sb.run(&["mem", "fe-dev", "log"]);
    out.assert_code(0);
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], format!("{add_op}\tadd\t{id}\thuman\t原文"));
    assert_eq!(
        lines[1],
        format!("{update_op}\tupdate\t{id}\thuman\t改过\t(undone)")
    );
    assert_eq!(
        lines[2],
        format!("{undo_op}\tundo\t{id}\thuman\t原文\t(undo of {update_op})")
    );
}

#[test]
fn member_mode_cannot_touch_pinned() {
    let mut sb = sandbox();
    op_id(&sb.run(&["mem", "fe-dev", "add", "只有人能改", "--pinned"]));
    let id = only_id(&sb);
    let toml = memory_toml(&sb);
    let log = memory_log(&sb);

    sb.set_env("CREW_STAFF", "fe-dev");
    for args in [
        vec!["mem", "fe-dev", "update", &id, "员工改"],
        vec!["mem", "fe-dev", "retire", &id],
        vec!["mem", "fe-dev", "undo"],
        vec!["mem", "fe-dev", "add", "员工加 pinned", "--pinned"],
    ] {
        let out = sb.run(&args);
        out.assert_refused_with_hint();
        assert!(out.stderr.contains("pinned"), "{args:?}: {}", out.stderr);
        assert_eq!(out.stdout, "");
    }
    assert_eq!(memory_toml(&sb), toml);
    assert_eq!(memory_log(&sb), log);

    // 员工照常写自己的普通条目，日志记员工名。
    op_id(&sb.run(&["mem", "fe-dev", "add", "员工自己的"]));
    let rows = sb.run(&["mem", "fe-dev", "log", "--json"]).json();
    assert_eq!(rows.as_array().unwrap().last().unwrap()["by"], "fe-dev");
}

#[test]
fn member_mode_cannot_write_other_staff() {
    let mut sb = sandbox();
    sb.add_staff(
        "be-dev",
        "name = \"be-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.set_env("CREW_STAFF", "be-dev");

    let out = sb.run(&["mem", "fe-dev", "add", "替别人记"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("be-dev") && out.stderr.contains("fe-dev"),
        "{}",
        out.stderr
    );
    assert_eq!(memory_toml(&sb), "");
    assert_eq!(memory_log(&sb), "");

    // 写自己的可以。
    op_id(&sb.run(&["mem", "be-dev", "add", "自己的"]));
}

#[test]
fn unknown_staff_exits_1_with_hint() {
    let sb = sandbox();
    let out = sb.run(&["mem", "ghost", "list"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("crew staff"), "{}", out.stderr);
    assert!(!sb.crew_home().join("staff/ghost").exists());
}

#[test]
fn bad_until_is_usage_error() {
    let sb = sandbox();
    let out = sb.run(&["mem", "fe-dev", "add", "x", "--until", "2026-13-01"]);
    out.assert_code(2);
    assert_eq!(memory_log(&sb), "");
}

#[test]
fn relative_project_resolves_to_main_repo_root() {
    let sb = sandbox();
    std::fs::create_dir_all(sb.repo().join("sub")).unwrap();
    op_id(&sb.run_in(
        &sb.repo().join("sub"),
        &["mem", "fe-dev", "add", "子目录专用", "--project", "."],
    ));
    let rows = sb.run(&["mem", "fe-dev", "list", "--all", "--json"]).json();
    let project = rows[0]["project"].as_str().unwrap().to_owned();
    // 读取侧的项目根是主仓库根（Q1），写入侧也要落到同一个路径。
    assert_eq!(std::path::Path::new(&project), common::canonical(sb.repo()));
}

#[test]
fn worktree_project_write_lands_on_main_root() {
    let sb = sandbox();
    sb.commit_all("init");
    let wt = sb.add_worktree("feat");
    let main = common::canonical(sb.repo());

    // 相对路径（.）和 worktree 的绝对路径都归一到主仓库根。
    op_id(&sb.run_in(
        &wt,
        &["mem", "fe-dev", "add", "worktree 里写的", "--project", "."],
    ));
    let wt_text = wt.display().to_string();
    op_id(&sb.run_in(
        &wt,
        &[
            "mem",
            "fe-dev",
            "add",
            "worktree 绝对路径",
            "--project",
            &wt_text,
        ],
    ));

    let rows = sb.run(&["mem", "fe-dev", "list", "--all", "--json"]).json();
    for row in rows.as_array().unwrap() {
        assert_eq!(
            std::path::Path::new(row["project"].as_str().unwrap()),
            main,
            "{row}"
        );
    }

    // 主仓库和 worktree 里都能读到（worktree 删掉也一样，因为记的是主仓库根）。
    for (dir, run) in [
        ("main repo", sb.run(&["mem", "fe-dev", "list", "--json"])),
        (
            "worktree",
            sb.run_in(&wt, &["mem", "fe-dev", "list", "--json"]),
        ),
    ] {
        run.assert_code(0);
        let rows = run.json();
        let texts: Vec<&str> = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["text"].as_str().unwrap())
            .collect();
        assert_eq!(texts.len(), 2, "{dir}: {rows}");
        for text in ["worktree 里写的", "worktree 绝对路径"] {
            assert!(texts.contains(&text), "{dir}: {rows}");
        }
    }
}

#[test]
fn credential_refused_without_echo() {
    let sb = sandbox();
    let out = sb.run(&["mem", "fe-dev", "add", "key=sk-FAKE0000000000000000"]);
    out.assert_refused_with_hint();
    assert!(!out.stderr.contains("sk-FAKE"), "{}", out.stderr);
    assert_eq!(memory_log(&sb), "");
}

/// 三行文本都不同的条目，用于检索测试。
fn seed_search(sb: &Sandbox) {
    sb.write_crew_file(
        "staff/fe-dev/memory.toml",
        "[[entry]]\nid = \"0001\"\ntext = \"zsh 的 ls 别名成 lsd\"\ncreated = 2026-11-20\n\n\
         [[entry]]\nid = \"0002\"\ntext = \"Rust 用 cargo fmt\"\ncreated = 2026-11-20\n\n\
         [[entry]]\nid = \"0003\"\ntext = \"Zsh 的 prompt 配置\"\ncreated = 2026-11-20\n",
    );
}

#[test]
fn search_matches_substring_case_insensitively() {
    let sb = sandbox();
    seed_search(&sb);

    let out = sb.run(&["mem", "fe-dev", "search", "zsh"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        "0001\tzsh 的 ls 别名成 lsd\n0003\tZsh 的 prompt 配置\n"
    );
    assert_eq!(out.stderr, "");

    // 子串也算命中。
    let out = sb.run(&["mem", "fe-dev", "search", "CARGO"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "0002\tRust 用 cargo fmt\n");
}

#[test]
fn search_requires_every_word() {
    let sb = sandbox();
    seed_search(&sb);

    let out = sb.run(&["mem", "fe-dev", "search", "zsh", "prompt"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "0003\tZsh 的 prompt 配置\n");

    let out = sb.run(&["mem", "fe-dev", "search", "zsh", "cargo"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "", "多个词是 AND");
    let out = sb.run(&["mem", "fe-dev", "search", "zsh", "cargo", "--json"]);
    out.assert_code(0);
    assert_eq!(out.json(), serde_json::json!([]));
}

#[test]
fn search_json_shape() {
    let sb = sandbox();
    seed_search(&sb);

    let out = sb.run(&["mem", "fe-dev", "search", "zsh", "--json"]);
    out.assert_code(0);
    let rows = out.json();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let mut keys: Vec<&str> = rows[0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "created", "id", "pinned", "project", "source", "status", "text", "until"
        ]
    );
    assert_eq!(rows[0]["id"], "0001");
    assert_eq!(rows[0]["status"], "active");
    assert_eq!(rows[0]["created"], "2026-11-20");
}

#[test]
fn search_all_adds_retired_and_undone_entries() {
    let sb = sandbox();
    op_id(&sb.run(&["mem", "fe-dev", "add", "zsh 的 ls 别名成 lsd"]));
    op_id(&sb.run(&["mem", "fe-dev", "add", "临时记的一条"]));
    let add_old = op_id(&sb.run(&["mem", "fe-dev", "add", "zsh 别名的旧写法"]));

    let rows = sb.run(&["mem", "fe-dev", "list", "--all", "--json"]).json();
    let ids: Vec<String> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids.len(), 3, "{rows}");
    op_id(&sb.run(&["mem", "fe-dev", "retire", &ids[1]]));
    op_id(&sb.run(&["mem", "fe-dev", "undo", &add_old]));

    // 默认只搜还在文件里的条目。
    let out = sb.run(&["mem", "fe-dev", "search", "zsh"]);
    out.assert_code(0);
    assert_eq!(out.stdout, format!("{}\tzsh 的 ls 别名成 lsd\n", ids[0]));

    let out = sb.run(&["mem", "fe-dev", "search", "zsh", "--all"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        format!(
            "{}\tzsh 的 ls 别名成 lsd\n{}\tzsh 别名的旧写法\t(undone)\n",
            ids[0], ids[2]
        )
    );

    let out = sb.run(&["mem", "fe-dev", "search", "临时"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "");

    let out = sb.run(&["mem", "fe-dev", "search", "临时", "--all"]);
    out.assert_code(0);
    assert_eq!(out.stdout, format!("{}\t临时记的一条\t(retired)\n", ids[1]));

    let out = sb.run(&["mem", "fe-dev", "search", "临时", "--all", "--json"]);
    out.assert_code(0);
    let rows = out.json();
    assert_eq!(rows[0]["status"], "retired");
    assert_eq!(rows[0]["text"], "临时记的一条");
}

#[test]
fn search_only_reads() {
    let sb = sandbox();
    seed_search(&sb);
    let before = (memory_toml(&sb), memory_log(&sb));

    sb.run(&["mem", "fe-dev", "search", "zsh", "--all"])
        .assert_code(0);

    assert_eq!((memory_toml(&sb), memory_log(&sb)), before);
}

#[test]
fn search_unknown_staff_exits_1_with_hint() {
    let sb = sandbox();
    let out = sb.run(&["mem", "ghost", "search", "x"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("crew staff"), "{}", out.stderr);
    assert!(out.stdout.is_empty(), "{}", out.stdout);
}

#[test]
fn search_needs_a_word() {
    let sb = sandbox();
    let out = sb.run(&["mem", "fe-dev", "search"]);
    out.assert_code(2);

    let out = sb.run(&["mem", "fe-dev", "search", ""]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("empty"), "{}", out.stderr);
}
