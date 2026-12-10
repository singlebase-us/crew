//! 只读查看 crew 实例对应 worktree 的未提交改动与提交历史。

mod git;
mod image;
mod parse;
mod target;
pub(crate) mod view;
mod worktree_file;

use crate::error::{Error, Result};
use crate::hc::{self, TerminalInfo};
use crate::infra::proc::Failure;
use crate::infra::project::{self, Platform};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::{Duration, Instant};

pub(crate) const REQUEST_DEADLINE: Duration = Duration::from_secs(8);
pub(crate) const SUMMARY_BUDGET: Duration = Duration::from_secs(4);
pub(crate) const INSTANCE_BUDGET: Duration = Duration::from_secs(2);
pub(crate) const CHANGES_SLOTS: usize = 2;
const STATUS_CAP: u64 = 4 * 1024 * 1024;
const SMALL_CAP: u64 = 64 * 1024;
const REFRESH_HINT: &str = "refresh the list; the file may have been committed or reverted";
const FILE_CAP: u64 = 1024 * 1024;
const HISTORY_CAP_BASE: u64 = 64 * 1024;
const PATCH_CAP: u64 = 400 * 1024;
const IMAGE_CAP: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Deadline(Instant);

impl Deadline {
    pub(crate) fn after(duration: Duration) -> Self {
        Self(Instant::now() + duration)
    }
    pub(crate) fn remaining(self) -> Option<Duration> {
        self.0
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
    }
    pub(crate) fn call_timeout(self) -> Option<Duration> {
        self.remaining()
            .map(|left| left.min(Duration::from_secs(5)))
    }
}

fn timeout_error(what: &str, cwd: &Path) -> Error {
    request_timeout(REQUEST_DEADLINE, what, Some(cwd))
}

fn request_timeout(budget: Duration, what: &str, cwd: Option<&Path>) -> Error {
    let seconds = budget.as_secs();
    let location = cwd.map_or_else(String::new, |dir| format!(" in {}", dir.display()));
    Error::external(
        format!(
            "the changes request did not finish within {seconds} s (stopped at {what}){location}"
        ),
        "the worktree may be on a slow disk such as /mnt/c; retry, or keep worktrees on the Linux file system",
    )
}

pub(crate) type SummaryCosts = std::collections::HashMap<String, bool>;

pub(crate) fn summaries(costs: &mut SummaryCosts, deadline: Deadline) -> Result<view::SummaryList> {
    let deadline = Deadline(deadline.0.min(Instant::now() + SUMMARY_BUDGET));
    let value = list_instances(deadline, SUMMARY_BUDGET)?;
    let terminals = value
        .get("terminals")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            Error::external(
                "the hc ls --json output has no terminals array",
                "check that the hc version matches herdr-core",
            )
        })?;
    let mut listed: Vec<TerminalInfo> = terminals
        .iter()
        .filter_map(|value| serde_json::from_value(value.clone()).ok())
        .filter(|info: &TerminalInfo| !hc::is_remote_address(&info.address))
        .collect();
    sort_by_previous_cost(&mut listed, costs);
    let mut worktrees = Vec::new();
    let mut next_costs = SummaryCosts::new();
    for info in listed {
        let instance_deadline = Deadline(deadline.0.min(Instant::now() + INSTANCE_BUDGET));
        if let Some(timeout) = instance_deadline.call_timeout() {
            match hc::get_terminal_within(&info.address, timeout) {
                Ok(current) => {
                    let Some(target) =
                        target::eligible(&current).filter(|t| t.address == info.address)
                    else {
                        continue;
                    };
                    let located = locate(&target, instance_deadline, false);
                    next_costs.insert(info.address, located.state == "budget");
                    worktrees.push(summary_view(&target, &located));
                    continue;
                }
                Err(err) if !hc::is_deadline(&err) => continue,
                Err(_) => {}
            }
        }
        next_costs.insert(info.address.clone(), true);
        worktrees.push(view::Summary {
            address: info.address,
            name: info.name,
            cwd: info.cwd.unwrap_or_default(),
            branch: None,
            kind: "checkout".into(),
            state: "budget".into(),
            files: None,
            reason: Some(BUDGET_REASON.into()),
        });
    }
    *costs = next_costs;
    worktrees.sort_by(|a, b| a.address.cmp(&b.address));
    Ok(view::SummaryList { worktrees })
}

