use crew::handoff::Written;
use crew::infra::home::{CrewHome, StaffName};
use crew::infra::project::Project;
use std::io::Read;
use std::path::Path;

pub fn run(staff: &str, from: &str, cwd: Option<&Path>, json: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let name = StaffName::parse(staff)?;
    let cwd = match cwd {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().map_err(|e| {
            crew::Error::io(
                "read the current directory",
                Path::new("."),
                e,
                "change to a directory that exists and retry, or pass --cwd",
            )
        })?,
    };
    let project = Project::detect(&cwd)?;
    if let Some(warning) = project.warning() {
        eprintln!("{warning}");
    }
    let source = read_source(from)?;
    let written = crew::handoff::save(&home, &name, &project, &source)?;
    emit(&written, project.key(), json)
}

fn read_source(from: &str) -> crew::Result<String> {
    if from == "-" {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text).map_err(|e| {
            crew::Error::io(
                "read",
                Path::new("stdin"),
                e,
                "check that stdin is UTF-8 text, or read the handoff from a file with --from <file>",
            )
        })?;
        return Ok(text);
    }
    std::fs::read_to_string(from).map_err(|e| {
        crew::Error::io(
            "read",
            Path::new(from),
            e,
            "check that the --from path exists and is readable, or read from stdin with --from -",
        )
    })
}

fn emit(written: &Written, project_key: &str, json: bool) -> crew::Result<()> {
    if json {
        let value = crew::view::handoff_written_json(written, project_key);
        let text = serde_json::to_string_pretty(&value).map_err(|e| {
            crew::Error::invalid(
                format!("failed to serialize JSON: {e}"),
                "internal crew error; report it with the command you ran",
            )
        })?;
        println!("{text}");
        return Ok(());
    }

    if let Some(path) = &written.path {
        let rotated = written
            .prev
            .as_ref()
            .map(|prev| format!(", old file rotated to {}", prev.display()))
            .unwrap_or_default();
        println!(
            "wrote {} (project={}, {} characters{})",
            path.display(),
            project_key,
            written.chars,
            rotated
        );
    } else if let Some(prev) = &written.prev {
        println!(
            "cleared the handoff for project {project_key} (old file rotated to {})",
            prev.display()
        );
    } else {
        println!("no handoff to clear: nothing written");
    }
    Ok(())
}
