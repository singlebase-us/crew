use crew::agent::AgentKind;

pub fn run(json: bool) -> crew::Result<()> {
    let rows: Vec<_> = AgentKind::ALL
        .iter()
        .map(|agent| agent.capability())
        .collect();
    if json {
        let text = serde_json::to_string_pretty(&rows).map_err(|e| {
            crew::Error::invalid(
                format!("failed to serialize JSON: {e}"),
                "internal crew error; report it with the command you ran",
            )
        })?;
        println!("{text}");
        return Ok(());
    }
    for row in rows {
        let version = row
            .version
            .as_deref()
            .map(|version| format!("\tversion={version}"))
            .unwrap_or_default();
        println!(
            "{}\tsystem_prompt={}\tfixed_skills={}\truntime_changes={}\tmemory_tool={}\tfound={}{}{}",
            row.name,
            yes_no(row.system_prompt),
            yes_no(row.fixed_skills),
            yes_no(row.runtime_changes),
            row.memory_tool,
            yes_no(row.found),
            row.path
                .as_deref()
                .map(|path| format!("\t{path}"))
                .unwrap_or_default(),
            version
        );
    }
    Ok(())
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}
