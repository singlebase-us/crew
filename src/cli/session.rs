//! 调用者身份（DESIGN 第 22 条）：取上岗终端的 hc label 和 `CREW_STAFF`，交给库判断。

use crew::infra::home::CrewHome;
use crew::staff::session::Caller;

pub fn caller(home: &CrewHome) -> crew::Result<Caller> {
    identify(home).map(|(caller, _)| caller)
}

/// 调用者，以及身份来源终端是前台会话认领的终端时摘 label 的命令（拒绝时放进 hint）。
pub fn identify(home: &CrewHome) -> crew::Result<(Caller, Option<String>)> {
    let terminal = crew::hc::caller_staff_terminal(home);
    let label = terminal
        .as_ref()
        .and_then(|t| t.label("crew.staff"))
        .map(str::to_owned);
    let clear = terminal.and_then(|t| t.foreground_clear_command());
    let hint = std::env::var("CREW_STAFF").ok();
    let caller = Caller::resolve(home, label.as_deref(), hint.as_deref())?;
    Ok((caller, clear))
}

/// 写命令的入口检查：`staff` 角色的会话里拒绝。
pub fn check_write(command: &str) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let (caller, clear) = identify(&home)?;
    caller.check_write_in(command, clear.as_deref())
}
