//! `hc get` 的 label 缓存（PLAN §4.8 / §4.16）。
//!
//! `hc ls` 的输出不带 label，`hc get <地址> --json` 才有。左栏在岗树和协作图共用一个缓存，
//! 避免每次轮询都问一遍。
//!
//! 只缓存查到 `crew.staff` 的地址：前台 `crew run` 会给**已经在跑**的终端补 label
//! （hc 不能改终端名，只能加 label），没查到就缓存的话那个终端会永远显示「未命名」。
//! 查不到的地址下次请求再问；`hc get` 失败的短期不再问（[`FAILED_TTL`]）。
//!
//! 显示名（`crew.alias`）另有一份过期时间的缓存：这个 label 也会被别的进程（`crew alias`）
//! 改，serve 的缓存看不到，只能过期后重新问。

use super::TerminalInfo;
use crate::error::Result;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// label 名：员工名（`crew run` 启动时写，前台 `crew run` 后补到当前终端上）。
const STAFF: &str = "crew.staff";

/// 显示名多久重新问一次：`crew alias` 在另一个进程里写 label，serve 的缓存看不到；网页自己改名时
/// 会 [`LabelCache::set_alias`] 当场更新，所以只有 CLI 改名要等这一会。
///
/// 30 秒（原先 10 秒）是评审 2026-12-03 的开销修正：左栏和协作图每 10 秒轮询一次，每个终端
/// 一次 `hc get` 子进程；等于轮询间隔时每个终端每轮都要问。拉长到 30 秒后通常三轮才问一遍，
/// 网页改名仍然当场生效，CLI 改的名字最多晚半分钟显示。
const ALIAS_TTL: Duration = Duration::from_secs(30);

/// `hc get` 失败后多久再试：hc 卡住时不要每轮都等一遍超时（每个地址最多 5 秒），但恢复后也
/// 不能拖太久。成功查到的结果不用这个（没有员工名的地址下次照常再问）。
const FAILED_TTL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
struct Alias {
    /// 空 label 当没有（写空就是删除，见 [`super::label_clear_command`]）。
    value: Option<String>,
    at: Instant,
}

#[derive(Debug, Default, Clone)]
pub struct LabelCache {
    map: HashMap<String, TerminalInfo>,
    aliases: HashMap<String, Alias>,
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

    /// 缓存的显示名（`crew.alias` label，PLAN §4.8）；没缓存过、或 label 为空时是 `None`。
    pub fn alias(&self, address: &str) -> Option<&str> {
        self.aliases.get(address)?.value.as_deref()
    }

