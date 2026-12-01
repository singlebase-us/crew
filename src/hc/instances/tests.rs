use super::*;

fn t(address: &str, parent: Option<&str>) -> Value {
    let mut v = json!({ "address": address, "name": format!("n-{address}"), "state": "live" });
    if let Some(p) = parent {
        v["parent"] = json!(p);
    }
    v
}

fn ls(terms: Vec<Value>) -> Value {
    json!({ "hidden_finished": 0, "terminals": terms })
}

fn leaf(address: &str) -> Value {
    json!({ "address": address, "children": [] })
}

#[test]
fn stoppable_matches_the_rows_the_page_lists() {
    // t1 是组头（本机实例 t2 的父），t9 只是远端实例的父：左栏不列它，也就不能结束。
    let crew = ls(vec![
        t("t2", Some("t1")),
        t("t3", Some("t2")),
        t("t4", None),
        t("wsl/t5", Some("t9")),
    ]);
    for listed in ["t1", "t2", "t3", "t4"] {
        assert!(stoppable(&crew, None, listed), "{listed} 在左栏里");
    }
    for unlisted in ["t9", "wsl/t5", "t7", "", "t"] {
        assert!(!stoppable(&crew, None, unlisted), "{unlisted} 不在左栏里");
    }
    let listed = with_tree(crew.clone(), None);
    let groups: Vec<&str> = listed["tree"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|g| g["parent"]["address"].as_str())
        .collect();
    assert_eq!(groups, ["t1"], "组头和左栏一致");
}

fn shell_row(address: &str) -> Value {
    json!({ "address": address, "name": "shell-1", "state": "live" })
}

fn shell_info(address: &str, argv: Vec<String>) -> TerminalInfo {
    serde_json::from_value(json!({
        "address": address, "argv": argv, "labels": { "crew.shell": "1" },
    }))
    .unwrap()
}

#[test]
fn page_shells_keep_only_the_wrapper_argv() {
    // t20 是网页起的（argv 是包装命令）；t22 只打了 label（argv 是 bash）；wsl/t23 是远端的。
    let listed = ls(vec![
        shell_row("t20"),
        shell_row("t22"),
        shell_row("wsl/t23"),
    ]);
    let mut cache = ShellCache::new();
    let mut asked = Vec::new();
    let mut fetch = |address: &str| {
        asked.push(address.to_owned());
        let argv = if address == "t20" {
            hc::native_page_shell_argv()
        } else {
            vec!["bash".to_owned()]
        };
        Ok(shell_info(address, argv))
    };
    let out = page_shells(&listed, &mut cache, &mut fetch);
    assert_eq!(out, json!([shell_row("t20")]));
    page_shells(&listed, &mut cache, &mut fetch);
    assert_eq!(asked, ["t20", "t22"], "远端不问；第二次全走缓存");
}

#[test]
fn is_page_shell_needs_label_local_address_and_exact_argv() {
    assert!(hc::is_page_shell(&shell_info(
        "t20",
        hc::native_page_shell_argv()
    )));
    assert!(!hc::is_page_shell(&shell_info(
        "t20",
        vec!["bash".to_owned()]
    )));
    assert!(!hc::is_page_shell(&shell_info(
        "wsl/t20",
        hc::native_page_shell_argv()
    )));
    let mut extra = hc::native_page_shell_argv();
    extra.push("x".to_owned());
    assert!(!hc::is_page_shell(&shell_info("t20", extra)));
    let unlabeled: TerminalInfo = serde_json::from_value(
        json!({ "address": "t20", "argv": hc::native_page_shell_argv(), "labels": null }),
    )
    .unwrap();
    assert!(!hc::is_page_shell(&unlabeled), "argv 对但没有 label");
}

#[test]
fn stoppable_includes_local_shells() {
    // t20 是网页新开的 shell；wsl/t21 是远端的 shell（另一台机器的 crew 管）；t30 是用户自己的终端。
    let crew = ls(vec![t("t2", Some("t1"))]);
    let shells = ls(vec![t("t20", None), t("wsl/t21", None)]);
    assert!(stoppable(&crew, Some(&shells), "t20"));
    assert!(!stoppable(&crew, None, "t20"), "没查 shell 时不认");
    for not_listed in ["wsl/t21", "t30", ""] {
        assert!(!stoppable(&crew, Some(&shells), not_listed), "{not_listed}");
    }
    assert!(stoppable(&crew, Some(&shells), "t1"), "组头照旧");
}

#[test]
fn remote_machine_terminals_excluded() {
    let crew = json!({
        "machines": [{ "name": "wsl", "state": "connected" }],
        "terminals": [t("t1", None), t("wsl/t2", Some("t1")), t("wsl/t3", None)],
    });
    let out = with_tree(crew, None);
    assert_eq!(out["terminals"], json!([t("t1", None)]));
    assert_eq!(
        out["machines"],
        json!([{ "name": "wsl", "state": "connected" }])
    );
    assert_eq!(
        out["tree"],
        json!([{ "parent": null, "children": [leaf("t1")] }])
    );
}

