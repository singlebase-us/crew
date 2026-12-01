//! 前台 `crew run` 认领标记的核对（PLAN §3.4、DESIGN 第 22 条）。
//!
//! 前台 `crew run <员工>` 给自己所在的 hc 终端打 `crew.interactive=1` 等 label，agent 退出后摘掉。
//! crew 被 SIGKILL、或 core / WSL 重启后 herdr 把 tab（`keep`）换成新 shell 时，label 会留在用户的
//! shell 上。所以读的一方不只看 label，还要核对认领它的 `crew run` 还在不在前台：认领时记下
//! `crew.pid`（crew 自己的 pid；unix 上只在 crew 是自己进程组的组长时才认领），`hc get` 的
//! `foreground.pid`（unix 上是前台进程组的组长，Windows 上是 shell 的直接子进程）对得上才算数。
//! 只读 hc 给的字段，不读 `/proc`：原生 Windows 的 serve 读 `wsl/` 终端时也判得出。

use super::{INTERACTIVE_LABEL, TerminalInfo};
use std::path::Path;

/// hc label：认领终端的前台 `crew run` 在 `hc get` 里应有的 `foreground.pid`。
pub const PID_LABEL: &str = "crew.pid";

/// 终端身上前台认领标记的状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// 没有 `crew.interactive=1`：不是前台认领的终端（派活起的实例、普通终端）。
    Absent,
    /// 认领它的 `crew run` 还在前台。
    Live,
    /// 有标记，但认领它的 `crew run` 已经不在前台（被杀、重启后的新 shell、被 Ctrl-Z 挂起）：
    /// 当标记不存在。
    Stale,
}

impl TerminalInfo {
    /// 核对前台认领标记。有 `crew.pid` 时比 `foreground.pid`；没有（这个字段之前的旧认领）时看
    /// `foreground.argv` 是不是 `crew run …`。终端已结束（`foreground` 为 `null`）时一律失效。
    pub fn claim(&self) -> Claim {
        if self.label(INTERACTIVE_LABEL) != Some("1") {
            return Claim::Absent;
        }
        let Some(foreground) = &self.foreground else {
            return Claim::Stale;
        };
        let live = match self.label(PID_LABEL).filter(|v| !v.is_empty()) {
            Some(pid) => pid
                .parse::<i64>()
                .is_ok_and(|pid| foreground.pid == Some(pid)),
            None => is_crew_run(&foreground.argv),
        };
        if live { Claim::Live } else { Claim::Stale }
    }

    /// 标记失效时给人看的两行（stderr）：crew 不再把它当员工，以及怎么摘掉。
    pub fn stale_claim_note(&self) -> Option<String> {
        if self.claim() != Claim::Stale {
            return None;
        }
        let clear = self.foreground_clear_command()?;
        let staff = self.label("crew.staff").unwrap_or("?");
        Some(format!(
            "crew: hc terminal {} still carries the labels of a foreground crew run of {staff}, but that crew run is no longer in the foreground, so crew ignores them\n\
             hint: if that crew run is only suspended (Ctrl-Z), resume it with fg; otherwise remove the labels with `{clear}`",
            self.address
        ))
    }
}

