use crew::agent::Agent;
use crew::view::table::Table;

pub fn run(json: bool) -> crew::Result<()> {
    let rows: Vec<_> = Agent::ALL.iter().map(|agent| agent.capability()).collect();
    if json {
        super::print_json(&rows)?;
        return Ok(());
    }
    // 列数固定：路径或版本探测不到时留空列，后面的列仍然对得齐。
    let mut table = Table::new();
    for row in rows {
        table.push([
            row.name.to_owned(),
            format!("system_prompt={}", yes_no(row.system_prompt)),
            format!("fixed_skills={}", yes_no(row.fixed_skills)),
            format!("runtime_changes={}", yes_no(row.runtime_changes)),
            format!("memory_tool={}", row.memory_tool),
            format!("found={}", yes_no(row.found)),
            row.path.unwrap_or_default(),
            row.version
                .map(|version| format!("version={version}"))
                .unwrap_or_default(),
        ]);
    }
    print!("{}", table.render());
    Ok(())
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}
