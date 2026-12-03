use crew::Error;

/// 给实例起显示名：写 `crew.alias` label（PLAN §4.8）。实例名与地址不变，`hc send`、`crew accept`
/// 照旧用地址；左栏、协作图、标签页、`crew brief` 显示这个名字。
///
/// 子命令叫 `alias` 而不是 `rename`：`crew rename <旧员工名> <新员工名>` 改的是员工（另一条分支
/// 在做），同一个名字不能有两种含义。
pub fn run(address: &str, name: Option<&str>, clear: bool, json: bool) -> crew::Result<()> {
    if clear == name.is_some() {
        let message = if clear {
            "crew alias takes either a name or --clear, not both"
        } else {
            "crew alias needs a display name or --clear"
        };
        return Err(Error::usage(
            message,
            "pass the new display name, or --clear to go back to the instance name",
        ));
    }
    let alias = crew::hc::instances::alias(address, name)?;
    if json {
        return super::print_json(&crew::view::alias_json(address, alias.as_deref()));
    }
    match alias {
        Some(alias) => println!("aliased instance {address} as {alias}"),
        None => println!("instance {address} shows its instance name again"),
    }
    Ok(())
}
