//! CLI 的调用者是谁、能做什么（DESIGN 第 22 条）。
//!
//! 员工身份来自上岗终端的 hc label `crew.staff`（壳经 `hc::caller_staff` 取到后传进来），
//! `CREW_STAFF` 只作提示：label 缺席时才用它，去掉它也变不回「人」。再查该员工档案的 `role`：
//! `commander` 的会话不受限，`staff` 的会话里写命令一律拒绝，写自己的数据只走 MCP。

use crate::error::{Error, Result};
use crate::infra::home::{CrewHome, StaffName};
use crate::memory::log::Actor;
use crate::staff::profile::{Profile, Role};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// 不在任何员工的上岗会话里：人，或者没经 `crew run` 上岗的 agent。
    Human,
    /// 某个员工的上岗会话。
    Session { staff: StaffName, role: Role },
}

impl Caller {
    /// `label` 是终端的 `crew.staff`，`hint` 是 `CREW_STAFF`。两者都有且不同时以 label 为准：
    /// label 在上岗时由 crew 打上，环境变量会话里谁都能改。
    /// 档案缺失或读不出来时按 `staff` 处理：拿不准就收紧。
    pub fn resolve(home: &CrewHome, label: Option<&str>, hint: Option<&str>) -> Result<Self> {
        let name = match label.filter(|v| !v.is_empty()) {
            Some(label) => StaffName::parse(label)?,
            None => match Actor::from_value(hint)? {
                Actor::Staff(name) | Actor::Commander(name) => name,
                Actor::Human => return Ok(Caller::Human),
            },
        };
        let role = Profile::load(&home.staff(&name).profile_toml())
            .map(|p| p.role)
            .unwrap_or_default();
        Ok(Caller::Session { staff: name, role })
    }

    /// 写记忆时记进日志的身份。
    pub fn actor(&self) -> Actor {
        match self {
            Caller::Human => Actor::Human,
            Caller::Session {
                staff,
                role: Role::Commander,
            } => Actor::Commander(staff.clone()),
            Caller::Session {
                staff,
                role: Role::Staff,
            } => Actor::Staff(staff.clone()),
        }
    }

    /// `staff` 角色的会话里拒绝写命令；`command` 是给人看的命令名，例如 `mem add`。
    pub fn check_write(&self, command: &str) -> Result<()> {
        self.check_write_in(command, None)
    }

    /// 同 [`Caller::check_write`]。`foreground_clear` 是身份来源终端由前台 `crew run` 认领时
    /// 摘掉其 label 的命令（`hc::TerminalInfo::foreground_clear_command`）：那可能是人自己的 shell，
    /// 认领它的 `crew run` 被杀或被 Ctrl-Z 挂起后 label 留着，hint 要先告诉人怎么恢复。
    pub fn check_write_in(&self, command: &str, foreground_clear: Option<&str>) -> Result<()> {
        let Caller::Session {
            staff,
            role: Role::Staff,
        } = self
        else {
            return Ok(());
        };
        let hint = match foreground_clear {
            Some(clear) => format!(
                "this terminal was claimed by a foreground crew run of {staff}; if that session is suspended, resume it with fg and exit it; if no staff agent runs here any more, remove the labels with `{clear}` and retry (a staff agent writes its memory with the crew MCP tools instead)"
            ),
            None => "write your own memory with the crew MCP tools (crew_mem_add, crew_mem_update, crew_mem_retire, crew_mem_undo) and your own doing line with crew_doing; put anything else in your report for the Commander".to_owned(),
        };
        Err(Error::refused(
            format!(
                "crew {command} is not allowed in a session of staff {staff}: the crew CLI is read-only for staff"
            ),
            hint,
        ))
    }

