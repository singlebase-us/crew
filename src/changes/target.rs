//! hc 终端的 changes 资格与仓库定位。

use crate::hc::{Claim, TerminalInfo};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Target {
    pub address: String,
    pub name: Option<String>,
    pub cwd: PathBuf,
    pub project_key: String,
    pub branch_label: Option<String>,
}

pub(super) fn eligible(info: &TerminalInfo) -> Option<Target> {
    if crate::hc::is_remote_address(&info.address)
        || info.state.as_deref() != Some("live")
        || info.label("crew") != Some("1")
        || info.claim() == Claim::Stale
    {
        return None;
    }
    let project_key = info.label("crew.project")?.trim();
    if project_key.is_empty() {
        return None;
    }
    let cwd = if info.label(crate::hc::INTERACTIVE_LABEL) == Some("1") {
        info.foreground.as_ref()?.cwd.as_deref()?
    } else {
        info.cwd.as_deref()?
    };
    Some(Target {
        address: info.address.clone(),
        name: info.name.clone(),
        cwd: PathBuf::from(cwd),
        project_key: project_key.to_owned(),
        branch_label: info.label("crew.branch").map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn terminal(state: &str, labels: serde_json::Value) -> TerminalInfo {
        serde_json::from_value(
            json!({"address":"t1", "name":"worker", "cwd":"/launch", "state":state, "labels":labels,
            "foreground":{"cwd":"/interactive", "pid":42, "argv":["crew", "run"]}}),
        )
        .unwrap()
    }

    #[test]
    fn eligibility_requires_local_live_project_and_non_stale_claim() {
        let base = json!({"crew":"1", "crew.project":"home-project"});
        assert!(eligible(&terminal("live", base.clone())).is_some());
        assert!(eligible(&terminal("finished", base.clone())).is_none());
        assert!(eligible(&terminal("live", json!({"crew":"1"}))).is_none());
        assert!(eligible(&terminal("live", json!({"crew":"1", "crew.project":""}))).is_none());
        let mut stale = base.clone();
        stale["crew.interactive"] = json!("1");
        stale["crew.pid"] = json!("99");
        assert!(eligible(&terminal("live", stale)).is_none());
        let mut remote = terminal("live", base);
        remote.address = "host/t1".into();
        assert!(eligible(&remote).is_none());
    }

    #[test]
    fn interactive_instance_uses_foreground_cwd() {
        let mut labels =
            json!({"crew":"1", "crew.project":"project", "crew.interactive":"1", "crew.pid":"42"});
        let info = terminal("live", labels.take());
        assert_eq!(eligible(&info).unwrap().cwd, PathBuf::from("/interactive"));
    }
}
