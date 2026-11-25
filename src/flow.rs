//! 协作图（PLAN §4.16–§4.17）：`/api/flow/graph` 的组装。
//!
//! 纯组装，不调 hc：hc 的结果（`instances::with_tree` 的输出、`hc ls --json --all`、
//! `hc get` 的 label）由 `serve` 传进来。节点集合只由 [`node_set`] 算出，
//! `/api/flow/activity`（[`activity`]）用同一个函数，两个接口的地址才能对上。

use crate::agent::AgentKind;
use crate::agent::transcript::{Event, Line, Record};
use crate::error::Result;
use crate::hc::{self, TerminalInfo};
use crate::staff::profile::Profile;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// 节点的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// 不是 crew 启动的组头终端（例如 Commander）。
    Root,
    /// crew 实例（带 `crew=1` 的终端）。
    Staff,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Root => "root",
            NodeKind::Staff => "staff",
        }
    }
}

/// 协作图的一个节点。`terminal` 是 hc 对这个终端的原样记录：员工取自 `terminals[]`，
/// 根取自 `tree[].parent`（`present` 不为 `true` 时只有地址，其余字段为 `null`）。
#[derive(Debug, Clone, PartialEq)]
pub struct NodeRef {
    pub address: String,
    pub kind: NodeKind,
    pub parent: Option<String>,
    pub cycle: bool,
    /// 员工恒为 `Some(true)`；根照 §4.8：全量列表拿不到时为 `None`。
    pub present: Option<bool>,
    pub terminal: Value,
}

/// 把 `instances::with_tree` 的结果展平成节点：按树的顺序，每组先放组头（有地址时），
/// 再按先序放员工。父子关系、组头、`present`、断环都沿用 `instances::tree`，这里不重算。
pub fn node_set(instances: &Value) -> Vec<NodeRef> {
    let terminals: HashMap<&str, &Value> = list(instances, "terminals")
        .iter()
        .filter_map(|t| str_field(t, "address").map(|a| (a, t)))
        .collect();
    let mut out = Vec::new();
    for group in list(instances, "tree") {
        let header = group.get("parent").filter(|p| !p.is_null());
        let root = header.and_then(|h| str_field(h, "address"));
        if let (Some(header), Some(address)) = (header, root) {
            out.push(NodeRef {
                address: address.to_owned(),
                kind: NodeKind::Root,
                parent: None,
                cycle: false,
                present: header.get("present").and_then(Value::as_bool),
                terminal: header.clone(),
            });
        }
        for child in list(group, "children") {
            push_staff(child, root, &terminals, &mut out);
        }
    }
    out
}

fn push_staff(
    node: &Value,
    parent: Option<&str>,
    terminals: &HashMap<&str, &Value>,
    out: &mut Vec<NodeRef>,
) {
    let Some(address) = str_field(node, "address") else {
        return;
    };
    let cycle = node.get("cycle").and_then(Value::as_bool).unwrap_or(false);
    out.push(NodeRef {
        address: address.to_owned(),
        kind: NodeKind::Staff,
        // 断环的节点在 tree 里归入 null 组，parent 本来就是 None；这里再保险一次。
        parent: parent.filter(|_| !cycle).map(str::to_owned),
        cycle,
        present: Some(true),
        terminal: terminals.get(address).map_or(Value::Null, |t| (*t).clone()),
    });
    for child in list(node, "children") {
        push_staff(child, Some(address), terminals, out);
    }
}

/// `hc get` 的结果按地址缓存在 `crew serve` 进程内存里：hc 不会改已有终端的 label，
/// 所以终端存在期间只问一次。`hc get` 失败的不缓存，下次请求重试。
#[derive(Debug, Default)]
pub struct LabelCache {
    map: HashMap<String, TerminalInfo>,
}

impl LabelCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, address: &str) -> Option<&TerminalInfo> {
        self.map.get(address)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// 给 `nodes` 里还没缓存的员工节点调 `fetch`（serve 传 `hc::get_terminal`）。
    /// 失败的这次跳过，不缓存。
    pub fn fill(&mut self, nodes: &[NodeRef], mut fetch: impl FnMut(&str) -> Result<TerminalInfo>) {
        for node in nodes.iter().filter(|n| n.kind == NodeKind::Staff) {
            if self.map.contains_key(&node.address) {
                continue;
            }
            if let Ok(info) = fetch(&node.address) {
                self.map.insert(node.address.clone(), info);
            }
        }
    }

    /// 同 [`LabelCache::fill`]，另外也给在岗的根调：activity 要用根的 cwd 和创建时间猜会话
    /// （PLAN §4.17 定位第 3 步）。
    pub fn fill_present(
        &mut self,
        nodes: &[NodeRef],
        mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
    ) {
        for node in nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Staff || n.present == Some(true))
        {
            if self.map.contains_key(&node.address) {
                continue;
            }
            if let Ok(info) = fetch(&node.address) {
                self.map.insert(node.address.clone(), info);
            }
        }
    }

    /// 删掉已经不在节点集合里的终端（从 `hc ls` 消失了）。
    pub fn retain(&mut self, nodes: &[NodeRef]) {
        let live: HashSet<&str> = nodes.iter().map(|n| n.address.as_str()).collect();
        self.map
            .retain(|address, _| live.contains(address.as_str()));
    }
}

/// `/api/flow/graph` 的 JSON（PLAN §4.16）。`all` 为 `None` 表示 `hc ls --json --all` 失败，
/// `others` 为 `null`。`labels` 里不在节点集合中的地址会被删掉。
pub fn graph(
    instances: &Value,
    all: Option<&Value>,
    labels: &mut LabelCache,
    profiles: &[Profile],
) -> Value {
    let nodes = node_set(instances);
    labels.retain(&nodes);
    let by_name: HashMap<&str, &Profile> = profiles.iter().map(|p| (p.name.as_str(), p)).collect();
    let node_json: Vec<Value> = nodes
        .iter()
        .map(|n| node_json(n, labels, &by_name))
        .collect();
    let others = all.map_or(Value::Null, |all| others(&nodes, all));
    json!({
        "generated_ms": now_ms(),
        "nodes": node_json,
        "others": others,
    })
}

fn node_json(node: &NodeRef, labels: &LabelCache, profiles: &HashMap<&str, &Profile>) -> Value {
    let staff = match node.kind {
        NodeKind::Staff => labels
            .get(&node.address)
            .and_then(|info| info.label("crew.staff"))
            .filter(|s| !s.is_empty()),
        NodeKind::Root => None,
    };
    let profile = staff.and_then(|s| profiles.get(s).copied());
    let mut map = Map::new();
    map.insert("address".into(), json!(node.address));
    map.insert("kind".into(), json!(node.kind.as_str()));
    map.insert("parent".into(), json!(node.parent));
    map.insert("present".into(), json!(node.present));
    map.insert("cycle".into(), json!(node.cycle));
    for key in ["name", "where", "agent", "state", "status"] {
        map.insert(key.into(), text(&node.terminal, key));
    }
    map.insert("staff".into(), json!(staff));
    map.insert(
        "title".into(),
        json!(profile.map(|p| p.title.as_str()).filter(|t| !t.is_empty())),
    );
    map.insert(
        "model".into(),
        json!(profile.and_then(|p| p.model.as_deref())),
    );
    Value::Object(map)
}

