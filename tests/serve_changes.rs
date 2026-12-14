//! Read-only changes routes through the HTTP and stdio transports.

mod common;

use common::{Sandbox, serve::Serve, stdio::StdioServe};
use crew::infra::project::{Platform, key_on};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn target(sb: &mut Sandbox, cwd: &Path, project: &str) {
    sb.set_env(
        "FAKE_HC_LS_LABEL_REPLY",
        json!({"terminals":[{"address":"t1","cwd":cwd,"state":"live"}]}).to_string(),
    );
    sb.set_env("FAKE_HC_GET_REPLY", json!({"address":"t1","name":"worker","cwd":cwd,"state":"live","labels":{"crew":"1","crew.project":project}}).to_string());
}

fn sandbox() -> Sandbox {
    let mut sb = Sandbox::new();
    fs::write(sb.repo().join("中 &#+.txt"), "before\n").unwrap();
    fs::write(sb.repo().join("icon.svg"), "<svg/>\n").unwrap();
    sb.commit_all("initial");
    let wt = sb.add_worktree("changes");
    fs::write(wt.join("中 &#+.txt"), "after\n").unwrap();
    let key = key_on(Platform::NATIVE, sb.repo());
    target(&mut sb, &wt, &key);
    sb
}

#[test]
fn http_changes_routes_return_repository_data() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let list = serve.get_json("/api/changes");
    assert_eq!(
        list,
        json!({"worktrees":[{
            "address":"t1","name":"worker","branch":"changes","cwd":sb.root().join("repo-wt").join("changes"),
            "kind":"worktree","state":"ok","files":1,"reason":null
        }]})
    );
    let detail = serve.get_json("/api/changes/t1");
    assert_eq!(
        detail["file_list"],
        json!([{"path":"中 &#+.txt","orig_path":null,"x":".","y":"M","staged":false,"additions":1,"deletions":1,"binary":false}])
    );
    let log = serve.get_json("/api/changes/t1/log?limit=120");
    assert_eq!(log["has_more"], false);
    let sha = log["commits"][0]["sha"].as_str().unwrap();
    assert_eq!(detail["head"], sha);
    let files = serve.get_json(&format!("/api/changes/t1/files?commit={sha}"));
    assert_eq!(files["commit"], log["commits"][0]);
    assert_eq!(files["files"].as_array().unwrap().len(), 2);
    let diff = serve.get_json("/api/changes/t1/diff?path=%E4%B8%AD%20%26%23%2B.txt");
    assert_eq!(diff["path"], "中 &#+.txt");
    assert_eq!(
        diff["hunks"][0]["rows"],
        json!([
            {"kind":"-","text":"before","old":1,"new":null},
            {"kind":"+","text":"after","old":null,"new":1}
        ])
    );
    let image = serve.get_json(&format!(
        "/api/changes/t1/image?path=icon.svg&side=new&commit={sha}"
    ));
    assert_eq!(
        image,
        json!({"path":"icon.svg","side":"new","mime":"image/svg+xml","size":7,"too_large":false,"data":"PHN2Zy8+Cg=="})
    );
}

