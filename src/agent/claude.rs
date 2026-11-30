//! claude 的启动参数（`claude --help`，Claude Code 2.1）：
//! `--append-system-prompt <prompt>`（原生 Windows 上 `--append-system-prompt-file <path>`）、`--model <model>`、`--effort <level>`、`--plugin-dir <path>`，末尾 `[prompt]`。
//! claude 没有屏蔽用户级 skill 的参数，`--plugin-dir` 只能追加（Q10，`crew agents` 已注明）。

use super::{Ctx, Launch, Prompt, Session, base, mcp_server, utf8};
use crate::config::mcp::{MCP_SERVER_NAME, Transport};
use crate::config::skills::{ResolvedSkill, is_valid_skill_name};
use crate::error::{Error, Result};
use crate::infra::fsutil;
use crate::infra::home::{CrewHome, StaffName};
use crate::staff::profile::Profile;
use std::path::{Path, PathBuf};

pub fn launch(profile: &Profile, prompt: &Prompt, ctx: &Ctx) -> Result<Launch> {
    let mut l = base(ctx)?;
    // 会话参数放最前面（PLAN §4.15）：`--session-id` 要求 UUID，`--resume` 按 ID 接回。
    match ctx.session {
        Some(Session::Fresh(id)) => l.args.extend(["--session-id".to_owned(), id.clone()]),
        Some(Session::Resume(id)) => l.args.extend(["--resume".to_owned(), id.clone()]),
        Some(Session::ResumeLast) => l.args.push("--continue".to_owned()),
        None => {}
    }
    // 原生 Windows 上系统提示写成文件（PLAN §3.6），claude 用单独的 -file 参数读它。
    match &prompt.system_file {
        Some(file) => {
            l.args.push("--append-system-prompt-file".to_owned());
            l.args.push(utf8(file)?.to_owned());
        }
        None => {
            l.args.push("--append-system-prompt".to_owned());
            l.args.push(prompt.system.clone());
        }
    }
    if let Some(model) = &profile.model {
        l.args.push("--model".to_owned());
        l.args.push(model.clone());
    }
    // `--effort <level>`：Claude Code 2.1 接受 low、medium、high、xhigh、max，正是 effort 的五档。
    if let Some(effort) = profile.effort {
        l.args.push("--effort".to_owned());
        l.args.push(effort.as_str().to_owned());
    }
    if let Some(dir) = ctx.claude_plugin_dir {
        l.args.push("--plugin-dir".to_owned());
        l.args.push(utf8(dir)?.to_owned());
    }
    // 记忆工具（Q11、Q12）：按会话注册 crew mcp，不写用户的 MCP 配置。
    l.args.push("--mcp-config".to_owned());
    l.args.push(mcp_config_json(ctx)?);
    l.args.extend(profile.args.iter().cloned());
    // `--` 之后才是 prompt：claude 有 `--add-dir <directories...>`、`--mcp-config <configs...>`
    // 这类可变参数选项，profile.args 以它们结尾时会把消息吞掉。
    if let Some(message) = &prompt.first_message {
        l.args.push("--".to_owned());
        l.args.push(message.clone());
    }
    Ok(l)
}

/// `--mcp-config` 的 JSON 文本：`{"mcpServers":{"crew":{"command":…,"args":[…],"env":{…}}}}`。
pub fn mcp_config_json(ctx: &Ctx) -> Result<String> {
    let server = mcp_server(ctx)?;
    let mut servers = serde_json::Map::new();
    servers.insert(
        MCP_SERVER_NAME.to_owned(),
        serde_json::json!({
            "command": server.command,
            "args": server.args,
            "env": { "CREW_HOME": server.crew_home },
        }),
    );
    // 额外 MCP（PLAN §3.5）并进同一个 --mcp-config；mcpconf 已保证不会和 crew 重名。
    for extra in ctx.mcp {
        let def = &extra.def;
        let value = match def.transport() {
            Transport::Stdio => serde_json::json!({
                "command": def.command,
                "args": def.args,
                "env": def.env,
            }),
            Transport::Http => serde_json::json!({
                "type": "http",
                "url": def.url,
                "headers": def.headers,
            }),
        };
        servers.insert(extra.name.clone(), value);
    }
    Ok(serde_json::json!({ "mcpServers": servers }).to_string())
}

