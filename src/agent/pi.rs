//! pi 的启动参数（`pi --help`，pi 1.6）：
//! `--append-system-prompt <text 或文件路径>`、`--model <pattern>`、`--thinking <level>`（effort）、`--skill <path>`，
//! `--` 之后是消息（否则以 `@` 开头的消息会被当成文件）。
//! MCP（DESIGN 第 22 条、PLAN §3.5）：pi 没有按会话传 MCP 配置的参数，crew 每次上岗生成一个扩展文件，
//! 在里面调用 `pi.registerMcpServer`，用 `-e` 加载；先注册记忆工具 `crew mcp --staff <名字>`，
//! 再注册额外 MCP。注册的服务器追加在 mcp.json 之上，不改用户的 pi 配置。
//! Commander 扩展（PLAN §4.20）：role = commander 的员工不写扩展副本，扩展由用户自己装进 pi；
//! crew 只经 `CREW_BIN` 把自身的绝对路径交给它。`/cache/pi-commander/` 下写的是预渲染的 Commander
//! 提示（`launch::commander_prompt`）与从 teamup 手册切出的铁律段 `teamup.md`，扩展从那里读。

use super::{Ctx, Launch, McpServer, Prompt, Session, base, utf8};
use crate::config::mcp::{MCP_SERVER_NAME, ResolvedServer};
use crate::error::{Error, Result};
use crate::infra::fsutil;
use crate::infra::home::{CrewHome, StaffName};
use crate::staff::profile::{Profile, Role};
use std::path::{Path, PathBuf};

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
    if let Some(effort) = profile.effort {
        l.args.push("--thinking".to_owned());
        l.args.push(effort.as_str().to_owned());
    }
    // 固定 skill（Q10、DESIGN 第 11 条）：追加在 pi 自动发现的 skill 之上，不加 --no-skills。
    for skill in ctx.skills {
        l.args.push("--skill".to_owned());
        l.args.push(utf8(&skill.dir)?.to_owned());
    }
    if let Some(extension) = ctx.pi_extension {
        // `-ne` 连内置的 MCP 支持一起关掉，扩展注册的服务器就没人连（pi 1.6 实测）；显式加载回来。
        if profile
            .args
            .iter()
            .any(|a| a == "-ne" || a == "--no-extensions")
        {
            l.args.push("-e".to_owned());
            l.args.push(BUILTIN_MCP.to_owned());
        }
        l.args.push("-e".to_owned());
        l.args.push(utf8(extension)?.to_owned());
    }
    if ctx.commander {
        // 用户自装的扩展调 `crew staff` / `crew brief` 用这个路径，不依赖 PATH 上是哪个 crew。
        l.env
            .push((CREW_BIN.to_owned(), utf8(ctx.crew_exe)?.to_owned()));
    }
    l.args.extend(profile.args.iter().cloned());
    if let Some(message) = &prompt.first_message {
        l.args.push("--".to_owned());
        l.args.push(message.clone());
    }
    Ok(l)
}

/// pi 的 thinking 档位（`pi --help`，pi 1.6：off, minimal, low, medium, high, xhigh, max）；
/// `--model` 的 `:<thinking>` 后缀也认这些。crew 的 effort 五档都在里面。
const THINKING_LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

/// `model` 末尾的 `:<thinking>` 后缀（如 `provider/id:high` 的 `high`）；没有时返回 `None`。
pub(super) fn model_thinking(model: &str) -> Option<&str> {
    let (_, suffix) = model.rsplit_once(':')?;
    THINKING_LEVELS.contains(&suffix).then_some(suffix)
}

/// pi 内置的 MCP 扩展。
const BUILTIN_MCP: &str = "builtin:mcp";

/// 交给 Commander 扩展的 crew 绝对路径（`pi-extension/src/commander.ts` 的 `crewCommand`）。
const CREW_BIN: &str = "CREW_BIN";

/// teamup 手册编进二进制：注入的铁律段就是这份文件的切片，规程只有一份（DESIGN 第 22 条）。
const TEAMUP_SKILL: &str = include_str!("../../skills/teamup/SKILL.md");
const TEAMUP_BRIEF_BEGIN: &str = "<!-- crew:teamup-brief:begin -->";
const TEAMUP_BRIEF_END: &str = "<!-- crew:teamup-brief:end -->";
const TEAMUP_BRIEF_FILE: &str = "teamup.md";

/// 只有 role = commander 的 pi 员工带 `CREW_BIN`（用户自装的 Commander 扩展据此找 crew）。
pub fn wants_commander(profile: &Profile) -> bool {
    profile.role == Role::Commander
}