#[test]
fn child_nests_under_crew_parent() {
    let crew = ls(vec![
        t("t2", Some("t1")),
        t("t1", None),
        t("t3", Some("t2")),
    ]);
    let tree = tree(&crew, Some(&crew), &[]);
    assert_eq!(
        tree,
        json!([{ "parent": null, "children": [
            { "address": "t1", "children": [
                { "address": "t2", "children": [leaf("t3")] }
            ] }
        ] }])
    );
}

#[test]
fn non_crew_parent_becomes_group_header() {
    let crew = ls(vec![t("t5", Some("t0")), t("t6", Some("t0"))]);
    let all = ls(vec![
        json!({ "address": "t0", "agent": "pi", "status": "working", "state": "live" }),
        t("t5", Some("t0")),
        t("t6", Some("t0")),
    ]);
    assert_eq!(
        tree(&crew, Some(&all), &[]),
        json!([{
            "parent": { "address": "t0", "name": null, "agent": "pi", "status": "working", "state": "live", "where": null, "present": true },
            "children": [leaf("t5"), leaf("t6")]
        }])
    );
}

#[test]
fn missing_parent_marked_not_present() {
    let crew = ls(vec![t("t5", Some("t9"))]);
    assert_eq!(
        tree(&crew, Some(&crew), &[]),
        json!([{
            "parent": { "address": "t9", "name": null, "agent": null, "status": null, "state": null, "where": null, "present": false },
            "children": [leaf("t5")]
        }])
    );
}

#[test]
fn no_parent_goes_to_null_group() {
    let crew = ls(vec![
        t("t5", Some("t0")),
        t("t7", None),
        t("t6", Some("t0")),
    ]);
    let groups = tree(&crew, Some(&crew), &[]);
    let keys: Vec<Value> = groups
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["parent"]["address"].clone())
        .collect();
    assert_eq!(keys, vec![json!("t0"), Value::Null]);
    assert_eq!(groups[0]["children"], json!([leaf("t5"), leaf("t6")]));
    assert_eq!(groups[1]["children"], json!([leaf("t7")]));
}

#[test]
fn cycle_is_broken_at_smallest_address() {
    let crew = ls(vec![
        t("t3", Some("t2")),
        t("t2", Some("t1")),
        t("t1", Some("t3")),
        t("t8", Some("t8")),
    ]);
    assert_eq!(
        tree(&crew, Some(&crew), &[]),
        json!([{ "parent": null, "children": [
            { "address": "t1", "cycle": true, "children": [
                { "address": "t2", "children": [leaf("t3")] }
            ] },
            { "address": "t8", "cycle": true, "children": [] }
        ] }])
    );
}

fn info(address: &str, staff: Option<&str>) -> TerminalInfo {
    let labels = staff.map(|s| json!({ "crew": "1", "crew.staff": s }));
    serde_json::from_value(json!({ "address": address, "labels": labels })).unwrap()
}

#[test]
fn nameless_terminals_get_their_staff_and_named_ones_are_never_asked() {
    // t2 是前台 `crew run` 的终端（没有名字），父 t1 是 Commander 的终端（也没有名字）；
    // t3 有名字，左栏按名字显示，不需要 label。
    let crew = ls(vec![
        json!({ "address": "t2", "state": "live", "parent": "t1" }),
        t("t3", Some("t2")),
    ]);
    let all = json!({ "terminals": [{ "address": "t1", "state": "live", "agent": "zsh" }] });
    let mut cache = LabelCache::new();
    let mut asked = Vec::new();
    let out = with_staff(with_tree(crew, Some(&all)), &mut cache, |address| {
        asked.push(address.to_owned());
        let staff = if address == "t1" {
            "architect"
        } else {
            "fe-dev"
        };
        Ok(info(address, Some(staff)))
    });
    assert_eq!(asked, ["t2", "t1"], "只问没有终端名的终端");
    assert_eq!(out["terminals"][0]["staff"], "fe-dev");
    assert!(
        out["terminals"][1].get("staff").is_none(),
        "有名字的终端不加 staff 字段"
    );
    assert_eq!(out["tree"][0]["parent"]["staff"], "architect");
}

#[test]
fn a_nameless_terminal_without_a_staff_label_says_null() {
    // label 是后打的（前台 `crew run`），这会儿还没有：字段在，值是 null，界面显示「未命名」。
    let crew = ls(vec![
        json!({ "address": "t2", "state": "live", "parent": "t1" }),
    ]);
    let mut cache = LabelCache::new();
    let out = with_staff(with_tree(crew, None), &mut cache, |address| {
        Ok(info(address, None))
    });
    assert_eq!(out["terminals"][0]["staff"], Value::Null);
    assert_eq!(out["tree"][0]["parent"]["staff"], Value::Null);
}

