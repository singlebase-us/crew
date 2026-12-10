use super::*;
use std::ffi::OsString;
use std::path::Path;

fn assert_argv(sub: Sub, args: &[&str], suffix: &[&str]) {
    let expected = [
        "--no-pager",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.quotePath=false",
        "-c",
        "diff.noprefix=false",
        "-c",
        "diff.mnemonicPrefix=false",
        "-c",
        "diff.suppressBlankEmpty=false",
        "-C",
        "/tmp/work tree",
    ]
    .into_iter()
    .chain(suffix.iter().copied())
    .map(OsString::from)
    .collect::<Vec<_>>();
    assert_eq!(argv(Path::new("/tmp/work tree"), sub, args), expected);
}

#[test]
fn locate_argv_is_exact() {
    assert_argv(
        Sub::RevParse,
        LOCATE,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "--git-dir",
            "--show-toplevel",
        ],
    );
}
#[test]
fn status_argv_is_exact() {
    assert_argv(
        Sub::Status,
        STATUS,
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
            "--renames",
        ],
    );
}
#[test]
fn numstat_argv_is_exact() {
    assert_argv(
        Sub::Diff,
        &numstat_args(true),
        &[
            "diff",
            "--cached",
            "--numstat",
            "-z",
            "-M",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
        ],
    );
    assert_argv(
        Sub::Diff,
        &numstat_args(false),
        &[
            "diff",
            "--numstat",
            "-z",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
        ],
    );
}
#[test]
fn log_argv_is_exact() {
    assert_argv(
        Sub::Log,
        &log_args("--skip=7", "31"),
        &[
            "log",
            "--date-order",
            "--no-show-signature",
            "--diff-merges=first-parent",
            "--shortstat",
            "-z",
            "--format=%x1e%H%x00%P%x00%h%x00%an%x00%aI%x00%s",
            "--skip=7",
            "-n",
            "31",
            "HEAD",
        ],
    );
}
#[test]
fn verify_argv_is_exact() {
    assert_argv(
        Sub::RevParse,
        &verify_args("abc^{commit}"),
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            "abc^{commit}",
        ],
    );
}
#[test]
fn ancestor_argv_is_exact() {
    assert_argv(
        Sub::MergeBase,
        &ancestor_args("abc"),
        &["merge-base", "--is-ancestor", "abc", "HEAD"],
    );
}
#[test]
fn commit_info_argv_is_exact() {
    assert_argv(
        Sub::Log,
        &commit_info_args("abc"),
        &[
            "log",
            "--no-walk",
            "--no-show-signature",
            "--diff-merges=first-parent",
            "--shortstat",
            "-z",
            "--format=%x1e%H%x00%P%x00%h%x00%an%x00%aI%x00%s",
            "-n",
            "1",
            "abc",
        ],
    );
}
#[test]
fn commit_files_argv_is_exact() {
    assert_argv(
        Sub::Show,
        &commit_files_args("abc"),
        &[
            "show",
            "--format=",
            "--diff-merges=first-parent",
            "-M",
            "--raw",
            "--numstat",
            "-z",
            "--no-color",
            "abc",
        ],
    );
}
#[test]
fn diff_argv_is_exact() {
    let (sub, args) = patch_args("new file", Some("old file"), false, None);
    assert_argv(
        sub,
        &args,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "-U3",
            "--numstat",
            "--patch",
            "--",
            "new file",
        ],
    );
    let (sub, args) = patch_args("new file", Some("old file"), true, None);
    assert_argv(
        sub,
        &args,
        &[
            "diff",
            "--cached",
            "-M",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "-U3",
            "--numstat",
            "--patch",
            "--",
            "old file",
            "new file",
        ],
    );
    let (sub, args) = patch_args("new file", Some("old file"), false, Some("abc"));
    assert_argv(
        sub,
        &args,
        &[
            "show",
            "--format=",
            "--diff-merges=first-parent",
            "-M",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "-U3",
            "--numstat",
            "--patch",
            "abc",
            "--",
            "old file",
            "new file",
        ],
    );
}
#[test]
fn blob_size_argv_is_exact() {
    assert_argv(
        Sub::CatFile,
        &blob_size_args(":0:path"),
        &["cat-file", "-s", ":0:path"],
    );
}
#[test]
fn blob_argv_is_exact() {
    assert_argv(
        Sub::CatFile,
        &blob_args("HEAD:path"),
        &["cat-file", "blob", "HEAD:path"],
    );
}
#[test]
fn each_read_subcommand_has_exact_environment() {
    let temp = tempfile::tempdir().unwrap();
    let cmd = command(Path::new("git"), temp.path(), Sub::Status, &[]);
    let actual: std::collections::BTreeMap<_, _> = cmd
        .get_envs()
        .map(|(key, value)| (key.to_str().unwrap(), value.map(|v| v.to_str().unwrap())))
        .collect();
    let expected = [
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_CONFIG",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
        "GIT_OBJECT_DIRECTORY",
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_IMPLICIT_WORK_TREE",
        "GIT_GRAFT_FILE",
        "GIT_INDEX_FILE",
        "GIT_NO_REPLACE_OBJECTS",
        "GIT_REPLACE_REF_BASE",
        "GIT_PREFIX",
        "GIT_SHALLOW_FILE",
        "GIT_COMMON_DIR",
        "GIT_EXTERNAL_DIFF",
        "GIT_DIFF_OPTS",
        "GIT_PAGER",
    ]
    .into_iter()
    .map(|key| (key, None))
    .chain([
        ("GIT_OPTIONAL_LOCKS", Some("0")),
        ("GIT_LITERAL_PATHSPECS", Some("1")),
        ("GIT_NO_LAZY_FETCH", Some("1")),
        ("GIT_TERMINAL_PROMPT", Some("0")),
        ("LC_ALL", Some("C")),
    ])
    .collect();
    assert_eq!(actual, expected);
}
#[test]
fn only_read_subcommands_exist() {
    assert_eq!(
        Sub::ALL.iter().map(|sub| sub.name()).collect::<Vec<_>>(),
        [
            "rev-parse",
            "status",
            "diff",
            "show",
            "log",
            "merge-base",
            "cat-file"
        ]
    );
}
#[cfg(unix)]
#[test]
fn git_gives_up_after_the_deadline() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};
    let tmp = tempfile::tempdir().unwrap();
    let program = tmp.path().join("git");
    std::fs::write(&program, "#!/bin/sh\nexec sleep 10\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let started = Instant::now();
    let mut cmd = command(&program, tmp.path(), Sub::Status, STATUS);
    assert!(matches!(
        run_bounded(&mut cmd, Duration::from_millis(80), 1024, Duration::ZERO),
        Err(Failure::Deadline)
    ));
    assert!(started.elapsed() < Duration::from_secs(2));
}
