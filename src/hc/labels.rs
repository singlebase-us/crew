//! `hc get` 的 label 缓存（PLAN §4.8 / §4.16）。
//!
//! `hc ls` 的输出不带 label，`hc get <地址> --json` 才有。左栏在岗树和协作图共用一个缓存，
//! 避免每次轮询都问一遍。
//!
//! 只缓存查到 `crew.staff` 的地址：前台 `crew run` 会给**已经在跑**的终端补 label
//! （hc 不能改终端名，只能加 label），没查到就缓存的话那个终端会永远显示「未命名」。
//! 查不到的地址下次请求再问；`hc get` 失败的短期不再问（[`FAILED_TTL`]）。
//!
//! 显示名（`crew.alias`）**不**进这份缓存：它每次轮询都变（`crew alias`、网页改名、前台 `crew run`
//! 认领与退出都会改它），所以由 [`crate::hc::instances::with_relations`] 每轮现问的那次 `hc get`
//! 一起取（PLAN §4.8）。这份缓存只放「员工名」，它的过期规则靠前台认领的有效性，不靠时间。

use super::TerminalInfo;
use crate::error::Result;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// label 名：员工名（`crew run` 启动时写，前台 `crew run` 后补到当前终端上）。
const STAFF: &str = "crew.staff";

/// `hc get` 失败后多久再试：hc 卡住时不要每轮都等一遍超时（每个地址最多 5 秒），但恢复后也
/// 不能拖太久。成功查到的结果不用这个（没有员工名的地址下次照常再问）。
const FAILED_TTL: Duration = Duration::from_secs(10);

#[derive(Debug, Default, Clone)]
pub struct LabelCache {
    map: HashMap<String, TerminalInfo>,
    /// `hc get` 失败的地址 → 失败时间（负缓存）。
    failed: HashMap<String, Instant>,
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

    fn failed_recently(&self, address: &str, now: Instant) -> bool {
        self.failed
            .get(address)
            .is_some_and(|at| now.duration_since(*at) < FAILED_TTL)
    }

    /// 给还没缓存的地址调 `fetch`（serve 传 [`super::get_terminal`]），只缓存查到员工名的。
    pub fn fill<'a>(
        &mut self,
        addresses: impl IntoIterator<Item = &'a str>,
        mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
    ) {
        let now = Instant::now();
        for address in addresses {
            if self.map.contains_key(address) || self.failed_recently(address, now) {
                continue;
            }
            match fetch(address) {
                Ok(info) => {
                    self.failed.remove(address);
                    if info.label(STAFF).is_some_and(|s| !s.is_empty()) {
                        self.map.insert(address.to_owned(), info);
                    }
                }
                Err(_) => {
                    self.failed.insert(address.to_owned(), now);
                }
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
        let now = Instant::now();
        for address in addresses {
            let claimed = self
                .get(address)
                .is_some_and(|info| info.label(super::INTERACTIVE_LABEL) == Some("1"));
            if claimed {
                self.map.remove(address);
                // 认领是否还有效看此刻的前台：上次失败的这次也要重新问。
                self.failed.remove(address);
            }
            if self.map.contains_key(address) || self.failed_recently(address, now) {
                continue;
            }
            // 认领终端每次都要重新问，别的地址照常走缓存。
            match fetch(address) {
                Ok(info) => {
                    self.failed.remove(address);
                    self.cache_staff(&info);
                }
                Err(_) => {
                    self.failed.insert(address.to_owned(), now);
                }
            }
        }
    }

    /// 员工名只缓存查到 `crew.staff` 的（理由见模块注释）：没查到的下次请求再问。
    fn cache_staff(&mut self, info: &TerminalInfo) {
        if info.label(STAFF).is_some_and(|s| !s.is_empty()) {
            self.map.insert(info.address.clone(), info.clone());
        }
    }

    /// 删掉已经不在这批地址里的终端（从 `hc ls` 消失了）。
    pub fn retain(&mut self, live: impl Fn(&str) -> bool) {
        self.map.retain(|address, _| live(address));
        self.failed.retain(|address, _| live(address));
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
    fn fill_retries_after_a_failed_hc_get_once_the_negative_cache_expires() {
        let mut cache = LabelCache::new();
        cache.fill(["t4"], |_| {
            Err(crate::error::Error::external("boom", "test"))
        });
        assert!(cache.is_empty());
        let mut asked = 0;
        cache.fill(["t4"], |address| {
            asked += 1;
            Ok(info(address, Some("fe-dev")))
        });
        assert_eq!(asked, 0, "失败后短期内不再问 hc get（不要每轮都等超时）");
        cache
            .failed
            .insert("t4".to_owned(), Instant::now() - FAILED_TTL);
        cache.fill(["t4"], |address| {
            asked += 1;
            Ok(info(address, Some("fe-dev")))
        });
        assert_eq!(asked, 1);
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
