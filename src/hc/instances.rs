//! 在岗实例的父子树（PLAN §4.8）。
//!
//! hc 只给出每个终端的 `parent` 地址；这里把 crew 实例按父子关系组装成树，
//! 父不是 crew 实例时按父终端分组。组装是纯函数，hc 调用都在 `crate::hc`。

use crate::error::{Error, Result};
use crate::hc;
use crate::hc::report;
use crate::hc::{LabelCache, ShellCache, TerminalInfo, WorkClock};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Mutex;

/// `/api/instances` 的结果：`hc ls --json --label crew=1` 的输出去掉远端终端
/// （[`hc::is_remote_address`]），其余字段原样保留，另加 `tree`；没有终端名的对象再加
/// `staff`（[`with_staff`]；网页 shell 里前台 `crew run` 的有名终端也补，见那里）。
///
/// 第二次调用（`hc ls --json --all`，给非 crew 父终端找名字）失败时不报错，
/// 组头只剩地址、`present` 为 `null`，因为树本身只依赖第一次调用。
///
/// 每个实例对象另加显示名、汇报关系与「在干什么」（[`with_relations`]，PLAN §4.8 / §4.33）：
/// 这三项每轮现问一次 `hc get`，不吃 [`LabelCache`] 的缓存。`commanders` 是 `role = commander`
/// 的员工名，汇报对象不在岗时按它找回退的 Commander。
pub fn list(
    labels: &mut LabelCache,
    shell_cache: &mut ShellCache,
    commanders: &[String],
    clock: &Mutex<WorkClock>,
) -> Result<Value> {
    let crew = hc::list_crew_instances()?;
    let all = hc::list_all_terminals().ok();
    let claimed = hc::list_claimed().ok();
    let checked = checked(
        crew,
        all.as_ref(),
        claimed.as_ref(),
        labels,
        hc::get_terminal,
    );
    let mut out = with_staff(checked, labels, hc::get_terminal);
    // 网页新开的 shell（PLAN §4.26 WB1）：label 之外还要 argv 是 crew 的包装命令（按地址缓存）；
    // 读不到只让这一组是 null，其余照常。
    let shells = hc::list_shells()
        .ok()
        .map(|listed| page_shells(&listed, shell_cache, hc::get_terminal))
        .unwrap_or(Value::Null);
    // shell 的地址并进同一轮 `hc get`：`page_shells` 那次只核对 argv（查到一次就一直有效），
    // 用它的结果当显示名会让 shell 改名停在第一次；并进来的话每轮都现问，和别的行一样新。
    let shell_addresses: Vec<String> = shells
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| str_field(row, "address").map(str::to_owned))
        .collect();
    let infos = with_relations(
        &mut out,
        all.as_ref(),
        &shell_addresses,
        |staff| commanders.iter().any(|c| c == staff),
        hc::get_terminal,
    );
    with_work(&mut out, &infos, clock);
    let shells = with_shell_aliases(shells, &infos);
    if let Some(object) = out.as_object_mut() {
        object.insert("shells".to_owned(), shells);
    }
    Ok(out)
}

/// 给没有终端名的终端补 `staff`（PLAN §4.8、DESIGN 第 24 条）。
///
/// 前台 `crew run` 给正在跑的终端打 `crew.staff` label，但 hc 不能改终端名，所以那个终端的
/// `name` 是 `null`：`terminals[]` 和 `tree[].parent` 里 `name` 为空的对象用这个字段带上员工名，
/// 界面才显示得出 title 而不是「未命名」。
///
/// 有名字的终端一般不加 `staff` 字段；例外是网页 shell（名字 `shell-<n>`）里前台 `crew run` 的
/// 那一刻（[`TerminalInfo::claim`] 有效）：名字不是这个员工的实例，不补员工名左栏就一直显示 shell
/// 的名字（用户 2026-12-03，PLAN §4.26）。前台退出、标签摘掉后认领失效，这个字段也跟着没有。
///
/// 显示名（`crew.alias`）不在这里补：它每轮都变，跟着 [`with_relations`] 现问的那次 `hc get` 一起
/// 写进 `terminals[]`、`tree[].parent` 与 `shells[]`（每个地址每轮一次 `hc get`）。
pub fn with_staff(
    mut crew: Value,
    labels: &mut LabelCache,
    mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
) -> Value {
    let staff = nameless(&crew);
    labels.fill(staff.iter().map(String::as_str), &mut fetch);
    let lookup = |address: &str| labels.staff(address).map_or(Value::Null, |s| json!(s));
    let stamp = |value: &mut Value| {
        let Some(address) = str_field(value, "address").map(str::to_owned) else {
            return;
        };
        let claimed = labels
            .get(&address)
            .is_some_and(|info| info.claim() == hc::Claim::Live);
        if str_field(value, "name").is_some() && !claimed {
            return;
        }
        if let Some(map) = value.as_object_mut() {
            map.insert("staff".to_owned(), lookup(&address));
        }
    };
    if let Some(terms) = crew.get_mut("terminals").and_then(Value::as_array_mut) {
        for terminal in terms.iter_mut() {
            stamp(terminal);
        }
    }
    if let Some(groups) = crew.get_mut("tree").and_then(Value::as_array_mut) {
        for group in groups.iter_mut() {
            if let Some(parent) = group.get_mut("parent").filter(|p| !p.is_null()) {
                stamp(parent);
            }
        }
    }
    crew
}