fn sort_by_previous_cost(listed: &mut [TerminalInfo], costs: &SummaryCosts) {
    listed.sort_by_key(|info| costs.get(&info.address).copied().unwrap_or(false));
}

fn git_failure(failure: Failure, sub: &str, cwd: &Path) -> Error {
    match failure {
        Failure::Deadline => timeout_error(&format!("git {sub}"), cwd),
        Failure::Spawn(err) if err.kind() == std::io::ErrorKind::NotFound => Error::external(
            "git is not installed or not on PATH for crew serve",
            "install git and make sure crew serve sees it on PATH",
        ),
        Failure::Spawn(err) | Failure::Wait(err) => Error::external(
            format!("cannot run git: {err}"),
            "install git and make sure crew serve sees it on PATH",
        ),
    }
}

fn git(dir: &Path, sub: git::Sub, args: &[&str], cap: u64, deadline: Deadline) -> Result<Output> {
    git::run(dir, sub, args, cap, deadline).map_err(|err| git_failure(err, sub.name(), dir))
}

const BUDGET_REASON: &str = "git took too long here this time; crew retries on the next refresh";

fn failure_state(failure: Failure, sub: &str, cwd: &Path) -> (&'static str, String) {
    let state = match &failure {
        Failure::Deadline => return ("budget", BUDGET_REASON.into()),
        Failure::Spawn(error) if error.kind() == std::io::ErrorKind::NotFound => "no_git",
        _ => "error",
    };
    (state, git_failure(failure, sub, cwd).message().into())
}

fn git_reason(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .next()
        .unwrap_or("git returned invalid or incomplete output")
        .chars()
        .take(200)
        .collect()
}

fn gone(cwd: &Path) -> bool {
    use std::io::Read;
    if matches!(cwd.try_exists(), Ok(false)) {
        return true;
    }
    let dotgit = cwd.join(".git");
    if !dotgit.is_file() {
        return false;
    }
    let mut pointer = String::new();
    if std::fs::File::open(&dotgit)
        .and_then(|file| file.take(8192).read_to_string(&mut pointer))
        .is_err()
    {
        return false;
    }
    let Some(dir) = pointer
        .trim_end_matches(['\r', '\n'])
        .strip_prefix("gitdir: ")
    else {
        return false;
    };
    matches!(cwd.join(dir).try_exists(), Ok(false))
}

struct Located {
    worktree: PathBuf,
    project: PathBuf,
    kind: &'static str,
    head: Option<String>,
    branch: Option<String>,
    detached: bool,
    state: &'static str,
    reason: Option<String>,
    files: Option<usize>,
    file_list: Vec<view::File>,
    raw_status: Vec<u8>,
    timeout_at: Option<git::Sub>,
}

