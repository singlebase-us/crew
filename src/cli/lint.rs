use crew::home::CrewHome;
use crew::profile::Profile;

pub fn run() -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let mut bad = 0;
    for (_, profile) in Profile::load_all(&home)? {
        if let Err(e) = profile {
            bad += 1;
            eprintln!("{}", e.render());
        }
    }
    if bad > 0 {
        return Err(crew::Error::invalid(
            format!("{bad} 个 profile 校验失败"),
            "按上面列出的文件逐个修正，然后重新运行 crew lint",
        ));
    }
    println!("lint ok");
    Ok(())
}