/// 生成 `<CREW_HOME>/cache/claude-plugin/<staff>/`：`.claude-plugin/plugin.json` 加
/// `skills/<名字>` 软链（PLAN §3.4）。每次上岗重建：先在同级临时目录生成，再改名替换，
/// 正在运行的其他实例最多看到旧目录或新目录，不会看到生成到一半的目录。
/// 没有 skill 时删掉旧目录并返回 `None`（不加 `--plugin-dir`）。
pub fn write_plugin_dir(
    home: &CrewHome,
    staff: &StaffName,
    skills: &[ResolvedSkill],
) -> Result<Option<PathBuf>> {
    let target = home.claude_plugin_dir(staff);
    if skills.is_empty() {
        fsutil::remove_dir_all(&target)?;
        return Ok(None);
    }
    for skill in skills {
        if !is_valid_skill_name(&skill.name) {
            return Err(Error::invalid(
                format!(
                    "skill name {:?} ({}) cannot be a directory name inside the claude plugin",
                    skill.name,
                    skill.dir.display()
                ),
                "name the skill directory with lowercase letters, digits, - and _ only, then run crew lint",
            ));
        }
    }

    let parent = target
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| home.cache_dir());
    fsutil::create_dir_all(&parent)?;
    let tmp = parent.join(format!(".{staff}.tmp-{}", std::process::id()));
    fsutil::remove_dir_all(&tmp)?;
    let built = build(&tmp, staff, skills);
    if let Err(e) = built {
        let _ = fsutil::remove_dir_all(&tmp);
        return Err(e);
    }

    // 目录不能被 rename 原子覆盖：先把旧目录挪开，再把新目录挪进来。
    let old = parent.join(format!(".{staff}.old-{}", std::process::id()));
    if target.exists() {
        fsutil::rename(&target, &old)?;
    }
    if let Err(e) = fsutil::rename(&tmp, &target) {
        // 另一个 crew 进程恰好同时生成并抢先放好了：用它的，内容来自同一份 profile。
        let _ = fsutil::remove_dir_all(&tmp);
        if !target.is_dir() {
            return Err(e);
        }
    }
    fsutil::remove_dir_all(&old)?;
    Ok(Some(target))
}

fn build(dir: &Path, staff: &StaffName, skills: &[ResolvedSkill]) -> Result<()> {
    fsutil::create_dir_all(&dir.join(".claude-plugin"))?;
    fsutil::create_dir_all(&dir.join("skills"))?;
    let manifest = serde_json::json!({
        "name": plugin_name(staff),
        "version": "0.0.0",
        "description": format!("fixed skills crew generated for staff member {staff}"),
    });
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| {
        Error::invalid(
            format!("failed to serialize plugin.json: {e}"),
            "this is an internal crew error; report it with the command that triggered it",
        )
    })?;
    fsutil::write_atomic(&dir.join(".claude-plugin/plugin.json"), text.as_bytes())?;
    for skill in skills {
        let target = dir.join("skills").join(&skill.name);
        #[cfg(unix)]
        fsutil::symlink(&skill.dir, &target)?;
        #[cfg(windows)]
        fsutil::copy_dir(&skill.dir, &target)?;
    }
    Ok(())
}