fn locate(target: &target::Target, deadline: Deadline, with_file_list: bool) -> Located {
    let fallback = |state, reason: String| Located {
        worktree: target.cwd.clone(),
        project: target.cwd.clone(),
        kind: "checkout",
        head: None,
        branch: target.branch_label.clone(),
        detached: false,
        state,
        reason: Some(reason),
        files: None,
        file_list: vec![],
        raw_status: vec![],
        timeout_at: None,
    };
    let output = match git::run(
        &target.cwd,
        git::Sub::RevParse,
        git::LOCATE,
        SMALL_CAP,
        deadline,
    ) {
        Ok(output) => output,
        Err(failure) => {
            let (state, reason) = failure_state(failure, "rev-parse", &target.cwd);
            let mut located = fallback(state, reason);
            if state == "budget" {
                located.timeout_at = Some(git::Sub::RevParse);
            }
            return located;
        }
    };
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() && gone(&target.cwd) {
        let mut reason = format!("the worktree {} no longer exists", target.cwd.display());
        if let Some(branch) = &target.branch_label {
            reason.push_str(&format!(" (branch {branch})"));
        }
        return fallback("gone", reason);
    }
    let paths = parse::locate(&output.stdout);
    let Some(toplevel) = paths.as_ref().and_then(|p| p.toplevel.clone()) else {
        if stderr.contains("not a git repository")
            || stderr.contains("must be run in a work tree")
            || output.status.success()
        {
            return fallback(
                "not_git",
                format!("{} is not inside a git working tree", target.cwd.display()),
            );
        }
        return fallback("error", git_reason(&output));
    };
    if !output.status.success() || output.stdout.len() as u64 > SMALL_CAP {
        return fallback("error", git_reason(&output));
    }
    let Some(paths) = paths else {
        return fallback("error", git_reason(&output));
    };
    let common = paths.common_dir.unwrap_or_else(|| toplevel.clone());
    let project =
        project::main_root_of(&common, Some(&toplevel)).unwrap_or_else(|| toplevel.clone());
    let key = project::key_on(Platform::NATIVE, &project);
    if key != target.project_key {
        return Located {
            worktree: toplevel,
            project,
            kind: "checkout",
            head: None,
            branch: target.branch_label.clone(),
            detached: false,
            state: "other_project",
            reason: Some(format!(
                "this worktree belongs to project {key}, not {}",
                target.project_key
            )),
            files: None,
            file_list: vec![],
            raw_status: vec![],
            timeout_at: None,
        };
    }
    let kind = if common == paths.git_dir.unwrap_or_default() {
        "checkout"
    } else {
        "worktree"
    };
    let status = match git::run(
        &toplevel,
        git::Sub::Status,
        git::STATUS,
        STATUS_CAP,
        deadline,
    ) {
        Ok(output) if output.status.success() => output,
        Ok(output) => {
            return Located {
                worktree: toplevel,
                project,
                kind,
                ..fallback("error", git_reason(&output))
            };
        }
        Err(failure) => {
            let (state, reason) = failure_state(failure, "status", &toplevel);
            return Located {
                worktree: toplevel,
                project,
                kind,
                timeout_at: (state == "budget").then_some(git::Sub::Status),
                ..fallback(state, reason)
            };
        }
    };
    if status.stdout.len() as u64 > STATUS_CAP {
        return Located {
            worktree: toplevel,
            project,
            kind,
            head: None,
            branch: target.branch_label.clone(),
            detached: false,
            state: "overflow",
            reason: Some("too many changed paths to count (git status printed over 4 MiB)".into()),
            files: None,
            file_list: vec![],
            raw_status: vec![],
            timeout_at: None,
        };
    }
    let status_bytes = status.stdout;
    let Some(status) = parse::status(&status_bytes) else {
        return fallback(
            "error",
            "git status returned an invalid porcelain record".into(),
        );
    };
    let branch = status.branch.map(str::to_owned);
    let count = status.files.len();
    let state = if status.unborn { "unborn" } else { "ok" };
    if !with_file_list {
        return Located {
            worktree: toplevel,
            project,
            kind,
            head: status.head.map(str::to_owned),
            branch,
            detached: status.detached,
            state,
            reason: None,
            files: Some(count),
            file_list: vec![],
            raw_status: status_bytes,
            timeout_at: None,
        };
    }
    let diff_timeout = || Located {
        worktree: toplevel.clone(),
        timeout_at: Some(git::Sub::Diff),
        ..fallback("budget", BUDGET_REASON.into())
    };
    let staged_output = git::run(
        &toplevel,
        git::Sub::Diff,
        &git::numstat_args(true),
        STATUS_CAP,
        deadline,
    );
    if matches!(staged_output, Err(Failure::Deadline)) {
        return diff_timeout();
    }
    let unstaged_output = git::run(
        &toplevel,
        git::Sub::Diff,
        &git::numstat_args(false),
        STATUS_CAP,
        deadline,
    );
    if matches!(unstaged_output, Err(Failure::Deadline)) {
        return diff_timeout();
    }
    let additions = staged_output
        .as_ref()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| parse::numstat(&output.stdout));
    let unstaged = unstaged_output
        .as_ref()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| parse::numstat(&output.stdout));
    let rows = status
        .files
        .iter()
        .filter(|f| !matches!(f.x, b'.' | b'?'))
        .map(|f| (f, true))
        .chain(
            status
                .files
                .iter()
                .filter(|f| !matches!(f.y, b'.' | b'?'))
                .map(|f| (f, false)),
        )
        .chain(
            status
                .files
                .iter()
                .filter(|f| f.y == b'?')
                .map(|f| (f, false)),
        );
    let mut untracked_left = STATUS_CAP;
    let file_list = rows
        .take(201)
        .enumerate()
        .map(|(index, (changed, staged))| {
            let path = String::from_utf8_lossy(changed.path);
            let counts = if staged {
                additions.as_ref()
            } else {
                unstaged.as_ref()
            }
            .and_then(|map| map.get(changed.path))
            .copied();
            let mut file = view::File {
                path: path.to_string(),
                orig_path: changed
                    .orig
                    .map(|p| String::from_utf8_lossy(p).into_owned()),
                x: char::from(changed.x).to_string(),
                y: char::from(changed.y).to_string(),
                staged,
                additions: counts.and_then(|c| c.additions),
                deletions: counts.and_then(|c| c.deletions),
                binary: counts.is_some_and(|c| c.binary()),
            };
            if index < 200
                && changed.y == b'?'
                && path.as_bytes() == changed.path
                && untracked_left > 0
                && deadline.remaining().is_some()
            {
                let cap = FILE_CAP.min(untracked_left);
                if let Ok(worktree_file::Contents::Bytes(bytes)) =
                    worktree_file::read(&toplevel, &path, &target.address, &status, cap)
                {
                    untracked_left -= bytes.len() as u64;
                    file.binary = binary(&bytes);
                    if !file.binary {
                        file.additions =
                            Some(String::from_utf8_lossy(&bytes).lines().count() as u64);
                        file.deletions = Some(0);
                    }
                }
            }
            file
        })
        .collect();
    Located {
        worktree: toplevel,
        project,
        kind,
        head: status.head.map(str::to_owned),
        branch,
        detached: status.detached,
        state,
        reason: None,
        files: Some(count),
        file_list,
        raw_status: status_bytes,
        timeout_at: None,
    }
}

