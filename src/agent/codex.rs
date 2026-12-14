//! codex 的启动参数（`codex --help`，codex-cli 0.177.4）：
//! `-c key=value`（value 先按 TOML 解析，失败才当原文）、`-m <model>`、`-c model_reasoning_effort=<level>`（effort）、`--no-daemon`，
//! 末尾 `[PROMPT]`。codex 不能按会话加载 skill（DESIGN 第 11 条）：skills 只校验，不传参数。

use super::{Ctx, Launch, Prompt, Session, base, is_session_id, mcp_server};
use crate::config::mcp::{MCP_SERVER_NAME, Transport};
use crate::error::Result;
use crate::staff::profile::Profile;
use std::io::BufRead;
use std::path::{Path, PathBuf};

pub const YOLO: &str = "--dangerously-bypass-approvals-and-sandbox";

pub fn launch(profile: &Profile, prompt: &Prompt, ctx: &Ctx) -> Result<Launch> {
    let mut l = base(ctx)?;
    // 恢复走子命令 `codex resume [SESSION_ID] [PROMPT]`，它接受和顶层一样的 -c、-m、--no-daemon 等
    // 选项（PLAN §4.15）。codex 不能预设会话 ID，`Fresh` 不加参数。
    match ctx.session {
        Some(Session::Resume(id)) => l.args.extend(["resume".to_owned(), id.clone()]),
        Some(Session::ResumeLast) => l.args.extend(["resume".to_owned(), "--last".to_owned()]),
        Some(Session::Fresh(_)) | None => {}
    }
    l.args.push("-c".to_owned());
    l.args.push(format!(
        "developer_instructions={}",
        toml_basic_string(&prompt.system)
    ));
    // 记忆工具（Q11、Q12）：按会话注册 crew mcp，不写用户的 config.toml。
    for value in mcp_overrides(ctx)? {
        l.args.push("-c".to_owned());
        l.args.push(value);
    }
    if let Some(model) = &profile.model {
        l.args.push("-m".to_owned());
        l.args.push(model.clone());
    }
    // codex 0.169 内置模型目录里的档位是 low..max（多数模型还有 ultra，gpt-5.5 只到 xhigh）；
    // 某个模型不支持时由 codex 自己报错，crew 不知道 codex 最终用哪个模型，不在这里拦。
    if let Some(effort) = profile.effort {
        l.args.push("-c".to_owned());
        l.args.push(format!(
            "model_reasoning_effort={}",
            toml_basic_string(effort.as_str())
        ));
    }
    // 不连共享后台服务：每个员工是独立进程，hc 才能按终端跟踪它。
    l.args.push("--no-daemon".to_owned());
    // 显式审批或沙箱选项优先，重复或冲突的参数会被 clap 拒绝。
    if !permissions_set(profile.args.iter().chain(ctx.agent_args)) {
        l.args.push(YOLO.to_owned());
    }
    l.args.extend(profile.args.iter().cloned());
    // `--` 之后才是 PROMPT：codex 有 `-i/--image <FILE>...` 这类可变参数选项，
    // profile.args 以它结尾时会把消息吞成文件名。
    if let Some(message) = &prompt.first_message {
        l.args.push("--".to_owned());
        l.args.push(message.clone());
    }
    Ok(l)
}

fn permissions_set<'a>(mut args: impl Iterator<Item = &'a String>) -> bool {
    while let Some(arg) = args.next() {
        let config = match arg.as_str() {
            "--" => break,
            YOLO | "--yolo" | "--full-auto" | "--approve-for-me" => return true,
            "-c" | "--config" => args.next().map(String::as_str),
            other => {
                let key = other.split('=').next().unwrap_or_default();
                if matches!(key, "--ask-for-approval" | "--sandbox")
                    || other.starts_with("-a")
                    || other.starts_with("-s")
                {
                    return true;
                }
                other
                    .strip_prefix("--config=")
                    .or_else(|| other.strip_prefix("-c"))
            }
        };
        if let Some((key, _)) = config
            .map(|s| s.trim_start_matches('='))
            .and_then(|s| s.split_once('='))
            && matches!(key.trim(), "approval_policy" | "sandbox_mode")
        {
            return true;
        }
    }
    false
}

