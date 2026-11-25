use crew::infra::home::{CrewHome, StaffName};
use crew::infra::project::Project;
use crew::staff;
use crew::view::{self, agent_name, scope_name};

pub fn run(name: Option<&str>, json: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let cwd = std::env::current_dir().map_err(|e| {
        crew::Error::io(
            "read the current directory",
            std::path::Path::new("."),
            e,
            "change to a directory that exists and retry",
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
                println!("name: {}", profile.name);
                println!("title: {}", profile.title);
                println!("agent: {}", agent_name(profile.agent));
                if let Some(model) = &profile.model {
                    println!("model: {model}");
                }
                if let Some(reviews_to) = &profile.reviews_to {
                    println!("reviews_to: {reviews_to}");
                }
                println!("scope: {}", scope_name(profile.scope));
                println!("projects: {}", join_or_none(&profile.projects));
                println!("skills: {}", join_or_none(&profile.skills));
                println!("args: {}", join_or_none(&profile.args));
                println!(
                    "memory: {} entries / {} characters",
                    entry.memory.entries.len(),
                    entry.memory.quota().chars
                );
                if handoff.is_file() {
                    println!("handoff: yes ({})", home.relative(&handoff));
                } else {
                    println!("handoff: none");
                }
            }
        }
    }
    Ok(())
}

fn join_or_none(items: &[String]) -> String {
    if items.is_empty() {
        "(none)".to_owned()
    } else {
        items.join(", ")
    }
}

fn print_json(value: &serde_json::Value) -> crew::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(|e| {
        crew::Error::invalid(
            format!("failed to serialize JSON: {e}"),
            "internal crew error; report it with the command you ran",
        )
    })?;
    println!("{text}");
    Ok(())
}