/// 给 `terminals[]` 与 `tree[].parent` 里的每个终端对象加 `alias`、`doing`、`reports_to`、
/// `liaisons`（[`report::Relation`]，PLAN §4.8 / §4.33）。标签随时会变（`crew doing`、
/// `crew alias`、前台认领与退出都会改），所以每次现问 `hc get`、不走 [`LabelCache`]；问不到的终端
/// 这几项都是空的。`extra` 是不在这棵树里、但同一轮也要现问显示名的地址（网页新开的 shell，
/// [`with_shell_aliases`] 用返回结果给它们补 `alias`）。在岗名单取 `all`（去掉 finished），
/// 拿不到时退回 `terminals[]`。返回这一轮问到的终端，供调用方给别的对象补字段。
pub fn with_relations(
    crew: &mut Value,
    all: Option<&Value>,
    extra: &[String],
    is_commander: impl Fn(&str) -> bool,
    mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
) -> HashMap<String, TerminalInfo> {
    let mut addresses: Vec<String> = Vec::new();
    let mut parents: HashMap<String, String> = HashMap::new();
    for terminal in terminals(crew) {
        if let Some(address) = str_field(terminal, "address") {
            addresses.push(address.to_owned());
            if let Some(parent) = str_field(terminal, "parent") {
                parents.insert(address.to_owned(), parent.to_owned());
            }
        }
    }
    for group in crew
        .get("tree")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(address) = group.get("parent").and_then(|p| str_field(p, "address"))
            && !addresses.iter().any(|a| a == address)
        {
            addresses.push(address.to_owned());
        }
    }
    for address in extra {
        if !addresses.iter().any(|a| a == address) {
            addresses.push(address.clone());
        }
    }
    let infos: HashMap<String, TerminalInfo> = addresses
        .iter()
        .filter_map(|a| fetch(a).ok().map(|info| (a.clone(), info)))
        .collect();
    let live = report::live_of(all.unwrap_or(crew));
    let relation = |address: &str| {
        let Some(info) = infos.get(address) else {
            return report::Relation::default();
        };
        let parent = parents.get(address).map(String::as_str);
        let commander = report::commander_for(info, infos.values(), &is_commander, parent);
        report::Relation::of(info, &live, commander.as_deref(), parent)
    };
    let stamp = |value: &mut Value| {
        let Some(address) = str_field(value, "address").map(str::to_owned) else {
            return;
        };
        let alias = infos.get(&address).map_or(Value::Null, alias_of);
        let seen = infos
            .get(&address)
            .and_then(seen_turn_of)
            .map_or(Value::Null, |turn| json!(turn));
        if let Some(map) = value.as_object_mut() {
            map.insert("alias".to_owned(), alias);
            map.insert("seen_turn".to_owned(), seen);
            relation(&address).insert_into(map);
        }
    };
    if let Some(terms) = crew.get_mut("terminals").and_then(Value::as_array_mut) {
        for terminal in terms.iter_mut() {
            stamp(terminal);
        }
    }
    if let Some(groups) = crew.get_mut("tree").and_then(Value::as_array_mut) {
        for group in groups.iter_mut() {
            if let Some(parent) = group.get_mut("parent").filter(|p| !p.is_null()) {
                stamp(parent);
            }
        }
    }
    infos
}