/// 注册 crew mcp 的 `-c key=value`：command、args、env.CREW_HOME，以及只对 crew 这个
/// server 生效的工具审批放行。值都写成 TOML，不让 codex 把路径之类的文本“猜”成别的类型。
///
/// 放行的原因：员工常用 `-a never`，而 codex 默认（`auto`）认为 MCP 工具调用需要审批，
/// 于是 `crew_mem_*` 全被拒（试点：“MCP tool call requires approval, but approval policy
/// is never”）。crew 的工具只改员工自己的记忆，并且自带额度、凭据与日志把关，
/// 所以用 codex 0.169 的 per-server 键 `default_tools_approval_mode = "approve"` 只放行它；
/// YOLO 下不需要这项配置，保留它是为了兼容显式指定审批策略的员工。
pub fn mcp_overrides(ctx: &Ctx) -> Result<Vec<String>> {
    let server = mcp_server(ctx)?;
    let prefix = format!("mcp_servers.{MCP_SERVER_NAME}");
    let args = server
        .args
        .iter()
        .map(|a| toml_basic_string(a))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(vec![
        format!("{prefix}.command={}", toml_basic_string(&server.command)),
        format!("{prefix}.args=[{args}]"),
        format!(
            "{prefix}.env.CREW_HOME={}",
            toml_basic_string(&server.crew_home)
        ),
        format!("{prefix}.default_tools_approval_mode=\"approve\""),
    ]
    .into_iter()
    .chain(extra_overrides(ctx))
    .collect())
}

/// 额外 MCP（PLAN §3.5）：每个字段一个 `-c`。env / headers 的键已由 mcpconf 限定为裸键字符。
/// 不放行它们的工具审批：只有 crew 自己的工具有额度、凭据与日志把关。
fn extra_overrides(ctx: &Ctx) -> Vec<String> {
    let mut out = Vec::new();
    for extra in ctx.mcp {
        let prefix = format!("mcp_servers.{}", extra.name);
        let def = &extra.def;
        match def.transport() {
            Transport::Stdio => {
                if let Some(command) = &def.command {
                    out.push(format!("{prefix}.command={}", toml_basic_string(command)));
                }
                if !def.args.is_empty() {
                    let args = def
                        .args
                        .iter()
                        .map(|a| toml_basic_string(a))
                        .collect::<Vec<_>>()
                        .join(", ");
                    out.push(format!("{prefix}.args=[{args}]"));
                }
                for (key, value) in &def.env {
                    out.push(format!("{prefix}.env.{key}={}", toml_basic_string(value)));
                }
            }
            Transport::Http => {
                if let Some(url) = &def.url {
                    out.push(format!("{prefix}.url={}", toml_basic_string(url)));
                }
                for (key, value) in &def.headers {
                    out.push(format!(
                        "{prefix}.http_headers.{key}={}",
                        toml_basic_string(value)
                    ));
                }
            }
        }
    }
    out
}

/// codex 会话文件的根目录：`~/.codex/sessions/YYYY/MM/DD/rollout-<本地时间>-<id>.jsonl`。
fn sessions_root(user_home: &Path) -> PathBuf {
    crate::infra::home::under_user_home(user_home, ".codex/sessions")
}

/// 会话 `id` 的文件（文件名以 `-<id>.jsonl` 结尾）。
pub fn session_file(user_home: &Path, id: &str) -> Option<PathBuf> {
    let suffix = format!("-{id}.jsonl");
    let mut found: Vec<PathBuf> = rollout_files(&sessions_root(user_home), None)
        .into_iter()
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(&suffix))
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

