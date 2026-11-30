//! 协作图（PLAN §4.16）：`/api/flow/graph` 的组装。
//!
//! 纯组装，不调 hc：hc 的结果（`instances::with_tree` 的输出、`hc ls --json --all`、
//! `hc get` 的 label 缓存）由 `serve` 传进来。

mod graph;
mod nodes;

pub use crate::hc::LabelCache;
pub use graph::graph;
pub use nodes::{NodeKind, NodeRef, node_set};

use serde_json::Value;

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
mod tests;
