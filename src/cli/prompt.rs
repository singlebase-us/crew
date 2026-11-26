//! `crew prompt [--write] [--json]`：列出（或重写）直接 `pi --commander` 读的预渲染提示（PLAN §4.20 第三步）。

use crew::infra::home::CrewHome;
use crew::launch::commander_prompt::{self, Listed};
use serde_json::json;

pub fn run(write: bool, json: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let mut failures = Vec::new();
    if write {
        super::session::check_write("prompt --write")?;
        let refreshed = commander_prompt::refresh_all(&home);
        for warning in &refreshed.warnings {
            eprintln!("{warning}");
        }
        failures = refreshed.failures;
    }
    let listed = commander_prompt::list(&home)?;
    if json {
        let text = serde_json::to_string_pretty(&json!({ "prompts": listed }))
            .map_err(crew::view::json_error)?;
        println!("{text}");
    } else if listed.is_empty() {
        eprintln!(
            "crew: no pre-rendered Commander prompt in {}\nhint: run crew prompt --write; only staff with role = \"commander\" get one",
            commander_prompt::prompts_dir(&home).display()
        );
    } else {
        for item in &listed {
            println!("{}", line(item));
        }
    }
    // 渲染失败的条目已写进 index.json；退出码 1，错误与 crew run 的拒绝同文（指向超限的那一段）。
    let mut failures = failures.into_iter();
    match failures.next() {
        Some(first) => {
            for other in failures {
                eprintln!("{}", other.render());
            }
            Err(first)
        }
        None => Ok(()),
    }
}

/// 一份一行：`<员工> <项目根或 (no project)> <状态>`。
fn line(item: &Listed) -> String {
    let root = item
        .root
        .as_ref()
        .map_or_else(|| "(no project)".to_owned(), |r| r.display().to_string());
    let state = match (&item.error, item.chars) {
        (Some(error), _) => format!("not rendered: {error}"),
        (None, Some(chars)) if item.stale.is_empty() => format!("{chars} chars"),
        (None, chars) => format!(
            "{} chars, stale: {}",
            chars.unwrap_or(0),
            item.stale.join("; ")
        ),
    };
    format!("{}  {root}  {state}", item.staff)
}
