//! pi 的启动参数（`pi --help`，pi 1.6）：
//! `--append-system-prompt <text 或文件路径>`、`--model <pattern>`、`--skill <path>`，
//! `--` 之后是消息（否则以 `@` 开头的消息会被当成文件）。
//! 额外 MCP（PLAN §3.5）：pi 没有按会话传 MCP 配置的参数，crew 生成一个扩展文件，
//! 在里面调用 `pi.registerMcpServer`，用 `-e` 加载；注册的服务器追加在 mcp.json 之上。

use super::{Ctx, Launch, Prompt, Session, base, utf8};
use crate::config::mcp::ResolvedServer;
use crate::error::{Error, Result};
use crate::infra::fsutil;
use crate::infra::home::{CrewHome, StaffName};
use crate::staff::profile::Profile;
use std::path::PathBuf;

pub fn launch(profile: &Profile, prompt: &Prompt, ctx: &Ctx) -> Result<Launch> {
    let mut l = base(ctx)?;
    // pi 据此向 hc 上报工作状态（working / idle），hc wait 才能感知员工是否在干活。
    l.env.push(("PI_PROGRAM_STATUS".to_owned(), "1".to_owned()));
    // 会话参数放最前面（PLAN §4.15）：pi 1.6 的 `--session-id` 在 cwd 里新建或沿用这个 ID，
    // `--session` 按 ID 接回已有会话。
    match ctx.session {
        Some(Session::Fresh(id)) => l.args.extend(["--session-id".to_owned(), id.clone()]),
        Some(Session::Resume(id)) => l.args.extend(["--session".to_owned(), id.clone()]),
        Some(Session::ResumeLast) => l.args.push("--continue".to_owned()),
        None => {}
    }

    // pi 的 --append-system-prompt 本身就接受路径：路径存在时读文件，否则当文本（pi 1.6 的
    // resolvePromptInput）。原生 Windows 上传路径（PLAN §3.6）。
    l.args.push("--append-system-prompt".to_owned());
    match &prompt.system_file {
        Some(file) => l.args.push(utf8(file)?.to_owned()),
        None => l.args.push(prompt.system.clone()),
    }
    if let Some(model) = &profile.model {
        l.args.push("--model".to_owned());
        l.args.push(model.clone());
    }
    // 固定 skill（Q10、DESIGN 第 11 条）：追加在 pi 自动发现的 skill 之上，不加 --no-skills。
    for skill in ctx.skills {
        l.args.push("--skill".to_owned());
        l.args.push(utf8(&skill.dir)?.to_owned());
    }
    if let Some(extension) = ctx.pi_extension {
        l.args.push("-e".to_owned());
        l.args.push(utf8(extension)?.to_owned());
    }
    l.args.extend(profile.args.iter().cloned());
    if let Some(message) = &prompt.first_message {
        l.args.push("--".to_owned());
        l.args.push(message.clone());
    }
    Ok(l)
}

/// 扩展文件的内容：每个服务器一次 `pi.registerMcpServer(<名字>, <配置>)`。
/// 名字和配置都用 JSON 写出，JSON 是合法的 JS 字面量，不需要另做转义。
pub fn extension_source(staff: &StaffName, servers: &[ResolvedServer]) -> Result<String> {
    let mut out = format!(
        "// extra MCP extension crew generated for staff member {staff}: rewritten on every start, do not edit by hand.\nexport default function (pi) {{\n"
    );
    for server in servers {
        let name = json(&server.name)?;
        let config = json(&server.def)?;
        out.push_str(&format!("  pi.registerMcpServer({name}, {config});\n"));
    }
    out.push_str("}\n");
    Ok(out)
}

/// 写 `<CREW_HOME>/cache/pi-extension/<staff>.js`（原子替换）；没有额外 MCP 时删掉旧文件并返回 `None`。
pub fn write_extension(
    home: &CrewHome,
    staff: &StaffName,
    servers: &[ResolvedServer],
) -> Result<Option<PathBuf>> {
    let path = home.pi_extension_file(staff);
    if servers.is_empty() {
        fsutil::remove_file(&path)?;
        return Ok(None);
    }
    let source = extension_source(staff, servers)?;
    if let Some(parent) = path.parent() {
        fsutil::create_dir_all(parent)?;
    }
    fsutil::write_atomic(&path, source.as_bytes())?;
    Ok(Some(path))
}

