mod profile;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use profile::Profile;
use std::path::PathBuf;

/// crew: self-hosted agent staff manager, the team layer of herdr.
#[derive(Parser)]
#[command(name = "crew", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List staff available in the current directory, or show one
    Staff { name: Option<String> },
    /// Check the data directory
    Lint,
    /// Supported coding agents and what each one can do
    Agents,
}

fn crew_home() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("CREW_HOME") {
        return Ok(PathBuf::from(dir));
    }
    Ok(dirs::home_dir().context("no home directory")?.join(".crew"))
}

fn load_staff() -> Result<Vec<(PathBuf, Result<Profile>)>> {
    let dir = crew_home()?.join("staff");
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else { return Ok(out) };
    for entry in entries.flatten() {
        let path = entry.path().join("profile.toml");
        if path.is_file() {
            out.push((path.clone(), Profile::load(&path)));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Staff { name } => {
            let cwd = std::env::current_dir()?;
            let staff: Vec<Profile> = load_staff()?
                .into_iter()
                .filter_map(|(_, p)| p.ok())
                .filter(|p| p.available_in(&cwd))
                .collect();
            match name {
                None => {
                    for p in &staff {
                        println!("{}\t{}\t{:?}\t{:?}", p.name, p.title, p.agent, p.scope);
                    }
                }
                Some(name) => {
                    let Some(p) = staff.iter().find(|p| p.name == name) else {
                        bail!("no staff named {name} available in {}", cwd.display());
                    };
                    println!("{p:#?}");
                }
            }
        }
        Command::Lint => {
            let mut bad = 0;
            for (path, p) in load_staff()? {
                if let Err(e) = p {
                    bad += 1;
                    eprintln!("{}: {e:#}", path.display());
                }
            }
            if bad > 0 {
                bail!("{bad} profile(s) failed");
            }
            println!("lint ok");
        }
        Command::Agents => {
            println!("pi\tsystem prompt, fixed skills, runtime prompt/tool changes (extension)");
            println!("claude\tsystem prompt, fixed skills (plugin dir)");
            println!("codex\tsystem prompt only; no fixed skills");
        }
    }
    Ok(())
}