#[test]
fn staff_field_is_reused_from_the_shared_cache() {
    // 协作图先问过一次（同名缓存），`/api/instances` 不再调 hc get。
    let crew = ls(vec![t("t2", None)]);
    let mut cache = LabelCache::new();
    with_staff(with_tree(crew.clone(), None), &mut cache, |address| {
        Ok(info(address, Some("fe-dev")))
    });
    let mut asked = 0;
    with_staff(with_tree(crew, None), &mut cache, |address| {
        asked += 1;
        Ok(info(address, Some("fe-dev")))
    });
    assert_eq!(asked, 0, "缓存里有这个地址的 label");
}

#[test]
fn unknown_parents_when_all_list_unavailable() {
    let crew = ls(vec![t("t5", Some("t0"))]);
    let out = with_tree(crew.clone(), None);
    assert_eq!(out["terminals"], crew["terminals"]);
    assert_eq!(out["hidden_finished"], 0);
    assert_eq!(
        out["tree"][0]["parent"],
        json!({ "address": "t0", "name": null, "agent": null, "status": null, "state": null, "where": null, "present": null })
    );
}

/// 前台 `crew run` 认领的终端：`crew.pid` 是认领它的 crew 的进程组；`foreground_pid` 等于它时
/// 认领有效，否则（前台回到 shell）失效。
fn claimed(address: &str, foreground_pid: i64) -> TerminalInfo {
    serde_json::from_value(json!({
        "address": address,
        "labels": { "crew": "1", "crew.staff": "commander", "crew.interactive": "1", "crew.pid": "7120" },
        "foreground": { "pid": foreground_pid, "argv": ["x"] },
    }))
    .unwrap()
}

fn nameless(address: &str, parent: Option<&str>) -> Value {
    let mut v = t(address, parent);
    v["name"] = Value::Null;
    v
}

#[test]
fn interactive_root_becomes_its_own_group_header() {
    // t1：有效的前台 Commander（自当组头）；t5：没有 parent 的普通实例（照旧进 null 组）。
    let crew = ls(vec![
        nameless("t1", None),
        t("t2", Some("t1")),
        t("t3", Some("t2")),
        t("t5", None),
    ]);
    let all = ls(vec![
        json!({ "address": "t1", "agent": "claude", "status": "working", "state": "live", "where": "crew-rs / Crew" }),
    ]);
    assert_eq!(
        tree(&crew, Some(&all), &["t1"]),
        json!([
            { "parent": { "address": "t1", "name": null, "agent": "claude", "status": "working", "state": "live", "where": "crew-rs / Crew", "present": true },
              "children": [{ "address": "t2", "children": [leaf("t3")] }] },
            { "parent": null, "children": [leaf("t5")] },
        ])
    );
    // 有 parent 的认领终端（挂在别的终端下面）不提升，照旧是那一组里的节点。
    let nested = ls(vec![nameless("t1", Some("t0")), t("t2", Some("t1"))]);
    assert_eq!(
        tree(&nested, None, &["t1"]),
        json!([{ "parent": { "address": "t0", "name": null, "agent": null, "status": null, "state": null, "where": null, "present": null },
                 "children": [{ "address": "t1", "children": [leaf("t2")] }] }])
    );
}

#[test]
fn checked_drops_stale_claims_and_promotes_live_ones() {
    // t1 有效认领；t8 失效（前台回到 shell），没人挂在下面；t9 失效，下面挂着 t10。
    let crew = ls(vec![
        nameless("t1", None),
        t("t2", Some("t1")),
        nameless("t8", None),
        nameless("t9", None),
        t("t10", Some("t9")),
    ]);
    let mut cache = LabelCache::new();
    let asked = std::cell::RefCell::new(Vec::new());
    let mut fetch = |address: &str| {
        asked.borrow_mut().push(address.to_owned());
        Ok(claimed(address, if address == "t1" { 7120 } else { 100 }))
    };
    let out = with_staff(
        checked(crew, None, None, &mut cache, &mut fetch),
        &mut cache,
        &mut fetch,
    );
    let rows: Vec<&str> = out["terminals"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["address"].as_str())
        .collect();
    assert_eq!(rows, ["t1", "t2", "t10"], "失效认领不是实例");
    let groups: Vec<(Value, Value)> = out["tree"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (g["parent"]["address"].clone(), g["parent"]["staff"].clone()))
        .collect();
    assert_eq!(
        groups,
        [
            (json!("t1"), json!("commander")),
            // 失效认领的终端是人自己的 shell：只当普通组头，不报员工名。
            (json!("t9"), Value::Null),
        ]
    );
    assert_eq!(*asked.borrow(), ["t1", "t8", "t9"], "只问没有名字的终端");
    // 认领是否有效每次都重新看：第二次请求再问一遍认领过的地址。
    let crew = ls(vec![nameless("t1", None)]);
    checked(crew, None, None, &mut cache, &mut fetch);
    assert_eq!(*asked.borrow(), ["t1", "t8", "t9", "t1"]);
}
