use crew::infra::home::CrewHome;
use crew::launch::accept::Accepted;
use std::path::Path;

pub fn run(address: &str, report: &Path, json: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let accepted = crew::launch::accept::accept(&home, address, report)?;
    if let Some(warning) = accepted.project.warning() {
        eprintln!("{warning}");
    }
    emit(&accepted, json)?;
    // 东西都写了，结论不是 PASS 时用退出码 1 让调用方停下：不能当 PASS 合并。
    match accepted.not_pass_error() {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

fn emit(accepted: &Accepted, json: bool) -> crew::Result<()> {
    if json {
        let value = accepted.json();
        let text = serde_json::to_string_pretty(&value).map_err(crew::view::json_error)?;
        println!("{text}");
        return Ok(());
    }
    let verdict = accepted.verdict().as_str();
    let mark = if accepted.is_pass() {
        verdict.to_owned()
    } else {
        format!("{verdict} (NOT PASS, do not merge as PASS)")
    };
    println!(
        "accepted {} (staff {}, project {}): {mark}",
        accepted.address,
        accepted.staff,
        accepted.project.key()
    );
    for item in &accepted.report.unverified {
        println!("unverified: {item}");
    }
    let handoff = &accepted.handoff;
    match (&handoff.path, &handoff.prev) {
        (Some(path), prev) => println!(
            "handoff: wrote {} ({} characters{})",
            path.display(),
            handoff.chars,
            prev.as_ref()
                .map(|p| format!(", old file rotated to {}", p.display()))
                .unwrap_or_default()
        ),
        (None, Some(prev)) => println!("handoff: cleared (old file rotated to {})", prev.display()),
        (None, None) => println!("handoff: cleared (there was none)"),
    }
    let labels: Vec<String> = accepted
        .labels
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    println!("labels: {}", labels.join(" "));
    println!("instance {} left running", accepted.address);
    Ok(())
}
