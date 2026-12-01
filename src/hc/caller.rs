//! 调用 crew 的进程在哪个 crew 上岗终端里（DESIGN 第 22 条：员工身份看终端的 hc label `crew.staff`）。
//!
//! 终端地址先看自己的 `HC_TERMINAL_ID`，没有再沿祖先进程找（Linux 读 `/proc`）：祖先的环境在它启动时
//! 就定了，员工在会话里 `env -u CREW_STAFF -u HC_TERMINAL_ID crew …` 只能去掉自己这一层。
//! 这防的是顺手绕过，不防有意对抗（第 9 条）。

use super::{TerminalInfo, get_terminal, same_dir};
use crate::infra::home::CrewHome;
use std::path::Path;

/// 当前进程所在终端的 `crew.staff` label。不在 hc 终端里、终端不是 crew 启动的、终端启动时的
/// `CREW_HOME` 和当前数据目录不同（例如员工用临时数据目录做隔离验证），或 hc 查不到时为 `None`；
/// 查询失败只在 stderr 提示，不挡住命令（没有 hc 的机器上人照常用 CLI）。
pub fn caller_staff(home: &CrewHome) -> Option<String> {
    caller_staff_terminal(home).and_then(|info| staff_of(&info, home.root()))
}

/// 给出 [`caller_staff`] 的那个终端的详情（拒绝写命令时要看它是不是前台会话认领的终端）。
/// 失效的前台认领（[`super::Claim::Stale`]：认领它的 crew run 已不在前台）不算员工身份，
/// stderr 说明并给出摘 label 的命令。
pub fn caller_staff_terminal(home: &CrewHome) -> Option<TerminalInfo> {
    caller_terminal_with(home, |info| {
        if let Some(note) = info.stale_claim_note() {
            eprintln!("{note}");
            return None;
        }
        staff_of(info, home.root()).map(|_| info.clone())
    })
}

/// 当前进程所在终端的地址（`crew brief` 按它判断哪些实例是自己派出去的）。找法与
/// [`caller_staff`] 相同，也要求终端启动时的 `CREW_HOME` 和当前数据目录相同；不在 hc 终端里、
/// 终端属于别的数据目录、或 hc 查不到时为 `None`。
pub fn caller_terminal(home: &CrewHome) -> Option<String> {
    caller_terminal_info(home).map(|info| info.address)
}

/// 同 [`caller_terminal`]，但给出整份详情（`crew brief` 要看它带没带前台会话的 label）。
pub fn caller_terminal_info(home: &CrewHome) -> Option<TerminalInfo> {
    caller_terminal_with(home, |info| {
        same_crew_home(info, home.root()).then(|| info.clone())
    })
}

