use crew::home::{CrewHome, StaffName, StaffPaths};
use crew::memory::Memory;
use crew::profile::{Agent, Profile, Scope};
use crew::project::Project;
use serde_json::json;

struct Available {
    profile: Profile,
    paths: StaffPaths,
    memory: Memory,
}

pub fn run(name: Option<&str>, json: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let cwd = std::env::current_dir().map_err(|e| {
        crew::Error::io(
            "读取当前目录",
            std::path::Path::new("."),
            e,
            "切换到一个存在的目录后重试",
        )
    })?;
    let project = Project::detect(&cwd)?;
    if let Some(warning) = project.warning() {
        eprintln!("{warning}");
    }

    let requested = name.map(StaffName::parse).transpose()?;
    let mut staff = Vec::new();
    for (profile_path, profile) in Profile::load_all(&home)? {
        let Ok(profile) = profile else { continue };
        if !profile.available_in(&project) {
            continue;
        }
        let dir_name = profile_path
            .parent()
            .and_then(|dir| dir.file_name())
            .and_then(|dir| dir.to_str())
            .unwrap_or(&profile.name);
        let Ok(staff_name) = StaffName::parse(dir_name) else {
            continue;
        };
        let paths = home.staff(&staff_name);
        let memory = Memory::load(&paths.memory_toml())?;
        staff.push(Available {
            profile,
            paths,
            memory,
        });
    }

    match requested {
        None => {
            if json {
                let rows: Vec<_> = staff
                    .iter()
                    .map(|entry| {
                        json!({
                            "name": entry.profile.name,
                            "title": entry.profile.title,
                            "agent": agent_name(entry.profile.agent),
                            "scope": scope_name(entry.profile.scope),
                            "memory_entries": entry.memory.entries.len(),
                        })
                    })
                    .collect();
                print_json(&serde_json::Value::Array(rows))?;
            } else {
                for entry in &staff {
                    println!(
                        "{}\t{}\t{}\t{}\t{}",
                        entry.profile.name,
                        entry.profile.title,
                        agent_name(entry.profile.agent),
                        scope_name(entry.profile.scope),
                        entry.memory.entries.len()
                    );
                }
            }
        }
        Some(name) => {
            let Some(entry) = staff
                .iter()
                .find(|entry| entry.profile.name == name.as_str())
            else {
                return Err(crew::Error::not_found(
                    format!("员工 {name} 在 {} 不可用", project.cwd().display()),
                    "用 crew staff 查看本目录可用的员工，或在 profile.toml 的 projects 里加上这个路径",
                ));
            };
            let handoff = entry.paths.handoff(project.key())?;
            let has_handoff = handoff.is_file();
            let handoff_file = handoff
                .strip_prefix(home.root())
                .unwrap_or(&handoff)
                .display()
                .to_string();

            if json {
                let profile = &entry.profile;
                print_json(&json!({
                    "name": profile.name,
                    "title": profile.title,
                    "agent": agent_name(profile.agent),
                    "model": profile.model,
                    "reviews_to": profile.reviews_to,
                    "scope": scope_name(profile.scope),
                    "projects": profile.projects,
                    "skills": profile.skills,
                    "args": profile.args,
                    "memory_entries": entry.memory.entries.len(),
                    "memory_chars": entry.memory.quota().chars,
                    "handoff": has_handoff,
                    "handoff_file": has_handoff.then_some(handoff_file),
                }))?;
            } else {
                let profile = &entry.profile;
                println!("员工：{}", profile.name);
                println!("头衔：{}", profile.title);
                println!("agent：{}", agent_name(profile.agent));
                if let Some(model) = &profile.model {
                    println!("model：{model}");
                }
                if let Some(reviews_to) = &profile.reviews_to {
                    println!("reviews_to：{reviews_to}");
                }
                println!("scope：{}", scope_name(profile.scope));
                println!("projects：{}", join_or_none(&profile.projects));
                println!("skills：{}", join_or_none(&profile.skills));
                println!("args：{}", join_or_none(&profile.args));
                println!(
                    "记忆：{} 条 / {} 字",
                    entry.memory.entries.len(),
                    entry.memory.quota().chars
                );
                if has_handoff {
                    println!("交接：有（{handoff_file}）");
                } else {
                    println!("交接：无");
                }
            }
        }
    }
    Ok(())
}

fn agent_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Pi => "pi",
        Agent::Claude => "claude",
        Agent::Codex => "codex",
    }
}

fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Global => "global",
        Scope::Project => "project",
    }
}

fn join_or_none(items: &[String]) -> String {
    if items.is_empty() {
        "（无）".to_owned()
    } else {
        items.join(", ")
    }
}

fn print_json(value: &serde_json::Value) -> crew::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(|e| {
        crew::Error::invalid(
            format!("序列化 JSON 失败：{e}"),
            "这是 crew 的内部错误，请带上触发它的命令报告问题",
        )
    })?;
    println!("{text}");
    Ok(())
}