fn summary_view(target: &target::Target, located: &Located) -> view::Summary {
    view::Summary {
        address: target.address.clone(),
        name: target.name.clone(),
        branch: located.branch.clone(),
        cwd: target.cwd.to_string_lossy().into_owned(),
        kind: located.kind.into(),
        state: located.state.into(),
        files: located.files,
        reason: located.reason.clone(),
    }
}

fn list_instances(deadline: Deadline, budget: Duration) -> Result<Value> {
    let expired = || request_timeout(budget, "hc ls", None);
    let timeout = deadline.call_timeout().ok_or_else(expired)?;
    hc::list_crew_instances_within(timeout).map_err(|err| {
        if hc::is_deadline(&err) {
            expired()
        } else {
            err
        }
    })
}

fn resolve_target(address: &str, deadline: Deadline) -> Result<target::Target> {
    let list = list_instances(deadline, REQUEST_DEADLINE)?;
    let terminals = list
        .get("terminals")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            Error::external(
                "the hc ls --json output has no terminals array",
                "check that the hc version matches herdr-core",
            )
        })?;
    let info: TerminalInfo = terminals
        .iter()
        .find(|t| t.get("address").and_then(Value::as_str) == Some(address))
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| {
            Error::external(
                format!("cannot parse hc ls terminal: {e}"),
                "check that the hc version matches herdr-core",
            )
        })?
        .ok_or_else(|| {
            Error::not_found(
                format!("terminal {address} is not a live crew instance"),
                "changes are shown for crew instances listed in the sidebar; pick one there",
            )
        })?;
    let refused = || {
        Error::refused(
            format!("terminal {address} is not an eligible local crew instance"),
            "pick an active crew instance from the sidebar",
        )
    };
    if hc::is_remote_address(address) {
        return Err(refused());
    }
    let cwd = info.cwd.as_deref().map(Path::new).unwrap_or(Path::new("."));
    let timeout = deadline
        .call_timeout()
        .ok_or_else(|| timeout_error("hc get", cwd))?;
    let current = hc::get_terminal_within(address, timeout).map_err(|err| {
        if hc::is_deadline(&err) {
            timeout_error("hc get", cwd)
        } else {
            err
        }
    })?;
    target::eligible(&current)
        .filter(|target| target.address == address)
        .ok_or_else(refused)
}

