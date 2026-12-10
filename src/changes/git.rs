//! 改动视图的 Git 命令及其读取上限（ADR 0011 §3.3）。

use super::Deadline;
use crate::infra::proc::{Failure, run_bounded};
use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Output};

macro_rules! subcommands {
    ($($variant:ident => $name:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub(super) enum Sub { $($variant),+ }
        impl Sub {
            #[cfg(test)]
            const ALL: &[Self] = &[$(Self::$variant),+];
            pub(super) fn name(self) -> &'static str {
                match self { $(Self::$variant => $name),+ }
            }
        }
    };
}

subcommands! {
    RevParse => "rev-parse", Status => "status", Diff => "diff", Show => "show",
    Log => "log", MergeBase => "merge-base", CatFile => "cat-file",
}

const UNSET: &[&str] = &[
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
];
const ENV: &[(&str, &str)] = &[
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GIT_LITERAL_PATHSPECS", "1"),
    ("GIT_NO_LAZY_FETCH", "1"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("LC_ALL", "C"),
];

fn argv(dir: &Path, sub: Sub, args: &[&str]) -> Vec<OsString> {
    let mut argv: Vec<_> = [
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
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    argv.push(dir.as_os_str().into());
    argv.push(sub.name().into());
    argv.extend(args.iter().map(OsString::from));
    argv
}

fn command(program: &Path, dir: &Path, sub: Sub, args: &[&str]) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(argv(dir, sub, args));
    for key in UNSET {
        cmd.env_remove(key);
    }
    cmd.envs(ENV.iter().copied());
    cmd
}

pub(super) fn run(
    dir: &Path,
    sub: Sub,
    args: &[&str],
    cap: u64,
    deadline: Deadline,
) -> Result<Output, Failure> {
    let mut cmd = command(Path::new("git"), dir, sub, args);
    run_bounded(
        &mut cmd,
        deadline.call_timeout().ok_or(Failure::Deadline)?,
        cap,
        std::time::Duration::ZERO,
    )
}

pub(super) const LOCATE: &[&str] = &[
    "--path-format=absolute",
    "--git-common-dir",
    "--git-dir",
    "--show-toplevel",
];
pub(super) const STATUS: &[&str] = &[
    "--porcelain=v2",
    "-z",
    "--branch",
    "--untracked-files=all",
    "--renames",
];
const LOG_FORMAT: &str = "--format=%x1e%H%x00%P%x00%h%x00%an%x00%aI%x00%s";
const DIFF_GUARDS: &[&str] = &["--no-color", "--no-ext-diff", "--no-textconv"];

pub(super) fn numstat_args(staged: bool) -> Vec<&'static str> {
    let mut args = if staged {
        vec!["--cached", "--numstat", "-z", "-M"]
    } else {
        vec!["--numstat", "-z"]
    };
    args.extend(DIFF_GUARDS);
    args
}
pub(super) fn log_args<'a>(skip: &'a str, count: &'a str) -> [&'a str; 10] {
    [
        "--date-order",
        "--no-show-signature",
        "--diff-merges=first-parent",
        "--shortstat",
        "-z",
        LOG_FORMAT,
        skip,
        "-n",
        count,
        "HEAD",
    ]
}
pub(super) fn verify_args(revision: &str) -> [&str; 4] {
    ["--verify", "--quiet", "--end-of-options", revision]
}
pub(super) fn ancestor_args(sha: &str) -> [&str; 3] {
    ["--is-ancestor", sha, "HEAD"]
}
pub(super) fn commit_info_args(sha: &str) -> [&str; 9] {
    [
        "--no-walk",
        "--no-show-signature",
        "--diff-merges=first-parent",
        "--shortstat",
        "-z",
        LOG_FORMAT,
        "-n",
        "1",
        sha,
    ]
}
pub(super) fn commit_files_args(sha: &str) -> [&str; 8] {
    [
        "--format=",
        "--diff-merges=first-parent",
        "-M",
        "--raw",
        "--numstat",
        "-z",
        "--no-color",
        sha,
    ]
}
pub(super) fn patch_args<'a>(
    path: &'a str,
    orig: Option<&'a str>,
    staged: bool,
    commit: Option<&'a str>,
) -> (Sub, Vec<&'a str>) {
    let (sub, mut args) = if commit.is_some() {
        (
            Sub::Show,
            vec!["--format=", "--diff-merges=first-parent", "-M"],
        )
    } else if staged {
        (Sub::Diff, vec!["--cached", "-M"])
    } else {
        (Sub::Diff, Vec::new())
    };
    args.extend(DIFF_GUARDS);
    args.extend(["-U3", "--numstat", "--patch"]);
    args.extend(commit);
    args.push("--");
    if staged || commit.is_some() {
        args.extend(orig);
    }
    args.push(path);
    (sub, args)
}
pub(super) fn blob_size_args(object: &str) -> [&str; 2] {
    ["-s", object]
}
pub(super) fn blob_args(object: &str) -> [&str; 2] {
    ["blob", object]
}

#[cfg(test)]
mod tests;
