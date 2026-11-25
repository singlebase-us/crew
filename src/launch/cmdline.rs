//! 原生 Windows 的命令行预算（PLAN §4.11 第 5 项）：按 `CreateProcessW` 的规则拼命令行并按段计数，超预算就拒绝。

use crate::agent::{self, AgentKind, Launch};
use crate::error::{Error, Result};
use crate::infra::home::StaffName;

/// 原生 Windows 上整条 agent 命令行的预算（UTF-16 码元，PLAN §4.11 第 5 项）。
/// W0 实测 API 通道单参数最多 32648 字符、整条上限 32767，给程序路径和 hc 侧的引号留余量。
pub const WINDOWS_CMDLINE_BUDGET: usize = 30_000;

/// 一条 Windows 命令行按段统计的 UTF-16 码元数（含引号、转义和参数间的空格）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CmdlineSize {
    pub system_prompt: usize,
    pub first_message: usize,
    pub mcp: usize,
    /// 程序路径和其余参数。
    pub other: usize,
}

impl CmdlineSize {
    pub fn total(&self) -> usize {
        self.system_prompt + self.first_message + self.mcp + self.other
    }
}

/// 把 argv 拼成一条 Windows 命令行：规则与 std 在 Windows 上调 `CreateProcessW` 前拼命令行一致
/// （`CommandLineToArgvW` 的逆过程）。程序名总是加引号、不转义（路径不能含 `"`）；参数为空或含
/// 空格、制表符时加引号；`"` 前面的反斜杠加倍再加一个；加了引号时结尾的反斜杠加倍。
/// 换行不触发加引号，原样保留。
pub fn windows_cmdline(program: &str, args: &[String]) -> String {
    let mut line = format!("\"{program}\"");
    for arg in args {
        line.push(' ');
        line.push_str(&windows_arg(arg));
    }
    line
}

fn windows_arg(arg: &str) -> String {
    let quote = arg.is_empty() || arg.contains([' ', '\t']);
    let mut out = String::with_capacity(arg.len() + 2);
    if quote {
        out.push('"');
    }
    let mut backslashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
        } else {
            if c == '"' {
                out.extend(std::iter::repeat_n('\\', backslashes + 1));
            }
            backslashes = 0;
        }
        out.push(c);
    }
    if quote {
        out.extend(std::iter::repeat_n('\\', backslashes));
        out.push('"');
    }
    out
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// [`windows_cmdline`] 的各段大小。每个参数前的空格算在该参数所属的段里，各段之和等于整条的长度。
pub fn windows_cmdline_size(launch: &Launch, first_message: bool) -> CmdlineSize {
    let mut size = CmdlineSize {
        other: utf16_len(&launch.program) + 2,
        ..CmdlineSize::default()
    };
    let parts = agent::arg_parts(&launch.args, first_message);
    for (arg, part) in launch.args.iter().zip(parts) {
        let n = 1 + utf16_len(&windows_arg(arg));
        match part {
            agent::ArgPart::SystemPrompt => size.system_prompt += n,
            agent::ArgPart::FirstMessage => size.first_message += n,
            agent::ArgPart::Mcp => size.mcp += n,
            agent::ArgPart::Other => size.other += n,
        }
    }
    size
}