/// 插件名用 kebab-case：员工名里的 `_` 换成 `-`。
fn plugin_name(staff: &StaffName) -> String {
    format!("crew-{}", staff.as_str().replace('_', "-"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tests::{ctx, profile, prompt, servers, staff};

    #[test]
    fn session_args() {
        let staff = staff();
        let p = profile("claude", "");
        let id = "0b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60";
        let program = Path::new("/c");
        let tail = [
            "--append-system-prompt",
            "## 成员规程\n\n你是 fe-dev。",
            "--mcp-config",
            "{\"mcpServers\":{\"crew\":{\"args\":[\"mcp\",\"--staff\",\"fe-dev\"],\"command\":\"/opt/crew/bin/crew\",\"env\":{\"CREW_HOME\":\"/home/u/.crew\"}}}}",
            "--",
            "任务文件：/w/task.md\n\n做 A。",
        ];
        for (session, head) in [
            (Session::Fresh(id.to_owned()), vec!["--session-id", id]),
            (Session::Resume(id.to_owned()), vec!["--resume", id]),
            (Session::ResumeLast, vec!["--continue"]),
        ] {
            let mut c = ctx(&staff, program);
            c.session = Some(&session);
            let l = launch(&p, &prompt(), &c).unwrap();
            let want: Vec<&str> = head.iter().copied().chain(tail).collect();
            assert_eq!(l.args, want, "{session:?}");
        }
    }

    #[test]
    fn windows_argv_uses_prompt_file_flag() {
        let staff = staff();
        let mut pr = prompt();
        pr.system_file = Some(PathBuf::from("/t/crew/hc-fe-dev-x-12-1763900000000.md"));
        let l = launch(&profile("claude", ""), &pr, &ctx(&staff, Path::new("/c"))).unwrap();
        assert_eq!(
            l.args,
            [
                "--append-system-prompt-file",
                "/t/crew/hc-fe-dev-x-12-1763900000000.md",
                "--mcp-config",
                "{\"mcpServers\":{\"crew\":{\"args\":[\"mcp\",\"--staff\",\"fe-dev\"],\"command\":\"/opt/crew/bin/crew\",\"env\":{\"CREW_HOME\":\"/home/u/.crew\"}}}}",
                "--",
                "任务文件：/w/task.md\n\n做 A。",
            ]
        );
        assert!(!l.args.iter().any(|a| a == "--append-system-prompt"));
    }

    #[test]
    fn argv_exact() {
        let staff = staff();
        let p = profile(
            "claude",
            "model = \"opus\"\nargs = [\"--dangerously-skip-permissions\", \"--add-dir\", \"/data\"]\n",
        );
        let mut c = ctx(&staff, Path::new("/home/u/.local/bin/claude"));
        let plugin = Path::new("/home/u/.crew/cache/claude-plugin/fe-dev");
        c.claude_plugin_dir = Some(plugin);
        let l = launch(&p, &prompt(), &c).unwrap();
        assert_eq!(l.program, "/home/u/.local/bin/claude");
        assert_eq!(
            l.args,
            [
                "--append-system-prompt",
                "## 成员规程\n\n你是 fe-dev。",
                "--model",
                "opus",
                "--plugin-dir",
                "/home/u/.crew/cache/claude-plugin/fe-dev",
                "--mcp-config",
                "{\"mcpServers\":{\"crew\":{\"args\":[\"mcp\",\"--staff\",\"fe-dev\"],\"command\":\"/opt/crew/bin/crew\",\"env\":{\"CREW_HOME\":\"/home/u/.crew\"}}}}",
                "--dangerously-skip-permissions",
                "--add-dir",
                "/data",
                "--",
                "任务文件：/w/task.md\n\n做 A。",
            ]
        );
        assert_eq!(l.env.len(), 3, "claude 不加额外环境变量：{:?}", l.env);

        // 没有 skill、没有 model 时这两组参数都不出现，MCP 注册照常。
        let l = launch(
            &profile("claude", ""),
            &prompt(),
            &ctx(&staff, Path::new("/c")),
        )
        .unwrap();
        assert_eq!(
            l.args,
            [
                "--append-system-prompt",
                "## 成员规程\n\n你是 fe-dev。",
                "--mcp-config",
                "{\"mcpServers\":{\"crew\":{\"args\":[\"mcp\",\"--staff\",\"fe-dev\"],\"command\":\"/opt/crew/bin/crew\",\"env\":{\"CREW_HOME\":\"/home/u/.crew\"}}}}",
                "--",
                "任务文件：/w/task.md\n\n做 A。",
            ]
        );
    }

    fn skill(root: &Path, name: &str) -> ResolvedSkill {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("SKILL.md"), "# s\n").unwrap();
        ResolvedSkill {
            name: name.to_owned(),
            dir,
        }
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[cfg(windows)]
    #[test]
    fn plugin_dir_copies_skills_on_windows() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path().join("crew")).unwrap();
        let staff = StaffName::parse("be_dev").unwrap();
        let src = tmp.path().join("skills");
        let skills = [skill(&src, "alpha"), skill(&src, "code-review")];
        std::fs::create_dir_all(src.join("alpha/refs")).unwrap();
        std::fs::write(src.join("alpha/refs/a.md"), "ref\n").unwrap();

        let dir = write_plugin_dir(&home, &staff, &skills).unwrap().unwrap();
        assert_eq!(entries(&dir.join("skills")), ["alpha", "code-review"]);
        let alpha = dir.join("skills/alpha");
        assert!(!alpha.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(
            std::fs::read_to_string(alpha.join("SKILL.md")).unwrap(),
            "# s\n"
        );
        assert_eq!(
            std::fs::read_to_string(alpha.join("refs/a.md")).unwrap(),
            "ref\n"
        );

        // skill 改了，下次上岗重建后跟上；重建不动原 skill。
        std::fs::write(src.join("alpha/SKILL.md"), "# s2\n").unwrap();
        let dir = write_plugin_dir(&home, &staff, &skills[..1])
            .unwrap()
            .unwrap();
        assert_eq!(entries(&dir.join("skills")), ["alpha"]);
        assert_eq!(
            std::fs::read_to_string(dir.join("skills/alpha/SKILL.md")).unwrap(),
            "# s2\n"
        );
        assert!(src.join("code-review/SKILL.md").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn plugin_dir_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path().join("crew")).unwrap();
        let staff = StaffName::parse("be_dev").unwrap();
        let src = tmp.path().join("skills");
        let skills = [skill(&src, "alpha"), skill(&src, "code-review")];

        let dir = write_plugin_dir(&home, &staff, &skills).unwrap().unwrap();
        assert_eq!(dir, home.claude_plugin_dir(&staff));
        assert_eq!(entries(&dir), [".claude-plugin", "skills"]);
        let manifest: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join(".claude-plugin/plugin.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manifest["name"], "crew-be-dev");
        assert_eq!(manifest["version"], "0.0.0");
        assert_eq!(entries(&dir.join("skills")), ["alpha", "code-review"]);
        for s in &skills {
            let link = dir.join("skills").join(&s.name);
            assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
            assert_eq!(std::fs::read_link(&link).unwrap(), s.dir);
            assert!(link.join("SKILL.md").is_file());
        }

        // 重建：skill 减少后旧链接消失，缓存目录里不留临时目录。
        let dir = write_plugin_dir(&home, &staff, &skills[..1])
            .unwrap()
            .unwrap();
        assert_eq!(entries(&dir.join("skills")), ["alpha"]);
        assert_eq!(entries(dir.parent().unwrap()), ["be_dev"]);
        assert!(
            src.join("code-review/SKILL.md").is_file(),
            "重建不能删到原 skill"
        );

        // 没有 skill：删掉旧目录，不加 --plugin-dir。
        assert_eq!(write_plugin_dir(&home, &staff, &[]).unwrap(), None);
        assert!(!dir.exists());

        let bad = [ResolvedSkill {
            name: "Bad Name".to_owned(),
            dir: src.join("alpha"),
        }];
        let err = write_plugin_dir(&home, &staff, &bad).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
    }

    #[test]
    fn mcp_config_registers_crew_with_identity_and_home() {
        let staff = staff();
        let mut c = ctx(&staff, Path::new("/c"));
        let home = Path::new("/data/crew home \"q\"");
        c.crew_home = home;
        let v: serde_json::Value = serde_json::from_str(&mcp_config_json(&c).unwrap()).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"mcpServers": {"crew": {
                "command": "/opt/crew/bin/crew",
                "args": ["mcp", "--staff", "fe-dev"],
                "env": {"CREW_HOME": "/data/crew home \"q\""},
            }}})
        );
    }

    #[test]
    fn interactive_argv_exact() {
        let staff = staff();
        let p = profile("claude", "args = [\"--add-dir\", \"/data\"]\n");
        let mut pr = prompt();
        pr.first_message = None;
        let l = launch(&p, &pr, &ctx(&staff, Path::new("/c"))).unwrap();
        assert_eq!(
            l.args,
            [
                "--append-system-prompt",
                "## 成员规程\n\n你是 fe-dev。",
                "--mcp-config",
                "{\"mcpServers\":{\"crew\":{\"args\":[\"mcp\",\"--staff\",\"fe-dev\"],\"command\":\"/opt/crew/bin/crew\",\"env\":{\"CREW_HOME\":\"/home/u/.crew\"}}}}",
                "--add-dir",
                "/data",
            ]
        );
    }

    #[test]
    fn extra_mcp_in_config_json() {
        let staff = staff();
        let extra = servers();
        let mut c = ctx(&staff, Path::new("/c"));
        c.mcp = &extra;
        let json: serde_json::Value = serde_json::from_str(&mcp_config_json(&c).unwrap()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"mcpServers": {
                "crew": {
                    "command": "/opt/crew/bin/crew",
                    "args": ["mcp", "--staff", "fe-dev"],
                    "env": {"CREW_HOME": "/home/u/.crew"},
                },
                "kanzo": {
                    "command": "/opt/kanzo",
                    "args": ["mcp"],
                    "env": {"KANZO_DB": "/d/k.db"},
                },
                "jira": {
                    "type": "http",
                    "url": "https://j.example/mcp",
                    "headers": {"X-Token": "${JIRA_TOKEN}"},
                },
            }})
        );
    }
}
