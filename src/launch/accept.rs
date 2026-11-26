//! `crew accept`：验收一个在岗实例——解析报告首部、存交接、给终端打验收 label，实例原地待命。
//!
//! 不 kill：任务完成不代表这个员工以后不会再被派活（PLAN §4.21）。顺序是「读报告 → 解析首部 →
//! 查终端 → 存交接 → 打 label」：前面任何一步失败都什么也没写；交接存好后打 label 失败，
//! 交接已经落盘，重跑会把同一份交接再写一次（旧版轮转成 `.prev.md`）。

use crate::error::{Error, Result};
use crate::handoff::{self, Written};
use crate::hc::{self, TerminalInfo};
use crate::infra::home::{CrewHome, StaffName};
use crate::infra::project::Project;
use crate::report::{self, Conclusion, Report};
use crate::view;
use chrono::{DateTime, FixedOffset, Local, Timelike};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// 员工名所在的 label（`crew run` 打的）。
pub const STAFF_LABEL: &str = "crew.staff";
/// 项目 key 所在的 label（`crew run` 打的），用来核对终端 cwd 算出的项目。
pub const PROJECT_LABEL: &str = "crew.project";
/// 验收用的报告（绝对路径）；和派活时 Commander 打的 `crew.report` 是同一个 label。
pub const REPORT_LABEL: &str = "crew.report";
/// 按门禁算出的结论：`PASS` / `ISSUES` / `BLOCKED`（写了 PASS 但有未验证项时是 `ISSUES`）。
pub const VERDICT_LABEL: &str = "crew.verdict";
/// 验收时间，RFC 3339、精确到秒、带本地时区；取在存交接之前，所以交接文件的 mtime 不早于它。
pub const ACCEPTED_AT_LABEL: &str = "crew.accepted_at";

/// 验收前要从终端拿到的东西。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub address: String,
    pub staff: StaffName,
    pub cwd: PathBuf,
}

/// 一次验收的结果。结论不是 PASS 时也会返回它：交接和 label 照样写了。
#[derive(Debug)]
pub struct Accepted {
    pub address: String,
    pub staff: StaffName,
    pub project: Project,
    pub report_path: PathBuf,
    pub report: Report,
    pub accepted_at: String,
    pub handoff: Written,
    pub labels: Vec<(&'static str, String)>,
}

impl Accepted {
    pub fn verdict(&self) -> Conclusion {
        self.report.verdict()
    }

    pub fn is_pass(&self) -> bool {
        self.report.is_pass()
    }

    /// `crew accept --json`。`verdict` 是按门禁算出的结论，`pass` 为假时不能当 PASS 合并。
    /// 放在这里而不是 `view`：`view` 与 `launch` 同层，`launch` 已经依赖 `view`。
    pub fn json(&self) -> Value {
        let labels: serde_json::Map<String, Value> = self
            .labels
            .iter()
            .map(|(k, v)| ((*k).to_owned(), Value::String(v.clone())))
            .collect();
        json!({
            "address": self.address,
            "staff": self.staff.as_str(),
            "project": self.project.key(),
            "cwd": self.project.cwd().display().to_string(),
            "report": self.report_path.display().to_string(),
            "declared": self.report.declared.as_str(),
            "verdict": self.verdict().as_str(),
            "pass": self.is_pass(),
            "unverified": self.report.unverified,
            "accepted_at": self.accepted_at,
            "labels": labels,
            "handoff": view::handoff_written_json(&self.handoff, self.project.key()),
        })
    }

