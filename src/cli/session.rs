//! 调用者身份（DESIGN 第 22 条）：取上岗终端的 hc label 和 `CREW_STAFF`，交给库判断。

use crew::infra::home::CrewHome;
use crew::staff::session::Caller;

pub fn caller(home: &CrewHome) -> crew::Result<Caller> {
    let label = crew::hc::caller_staff(home);
    let hint = std::env::var("CREW_STAFF").ok();
    Caller::resolve(home, label.as_deref(), hint.as_deref())
}

/// 写命令的入口检查：`staff` 角色的会话里拒绝。
pub fn check_write(command: &str) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    caller(&home)?.check_write(command)
}
