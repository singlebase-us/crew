pub fn run(json: bool) -> crew::Result<()> {
    let home = crew::infra::home::CrewHome::from_env()?;
    let brief = crew::brief::collect(&home)?;
    if json {
        let text = serde_json::to_string_pretty(&brief).map_err(crew::view::json_error)?;
        println!("{text}");
    } else {
        print!("{}", brief.render());
    }
    Ok(())
}
