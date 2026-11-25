//! 会话：ID 的形状、从 hc 记录的 argv 取 ID、在用户数据目录里找会话文件（PLAN §4.15、§4.17）。

use super::{AgentKind, codex, transcript};
use std::path::{Path, PathBuf};

/// 上岗时怎么处理 agent 的会话（PLAN §4.15）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Session {
    /// 用 crew 预设的 ID 新开（pi、claude 派活）。
    Fresh(String),
    /// 接回这个 ID 的会话（`crew revive`）。
    Resume(String),
    /// 接回同 cwd 最近的会话：codex 找不到会话文件时的退路。
    ResumeLast,
}

impl Session {
    /// 会话 ID；`ResumeLast` 没有。
    pub fn id(&self) -> Option<&str> {
        match self {
            Session::Fresh(id) | Session::Resume(id) => Some(id),
            Session::ResumeLast => None,
        }
    }
}

/// 会话 ID 只接受 UUID 的字符形状（36 个十六进制数字和连字符）：它会拼进文件名去找会话文件，
/// 不能带路径分隔符或通配。pi、claude 用 crew 生成的 v4，codex 自己生成 v7，都是这个形状。
pub fn is_session_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// 从 hc 记录的 argv 里取会话 ID：pi、claude 上岗时的 `--session-id <id>`，或 revive 过的
/// `--session <id>`（pi）、`--resume <id>`（claude）。label 被删掉时的后备。
pub fn session_from_argv(argv: &[String]) -> Option<String> {
    argv.windows(2)
        .find(|w| matches!(w[0].as_str(), "--session-id" | "--session" | "--resume"))
        .map(|w| w[1].clone())
        .filter(|id| is_session_id(id))
}

impl AgentKind {
    /// 能否在上岗时预设会话 ID：codex 不能（PLAN §4.15）。
    pub fn presets_session(self) -> bool {
        matches!(self, AgentKind::Pi | AgentKind::Claude)
    }

    /// 会话 `id` 在磁盘上的文件；没有时返回 `None`。目录写死在用户 home 下（同 DESIGN 第 11 条），
    /// 不跟随 `PI_CODING_AGENT_SESSION_DIR`、`CLAUDE_CONFIG_DIR`、`CODEX_HOME`。
    pub fn session_file(self, user_home: &Path, id: &str) -> Option<PathBuf> {
        if !is_session_id(id) {
            return None;
        }
        match self {
            // ~/.pi/agent/sessions/<cwd 编码>/<时间>_<id>.jsonl
            AgentKind::Pi => find_file_in_subdirs(
                &crate::infra::home::under_user_home(user_home, ".pi/agent/sessions"),
                |name| name.ends_with(&format!("_{id}.jsonl")),
            ),
            // ~/.claude/projects/<cwd 编码>/<id>.jsonl
            AgentKind::Claude => find_file_in_subdirs(
                &crate::infra::home::under_user_home(user_home, ".claude/projects"),
                |name| name == format!("{id}.jsonl"),
            ),
            AgentKind::Codex => codex::session_file(user_home, id),
        }
    }
}

impl AgentKind {
    /// 这个 agent 的全部会话文件（协作图按 cwd 猜会话时的候选，PLAN §4.17），不读内容。
    /// 目录同 [`AgentKind::session_file`]；读不了的目录当作没有。
    pub fn session_files(self, user_home: &Path) -> Vec<PathBuf> {
        let in_subdirs = |rel: &str| -> Vec<PathBuf> {
            let root = crate::infra::home::under_user_home(user_home, rel);
            list_dir(&root)
                .into_iter()
                .filter(|p| p.is_dir())
                .flat_map(|dir| list_dir(&dir))
                .filter(|p| p.extension().is_some_and(|e| e == "jsonl") && p.is_file())
                .collect()
        };
        match self {
            AgentKind::Pi => in_subdirs(".pi/agent/sessions"),
            AgentKind::Claude => in_subdirs(".claude/projects"),
            AgentKind::Codex => codex::session_files(user_home),
        }
    }

    /// 会话文件的一行交给对应格式的解析（PLAN §4.17）。
    pub fn transcript_line(self, line: &str) -> transcript::Line {
        match self {
            AgentKind::Pi => transcript::pi::parse_line(line),
            AgentKind::Claude => transcript::claude::parse_line(line),
            AgentKind::Codex => transcript::codex::parse_line(line),
        }
    }
}

fn list_dir(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|it| it.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default()
}

/// `root` 的直接子目录里第一个名字满足 `matches` 的文件。读不了的目录当作没有。
fn find_file_in_subdirs(root: &Path, matches: impl Fn(&str) -> bool) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs.into_iter().find_map(|dir| {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(&matches))
            .filter(|p| p.is_file())
            .collect();
        files.sort();
        files.into_iter().next()
    })
}