    /// 补显示名（serve 传 [`super::get_terminal`]）：`crew.alias` 会被别的进程（`crew alias`）改，
    /// 所以过了 [`ALIAS_TTL`] 就重新问；`hc get` 失败的按 [`FAILED_TTL`] 负缓存，别每轮都等超时。
    pub fn aliases<'a>(
        &mut self,
        addresses: impl IntoIterator<Item = &'a str>,
        mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
    ) {
        let now = Instant::now();
        for address in addresses {
            if !self.alias_expired(address, now) {
                continue;
            }
            if self.failed_recently(address, now) {
                continue;
            }
            match fetch(address) {
                Ok(info) => {
                    self.failed.remove(address);
                    let value = info
                        .label(super::ALIAS_LABEL)
                        .filter(|v| !v.is_empty())
                        .map(str::to_owned);
                    self.aliases
                        .insert(address.to_owned(), Alias { value, at: now });
                }
                Err(_) => {
                    self.failed.insert(address.to_owned(), now);
                }
            };
        }
    }

    /// 一次 `hc get` 同时补员工名与显示名（PLAN §4.8）：左栏轮询里每个地址最多起一个子进程。
    /// `staff` 是这次要问员工名的地址（没有终端名的那些），`addresses` 是全部要问显示名的地址；
    /// 员工名只缓存查到 `crew.staff` 的（理由见模块注释），显示名按 [`ALIAS_TTL`] 过期。
    /// 有终端名的地址不为员工名反复问 hc：它的员工名用不上，只有显示名要按 TTL 刷新。
    pub fn observe<'a>(
        &mut self,
        staff: impl IntoIterator<Item = &'a str>,
        addresses: impl IntoIterator<Item = &'a str>,
        mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
    ) {
        let now = Instant::now();
        let staff: Vec<&str> = staff.into_iter().collect();
        for address in addresses {
            let want_staff = staff.contains(&address) && !self.map.contains_key(address);
            let want_alias = self.alias_expired(address, now);
            if (!want_staff && !want_alias) || self.failed_recently(address, now) {
                continue;
            }
            match fetch(address) {
                Ok(info) => {
                    self.failed.remove(address);
                    self.cache(&info, now);
                }
                Err(_) => {
                    self.failed.insert(address.to_owned(), now);
                }
            }
        }
    }

    fn alias_expired(&self, address: &str, now: Instant) -> bool {
        self.aliases
            .get(address)
            .is_none_or(|alias| now.duration_since(alias.at) >= ALIAS_TTL)
    }

    fn failed_recently(&self, address: &str, now: Instant) -> bool {
        self.failed
            .get(address)
            .is_some_and(|at| now.duration_since(*at) < FAILED_TTL)
    }

    /// 刚写过这个地址的显示名：缓存当场更新，下一次左栏轮询不必等 [`ALIAS_TTL`]。
    pub fn set_alias(&mut self, address: &str, alias: Option<&str>) {
        self.aliases.insert(
            address.to_owned(),
            Alias {
                value: alias.filter(|v| !v.is_empty()).map(str::to_owned),
                at: Instant::now(),
            },
        );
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
            // 一次 `hc get` 同时补员工名与显示名：认领终端每次都要重新问，别的地址照常走缓存。
            match fetch(address) {
                Ok(info) => {
                    self.failed.remove(address);
                    self.cache(&info, now);
                }
                Err(_) => {
                    self.failed.insert(address.to_owned(), now);
                }
            }
        }
    }

    /// 把一次 `hc get` 的结果放进两份缓存：员工名只缓存查到 `crew.staff` 的（理由见模块注释），
    /// 显示名每次都更新（没有 label 也是「没有名字」这个结论，同样要缓存）。
    fn cache(&mut self, info: &TerminalInfo, now: Instant) {
        let alias = info
            .label(super::ALIAS_LABEL)
            .filter(|v| !v.is_empty())
            .map(str::to_owned);
        self.aliases.insert(
            info.address.clone(),
            Alias {
                value: alias,
                at: now,
            },
        );
        if info.label(STAFF).is_some_and(|s| !s.is_empty()) {
            self.map.insert(info.address.clone(), info.clone());
        }
    }

    /// 删掉已经不在这批地址里的终端（从 `hc ls` 消失了）。
    pub fn retain(&mut self, live: impl Fn(&str) -> bool) {
        self.map.retain(|address, _| live(address));
        self.aliases.retain(|address, _| live(address));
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

    /// 一次 `hc get` 同时补员工名与显示名：同一个地址不用问两遍（轮询里 N 个子进程的修正之一）。
    #[test]
    fn observe_fills_the_staff_and_display_name_with_one_hc_get() {
        let mut cache = LabelCache::new();
        let mut asked = Vec::new();
        cache.observe(["t1", "t2"], ["t1", "t2"], |address| {
            asked.push(address.to_owned());
            let mut value =
                json!({ "address": address, "labels": { "crew": "1", "crew.staff": "fe-dev" } });
            if address == "t2" {
                value["labels"]["crew.alias"] = json!("构建日志");
            }
            Ok(serde_json::from_value(value).unwrap())
        });
        assert_eq!(asked, ["t1", "t2"]);
        assert_eq!(cache.staff("t1"), Some("fe-dev"));
        assert_eq!(cache.alias("t2"), Some("构建日志"));
        cache.observe(["t1", "t2"], ["t1", "t2"], |address| {
            asked.push(address.to_owned());
            Ok(alias_info(address, None))
        });
        assert_eq!(asked, ["t1", "t2"], "两份缓存都有效时不再问");
    }

    /// `hc get` 失败的地址短负缓存（[`FAILED_TTL`]）内不重问：左栏每 10 秒轮询一次，
    /// 问不到的地址不能每轮都起一个要等到期限的子进程（复审 2026-12-03 P2）。
    #[test]
    fn observe_does_not_ask_a_failing_address_every_round() {
        let mut cache = LabelCache::new();
        let mut asked = 0;
        for _ in 0..3 {
            cache.observe(["t1"], ["t1"], |_| {
                asked += 1;
                Err(crate::error::Error::external("down", "retry"))
            });
        }
        assert_eq!(asked, 1, "失败后 10 秒内只问一次");
        cache
            .failed
            .insert("t1".to_owned(), Instant::now() - FAILED_TTL);
        cache.observe(["t1"], ["t1"], |address| {
            asked += 1;
            Ok(info(address, Some("fe-dev")))
        });
        assert_eq!(asked, 2, "负缓存过期后重新问");
        assert_eq!(cache.staff("t1"), Some("fe-dev"));
    }

    /// 有终端名的地址不为员工名反复问 hc（员工名用不上），但显示名按 [`ALIAS_TTL`] 过期后要刷新。
    #[test]
    fn a_named_address_is_asked_again_only_for_its_display_name() {
        let mut cache = LabelCache::new();
        let mut asked = Vec::new();
        cache.observe(["t1"], ["t1"], |address| {
            asked.push(address.to_owned());
            Ok(info(address, Some("fe-dev")))
        });
        cache.observe(["t2"], ["t1", "t2"], |address| {
            asked.push(address.to_owned());
            Ok(info(address, Some("fe-dev")))
        });
        assert_eq!(asked, ["t1", "t2"], "已缓存员工名的 t1 不再问");
        cache.aliases.get_mut("t1").unwrap().at = Instant::now() - ALIAS_TTL;
        cache.observe(["t2"], ["t1", "t2"], |address| {
            asked.push(address.to_owned());
            Ok(info(address, Some("fe-dev")))
        });
        assert_eq!(asked, ["t1", "t2", "t1"], "显示名过期后只重问它");
    }

    #[test]
    fn retain_drops_addresses_that_left_the_list() {
        let mut cache = LabelCache::new();
        cache.fill(["t5", "t6"], |address| Ok(info(address, Some("fe-dev"))));
        cache.retain(|address| address == "t5");
        assert_eq!(cache.len(), 1);
        assert!(cache.staff("t6").is_none());
    }

    fn alias_info(address: &str, alias: Option<&str>) -> TerminalInfo {
        let labels = alias.map(|a| json!({ "crew": "1", "crew.alias": a }));
        serde_json::from_value(json!({ "address": address, "labels": labels })).unwrap()
    }

    #[test]
    fn aliases_are_asked_once_until_they_expire() {
        let mut cache = LabelCache::new();
        let mut asked = 0;
        for _ in 0..2 {
            cache.aliases(["t1"], |address| {
                asked += 1;
                Ok(alias_info(address, Some("构建日志")))
            });
        }
        assert_eq!(asked, 1, "过期前不再问 hc get");
        assert_eq!(cache.alias("t1"), Some("构建日志"));
        // `crew alias` 在别的进程里改 label：过期后必须重新问，否则左栏永远显示旧名字。
        cache.aliases.insert(
            "t1".to_owned(),
            Alias {
                value: Some("构建日志".to_owned()),
                at: Instant::now() - ALIAS_TTL,
            },
        );
        cache.aliases(["t1"], |address| {
            asked += 1;
            Ok(alias_info(address, Some("新的名字")))
        });
        assert_eq!(asked, 2);
        assert_eq!(cache.alias("t1"), Some("新的名字"));
    }

    #[test]
    fn set_alias_shows_at_once_and_an_empty_label_clears_it() {
        let mut cache = LabelCache::new();
        cache.set_alias("t1", Some("构建日志"));
        let mut asked = 0;
        cache.aliases(["t1"], |address| {
            asked += 1;
            Ok(alias_info(address, None))
        });
        assert_eq!(asked, 0, "网页刚写完，不必等过期");
        assert_eq!(cache.alias("t1"), Some("构建日志"));
        cache.set_alias("t1", None);
        assert_eq!(cache.alias("t1"), None, "清空就是恢复默认");
    }

    #[test]
    fn retain_drops_display_names_of_gone_terminals() {
        let mut cache = LabelCache::new();
        cache.set_alias("t1", Some("构建日志"));
        cache.retain(|address| address != "t1");
        assert_eq!(cache.alias("t1"), None);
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