/// 给 `terminals[]` 与 `tree[].parent` 的每个终端对象加 `work`（PLAN §4.38）：这次工作的累计与当前段，
/// 按同一轮 [`with_relations`] 现问的 `hc get`（`infos`）去问计时表；问不到 `hc get`、或计时表与 hc
/// 对不上时是 `null`。锁只在查表时拿，hc 调用都在锁外。
pub fn with_work(
    crew: &mut Value,
    infos: &HashMap<String, TerminalInfo>,
    clock: &Mutex<WorkClock>,
) {
    // 计时表只是缓存，状态机的每一步都不会写一半：锁中毒时照用，`work` 键始终在（`{…} | null`）。
    let clock = clock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let stamp = |value: &mut Value| {
        let work = str_field(value, "address")
            .and_then(|address| infos.get(address))
            .and_then(|info| {
                clock.work(
                    &info.address,
                    info.status_state(),
                    info.turn.unwrap_or(0),
                    info.status_ms,
                )
            });
        if let Some(map) = value.as_object_mut() {
            map.insert(
                "work".to_owned(),
                serde_json::to_value(work).unwrap_or(Value::Null),
            );
        }
    };
    if let Some(terms) = crew.get_mut("terminals").and_then(Value::as_array_mut) {
        for terminal in terms.iter_mut() {
            stamp(terminal);
        }
    }
    if let Some(groups) = crew.get_mut("tree").and_then(Value::as_array_mut) {
        for group in groups.iter_mut() {
            if let Some(parent) = group.get_mut("parent").filter(|p| !p.is_null()) {
                stamp(parent);
            }
        }
    }
}

/// 给 `shells[]` 的每一行补 `alias`（没有时是 `null`）：值来自 [`with_relations`] 同一轮现问的
/// `hc get`（`page_shells` 那次只核对 argv，不该拿来当显示名，见 [`list`]）。
fn with_shell_aliases(mut rows: Value, infos: &HashMap<String, TerminalInfo>) -> Value {
    if let Some(array) = rows.as_array_mut() {
        for row in array.iter_mut() {
            let Some(address) = str_field(row, "address") else {
                continue;
            };
            let alias = infos.get(address).map_or(Value::Null, alias_of);
            if let Some(map) = row.as_object_mut() {
                map.insert("alias".to_owned(), alias);
            }
        }
    }
    rows
}

/// 显示名（`crew.alias`）的 JSON 值：空 label 当没有（写空就是删除）。
fn alias_of(info: &TerminalInfo) -> Value {
    info.label(hc::ALIAS_LABEL)
        .filter(|v| !v.is_empty())
        .map_or(Value::Null, |a| json!(a))
}

/// 已读标签 `herdr.seen` 的值（PLAN §4.8）：十进制非负整数才算，缺或别的写法都是 `None`
/// （缺标签不等于 0：没有它时前端照 hc 的原值显示）。
fn seen_turn_of(info: &TerminalInfo) -> Option<u64> {
    let raw = info.label(hc::SEEN_LABEL)?;
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

/// 没有终端名、需要问 `crew.staff` 的地址（去重，保持出现顺序）。
fn nameless(crew: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |value: &Value| {
        if str_field(value, "name").is_some() {
            return;
        }
        if let Some(address) = str_field(value, "address")
            && !out.iter().any(|seen| seen == address)
        {
            out.push(address.to_owned());
        }
    };
    for terminal in terminals(crew) {
        push(terminal);
    }
    for group in crew
        .get("tree")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(parent) = group.get("parent").filter(|p| !p.is_null()) {
            push(parent);
        }
    }
    out
}