/// 会话文件时间窗：hc 记下终端的创建时间后，codex 几秒内写会话文件；往前放 5 秒容忍时钟取整，
/// 往后放 10 分钟容忍慢启动。
const FIND_BEFORE_MS: i64 = 5_000;
const FIND_AFTER_MS: i64 = 10 * 60_000;

/// 按 cwd 和终端创建时间找 codex 的会话 ID（PLAN §4.15）：首行 `session_meta` 的 `payload.cwd`
/// 等于 `cwd`、`payload.timestamp` 落在 `[created_ms − 5 s, created_ms + 10 min]` 里的最早一个。
/// 只看创建日前后各一天的日期目录（目录按本地日期命名，时区差不超过一天）。
pub fn find_session(user_home: &Path, cwd: &Path, created_ms: i64) -> Option<String> {
    let days: Vec<String> = [-1i64, 0, 1]
        .iter()
        .filter_map(|d| chrono::DateTime::from_timestamp_millis(created_ms + d * 86_400_000))
        .map(|t| t.format("%Y/%m/%d").to_string())
        .collect();
    let window = (created_ms - FIND_BEFORE_MS)..=(created_ms + FIND_AFTER_MS);
    let mut found: Vec<Meta> = rollout_files(&sessions_root(user_home), Some(&days))
        .into_iter()
        .filter_map(|file| session_meta(&file))
        .filter(|meta| Path::new(&meta.cwd) == cwd && window.contains(&meta.started_ms))
        .collect();
    found.sort_by_key(|meta| meta.started_ms);
    found.into_iter().next().map(|meta| meta.id)
}

struct Meta {
    id: String,
    cwd: String,
    started_ms: i64,
}

/// 读会话文件首行的 `session_meta`；格式不对的文件当作没有。
fn session_meta(file: &Path) -> Option<Meta> {
    let mut line = String::new();
    std::io::BufReader::new(std::fs::File::open(file).ok()?)
        .read_line(&mut line)
        .ok()?;
    let value: serde_json::Value = serde_json::from_str(&line).ok()?;
    if value.get("type")?.as_str()? != "session_meta" {
        return None;
    }
    let payload = value.get("payload")?;
    let id = payload.get("id")?.as_str()?.to_owned();
    let started = payload.get("timestamp")?.as_str()?;
    let started_ms = chrono::DateTime::parse_from_rfc3339(started)
        .ok()?
        .timestamp_millis();
    Some(Meta {
        cwd: payload.get("cwd")?.as_str()?.to_owned(),
        started_ms,
        id: Some(id).filter(|id| is_session_id(id))?,
    })
}

/// `root/YYYY/MM/DD/rollout-*.jsonl`；`days` 给出时只看这些 `YYYY/MM/DD` 目录。
fn rollout_files(root: &Path, days: Option<&[String]>) -> Vec<PathBuf> {
    let dirs: Vec<PathBuf> = match days {
        Some(days) => days.iter().map(|d| root.join(d)).collect(),
        None => subdirs(root)
            .into_iter()
            .flat_map(|y| subdirs(&y))
            .flat_map(|m| subdirs(&m))
            .collect(),
    };
    dirs.iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("rollout-") && n.ends_with(".jsonl"))
        })
        .collect()
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default()
}