pub(crate) fn detail(address: &str, deadline: Deadline) -> Result<view::Detail> {
    let target = resolve_target(address, deadline)?;
    let located = locate(&target, deadline, true);
    check_git_available(&located, deadline)?;
    let summary = summary_view(&target, &located);
    let mut file_list = located.file_list;
    let files_truncated = file_list.len() > 200;
    file_list.truncate(200);
    Ok(view::Detail {
        summary,
        project: located.project.to_string_lossy().into_owned(),
        worktree: located.worktree.to_string_lossy().into_owned(),
        detached: located.detached,
        head: located.head,
        file_list,
        files_truncated,
    })
}

fn check_git_available(located: &Located, deadline: Deadline) -> Result<()> {
    if located.state == "no_git" {
        return Err(Error::external(
            located.reason.as_deref().unwrap_or_default(),
            "install git and make sure crew serve sees it on PATH",
        ));
    }
    if let Some(sub) = located.timeout_at {
        return Err(timeout_error(
            &format!("git {}", sub.name()),
            &located.worktree,
        ));
    }
    if deadline.remaining().is_none() {
        return Err(timeout_error("git status", &located.worktree));
    }
    Ok(())
}

fn repository(address: &str, deadline: Deadline) -> Result<Located> {
    let target = resolve_target(address, deadline)?;
    let located = locate(&target, deadline, false);
    check_git_available(&located, deadline)?;
    if matches!(located.state, "ok" | "unborn") {
        Ok(located)
    } else {
        Err(Error::refused(
            located.reason.unwrap_or_default(),
            "pick another worktree or refresh the list",
        ))
    }
}

fn require_success(output: Output) -> Result<Output> {
    if output.status.success() {
        Ok(output)
    } else {
        Err(Error::external(
            git_reason(&output),
            "check the worktree and try again",
        ))
    }
}

pub(crate) fn log(
    address: &str,
    skip: usize,
    limit: usize,
    deadline: Deadline,
) -> Result<view::Log> {
    if skip > 1_000_000 || !(1..=1000).contains(&limit) {
        return Err(Error::invalid(
            "skip or limit is out of range",
            "use skip from 0 to 1000000 and limit from 1 to 1000",
        ));
    }
    let repo = repository(address, deadline)?;
    if repo.state == "unborn" {
        return Ok(view::Log {
            commits: vec![],
            has_more: false,
        });
    }
    let cap = HISTORY_CAP_BASE + limit as u64 * 1024;
    let output = require_success(git(
        &repo.worktree,
        git::Sub::Log,
        &git::log_args(&format!("--skip={skip}"), &(limit + 1).to_string()),
        cap,
        deadline,
    )?)?;
    let overflow = output.stdout.len() as u64 > cap;
    let bytes = if overflow {
        let end = output
            .stdout
            .iter()
            .rposition(|&byte| byte == 0x1e)
            .unwrap_or(0);
        &output.stdout[..end]
    } else {
        &output.stdout
    };
    let records = parse::log(bytes);
    let has_more = overflow || records.len() > limit;
    Ok(view::Log {
        commits: records.into_iter().take(limit).map(commit_view).collect(),
        has_more,
    })
}