/// `crew run …`：程序名去掉扩展名是 `crew`（不分大小写，Windows 上是 `crew.exe`），第二项是 `run`。
fn is_crew_run(argv: &[String]) -> bool {
    let program = argv
        .first()
        .and_then(|p| Path::new(p.rsplit(['/', '\\']).next().unwrap_or(p)).file_stem())
        .and_then(|s| s.to_str());
    program.is_some_and(|p| p.eq_ignore_ascii_case("crew"))
        && argv.get(1).is_some_and(|a| a == "run")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn info(labels: Value, foreground: Value) -> TerminalInfo {
        serde_json::from_value(json!({
            "address": "t1", "pid": 100, "labels": labels, "foreground": foreground,
        }))
        .unwrap()
    }

    fn claimed(pid: Option<&str>) -> Value {
        let mut labels = json!({
            "crew": "1", "crew.staff": "commander", "crew.project": "w", "crew.interactive": "1",
        });
        if let Some(pid) = pid {
            labels["crew.pid"] = json!(pid);
        }
        labels
    }

    fn fg(pid: i64, argv: &[&str]) -> Value {
        json!({ "pid": pid, "argv": argv, "cwd": "/w", "name": argv[0] })
    }

    #[test]
    fn claim_is_live_only_while_its_crew_run_is_the_foreground() {
        let crew = fg(4242, &["crew", "run", "commander"]);
        assert_eq!(
            info(claimed(Some("4242")), crew.clone()).claim(),
            Claim::Live
        );
        // 前台组长是别的进程（例如包一层的脚本）：crew 只在自己是组长时认领、记自己的 pid，
        // 对不上就是失效，不因为外层还活着而一直算有效。
        let wrapped = fg(4241, &["/bin/bash", "/home/u/bin/cr"]);
        assert_eq!(info(claimed(Some("4242")), wrapped).claim(), Claim::Stale);
        // SIGKILL / 重启后：前台回到 shell。
        let shell = fg(100, &["/usr/bin/zsh"]);
        assert_eq!(
            info(claimed(Some("4242")), shell.clone()).claim(),
            Claim::Stale
        );
        // 有 crew.pid 时不看 argv：同一终端里另一个 crew run（pid 不同）不能替旧标记作证。
        let other = fg(5000, &["crew", "run", "commander"]);
        assert_eq!(info(claimed(Some("4242")), other).claim(), Claim::Stale);
        assert_eq!(info(claimed(Some("x")), crew).claim(), Claim::Stale);
        assert_eq!(
            info(claimed(Some("4242")), Value::Null).claim(),
            Claim::Stale
        );
        // 没有 crew.interactive 的终端（派活起的实例）不算认领。
        let dispatched = json!({ "crew": "1", "crew.staff": "fe-dev" });
        assert_eq!(info(dispatched, shell).claim(), Claim::Absent);
    }

    #[test]
    fn claim_without_a_pid_label_falls_back_to_the_foreground_argv() {
        let linux = fg(7120, &["crew", "run", "commander"]);
        assert_eq!(info(claimed(None), linux).claim(), Claim::Live);
        let windows = fg(
            7120,
            &[r"C:\Users\u\.cargo\bin\CREW.EXE", "run", "commander"],
        );
        assert_eq!(info(claimed(None), windows).claim(), Claim::Live);
        let absolute = fg(7120, &["/home/u/.cargo/bin/crew", "run", "x"]);
        assert_eq!(info(claimed(None), absolute).claim(), Claim::Live);
        for argv in [
            &["/usr/bin/zsh"][..],
            &["crew", "brief"][..],
            &["crewmate", "run"][..],
        ] {
            assert_eq!(
                info(claimed(None), fg(1, argv)).claim(),
                Claim::Stale,
                "{argv:?}"
            );
        }
    }

    #[test]
    fn stale_claim_note_names_the_staff_and_the_clear_command() {
        let shell = fg(100, &["/usr/bin/zsh"]);
        let note = info(claimed(Some("4242")), shell)
            .stale_claim_note()
            .unwrap();
        assert_eq!(
            note,
            "crew: hc terminal t1 still carries the labels of a foreground crew run of commander, but that crew run is no longer in the foreground, so crew ignores them\n\
             hint: if that crew run is only suspended (Ctrl-Z), resume it with fg; otherwise remove the labels with `hc label t1 crew= crew.interactive= crew.pid= crew.project= crew.staff=`"
        );
        let live = fg(4242, &["crew", "run", "commander"]);
        assert_eq!(info(claimed(Some("4242")), live).stale_claim_note(), None);
    }
}
