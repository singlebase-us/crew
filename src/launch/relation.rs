//! 改在岗实例的汇报对象与「在干什么」（PLAN §4.33）：`crew report-to`、`crew doing`、
//! MCP `crew_doing`。都只改 hc 标签，不写 `~/.crew`；标签每次现读，改了马上生效。

use crate::error::{Error, Result};
use crate::hc::report::{self, Commander, Live, Target};
use crate::hc::{self, TerminalInfo};
use crate::infra::home::{CrewHome, StaffName};
use crate::staff::profile::{Profile, Role};
use serde_json::{Value, json};

/// 一次改标签的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relabeled {
    /// 被改的实例：名字，没有名字时是地址。
    pub instance: String,
    pub address: String,
    pub staff: String,
    pub key: &'static str,
    /// 新值；空串表示删掉了这个标签。
    pub value: String,
    /// 只有 `crew report-to`：通知消息发出去没有（`hc send` 失败只警告，标签已经改了）。
    pub notified: Option<bool>,
    /// 写到 stderr 的警告。
    pub warnings: Vec<String>,
}

impl Relabeled {
    pub fn json(&self) -> Value {
        let mut v = json!({
            "instance": self.instance,
            "address": self.address,
            "staff": self.staff,
            "label": self.key,
            "value": self.value,
        });
        if let Some(notified) = self.notified {
            v["notified"] = json!(notified);
        }
        v
    }
}

/// 当前进程所在的终端是不是本数据目录里某个 Commander 员工的终端（`crew run` 的前台认领也算）：
/// 是就给出它的地址和 `crew.project`。查不到、不是 Commander、档案读不了时为 `None`（汇报对象照常按名字存）。
pub fn caller_commander(home: &CrewHome) -> Option<Commander> {
    let info = hc::caller_staff_terminal(home)?;
    commander_terminal(home, &info)
}

/// `info` 是不是 Commander 员工的终端（看 `crew.staff` 的档案 `role`），是就给出地址和项目。
fn commander_terminal(home: &CrewHome, info: &TerminalInfo) -> Option<Commander> {
    let staff = StaffName::parse(info.label("crew.staff")?).ok()?;
    let profile = Profile::load(&home.staff(&staff).profile_toml()).ok()?;
    if profile.role != Role::Commander {
        return None;
    }
    Some(Commander {
        address: info.address.clone(),
        project: info.label("crew.project")?.to_owned(),
    })
}

/// `crew report-to <实例> <目标>`：把实例的 `crew.reports_to` 改成目标，并 `hc send` 通知实例
/// （它系统提示里写的还是旧的汇报对象，只能靠消息覆盖）。两者都必须在岗。
pub fn report_to(home: &CrewHome, instance: &str, target: &str) -> Result<Relabeled> {
    let live = hc::live_terminals()?;
    let (who, info) = crew_instance(instance, &live)?;
    let found = report::find(target, &live, "target")?;
    if found.address == info.address {
        return Err(Error::refused(
            format!("{} cannot report to itself", who.send_to),
            "pass the instance it should report to, usually the Commander or the senior who reviews its work",
        ));
    }
    // 目标是这个实例所在项目的 Commander：存符号，读的时候按项目现找（PLAN §4.33）。
    let project = info.label("crew.project");
    let to = match hc::get_terminal(&found.address)
        .ok()
        .and_then(|t| commander_terminal(home, &t))
    {
        Some(c) if project == Some(c.project.as_str()) => Target {
            label: report::COMMANDER_TARGET.to_owned(),
            send_to: Target::of(found).send_to,
        },
        _ => Target::of(found),
    };
    hc::set_labels(&info.address, &[(report::REPORTS_TO_LABEL, &to.label)])
        .map_err(|e| e.context(format!("labeling terminal {} failed", info.address)))?;
    let mut warnings: Vec<String> = report::by_address_warning(&to).into_iter().collect();
    let message = format!(
        "crew: from now on you report to {}; send reports, questions and blockers there (crew report-to).",
        to.send_to
    );
    let notified = match hc::send(&who.send_to, &message) {
        Ok(()) => true,
        Err(e) => {
            warnings.push(format!(
                "crew: the label is set, but telling {} failed: {}\nhint: send it yourself: hc send {} \"{message}\"",
                who.send_to,
                e.message(),
                who.send_to
            ));
            false
        }
    };
    Ok(relabeled(
        who,
        &info,
        report::REPORTS_TO_LABEL,
        to.label,
        Some(notified),
        warnings,
    ))
}

/// `crew doing <实例> <一句话>`：Commander 改别人的 `crew.doing`；空串删掉它。
pub fn doing(instance: &str, text: &str) -> Result<Relabeled> {
    let value = report::clean_doing(text)?;
    let live = hc::live_terminals()?;
    let (who, info) = crew_instance(instance, &live)?;
    set_doing(&info, &value)?;
    Ok(relabeled(
        who,
        &info,
        report::DOING_LABEL,
        value,
        None,
        Vec::new(),
    ))
}

/// MCP `crew_doing`：员工只能改**自己**终端的 `crew.doing`。终端按 `HC_TERMINAL_ID` 及其祖先找
/// （[`hc::caller_staff_terminal`]），它的 `crew.staff` 必须就是 MCP 代表的员工。
pub fn doing_self(home: &CrewHome, staff: &StaffName, text: &str) -> Result<Relabeled> {
    let value = report::clean_doing(text)?;
    let Some(info) = hc::caller_staff_terminal(home) else {
        return Err(Error::refused(
            format!(
                "staff {staff} is not running in an hc terminal started by crew, so there is no terminal to label"
            ),
            "crew_doing only works inside a terminal that crew dispatch started; the Commander can set it with crew doing <instance> <text>",
        ));
    };
    if info.label("crew.staff") != Some(staff.as_str()) {
        return Err(Error::refused(
            format!(
                "terminal {} belongs to staff {}, not to {staff}; crew_doing only changes your own terminal",
                info.address,
                info.label("crew.staff").unwrap_or("?")
            ),
            "ask the Commander to change it with crew doing <instance> <text>",
        ));
    }
    set_doing(&info, &value)?;
    let who = Target::of(&Live {
        address: info.address.clone(),
        name: info.name.clone(),
    });
    Ok(relabeled(
        who,
        &info,
        report::DOING_LABEL,
        value,
        None,
        Vec::new(),
    ))
}

fn set_doing(info: &TerminalInfo, value: &str) -> Result<()> {
    hc::set_labels(&info.address, &[(report::DOING_LABEL, value)])
        .map_err(|e| e.context(format!("labeling terminal {} failed", info.address)))
}

/// 找在岗的 crew 实例：名字或地址都行，终端必须带 `crew.staff`（不是 crew 起的终端不改）。
fn crew_instance(value: &str, live: &[Live]) -> Result<(Target, TerminalInfo)> {
    let found = report::find(value, live, "instance")?;
    let info = hc::get_terminal(&found.address)?;
    if info.label("crew.staff").is_none_or(str::is_empty) {
        return Err(Error::refused(
            format!(
                "terminal {} has no crew.staff label, so it is not a crew instance",
                found.address
            ),
            "run crew brief to list the instances crew started",
        ));
    }
    Ok((Target::of(found), info))
}

fn relabeled(
    who: Target,
    info: &TerminalInfo,
    key: &'static str,
    value: String,
    notified: Option<bool>,
    warnings: Vec<String>,
) -> Relabeled {
    Relabeled {
        instance: who.send_to,
        address: info.address.clone(),
        staff: info.label("crew.staff").unwrap_or_default().to_owned(),
        key,
        value,
        notified,
        warnings,
    }
}