fn commit_view(record: parse::CommitRecord) -> view::Commit {
    view::Commit {
        sha: record.sha,
        parents: record.parents,
        short: record.short,
        subject: record.subject,
        author_name: record.author,
        author_time: record.date,
        files: record.files,
        insertions: record.insertions,
        deletions: record.deletions,
    }
}

fn validate_sha(sha: &str) -> Result<()> {
    if matches!(sha.len(), 40 | 64)
        && sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(())
    } else {
        Err(Error::invalid(
            "invalid commit SHA",
            "use the complete lowercase SHA from the commit list",
        ))
    }
}

fn verify_commit(repo: &Located, sha: &str, deadline: Deadline) -> Result<()> {
    let output = git(
        &repo.worktree,
        git::Sub::RevParse,
        &git::verify_args(&format!("{sha}^{{commit}}")),
        1024,
        deadline,
    )?;
    if !output.status.success() || output.stdout.strip_suffix(b"\n") != Some(sha.as_bytes()) {
        return Err(Error::not_found(
            format!("commit {sha} is not in this repository"),
            "refresh the commit list",
        ));
    }
    if repo.state != "unborn" {
        let output = git(
            &repo.worktree,
            git::Sub::MergeBase,
            &git::ancestor_args(sha),
            1024,
            deadline,
        )?;
        if output.status.success() {
            return Ok(());
        }
        if output.status.code() != Some(1) {
            require_success(output)?;
        }
    }
    Err(Error::not_found(
        format!(
            "commit {sha} is not in the history of {}",
            repo.branch.as_deref().unwrap_or("HEAD")
        ),
        "refresh the commit list",
    ))
}

pub(crate) fn commit_files(
    address: &str,
    sha: &str,
    deadline: Deadline,
) -> Result<view::CommitFiles> {
    validate_sha(sha)?;
    let repo = repository(address, deadline)?;
    verify_commit(&repo, sha, deadline)?;
    let info = require_success(git(
        &repo.worktree,
        git::Sub::Log,
        &git::commit_info_args(sha),
        SMALL_CAP,
        deadline,
    )?)?;
    let commit = parse::log(&info.stdout)
        .into_iter()
        .next()
        .map(commit_view)
        .ok_or_else(|| {
            Error::external(
                "git returned no commit description",
                "refresh the commit list",
            )
        })?;
    let output = require_success(git(
        &repo.worktree,
        git::Sub::Show,
        &git::commit_files_args(sha),
        STATUS_CAP,
        deadline,
    )?)?;
    let mut files =
        parse::commit_files(&output.stdout[..output.stdout.len().min(STATUS_CAP as usize)]);
    let files_truncated = output.stdout.len() as u64 > STATUS_CAP || files.len() > 200;
    files.truncate(200);
    Ok(view::CommitFiles {
        sha: sha.into(),
        commit,
        files,
        files_truncated,
    })
}

pub(crate) struct FileQuery<'a> {
    pub path: &'a str,
    pub orig: Option<&'a str>,
    pub staged: bool,
    pub commit: Option<&'a str>,
}

impl FileQuery<'_> {
    fn validate(&self) -> Result<()> {
        worktree_file::validate(self.path)?;
        if let Some(orig) = self.orig {
            worktree_file::validate(orig)?;
        }
        if let Some(sha) = self.commit {
            if self.staged {
                return Err(Error::invalid(
                    "staged and commit cannot be used together",
                    "choose either a staged change or a commit",
                ));
            }
            validate_sha(sha)?;
        }
        Ok(())
    }

    fn changed<'a>(&self, repo: &'a Located, address: &str) -> Result<parse::Changed<'a>> {
        parse::status(&repo.raw_status)
            .and_then(|status| {
                status
                    .files
                    .into_iter()
                    .find(|file| file.path == self.path.as_bytes())
            })
            .ok_or_else(|| {
                Error::not_found(
                    format!(
                        "{} is not among the uncommitted changes of {address}",
                        self.path
                    ),
                    REFRESH_HINT,
                )
            })
    }
}