    /// 结论不是 PASS 时给 CLI 用的错误（退出码 1）：东西都写了，但不能当 PASS 合并。
    pub fn not_pass_error(&self) -> Option<Error> {
        if self.is_pass() {
            return None;
        }
        let why = match (self.report.declared, self.verdict()) {
            (Conclusion::Pass, verdict) => format!(
                "the report says PASS but lists {} unverified item(s), so the verdict is {}",
                self.report.unverified.len(),
                verdict.as_str()
            ),
            (_, verdict) => format!("the report verdict is {}", verdict.as_str()),
        };
        Some(Error::refused(
            format!(
                "{why}: do not merge the work of {} ({}) as PASS",
                self.staff, self.address
            ),
            "the handoff and labels were saved anyway and the instance is still running; get the unverified items verified, or tell the user exactly what is unverified and let them decide",
        ))
    }
}

/// 验收 `address` 上的实例：报告首部格式不对、终端没有 `crew.staff`、报告没有 `## 交接` 节时
/// 什么都不写就拒绝。
pub fn accept(home: &CrewHome, address: &str, report_path: &Path) -> Result<Accepted> {
    let report_path = absolute(report_path)?;
    let text = std::fs::read_to_string(&report_path).map_err(|e| {
        Error::io(
            "read",
            &report_path,
            e,
            "check that the --report path exists and is a readable UTF-8 file",
        )
    })?;
    let report = check_report(&text, &report_path)?;
    if hc::is_remote_address(address) {
        return Err(Error::refused(
            format!("terminal {address} is on another machine, whose crew data is separate"),
            "run crew accept on the machine that runs the instance",
        ));
    }
    let info = hc::get_terminal(address)?;
    let target = target(&info)?;
    let project = Project::detect(&target.cwd).map_err(|e| {
        e.context(format!(
            "cannot find the project of terminal {address} from its cwd {}",
            target.cwd.display()
        ))
    })?;
    check_project(&info, &project)?;

    let accepted_at = now_rfc3339();
    let written = handoff::save(home, &target.staff, &project, &text)?;
    let labels = vec![
        (REPORT_LABEL, report_path.display().to_string()),
        (VERDICT_LABEL, report.verdict().as_str().to_owned()),
        (ACCEPTED_AT_LABEL, accepted_at.clone()),
    ];
    let pairs: Vec<(&str, &str)> = labels.iter().map(|(k, v)| (*k, v.as_str())).collect();
    hc::set_labels(address, &pairs).map_err(|e| {
        e.context(format!(
            "the handoff for staff {} was saved, but labeling terminal {address} failed",
            target.staff
        ))
    })?;
    Ok(Accepted {
        address: address.to_owned(),
        staff: target.staff,
        project,
        report_path,
        report,
        accepted_at,
        handoff: written,
        labels,
    })
}

/// 首部能解析、且有 `## 交接` 节。验收必须显式写交接：没有二级标题时 `crew handoff` 会取全文，
/// 这里不行，那多半是写错了的报告。
pub fn check_report(text: &str, path: &Path) -> Result<Report> {
    let report = report::parse(text).map_err(|e| e.context(path.display()))?;
    if !handoff::has_section(text) {
        return Err(Error::invalid(
            format!(
                "{}: the report has no ## {} section",
                path.display(),
                handoff::SECTION_TITLE
            ),
            format!(
                "add a ## {} section to the report (write - none under it if there is nothing to hand off), then run crew accept again",
                handoff::SECTION_TITLE
            ),
        ));
    }
    Ok(report)
}

/// 从 `hc get` 的结果取员工名和 cwd；员工名只认 label `crew.staff`。
pub fn target(info: &TerminalInfo) -> Result<Target> {
    let address = &info.address;
    let Some(raw) = info.label(STAFF_LABEL).filter(|s| !s.is_empty()) else {
        return Err(Error::invalid(
            format!(
                "terminal {address} has no {STAFF_LABEL} label, so crew cannot tell which staff member it runs"
            ),
            "check the address with hc ls --json --label crew=1; for an instance not started by crew run, save the handoff with crew handoff <staff> --cwd <dir> --from <report>",
        ));
    };
    let staff = StaffName::parse(raw)
        .map_err(|e| e.context(format!("label {STAFF_LABEL} on terminal {address}")))?;
    let Some(cwd) = info.cwd.as_deref().filter(|c| !c.is_empty()) else {
        return Err(Error::external(
            format!("hc get {address} returned no cwd"),
            "check that the hc version matches herdr-core, or save the handoff with crew handoff <staff> --cwd <dir> --from <report>",
        ));
    };
    Ok(Target {
        address: address.clone(),
        staff,
        cwd: PathBuf::from(cwd),
    })
}

/// 终端有 `crew.project` 时，它要和从 cwd 算出的项目一致；不一致说明 cwd 之后被换过，交接会存错地方。
fn check_project(info: &TerminalInfo, project: &Project) -> Result<()> {
    match info.label(PROJECT_LABEL) {
        Some(key) if !key.is_empty() && key != project.key() => Err(Error::conflict(
            format!(
                "terminal {} was started for project {key}, but its cwd {} now belongs to project {}",
                info.address,
                project.cwd().display(),
                project.key()
            ),
            "save the handoff explicitly with crew handoff <staff> --cwd <project dir> --from <report>",
        )),
        _ => Ok(()),
    }
}

fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).map_err(|e| {
        Error::io(
            "resolve",
            path,
            e,
            "pass the report as an absolute path, or run from a directory that exists",
        )
    })
}

/// 本地时区的当前时间，精确到秒。
pub fn now_rfc3339() -> String {
    let now = Local::now();
    let now = now.with_nanosecond(0).unwrap_or(now);
    now.fixed_offset().to_rfc3339()
}

/// 解析 `crew.accepted_at`；格式不对返回 `None`。
pub fn parse_accepted_at(value: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(value).ok()
}

#[cfg(test)]
mod tests;