/// 挂在节点下、本身不是节点的 live 终端。
fn others(nodes: &[NodeRef], all: &Value) -> Value {
    let addresses: HashSet<&str> = nodes.iter().map(|n| n.address.as_str()).collect();
    let rows = list(all, "terminals")
        .iter()
        .filter(|t| str_field(t, "state") == Some("live"))
        .filter_map(|t| {
            let address = str_field(t, "address")?;
            let parent = str_field(t, "parent")?;
            if addresses.contains(address)
                || !addresses.contains(parent)
                || hc::is_remote_address(address)
            {
                return None;
            }
            let agent_like = str_field(t, "agent").and_then(AgentKind::from_hc_agent);
            let kind = if agent_like.is_some() {
                "agent_not_crew"
            } else {
                "terminal"
            };
            Some(json!({
                "address": address,
                "parent": parent,
                "kind": kind,
                "name": text(t, "name"),
                "agent": text(t, "agent"),
                "state": text(t, "state"),
                "where": text(t, "where"),
            }))
        })
        .collect();
    Value::Array(rows)
}

// ---------------------------------------------------------------------------
// 第二期：`/api/flow/activity`（PLAN §4.17，DESIGN 第 20 条）
//
// 只读会话文件，不取正文，不写任何文件：读到哪、计数和最近活动只存在 `State` 里，
// `crew serve` 重启就从尾部重来。各 agent 的格式在 `agent::transcript`，这里只管
// 定位、偏移、计数、折叠和组装 JSON。

const MIB: u64 = 1 << 20;

/// 读文件的上限（PLAN §4.17「性能上限」）。测试用小值构造。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// 第一次只读尾部这么多。
    pub first_tail: u64,
    /// 每个文件每次最多读这么多。
    pub per_file: u64,
    /// 每次请求所有文件合计最多读这么多。
    pub per_request: u64,
    /// 一次追加超过这么多就跳到尾部这么多。
    pub jump: u64,
    /// 找 cwd、版本时每个文件最多读的头部。
    pub head: u64,
    /// 定位不到的节点隔多久重试。
    pub retry_ms: i64,
    pub per_node: usize,
    pub global: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            first_tail: 2 * MIB,
            per_file: MIB,
            per_request: 8 * MIB,
            jump: 2 * MIB,
            head: 64 * 1024,
            retry_ms: 60_000,
            per_node: 50,
            global: 200,
        }
    }
}

/// `crew serve` 进程里的全部 activity 状态，按节点地址。
#[derive(Debug, Default)]
pub struct State {
    limits: Limits,
    nodes: HashMap<String, NodeState>,
}

impl State {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_limits(limits: Limits) -> Self {
        State {
            limits,
            nodes: HashMap::new(),
        }
    }
}