/// crew-rs#435：历史里点开文件报「staged and commit cannot be used together」。根因是 `parse::commit_files`
/// 给提交里的文件写了 `staged: true`。分工：这条守后端那半——提交文件行上的 `staged` 为假，且把每一行
/// （含重命名的 `orig`）回填成 `/diff` 与 `/image`（old / new）请求都能打开；页面拼 query 时有 `commit` 就不带
/// `staged`，由前端的 `web/src/api/changesQuery.test.ts` 守（这里的 query 是照它手写的，不是页面生成的）。
#[test]
fn commit_files_open_with_the_query_the_page_builds() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    // 第二个提交：改文本、把图片改名（`orig_path` 那条路），根提交里的图片只有新的一侧。
    sb.git(&wt, &["mv", "icon.svg", "new.svg"]);
    sb.git(&wt, &["add", "--", "中 &#+.txt"]);
    sb.git(&wt, &["commit", "-m", "rename the icon"]);
    let serve = Serve::start(&sb);
    let log = serve.get_json("/api/changes/t1/log");
    let commits = log["commits"].as_array().unwrap();
    assert_eq!(commits.len(), 2);
    let mut renamed = 0;
    let mut images = 0;
    for (index, commit) in commits.iter().enumerate() {
        let root = index == commits.len() - 1;
        let sha = commit["sha"].as_str().unwrap();
        let files = serve.get_json(&format!("/api/changes/t1/files?commit={sha}"));
        let files = files["files"].as_array().unwrap();
        assert!(!files.is_empty());
        for file in files {
            assert_eq!(file["staged"], false, "{file}");
            let path = file["path"].as_str().unwrap();
            let mut query = format!("path={}", encode(path));
            if let Some(orig) = file["orig_path"].as_str() {
                renamed += 1;
                query.push_str(&format!("&orig={}", encode(orig)));
            }
            query.push_str(&format!("&commit={sha}"));
            let res = serve.get(&format!("/api/changes/t1/diff?{query}"));
            assert_eq!(res.status, 200, "{query}: {}", res.body);
            if path.ends_with(".svg") {
                images += 1;
                let new = serve.get(&format!("/api/changes/t1/image?{query}&side=new"));
                assert_eq!(new.status, 200, "{query}: {}", new.body);
                // 根提交里新增的图片没有旧的一侧；改名的那个旧的一侧是 `orig` 的内容。
                let old = serve.get(&format!("/api/changes/t1/image?{query}&side=old"));
                assert_eq!(
                    old.status,
                    if root { 404 } else { 200 },
                    "{query}: {}",
                    old.body
                );
            }
        }
    }
    assert_eq!((renamed, images), (1, 2));
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[test]
fn changes_query_errors_match_across_transports() {
    let sb = sandbox();
    let http = Serve::start(&sb);
    let mut stdio = StdioServe::start(&sb);
    stdio.next();
    for (index, (path, status)) in [
        ("/api/changes/t1/log?limit=1001", 400),
        ("/api/changes/t1/log?skip=1000001", 400),
        ("/api/changes/t1/diff?path=%FF", 400),
        ("/api/changes/t1/diff?path=%00", 400),
        ("/api/changes/t1/diff?path=%", 400),
        ("/api/changes/t1/diff?path=icon.svg&staged=0", 400),
        ("/api/changes/t1/image?path=icon.svg", 400),
        ("/api/changes/t1/unknown", 404),
        ("/api/changes/host/t1/diff?path=icon.svg", 404),
        ("/api/changes/t1/diff?path=../icon.svg", 400),
        ("/api/changes/t1/diff?path=%2Ficon.svg", 400),
        ("/api/changes/t1/diff?path=icon.svg", 404),
        ("/api/changes/t1/files?commit=1234", 400),
        ("/api/changes/t1", 200),
    ]
    .into_iter()
    .enumerate()
    {
        let res = http.get(path);
        assert_eq!(res.status, status, "{path}: {}", res.body);
        let framed = stdio.request(
            u32::try_from(index + 1).unwrap(),
            &json!({"method":"GET","path":path}),
        );
        assert_eq!(framed["status"], status, "{path}: {framed}");
        assert_eq!(
            serde_json::from_str::<Value>(framed["body"].as_str().unwrap()).unwrap(),
            res.json()
        );
        if status != 200 {
            assert!(res.json()["hint"].is_string());
        }
    }
}

