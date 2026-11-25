use crew::infra::home::{CrewHome, StaffName};
use crew::infra::project::Project;
use crew::staff;
use crew::view::{self, agent_name, scope_name};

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
    let staff = staff::available(&home, &project)?;

    match requested {
        None => {
            if json {
                print_json(&view::list_json(&staff))?;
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
            let entry = staff::find(&staff, &name, &project)?;
            if json {
                print_json(&view::detail_json(&home, &project, entry)?)?;
            } else {
                let handoff = entry.paths.handoff(project.key())?;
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
                if handoff.is_file() {
                    println!("交接：有（{}）", home.relative(&handoff));
                } else {
                    println!("交接：无");
                }
            }
        }
    }
    Ok(())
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
