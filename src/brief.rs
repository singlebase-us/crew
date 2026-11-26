//! `crew brief`（PLAN §4.20）：在岗员工一览，给 Commander 每轮放进摘要。
//!
//! 只读 hc：`hc ls --json --label crew=1` 给出在岗终端，label 只在 `hc get` 里有，所以逐个再查。
//! 不读任何任务工具；任务和报告路径取 `crew run` 打的 `crew.task` / `crew.report` label。
//! 只列当前数据目录的员工（[`TerminalInfo::belongs_to`]）：临时 `CREW_HOME` 下看不到真实在岗的实例。

use crate::error::{Error, Result};
use crate::hc::{self, TerminalInfo};
use crate::infra::home::CrewHome;
use serde::Serialize;
use serde_json::Value;

/// 一个在岗实例。hc 没给的字段为 `None`（JSON 里是 `null`）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OnDuty {
    pub address: String,
    pub instance: Option<String>,
    pub staff: Option<String>,
    pub status: Option<String>,
    pub cwd: Option<String>,
    pub task: Option<String>,
    pub report: Option<String>,
    pub branch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Brief {
    pub on_duty: Vec<OnDuty>,
}

/// 查 hc 组装一览。`hc ls` 失败报错；单个 `hc get` 失败（终端刚好结束）只少了 label，不报错。
pub fn collect(home: &CrewHome) -> Result<Brief> {
    let listed = hc::list_crew_instances().map_err(unavailable)?;
    Ok(assemble(
        &listed,
        |address| hc::get_terminal(address).ok(),
        |info| info.belongs_to(home),
    ))
}

fn unavailable(e: Error) -> Error {
    Error::external(
        format!("cannot list on-duty staff from hc: {}", e.message()),
        "check that hc is installed (hc --version, or point CREW_HC at it) and hc core is running (hc ls --json); crew brief only reads hc terminals labeled crew=1",
    )
}

