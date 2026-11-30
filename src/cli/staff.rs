use crew::infra::home::{CrewHome, StaffName};
use crew::infra::project::Project;
use crew::staff;
use crew::view::{self, scope_name};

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
                super::print_json(&view::list_json(&staff))?;
            } else {
                let mut table = crew::view::table::Table::new();
                for entry in &staff {
                    table.push([
                        entry.profile.name.to_string(),
                        entry.profile.title.clone(),
                        entry.profile.agent.name().to_owned(),
                        scope_name(entry.profile.scope).to_owned(),
                        entry.memory.entries.len().to_string(),
                    ]);
                }
                print!("{}", table.render());
            }
        }
        Some(name) => {
            let entry = staff::find(&staff, &name, &project)?;
            if json {
                super::print_json(&view::detail_json(entry))?;
            } else {
                let profile = &entry.profile;
                println!("name: {}", profile.name);
                println!("title: {}", profile.title);
                println!("agent: {}", profile.agent.name());
                if let Some(model) = &profile.model {
                    println!("model: {model}");
                }
                if let Some(effort) = profile.effort {
                    println!("effort: {}", effort.as_str());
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
