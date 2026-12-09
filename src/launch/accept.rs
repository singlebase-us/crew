//! `crew accept`：验收一个在岗实例——解析报告首部、给终端打验收 label，实例原地待命。
//!
//! 同时摘掉 `crew.liaison`（PLAN §4.33）；`crew.doing` 保留——它给人看，验收后还挂在终端上，
//! 直到终端结束或被改写（用户 2026-12-09）。
//!
//! 不 kill：任务完成不代表这个员工以后不会再被派活（PLAN §4.21）。顺序是「读报告 → 解析首部 →
//! 查终端 → 打 label」（PLAN §4.22）：crew 自己不写任何文件，打 label 失败时直接重跑即可。

use crate::error::{Error, Result};
use crate::hc::report as report_label;
use crate::hc::{self, TerminalInfo};
use crate::infra::home::StaffName;
use crate::report::{self, Conclusion, Report};
use chrono::{Local, Timelike};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// 员工名所在的 label（`crew run` 打的）。
pub const STAFF_LABEL: &str = "crew.staff";
/// 验收用的报告（绝对路径）；和派活时 Commander 打的 `crew.report` 是同一个 label。
pub const REPORT_LABEL: &str = "crew.report";
/// 按门禁算出的结论：`PASS` / `ISSUES` / `BLOCKED`（写了 PASS 但有未验证项时是 `ISSUES`）。
pub const VERDICT_LABEL: &str = "crew.verdict";
/// 验收时间，RFC 3339、精确到秒、带本地时区。
pub const ACCEPTED_AT_LABEL: &str = "crew.accepted_at";

/// 验收前要从终端拿到的东西。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub address: String,
    pub staff: StaffName,
    pub cwd: PathBuf,
}

/// 一次验收的结果。结论不是 PASS 时也会返回它：label 照样打了。
#[derive(Debug)]
pub struct Accepted {
    pub address: String,
    pub staff: StaffName,
    pub cwd: PathBuf,
    pub report_path: PathBuf,
    pub report: Report,
    pub accepted_at: String,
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
    pub fn json(&self) -> Value {
        let labels: serde_json::Map<String, Value> = self
            .labels
            .iter()
            .map(|(k, v)| ((*k).to_owned(), Value::String(v.clone())))
            .collect();
        json!({
            "address": self.address,
            "staff": self.staff.as_str(),
            "cwd": self.cwd.display().to_string(),
            "report": self.report_path.display().to_string(),
            "declared": self.report.declared.as_str(),
            "verdict": self.verdict().as_str(),
            "pass": self.is_pass(),
            "unverified": self.report.unverified,
            "accepted_at": self.accepted_at,
            "labels": labels,
        })
    }

    /// 结论不是 PASS 时给 CLI 用的错误（退出码 1）：label 打了，但不能当 PASS 合并。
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
            "the labels were set anyway and the instance is still running; get the unverified items verified, or tell the user exactly what is unverified and let them decide",
        ))
    }
}

/// 验收 `address` 上的实例：报告首部格式不对、终端没有 `crew.staff` 时什么都不做就拒绝。
pub fn accept(address: &str, report_path: &Path) -> Result<Accepted> {
    let report_path = absolute(report_path)?;
    let text = std::fs::read_to_string(&report_path).map_err(|e| {
        Error::io(
            "read",
            &report_path,
            e,
            "check that the --report path exists and is a readable UTF-8 file",
        )
    })?;
    let report = report::parse(&text).map_err(|e| e.context(report_path.display()))?;
    if hc::is_remote_address(address) {
        return Err(Error::refused(
            format!("terminal {address} is on another machine, whose crew data is separate"),
            "run crew accept on the machine that runs the instance",
        ));
    }
    let info = hc::get_terminal(address)?;
    let target = target(&info)?;

    let accepted_at = now_rfc3339();
    let labels = vec![
        (REPORT_LABEL, report_path.display().to_string()),
        (VERDICT_LABEL, report.verdict().as_str().to_owned()),
        (ACCEPTED_AT_LABEL, accepted_at.clone()),
        // 任务交付了：对接人只对这个任务有效，清掉（值为空就是删除）。`crew.doing` 不动：
        // 验收的人回来还要看它上一次在做什么（用户 2026-12-09）。
        (report_label::LIAISON_LABEL, String::new()),
    ];
    let pairs: Vec<(&str, &str)> = labels.iter().map(|(k, v)| (*k, v.as_str())).collect();
    hc::set_labels(address, &pairs)
        .map_err(|e| e.context(format!("labeling terminal {address} failed")))?;
    Ok(Accepted {
        address: address.to_owned(),
        staff: target.staff,
        cwd: target.cwd,
        report_path,
        report,
        accepted_at,
        labels,
    })
}

/// 从 `hc get` 的结果取员工名和 cwd；员工名只认 label `crew.staff`。
pub fn target(info: &TerminalInfo) -> Result<Target> {
    let address = &info.address;
    let Some(raw) = info.label(STAFF_LABEL).filter(|s| !s.is_empty()) else {
        return Err(Error::invalid(
            format!(
                "terminal {address} has no {STAFF_LABEL} label, so crew cannot tell which staff member it runs"
            ),
            "check the address with hc ls --json --label crew=1; for an instance not started by crew run, label it by hand with hc label <address> crew.staff=<name>",
        ));
    };
    let staff = StaffName::parse(raw)
        .map_err(|e| e.context(format!("label {STAFF_LABEL} on terminal {address}")))?;
    let Some(cwd) = info.cwd.as_deref().filter(|c| !c.is_empty()) else {
        return Err(Error::external(
            format!("hc get {address} returned no cwd"),
            "check that the hc version matches herdr-core",
        ));
    };
    Ok(Target {
        address: address.clone(),
        staff,
        cwd: PathBuf::from(cwd),
    })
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

#[cfg(test)]
mod tests;