/// `<CREW_HOME>/cache/pi-commander/`：Commander 扩展写出的目录，所有 commander 员工共用。
pub fn commander_dir(home: &CrewHome) -> PathBuf {
    home.cache_dir().join("pi-commander")
}

/// 写 `<commander_dir>/teamup.md`（铁律段，原子替换），返回路径。Commander 提示的预渲染
/// （`launch::commander_prompt`）调它，扩展从同一目录读。
pub fn write_teamup_brief(home: &CrewHome) -> Result<PathBuf> {
    let dir = commander_dir(home);
    fsutil::create_dir_all(&dir)?;
    let path = dir.join(TEAMUP_BRIEF_FILE);
    fsutil::write_atomic(&path, teamup_brief(TEAMUP_SKILL)?.as_bytes())?;
    Ok(path)
}

/// 编进二进制的 teamup 手册版本（`SKILL.md` 的 `version:` 行）。
pub fn teamup_version() -> Option<&'static str> {
    skill_version(TEAMUP_SKILL)
}

fn skill_version(skill: &str) -> Option<&str> {
    skill
        .lines()
        .find_map(|l| l.strip_prefix("version:"))
        .map(str::trim)
}

/// 注入 Commander 系统提示的铁律段：一行抬头（带手册版本，用户自装的 teamup 可能是别的版本）
/// 加手册里两行标记之间的原文。标记缺失或中间为空是打包错误，报错而不是静默少注入。
fn teamup_brief(skill: &str) -> Result<String> {
    let broken = |what: &str| {
        Error::invalid(
            format!("the embedded teamup skill {what}"),
            "this crew binary was built from a broken skills/teamup/SKILL.md; restore the \
             crew:teamup-brief markers and rebuild crew",
        )
    };
    let version = skill_version(skill).ok_or_else(|| broken("has no version line"))?;
    let (_, rest) = skill
        .split_once(TEAMUP_BRIEF_BEGIN)
        .ok_or_else(|| broken("has no brief begin marker"))?;
    let (body, _) = rest
        .split_once(TEAMUP_BRIEF_END)
        .ok_or_else(|| broken("has no brief end marker"))?;
    let body = body.trim();
    if body.is_empty() {
        return Err(broken("has an empty brief between the markers"));
    }
    Ok(format!(
        "以下摘自 crew 自带的 teamup 手册 {version}，完整手册见 teamup skill（下文的「本手册」指它）。你是 Commander，这些约束优先于你的直觉。\n\n{body}\n"
    ))
}

/// 扩展文件的内容：每个服务器一次 `pi.registerMcpServer(<名字>, <配置>)`，`crew` 在最前面。
/// 名字和配置都用 JSON 写出，JSON 是合法的 JS 字面量，不需要另做转义。
fn extension_source(
    staff: &StaffName,
    crew: &McpServer,
    servers: &[ResolvedServer],
) -> Result<String> {
    let mut out = format!(
        "// MCP extension crew generated for staff member {staff}: rewritten on every start, do not edit by hand.\nexport default function (pi) {{\n"
    );
    // `direct`：工具直接声明给模型。pi 默认的 codemode 只能在脚本里调，`-ne` 时连脚本工具都没有。
    let crew = serde_json::json!({
        "command": crew.command,
        "args": crew.args,
        "env": { "CREW_HOME": crew.crew_home },
        "exposure": "direct",
    });
    out.push_str(&format!(
        "  pi.registerMcpServer({}, {});\n",
        json(&MCP_SERVER_NAME)?,
        json(&crew)?
    ));
    for server in servers {
        let name = json(&server.name)?;
        let config = json(&server.def)?;
        out.push_str(&format!("  pi.registerMcpServer({name}, {config});\n"));
    }
    out.push_str("}\n");
    Ok(out)
}

/// 写 `<CREW_HOME>/cache/pi-extension/<staff>.js`（原子替换）。每次上岗都写：记忆工具总在里面。
pub fn write_extension(
    home: &CrewHome,
    staff: &StaffName,
    crew_exe: &Path,
    servers: &[ResolvedServer],
) -> Result<PathBuf> {
    let path = home.pi_extension_file(staff);
    let crew = super::argv::mcp_server_for(crew_exe, home.root(), staff)?;
    let source = extension_source(staff, &crew, servers)?;
    if let Some(parent) = path.parent() {
        fsutil::create_dir_all(parent)?;
    }
    fsutil::write_atomic(&path, source.as_bytes())?;
    Ok(path)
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
mod tests;
