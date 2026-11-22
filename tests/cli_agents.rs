mod common;

use common::Sandbox;

/// 在沙箱里放一个假 agent：记录被调用的参数，`--version` 输出固定版本。
fn fake_agent(sb: &Sandbox, name: &str, version: &str) -> String {
    let dir = sb.root().join("agents");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let log = sb.root().join(format!("{name}.log"));
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\nif [ \"$1\" = \"--version\" ]; then echo '{}'; fi\n",
        log.display(),
        version
    );
    common::write_file(&path, &script);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path.display().to_string()
}

fn sandbox_with_fake_agents() -> Sandbox {
    let mut sb = Sandbox::new();
    for (env, name) in [
        ("CREW_PI", "pi"),
        ("CREW_CLAUDE", "claude"),
        ("CREW_CODEX", "codex"),
    ] {
        let path = fake_agent(&sb, name, &format!("{name}-test-1.0"));
        sb.set_env(env, path);
    }
    sb
}

#[test]
fn lists_three_agents() {
    let out = sandbox_with_fake_agents().run(&["agents"]);
    out.assert_code(0);
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{}", out.stdout);
    for name in ["pi", "claude", "codex"] {
        assert!(
            lines.iter().any(|line| line.starts_with(name)),
            "缺少 {name}：\n{}",
            out.stdout
        );
    }
}

#[test]
fn json_shape() {
    let out = sandbox_with_fake_agents().run(&["agents", "--json"]);
    out.assert_code(0);
    let rows = out.json();
    let rows = rows.as_array().expect("agents --json 应输出数组");
    assert_eq!(rows.len(), 3);
    for row in rows {
        for key in [
            "name",
            "system_prompt",
            "fixed_skills",
            "runtime_changes",
            "memory_tool",
            "found",
        ] {
            assert!(row.get(key).is_some(), "缺少 {key}：{row}");
        }
    }
}

#[test]
fn codex_fixed_skills_false() {
    let out = sandbox_with_fake_agents().run(&["agents", "--json"]);
    out.assert_code(0);
    let rows = out.json();
    let codex = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "codex")
        .unwrap();
    assert_eq!(codex["fixed_skills"], false);
}

#[test]
fn missing_binary_reports_found_false() {
    let mut sb = sandbox_with_fake_agents();
    sb.set_env("CREW_CODEX", "/nonexistent");
    let out = sb.run(&["agents", "--json"]);
    out.assert_code(0);
    let rows = out.json();
    let codex = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "codex")
        .unwrap();
    assert_eq!(codex["found"], false);
}

#[test]
fn version_is_probed_once_per_binary() {
    let sb = sandbox_with_fake_agents();
    let out = sb.run(&["agents", "--json"]);
    out.assert_code(0);
    let rows = out.json();
    for row in rows.as_array().unwrap() {
        let name = row["name"].as_str().unwrap();
        assert_eq!(row["found"], true, "{row}");
        assert_eq!(row["version"], format!("{name}-test-1.0"), "{row}");
        let log = std::fs::read_to_string(sb.root().join(format!("{name}.log"))).unwrap();
        assert_eq!(log, "--version\n", "{name} 的调用参数不符");
    }
}