pub(crate) fn diff(
    address: &str,
    query: FileQuery<'_>,
    deadline: Deadline,
) -> Result<view::FileDiff> {
    query.validate()?;
    let repo = repository(address, deadline)?;
    let mut result = view::FileDiff {
        path: query.path.into(),
        commit: query.commit.map(str::to_owned),
        ..Default::default()
    };
    if let Some(sha) = query.commit {
        verify_commit(&repo, sha, deadline)?;
    } else {
        let changed = query.changed(&repo, address)?;
        if changed.unmerged {
            result.unmerged = true;
            return Ok(result);
        }
        if !query.staged {
            let status = parse::status(&repo.raw_status).unwrap_or_default();
            if changed.y == b'?' {
                let file =
                    worktree_file::read(&repo.worktree, query.path, address, &status, FILE_CAP)?;
                return Ok(untracked_diff(result, file));
            }
            // A deleted path has no parent left to resolve and Git only reads the index.
            if changed.y != b'D' {
                worktree_file::checked_path(&repo.worktree, query.path, address, &status)?;
            }
        }
    }
    let (sub, args) = git::patch_args(query.path, query.orig, query.staged, query.commit);
    let output = require_success(git(&repo.worktree, sub, &args, PATCH_CAP, deadline)?)?;
    let parsed = parse::diff(&output.stdout);
    result.binary = parsed.binary;
    result.truncated = parsed.truncated;
    result.unmerged = parsed.unmerged;
    if !parsed.binary {
        let (added, deleted) = parsed
            .numstat
            .unwrap_or((parsed.additions, parsed.deletions));
        result.additions = added;
        result.deletions = deleted;
        result.hunks = parsed.hunks;
    }
    Ok(result)
}

fn binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(8000)].contains(&0)
}

fn untracked_diff(mut result: view::FileDiff, file: worktree_file::Contents) -> view::FileDiff {
    let bytes = match file {
        worktree_file::Contents::Bytes(bytes) => bytes,
        worktree_file::Contents::TooLarge(size) => {
            result.too_large = true;
            result.size = Some(size);
            return result;
        }
    };
    result.binary = binary(&bytes);
    if result.binary {
        return result;
    }
    let text = String::from_utf8_lossy(&bytes);
    result.additions = text.lines().count() as u64;
    result.truncated = result.additions > 5000 || bytes.len() as u64 > PATCH_CAP;
    let text = if bytes.len() as u64 > PATCH_CAP {
        let end = bytes[..PATCH_CAP as usize]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |pos| pos + 1);
        String::from_utf8_lossy(&bytes[..end])
    } else {
        text
    };
    let rows = text
        .lines()
        .take(5000)
        .enumerate()
        .map(|(index, line)| {
            result.truncated |= line.chars().count() > 2000;
            view::Row {
                kind: '+',
                text: line.chars().take(2000).collect(),
                old: None,
                new: Some(index as u64 + 1),
            }
        })
        .collect::<Vec<_>>();
    if !rows.is_empty() {
        result.hunks.push(view::Hunk {
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: result.additions,
            section: None,
            rows,
        });
    }
    result
}