#[derive(Debug)]
struct NodeState {
    agent: AgentKind,
    location: Option<Location>,
    file: Option<FileState>,
    /// 最近一次读文件的错误（`error`、`hint`）；读成功就清掉。
    error: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Location {
    Found {
        file: PathBuf,
        matched: &'static str,
        by: &'static str,
    },
    None {
        hint: String,
        at_ms: i64,
    },
}

/// 文件身份：unix 是 `(dev, ino)`；其他平台用创建时间（变了就是被替换了）。
type FileId = (u64, u64);

#[cfg(unix)]
fn file_id(meta: &std::fs::Metadata) -> FileId {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

#[cfg(not(unix))]
fn file_id(meta: &std::fs::Metadata) -> FileId {
    let created = meta
        .created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .unwrap_or_default();
    (created.as_secs(), u64::from(created.subsec_nanos()))
}

/// 一个会话文件读到哪、读出了什么。
#[derive(Debug)]
struct FileState {
    path: PathBuf,
    id: Option<FileId>,
    offset: u64,
    /// 偏移落在一行中间，下次从下一个换行之后开始。
    skip_to_newline: bool,
    /// 解析过的字节数（不含跳过的）。
    read_bytes: u64,
    skipped_bytes: u64,
    model: Option<String>,
    format: Option<String>,
    known_format: Option<bool>,
    /// 最近一次读到了行的那次读取的格式检查。
    check: Option<Check>,
    /// 发送 / 收到的次数与最近时间，按命令里的原文（目标或发送方）。
    sends: HashMap<String, (u64, i64)>,
    recvs: HashMap<String, (u64, i64)>,
    /// 最近活动，旧的在前；已折叠。
    activity: VecDeque<Item>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Check {
    rows: u64,
    bad_rows: u64,
    missing_rows: u64,
    missing: Vec<&'static str>,
    changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ItemKind {
    Tool { tool: String, hint: Option<String> },
    Send { to: String },
    Recv { from: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    ts_ms: i64,
    kind: ItemKind,
    repeat: u64,
}

impl FileState {
    fn new(path: PathBuf) -> Self {
        FileState {
            path,
            id: None,
            offset: 0,
            skip_to_newline: false,
            read_bytes: 0,
            skipped_bytes: 0,
            model: None,
            format: None,
            known_format: None,
            check: None,
            sends: HashMap::new(),
            recvs: HashMap::new(),
            activity: VecDeque::new(),
        }
    }

    fn format_changed(&self) -> bool {
        self.check.as_ref().is_some_and(|c| c.changed)
    }

    /// 读新增的部分。`budget` 是这次请求还能读的字节数，读了多少就扣多少。
    fn read(&mut self, agent: AgentKind, limits: &Limits, budget: &mut u64) -> std::io::Result<()> {
        let mut file = std::fs::File::open(&self.path)?;
        let meta = file.metadata()?;
        let len = meta.len();
        let id = file_id(&meta);
        if self.id.is_some() && (self.id != Some(id) || len < self.offset) {
            // 被替换或截断：当作新文件。
            *self = FileState::new(std::mem::take(&mut self.path));
        }
        if self.id.is_none() {
            self.id = Some(id);
            self.read_header(&mut file, agent, limits.head)?;
            self.jump_to(len.saturating_sub(limits.first_tail));
        } else if len - self.offset > limits.jump {
            self.jump_to(len - limits.jump);
        }
        let want = (len - self.offset).min(limits.per_file).min(*budget);
        if want == 0 {
            return Ok(());
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut buf = Vec::new();
        file.take(want).read_to_end(&mut buf)?;
        let n = buf.len() as u64;
        *budget = budget.saturating_sub(n);
        let mut start = 0;
        if self.skip_to_newline {
            let Some(i) = buf.iter().position(|b| *b == b'\n') else {
                self.offset += n;
                self.skipped_bytes += n;
                return Ok(());
            };
            start = i + 1;
            self.skip_to_newline = false;
            self.skipped_bytes += start as u64;
        }
        // 最后一行没有换行（agent 正在写）不消费。
        let Some(last) = buf[start..].iter().rposition(|b| *b == b'\n') else {
            if start == 0 && n >= limits.per_file {
                // 一行比每次的上限还长：放弃这一行，不然永远卡在这里。
                // start > 0 时剩下的是下一行的开头，下次从那里读。
                self.offset += n;
                self.skipped_bytes += n;
                self.skip_to_newline = true;
            } else {
                self.offset += start as u64;
            }
            return Ok(());
        };
        let end = start + last + 1;
        let mut check = Check::default();
        for raw in buf[start..end].split(|b| *b == b'\n') {
            let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
            if raw.is_empty() {
                continue;
            }
            check.rows += 1;
            let line = match std::str::from_utf8(raw) {
                Ok(line) => agent.transcript_line(line),
                Err(_) => Line::Bad(None),
            };
            match line {
                Line::Record(record) => self.apply(record, limits.per_node),
                Line::Skip => {}
                Line::Bad(missing) => {
                    check.bad_rows += 1;
                    if let Some(field) = missing {
                        check.missing_rows += 1;
                        if check.missing.len() < 5 && !check.missing.contains(&field) {
                            check.missing.push(field);
                        }
                    }
                }
            }
        }
        self.offset += end as u64;
        self.read_bytes += (end - start) as u64;
        if check.rows > 0 {
            check.changed = (check.bad_rows >= 10 && check.bad_rows * 5 >= check.rows)
                || (self.known_format == Some(false) && check.missing_rows > 0);
            self.check = Some(check);
        }
        Ok(())
    }

    fn jump_to(&mut self, offset: u64) {
        if offset > self.offset {
            self.skipped_bytes += offset - self.offset;
            self.offset = offset;
            self.skip_to_newline = true;
        }
    }

    /// 从文件头（最多 `head` 字节）取格式版本：尾部读取看不到第一行。
    fn read_header(
        &mut self,
        file: &mut std::fs::File,
        agent: AgentKind,
        head: u64,
    ) -> std::io::Result<()> {
        if let Some(record) = head_record(file, agent, head, |r| r.format.is_some())? {
            self.format = record.format;
            self.known_format = record.known_format;
        }
        Ok(())
    }

    fn apply(&mut self, record: Record, per_node: usize) {
        if let Some(model) = record.model {
            self.model = Some(model);
        }
        if let Some(format) = record.format {
            self.format = Some(format);
        }
        if let Some(known) = record.known_format {
            self.known_format = Some(known);
        }
        let Some(ts) = record.ts_ms else {
            return;
        };
        for event in record.events {
            let kind = match event {
                Event::Send { to } => {
                    bump(&mut self.sends, &to, ts);
                    ItemKind::Send { to }
                }
                Event::Recv { from } => {
                    bump(&mut self.recvs, &from, ts);
                    ItemKind::Recv { from }
                }
                Event::Tool { name, hint } => ItemKind::Tool { tool: name, hint },
            };
            match self.activity.back_mut() {
                Some(last) if last.kind == kind => {
                    last.repeat += 1;
                    last.ts_ms = last.ts_ms.max(ts);
                }
                _ => {
                    self.activity.push_back(Item {
                        ts_ms: ts,
                        kind,
                        repeat: 1,
                    });
                    while self.activity.len() > per_node {
                        self.activity.pop_front();
                    }
                }
            }
        }
    }
}

fn bump(map: &mut HashMap<String, (u64, i64)>, key: &str, ts: i64) {
    let entry = map.entry(key.to_owned()).or_insert((0, ts));
    entry.0 += 1;
    entry.1 = entry.1.max(ts);
}

/// 文件头（最多 `head` 字节）里第一条满足 `want` 的记录；只看完整的行。
fn head_record(
    file: &mut std::fs::File,
    agent: AgentKind,
    head: u64,
    want: impl Fn(&Record) -> bool,
) -> std::io::Result<Option<Record>> {
    file.seek(SeekFrom::Start(0))?;
    let mut buf = Vec::new();
    file.take(head).read_to_end(&mut buf)?;
    let complete = buf.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    Ok(buf[..complete]
        .split(|b| *b == b'\n')
        .filter_map(|raw| std::str::from_utf8(raw).ok())
        .filter(|line| !line.trim().is_empty())
        .find_map(|line| match agent.transcript_line(line) {
            Line::Record(record) if want(&record) => Some(record),
            _ => None,
        }))
}

/// 组装 activity 时用到的 hc 结果。
pub struct ActivityInput<'a> {
    /// `instances::with_tree` 的结果（同 graph）。
    pub instances: &'a Value,
    /// `hc ls --json --all`；失败为 `None`。
    pub all: Option<&'a Value>,
    pub labels: &'a mut LabelCache,
    /// agent 会话目录所在的用户 home；拿不到为 `None`。
    pub user_home: Option<&'a Path>,
    pub now_ms: i64,
}

/// `/api/flow/activity` 的 JSON（PLAN §4.17）。只读文件，不调 hc。
pub fn activity(state: &mut State, input: ActivityInput<'_>) -> Value {
    let nodes = node_set(input.instances);
    input.labels.retain(&nodes);
    let live: HashSet<&str> = nodes.iter().map(|n| n.address.as_str()).collect();
    state
        .nodes
        .retain(|address, _| live.contains(address.as_str()));
    let limits = state.limits;
    let mut budget = limits.per_request;
    let mut sessions = Vec::new();
    for node in &nodes {
        let agent_name = str_field(&node.terminal, "agent");
        let Some(agent) = agent_name.and_then(AgentKind::from_hc_agent) else {
            state.nodes.remove(&node.address);
            sessions.push(session_json(
                node,
                agent_name,
                None,
                json!({ "status": "unsupported" }),
            ));
            continue;
        };
        let entry = state
            .nodes
            .entry(node.address.clone())
            .or_insert_with(|| NodeState {
                agent,
                location: None,
                file: None,
                error: None,
            });
        if entry.agent != agent {
            *entry = NodeState {
                agent,
                location: None,
                file: None,
                error: None,
            };
        }
        let relocate = match &entry.location {
            None => true,
            Some(Location::None { at_ms, .. }) => input.now_ms - at_ms >= limits.retry_ms,
            Some(Location::Found { .. }) => false,
        };
        if relocate {
            let info = input.labels.get(&node.address);
            entry.location = Some(locate(agent, node, info, &input, &limits));
        }
        read_node(entry, &limits, &mut budget);
        let parse = parse_json(entry);
        sessions.push(session_json(node, agent_name, Some(&*entry), parse));
    }
    let resolver = Resolver::new(&nodes, input.all);
    json!({
        "generated_ms": input.now_ms,
        "sessions": sessions,
        "edges": edges(&nodes, state, &resolver),
        "activity": activity_items(&nodes, state, &resolver, limits.global),
    })
}

fn read_node(entry: &mut NodeState, limits: &Limits, budget: &mut u64) {
    let Some(Location::Found { file, .. }) = &entry.location else {
        entry.file = None;
        entry.error = None;
        return;
    };
    if entry.file.as_ref().is_none_or(|f| &f.path != file) {
        entry.file = Some(FileState::new(file.clone()));
    }
    let Some(state) = entry.file.as_mut() else {
        return;
    };
    match state.read(entry.agent, limits, budget) {
        Ok(()) => entry.error = None,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // 会话文件被删：下次请求重新定位（不等 60 秒）。
            entry.location = Some(Location::None {
                hint: format!("会话文件 {} 不见了；下次请求重新定位", state.path.display()),
                at_ms: i64::MIN / 2,
            });
            entry.file = None;
            entry.error = None;
        }
        Err(e) => {
            entry.error = Some((
                format!("读会话文件 {} 失败：{e}", state.path.display()),
                "检查 crew serve 是否有这个文件的读权限；其他节点不受影响".to_owned(),
            ));
        }
    }
}

/// 定位会话文件（PLAN §4.17「定位顺序」）。
fn locate(
    agent: AgentKind,
    node: &NodeRef,
    info: Option<&TerminalInfo>,
    input: &ActivityInput<'_>,
    limits: &Limits,
) -> Location {
    let none = |hint: String| Location::None {
        hint,
        at_ms: input.now_ms,
    };
    let Some(home) = input.user_home else {
        return none(
            "找不到用户 home，无法读 agent 的会话文件；设置 HOME 后重启 crew serve".to_owned(),
        );
    };
    let Some(info) = info else {
        return none(match node.present {
            Some(true) => format!(
                "hc get {} 失败，拿不到这个终端的 label 和 cwd；60 秒后重试",
                node.address
            ),
            _ => "组头终端不在 hc ls --all 里，拿不到它的 cwd".to_owned(),
        });
    };
    let id = info
        .label("crew.session")
        .filter(|id| crate::agent::is_session_id(id))
        .map(str::to_owned)
        .or_else(|| crate::agent::session_from_argv(&info.argv));
    if let Some(id) = id {
        return match agent.session_file(home, &id) {
            Some(file) => Location::Found {
                file,
                matched: "exact",
                by: "label",
            },
            None => none(format!(
                "会话 {id} 的文件还没找到（agent 可能还没写第一条消息）；60 秒后重试"
            )),
        };
    }
    let (Some(cwd), Some(created_ms)) = (info.cwd.as_deref(), info.created_ms) else {
        return none("hc get 没有给出 cwd 或创建时间，无法按目录找会话".to_owned());
    };
    let name = agent.name();
    if agent == AgentKind::Codex {
        let ids = crate::agent::codex::find_sessions(home, Path::new(cwd), created_ms);
        match ids.as_slice() {
            [id] => {
                if let Some(file) = agent.session_file(home, id) {
                    return Location::Found {
                        file,
                        matched: "exact",
                        by: "codex_window",
                    };
                }
            }
            [] => {}
            many => {
                return none(format!(
                    "这个实例没有 crew.session label，同目录有 {} 个 codex 会话，不猜",
                    many.len()
                ));
            }
        }
    }
    let since = created_ms - 5_000;
    let candidates: Vec<PathBuf> = agent
        .session_files(home)
        .into_iter()
        .filter(|path| modified_ms(path).is_some_and(|m| m >= since))
        .filter(|path| {
            head_cwd(path, agent, limits.head).is_some_and(|c| Path::new(&c) == Path::new(cwd))
        })
        .collect();
    let Some(all) = input.all else {
        return none("hc ls --json --all 失败，无法确认同目录只有一个终端，不猜".to_owned());
    };
    let same_dir = list(all, "terminals")
        .iter()
        .filter(|t| str_field(t, "state") == Some("live"))
        .filter(|t| str_field(t, "agent").and_then(AgentKind::from_hc_agent) == Some(agent))
        .filter(|t| str_field(t, "cwd").is_some_and(|c| Path::new(c) == Path::new(cwd)))
        .count();
    match (candidates.as_slice(), same_dir) {
        ([file], 1) => Location::Found {
            file: file.clone(),
            matched: "guess",
            by: "cwd",
        },
        ([], _) => none(format!(
            "这个实例没有 crew.session label，{cwd} 下没有它启动之后写过的 {name} 会话"
        )),
        ([_], n) => none(format!(
            "这个实例没有 crew.session label，{cwd} 下有 {n} 个 {name} 终端，不猜"
        )),
        (many, _) => none(format!(
            "这个实例没有 crew.session label，同目录有 {} 个 {name} 会话，不猜",
            many.len()
        )),
    }
}

fn modified_ms(path: &Path) -> Option<i64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

/// 会话文件头里记录的 cwd；读不了当作没有。
fn head_cwd(path: &Path, agent: AgentKind, head: u64) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    head_record(&mut file, agent, head, |r| r.cwd.is_some())
        .ok()
        .flatten()
        .and_then(|r| r.cwd)
}

/// 节点的解析状态：`ok` 时发送方的 `send` 可信（边的去重规则）。
fn parse_ok(entry: &NodeState) -> bool {
    entry.error.is_none() && entry.file.as_ref().is_some_and(|f| !f.format_changed())
}

fn parse_json(entry: &NodeState) -> Value {
    if let Some((error, hint)) = &entry.error {
        return json!({ "status": "error", "error": error, "hint": hint });
    }
    match (&entry.location, &entry.file) {
        (Some(Location::Found { .. }), Some(file)) => match &file.check {
            Some(check) if check.changed => json!({
                "status": "format_changed",
                "format": file.format,
                "missing": check.missing,
                "bad_rows": check.bad_rows,
                "rows": check.rows,
            }),
            _ => json!({
                "status": "ok",
                "format": file.format,
                "read_bytes": file.read_bytes,
                "skipped_bytes": file.skipped_bytes,
            }),
        },
        (Some(Location::None { hint, .. }), _) => json!({ "status": "not_located", "hint": hint }),
        _ => json!({ "status": "not_located", "hint": "还没定位；下次请求重试" }),
    }
}

fn session_json(
    node: &NodeRef,
    agent: Option<&str>,
    entry: Option<&NodeState>,
    parse: Value,
) -> Value {
    let found = entry.and_then(|e| match &e.location {
        Some(Location::Found { file, matched, by }) => Some((file, *matched, *by)),
        _ => None,
    });
    let session = match found {
        Some((file, matched, by)) => {
            json!({ "match": matched, "by": by, "file": file.display().to_string() })
        }
        None => json!({ "match": "none", "by": null, "file": null }),
    };
    json!({
        "address": node.address,
        "agent": agent,
        "model": entry.and_then(|e| e.file.as_ref()).and_then(|f| f.model.as_deref()),
        "session": session,
        "parse": parse,
    })
}

/// 把命令里的目标原文（`t7`、终端名、`machine/t7`）解析成本机地址。
struct Resolver {
    addresses: HashSet<String>,
    /// 名字 → 地址；同名多个时为 `None`（不猜）。
    names: HashMap<String, Option<String>>,
}

impl Resolver {
    fn new(nodes: &[NodeRef], all: Option<&Value>) -> Self {
        let mut addresses = HashSet::new();
        let mut named: HashMap<String, HashSet<String>> = HashMap::new();
        let terminals = nodes
            .iter()
            .map(|n| &n.terminal)
            .chain(all.map(|a| list(a, "terminals")).unwrap_or(&[]));
        for node in nodes {
            addresses.insert(node.address.clone());
        }
        for t in terminals {
            let Some(address) = str_field(t, "address") else {
                continue;
            };
            addresses.insert(address.to_owned());
            if let Some(name) = str_field(t, "name") {
                named
                    .entry(name.to_owned())
                    .or_default()
                    .insert(address.to_owned());
            }
        }
        let names = named
            .into_iter()
            .map(|(name, set)| {
                let unique = (set.len() == 1).then(|| set.into_iter().next()).flatten();
                (name, unique)
            })
            .collect();
        Resolver { addresses, names }
    }

    fn resolve(&self, target: &str) -> Option<String> {
        if hc::is_remote_address(target) {
            return None;
        }
        if self.addresses.contains(target) {
            return Some(target.to_owned());
        }
        self.names.get(target).cloned().flatten()
    }
}

/// 消息连线（PLAN §4.17「edges」）：发送方解析正常时只用它的 send，否则用接收方的 recv，
/// 同一条消息不重复计数。
fn edges(nodes: &[NodeRef], state: &State, resolver: &Resolver) -> Value {
    let in_graph: HashSet<&str> = nodes.iter().map(|n| n.address.as_str()).collect();
    let sender_ok = |address: &str| state.nodes.get(address).is_some_and(parse_ok);
    let mut found: BTreeMap<(String, String), (u64, i64, &'static str)> = BTreeMap::new();
    let mut add = |from: String, to: String, count: u64, last: i64, seen_by: &'static str| {
        let edge = found.entry((from, to)).or_insert((0, last, seen_by));
        edge.0 += count;
        edge.1 = edge.1.max(last);
    };
    for node in nodes {
        let Some(entry) = state.nodes.get(&node.address) else {
            continue;
        };
        let Some(file) = &entry.file else {
            continue;
        };
        if parse_ok(entry) {
            for (target, (count, last)) in &file.sends {
                if let Some(to) = resolver
                    .resolve(target)
                    .filter(|a| in_graph.contains(a.as_str()))
                {
                    add(node.address.clone(), to, *count, *last, "sender");
                }
            }
        }
        if entry.error.is_none() {
            for (source, (count, last)) in &file.recvs {
                if let Some(from) = resolver
                    .resolve(source)
                    .filter(|a| in_graph.contains(a.as_str()) && !sender_ok(a))
                {
                    add(from, node.address.clone(), *count, *last, "receiver");
                }
            }
        }
    }
    Value::Array(
        found
            .into_iter()
            .map(|((from, to), (count, last, seen_by))| {
                json!({ "from": from, "to": to, "count": count, "last_ms": last, "seen_by": seen_by })
            })
            .collect(),
    )
}

/// 活动日志：时间倒序，全局最多 `global` 条（每节点的上限在读的时候就截了）。
fn activity_items(nodes: &[NodeRef], state: &State, resolver: &Resolver, global: usize) -> Value {
    let mut items: Vec<(i64, Value)> = Vec::new();
    for node in nodes {
        let Some(file) = state.nodes.get(&node.address).and_then(|e| e.file.as_ref()) else {
            continue;
        };
        for item in file.activity.iter().rev() {
            let mut row = json!({ "address": node.address, "ts_ms": item.ts_ms });
            let extra = match &item.kind {
                ItemKind::Tool { tool, hint } => {
                    json!({ "kind": "tool", "tool": tool, "hint": hint })
                }
                ItemKind::Send { to } => {
                    json!({ "kind": "send", "to": to, "to_address": resolver.resolve(to) })
                }
                ItemKind::Recv { from } => json!({ "kind": "recv", "from": from }),
            };
            if let (Some(row), Value::Object(extra)) = (row.as_object_mut(), extra) {
                row.extend(extra);
                row.insert("repeat".into(), json!(item.repeat));
            }
            items.push((item.ts_ms, row));
        }
    }
    // 稳定排序：同一时间按节点顺序、节点内新的在前。
    items.sort_by_key(|(ts, _)| std::cmp::Reverse(*ts));
    items.truncate(global);
    Value::Array(items.into_iter().map(|(_, row)| row).collect())
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn text(value: &Value, key: &str) -> Value {
    str_field(value, key).map_or(Value::Null, |s| Value::String(s.to_owned()))
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;
    use crate::hc::instances;

    fn profile(text: &str) -> Profile {
        Profile::parse_with_home(text, None).unwrap()
    }

    fn info(address: &str, staff: Option<&str>) -> TerminalInfo {
        let labels = staff.map(|s| json!({ "crew": "1", "crew.staff": s }));
        serde_json::from_value(json!({ "address": address, "labels": labels })).unwrap()
    }

    fn fill(cache: &mut LabelCache, instances: &Value, staff: &[(&str, &str)]) {
        let map: HashMap<&str, &str> = staff.iter().copied().collect();
        cache.fill(&node_set(instances), |addr| match map.get(addr) {
            Some(s) => Ok(info(addr, Some(s))),
            None => Err(Error::external("no such terminal", "test")),
        });
    }

    fn without_time(mut graph: Value) -> Value {
        assert!(graph["generated_ms"].as_i64().is_some_and(|t| t > 0));
        graph.as_object_mut().unwrap().remove("generated_ms");
        graph
    }

    fn crew_term(address: &str, name: &str, parent: Option<&str>, status: &str) -> Value {
        json!({ "address": address, "name": name, "parent": parent, "agent": "pi",
                "state": "live", "status": status, "where": "crew-rs / Leader" })
    }

    #[test]
    fn graph_staff_from_label_not_instance_name() {
        // 实例名像别的员工（architect-…），label 说它是 senior-be：以 label 为准。
        let crew = json!({ "terminals": [crew_term("t14m", "architect-flow", None, "working")] });
        let inst = instances::with_tree(crew, None);
        let mut cache = LabelCache::new();
        fill(&mut cache, &inst, &[("t14m", "senior-be")]);
        let profiles = [
            profile(
                "name = \"senior-be\"\ntitle = \"高级后端\"\nagent = \"pi\"\nscope = \"global\"\n",
            ),
            profile(
                "name = \"architect\"\ntitle = \"架构师\"\nagent = \"pi\"\nscope = \"global\"\n",
            ),
        ];
        let g = graph(&inst, None, &mut cache, &profiles);
        assert_eq!(g["nodes"][0]["staff"], "senior-be");
        assert_eq!(g["nodes"][0]["title"], "高级后端");
    }

    #[test]
    fn graph_model_from_profile_regardless_of_project_scope() {
        let crew = json!({ "terminals": [crew_term("t1", "fe-x", None, "idle")] });
        let inst = instances::with_tree(crew, None);
        let mut cache = LabelCache::new();
        fill(&mut cache, &inst, &[("t1", "fe")]);
        let profiles = [profile(
            "name = \"fe\"\ntitle = \"前端\"\nagent = \"claude\"\nmodel = \"claude-opus-5-5\"\nscope = \"project\"\nprojects = [\"/somewhere/else\"]\n",
        )];
        let g = graph(&inst, None, &mut cache, &profiles);
        assert_eq!(g["nodes"][0]["model"], "claude-opus-5-5");
        assert_eq!(g["nodes"][0]["title"], "前端");
    }

    #[test]
    fn graph_missing_profile_keeps_staff_null_title() {
        let crew = json!({ "terminals": [
            crew_term("t1", "gone-x", None, "idle"),
            crew_term("t2", "nolabel-x", None, "idle"),
        ] });
        let inst = instances::with_tree(crew, None);
        let mut cache = LabelCache::new();
        // t1 的员工已归档（没有 profile）；t2 的 hc get 失败。
        fill(&mut cache, &inst, &[("t1", "gone")]);
        let profiles = [profile(
            "name = \"other\"\ntitle = \"别人\"\nagent = \"pi\"\nmodel = \"m\"\nscope = \"global\"\n",
        )];
        let g = graph(&inst, None, &mut cache, &profiles);
        assert_eq!(g["nodes"][0]["staff"], "gone");
        assert_eq!(g["nodes"][0]["title"], Value::Null);
        assert_eq!(g["nodes"][0]["model"], Value::Null);
        assert_eq!(g["nodes"][1]["staff"], Value::Null);
        assert_eq!(g["nodes"][1]["title"], Value::Null);
    }

    #[test]
    fn graph_flattens_instances_tree_with_cycle_flag() {
        let crew = json!({ "terminals": [
            crew_term("t3", "c", Some("t2"), "idle"),
            crew_term("t2", "b", Some("t0"), "working"),
            crew_term("t5", "x", Some("t6"), "idle"),
            crew_term("t6", "y", Some("t5"), "done"),
            crew_term("t7", "z", Some("t9"), "blocked"),
        ] });
        let mut all = crew.clone();
        all["terminals"].as_array_mut().unwrap().push(json!(
            { "address": "t0", "agent": "zsh", "state": "live", "where": "crew-rs / 1" }
        ));
        let inst = instances::with_tree(crew, Some(&all));
        let mut cache = LabelCache::new();
        let g = without_time(graph(&inst, Some(&all), &mut cache, &[]));
        let brief: Vec<Value> = g["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| {
                json!([
                    n["address"],
                    n["kind"],
                    n["parent"],
                    n["present"],
                    n["cycle"]
                ])
            })
            .collect();
        assert_eq!(
            brief,
            vec![
                json!(["t0", "root", null, true, false]),
                json!(["t2", "staff", "t0", true, false]),
                json!(["t3", "staff", "t2", true, false]),
                json!(["t5", "staff", null, true, true]),
                json!(["t6", "staff", "t5", true, false]),
                json!(["t9", "root", null, false, false]),
                json!(["t7", "staff", "t9", true, false]),
            ]
        );
        // 不在场的根：除地址以外的终端字段都是 null。
        assert_eq!(
            g["nodes"][5],
            json!({ "address": "t9", "kind": "root", "parent": null, "present": false, "cycle": false,
                    "name": null, "where": null, "agent": null, "state": null, "status": null,
                    "staff": null, "title": null, "model": null })
        );
        assert_eq!(g["nodes"][0]["agent"], "zsh");
    }

    #[test]
    fn others_flags_agent_without_crew_label() {
        let crew = json!({ "terminals": [crew_term("t14m", "a", Some("t12j"), "working")] });
        let mut all = crew.clone();
        for t in [
            json!({ "address": "t12j", "agent": "pi", "state": "live", "where": "crew-rs / Leader" }),
            json!({ "address": "t20a", "parent": "t14m", "name": "dev-server", "agent": "zsh", "state": "live", "where": "crew-rs / 3" }),
            json!({ "address": "t21b", "parent": "t14m", "agent": "claude", "state": "live", "where": "crew-rs / 4" }),
            json!({ "address": "t22c", "parent": "t12j", "agent": "codex", "state": "live" }),
            // 已结束的、父不是节点的、远端的都不列。
            json!({ "address": "t23d", "parent": "t14m", "agent": "pi", "state": "finished" }),
            json!({ "address": "t24e", "parent": "t99", "agent": "pi", "state": "live" }),
            json!({ "address": "wsl/t1", "parent": "t14m", "agent": "pi", "state": "live" }),
        ] {
            all["terminals"].as_array_mut().unwrap().push(t);
        }
        let inst = instances::with_tree(crew, Some(&all));
        let g = graph(&inst, Some(&all), &mut LabelCache::new(), &[]);
        assert_eq!(
            g["others"],
            json!([
                { "address": "t20a", "parent": "t14m", "kind": "terminal", "name": "dev-server", "agent": "zsh", "state": "live", "where": "crew-rs / 3" },
                { "address": "t21b", "parent": "t14m", "kind": "agent_not_crew", "name": null, "agent": "claude", "state": "live", "where": "crew-rs / 4" },
                { "address": "t22c", "parent": "t12j", "kind": "agent_not_crew", "name": null, "agent": "codex", "state": "live", "where": null },
            ])
        );
        // 全量列表拿不到：others 未知。
        let g = graph(&inst, None, &mut LabelCache::new(), &[]);
        assert_eq!(g["others"], Value::Null);
    }

    #[test]
    fn labels_cached_per_address() {
        let two = json!({ "terminals": [
            crew_term("t1", "a", None, "idle"),
            crew_term("t2", "b", None, "idle"),
        ] });
        let inst = instances::with_tree(two, None);
        let mut cache = LabelCache::new();
        let mut calls = Vec::new();
        // 第一次：t1 成功，t2 失败（不缓存）。
        cache.fill(&node_set(&inst), |a| {
            calls.push(a.to_owned());
            if a == "t1" {
                Ok(info(a, Some("x")))
            } else {
                Err(Error::external("down", "retry"))
            }
        });
        // 第二次：只重试 t2。
        cache.fill(&node_set(&inst), |a| {
            calls.push(a.to_owned());
            Ok(info(a, Some("y")))
        });
        assert_eq!(calls, ["t1", "t2", "t2"]);
        assert_eq!(
            cache.get("t1").and_then(|i| i.label("crew.staff")),
            Some("x")
        );
        assert_eq!(
            cache.get("t2").and_then(|i| i.label("crew.staff")),
            Some("y")
        );
        // t2 从 hc ls 里消失：graph 删掉它的缓存。
        let one = instances::with_tree(
            json!({ "terminals": [crew_term("t1", "a", None, "idle")] }),
            None,
        );
        graph(&one, None, &mut cache, &[]);
        assert_eq!(cache.len(), 1);
        assert!(cache.get("t2").is_none());
        // 根节点不问 hc get。
        let rooted = instances::with_tree(
            json!({ "terminals": [crew_term("t1", "a", Some("t0"), "idle")] }),
            None,
        );
        let mut asked = Vec::new();
        LabelCache::new().fill(&node_set(&rooted), |a| {
            asked.push(a.to_owned());
            Ok(info(a, None))
        });
        assert_eq!(asked, ["t1"]);
    }

    // ---- activity（PLAN §4.17） ----

    const ID_A: &str = "01a20000-0000-4000-8000-00000000000a";
    const ID_B: &str = "01a20000-0000-4000-8000-00000000000b";

    fn ts(sec: u32) -> String {
        format!("2026-11-25T02:00:{sec:02}.000Z")
    }

    fn ms(sec: u32) -> i64 {
        chrono::DateTime::parse_from_rfc3339(&ts(sec))
            .unwrap()
            .timestamp_millis()
    }

    use crate::agent::transcript::pi::sample;

    fn pi_header(cwd: &str) -> String {
        sample::header(&ts(0), cwd)
    }

    fn pi_bash(sec: u32, command: &str) -> String {
        sample::tool(&ts(sec), "bash", json!({ "command": command }))
    }

    fn pi_edit(sec: u32, path: &str) -> String {
        sample::tool(&ts(sec), "edit", json!({ "path": path }))
    }

    fn pi_recv(sec: u32, from: &str) -> String {
        sample::recv(&ts(sec), from)
    }

    /// 原地截断后重写（同一个 inode；测试造文件用，`flow` 本身从不写文件）。
    fn put(path: &Path, text: &str) {
        use std::io::Write;
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(text.as_bytes()).unwrap();
    }

    fn append(path: &Path, text: &str) {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        f.write_all(text.as_bytes()).unwrap();
    }

    fn big() -> Limits {
        Limits {
            first_tail: MIB,
            per_file: MIB,
            per_request: 8 * MIB,
            jump: MIB,
            ..Limits::default()
        }
    }

    fn read(fs: &mut FileState, limits: &Limits) {
        let mut budget = limits.per_request;
        fs.read(AgentKind::Pi, limits, &mut budget).unwrap();
    }

    fn sends(fs: &FileState, to: &str) -> u64 {
        fs.sends.get(to).map_or(0, |s| s.0)
    }

    fn tools(fs: &FileState) -> Vec<(String, Option<String>, u64)> {
        fs.activity
            .iter()
            .filter_map(|i| match &i.kind {
                ItemKind::Tool { tool, hint } => Some((tool.clone(), hint.clone(), i.repeat)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn first_read_tail_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        let mut text = pi_header("/p");
        for i in 0..20 {
            text += &pi_bash(i, &format!("hc send t{i} x"));
        }
        append(&path, &text);
        let line = pi_bash(30, "hc send t30 x");
        let limits = Limits {
            first_tail: line.len() as u64 * 3 + 5,
            ..big()
        };
        let mut fs = FileState::new(path);
        read(&mut fs, &limits);
        // 尾部 3 行多 5 字节：从其后的第一个换行起，只读到最后 3 行。
        assert_eq!(sends(&fs, "t16"), 0);
        assert_eq!(
            (sends(&fs, "t17"), sends(&fs, "t18"), sends(&fs, "t19")),
            (1, 1, 1)
        );
        let len = text.len() as u64;
        let last3: u64 = (17..20)
            .map(|i| pi_bash(i, &format!("hc send t{i} x")).len() as u64)
            .sum();
        assert_eq!(fs.read_bytes, last3);
        assert_eq!(fs.skipped_bytes, len - last3);
        assert_eq!(fs.offset, len);
        // 头部的版本照样读出来（尾部看不到第一行）。
        assert_eq!(fs.format.as_deref(), Some("pi session v3"));
        assert_eq!(fs.known_format, Some(true));
    }

    #[test]
    fn incremental_read_from_offset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        append(&path, &(pi_header("/p") + &pi_bash(1, "hc send t1 x")));
        let mut fs = FileState::new(path.clone());
        read(&mut fs, &big());
        let first = fs.offset;
        append(&path, &pi_bash(2, "hc send t1 y"));
        read(&mut fs, &big());
        assert_eq!(fs.sends["t1"], (2, ms(2)));
        assert_eq!(fs.read_bytes, fs.offset);
        assert!(fs.offset > first);
        // 没有新内容：不变。
        read(&mut fs, &big());
        assert_eq!(fs.sends["t1"], (2, ms(2)));
        // 一次追加超过 jump：跳到尾部，跳过的计入 skipped_bytes。
        let limits = Limits { jump: 300, ..big() };
        let before = fs.offset;
        let mut more = String::new();
        for i in 10..20 {
            more += &pi_bash(i, &format!("hc send t{i} x"));
        }
        append(&path, &more);
        read(&mut fs, &limits);
        assert_eq!(sends(&fs, "t10"), 0);
        assert_eq!(sends(&fs, "t19"), 1);
        assert_eq!(fs.skipped_bytes + fs.read_bytes, fs.offset);
        assert!(fs.skipped_bytes >= more.len() as u64 - 300 && fs.offset > before);
    }

    #[test]
    fn partial_last_line_not_consumed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        let done = pi_header("/p") + &pi_bash(1, "hc send t1 x");
        let half = pi_bash(2, "hc send t2 x");
        let (head, tail) = half.split_at(half.len() / 2);
        append(&path, &(done.clone() + head));
        let mut fs = FileState::new(path.clone());
        read(&mut fs, &big());
        assert_eq!(fs.offset, done.len() as u64);
        assert_eq!(sends(&fs, "t2"), 0);
        assert_eq!(fs.check.as_ref().map(|c| c.bad_rows), Some(0));
        append(&path, tail);
        read(&mut fs, &big());
        assert_eq!(sends(&fs, "t2"), 1);
        assert_eq!(fs.offset, (done.len() + half.len()) as u64);
        // 一行比 per_file 还长：放弃这一行，后面的照读，不卡住。
        let limits = Limits {
            per_file: 300,
            ..big()
        };
        append(&path, &pi_bash(3, &format!("echo {}", "y".repeat(600))));
        append(&path, &pi_bash(4, "hc send t4 x"));
        for _ in 0..10 {
            read(&mut fs, &limits);
        }
        assert_eq!(sends(&fs, "t4"), 1);
    }

    #[test]
    fn truncated_file_rereads_tail() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        append(
            &path,
            &(pi_header("/p") + &pi_bash(1, "hc send t1 x") + &pi_bash(2, "hc send t1 x")),
        );
        let mut fs = FileState::new(path.clone());
        read(&mut fs, &big());
        assert_eq!(sends(&fs, "t1"), 2);
        // 变短：当作新文件，计数从新内容重来。
        put(&path, &(pi_header("/p") + &pi_bash(3, "hc send t3 x")));
        read(&mut fs, &big());
        assert_eq!((sends(&fs, "t1"), sends(&fs, "t3")), (0, 1));
        // 被替换（新 inode）且不比原来短：同样重读。
        let tmp = dir.path().join("new.jsonl");
        put(
            &tmp,
            &(pi_header("/p") + &pi_bash(4, "hc send t4 x") + &pi_bash(5, "echo padding padding")),
        );
        std::fs::rename(&tmp, &path).unwrap();
        read(&mut fs, &big());
        assert_eq!((sends(&fs, "t3"), sends(&fs, "t4")), (0, 1));
    }

    #[test]
    fn per_request_byte_cap() {
        let dir = tempfile::tempdir().unwrap();
        let mut text = pi_header("/p");
        for i in 0..10 {
            text += &pi_bash(i, &format!("hc send t{i} x"));
        }
        let a = dir.path().join("a.jsonl");
        let b = dir.path().join("b.jsonl");
        append(&a, &text);
        append(&b, &text);
        let limits = Limits {
            per_request: text.len() as u64 / 2,
            ..big()
        };
        let (mut fa, mut fb) = (FileState::new(a), FileState::new(b));
        let mut budget = limits.per_request;
        fa.read(AgentKind::Pi, &limits, &mut budget).unwrap();
        fb.read(AgentKind::Pi, &limits, &mut budget).unwrap();
        // 第一个文件用完了这次的预算：只读到一半，第二个文件这次一个字节都没读。
        assert_eq!(budget, 0);
        assert!(fa.offset > 0 && fa.offset < text.len() as u64);
        assert_eq!(fb.offset, 0);
        // 下次请求接着读，不丢不重。
        for _ in 0..4 {
            let mut budget = limits.per_request;
            fa.read(AgentKind::Pi, &limits, &mut budget).unwrap();
            fb.read(AgentKind::Pi, &limits, &mut budget).unwrap();
        }
        for i in 0..10 {
            assert_eq!(sends(&fa, &format!("t{i}")), 1);
            assert_eq!(sends(&fb, &format!("t{i}")), 1);
        }
        // 每个文件每次也有上限。
        let mut fc = FileState::new(dir.path().join("a.jsonl"));
        let per_file = Limits {
            per_file: 100,
            ..big()
        };
        let mut budget = per_file.per_request;
        fc.read(AgentKind::Pi, &per_file, &mut budget).unwrap();
        assert_eq!(budget, per_file.per_request - 100);
    }

    #[test]
    fn repeat_folds_consecutive_same_tool() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        append(
            &path,
            &(pi_edit(1, "/p/a.md")
                + &pi_edit(2, "/q/a.md")
                + &pi_edit(3, "/p/a.md")
                + &pi_bash(4, "cargo test")
                + &pi_edit(5, "/p/a.md")
                + &pi_edit(6, "/p/b.md")),
        );
        let mut fs = FileState::new(path);
        read(&mut fs, &big());
        let some = |s: &str| Some(s.to_owned());
        assert_eq!(
            tools(&fs),
            [
                ("edit".to_owned(), some("a.md"), 3),
                ("bash".to_owned(), some("cargo test"), 1),
                ("edit".to_owned(), some("a.md"), 1),
                ("edit".to_owned(), some("b.md"), 1),
            ]
        );
        assert_eq!(fs.activity[0].ts_ms, ms(3));
        // 每节点上限：只留最新的。
        let limits = Limits {
            per_node: 2,
            ..big()
        };
        let mut capped = FileState::new(fs.path.clone());
        read(&mut capped, &limits);
        assert_eq!(tools(&capped).len(), 2);
        assert_eq!(tools(&capped)[1].1, some("b.md"));
    }

    #[test]
    fn consecutive_sends_fold_into_repeat() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        append(
            &path,
            &(pi_bash(1, "hc send t2 a")
                + &pi_bash(2, "hc send --if idle t2 b")
                + &pi_bash(3, "hc send t2 c")
                + &pi_bash(4, "cargo test")),
        );
        // 每节点只留 2 条：含 hc send 的命令不再多记一条工具条目，三次发送只占一条。
        let limits = Limits {
            per_node: 2,
            ..big()
        };
        let mut fs = FileState::new(path);
        read(&mut fs, &limits);
        let rows: Vec<_> = fs
            .activity
            .iter()
            .map(|i| (i.kind.clone(), i.repeat, i.ts_ms))
            .collect();
        assert_eq!(
            rows,
            [
                (ItemKind::Send { to: "t2".into() }, 3, ms(3)),
                (
                    ItemKind::Tool {
                        tool: "bash".into(),
                        hint: Some("cargo test".into())
                    },
                    1,
                    ms(4)
                ),
            ]
        );
        assert_eq!(fs.sends["t2"], (3, ms(3)));
    }

    #[test]
    fn format_changed_threshold() {
        let dir = tempfile::tempdir().unwrap();
        let broken = sample::tool(&ts(0), "bash", json!({ "cmd": "x" }));
        let run = |bad: usize, good: usize, header: &str| {
            let path = dir
                .path()
                .join(format!("{bad}-{good}-{}.jsonl", header.len()));
            let mut text = header.to_owned();
            text += &broken.repeat(bad);
            for i in 0..good {
                text += &pi_bash(1, &format!("echo {i}"));
            }
            append(&path, &text);
            let mut fs = FileState::new(path);
            read(&mut fs, &big());
            fs
        };
        let header = pi_header("/p");
        // 10 行缺字段，共 50 行（头一行 + 39 行正常）：正好 20%。
        let fs = run(10, 39, &header);
        let check = fs.check.clone().unwrap();
        assert!(check.changed);
        assert_eq!((check.bad_rows, check.rows), (10, 50));
        assert_eq!(check.missing, ["message.content[].arguments.command"]);
        assert!(!run(9, 0, &header).format_changed());
        assert!(!run(10, 40, &header).format_changed());
        // 非 JSON 的整行也算 bad_rows。
        let path = dir.path().join("garbage.jsonl");
        append(&path, &(header.clone() + &"not json\n".repeat(10)));
        let mut fs = FileState::new(path);
        read(&mut fs, &big());
        assert!(fs.format_changed());
        assert!(fs.check.unwrap().missing.is_empty());
        // 版本不认识，且有缺字段的行：哪怕只有一行。
        let v4 = header.replace("\"version\":3", "\"version\":4");
        let fs = run(1, 30, &v4);
        assert_eq!(fs.format.as_deref(), Some("pi session v4"));
        assert!(fs.format_changed());
        assert!(!run(0, 30, &v4).format_changed());
    }

    fn session_file(home: &Path, cwd_dir: &str, id: &str, text: &str) -> PathBuf {
        let dir = home.join(".pi/agent/sessions").join(cwd_dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("2026-11-25T02-00-00-000Z_{id}.jsonl"));
        put(&path, text);
        path
    }

    fn terminal_info(address: &str, labels: Value, cwd: &str, created_ms: i64) -> TerminalInfo {
        serde_json::from_value(json!({ "address": address, "labels": labels,
            "cwd": cwd, "created_ms": created_ms, "argv": ["pi"] }))
        .unwrap()
    }

    fn locate_in(home: &Path, all: &Value, info: &TerminalInfo) -> Location {
        let node = NodeRef {
            address: info.address.clone(),
            kind: NodeKind::Staff,
            parent: None,
            cycle: false,
            present: Some(true),
            terminal: Value::Null,
        };
        let mut labels = LabelCache::new();
        let input = ActivityInput {
            instances: &Value::Null,
            all: Some(all),
            labels: &mut labels,
            user_home: Some(home),
            now_ms: 0,
        };
        locate(AgentKind::Pi, &node, Some(info), &input, &Limits::default())
    }

    #[test]
    fn guess_only_when_single_candidate() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let created = modified_ms(home).unwrap() - 60_000;
        let one = session_file(home, "--p--", ID_A, &pi_header("/p"));
        // 别的目录的会话不是候选。
        session_file(home, "--q--", ID_B, &pi_header("/q"));
        let live = |n: usize| {
            let t = json!({ "address": "t1", "agent": "pi", "state": "live", "cwd": "/p" });
            json!({ "terminals": vec![t; n] })
        };
        let info = terminal_info("t1", json!({ "crew": "1" }), "/p", created);
        assert_eq!(
            locate_in(home, &live(1), &info),
            Location::Found {
                file: one.clone(),
                matched: "guess",
                by: "cwd"
            }
        );
        // 同目录两个 pi 终端：不猜。
        assert!(
            matches!(locate_in(home, &live(2), &info), Location::None { hint, .. } if hint.contains("2 个 pi 终端"))
        );
        // 文件比终端早得多（mtime < created − 5 s）：不是候选。
        let later = terminal_info("t1", json!({ "crew": "1" }), "/p", created + 3_600_000);
        assert!(matches!(
            locate_in(home, &live(1), &later),
            Location::None { .. }
        ));
        // 同目录两个会话：不猜。
        session_file(home, "--p--", ID_B, &pi_header("/p"));
        assert!(
            matches!(locate_in(home, &live(1), &info), Location::None { hint, .. } if hint.contains("2 个 pi 会话"))
        );
        // 有 crew.session label 就按 ID 精确找。
        let labeled = terminal_info("t1", json!({ "crew.session": ID_A }), "/p", created);
        assert_eq!(
            locate_in(home, &live(2), &labeled),
            Location::Found {
                file: one,
                matched: "exact",
                by: "label"
            }
        );
    }

