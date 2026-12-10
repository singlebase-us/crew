//! Changes JSON view types; field names form the serve contract.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct Summary {
    pub address: String,
    pub name: Option<String>,
    pub branch: Option<String>,
    pub cwd: String,
    pub kind: String,
    pub state: String,
    pub files: Option<usize>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SummaryList {
    pub worktrees: Vec<Summary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct File {
    pub path: String,
    pub orig_path: Option<String>,
    pub x: String,
    pub y: String,
    pub staged: bool,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    pub binary: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Detail {
    #[serde(flatten)]
    pub summary: Summary,
    pub project: String,
    pub worktree: String,
    pub detached: bool,
    pub head: Option<String>,
    pub file_list: Vec<File>,
    pub files_truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct Commit {
    pub sha: String,
    pub parents: Vec<String>,
    pub short: String,
    pub subject: String,
    pub author_name: String,
    pub author_time: String,
    pub files: u64,
    pub insertions: u64,
    pub deletions: u64,
}

#[derive(Debug, Serialize)]
pub struct Log {
    pub commits: Vec<Commit>,
    pub has_more: bool,
}

#[derive(Debug, Serialize)]
pub struct CommitFiles {
    pub sha: String,
    pub commit: Commit,
    pub files: Vec<File>,
    pub files_truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct Row {
    pub kind: char,
    pub text: String,
    pub old: Option<u64>,
    pub new: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct Hunk {
    pub old_start: u64,
    pub old_lines: u64,
    pub new_start: u64,
    pub new_lines: u64,
    pub section: Option<String>,
    pub rows: Vec<Row>,
}

#[derive(Debug, Default, Serialize)]
pub struct FileDiff {
    pub path: String,
    pub commit: Option<String>,
    pub binary: bool,
    pub too_large: bool,
    pub size: Option<u64>,
    pub truncated: bool,
    pub additions: u64,
    pub deletions: u64,
    pub hunks: Vec<Hunk>,
    pub unmerged: bool,
}

#[derive(Debug, Serialize)]
pub struct ImageBlob {
    pub path: String,
    pub side: &'static str,
    pub mime: &'static str,
    pub size: u64,
    pub too_large: bool,
    pub data: Option<String>,
}
