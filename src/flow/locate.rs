//! 定位会话文件：locate()/head_cwd/modified_ms

use super::activity::{ActivityInput, Limits};
use super::nodes::NodeRef;
use super::reader::head_record;
use super::{list, str_field};
use crate::agent::AgentKind;
use crate::hc::TerminalInfo;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Location {
    Found {
        file: PathBuf,
        matched: &'static str,
        by: &'static str,
    },
    None {
        hint: String,
        at_ms: i64,
    },
}

/// 定位会话文件（PLAN §4.17「定位顺序」）。
pub(super) fn locate(
    agent: AgentKind,
    node: &NodeRef,
    info: Option<&TerminalInfo>,
    input: &ActivityInput<'_>,
    limits: &Limits,
) -> Location {
    let none = |hint: String| Location::None {
        hint,
        at_ms: input.now_ms,
    };
    let Some(home) = input.user_home else {
        return none(
            "找不到用户 home，无法读 agent 的会话文件；设置 HOME 后重启 crew serve".to_owned(),
        );
    };
    let Some(info) = info else {
        return none(match node.present {
            Some(true) => format!(
                "hc get {} 失败，拿不到这个终端的 label 和 cwd；60 秒后重试",
                node.address
            ),
            _ => "组头终端不在 hc ls --all 里，拿不到它的 cwd".to_owned(),
        });
    };
    let id = info
        .label("crew.session")
        .filter(|id| crate::agent::is_session_id(id))
        .map(str::to_owned)
        .or_else(|| crate::agent::session_from_argv(&info.argv));
    if let Some(id) = id {
        return match agent.session_file(home, &id) {
            Some(file) => Location::Found {
                file,
                matched: "exact",
                by: "label",
            },
            None => none(format!(
                "会话 {id} 的文件还没找到（agent 可能还没写第一条消息）；60 秒后重试"
            )),
        };
    }
    let (Some(cwd), Some(created_ms)) = (info.cwd.as_deref(), info.created_ms) else {
        return none("hc get 没有给出 cwd 或创建时间，无法按目录找会话".to_owned());
    };
    let name = agent.name();
    if agent == AgentKind::Codex {
        let ids = crate::agent::codex::find_sessions(home, Path::new(cwd), created_ms);
        match ids.as_slice() {
            [id] => {
                if let Some(file) = agent.session_file(home, id) {
                    return Location::Found {
                        file,
                        matched: "exact",
                        by: "codex_window",
                    };
                }
            }
            [] => {}
            many => {
                return none(format!(
                    "这个实例没有 crew.session label，同目录有 {} 个 codex 会话，不猜",
                    many.len()
                ));
            }
        }
    }
    let since = created_ms - 5_000;
    let candidates: Vec<PathBuf> = agent
        .session_files(home)
        .into_iter()
        .filter(|path| modified_ms(path).is_some_and(|m| m >= since))
        .filter(|path| {
            head_cwd(path, agent, limits.head).is_some_and(|c| Path::new(&c) == Path::new(cwd))
        })
        .collect();
    let Some(all) = input.all else {
        return none("hc ls --json --all 失败，无法确认同目录只有一个终端，不猜".to_owned());
    };
    let same_dir = list(all, "terminals")
        .iter()
        .filter(|t| str_field(t, "state") == Some("live"))
        .filter(|t| str_field(t, "agent").and_then(AgentKind::from_hc_agent) == Some(agent))
        .filter(|t| str_field(t, "cwd").is_some_and(|c| Path::new(c) == Path::new(cwd)))
        .count();
    match (candidates.as_slice(), same_dir) {
        ([file], 1) => Location::Found {
            file: file.clone(),
            matched: "guess",
            by: "cwd",
        },
        ([], _) => none(format!(
            "这个实例没有 crew.session label，{cwd} 下没有它启动之后写过的 {name} 会话"
        )),
        ([_], n) => none(format!(
            "这个实例没有 crew.session label，{cwd} 下有 {n} 个 {name} 终端，不猜"
        )),
        (many, _) => none(format!(
            "这个实例没有 crew.session label，同目录有 {} 个 {name} 会话，不猜",
            many.len()
        )),
    }
}

pub(super) fn modified_ms(path: &Path) -> Option<i64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

/// 会话文件头里记录的 cwd；读不了当作没有。
fn head_cwd(path: &Path, agent: AgentKind, head: u64) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    head_record(&mut file, agent, head, |r| r.cwd.is_some())
        .ok()
        .flatten()
        .and_then(|r| r.cwd)
}
