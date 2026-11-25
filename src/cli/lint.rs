use crew::infra::home::CrewHome;

pub fn run(json: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let findings = crew::lint::check(&home)?;
    let hints = crew::lint::hints(&home)?;

    if json {
        let text = serde_json::to_string_pretty(&findings).map_err(|e| {
            crew::Error::invalid(
                format!("序列化 JSON 失败：{e}"),
                "这是 crew 的内部错误，请带上触发它的命令报告问题",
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
        format!("lint 发现 {} 个问题", findings.len()),
        "按上面列出的文件和提示逐个修正，然后重新运行 crew lint",
    ))
}
