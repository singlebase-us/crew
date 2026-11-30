use crew::infra::home::{CrewHome, StaffName};

pub fn run(name: &str, confirm: &str, json: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let staff = StaffName::parse(name)?;
    let dir = crew::manage::delete(&home, &staff, confirm)?;
    if json {
        return super::print_json(&crew::view::deleted_json(&staff, &dir));
    }
    println!("deleted staff {staff} ({})", dir.display());
    Ok(())
}
