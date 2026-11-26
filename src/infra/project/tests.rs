use super::*;
use std::ffi::OsStr;

/// 隔离用户和系统的 git 配置，并且不让 git 越过临时目录向上找仓库。
///
/// 先清掉从测试进程继承的 `GIT_*`：`git rebase -x` 之类会导出 `GIT_DIR`，不清掉的话
/// 下面的 `git init` 会作用到调用方的真仓库。
fn isolate(cmd: &mut Command, tmp: &Path) {
    for (key, _) in std::env::vars_os() {
        if is_git_var(&key) {
            cmd.env_remove(&key);
        }
    }
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("HOME", tmp)
        .env("GIT_CEILING_DIRECTORIES", tmp.parent().unwrap_or(tmp))
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.invalid");
}

/// 环境变量名是否属于 git 的 `GIT_*` 家族。Windows 的环境变量名不区分大小写。
fn is_git_var(key: &OsStr) -> bool {
    let key = key.to_string_lossy();
    if cfg!(windows) {
        key.to_ascii_lowercase().starts_with("git_")
    } else {
        key.starts_with("GIT_")
    }
}

fn git(tmp: &Path, dir: &Path, args: &[&str]) {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(dir);
    isolate(&mut cmd, tmp);
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn detect(tmp: &Path, cwd: &Path) -> Project {
    Project::detect_with(cwd, |cmd| isolate(cmd, tmp)).unwrap()
}

#[test]
fn key_normalization() {
    // unix 规则：所有平台上都按参数测，原生 Windows 的规则见 windows_key_drive_unc_and_case。
    assert_eq!(
        key_on(Platform::Unix, Path::new("/home/p3g4s/habimotion")),
        "home-p3g4s-habimotion"
    );
    assert_eq!(key_on(Platform::Unix, Path::new("/a/b c/d")), "a-b_c-d");
    assert_eq!(key_on(Platform::Unix, Path::new("/a/B.c_d/é")), "a-B.c_d-_");
    assert_eq!(key_on(Platform::Unix, Path::new("/a/b-c")), "a-b_c");
    assert_eq!(key_on(Platform::Unix, Path::new("/")), "_");
    for p in ["/home/u/x", "/a/b c/d", "/", "/a/..b/~"] {
        assert!(
            crate::infra::home::is_valid_project_key(&key_on(Platform::Unix, Path::new(p))),
            "{p}"
        );
    }
}

#[test]
fn windows_key_drive_unc_and_case() {
    let key = |p: &str| key_on(Platform::Windows, Path::new(p));
    assert_eq!(key(r"C:\Users\u\my app"), "c-users-u-my_app");
    assert_eq!(key(r"c:\users\U\My App"), "c-users-u-my_app");
    assert_eq!(key("C:/Users/u/my app"), "c-users-u-my_app");
    assert_eq!(key(r"\\?\C:\Users\u\my app"), "c-users-u-my_app");
    assert_eq!(key(r"D:\"), "d");
    assert_eq!(key(r"D:\Users\u\my app"), "d-users-u-my_app");
    assert_eq!(key(r"\\srv\share\x"), "unc-srv-share-x");
    assert_eq!(key(r"\\?\UNC\srv\share\x"), "unc-srv-share-x");
    assert_eq!(key("//Srv/Share/x"), "unc-srv-share-x");
    for p in [r"C:\Users\u\é", r"D:\", r"\\srv\share", r"C:\a\..b\~"] {
        assert!(crate::infra::home::is_valid_project_key(&key(p)), "{p}");
    }
    // unix 规则不变。
    assert_eq!(key_on(Platform::Unix, Path::new("/home/U/x")), "home-U-x");
}

#[test]
fn windows_paths_match_ignoring_case_and_separator() {
    let m = |pat: &str, dir: &str| matches_on(Platform::Windows, pat, Path::new(dir));
    assert!(m(r"C:\Users\u\app", r"C:\Users\u\app"));
    assert!(m("c:/users/U/APP", r"C:\Users\u\app\src"));
    assert!(m(r"C:\Users\u\app", r"\\?\C:\Users\u\app"));
    assert!(m("C:/a/*", r"C:\a\x\y"));
    assert!(m(r"c:\a\*", r"C:\A\x"));
    assert!(!m("C:/a/*", r"C:\a"));
    assert!(!m(r"C:\a\b", r"C:\a\bc"));
    assert!(!m(r"C:\a", r"D:\a"));
    assert!(!m("/a", r"C:\a"));
    assert!(m(r"\\srv\share\x", r"\\?\UNC\SRV\share\x\y"));
    let same = |a: &str, b: &str| same_path_on(Platform::Windows, Path::new(a), Path::new(b));
    assert!(same(r"c:\users\U\App", r"C:\Users\u\app"));
    assert!(same(r"\\?\C:\a\", "C:/a"));
    assert!(!same(r"C:\a", r"C:\a\b"));
    // unix 仍区分大小写。
    assert!(!matches_on(Platform::Unix, "/A", Path::new("/a")));
    assert!(!same_path_on(
        Platform::Unix,
        Path::new("/A"),
        Path::new("/a")
    ));
}

#[test]
fn windows_root_strips_verbatim_prefix() {
    let root = |p: &str| root_on(Platform::Windows, Path::new(p));
    assert_eq!(
        root(r"\\?\C:\Users\u\app"),
        PathBuf::from(r"C:\Users\u\app")
    );
    assert_eq!(root("c:/Users/u/app"), PathBuf::from(r"C:\Users\u\app"));
    assert_eq!(
        root(r"\\?\UNC\srv\share\x"),
        PathBuf::from(r"\\srv\share\x")
    );
    assert_eq!(root(r"D:\"), PathBuf::from(r"D:\"));
    assert_eq!(
        root_on(Platform::Unix, Path::new("/home/u/app")),
        PathBuf::from("/home/u/app")
    );
}

#[test]
fn git_var_family_is_recognised() {
    assert!(is_git_var(OsStr::new("GIT_DIR")));
    assert!(is_git_var(OsStr::new("GIT_CONFIG_GLOBAL")));
    assert!(!is_git_var(OsStr::new("GIT")));
    assert!(!is_git_var(OsStr::new("PATH")));
    #[cfg(windows)]
    assert!(is_git_var(OsStr::new("git_dir")));
}

#[test]
fn worktree_shares_main_key() {
    let tmp = tempfile::tempdir().unwrap();
    let tmp = native_root(&tmp.path().canonicalize().unwrap());
    let repo = tmp.join("repo");
    std::fs::create_dir_all(repo.join("sub")).unwrap();
    git(&tmp, &repo, &["init", "-q", "-b", "main"]);
    git(
        &tmp,
        &repo,
        &["commit", "-q", "--allow-empty", "-m", "init"],
    );
    let wt = tmp.join("repo-wt/feat");
    git(
        &tmp,
        &repo,
        &["worktree", "add", "-q", "-b", "feat", wt.to_str().unwrap()],
    );

    let main = detect(&tmp, &repo.join("sub"));
    let side = detect(&tmp, &wt);
    assert!(main.in_git() && side.in_git());
    assert_eq!(main.root(), repo);
    assert_eq!(side.root(), repo);
    assert_eq!(main.key(), side.key());
    assert_eq!(main.key(), project_key(&repo));
    assert_eq!(side.cwd(), wt);
    assert!(main.warning().is_none());
}

#[test]
fn write_root_is_main_root_only_inside_a_repo() {
    let tmp = tempfile::tempdir().unwrap();
    let tmp = native_root(&tmp.path().canonicalize().unwrap());
    let plain = tmp.join("plain dir");
    std::fs::create_dir(&plain).unwrap();
    let repo = tmp.join("repo");
    std::fs::create_dir_all(repo.join("sub")).unwrap();
    git(&tmp, &repo, &["init", "-q", "-b", "main"]);
    git(
        &tmp,
        &repo,
        &["commit", "-q", "--allow-empty", "-m", "init"],
    );
    let wt = tmp.join("repo-wt/feat");
    git(
        &tmp,
        &repo,
        &["worktree", "add", "-q", "-b", "feat", wt.to_str().unwrap()],
    );
    std::fs::create_dir_all(wt.join("sub")).unwrap();

    // 仓库里的任何目录（主仓库、子目录、worktree）都归一到主仓库根。
    assert_eq!(root_for_write(&repo).unwrap(), repo);
    assert_eq!(root_for_write(&repo.join("sub")).unwrap(), repo);
    assert_eq!(root_for_write(&wt).unwrap(), repo);
    assert_eq!(root_for_write(&wt.join("sub")).unwrap(), repo);
    // 不是仓库的目录、不存在的目录保持原来的写法。
    assert_eq!(root_for_write(&plain).unwrap(), plain);
    let gone = tmp.join("gone");
    assert_eq!(root_for_write(&gone).unwrap(), gone);
}

#[test]
fn linked_worktree_finds_main_root() {
    let tmp = tempfile::tempdir().unwrap();
    let tmp = native_root(&tmp.path().canonicalize().unwrap());
    let plain = tmp.join("plain dir");
    std::fs::create_dir(&plain).unwrap();
    let repo = tmp.join("repo");
    std::fs::create_dir_all(repo.join("sub")).unwrap();
    git(&tmp, &repo, &["init", "-q", "-b", "main"]);
    git(
        &tmp,
        &repo,
        &["commit", "-q", "--allow-empty", "-m", "init"],
    );
    let wt = tmp.join("repo-wt/feat");
    git(
        &tmp,
        &repo,
        &["worktree", "add", "-q", "-b", "feat", wt.to_str().unwrap()],
    );

    assert_eq!(
        linked_worktree(&wt).unwrap(),
        Some((wt.clone(), repo.clone()))
    );
    // 主仓库本身、主仓库里的子目录都不是 worktree。
    assert_eq!(linked_worktree(&repo).unwrap(), None);
    assert_eq!(linked_worktree(&repo.join("sub")).unwrap(), None);
    assert_eq!(linked_worktree(&plain).unwrap(), None);
    assert_eq!(linked_worktree(&tmp.join("gone")).unwrap(), None);
}

#[test]
fn branches_lists_local_and_remote_names() {
    let tmp = tempfile::tempdir().unwrap();
    let tmp = native_root(&tmp.path().canonicalize().unwrap());
    let plain = tmp.join("plain");
    std::fs::create_dir(&plain).unwrap();
    let origin = tmp.join("origin");
    std::fs::create_dir(&origin).unwrap();
    git(&tmp, &origin, &["init", "-q", "-b", "main"]);
    git(
        &tmp,
        &origin,
        &["commit", "-q", "--allow-empty", "-m", "init"],
    );
    git(&tmp, &origin, &["branch", "only-remote"]);
    let repo = tmp.join("repo");
    git(
        &tmp,
        &tmp,
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            repo.to_str().unwrap(),
        ],
    );
    git(&tmp, &repo, &["branch", "feat/x"]);

    let names = branches_with(&repo, |cmd| isolate(cmd, &tmp))
        .unwrap()
        .unwrap();
    let mut names: Vec<_> = names.into_iter().collect();
    names.sort();
    assert_eq!(names, ["feat/x", "main", "only-remote"]);
    assert_eq!(
        branches_with(&plain, |cmd| isolate(cmd, &tmp)).unwrap(),
        None
    );
}

#[test]
fn non_git_dir_uses_cwd() {
    let tmp = tempfile::tempdir().unwrap();
    let tmp = native_root(&tmp.path().canonicalize().unwrap());
    let dir = tmp.join("plain dir");
    std::fs::create_dir(&dir).unwrap();
    let p = detect(&tmp, &dir);
    assert!(!p.in_git());
    assert_eq!(p.root(), dir);
    assert_eq!(p.cwd(), dir);
    assert_eq!(p.key(), project_key(&dir));
    let warning = p.warning().unwrap();
    assert!(warning.contains("is not in a git repository"), "{warning}");
}

#[test]
fn missing_dir_is_not_found() {
    let tmp = tempfile::tempdir().unwrap();
    let err = Project::detect(&tmp.path().join("nope")).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::NotFound);
}

#[test]
fn path_matches_prefix_and_wildcard() {
    assert!(path_matches("/a/b", Path::new("/a/b")));
    assert!(path_matches("/a/b", Path::new("/a/b/c")));
    assert!(!path_matches("/a/b", Path::new("/a/bc")));
    assert!(!path_matches("/a/b", Path::new("/a")));
    assert!(path_matches("/a/*/c", Path::new("/a/x/c/d")));
    assert!(!path_matches("/a/*/c", Path::new("/a/x")));
}

#[test]
fn matches_checks_cwd_and_root() {
    let p = Project::new("/home/u/app-wt/feat/src", "/home/u/app");
    assert!(p.matches("/home/u/app"));
    assert!(p.matches("/home/u/app-wt/feat"));
    assert!(p.matches("/home/u/app-wt/*"));
    assert!(!p.matches("/home/u/other"));
}