/// 核对过前台认领的在岗列表与树（左栏和协作图共用，PLAN §4.8）：
///
/// - 前台认领已失效的终端（[`hc::Claim::Stale`]：认领它的 crew run 已不在前台，label 是残留）
///   从 `terminals[]` 里去掉，挂在它下面的实例照「父不是 crew 实例」分组；
/// - 认领有效、没有 `parent` 的终端（前台 `crew run`，通常是 Commander）自己当组头，它的实例
///   挂在下面，不再挤进 `parent: null` 组；它仍留在 `terminals[]` 里。
///
/// 要核对的是 `claimed`（`hc ls --label crew.interactive=1`，[`hc::list_claimed`]）里的地址，
/// 不管有没有终端名（`hc run --name` 起的终端里也能前台 `crew run`），再加上没有名字的终端
/// （补 `staff` 本来就要问，[`with_staff`]；`claimed` 拿不到时靠它兜底）。和补 `staff` 共用缓存；
/// 认领过的地址每次重新问，前台会变（[`LabelCache::refresh`]）。
pub fn checked(
    mut crew: Value,
    all: Option<&Value>,
    claimed: Option<&Value>,
    labels: &mut LabelCache,
    fetch: impl FnMut(&str) -> Result<TerminalInfo>,
) -> Value {
    drop_remote(&mut crew);
    let mut addresses = nameless(&crew);
    let rows: Vec<&str> = terminals(&crew)
        .iter()
        .filter_map(|t| str_field(t, "address"))
        .collect();
    for address in claimed
        .map(terminals)
        .unwrap_or(&[])
        .iter()
        .filter_map(|t| str_field(t, "address"))
    {
        if rows.contains(&address) && !addresses.iter().any(|a| a == address) {
            addresses.push(address.to_owned());
        }
    }
    labels.refresh(addresses.iter().map(String::as_str), fetch);
    let claim = |address: &str| {
        labels
            .get(address)
            .map_or(hc::Claim::Absent, TerminalInfo::claim)
    };
    if let Some(terms) = crew.get_mut("terminals").and_then(Value::as_array_mut) {
        terms.retain(|t| !str_field(t, "address").is_some_and(|a| claim(a) == hc::Claim::Stale));
    }
    let headers: Vec<&str> = addresses
        .iter()
        .map(String::as_str)
        .filter(|a| claim(a) == hc::Claim::Live)
        .collect();
    let tree = tree(&crew, all, &headers);
    if let Value::Object(map) = &mut crew {
        map.insert("tree".to_owned(), tree);
    }
    crew
}

fn drop_remote(crew: &mut Value) {
    if let Some(terms) = crew.get_mut("terminals").and_then(Value::as_array_mut) {
        terms.retain(|t| !str_field(t, "address").is_some_and(hc::is_remote_address));
    }
}

/// 去掉 `crew` 里的远端终端，再加上 `tree` 字段，其余字段原样保留。不核对前台认领
/// （没有组头要提升）；网页接口用 [`checked`]。
pub fn with_tree(mut crew: Value, all: Option<&Value>) -> Value {
    drop_remote(&mut crew);
    let tree = tree(&crew, all, &[]);
    if let Value::Object(map) = &mut crew {
        map.insert("tree".to_owned(), tree);
    }
    crew
}

/// 网页要对一个终端做的事。哪些终端放行对两者相同（左栏列得出的本机终端），只有拒绝时的文案不同。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// 右键「退出」：`hc kill`（PLAN §4.23 第 16 项）。
    End,
    /// 读当前目录：`hc get` 的 `foreground.cwd`（PLAN §4.26 WK4-cwd）。
    ReadCwd,
    /// 起显示名（右键「重命名」、双击）：`hc label` 写 `crew.alias`（PLAN §4.8）。
    Alias,
    /// 已读：人在界面里看过这个终端，`hc label` 写 `herdr.seen`（PLAN §4.23 第 18 项）。
    Seen,
}

impl Access {
    fn remote_hint(self) -> &'static str {
        match self {
            Access::End => {
                "end it from the crew serve of that machine; this page only ends terminals on this machine"
            }
            Access::ReadCwd => {
                "ask the crew serve of that machine; this page only reads terminals on this machine"
            }
            Access::Alias => {
                "rename it from the crew serve of that machine; this page only renames terminals on this machine"
            }
            Access::Seen => {
                "mark it seen from the crew serve of that machine; this page only marks terminals on this machine"
            }
        }
    }

    fn unknown_hint(self) -> &'static str {
        match self {
            Access::End => {
                "reload the page; the instance list shows the addresses that can be ended"
            }
            Access::ReadCwd => {
                "reload the page; the instance list shows the addresses whose directory can be read"
            }
            Access::Alias => {
                "reload the page; the instance list shows the addresses that can be renamed"
            }
            Access::Seen => {
                "reload the page; the instance list shows the terminals that are still there"
            }
        }
    }

    fn refused(self, address: &str) -> Error {
        match self {
            Access::End => Error::refused(
                format!(
                    "terminal {address} is neither a staff instance, the parent of one, nor a shell opened from the page, so the page will not end it"
                ),
                "only the instances, group headers and shells listed in the sidebar can be ended here; end other terminals with hc kill",
            ),
            Access::ReadCwd => Error::refused(
                format!(
                    "terminal {address} is neither a staff instance, the parent of one, nor a shell opened from the page, so the page will not read its directory"
                ),
                "only the instances, group headers and shells listed in the sidebar are available here; read other terminals with hc get",
            ),
            Access::Alias => Error::refused(
                format!(
                    "terminal {address} is neither a staff instance, the parent of one, nor a shell opened from the page, so the page will not set a display name for it"
                ),
                "only the instances, group headers and shells listed in the sidebar can get a display name here; set one for other terminals with crew alias",
            ),
            Access::Seen => Error::refused(
                format!(
                    "terminal {address} is neither a staff instance, the parent of one, nor a shell opened from the page, so the page will not mark it seen"
                ),
                "only the instances, group headers and shells listed in the sidebar can be marked seen here",
            ),
        }
    }
}

