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

    /// 缓存的员工名（`crew.staff` label）；没查到过时为 `None`。
    pub fn staff(&self, address: &str) -> Option<&str> {
        self.get(address)?.label(STAFF).filter(|s| !s.is_empty())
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

    /// 删掉已经不在这批地址里的终端（从 `hc ls` 消失了）。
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
}