pub(crate) fn image(
    address: &str,
    query: FileQuery<'_>,
    side: &str,
    deadline: Deadline,
) -> Result<view::ImageBlob> {
    query.validate()?;
    let side = match side {
        "old" => "old",
        "new" => "new",
        _ => return Err(Error::invalid("invalid image side", "use old or new")),
    };
    let repo = repository(address, deadline)?;
    let path = if side == "old" && (query.staged || query.commit.is_some()) {
        query.orig.unwrap_or(query.path)
    } else {
        query.path
    };
    let file = if let Some(sha) = query.commit {
        verify_commit(&repo, sha, deadline)?;
        let object = if side == "old" {
            format!("{sha}^1:{path}")
        } else {
            format!("{sha}:{path}")
        };
        read_blob(&repo.worktree, &object, path, deadline)?
    } else if query.staged || side == "old" {
        let object = if query.staged && side == "old" {
            format!("HEAD:{path}")
        } else {
            format!(":0:{path}")
        };
        read_blob(&repo.worktree, &object, path, deadline)?
    } else {
        let status = parse::status(&repo.raw_status).unwrap_or_default();
        worktree_file::read(&repo.worktree, path, address, &status, IMAGE_CAP)?
    };
    match file {
        worktree_file::Contents::TooLarge(size) => Ok(view::ImageBlob {
            path: query.path.into(),
            side,
            mime: "application/octet-stream",
            size,
            too_large: true,
            data: None,
        }),
        worktree_file::Contents::Bytes(bytes) => {
            let kind = image::sniff(path, &bytes).ok_or_else(|| Error::refused(format!("{path} is not an image crew can preview"), "crew previews png, jpeg, gif, webp, bmp, ico, avif and svg; the text diff is still shown"))?;
            Ok(view::ImageBlob {
                path: query.path.into(),
                side,
                mime: kind.mime(),
                size: bytes.len() as u64,
                too_large: false,
                data: Some(crate::infra::base64::base64(&bytes)),
            })
        }
    }
}

fn read_blob(
    root: &Path,
    object: &str,
    path: &str,
    deadline: Deadline,
) -> Result<worktree_file::Contents> {
    let size = git(
        root,
        git::Sub::CatFile,
        &git::blob_size_args(object),
        1024,
        deadline,
    )?;
    let missing = || {
        Error::not_found(
            format!("there is no image at {path} on this side"),
            REFRESH_HINT,
        )
    };
    if !size.status.success() {
        return Err(missing());
    }
    let size = String::from_utf8_lossy(&size.stdout)
        .trim()
        .parse::<u64>()
        .map_err(|_| Error::external("git returned an invalid blob size", REFRESH_HINT))?;
    if size > IMAGE_CAP {
        return Ok(worktree_file::Contents::TooLarge(size));
    }
    let data = git(
        root,
        git::Sub::CatFile,
        &git::blob_args(object),
        IMAGE_CAP,
        deadline,
    )?;
    if !data.status.success() {
        return Err(missing());
    }
    if data.stdout.len() as u64 > IMAGE_CAP {
        return Ok(worktree_file::Contents::TooLarge(data.stdout.len() as u64));
    }
    Ok(worktree_file::Contents::Bytes(data.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadline_caps_each_call_and_exhausts_the_total_budget() {
        let deadline = Deadline::after(REQUEST_DEADLINE);
        assert_eq!(deadline.call_timeout(), Some(Duration::from_secs(5)));
        let deadline = Deadline::after(Duration::from_secs(2));
        let timeout = deadline.call_timeout().unwrap();
        assert!(timeout <= Duration::from_secs(2));
        assert_eq!(Deadline::after(Duration::ZERO).call_timeout(), None);
    }

    #[test]
    fn slow_instances_go_last_next_time() {
        let mut listed: Vec<TerminalInfo> = ["slow", "fast", "new", "skipped"]
            .map(|address| serde_json::from_value(serde_json::json!({"address": address})).unwrap())
            .into();
        let costs = SummaryCosts::from([
            ("slow".into(), true),
            ("fast".into(), false),
            ("skipped".into(), true),
        ]);
        sort_by_previous_cost(&mut listed, &costs);
        assert_eq!(
            listed
                .iter()
                .map(|info| info.address.as_str())
                .collect::<Vec<_>>(),
            ["fast", "new", "slow", "skipped"]
        );
    }
}
