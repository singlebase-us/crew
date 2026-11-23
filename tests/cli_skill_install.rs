//! `crew skills status|install|uninstall` 的集成测试（DESIGN 第 18 条、PLAN §4.13）。
//!
//! 与 `tests/cli_skills.rs`（DESIGN 第 11 条：员工固定 skill 只读一次）分开，免得以后改一边误伤
//! 另一边。所有用例都在 `Sandbox` 的临时 `HOME` / `USERPROFILE` 下跑，绝不碰真实的
//! `~/.agents`、`~/.claude`、`~/.codex`、`~/.pi`。
//!
//! 沙箱默认把调用方的 PATH 传进来，开发机上真的装着 pi 时会让「检测到哪些 agent」变得不确定，
//! 所以每个用例都先把 PATH 指向一个空目录；要测检测逻辑时再显式建配置目录。

mod common;

use common::{RunOutput, Sandbox, write_file};
use crew::bundled::{self, BundledSkill};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// 唯一自带 skill 的编译期内容。仓库目录在原生 Windows 上不存在（测试二进制经 WSL interop
/// 拷贝过去运行），所以断言装进去的字节用这里的常量；它和 `skills/teamup/` 的一致性由
/// `bundled::tests::teamup_files_match_repo_dir`（`#[cfg(unix)]`）保证。
fn teamup() -> &'static BundledSkill {
    &bundled::SKILLS[0]
}

/// 隔离的沙箱：PATH 指向空目录，没有 `CREW_PI` 等覆盖变量，也还没有任何 agent 配置目录。
fn sandbox() -> Sandbox {
    let mut sb = Sandbox::new();
    let empty = sb.root().join("empty-path");
    std::fs::create_dir_all(&empty).expect("建空 PATH 目录");
    sb.set_env("PATH", &empty);
    sb
}

fn install(sb: &Sandbox, agents: &[&str]) -> RunOutput {
    let mut args = vec!["skills", "install", "--json"];
    for agent in agents {
        args.push("--agent");
        args.push(agent);
    }
    sb.run(&args)
}

fn uninstall(sb: &Sandbox) -> RunOutput {
    sb.run(&["skills", "uninstall"])
}

fn status_json(sb: &Sandbox) -> Value {
    let out = sb.run(&["skills", "status", "--json"]);
    out.assert_code(0);
    out.json()
}

fn skills_dir(sb: &Sandbox, dir: &str) -> PathBuf {
    sb.home().join(dir)
}

fn teamup_dir(sb: &Sandbox, dir: &str) -> PathBuf {
    skills_dir(sb, dir).join(teamup().name)
}

fn marker_json(dir: &Path) -> Value {
    let text = std::fs::read_to_string(dir.join(".crew-skill.json")).expect("读标记文件");
    serde_json::from_str(&text).expect("标记文件是 JSON")
}

/// 写一个 schema 1 标记；`hash` 由调用方给出，配合目录里的旧内容构造 `outdated` / `newer`。
fn write_marker(dir: &Path, version: &str, hash: &str, files: &[&str]) {
    write_file(
        &dir.join(".crew-skill.json"),
        &serde_json::to_string_pretty(&json!({
            "schema": 1,
            "name": teamup().name,
            "version": version,
            "hash": hash,
            "files": files,
            "crew_version": "0.0.1",
            "installed_at": "2026-11-24T10:00:00+08:00",
        }))
        .expect("序列化标记"),
    );
}

#[derive(Debug, PartialEq, Eq)]
enum Entry {
    Dir,
    File(Vec<u8>),
    Link(PathBuf),
}

/// 目录树快照：相对路径、文件字节、软链目标。用来断言「一个字节都没动」。
fn snapshot(root: &Path) -> Vec<(String, Entry)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Entry)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("读目录")
            .map(|e| e.expect("目录项"))
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .expect("在根目录下")
                .to_string_lossy()
                .replace('\\', "/");
            let meta = std::fs::symlink_metadata(&path).expect("读元数据");
            if meta.file_type().is_symlink() {
                out.push((rel, Entry::Link(std::fs::read_link(&path).expect("读软链"))));
            } else if meta.is_dir() {
                out.push((rel, Entry::Dir));
                walk(root, &path, out);
            } else {
                out.push((rel, Entry::File(std::fs::read(&path).expect("读文件"))));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("对象")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

fn host_os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macos",
        "windows" => "windows",
        _ => "linux",
    }
}