#[cfg(unix)]
#[test]
fn third_changes_request_is_503_with_hint_and_leaves_workers_for_others() {
    use std::{
        thread,
        time::{Duration, Instant},
    };

    let mut sb = sandbox();
    let gate = sb.root().join("release-status");
    let arrivals = sb.root().join("status-arrivals");
    fs::create_dir(&arrivals).unwrap();
    sb.set_env("TEST_GATE", &gate);
    sb.set_env("TEST_ARRIVALS", &arrivals);
    git_wrapper(
        &mut sb,
        r#"for arg do
        if [ "$arg" = status ]; then
            : > "$TEST_ARRIVALS/$$"
            while [ ! -e "$TEST_GATE" ]; do /bin/sleep 0.02; done
        fi
    done"#,
    );
    let serve = Serve::start(&sb);
    thread::scope(|scope| {
        let first = scope.spawn(|| serve.get("/api/changes/t1"));
        let second = scope.spawn(|| serve.get("/api/changes/t1"));
        let until = Instant::now() + Duration::from_secs(3);
        while fs::read_dir(&arrivals).unwrap().count() < 2 {
            assert!(
                Instant::now() < until,
                "two requests did not reach git status"
            );
            thread::sleep(Duration::from_millis(10));
        }
        let busy = serve.get("/api/changes/t1");
        assert_eq!(busy.status, 503, "{}", busy.body);
        assert_eq!(
            busy.json(),
            json!({
                "error":"crew serve is already answering 2 changes requests",
                "hint":"changes are still loading; the page retries on the next refresh"
            })
        );
        assert_eq!(serve.get("/api/instances").status, 200);
        assert!(!first.is_finished() && !second.is_finished());
        fs::write(&gate, []).unwrap();
        for request in [first, second] {
            let res = request.join().unwrap();
            assert_eq!(res.status, 200, "{}", res.body);
        }
    });
    assert_eq!(serve.get("/api/changes/t1/log?limit=0").status, 400);
}

#[test]
fn status_does_not_rewrite_the_index() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    let index = sb.git(
        &wt,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    );
    let index = std::path::Path::new(index.trim());
    let before = fs::read(index).unwrap();
    let modified = fs::metadata(index).unwrap().modified().unwrap();
    let serve = Serve::start(&sb);
    assert_eq!(serve.get_json("/api/changes/t1")["state"], "ok");
    assert_eq!(fs::read(index).unwrap(), before);
    assert_eq!(fs::metadata(index).unwrap().modified().unwrap(), modified);
}

#[test]
fn reads_while_index_lock_is_held() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    let lock = sb.git(
        &wt,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "index.lock",
        ],
    );
    fs::write(lock.trim(), b"another process owns this lock").unwrap();
    let serve = Serve::start(&sb);
    assert_eq!(serve.get_json("/api/changes/t1")["state"], "ok");
    assert_eq!(
        fs::read(lock.trim()).unwrap(),
        b"another process owns this lock"
    );
}

#[test]
fn log_pages_with_has_more() {
    let sb = sandbox();
    sb.git(
        &sb.root().join("repo-wt/changes"),
        &["commit", "--allow-empty", "-m", "second"],
    );
    let serve = Serve::start(&sb);
    let first = serve.get_json("/api/changes/t1/log?limit=1");
    let second = serve.get_json("/api/changes/t1/log?limit=1&skip=1");
    assert_eq!(first["commits"].as_array().unwrap().len(), 1);
    assert_eq!(second["commits"].as_array().unwrap().len(), 1);
    assert_eq!(first["has_more"], true);
    assert_eq!(second["has_more"], false);
    assert_eq!(first["commits"][0]["subject"], "second");
    assert_eq!(
        first["commits"][0]["parents"],
        json!([second["commits"][0]["sha"]])
    );
}

#[test]
fn commit_outside_branch_is_404() {
    let sb = sandbox();
    sb.git(sb.repo(), &["commit", "--allow-empty", "-m", "outside"]);
    let sha = sb.git(sb.repo(), &["rev-parse", "HEAD"]);
    let serve = Serve::start(&sb);
    let res = serve.get(&format!("/api/changes/t1/files?commit={}", sha.trim()));
    assert_eq!(res.status, 404, "{}", res.body);
}

#[test]
fn refusals_are_409_without_conflict_flag() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let res = serve.get("/api/changes/t1/image?path=%E4%B8%AD%20%26%23%2B.txt&side=new");
    assert_eq!(res.status, 409, "{}", res.body);
    assert!(res.json()["hint"].is_string());
    assert!(res.json().get("conflict").is_none());
}

#[test]
fn list_json_shape() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    assert_eq!(
        serve.get_json("/api/changes"),
        json!({"worktrees":[{"address":"t1","name":"worker","branch":"changes","cwd":sb.root().join("repo-wt").join("changes"),"kind":"worktree","state":"ok","files":1,"reason":null}]})
    );
}