/// 原生 Windows 上整条 agent 命令行超过 [`WINDOWS_CMDLINE_BUDGET`] 就拒绝，绝不截断。
/// Linux / macOS 不查（单参数 128 KiB、总量 2 MiB，Q3 的各段上限已经管住）。
/// 报错只报各段大小，不回显内容：系统提示里有档案、记忆和交接。
pub fn check_cmdline_budget(
    os: &str,
    kind: AgentKind,
    staff: &StaffName,
    launch: &Launch,
    first_message: bool,
) -> Result<()> {
    if os != "windows" {
        return Ok(());
    }
    let size = windows_cmdline_size(launch, first_message);
    let total = size.total();
    if total <= WINDOWS_CMDLINE_BUDGET {
        return Ok(());
    }
    let hint = match kind {
        AgentKind::Codex => {
            "run this staff member under WSL2, or trim its memory, handoff (crew mem, the handoff file), PROFILE.md or the task file and retry"
        }
        AgentKind::Pi | AgentKind::Claude => {
            "cut some MCP servers or skills for this staff member, shorten the task file, or run it under WSL2"
        }
    };
    Err(Error::refused(
        format!(
            "launch command line for staff {staff} is {total} UTF-16 units on native Windows, over the budget of {WINDOWS_CMDLINE_BUDGET} (system prompt {}, first message {}, MCP config {}, other {}), too long by {}",
            size.system_prompt,
            size.first_message,
            size.mcp,
            size.other,
            total - WINDOWS_CMDLINE_BUDGET
        ),
        hint,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Prompt;
    use std::path::PathBuf;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn windows_cmdline_len_counts_utf16_with_quoting() {
        let argv = args(&[
            "plain",
            "with space",
            "",
            "tab\there",
            r#"say "hi""#,
            r"C:\dir with space\",
            r"C:\no-space\",
            r#"a\"b"#,
            "line1\nline2",
            "非BMP😀",
        ]);
        let line = windows_cmdline(r"C:\Program Files\pi\pi.exe", &argv);
        assert_eq!(
            line,
            concat!(
                r#""C:\Program Files\pi\pi.exe" plain "with space" "" "tab	here" "#,
                r#""say \"hi\"" "C:\dir with space\\" C:\no-space\ a\\\"b "#,
                "line1\nline2 非BMP😀"
            )
        );
        let launch = Launch {
            program: r"C:\Program Files\pi\pi.exe".to_owned(),
            args: argv,
            env: Vec::new(),
        };
        let size = windows_cmdline_size(&launch, false);
        // 非 BMP 字符算 2 个码元：按 UTF-16 数，不按 char 或字节数。
        assert_eq!(size.total(), line.encode_utf16().count());
        assert_eq!(size.total(), line.chars().count() + 1);
        assert_eq!(
            size,
            CmdlineSize {
                other: size.total(),
                ..CmdlineSize::default()
            }
        );
    }

    fn codex_launch(system: String, first_message: Option<String>) -> Launch {
        let staff = crate::agent::tests::staff();
        let program = PathBuf::from(r"C:\tools\codex.exe");
        let ctx = crate::agent::tests::ctx(&staff, &program);
        let prompt = Prompt {
            system,
            system_file: None,
            first_message,
        };
        let profile = crate::agent::tests::profile("codex", "model = \"gpt\"\n");
        agent::launch(&profile, &prompt, &ctx).unwrap()
    }

    #[test]
    fn windows_cmdline_budget_refuses_with_hint() {
        let staff = StaffName::parse("fe-dev").unwrap();
        let message = "任".repeat(WINDOWS_CMDLINE_BUDGET);
        for kind in AgentKind::ALL {
            let launch = Launch {
                program: r"C:\a\agent.exe".to_owned(),
                args: args(&[
                    "--append-system-prompt-file",
                    r"C:\t\crew\hc-fe-dev-1-2.md",
                    "--mcp-config",
                    r#"{"mcpServers":{}}"#,
                    "--model",
                    "m",
                    "--",
                    &message,
                ]),
                env: Vec::new(),
            };
            let size = windows_cmdline_size(&launch, true);
            assert_eq!(
                size,
                CmdlineSize {
                    system_prompt: 1 + 26 + 1 + 27,
                    first_message: 1 + 2 + 1 + WINDOWS_CMDLINE_BUDGET,
                    mcp: 1 + 12 + 1 + 19,
                    other: 16 + 1 + 7 + 1 + 1,
                }
            );
            let total = size.total();
            let err = check_cmdline_budget("windows", kind, &staff, &launch, true).unwrap_err();
            assert_eq!(err.exit_code(), 1, "{kind:?}");
            assert_eq!(
                err.message(),
                format!(
                    "launch command line for staff fe-dev is {total} UTF-16 units on native Windows, over the budget of 30000 (system prompt 55, first message 30004, MCP config 33, other 26), too long by {}",
                    total - WINDOWS_CMDLINE_BUDGET
                )
            );
            assert!(!err.message().contains("任任"), "不回显内容");
            let hint = err.hint();
            assert!(hint.contains("WSL2"), "{hint}");
            if kind == AgentKind::Codex {
                assert!(hint.contains("crew mem"), "{hint}");
            } else {
                assert!(hint.contains("MCP servers or skills"), "{hint}");
            }
        }
    }

    #[test]
    fn no_budget_check_on_linux() {
        let staff = StaffName::parse("fe-dev").unwrap();
        let launch = codex_launch("长".repeat(100_000), Some("x".repeat(50_000)));
        for os in ["linux", "macos"] {
            assert!(check_cmdline_budget(os, AgentKind::Codex, &staff, &launch, true).is_ok());
        }
        assert!(check_cmdline_budget("windows", AgentKind::Codex, &staff, &launch, true).is_err());
    }

    #[test]
    fn codex_prompt_within_windows_budget_allowed() {
        let staff = StaffName::parse("fe-dev").unwrap();
        let message = Some("任务文件：C:\\w\\task.md\n\n做 A。".to_owned());
        let small = codex_launch("## 成员规程\n\n你是 fe-dev。".to_owned(), message.clone());
        let size = windows_cmdline_size(&small, true);
        assert!(size.system_prompt > 0 && size.first_message > 0 && size.mcp > 0);
        assert!(check_cmdline_budget("windows", AgentKind::Codex, &staff, &small, true).is_ok());

        // 恰好等于预算的仍然放行：边界是「超过」才拒绝。
        let fixed = size.total() - size.system_prompt;
        let mut system = String::new();
        let at_budget = loop {
            let launch = codex_launch(system.clone(), message.clone());
            let total = windows_cmdline_size(&launch, true).total();
            if total == WINDOWS_CMDLINE_BUDGET {
                break launch;
            }
            assert!(total < WINDOWS_CMDLINE_BUDGET, "{fixed}");
            let missing = WINDOWS_CMDLINE_BUDGET - total;
            system.push_str(&"记".repeat(missing));
        };
        assert!(
            check_cmdline_budget("windows", AgentKind::Codex, &staff, &at_budget, true).is_ok()
        );
        let over = codex_launch(format!("{system}记"), message);
        assert_eq!(
            windows_cmdline_size(&over, true).total(),
            WINDOWS_CMDLINE_BUDGET + 1
        );
        assert!(check_cmdline_budget("windows", AgentKind::Codex, &staff, &over, true).is_err());
    }

    #[test]
    fn codex_prompt_over_windows_budget_refused_with_hint() {
        let staff = StaffName::parse("fe-dev").unwrap();
        let secret_like = "记忆原文";
        let system = format!("## 你的记忆\n\n{}", secret_like.repeat(10_000));
        let launch = codex_launch(system, None);
        let size = windows_cmdline_size(&launch, false);
        assert_eq!(size.first_message, 0);
        assert!(size.system_prompt > WINDOWS_CMDLINE_BUDGET);
        let err =
            check_cmdline_budget("windows", AgentKind::Codex, &staff, &launch, false).unwrap_err();
        assert_eq!(err.exit_code(), 1);
        assert!(
            err.message()
                .contains(&format!("system prompt {}", size.system_prompt)),
            "{}",
            err.message()
        );
        assert!(!err.message().contains(secret_like), "不回显系统提示");
        assert_eq!(
            err.hint(),
            "run this staff member under WSL2, or trim its memory, handoff (crew mem, the handoff file), PROFILE.md or the task file and retry"
        );
    }
}