/// 纯函数部分：`listed` 是 `hc ls --json --label crew=1` 的输出，`get` 取单个终端的详情。
/// 远端机器的终端、`belongs` 判为别的数据目录的终端不算；`get` 失败的终端看不出归属，照列。顺序沿用 hc。
pub fn assemble(
    listed: &Value,
    get: impl Fn(&str) -> Option<TerminalInfo>,
    belongs: impl Fn(&TerminalInfo) -> bool,
) -> Brief {
    let terminals = listed
        .get("terminals")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let on_duty = terminals
        .iter()
        .filter_map(|t| {
            let address = str_field(t, "address")?;
            if hc::is_remote_address(address) {
                return None;
            }
            let info = get(address);
            if info.as_ref().is_some_and(|i| !belongs(i)) {
                return None;
            }
            let label = |key: &str| {
                info.as_ref()
                    .and_then(|i| i.label(key))
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            };
            let staff = label("crew.staff").or_else(|| {
                info.as_ref()?
                    .argv
                    .iter()
                    .find_map(|a| a.strip_prefix("CREW_STAFF="))
                    .map(str::to_owned)
            });
            Some(OnDuty {
                address: address.to_owned(),
                instance: str_field(t, "name").map(str::to_owned),
                staff,
                status: str_field(t, "status").map(str::to_owned),
                cwd: str_field(t, "cwd")
                    .map(str::to_owned)
                    .or_else(|| info.as_ref().and_then(|i| i.cwd.clone())),
                task: label("crew.task"),
                report: label("crew.report"),
                branch: label("crew.branch"),
            })
        })
        .collect();
    Brief { on_duty }
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

impl Brief {
    /// 人读文本：首行人数，每个实例一行概要，下面缩进列分支、任务、报告（有才列）。
    pub fn render(&self) -> String {
        let mut out = format!("on duty: {}\n", self.on_duty.len());
        for d in &self.on_duty {
            let staff = d.staff.as_deref().unwrap_or("?");
            let instance = d.instance.as_deref().unwrap_or("?");
            let status = d.status.as_deref().unwrap_or("?");
            out.push_str(&format!("{}  {staff} ({instance})  {status}", d.address));
            if let Some(cwd) = &d.cwd {
                out.push_str(&format!("  {cwd}"));
            }
            out.push('\n');
            for (key, value) in [
                ("branch", &d.branch),
                ("task", &d.task),
                ("report", &d.report),
            ] {
                if let Some(value) = value {
                    out.push_str(&format!("    {key:<6} {value}\n"));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn info(address: &str, labels: Value, argv: &[&str]) -> TerminalInfo {
        serde_json::from_value(json!({
            "address": address,
            "argv": argv,
            "cwd": "/from/get",
            "labels": labels,
        }))
        .unwrap()
    }

    #[test]
    fn labels_come_from_get_and_remote_terminals_are_dropped() {
        let listed = json!({"terminals": [
            {"address": "t1", "name": "fe-dev-crew", "status": "working", "cwd": "/w/fe"},
            {"address": "wsl/t2", "name": "far", "status": "idle"},
            {"address": "t3", "name": "be-dev-crew", "status": "idle"},
        ]});
        let brief = assemble(
            &listed,
            |addr| match addr {
                "t1" => Some(info(
                    "t1",
                    json!({"crew": "1", "crew.staff": "fe-dev", "crew.task": "/r/task.md",
                       "crew.report": "/r/report.md", "crew.branch": "feat-x"}),
                    &[],
                )),
                "t3" => Some(info(
                    "t3",
                    json!(null),
                    &["/usr/bin/env", "CREW_STAFF=be-dev"],
                )),
                other => panic!("unexpected hc get {other}"),
            },
            |_| true,
        );
        assert_eq!(
            brief,
            Brief {
                on_duty: vec![
                    OnDuty {
                        address: "t1".into(),
                        instance: Some("fe-dev-crew".into()),
                        staff: Some("fe-dev".into()),
                        status: Some("working".into()),
                        cwd: Some("/w/fe".into()),
                        task: Some("/r/task.md".into()),
                        report: Some("/r/report.md".into()),
                        branch: Some("feat-x".into()),
                    },
                    OnDuty {
                        address: "t3".into(),
                        instance: Some("be-dev-crew".into()),
                        staff: Some("be-dev".into()),
                        status: Some("idle".into()),
                        cwd: Some("/from/get".into()),
                        task: None,
                        report: None,
                        branch: None,
                    },
                ],
            }
        );
    }

    #[test]
    fn failed_get_keeps_the_row_without_labels() {
        let listed = json!({"terminals": [{"address": "t1", "name": "x-crew", "status": "done"}]});
        let brief = assemble(&listed, |_| None, |_| false);
        assert_eq!(brief.on_duty.len(), 1);
        assert_eq!(brief.on_duty[0].staff, None);
        assert_eq!(brief.on_duty[0].task, None);
    }

    #[test]
    fn terminals_of_another_crew_home_are_dropped() {
        let listed = json!({"terminals": [
            {"address": "t1", "name": "mine", "status": "idle"},
            {"address": "t2", "name": "theirs", "status": "idle"},
        ]});
        let brief = assemble(
            &listed,
            |addr| Some(info(addr, json!({"crew.staff": addr}), &[])),
            |i| i.address == "t1",
        );
        let kept: Vec<&str> = brief.on_duty.iter().map(|d| d.address.as_str()).collect();
        assert_eq!(kept, ["t1"]);
    }

    #[test]
    fn render_lists_paths_under_each_instance() {
        let brief = Brief {
            on_duty: vec![
                OnDuty {
                    address: "t1".into(),
                    instance: Some("fe-dev-crew".into()),
                    staff: Some("fe-dev".into()),
                    status: Some("working".into()),
                    cwd: Some("/w/fe".into()),
                    task: Some("/r/task.md".into()),
                    report: Some("/r/report.md".into()),
                    branch: None,
                },
                OnDuty {
                    address: "t3".into(),
                    instance: None,
                    staff: None,
                    status: None,
                    cwd: None,
                    task: None,
                    report: None,
                    branch: None,
                },
            ],
        };
        assert_eq!(
            brief.render(),
            "on duty: 2\n\
             t1  fe-dev (fe-dev-crew)  working  /w/fe\n    \
             task   /r/task.md\n    \
             report /r/report.md\n\
             t3  ? (?)  ?\n"
        );
    }
}