#[test]
fn detail_json_shape() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let d = serve.get_json("/api/changes/t1");
    for key in [
        "address",
        "name",
        "branch",
        "cwd",
        "kind",
        "state",
        "files",
        "reason",
        "project",
        "worktree",
        "detached",
        "head",
        "file_list",
        "files_truncated",
    ] {
        assert!(d.get(key).is_some(), "{key}: {d}");
    }
    assert_eq!(d["detached"], false);
    assert_eq!(d["files_truncated"], false);
}

#[test]
fn log_json_shape() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let log = serve.get_json("/api/changes/t1/log");
    assert_eq!(
        log.as_object().unwrap().keys().cloned().collect::<Vec<_>>(),
        ["commits", "has_more"]
    );
    let c = &log["commits"][0];
    for key in [
        "sha",
        "parents",
        "short",
        "subject",
        "author_name",
        "author_time",
        "files",
        "insertions",
        "deletions",
    ] {
        assert!(c.get(key).is_some(), "{key}: {c}");
    }
}

#[test]
fn files_json_shape() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let sha = serve.get_json("/api/changes/t1/log")["commits"][0]["sha"]
        .as_str()
        .unwrap()
        .to_owned();
    let files = serve.get_json(&format!("/api/changes/t1/files?commit={sha}"));
    assert_eq!(files["sha"], sha);
    assert_eq!(files["commit"]["sha"], sha);
    assert_eq!(files["files_truncated"], false);
    assert!(files["files"].is_array());
}

#[test]
fn diff_json_shape() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let d = serve.get_json("/api/changes/t1/diff?path=%E4%B8%AD%20%26%23%2B.txt");
    for key in [
        "path",
        "commit",
        "binary",
        "too_large",
        "size",
        "truncated",
        "additions",
        "deletions",
        "hunks",
        "unmerged",
    ] {
        assert!(d.get(key).is_some(), "{key}: {d}");
    }
}

#[test]
fn image_json_shape() {
    let sb = sandbox();
    fs::write(
        sb.root().join("repo-wt/changes/icon.svg"),
        "<svg><title>updated</title></svg>\n",
    )
    .unwrap();
    let serve = Serve::start(&sb);
    let image = serve.get_json("/api/changes/t1/image?path=icon.svg&side=new");
    assert_eq!(
        image
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        ["data", "mime", "path", "side", "size", "too_large"]
    );
    assert_eq!(image["mime"], "image/svg+xml");
}

#[test]
fn diff_truncates_at_5000_rows() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    fs::write(
        wt.join("untracked-many"),
        (0..6000).map(|i| format!("line-{i}\n")).collect::<String>(),
    )
    .unwrap();
    let serve = Serve::start(&sb);
    let d = serve.get_json("/api/changes/t1/diff?path=untracked-many");
    let rows: usize = d["hunks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["rows"].as_array().unwrap().len())
        .sum();
    assert_eq!(rows, 5000);
    assert_eq!(d["truncated"], true);
}

#[test]
fn long_line_is_cut_at_2000_chars() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    fs::write(wt.join("untracked-long"), format!("{}\n", "x".repeat(2500))).unwrap();
    let serve = Serve::start(&sb);
    let d = serve.get_json("/api/changes/t1/diff?path=untracked-long");
    assert_eq!(
        d["hunks"][0]["rows"][0]["text"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        2000
    );
    assert_eq!(d["truncated"], true);
}

#[test]
fn untracked_over_1_mib_is_too_large() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    fs::write(wt.join("untracked"), vec![b'x'; 1024 * 1024 + 1]).unwrap();
    let serve = Serve::start(&sb);
    let d = serve.get_json("/api/changes/t1/diff?path=untracked");
    assert_eq!(d["too_large"], true);
    assert_eq!(d["size"], 1024 * 1024 + 1);
}

#[test]
fn image_over_5_mib_has_no_data() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    fs::write(
        wt.join("large.svg"),
        format!("<svg>{}</svg>", " ".repeat(5 * 1024 * 1024)),
    )
    .unwrap();
    let serve = Serve::start(&sb);
    let image = serve.get_json("/api/changes/t1/image?path=large.svg&side=new");
    assert_eq!(image["too_large"], true);
    assert!(image["data"].is_null());
}