fn json(value: &impl serde::Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|e| {
        Error::invalid(
            format!("failed to serialize the MCP config: {e}"),
            "this is an internal crew error; report it with the command that triggered it",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tests::{ctx, profile, prompt, servers, staff};
    use crate::config::skills::ResolvedSkill;
    use std::path::{Path, PathBuf};

    #[test]
    fn session_args() {
        let staff = staff();
        let p = profile("pi", "");
        let id = "0b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60";
        let program = Path::new("/n/bin/pi");
        let tail = [
            "--append-system-prompt",
            "## 成员规程\n\n你是 fe-dev。",
            "--",
            "任务文件：/w/task.md\n\n做 A。",
        ];
        for (session, head) in [
            (Session::Fresh(id.to_owned()), vec!["--session-id", id]),
            (Session::Resume(id.to_owned()), vec!["--session", id]),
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
    fn argv_exact() {
        let staff = staff();
        let p = profile(
            "pi",
            "model = \"magpie/group/ds-group:high\"\nargs = [\"--thinking\", \"high\"]\n",
        );
        let l = launch(&p, &prompt(), &ctx(&staff, Path::new("/n/bin/pi"))).unwrap();
        assert_eq!(l.program, "/n/bin/pi");
        assert_eq!(
            l.args,
            [
                "--append-system-prompt",
                "## 成员规程\n\n你是 fe-dev。",
                "--model",
                "magpie/group/ds-group:high",
                "--thinking",
                "high",
                "--",
                "任务文件：/w/task.md\n\n做 A。",
            ]
        );
        assert_eq!(
            l.env,
            [
                (
                    "PATH".to_owned(),
                    "/home/u/.nvm/bin:/usr/bin:/bin".to_owned()
                ),
                ("CREW_HOME".to_owned(), "/home/u/.crew".to_owned()),
                ("CREW_STAFF".to_owned(), "fe-dev".to_owned()),
                ("PI_PROGRAM_STATUS".to_owned(), "1".to_owned()),
            ]
        );
    }

    #[test]
    fn windows_argv_uses_prompt_path() {
        let staff = staff();
        let p = profile("pi", "model = \"m\"\n");
        let mut pr = prompt();
        pr.system_file = Some(PathBuf::from("/t/crew/hc-fe-dev-x-12-1763900000000.md"));
        let l = launch(&p, &pr, &ctx(&staff, Path::new("/n/bin/pi"))).unwrap();
        assert_eq!(
            l.args,
            [
                "--append-system-prompt",
                "/t/crew/hc-fe-dev-x-12-1763900000000.md",
                "--model",
                "m",
                "--",
                "任务文件：/w/task.md\n\n做 A。",
            ]
        );
    }

    #[test]
    fn message_after_double_dash() {
        let staff = staff();
        for message in ["@notes.md 先读这个", "-p 不是参数", "--help"] {
            let mut pr = prompt();
            pr.first_message = Some(message.to_owned());
            let p = profile("pi", "args = [\"--offline\"]\n");
            let l = launch(&p, &pr, &ctx(&staff, Path::new("/n/bin/pi"))).unwrap();
            let n = l.args.len();
            assert_eq!(l.args[n - 2..], ["--", message], "{message}");
            assert_eq!(l.args.iter().filter(|a| *a == "--").count(), 1);
            // profile.args 在 `--` 之前，仍按选项解析。
            assert_eq!(l.args[n - 3], "--offline");
        }
    }

    #[test]
    fn skills_appended_as_skill_dirs() {
        let staff = staff();
        let skills = [
            ResolvedSkill {
                name: "alpha".to_owned(),
                dir: PathBuf::from("/c/staff/fe-dev/skills/alpha"),
            },
            ResolvedSkill {
                name: "commit".to_owned(),
                dir: PathBuf::from("/home/u/.agents/skills/commit"),
            },
        ];
        let mut c = ctx(&staff, Path::new("/n/bin/pi"));
        c.skills = &skills;
        let l = launch(&profile("pi", ""), &prompt(), &c).unwrap();
        assert_eq!(
            l.args[2..],
            [
                "--skill",
                "/c/staff/fe-dev/skills/alpha",
                "--skill",
                "/home/u/.agents/skills/commit",
                "--",
                "任务文件：/w/task.md\n\n做 A。",
            ]
        );
    }

    #[test]
    fn interactive_argv_exact() {
        let staff = staff();
        let p = profile("pi", "args = [\"--thinking\", \"high\"]\n");
        let mut pr = prompt();
        pr.first_message = None;
        let l = launch(&p, &pr, &ctx(&staff, Path::new("/n/bin/pi"))).unwrap();
        assert_eq!(
            l.args,
            [
                "--append-system-prompt",
                "## 成员规程\n\n你是 fe-dev。",
                "--thinking",
                "high",
            ]
        );
    }

    #[test]
    fn extension_flag_after_skills() {
        let staff = staff();
        let skills = vec![ResolvedSkill {
            name: "alpha".to_owned(),
            dir: PathBuf::from("/s/alpha"),
        }];
        let mut c = ctx(&staff, Path::new("/n/bin/pi"));
        c.skills = &skills;
        c.pi_extension = Some(Path::new("/home/u/.crew/cache/pi-extension/fe-dev.js"));
        let mut pr = prompt();
        pr.first_message = None;
        let l = launch(
            &profile("pi", "args = [\"--thinking\", \"high\"]\n"),
            &pr,
            &c,
        )
        .unwrap();
        assert_eq!(
            l.args,
            [
                "--append-system-prompt",
                "## 成员规程\n\n你是 fe-dev。",
                "--skill",
                "/s/alpha",
                "-e",
                "/home/u/.crew/cache/pi-extension/fe-dev.js",
                "--thinking",
                "high",
            ]
        );
    }

    #[test]
    fn extension_file_registers_servers() {
        let staff = staff();
        let source = extension_source(&staff, &servers()).unwrap();
        assert_eq!(
            source,
            "// extra MCP extension crew generated for staff member fe-dev: rewritten on every start, do not edit by hand.\n\
             export default function (pi) {\n  \
             pi.registerMcpServer(\"kanzo\", {\"command\":\"/opt/kanzo\",\"args\":[\"mcp\"],\"env\":{\"KANZO_DB\":\"/d/k.db\"}});\n  \
             pi.registerMcpServer(\"jira\", {\"url\":\"https://j.example/mcp\",\"headers\":{\"X-Token\":\"${JIRA_TOKEN}\"}});\n\
             }\n"
        );

        let dir = tempfile::tempdir().unwrap();
        let home = CrewHome::at(dir.path()).unwrap();
        let path = write_extension(&home, &staff, &servers()).unwrap().unwrap();
        assert_eq!(path, home.pi_extension_file(&staff));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
        // 去掉全部额外 MCP 后，旧文件被删掉，不再加 -e。
        assert_eq!(write_extension(&home, &staff, &[]).unwrap(), None);
        assert!(!path.exists());
    }
}
