//! 节点集合：NodeKind/NodeRef/node_set/push_staff

use super::{list, str_field};
use serde_json::Value;
use std::collections::HashMap;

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

impl NodeRef {
    /// 要看 `crew.staff` label 才能显示员工名的节点：员工节点，和没有终端名的根节点
    /// （前台 `crew run` 在当前终端打 label，hc 不能改终端名，所以 `name` 是空的）。
    /// 网页新开的 shell 里前台 `crew run` 的根节点有终端名，它的员工名由
    /// `instances::checked` 对认领地址的 `refresh` 补上（PLAN §4.8），不在这里。
    pub fn wants_staff(&self) -> bool {
        match self.kind {
            NodeKind::Staff => true,
            NodeKind::Root => str_field(&self.terminal, "name").is_none(),
        }
    }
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