/// 网页只碰左栏列得出的本机终端——crew 实例（`hc ls --label crew=1` 里的本机终端）、某个这样的
/// 实例的 `parent`（组头，通常是 Commander）、或网页新开的 shell（label 加 argv，[`hc::is_page_shell`]）。
/// 别的终端（用户自己的 shell、没被员工引用的终端）都拒绝，网页不能用来结束或查看任意终端。
///
/// 判断用的是此刻的 `hc ls`，和左栏同一来源；不在里面时再查 `hc ls --all` 分出「没有这个终端」
/// （404）和「有但不归网页管」（409）。远端地址一律 409，不调 hc。放行网页 shell 时已经 `hc get`
/// 过这个地址，结果一并返回，调用方不必再查一次。
pub fn sidebar_terminal(address: &str, access: Access) -> Result<Option<TerminalInfo>> {
    if hc::is_remote_address(address) {
        return Err(Error::refused(
            format!("terminal {address} is on another machine"),
            access.remote_hint(),
        ));
    }
    let crew = hc::list_crew_instances()?;
    // 先看员工实例与组头；不是再问一次网页新开的 shell（多数请求不必多一次 hc ls）。
    // shell 还要核对这一个地址的 argv：现查、不用缓存，判断不靠可能过期的数据。
    let mut stale = false;
    if stoppable(&crew, None, address) {
        if !claimable_row(&crew, address) {
            return Ok(None);
        }
        // 没人挂在下面的实例：可能是前台认领的终端（有没有终端名都可能），现查认领还在不在（[`checked`]）。
        // 查不到时照左栏的做法当它还在（[`checked`] 对 get 失败的地址照列）。
        match hc::get_terminal(address) {
            Ok(info) if info.claim() == hc::Claim::Stale => stale = true,
            Ok(info) => return Ok(Some(info)),
            Err(_) => return Ok(None),
        }
    }
    if !stale {
        let shells = hc::list_shells()?;
        if stoppable(&crew, Some(&shells), address)
            && let Ok(info) = hc::get_terminal(address)
            && hc::is_page_shell(&info)
        {
            return Ok(Some(info));
        }
    }
    let all = hc::list_all_terminals()?;
    let known = terminals(&all)
        .iter()
        .any(|t| str_field(t, "address") == Some(address));
    if !known {
        return Err(Error::not_found(
            format!("hc has no terminal {address}"),
            access.unknown_hint(),
        ));
    }
    Err(access.refused(address))
}

/// 网页右键「退出」（DESIGN 第 12 条）：只结束左栏列得出的本机终端（[`sidebar_terminal`]）。
/// 结束组头时 hc 会连带结束以它为 parent 的实例（`hc run` 默认 `die_with_parent`），这是 hc 的
/// 语义，这里不拦（PLAN §4.23 第 16 项）。
pub fn stop(address: &str) -> Result<()> {
    sidebar_terminal(address, Access::End)?;
    eprintln!("crew: ending terminal {address} (hc kill, requested from the page)");
    hc::kill(address)
}

/// 网页读终端的当前目录（PLAN §4.26 WK4-cwd）：放行规则同「退出」（[`sidebar_terminal`]），
/// 目录取 `hc get` 的 `foreground.cwd`，没有时回退启动目录（[`hc::TerminalCwd::from_info`]）。
pub fn current_dir(address: &str) -> Result<hc::TerminalCwd> {
    let info = match sidebar_terminal(address, Access::ReadCwd)? {
        Some(info) => info,
        None => hc::get_terminal(address)?,
    };
    hc::TerminalCwd::from_info(&info)
}