    #[test]
    fn edge_counted_once_when_both_ends_read() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        // t1 给 t2 发了两次，t2 的会话里也看到两次收到：只算两次。
        session_file(
            home,
            "--p--",
            ID_A,
            &(pi_header("/p")
                + &pi_bash(1, "hc send t2 x")
                + &pi_bash(3, "hc send --if idle b-name y")),
        );
        let b = session_file(
            home,
            "--p--",
            ID_B,
            &(pi_header("/p") + &pi_recv(2, "t1") + &pi_recv(4, "t1 a-name")),
        );
        let crew = json!({ "terminals": [crew_term("t1", "a-name", None, "idle"), crew_term("t2", "b-name", None, "idle")] });
        let inst = instances::with_tree(crew, None);
        let mut labels = LabelCache::new();
        labels.fill_present(&node_set(&inst), |a| {
            let id = if a == "t1" { ID_A } else { ID_B };
            Ok(terminal_info(a, json!({ "crew.session": id }), "/p", 0))
        });
        let mut state = State::new();
        let run = |state: &mut State, labels: &mut LabelCache| {
            activity(
                state,
                ActivityInput {
                    instances: &inst,
                    all: None,
                    labels,
                    user_home: Some(home),
                    now_ms: 1,
                },
            )
        };
        let out = run(&mut state, &mut labels);
        assert_eq!(
            out["edges"],
            json!([{ "from": "t1", "to": "t2", "count": 2, "last_ms": ms(3), "seen_by": "sender" }])
        );
        // 再请求一次不重复计数。
        let out = run(&mut state, &mut labels);
        assert_eq!(out["edges"][0]["count"], 2);
        // 发送方读不出（文件被删）：改用接收方的 recv。
        std::fs::remove_file(
            home.join(".pi/agent/sessions/--p--")
                .join(format!("2026-11-25T02-00-00-000Z_{ID_A}.jsonl")),
        )
        .unwrap();
        let out = run(&mut state, &mut labels);
        assert_eq!(
            out["edges"],
            json!([{ "from": "t1", "to": "t2", "count": 2, "last_ms": ms(4), "seen_by": "receiver" }])
        );
        assert_eq!(out["sessions"][0]["parse"]["status"], "not_located");
        assert_eq!(
            out["sessions"][1]["session"]["file"],
            b.display().to_string()
        );
    }
}
