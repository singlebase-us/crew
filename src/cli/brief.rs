pub fn run(json: bool) -> crew::Result<()> {
    let brief = crew::brief::collect()?;
    if json {
        let text = serde_json::to_string_pretty(&brief).map_err(crew::view::json_error)?;
        println!("{text}");
    } else {
        print!("{}", brief.render());
    }
    Ok(())
}