#[test]
fn file_list_stops_at_200() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    for i in 0..201 {
        fs::write(wt.join(format!("untracked-{i:03}")), "one\ntwo\n").unwrap();
    }
    let serve = Serve::start(&sb);
    let detail = serve.get_json("/api/changes/t1");
    assert_eq!(detail["files"], 202);
    assert_eq!(detail["files_truncated"], true);
    assert_eq!(detail["file_list"].as_array().unwrap().len(), 200);
}

fn assert_state(serve: &Serve, state: &str) {
    let summary = serve.get_json("/api/changes");
    assert_eq!(summary["worktrees"][0]["state"], state, "{summary}");
    let detail = serve.get_json("/api/changes/t1");
    assert_eq!(detail["state"], state, "{detail}");
    assert_eq!(detail["reason"], summary["worktrees"][0]["reason"]);
    if state != "unborn" {
        assert!(detail["files"].is_null());
        let refused = serve.get("/api/changes/t1/log");
        assert_eq!(refused.status, 409, "{}", refused.body);
        assert!(refused.json().get("conflict").is_none());
    }
}

#[test]
fn state_gone() {
    let sb = sandbox();
    fs::remove_dir_all(sb.root().join("repo-wt/changes")).unwrap();
    assert_state(&Serve::start(&sb), "gone");
}

#[test]
fn state_gone_when_pruned() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    let git_dir = sb.git(&wt, &["rev-parse", "--absolute-git-dir"]);
    fs::remove_dir_all(git_dir.trim()).unwrap();
    assert!(wt.join(".git").is_file());
    assert_state(&Serve::start(&sb), "gone");
}

#[test]
fn state_not_git() {
    let mut sb = sandbox();
    let dir = sb.root().join("plain-directory");
    fs::create_dir(&dir).unwrap();
    let key = key_on(Platform::NATIVE, sb.repo());
    target(&mut sb, &dir, &key);
    assert_state(&Serve::start(&sb), "not_git");
}

#[test]
fn state_other_project() {
    let mut sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    let other = key_on(Platform::NATIVE, &sb.root().join("different-project"));
    target(&mut sb, &wt, &other);
    assert_state(&Serve::start(&sb), "other_project");
}

#[test]
fn state_unborn() {
    let mut sb = Sandbox::new();
    let repo = sb.repo().to_owned();
    let key = key_on(Platform::NATIVE, &repo);
    target(&mut sb, &repo, &key);
    fs::write(repo.join("new.txt"), "untracked\n").unwrap();
    let serve = Serve::start(&sb);
    assert_state(&serve, "unborn");
    assert_eq!(serve.get_json("/api/changes/t1")["files"], 1);
    assert_eq!(
        serve.get_json("/api/changes/t1/log"),
        json!({"commits":[] ,"has_more":false})
    );
}

#[cfg(unix)]
fn git_wrapper(sb: &mut Sandbox, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let dir = sb.root().join("bin");
    fs::create_dir_all(&dir).unwrap();
    let git = dir.join("git");
    let path = std::env::var_os("PATH").unwrap();
    let real_git = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|path| path.is_file())
        .unwrap();
    fs::write(
        &git,
        format!("#!/bin/sh\n{script}\nexec \"$TEST_REAL_GIT\" \"$@\"\n"),
    )
    .unwrap();
    sb.set_env("TEST_REAL_GIT", real_git);
    fs::set_permissions(&git, fs::Permissions::from_mode(0o700)).unwrap();
    sb.path(&dir);
}

#[cfg(unix)]
#[test]
fn detail_has_one_deadline_for_all_git_calls() {
    let mut sb = sandbox();
    git_wrapper(
        &mut sb,
        r#"if [ "$1" = --no-pager ]; then /bin/sleep 4.5; fi"#,
    );
    let serve = Serve::start(&sb);
    let detail = serve.get("/api/changes/t1");
    assert_eq!(detail.status, 502, "{}", detail.body);
    assert!(
        detail.json()["error"]
            .as_str()
            .unwrap()
            .contains("within 8 s (stopped at git status)")
    );
}

#[cfg(unix)]
#[test]
fn state_overflow() {
    let mut sb = sandbox();
    git_wrapper(
        &mut sb,
        r#"for arg do
        if [ "$arg" = status ]; then exec /bin/dd if=/dev/zero bs=1048576 count=5; fi
    done"#,
    );
    assert_state(&Serve::start(&sb), "overflow");
}

