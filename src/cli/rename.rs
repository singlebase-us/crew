use crew::infra::home::{CrewHome, StaffName};

pub fn run(old: &str, new: &str, json: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let old = StaffName::parse(old)?;
    let new = StaffName::parse(new)?;
    let renamed = crew::manage::rename(&home, &old, &new)?;
    for warning in &renamed.warnings {
        eprintln!("{warning}");
    }
    if json {
        return super::print_json(&renamed.to_json());
    }
    println!("renamed staff {old} to {new} ({})", renamed.dir.display());
    if !renamed.reviews_to_updated.is_empty() {
        println!(
            "reviews_to updated in: {}",
            renamed.reviews_to_updated.join(", ")
        );
    }
    Ok(())
}
