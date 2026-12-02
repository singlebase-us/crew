//! `hc get` 的 label 缓存（PLAN §4.8 / §4.16）。
//!
//! `hc ls` 的输出不带 label，`hc get <地址> --json` 才有。左栏在岗树和协作图共用一个缓存，
//! 避免每次轮询都问一遍。
//!
//! 只缓存查到 `crew.staff` 的地址：前台 `crew run` 会给**已经在跑**的终端补 label
//! （hc 不能改终端名，只能加 label），没查到就缓存的话那个终端会永远显示「未命名」。
//! 查不到的地址下次请求再问；`hc get` 失败的也不缓存。

use super::TerminalInfo;
use crate::error::Result;
use std::collections::HashMap;

/// label 名：员工名（`crew run` 启动时写，前台 `crew run` 后补到当前终端上）。
const STAFF: &str = "crew.staff";

#[derive(Debug, Default, Clone)]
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

    /// 缓存的员工名（`crew.staff` label）；没查到过时为 `None`。前台认领已失效的终端
    /// （[`super::Claim::Stale`]）是人自己的 shell，也是 `None`：左栏组头和协作图根节点都不报员工名。
    pub fn staff(&self, address: &str) -> Option<&str> {
        let info = self.get(address)?;
        if info.claim() == super::Claim::Stale {
            return None;
        }
        info.label(STAFF).filter(|s| !s.is_empty())
    }

    /// 给还没缓存的地址调 `fetch`（serve 传 [`super::get_terminal`]），只缓存查到员工名的。
    pub fn fill<'a>(
        &mut self,
        addresses: impl IntoIterator<Item = &'a str>,
        mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
    ) {
        for address in addresses {
            if self.map.contains_key(address) {
                continue;
            }
            if let Ok(info) = fetch(address)
                && info.label(STAFF).is_some_and(|s| !s.is_empty())
            {
                self.map.insert(address.to_owned(), info);
            }
        }
    }

    /// 同 [`LabelCache::fill`]，但缓存过的前台认领终端（`crew.interactive=1`）也重新问：认领是否
    /// 有效看此刻的前台进程（[`super::Claim`]），不能用旧结果。重新问失败或员工名没了就丢掉缓存。
    pub fn refresh<'a>(
        &mut self,
        addresses: impl IntoIterator<Item = &'a str>,
        mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
    ) {
        let addresses: Vec<&str> = addresses.into_iter().collect();
        for address in &addresses {
            let claimed = self
                .get(address)
                .is_some_and(|info| info.label(super::INTERACTIVE_LABEL) == Some("1"));
            if claimed {
                self.map.remove(*address);
            }
        }
        self.fill(addresses, &mut fetch);
    }

    /// 删掉已经不在这批地址里的终端（从 `hc ls` 消失了）。
    pub fn retain(&mut self, live: impl Fn(&str) -> bool) {
        self.map.retain(|address, _| live(address));
    }
}

/// 网页 shell 的核对结果（PLAN §4.26 WB1）：地址 → argv 是不是 crew 的包装命令。argv 创建后不变，
/// 所以查到一次就一直有效；地址从 `hc ls` 里消失时要 [`ShellCache::retain`] 掉，免得 hc 回收地址后
/// 给了另一个终端。`hc get` 失败的不缓存，下次再问。
#[derive(Debug, Default, Clone)]
pub struct ShellCache {
    map: HashMap<String, bool>,
}