#[cfg(unix)]
#[test]
fn state_no_git() {
    let mut sb = sandbox();
    // Project detection needs Git at startup. Remove only the fixture wrapper after that call.
    git_wrapper(&mut sb, r#"/bin/rm -- "$0""#);
    let serve = Serve::start(&sb);
    assert_eq!(
        serve.get_json("/api/changes")["worktrees"][0]["state"],
        "no_git"
    );
    let detail = serve.get("/api/changes/t1");
    assert_eq!(detail.status, 502, "{}", detail.body);
    assert_eq!(
        detail.json()["hint"],
        "install git and make sure crew serve sees it on PATH"
    );
}

#[test]
fn branch_named_like_a_sha_is_not_used() {
    let sb = sandbox();
    let name = "1111111111111111111111111111111111111111";
    sb.git(sb.repo(), &["branch", name]);
    let serve = Serve::start(&sb);
    let res = serve.get(&format!("/api/changes/t1/files?commit={name}"));
    assert_eq!(res.status, 404, "{}", res.body);
}

#[test]
fn untracked_lines_are_counted_only_for_listed_files() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    fs::write(wt.join(".gitignore"), "ignored\n").unwrap();
    fs::write(wt.join("ignored"), "secret\n").unwrap();
    fs::write(wt.join("visible"), "one\ntwo").unwrap();
    let serve = Serve::start(&sb);
    let detail = serve.get_json("/api/changes/t1");
    let files = detail["file_list"].as_array().unwrap();
    assert!(!files.iter().any(|file| file["path"] == "ignored"));
    let visible = files.iter().find(|file| file["path"] == "visible").unwrap();
    assert_eq!(visible["additions"], 2);
    assert_eq!(serve.get("/api/changes/t1/diff?path=ignored").status, 404);
}

#[test]
fn repo_config_does_not_change_the_diff_format() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    let route = "/api/changes/t1/diff?path=%E4%B8%AD%20%26%23%2B.txt";
    let serve = Serve::start(&sb);
    let before = serve.get_json(route);
    for (key, value) in [
        ("diff.noprefix", "true"),
        ("diff.mnemonicPrefix", "true"),
        ("diff.suppressBlankEmpty", "true"),
        ("core.quotePath", "true"),
    ] {
        sb.git(&wt, &["config", key, value]);
    }
    assert_eq!(serve.get_json(route), before);
}

#[cfg(unix)]
#[test]
fn repo_config_programs_are_not_run() {
    use std::os::unix::fs::PermissionsExt;
    let mut sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    let program = sb.root().join("marker-program");
    let marker = sb.root().join("program-ran");
    fs::write(&program, "#!/bin/sh\n: > \"$TEST_MARKER\"\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    sb.set_env("TEST_MARKER", &marker);
    for key in ["core.fsmonitor", "diff.external", "diff.test.textconv"] {
        sb.git(&wt, &["config", key, program.to_str().unwrap()]);
    }
    fs::write(wt.join(".gitattributes"), "*.txt diff=test\n").unwrap();
    let serve = Serve::start(&sb);
    assert_eq!(serve.get_json("/api/changes/t1")["state"], "ok");
    let diff = serve.get_json("/api/changes/t1/diff?path=%E4%B8%AD%20%26%23%2B.txt");
    assert_eq!(diff["hunks"][0]["rows"][1]["text"], "after");
    assert!(!marker.exists());
}

#[cfg(unix)]
#[test]
fn index_side_reads_stage_zero() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    fs::write(wt.join("1:foo.svg"), "<svg/>\n").unwrap();
    sb.git(&wt, &["add", "--", "1:foo.svg"]);
    let serve = Serve::start(&sb);
    let image = serve.get_json("/api/changes/t1/image?path=1%3Afoo.svg&staged=1&side=new");
    assert_eq!(image["data"], "PHN2Zy8+Cg==");
}