    /// `crew mcp --staff <名字>`：`staff` 角色的会话只能起自己的服务器，不能借它写别人的数据。
    pub fn check_mcp_staff(&self, requested: &StaffName) -> Result<()> {
        match self {
            Caller::Session {
                staff,
                role: Role::Staff,
            } if staff != requested => Err(Error::refused(
                format!(
                    "crew mcp --staff {requested} is not allowed in a session of staff {staff}"
                ),
                format!(
                    "a staff session only serves its own identity; use the crew MCP tools already registered for {staff}"
                ),
            )),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::fsutil;

    fn home_with(staff: &[(&str, &str)]) -> (tempfile::TempDir, CrewHome) {
        let dir = tempfile::tempdir().unwrap();
        let home = CrewHome::at(dir.path()).unwrap();
        for (name, role) in staff {
            let paths = home.staff(&StaffName::parse(name).unwrap());
            fsutil::create_dir_all(paths.dir()).unwrap();
            let text = format!("name = \"{name}\"\nagent = \"pi\"\nscope = \"global\"\n{role}");
            fsutil::write_atomic(&paths.profile_toml(), text.as_bytes()).unwrap();
        }
        (dir, home)
    }

    fn session(name: &str, role: Role) -> Caller {
        Caller::Session {
            staff: StaffName::parse(name).unwrap(),
            role,
        }
    }

    #[test]
    fn label_wins_over_env_hint_and_missing_hint() {
        let (_d, home) = home_with(&[("be", ""), ("boss", "role = \"commander\"\n")]);
        // 去掉 CREW_STAFF（hint 为空）仍是员工会话。
        assert_eq!(
            Caller::resolve(&home, Some("be"), None).unwrap(),
            session("be", Role::Staff)
        );
        // 把 CREW_STAFF 改成 Commander 的名字也没用。
        assert_eq!(
            Caller::resolve(&home, Some("be"), Some("boss")).unwrap(),
            session("be", Role::Staff)
        );
        assert_eq!(
            Caller::resolve(&home, None, Some("boss")).unwrap(),
            session("boss", Role::Commander)
        );
        assert_eq!(Caller::resolve(&home, None, None).unwrap(), Caller::Human);
        assert_eq!(
            Caller::resolve(&home, None, Some("")).unwrap(),
            Caller::Human
        );
    }

    #[test]
    fn missing_or_broken_profile_counts_as_staff() {
        let (_d, home) = home_with(&[("bad", "role = \"root\"\n")]);
        assert_eq!(
            Caller::resolve(&home, Some("bad"), None).unwrap(),
            session("bad", Role::Staff)
        );
        assert_eq!(
            Caller::resolve(&home, Some("gone"), None).unwrap(),
            session("gone", Role::Staff)
        );
    }

    #[test]
    fn staff_session_refuses_writes_commander_does_not() {
        let err = session("be", Role::Staff)
            .check_write("mem add")
            .unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::Refused);
        assert!(err.message().contains("crew mem add"), "{}", err.message());
        assert!(err.hint().contains("crew_mem_add"), "{}", err.hint());
        session("boss", Role::Commander)
            .check_write("mem add")
            .unwrap();
        Caller::Human.check_write("mem add").unwrap();
    }

    /// 身份来自前台 `crew run` 认领的终端时，hint 先给人恢复的办法（`fg` 或摘 label 的整条命令）。
    #[test]
    fn refusal_in_a_claimed_terminal_tells_how_to_clear_it() {
        let clear = "hc label t7 crew= crew.interactive= crew.project= crew.staff=";
        let err = session("be", Role::Staff)
            .check_write_in("run", Some(clear))
            .unwrap_err();
        assert_eq!(
            err.hint(),
            "this terminal was claimed by a foreground crew run of be; if that session is suspended, \
             resume it with fg and exit it; if no staff agent runs here any more, remove the labels \
             with `hc label t7 crew= crew.interactive= crew.project= crew.staff=` and retry (a staff \
             agent writes its memory with the crew MCP tools instead)"
        );
        session("boss", Role::Commander)
            .check_write_in("run", Some(clear))
            .unwrap();
    }

    #[test]
    fn actor_follows_role() {
        let be = StaffName::parse("be").unwrap();
        assert_eq!(session("be", Role::Staff).actor(), Actor::Staff(be.clone()));
        assert_eq!(session("be", Role::Commander).actor(), Actor::Commander(be));
        assert_eq!(Caller::Human.actor(), Actor::Human);
    }

    #[test]
    fn staff_session_serves_only_itself_over_mcp() {
        let be = StaffName::parse("be").unwrap();
        let other = StaffName::parse("fe").unwrap();
        session("be", Role::Staff).check_mcp_staff(&be).unwrap();
        assert!(session("be", Role::Staff).check_mcp_staff(&other).is_err());
        session("be", Role::Commander)
            .check_mcp_staff(&other)
            .unwrap();
        Caller::Human.check_mcp_staff(&other).unwrap();
    }
}