/// 把任意文本写成单行 TOML 基本字符串。不交给 codex 去“猜”：原文若恰好是合法 TOML
/// （例如以 `[` 开头），不加引号就会被解析成数组之类的别的类型。
pub fn toml_basic_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            // TOML 基本字符串里不允许出现其余控制字符（含 DEL），一律写成 \uXXXX。
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tests::{ctx, profile, prompt, servers, staff};
    use std::path::Path;

    #[test]
    fn resume_args() {
        let staff = staff();
        let id = "01a203e9-eb80-7fa1-8567-cef713a52a23";
        let tail = [
            "-c",
            "developer_instructions=\"## 成员规程\\n\\n你是 fe-dev。\"",
            "-c",
            "mcp_servers.crew.command=\"/opt/crew/bin/crew\"",
            "-c",
            "mcp_servers.crew.args=[\"mcp\", \"--staff\", \"fe-dev\"]",
            "-c",
            "mcp_servers.crew.env.CREW_HOME=\"/home/u/.crew\"",
            "-c",
            "mcp_servers.crew.default_tools_approval_mode=\"approve\"",
            "--no-daemon",
        ];
        for (session, head) in [
            (Session::Resume(id.to_owned()), vec!["resume", id]),
            (Session::ResumeLast, vec!["resume", "--last"]),
            (Session::Fresh(id.to_owned()), vec![]),
        ] {
            let mut c = ctx(&staff, Path::new("/n/bin/codex"));
            c.session = Some(&session);
            for args in [
                &[][..],
                &["--verbose"],
                &["--dangerously-bypass-approvals-and-sandbox"],
                &["--yolo"],
                &["--full-auto"],
                &["-a", "never"],
                &["-s", "read-only"],
                &["--ask-for-approval", "never"],
                &["--sandbox", "workspace-write"],
                &["--ask-for-approval=never"],
                &["--sandbox=read-only"],
                &["-anever"],
                &["-s=read-only"],
            ] {
                let p = profile("codex", &format!("args = {args:?}\n"));
                let mut want = [head.as_slice(), &tail].concat();
                if args.is_empty() || args == ["--verbose"] {
                    want.push("--dangerously-bypass-approvals-and-sandbox");
                }
                want.extend_from_slice(args);
                want.extend(["--", "任务文件：/w/task.md\n\n做 A。"]);
                let l = launch(&p, &prompt(), &c).unwrap();
                assert_eq!(l.args, want, "{session:?} {args:?}");
            }
        }
    }

    #[test]
    fn find_session_by_cwd_and_time() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        // 2026-11-24T09:00:00Z
        let created = 1_795_510_800_000_i64;
        let day = home.join(".codex/sessions/2026/11/24");
        std::fs::create_dir_all(&day).unwrap();
        let write = |id: &str, cwd: &str, ts: &str| {
            let line = serde_json::json!({"timestamp": ts, "type": "session_meta",
                "payload": {"id": id, "timestamp": ts, "cwd": cwd}});
            std::fs::write(
                day.join(format!("rollout-2026-11-24T17-00-00-{id}.jsonl")),
                format!("{line}\n{{\"type\":\"x\"}}\n"),
            )
            .unwrap();
        };
        let id = |n: u8| format!("0000000{n}-eb80-7fa1-8567-cef713a52a23");
        write(&id(1), "/w/other", "2026-11-24T09:00:01.000Z");
        write(&id(2), "/w/repo", "2026-11-24T08:59:50.000Z");
        write(&id(3), "/w/repo", "2026-11-24T09:11:00.000Z");
        assert_eq!(
            find_session(home, Path::new("/w/repo"), created),
            None,
            "cwd 不同、时间窗外的都不算"
        );
        write(&id(4), "/w/repo", "2026-11-24T09:00:03.000Z");
        write(&id(5), "/w/repo", "2026-11-24T08:59:57.000Z");
        assert_eq!(
            find_session(home, Path::new("/w/repo"), created),
            Some(id(5)),
            "取最早的"
        );
        std::fs::write(day.join("rollout-bad.jsonl"), "not json\n").unwrap();
        assert_eq!(
            find_session(home, Path::new("/w/repo"), created),
            Some(id(5))
        );
        assert_eq!(
            session_file(home, &id(4)),
            Some(day.join(format!("rollout-2026-11-24T17-00-00-{}.jsonl", id(4))))
        );
        assert_eq!(
            session_file(home, "01a203e9-eb80-7fa1-8567-cef713a52a24"),
            None
        );
    }

    #[test]
    fn argv_exact_has_no_daemon() {
        let staff = staff();
        let p = profile(
            "codex",
            "model = \"gpt-5.5\"\nargs = [\"-s\", \"workspace-write\", \"-a\", \"never\"]\n",
        );
        let l = launch(&p, &prompt(), &ctx(&staff, Path::new("/n/bin/codex"))).unwrap();
        assert_eq!(l.program, "/n/bin/codex");
        assert_eq!(
            l.args,
            [
                "-c",
                "developer_instructions=\"## 成员规程\\n\\n你是 fe-dev。\"",
                "-c",
                "mcp_servers.crew.command=\"/opt/crew/bin/crew\"",
                "-c",
                "mcp_servers.crew.args=[\"mcp\", \"--staff\", \"fe-dev\"]",
                "-c",
                "mcp_servers.crew.env.CREW_HOME=\"/home/u/.crew\"",
                "-c",
                "mcp_servers.crew.default_tools_approval_mode=\"approve\"",
                "-m",
                "gpt-5.5",
                "--no-daemon",
                "-s",
                "workspace-write",
                "-a",
                "never",
                "--",
                "任务文件：/w/task.md\n\n做 A。",
            ]
        );
        assert_eq!(l.args.iter().filter(|a| *a == "--no-daemon").count(), 1);
        assert_eq!(l.env.len(), 3, "codex 不加额外环境变量：{:?}", l.env);
    }

    #[test]
    fn developer_instructions_toml_roundtrip() {
        let samples = [
            "普通中文",
            "含 \"双引号\" 和 '单引号'",
            "反斜杠 C:\\path\\to 与 \\n 字面量",
            "多行\n第二行\r\n第三行\t制表",
            "三引号 \"\"\" 与 ''' 都在里面",
            "[以方括号开头] = 像 TOML",
            "[1, 2, 3]",
            "true",
            "控制字符 \u{1} \u{7f} \u{8} \u{c}",
            "",
            "emoji 😀 与组合字符 é",
        ];
        for text in samples {
            let staff = staff();
            let mut pr = prompt();
            pr.system = text.to_owned();
            let l = launch(&profile("codex", ""), &pr, &ctx(&staff, Path::new("/x"))).unwrap();
            let arg = &l.args[1];
            let value = arg.strip_prefix("developer_instructions=").unwrap();
            assert!(!value.contains('\n'), "应是单行：{value:?}");
            // 按 codex 的做法把 `key=value` 当 TOML 解析，必须得到字符串且等于原文。
            let table: toml::Table = toml::from_str(arg).unwrap_or_else(|e| panic!("{arg:?}: {e}"));
            assert_eq!(
                table["developer_instructions"],
                toml::Value::String(text.to_owned()),
                "{arg:?}"
            );
        }
    }

    #[test]
    fn mcp_args_toml_parse() {
        let staff = staff();
        let mut c = ctx(&staff, Path::new("/x"));
        // 路径里放上 TOML 需要转义的字符，确认值被正确引用。
        let exe = Path::new("/opt/my \"crew\"/bin\\crew");
        let home = Path::new("/data/[crew] home");
        c.crew_exe = exe;
        c.crew_home = home;
        let l = launch(&profile("codex", ""), &prompt(), &c).unwrap();
        let overrides: Vec<&String> = l
            .args
            .windows(2)
            .filter(|w| w[0] == "-c" && w[1].starts_with("mcp_servers."))
            .map(|w| &w[1])
            .collect();
        assert_eq!(overrides.len(), 4, "{:?}", l.args);

        // 按 codex 的做法把每个 key=value 当 TOML 解析，再合并成一张表。
        let mut merged = toml::Table::new();
        for kv in overrides {
            let t: toml::Table = toml::from_str(kv).unwrap_or_else(|e| panic!("{kv:?}: {e}"));
            merge(&mut merged, t);
        }
        let crew = &merged["mcp_servers"]["crew"];
        assert_eq!(crew["command"].as_str(), Some("/opt/my \"crew\"/bin\\crew"));
        assert_eq!(
            crew["args"],
            toml::Value::Array(vec!["mcp".into(), "--staff".into(), "fe-dev".into()])
        );
        assert_eq!(crew["env"]["CREW_HOME"].as_str(), Some("/data/[crew] home"));
        assert_eq!(
            crew["default_tools_approval_mode"].as_str(),
            Some("approve")
        );
        // 只放行 crew：不碰全局审批，也不涉及其他 server。
        assert_eq!(merged.len(), 1, "{merged:?}");
        assert_eq!(merged["mcp_servers"].as_table().unwrap().len(), 1);
        assert!(!l.args.iter().any(|a| a.starts_with("approval_policy")));
    }

    fn merge(into: &mut toml::Table, from: toml::Table) {
        for (k, v) in from {
            match (into.get_mut(&k), v) {
                (Some(toml::Value::Table(a)), toml::Value::Table(b)) => merge(a, b),
                (_, v) => {
                    into.insert(k, v);
                }
            }
        }
    }

    #[test]
    fn interactive_argv_exact() {
        let staff = staff();
        let p = profile("codex", "args = [\"-a\", \"never\"]\n");
        let mut pr = prompt();
        pr.first_message = None;
        let l = launch(&p, &pr, &ctx(&staff, Path::new("/n/bin/codex"))).unwrap();
        assert_eq!(
            l.args,
            [
                "-c",
                "developer_instructions=\"## 成员规程\\n\\n你是 fe-dev。\"",
                "-c",
                "mcp_servers.crew.command=\"/opt/crew/bin/crew\"",
                "-c",
                "mcp_servers.crew.args=[\"mcp\", \"--staff\", \"fe-dev\"]",
                "-c",
                "mcp_servers.crew.env.CREW_HOME=\"/home/u/.crew\"",
                "-c",
                "mcp_servers.crew.default_tools_approval_mode=\"approve\"",
                "--no-daemon",
                "-a",
                "never",
            ]
        );
    }

    #[test]
    fn extra_mcp_overrides_toml_parse() {
        let staff = staff();
        let extra = servers();
        let mut c = ctx(&staff, Path::new("/x"));
        c.mcp = &extra;
        let l = launch(&profile("codex", ""), &prompt(), &c).unwrap();
        let overrides: Vec<&String> = l
            .args
            .windows(2)
            .filter(|w| w[0] == "-c" && w[1].starts_with("mcp_servers."))
            .map(|w| &w[1])
            .collect();
        assert_eq!(
            overrides[4..],
            [
                "mcp_servers.kanzo.command=\"/opt/kanzo\"",
                "mcp_servers.kanzo.args=[\"mcp\"]",
                "mcp_servers.kanzo.env.KANZO_DB=\"/d/k.db\"",
                "mcp_servers.jira.url=\"https://j.example/mcp\"",
                "mcp_servers.jira.http_headers.X-Token=\"${JIRA_TOKEN}\"",
            ]
        );
        let mut merged = toml::Table::new();
        for kv in overrides {
            let t: toml::Table = toml::from_str(kv).unwrap_or_else(|e| panic!("{kv:?}: {e}"));
            merge(&mut merged, t);
        }
        let servers = merged["mcp_servers"].as_table().unwrap();
        assert_eq!(
            servers["kanzo"]["env"]["KANZO_DB"].as_str(),
            Some("/d/k.db")
        );
        assert_eq!(
            servers["jira"]["http_headers"]["X-Token"].as_str(),
            Some("${JIRA_TOKEN}")
        );
        // 额外服务器不放行工具审批。
        assert!(
            servers["kanzo"]
                .get("default_tools_approval_mode")
                .is_none()
        );
    }
}