/// 显示名上限（字符数）：左栏一行放得下，长名字只会被截断。
const ALIAS_MAX_CHARS: usize = 40;

/// 网页重命名实例（PLAN §4.8）：放行规则同「退出」（[`sidebar_terminal`]），只写 `crew.alias`，
/// 不动实例名与地址。
pub fn alias_from_page(address: &str, alias: Option<&str>) -> Result<Option<String>> {
    // 放行判定已经查过这个终端，不再 `hc get` 一次。
    sidebar_terminal(address, Access::Alias)?;
    let value = alias_value(alias)?;
    write_alias(address, value)
}

/// 重命名实例：写 `crew.alias` label（`crew alias` 与网页共用）。`alias` 为空（`None`、空串、
/// 只有空白）就是删除 label、恢复默认显示名。显示名只影响界面与 `crew brief` 的显示，
/// 实例名与地址不变（hc 不能改终端名）。终端不存在时拒绝：以已结束的终端也能 `hc label`，
/// 先问一次 `hc get` 才不至于把 label 写到一个打错字的地址上。
pub fn alias(address: &str, alias: Option<&str>) -> Result<Option<String>> {
    let value = alias_value(alias)?;
    hc::get_terminal(address)?;
    write_alias(address, value)
}

/// 网页「看过」一个终端之后（PLAN §4.23 第 18 项）：`seen_turn` 是写完后 `herdr.seen` 的值，
/// `written` 说这次有没有写。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Seen {
    pub address: String,
    pub seen_turn: u64,
    pub written: bool,
}

/// 网页写已读 `herdr.seen=<turn>`（PLAN §4.23 第 18 项，herdr-app `docs/labels.md`）：放行规则同
/// 「退出」（[`sidebar_terminal`]）；`turn` 不能超过 hc 此刻的轮次（写大了会把以后几轮的「完成」
/// 都吞掉）；只往上写，label 缺或不是整数时也写。读与写之间别的客户端写了，按约定后写的赢。
pub fn seen_from_page(address: &str, turn: u64) -> Result<Seen> {
    let info = match sidebar_terminal(address, Access::Seen)? {
        Some(info) => info,
        None => hc::get_terminal(address)?,
    };
    let decision = seen_decision(&info, turn)?;
    if decision.written {
        hc::set_labels(address, &[(hc::SEEN_LABEL, &turn.to_string())])?;
    }
    Ok(decision)
}

/// [`seen_from_page`] 的判断（纯函数）：拒绝、不写或写。
fn seen_decision(info: &TerminalInfo, turn: u64) -> Result<Seen> {
    let current = info.turn.unwrap_or(0);
    if turn > current {
        return Err(Error::invalid(
            format!(
                "terminal {} is at turn {current}, so turn {turn} cannot have been seen yet",
                info.address
            ),
            "reload the instance list and send the turn it shows for this terminal",
        ));
    }
    Ok(match seen_turn_of(info) {
        Some(seen) if seen >= turn => Seen {
            address: info.address.clone(),
            seen_turn: seen,
            written: false,
        },
        _ => Seen {
            address: info.address.clone(),
            seen_turn: turn,
            written: true,
        },
    })
}

/// 写 `crew.alias`；空值是删除 label（hc 的 `key=` 就是摘掉）。
fn write_alias(address: &str, value: Option<String>) -> Result<Option<String>> {
    hc::set_labels(
        address,
        &[(hc::ALIAS_LABEL, value.as_deref().unwrap_or(""))],
    )?;
    Ok(value)
}

/// 规范化用户输入的显示名：去首尾空白；空白就是删除。太长、带控制字符、像凭据都拒绝：
/// 值会写进 hc 的 label 并出现在 `hc get` 的输出里，和一个数据文件里的凭据同样不能留。
fn alias_value(alias: Option<&str>) -> Result<Option<String>> {
    let Some(alias) = alias.map(str::trim).filter(|alias| !alias.is_empty()) else {
        return Ok(None);
    };
    let chars = alias.chars().count();
    if chars > ALIAS_MAX_CHARS {
        return Err(Error::invalid(
            format!("the display name is {chars} characters long; the limit is {ALIAS_MAX_CHARS}"),
            format!(
                "use a name of at most {ALIAS_MAX_CHARS} characters; the instance name and address stay unchanged"
            ),
        ));
    }
    if alias.chars().any(char::is_control) {
        return Err(Error::invalid(
            "the display name contains a control character",
            "use a plain name without tabs, newlines or other control characters",
        ));
    }
    if alias.chars().any(is_invisible) {
        return Err(Error::invalid(
            "the display name contains an invisible character",
            "use a plain name without zero-width, bidi-override or line-separator characters; crew brief prints the name as is, and they can reorder or break its line",
        ));
    }
    crate::infra::secrets::check(alias, "the display name")?;
    Ok(Some(alias.to_owned()))
}

