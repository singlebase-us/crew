mod common;

use common::{RunOutput, Sandbox, write_file};
use std::io::Write;
use std::path::PathBuf;
use std::process::Stdio;

const PROFILE: &str = "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n";

fn setup() -> Sandbox {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    sb
}

fn source(sb: &Sandbox, name: &str, content: &str) -> PathBuf {
    let path = sb.root().join(name);
    write_file(&path, content);
    path
}

fn key(sb: &Sandbox) -> String {
    crew::infra::project::project_key(sb.repo())
}

fn handoff_path(sb: &Sandbox) -> PathBuf {
    sb.crew_home()
        .join("staff")
        .join("fe-dev")
        .join("handoffs")
        .join(format!("{}.md", key(sb)))
}

#[test]
fn writes_key_file_with_header() {
    let sb = setup();
    let note = source(&sb, "note.md", "## 交接\n做完 A。\n");
    sb.run(&["handoff", "fe-dev", "--from", note.to_str().unwrap()])
        .assert_code(0);

    let path = handoff_path(&sb);
    assert!(path.is_file(), "{}", path.display());
    let text = std::fs::read_to_string(&path).unwrap();
    let first = text.lines().next().unwrap();
    assert!(first.starts_with("<!-- crew:project "), "{first}");
    assert!(first.contains(&sb.repo().display().to_string()), "{first}");
    assert!(text.contains("做完 A。"), "{text}");
}

#[test]
fn second_write_rotates_prev() {
    let sb = setup();
    let first = source(&sb, "first.md", "## 交接\n第一版。\n");
    let second = source(&sb, "second.md", "## 交接\n第二版。\n");
    sb.run(&["handoff", "fe-dev", "--from", first.to_str().unwrap()])
        .assert_code(0);
    let original = std::fs::read_to_string(handoff_path(&sb)).unwrap();

    sb.run(&["handoff", "fe-dev", "--from", second.to_str().unwrap()])
        .assert_code(0);
    let prev = sb
        .crew_home()
        .join("staff/fe-dev/handoffs")
        .join(format!("{}.prev.md", key(&sb)));
    assert_eq!(std::fs::read_to_string(prev).unwrap(), original);
    assert!(
        std::fs::read_to_string(handoff_path(&sb))
            .unwrap()
            .contains("第二版")
    );
}

#[test]
fn none_clears() {
    let sb = setup();
    let old = source(&sb, "old.md", "## 交接\n旧的。\n");
    let clear = source(&sb, "clear.md", "## 交接\n- 无\n");
    sb.run(&["handoff", "fe-dev", "--from", old.to_str().unwrap()])
        .assert_code(0);
    sb.run(&["handoff", "fe-dev", "--from", clear.to_str().unwrap()])
        .assert_code(0);

    assert!(!handoff_path(&sb).exists());
    let prev = sb
        .crew_home()
        .join("staff/fe-dev/handoffs")
        .join(format!("{}.prev.md", key(&sb)));
    assert!(prev.is_file());
}

#[test]
fn over_8000_refused() {
    let sb = setup();
    let body = "字".repeat(8001);
    let note = source(&sb, "long.md", &body);
    sb.run(&["handoff", "fe-dev", "--from", note.to_str().unwrap()])
        .assert_refused_with_hint();
    assert!(!handoff_path(&sb).exists());
}

#[test]
fn credential_refused() {
    let secret = "sk-FAKEhandoffsecret00001";
    let sb = setup();
    let note = source(&sb, "secret.md", &format!("## 交接\napi_key: {secret}\n"));
    let out = sb.run(&["handoff", "fe-dev", "--from", note.to_str().unwrap()]);
    out.assert_refused_with_hint();
    assert!(!out.stderr.contains(secret), "{}", out.stderr);
    assert!(!handoff_path(&sb).exists());
}

#[test]
fn stdin_dash() {
    let sb = setup();
    let mut child = sb
        .command()
        .args(["handoff", "fe-dev", "--from", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all("## 交接\n从 stdin 来。\n".as_bytes())
        .unwrap();
    let out = RunOutput::from(child.wait_with_output().unwrap());
    out.assert_code(0);
    assert!(
        std::fs::read_to_string(handoff_path(&sb))
            .unwrap()
            .contains("从 stdin 来")
    );
}

#[test]
fn worktree_same_key() {
    let sb = setup();
    sb.commit_all("init");
    let worktree = sb.add_worktree("feat");
    let note = source(&sb, "wt.md", "## 交接\nworktree 的交接。\n");

    sb.run(&[
        "handoff",
        "fe-dev",
        "--from",
        note.to_str().unwrap(),
        "--cwd",
        worktree.to_str().unwrap(),
    ])
    .assert_code(0);

    assert!(handoff_path(&sb).is_file());
    assert!(
        std::fs::read_to_string(handoff_path(&sb))
            .unwrap()
            .contains("worktree 的交接")
    );
}

#[test]
fn headings_without_handoff_section_refused() {
    let sb = setup();
    let note = source(&sb, "report.md", "# 报告\n\n## 结论\n好\n");
    let out = sb.run(&["handoff", "fe-dev", "--from", note.to_str().unwrap()]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("no handoff section"), "{}", out.stderr);
    assert!(!handoff_path(&sb).exists());
}

#[test]
fn json_shape() {
    let sb = setup();
    let note = source(&sb, "note.md", "## 交接\n做完 A。\n");
    let out = sb.run(&[
        "handoff",
        "fe-dev",
        "--from",
        note.to_str().unwrap(),
        "--json",
    ]);
    out.assert_code(0);
    let row = out.json();
    assert_eq!(row["project"], key(&sb));
    assert_eq!(row["path"], handoff_path(&sb).display().to_string());
    assert_eq!(row["prev"], serde_json::Value::Null);
    assert_eq!(row["written"], true);
    assert_eq!(row["cleared"], false);
    assert_eq!(row["rotated"], false);
    assert_eq!(row["chars"], 5);
}