/// 自己和每个祖先的地址都查：伪造一个不存在的 HC_TERMINAL_ID 不能盖住真正的上岗终端。
fn caller_terminal_with<T>(
    home: &CrewHome,
    pick: impl Fn(&TerminalInfo) -> Option<T>,
) -> Option<T> {
    let own = std::env::var("HC_TERMINAL_ID")
        .ok()
        .filter(|a| !a.is_empty());
    let mut addresses: Vec<String> = own.into_iter().collect();
    for address in ancestor_terminals(home.root()) {
        if !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    addresses.iter().find_map(|address| match get_terminal(address) {
        Ok(info) => pick(&info),
        Err(err) => {
            eprintln!(
                "crew: warning: could not read hc terminal {address} to check for a staff session: {}",
                err.message()
            );
            None
        }
    })
}

/// 终端的 `crew.staff`，前提是它属于这个数据目录（[`same_crew_home`]）。
fn staff_of(info: &TerminalInfo, crew_home: &Path) -> Option<String> {
    let staff = info.label("crew.staff")?;
    same_crew_home(info, crew_home).then(|| staff.to_owned())
}

/// env 包装里的 `CREW_HOME`（`crew run` 总会写）指向同一个数据目录；argv 里没有 `CREW_HOME=` 时
/// （不是经 env 包装启动的）算同一个。
fn same_crew_home(info: &TerminalInfo, crew_home: &Path) -> bool {
    match info.env_var("CREW_HOME") {
        Some(theirs) => same_dir(Path::new(theirs), crew_home),
        None => true,
    }
}

/// 从父进程起往上找第一个带 `HC_TERMINAL_ID` 的祖先，且它的数据目录（`CREW_HOME`，否则 `HOME/.crew`）
/// 和当前进程相同：别的数据目录下的终端不是这份数据里的身份（测试沙箱也靠这条和外层会话隔开）。
#[cfg(target_os = "linux")]
fn ancestor_terminals(crew_home: &Path) -> Vec<String> {
    match parent_pid(std::process::id()) {
        Some(start) => find_terminals(start, parent_pid, environ, crew_home),
        None => Vec::new(),
    }
}

#[cfg(not(target_os = "linux"))]
fn ancestor_terminals(_crew_home: &Path) -> Vec<String> {
    Vec::new()
}

/// 纯函数版本：`parent_of` 给父进程号（到顶返回 `None`），`env_of` 给进程的环境变量。
/// 按由近到远返回不重复的地址。只在读 `/proc` 的 Linux 构建里有调用者，所以那边之外
/// 只在测试里编译——逻辑本身与平台无关，测试在哪个平台都跑。
#[cfg(any(target_os = "linux", test))]
fn find_terminals(
    start: u32,
    parent_of: impl Fn(u32) -> Option<u32>,
    env_of: impl Fn(u32) -> Option<Vec<(String, String)>>,
    crew_home: &Path,
) -> Vec<String> {
    use std::ffi::OsStr;

    let mut found = Vec::new();
    let mut pid = start;
    // 进程树不会太深；上限防止 /proc 读到环时死循环。
    for _ in 0..64 {
        if pid <= 1 {
            break;
        }
        if let Some(env) = env_of(pid) {
            let get = |key: &str| env.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
            if let Some(address) = get("HC_TERMINAL_ID").filter(|a| !a.is_empty()) {
                let theirs =
                    CrewHome::resolve(get("CREW_HOME").map(OsStr::new), get("HOME").map(Path::new));
                let same = theirs.is_ok_and(|t| same_dir(t.root(), crew_home));
                if same && !found.iter().any(|f| f == address) {
                    found.push(address.to_owned());
                }
            }
        }
        match parent_of(pid) {
            Some(parent) => pid = parent,
            None => break,
        }
    }
    found
}

#[cfg(target_os = "linux")]
fn parent_pid(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // 第二列是 `(程序名)`，名字里可能有空格和括号，从最后一个 `)` 之后数。
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(target_os = "linux")]
fn environ(pid: u32) -> Option<Vec<(String, String)>> {
    let raw = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    Some(
        raw.split(|b| *b == 0)
            .filter_map(|item| {
                let item = std::str::from_utf8(item).ok()?;
                let (k, v) = item.split_once('=')?;
                Some((k.to_owned(), v.to_owned()))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> Env {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    type Env = Vec<(String, String)>;
    type Tree = (HashMap<u32, u32>, HashMap<u32, Env>);

    /// 测试里的 `/home/u`：原生 Windows 上要带盘符才算绝对路径，否则
    /// `CrewHome::at` 和 `find_terminals` 比的是两个不同的写法。
    fn home() -> String {
        crate::testutil::native_str("/home/u")
    }

    fn crew_home() -> String {
        crate::testutil::native_str("/home/u/.crew")
    }

    /// 进程树：100（crew）← 90（env -u 之后的 shell）← 80（agent，带 HC_TERMINAL_ID）← 1。
    fn tree(agent_env: Env) -> Tree {
        let parents = HashMap::from([(100, 90), (90, 80), (80, 1)]);
        let envs = HashMap::from([
            (90, env(&[("HOME", &home()), ("PATH", "/bin")])),
            (80, agent_env),
        ]);
        (parents, envs)
    }

    fn find(tree: &Tree, home: &str) -> Vec<String> {
        let (parents, envs) = tree;
        find_terminals(
            90,
            |p| parents.get(&p).copied(),
            |p| envs.get(&p).cloned(),
            Path::new(home),
        )
    }

    #[test]
    fn ancestor_terminal_found_after_env_unset() {
        let t = tree(env(&[
            ("HC_TERMINAL_ID", "t18t"),
            ("CREW_HOME", &crew_home()),
            ("CREW_STAFF", "be"),
        ]));
        assert_eq!(find(&t, &crew_home()), ["t18t"]);
        // 没有 CREW_HOME 的祖先按 HOME/.crew 比较。
        let t = tree(env(&[("HC_TERMINAL_ID", "t3"), ("HOME", &home())]));
        assert_eq!(find(&t, &crew_home()), ["t3"]);
    }

    #[test]
    fn forged_nearer_terminal_does_not_hide_the_real_one() {
        // 员工在 shell 里 `HC_TERMINAL_ID=bogus bash -c 'crew …'`：近处的假地址和远处的上岗终端都要查。
        let (mut parents, mut envs) = tree(env(&[("HC_TERMINAL_ID", "t18t"), ("HOME", &home())]));
        parents.insert(95, 90);
        envs.insert(95, env(&[("HC_TERMINAL_ID", "bogus"), ("HOME", &home())]));
        let t = (parents, envs);
        let (parents, envs) = &t;
        let found = find_terminals(
            95,
            |p| parents.get(&p).copied(),
            |p| envs.get(&p).cloned(),
            &crate::testutil::native("/home/u/.crew"),
        );
        assert_eq!(found, ["bogus", "t18t"]);
    }

    #[test]
    fn ancestor_with_other_crew_home_is_not_the_caller() {
        let t = tree(env(&[
            ("HC_TERMINAL_ID", "t18t"),
            ("CREW_HOME", &crew_home()),
        ]));
        assert!(find(&t, &crate::testutil::native_str("/tmp/sandbox/crew")).is_empty());
    }

    #[test]
    fn no_terminal_in_ancestry_is_none() {
        let t = tree(env(&[("HOME", &home())]));
        assert!(find(&t, &crew_home()).is_empty());
    }

    fn info(argv: &[&str], staff: Option<&str>) -> TerminalInfo {
        serde_json::from_value(serde_json::json!({
            "address": "t5",
            "argv": argv,
            "labels": staff.map(|s| serde_json::json!({"crew": "1", "crew.staff": s})),
        }))
        .unwrap()
    }

    #[test]
    fn staff_label_counts_only_for_same_crew_home() {
        let argv = [
            "/usr/bin/env",
            "PATH=/bin",
            "CREW_HOME=/home/u/.crew",
            "CREW_STAFF=be",
            "/n/pi",
            "--x=1",
        ];
        let home = Path::new("/home/u/.crew");
        assert_eq!(
            staff_of(&info(&argv, Some("be")), home).as_deref(),
            Some("be")
        );
        // 员工用临时数据目录做隔离验证：不是这份数据里的员工会话。
        assert_eq!(
            staff_of(&info(&argv, Some("be")), Path::new("/tmp/x")),
            None
        );
        assert_eq!(staff_of(&info(&argv, None), home), None);
        // 不经 env 包装启动的终端只看 label。
        assert_eq!(
            staff_of(&info(&["/n/pi", "CREW_HOME=/elsewhere"], Some("be")), home).as_deref(),
            Some("be")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn proc_parent_of_self_matches_std() {
        assert_eq!(
            parent_pid(std::process::id()),
            Some(std::os::unix::process::parent_id())
        );
    }
}