#[cfg(unix)]
#[test]
fn pathspec_magic_is_literal() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    for name in ["*.txt", ":(top)x"] {
        fs::write(wt.join(name), "unique\n").unwrap();
        sb.git(&wt, &["--literal-pathspecs", "add", "--", name]);
    }
    let serve = Serve::start(&sb);
    for path in ["%2A.txt", "%3A%28top%29x"] {
        let diff = serve.get_json(&format!("/api/changes/t1/diff?path={path}&staged=1"));
        assert_eq!(diff["hunks"][0]["rows"][0]["text"], "unique");
        assert_eq!(diff["additions"], 1);
    }
}

#[cfg(unix)]
#[test]
fn summary_marks_slow_instances_budget_and_keeps_others() {
    let mut sb = Sandbox::new();
    sb.commit_all("initial");
    let slow = sb.add_worktree("slow");
    let fast = sb.add_worktree("fast");
    let key = key_on(Platform::NATIVE, sb.repo());
    sb.set_env("FAKE_HC_LS_LABEL_REPLY", json!({"terminals":[{"address":"slow","cwd":slow,"state":"live"},{"address":"fast","cwd":fast,"state":"live"}]}).to_string());
    let replies = sb.root().join("replies");
    fs::create_dir(&replies).unwrap();
    for (address, cwd) in [("slow", slow), ("fast", fast)] {
        fs::write(replies.join(format!("{address}.json")), json!({"address":address,"cwd":cwd,"state":"live","labels":{"crew":"1","crew.project":key}}).to_string()).unwrap();
    }
    sb.set_env("FAKE_HC_GET_DIR", replies);
    git_wrapper(
        &mut sb,
        r#"for arg do
        case "$arg" in */slow) exec /bin/sleep 5;; esac
    done"#,
    );
    let serve = Serve::start(&sb);
    let list = serve.get_json("/api/changes");
    assert_eq!(list["worktrees"][0]["address"], "fast");
    assert_eq!(list["worktrees"][0]["state"], "ok");
    assert_eq!(list["worktrees"][1]["state"], "budget");
}

#[test]
fn merge_commit_lists_parents_and_files_against_first_parent() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    sb.git(sb.repo(), &["checkout", "-b", "side"]);
    fs::write(sb.repo().join("side.txt"), "side\n").unwrap();
    sb.commit_all("side commit");
    let side = sb.git(sb.repo(), &["rev-parse", "HEAD"]);
    sb.git(&wt, &["add", "--", "中 &#+.txt"]);
    sb.git(&wt, &["commit", "-m", "first parent"]);
    let first = sb.git(&wt, &["rev-parse", "HEAD"]);
    sb.git(&wt, &["merge", "--no-ff", "-m", "merge sides", "side"]);
    let serve = Serve::start(&sb);
    let log = serve.get_json("/api/changes/t1/log");
    let merge = &log["commits"][0];
    assert_eq!(merge["parents"], json!([first.trim(), side.trim()]));
    assert_eq!(merge["files"], 1);
    let sha = merge["sha"].as_str().unwrap();
    let files = serve.get_json(&format!("/api/changes/t1/files?commit={sha}"));
    assert_eq!(files["files"].as_array().unwrap().len(), 1);
    assert_eq!(files["files"][0]["path"], "side.txt");
}

#[test]
fn image_sides_follow_the_diff_sides() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    sb.git(&wt, &["mv", "icon.svg", "new.svg"]);
    fs::write(wt.join("new.svg"), "<svg>index</svg>\n").unwrap();
    sb.git(&wt, &["add", "new.svg"]);
    fs::write(wt.join("new.svg"), "<svg>worktree</svg>\n").unwrap();
    let serve = Serve::start(&sb);
    let data = |query| serve.get_json(query)["data"].clone();
    let staged_old = data("/api/changes/t1/image?path=new.svg&orig=icon.svg&staged=1&side=old");
    let staged_new = data("/api/changes/t1/image?path=new.svg&staged=1&side=new");
    let unstaged_old = data("/api/changes/t1/image?path=new.svg&side=old");
    let unstaged_new = data("/api/changes/t1/image?path=new.svg&side=new");
    assert_eq!(staged_old, "PHN2Zy8+Cg==");
    assert_eq!(staged_new, "PHN2Zz5pbmRleDwvc3ZnPgo=");
    assert_eq!(unstaged_old, staged_new);
    assert_eq!(unstaged_new, "PHN2Zz53b3JrdHJlZTwvc3ZnPgo=");
}

