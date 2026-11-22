use crew::home::CrewHome;
use crew::profile::Profile;

pub fn run(name: Option<&str>) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let cwd = std::env::current_dir().map_err(|e| {
        crew::Error::io(
            "读取当前目录",
            std::path::Path::new("."),
            e,
            "切换到一个存在的目录后重试",
        )
    })?;
    let staff: Vec<Profile> = Profile::load_all(&home)?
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
                return Err(crew::Error::not_found(
                    format!("员工 {name} 在 {} 不可用", cwd.display()),
                    "用 crew staff 查看本目录可用的员工，或在 profile.toml 的 projects 里加上这个路径",
                ));
            };
            println!("{p:#?}");
        }
    }
    Ok(())
}