/// Unicode 的 Cf（格式字符）与 Zl / Zp（行、段分隔符）：`char::is_control` 只覆盖 Cc。
/// 这些字符在终端里不可见，却能把 `crew brief` 一行后面的状态和地址显示得颠倒，或直接换行；
/// 名字是给人读的，不需要它们。Cf 区段按 Unicode 分类表抄（Rust 标准库不提供 general
/// category），加一个字符时要连同它的区段一起加。
fn is_invisible(ch: char) -> bool {
    matches!(ch,
        '\u{00AD}'
        | '\u{0600}'..='\u{0605}'
        | '\u{061C}'
        | '\u{06DD}'
        | '\u{070F}'
        | '\u{0890}'..='\u{0891}'
        | '\u{08E2}'
        | '\u{180E}'
        | '\u{200B}'..='\u{200F}'
        | '\u{2028}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{206F}'
        | '\u{FEFF}'
        | '\u{FFF9}'..='\u{FFFB}'
        | '\u{110BD}'
        | '\u{110CD}'
        | '\u{13430}'..='\u{1343F}'
        | '\u{1BCA0}'..='\u{1BCA3}'
        | '\u{1D173}'..='\u{1D17A}'
        | '\u{E0001}'
        | '\u{E0020}'..='\u{E007F}'
    )
}

/// `address` 是不是左栏里的一行：本机 crew 实例，或本机 crew 实例的 `parent`。
/// `hc ls --label crew.shell=1` 的本机终端里，argv 也对得上的那些（[`hc::is_page_shell`]）；
/// 结果按地址缓存，不在这次列表里的地址从缓存里清掉。
pub fn page_shells(
    listed: &Value,
    cache: &mut ShellCache,
    mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
) -> Value {
    let rows: Vec<&Value> = terminals(listed)
        .iter()
        .filter(|t| !str_field(t, "address").is_some_and(hc::is_remote_address))
        .collect();
    let live: Vec<&str> = rows
        .iter()
        .filter_map(|t| str_field(t, "address"))
        .collect();
    cache.retain(|address| live.contains(&address));
    Value::Array(
        rows.into_iter()
            .filter(|t| {
                str_field(t, "address").is_some_and(|address| cache.verified(address, &mut fetch))
            })
            .cloned()
            .collect(),
    )
}

/// `address` 在 `crew` 里是一行实例、又不是谁的 `parent`：左栏列不列它要看前台认领是否有效
/// （失效时左栏不列，[`checked`]）。
fn claimable_row(crew: &Value, address: &str) -> bool {
    let rows = terminals(crew);
    let own = rows
        .iter()
        .any(|t| str_field(t, "address") == Some(address));
    own && !rows.iter().any(|t| str_field(t, "parent") == Some(address))
}

pub fn stoppable(crew: &Value, shells: Option<&Value>, address: &str) -> bool {
    let local = |t: &&Value| !str_field(t, "address").is_some_and(hc::is_remote_address);
    let staff_row = terminals(crew).iter().filter(local).any(|t| {
        str_field(t, "address") == Some(address) || str_field(t, "parent") == Some(address)
    });
    // 网页新开的 shell 只认它自己，不认它的父终端（它本来就没有父终端）。
    let shell_row = shells.is_some_and(|shells| {
        terminals(shells)
            .iter()
            .filter(local)
            .any(|t| str_field(t, "address") == Some(address))
    });
    staff_row || shell_row
}