impl ShellCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// `address` 是不是网页起的 shell；没缓存时调 `fetch`（serve 传 [`super::get_terminal`]）。
    pub fn verified(
        &mut self,
        address: &str,
        fetch: impl FnOnce(&str) -> Result<TerminalInfo>,
    ) -> bool {
        if let Some(known) = self.map.get(address) {
            return *known;
        }
        match fetch(address) {
            Ok(info) => {
                let yes = super::is_page_shell(&info);
                self.map.insert(address.to_owned(), yes);
                yes
            }
            Err(_) => false,
        }
    }

    pub fn retain(&mut self, live: impl Fn(&str) -> bool) {
        self.map.retain(|address, _| live(address));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn info(address: &str, staff: Option<&str>) -> TerminalInfo {
        let labels = staff.map(|s| json!({ "crew": "1", "crew.staff": s }));
        serde_json::from_value(json!({ "address": address, "labels": labels })).unwrap()
    }

    #[test]
    fn fill_keeps_the_staff_label_and_skips_cached_addresses() {
        let mut cache = LabelCache::new();
        let mut asked = Vec::new();
        cache.fill(["t1", "t2"], |address| {
            asked.push(address.to_owned());
            Ok(info(address, Some("fe-dev")))
        });
        assert_eq!(asked, ["t1", "t2"]);
        assert_eq!(cache.staff("t1"), Some("fe-dev"));

        cache.fill(["t1", "t2"], |address| {
            asked.push(address.to_owned());
            Ok(info(address, Some("fe-dev")))
        });
        assert_eq!(asked, ["t1", "t2"], "缓存过的地址不再问 hc get");
    }

    #[test]
    fn fill_does_not_cache_an_address_without_a_staff_label() {
        // 前台 `crew run` 会给已有终端补 label：这次没查到，下次必须再问。
        let mut cache = LabelCache::new();
        let mut asked = 0;
        for _ in 0..2 {
            cache.fill(["t3"], |address| {
                asked += 1;
                Ok(info(address, None))
            });
        }
        assert_eq!(asked, 2, "没有 staff label 的地址不缓存");
        assert_eq!(cache.staff("t3"), None);
        assert!(cache.is_empty());
    }

    /// 前台认领（`crew.interactive=1`）是否有效看此刻的前台：缓存过也要重新问；别的照旧用缓存。
    #[test]
    fn refresh_asks_again_for_claimed_terminals_only() {
        let mut cache = LabelCache::new();
        let mut asked = Vec::new();
        let mut fetch = |address: &str| {
            asked.push(address.to_owned());
            let mut v =
                json!({ "address": address, "labels": { "crew": "1", "crew.staff": "fe-dev" } });
            if address == "t1" {
                v["labels"]["crew.interactive"] = json!("1");
            }
            Ok(serde_json::from_value(v).unwrap())
        };
        cache.refresh(["t1", "t2"], &mut fetch);
        cache.refresh(["t1", "t2"], &mut fetch);
        assert_eq!(asked, ["t1", "t2", "t1"]);
        // t1 没有前台（认领失效）：仍在缓存里，但不报员工名。
        assert!(cache.get("t1").is_some());
        assert_eq!(cache.staff("t1"), None);
        assert_eq!(cache.staff("t2"), Some("fe-dev"));
    }

    #[test]
    fn fill_retries_after_a_failed_hc_get() {
        let mut cache = LabelCache::new();
        cache.fill(["t4"], |_| {
            Err(crate::error::Error::external("boom", "test"))
        });
        assert!(cache.is_empty());
        cache.fill(["t4"], |address| Ok(info(address, Some("fe-dev"))));
        assert_eq!(cache.staff("t4"), Some("fe-dev"));
    }

    #[test]
    fn retain_drops_addresses_that_left_the_list() {
        let mut cache = LabelCache::new();
        cache.fill(["t5", "t6"], |address| Ok(info(address, Some("fe-dev"))));
        cache.retain(|address| address == "t5");
        assert_eq!(cache.len(), 1);
        assert!(cache.staff("t6").is_none());
    }

    fn shell_terminal(address: &str, argv: Vec<String>) -> TerminalInfo {
        serde_json::from_value(
            json!({ "address": address, "argv": argv, "labels": { "crew.shell": "1" } }),
        )
        .unwrap()
    }

    #[test]
    fn shell_cache_asks_hc_once_per_address_and_forgets_gone_ones() {
        let mut cache = ShellCache::new();
        let mut asked = Vec::new();
        let mut ask = |cache: &mut ShellCache, address: &str| {
            cache.verified(address, |a| {
                asked.push(a.to_owned());
                let argv = if a == "t20" {
                    crate::hc::native_page_shell_argv()
                } else {
                    vec!["bash".to_owned()]
                };
                Ok(shell_terminal(a, argv))
            })
        };
        assert!(ask(&mut cache, "t20"));
        assert!(!ask(&mut cache, "t22"), "只打了 label 的终端");
        assert!(ask(&mut cache, "t20"));
        assert!(!ask(&mut cache, "t22"));
        cache.retain(|a| a == "t22");
        assert!(ask(&mut cache, "t20"), "t20 消失过，重新问");
        assert_eq!(asked, ["t20", "t22", "t20"]);
        // hc get 失败不缓存。
        assert!(!cache.verified("t30", |_| Err(crate::error::Error::external("x", "y"))));
        assert!(cache.verified("t30", |a| Ok(shell_terminal(
            a,
            crate::hc::native_page_shell_argv()
        ))));
    }
}