#[test]
fn unmerged_file_diff_is_flagged() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    fs::write(sb.repo().join("中 &#+.txt"), "side\n").unwrap();
    sb.commit_all("side commit");
    let side = sb.git(sb.repo(), &["rev-parse", "HEAD"]);
    sb.git(&wt, &["add", "--", "中 &#+.txt"]);
    sb.git(&wt, &["commit", "-m", "first parent"]);
    sb.git(&wt, &["read-tree", "-m", "HEAD^", "HEAD", side.trim()]);
    let serve = Serve::start(&sb);
    let diff = serve.get_json("/api/changes/t1/diff?path=%E4%B8%AD%20%26%23%2B.txt");
    assert_eq!(diff["unmerged"], true);
    assert_eq!(diff["hunks"], json!([]));
}

#[test]
fn log_limit_over_100_is_accepted() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    // Build a chain of empty commits without rewriting the index on every iteration.
    let tree = sb.git(&wt, &["rev-parse", "HEAD^{tree}"]);
    let mut parent = sb.git(&wt, &["rev-parse", "HEAD"]);
    for i in 1..120 {
        parent = sb.git(
            &wt,
            &[
                "commit-tree",
                tree.trim(),
                "-p",
                parent.trim(),
                "-m",
                &format!("commit {i}"),
            ],
        );
    }
    sb.git(&wt, &["update-ref", "HEAD", parent.trim()]);
    let serve = Serve::start(&sb);
    let log = serve.get_json("/api/changes/t1/log?limit=120");
    assert_eq!(log["commits"].as_array().unwrap().len(), 120);
    assert_eq!(log["has_more"], false);
}

#[test]
fn log_is_in_date_order_children_before_parents() {
    let sb = sandbox();
    let wt = sb.root().join("repo-wt/changes");
    let tree = sb.git(&wt, &["rev-parse", "HEAD^{tree}"]);
    let parent = sb.git(&wt, &["rev-parse", "HEAD"]);
    let child = sb.git_with_env(
        &wt,
        &[
            "commit-tree",
            tree.trim(),
            "-p",
            parent.trim(),
            "-m",
            "child",
        ],
        &[("GIT_COMMITTER_DATE", "2001-01-01T00:00:00Z")],
    );
    sb.git(&wt, &["update-ref", "HEAD", child.trim()]);
    let log = Serve::start(&sb).get_json("/api/changes/t1/log");
    assert_eq!(log["commits"][0]["subject"], "child");
    assert_eq!(log["commits"][0]["parents"], json!([parent.trim()]));
    assert_eq!(log["commits"][1]["sha"], parent.trim());
}

#[test]
fn route_split_reads_sub_paths_and_refuses_slashes() {
    let mut sb = Sandbox::new();
    sb.commit_all("initial");
    let wt = sb.add_worktree("changes");
    let key = key_on(Platform::NATIVE, sb.repo());
    sb.set_env(
        "FAKE_HC_LS_LABEL_REPLY",
        json!({"terminals":[{"address":"log","cwd":wt,"state":"live"}]}).to_string(),
    );
    sb.set_env(
        "FAKE_HC_GET_REPLY",
        json!({"address":"log","cwd":wt,"state":"live","labels":{"crew":"1","crew.project":key}})
            .to_string(),
    );
    let serve = Serve::start(&sb);
    assert_eq!(serve.get_json("/api/changes/log")["address"], "log");
    assert_eq!(
        serve.get_json("/api/changes/log/log")["commits"][0]["subject"],
        "initial"
    );
    assert_eq!(serve.get("/api/changes/extra/log/log").status, 404);
}

#[test]
fn summary_budget_counts_hc_calls() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SLEEP_ON", "ls");
    sb.set_env("FAKE_HC_SLEEP_MS", "2800");
    sb.set_env("FAKE_HC_GET_SLEEP_MS", "1500");
    let serve = Serve::start(&sb);
    let summary = serve.get_json("/api/changes");
    assert_eq!(summary["worktrees"][0]["state"], "budget");
}