fn terminals(value: &Value) -> &[Value] {
    value
        .get("terminals")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn str_field<'a>(terminal: &'a Value, key: &str) -> Option<&'a str> {
    terminal
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// 组装树。`all` 为 `None` 表示全量列表拿不到（父终端是否存在未知）。`headers` 里的实例
/// （有效的前台认领）没有 crew 父时自己当组头，子树挂在组下，自己不再作为节点出现。
pub fn tree(crew: &Value, all: Option<&Value>, headers: &[&str]) -> Value {
    // 没有地址的终端没法被引用，也没法挂到树上；hc 正常输出不会出现。
    let nodes: Vec<&str> = terminals(crew)
        .iter()
        .filter_map(|t| str_field(t, "address"))
        .collect();
    let parents: Vec<Option<&str>> = terminals(crew)
        .iter()
        .filter(|t| str_field(t, "address").is_some())
        .map(|t| str_field(t, "parent"))
        .collect();
    let index: HashMap<&str, usize> = nodes.iter().enumerate().map(|(i, a)| (*a, i)).collect();

    let mut crew_parent: Vec<Option<usize>> = parents
        .iter()
        .map(|p| p.and_then(|p| index.get(p).copied()))
        .collect();
    let mut cycle = vec![false; nodes.len()];
    break_cycles(&nodes, &mut crew_parent, &mut cycle);

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (i, parent) in crew_parent.iter().enumerate() {
        if let Some(j) = parent {
            children[*j].push(i);
        }
    }

    // 组键：父地址；环上断开的节点和没有父的节点归入 None 组。
    let mut groups: Vec<(Option<&str>, Vec<usize>)> = Vec::new();
    for i in 0..nodes.len() {
        if crew_parent[i].is_some() {
            continue;
        }
        if !cycle[i] && parents[i].is_none() && headers.contains(&nodes[i]) {
            groups.push((Some(nodes[i]), children[i].clone()));
            continue;
        }
        let key = if cycle[i] { None } else { parents[i] };
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, roots)) => roots.push(i),
            None => groups.push((key, vec![i])),
        }
    }

    let all_index: Option<HashMap<&str, &Value>> = all.map(|all| {
        terminals(all)
            .iter()
            .filter_map(|t| str_field(t, "address").map(|a| (a, t)))
            .collect()
    });

    Value::Array(
        groups
            .into_iter()
            .map(|(key, roots)| {
                let parent = key.map_or(Value::Null, |addr| parent_info(addr, all_index.as_ref()));
                let children: Vec<Value> = roots
                    .into_iter()
                    .map(|i| node(i, &nodes, &children, &cycle))
                    .collect();
                json!({ "parent": parent, "children": children })
            })
            .collect(),
    )
}

fn parent_info(address: &str, all: Option<&HashMap<&str, &Value>>) -> Value {
    let found = all.and_then(|all| all.get(address).copied());
    let pick = |key: &str| {
        found
            .and_then(|t| str_field(t, key))
            .map_or(Value::Null, |s| Value::String(s.to_owned()))
    };
    let present = match all {
        Some(_) => Value::Bool(found.is_some()),
        None => Value::Null,
    };
    json!({
        "address": address,
        "name": pick("name"),
        "agent": pick("agent"),
        "status": pick("status"),
        "state": pick("state"),
        "where": pick("where"),
        "present": present,
    })
}

fn node(i: usize, nodes: &[&str], children: &[Vec<usize>], cycle: &[bool]) -> Value {
    let mut map = Map::new();
    map.insert("address".to_owned(), Value::String(nodes[i].to_owned()));
    if cycle[i] {
        map.insert("cycle".to_owned(), Value::Bool(true));
    }
    let kids = children[i]
        .iter()
        .map(|&k| node(k, nodes, children, cycle))
        .collect();
    map.insert("children".to_owned(), Value::Array(kids));
    Value::Object(map)
}

/// 沿 crew 父链找环；每个环在地址最小的节点处断开（确定性，与 hc 输出顺序无关）。
fn break_cycles(nodes: &[&str], crew_parent: &mut [Option<usize>], cycle: &mut [bool]) {
    for start in 0..nodes.len() {
        let mut path = Vec::new();
        let mut cur = Some(start);
        while let Some(i) = cur {
            if let Some(pos) = path.iter().position(|&p| p == i) {
                let members = &path[pos..];
                if let Some(&cut) = members.iter().min_by_key(|&&m| nodes[m]) {
                    crew_parent[cut] = None;
                    cycle[cut] = true;
                }
                break;
            }
            path.push(i);
            cur = crew_parent[i];
        }
    }
}

#[cfg(test)]
mod tests;