#[test]
fn install_writes_files_and_marker() {
    let sb = sandbox();
    install(&sb, &["claude"]).assert_code(0);

    let dir = teamup_dir(&sb, ".claude/skills");
    let skill = teamup();
    for file in skill.files {
        let got = std::fs::read(dir.join(file.path)).expect("读装好的文件");
        assert_eq!(got, file.bytes, "{} 的字节要和编进二进制的一致", file.path);
    }

    let marker = marker_json(&dir);
    assert_eq!(marker["schema"], 1);
    assert_eq!(marker["name"], skill.name);
    assert_eq!(marker["version"], skill.version().unwrap());
    assert_eq!(marker["hash"], skill.hash());
    let files: Vec<&str> = skill.files.iter().map(|f| f.path).collect();
    assert_eq!(marker["files"], json!(files));
    assert_eq!(marker["crew_version"], env!("CARGO_PKG_VERSION"));
    chrono::DateTime::parse_from_rfc3339(
        marker["installed_at"]
            .as_str()
            .expect("installed_at 是字符串"),
    )
    .expect("installed_at 是 RFC 3339");

    // 目录里只有自带文件和标记，没有别的东西。
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("读安装目录")
        .map(|e| {
            e.expect("目录项")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    let mut expected = files;
    expected.push(".crew-skill.json");
    expected.sort_unstable();
    assert_eq!(names, expected);
}

#[test]
fn install_leaves_no_temp_dirs() {
    let sb = sandbox();
    install(&sb, &["pi"]).assert_code(0);

    let names: Vec<String> = std::fs::read_dir(skills_dir(&sb, ".agents/skills"))
        .expect("读安装目录")
        .map(|e| {
            e.expect("目录项")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(names, ["teamup"]);
}

#[test]
fn install_does_not_create_crew_home() {
    let mut sb = sandbox();
    let crew_home = sb.root().join("no-crew-home");
    sb.set_env("CREW_HOME", &crew_home);

    install(&sb, &["claude"]).assert_code(0);
    assert!(
        !crew_home.exists(),
        "crew skills 不需要 ~/.crew，也不该创建它"
    );
}

#[test]
fn install_once_into_agents_dir_for_pi_and_codex() {
    let sb = sandbox();
    install(&sb, &["pi", "codex"]).assert_code(0);

    assert!(teamup_dir(&sb, ".agents/skills").join("SKILL.md").is_file());
    assert!(
        !skills_dir(&sb, ".pi/agent/skills").exists(),
        "pi 单独扫描的目录不该被写，否则会读到两份"
    );
    assert!(
        !skills_dir(&sb, ".codex/skills").exists(),
        "codex 单独扫描的目录不该被写，否则会读到两份"
    );
}

#[test]
fn install_refused_when_pi_dir_has_same_name() {
    let sb = sandbox();
    write_file(
        &sb.home().join(".pi/agent/skills/teamup/SKILL.md"),
        "# pi 自己的 teamup\n",
    );

    let out = install(&sb, &["pi", "codex"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("teamup"),
        "提示要说清是哪个 skill\n{}",
        out.stderr
    );
    assert!(!teamup_dir(&sb, ".agents/skills").exists());
}

#[test]
fn install_defaults_to_detected_agents() {
    let sb = sandbox();
    // 只有 claude 的配置目录存在 → 只检测到 claude。
    std::fs::create_dir_all(sb.home().join(".claude")).expect("建 claude 配置目录");

    let out = install(&sb, &[]);
    out.assert_code(0);
    let value = out.json();
    assert!(teamup_dir(&sb, ".claude/skills").join("SKILL.md").is_file());
    assert!(!teamup_dir(&sb, ".agents/skills").exists());
    let results = value["results"].as_array().expect("results 是数组");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["agents"], json!(["claude"]));
}

#[test]
fn install_without_detected_agent_exits_1_with_hint() {
    let sb = sandbox();
    let out = install(&sb, &[]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("--agent"),
        "提示要给出 --agent 的用法\n{}",
        out.stderr
    );
    assert!(!teamup_dir(&sb, ".agents/skills").exists());
    assert!(!teamup_dir(&sb, ".claude/skills").exists());
}

#[test]
fn install_refuses_foreign_dir_untouched() {
    let sb = sandbox();
    let dir = teamup_dir(&sb, ".agents/skills");
    write_file(&dir.join("SKILL.md"), "# 用户自己的 teamup\n");
    let before = snapshot(sb.root());

    install(&sb, &["pi"]).assert_refused_with_hint();

    assert_eq!(snapshot(sb.root()), before, "外来目录一个字节都不该动");
    assert!(
        !dir.join(".crew-skill.json").exists(),
        "不该给外来目录加 crew 标记"
    );
}

#[cfg(unix)]
#[test]
fn install_refuses_symlink_untouched() {
    use std::os::unix::fs::symlink;

    let sb = sandbox();
    let external = sb.root().join("external/teamup");
    write_file(&external.join("SKILL.md"), "# skillshare 的 teamup\n");
    let dir = skills_dir(&sb, ".agents/skills");
    std::fs::create_dir_all(&dir).expect("建安装目录");
    symlink(&external, dir.join("teamup")).expect("建软链");
    // skillshare 的清单说这个名字归它管。
    write_file(
        &dir.join(".skillshare-manifest.json"),
        r#"{"managed": {"teamup": {}}}"#,
    );
    let before = snapshot(sb.root());

    install(&sb, &["pi"]).assert_refused_with_hint();
    assert_eq!(snapshot(sb.root()), before, "软链和它的目标都不该动");
    assert_eq!(
        std::fs::read_link(dir.join("teamup")).expect("读软链"),
        external
    );

    let value = status_json(&sb);
    let target = &value["skills"][0]["targets"][0];
    assert_eq!(target["status"], "foreign");
    assert_eq!(target["occupied_by"], "skillshare");
    assert_eq!(target["link_target"], json!(external));
}

#[test]
fn install_refuses_modified_crew_copy() {
    let sb = sandbox();
    install(&sb, &["pi"]).assert_code(0);
    let dir = teamup_dir(&sb, ".agents/skills");
    write_file(&dir.join("SKILL.md"), "# 本地改过的内容\n");
    let before = snapshot(sb.root());

    install(&sb, &["pi"]).assert_refused_with_hint();

    assert_eq!(snapshot(sb.root()), before, "改过的副本一律不覆盖");
}

#[test]
fn uninstall_leaves_foreign_untouched() {
    let sb = sandbox();
    let dir = teamup_dir(&sb, ".agents/skills");
    write_file(&dir.join("SKILL.md"), "# 用户自己的 teamup\n");
    let before = snapshot(sb.root());

    uninstall(&sb).assert_code(0);

    assert_eq!(
        snapshot(sb.root()),
        before,
        "没有 crew 标记的目录不是卸载目标"
    );
}

#[test]
fn uninstall_refuses_modified_crew_copy() {
    let sb = sandbox();
    install(&sb, &["pi"]).assert_code(0);
    let dir = teamup_dir(&sb, ".agents/skills");
    write_file(&dir.join("SKILL.md"), "# 本地改过的内容\n");
    let before = snapshot(sb.root());

    uninstall(&sb).assert_refused_with_hint();

    assert_eq!(snapshot(sb.root()), before, "改过的副本不删除");
}

#[test]
fn install_upgrades_outdated_copy() {
    let sb = sandbox();
    // 旧版本 crew 装的：旧内容、标记哈希与内容一致、版本更低。
    let old = b"# old teamup\n";
    let old_hash = bundled::content_hash([("SKILL.md", &old[..])]);
    let dir = teamup_dir(&sb, ".agents/skills");
    write_file(
        &dir.join("SKILL.md"),
        std::str::from_utf8(old).expect("utf8"),
    );
    write_marker(&dir, "2.2.0", &old_hash, &["SKILL.md"]);
    assert_eq!(
        status_json(&sb)["skills"][0]["targets"][0]["status"],
        "outdated"
    );

    let out = install(&sb, &["pi"]);
    out.assert_code(0);
    assert_eq!(out.json()["results"][0]["action"], "upgraded");
    assert_eq!(out.json()["results"][0]["status"], "current");

    let got = std::fs::read(dir.join("SKILL.md")).expect("读升级后的文件");
    assert_eq!(got, teamup().files[0].bytes);
    assert_eq!(marker_json(&dir)["version"], teamup().version().unwrap());
}

#[test]
fn install_does_not_downgrade_newer() {
    let sb = sandbox();
    install(&sb, &["pi"]).assert_code(0);
    let dir = teamup_dir(&sb, ".agents/skills");
    // 只把标记版本改高，内容仍是 crew 装的、没被改过。
    let mut marker = marker_json(&dir);
    marker["version"] = json!("99.0.0");
    write_file(
        &dir.join(".crew-skill.json"),
        &serde_json::to_string_pretty(&marker).expect("序列化标记"),
    );
    assert_eq!(
        status_json(&sb)["skills"][0]["targets"][0]["status"],
        "newer"
    );

    let out = install(&sb, &["pi"]);
    out.assert_code(0);
    assert_eq!(out.json()["results"][0]["action"], "skipped");
    assert_eq!(marker_json(&dir)["version"], "99.0.0", "不降级");
}

#[test]
fn second_install_is_unchanged() {
    let sb = sandbox();
    install(&sb, &["pi"]).assert_code(0);

    let out = install(&sb, &["pi"]);
    out.assert_code(0);
    assert_eq!(out.json()["results"][0]["action"], "unchanged");
    assert_eq!(out.json()["results"][0]["status"], "current");
}

#[test]
fn uninstall_removes_only_marked_dir() {
    let sb = sandbox();
    install(&sb, &["pi", "claude"]).assert_code(0);
    let other = skills_dir(&sb, ".agents/skills").join("other");
    write_file(&other.join("SKILL.md"), "# 别的 skill\n");

    uninstall(&sb).assert_code(0);

    assert!(!teamup_dir(&sb, ".agents/skills").exists());
    assert!(!teamup_dir(&sb, ".claude/skills").exists());
    assert_eq!(
        std::fs::read_to_string(other.join("SKILL.md")).expect("读别的 skill"),
        "# 别的 skill\n"
    );
}

#[test]
fn status_json_shape() {
    let sb = sandbox();
    let value = status_json(&sb);

    assert_eq!(keys(&value), ["agents", "host", "skills"]);
    assert_eq!(keys(&value["host"]), ["home", "label", "os"]);
    assert_eq!(value["host"]["os"], host_os());
    assert_eq!(value["host"]["home"], json!(sb.home()));
    assert!(
        value["host"]["label"]
            .as_str()
            .is_some_and(|l| !l.is_empty())
    );

    let agents = value["agents"].as_array().expect("agents 是数组");
    assert_eq!(agents.len(), 3);
    for (agent, name) in agents.iter().zip(["pi", "claude", "codex"]) {
        assert_eq!(keys(agent), ["detected", "name", "via"]);
        assert_eq!(agent["name"], name);
        assert_eq!(agent["detected"], false);
        assert_eq!(agent["via"], Value::Null);
    }

    let skills = value["skills"].as_array().expect("skills 是数组");
    assert_eq!(skills.len(), 1);
    let skill = &skills[0];
    assert_eq!(keys(skill), ["hash", "name", "targets", "version"]);
    assert_eq!(skill["name"], teamup().name);
    assert_eq!(skill["version"], teamup().version().unwrap());
    assert_eq!(skill["hash"], teamup().hash());

    let targets = skill["targets"].as_array().expect("targets 是数组");
    assert_eq!(targets.len(), 2);
    // Windows 上 JSON 里的路径是 `\\`，所以用 join 拼期望值，别写死 `/`。
    let expected = [
        (
            sb.home().join(".agents").join("skills"),
            json!(["pi", "codex"]),
        ),
        (sb.home().join(".claude").join("skills"), json!(["claude"])),
    ];
    for (target, (dir, agents)) in targets.iter().zip(expected) {
        assert_eq!(
            keys(target),
            [
                "agents",
                "detected",
                "dir",
                "duplicate_of",
                "hint",
                "installed_version",
                "link_target",
                "occupied_by",
                "path",
                "status"
            ]
        );
        assert_eq!(target["dir"], json!(dir));
        assert_eq!(target["path"], json!(dir.join(teamup().name)));
        assert_eq!(target["agents"], agents);
        assert_eq!(target["detected"], false);
        assert_eq!(target["status"], "missing");
        assert_eq!(target["installed_version"], Value::Null);
        assert_eq!(target["occupied_by"], Value::Null);
        assert_eq!(target["link_target"], Value::Null);
        assert_eq!(target["duplicate_of"], Value::Null);
        assert_eq!(target["hint"], Value::Null);
    }
}

#[test]
fn install_json_shape() {
    let sb = sandbox();
    let out = install(&sb, &["claude"]);
    out.assert_code(0);
    let value = out.json();

    assert_eq!(keys(&value), ["host", "results"]);
    assert_eq!(keys(&value["host"]), ["home", "label", "os"]);
    let results = value["results"].as_array().expect("results 是数组");
    assert_eq!(results.len(), 1);
    let result = &results[0];
    assert_eq!(
        keys(result),
        [
            "action", "agents", "error", "hint", "path", "skill", "status"
        ]
    );
    assert_eq!(result["skill"], teamup().name);
    assert_eq!(
        result["path"],
        json!(sb.home().join(".claude").join("skills").join(teamup().name))
    );
    assert_eq!(result["agents"], json!(["claude"]));
    assert_eq!(result["action"], "installed");
    assert_eq!(result["status"], "current");
    assert_eq!(result["error"], Value::Null);
    assert_eq!(result["hint"], Value::Null);
}

#[cfg(windows)]
#[test]
fn windows_installs_under_userprofile() {
    let sb = sandbox();
    install(&sb, &["pi"]).assert_code(0);

    assert!(teamup_dir(&sb, ".agents/skills").join("SKILL.md").is_file());
    let value = status_json(&sb);
    assert_eq!(value["host"]["os"], "windows");
}
