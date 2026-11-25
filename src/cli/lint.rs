use crew::infra::home::CrewHome;

pub fn run(json: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let findings = crew::lint::check(&home)?;
    let hints = crew::lint::hints(&home)?;

    if json {
        let text = serde_json::to_string_pretty(&findings).map_err(|e| {
            crew::Error::invalid(
                format!("failed to serialize JSON: {e}"),
                "internal crew error; report it with the command you ran",
            )
        })?;
        println!("{text}");
    } else if findings.is_empty() {
        println!("lint ok");
    } else {
        for finding in &findings {
            eprintln!("{}", finding.render());
        }
    }

    // 提示级问题只写 stderr、不影响退出码：`--json` 的 stdout 仍然只有 findings 数组。
    for hint in &hints {
        eprintln!("{}", hint.render());
    }

    if findings.is_empty() {
        return Ok(());
    }
    Err(crew::Error::invalid(
        format!("lint found {} problem(s)", findings.len()),
        "fix the files and hints listed above one by one, then run crew lint again",
    ))
}
