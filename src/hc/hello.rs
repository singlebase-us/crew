//! 核对 `hc connect` 的 `hello` 回复（herdr 对照 S4；herdr-app 的 `src/hc.rs` `check` 同理）：协议代数、
//! 要用到的方法和特性都在，才往下走。不核对的话，hc 太旧或太新时要到 attach、读帧那一步才出
//! 看不懂的错。

use crate::error::{Error, Result};
use serde_json::Value;

/// crew 说的协议代数（hello 里也发这个）。
pub(super) const GENERATION: u64 = 1;

/// 回复的 `result` 里：`generation` 等于 [`GENERATION`]，`methods` 含 `methods` 的每一项，`features`
/// 含 `features` 的每一项。缺了是 hc 太旧（提示更新 hc），代数更高是 crew 太旧（提示更新 crew）。
pub(super) fn check(result: &Value, methods: &[&str], features: &[&str]) -> Result<()> {
    let generation = result.get("generation").and_then(Value::as_u64);
    let version = result
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    if let Some(newer) = generation.filter(|g| *g > GENERATION) {
        return Err(Error::external(
            format!(
                "hc {version} speaks protocol generation {newer}, newer than the generation {GENERATION} crew speaks"
            ),
            "update crew so that it matches this hc, or use an hc release that still speaks generation 1",
        ));
    }
    let listed = |key: &str| -> Vec<&str> {
        result
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    };
    let (have_methods, have_features) = (listed("methods"), listed("features"));
    let mut missing: Vec<String> = Vec::new();
    if generation != Some(GENERATION) {
        missing.push(format!("protocol generation {GENERATION}"));
    }
    missing.extend(
        methods
            .iter()
            .filter(|m| !have_methods.contains(m))
            .map(|m| format!("method {m}")),
    );
    missing.extend(
        features
            .iter()
            .filter(|f| !have_features.contains(f))
            .map(|f| format!("feature {f}")),
    );
    if missing.is_empty() {
        return Ok(());
    }
    Err(Error::external(
        format!(
            "hc {version} is too old for crew: its hc connect lacks {}",
            missing.join(", ")
        ),
        "update hc so that it matches herdr-core (hc update), then retry",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn hello(generation: u64, methods: &[&str], features: &[&str]) -> Value {
        json!({"generation": generation, "version": "0.1.21", "methods": methods, "features": features})
    }

    #[test]
    fn hello_needs_the_generation_methods_and_features() {
        assert!(
            check(
                &hello(
                    1,
                    &["hello", "terminal.attach"],
                    &["framed", "attach", "events"]
                ),
                &["terminal.attach"],
                &["framed", "attach"]
            )
            .is_ok()
        );
        let old = check(
            &hello(1, &["hello"], &["framed"]),
            &["terminal.attach"],
            &["framed", "attach"],
        )
        .unwrap_err();
        assert_eq!(old.kind(), crate::error::ErrorKind::External);
        assert_eq!(
            old.message(),
            "hc 0.1.21 is too old for crew: its hc connect lacks method terminal.attach, feature attach"
        );
        assert_eq!(
            old.hint(),
            "update hc so that it matches herdr-core (hc update), then retry"
        );
        // 很老的 hc：回复里什么都没有。
        let bare = check(&json!({}), &["terminal.run"], &[]).unwrap_err();
        assert_eq!(
            bare.message(),
            "hc unknown is too old for crew: its hc connect lacks protocol generation 1, method terminal.run"
        );
        let newer = check(
            &hello(2, &["terminal.attach"], &["framed", "attach"]),
            &["terminal.attach"],
            &[],
        )
        .unwrap_err();
        assert_eq!(
            newer.message(),
            "hc 0.1.21 speaks protocol generation 2, newer than the generation 1 crew speaks"
        );
        assert_eq!(
            newer.hint(),
            "update crew so that it matches this hc, or use an hc release that still speaks generation 1"
        );
    }
}
