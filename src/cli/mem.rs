//! `crew mem <staff> …`：记忆的查看、检索、写入、撤销与日志。业务规则全部在库里
//! （`crew::memory`、`crew::memory::log`、`crew::memory::search`），这里只做参数 → 库调用 → 输出。

use chrono::NaiveDate;
use clap::{Args, Subcommand};
use crew::infra::home::{CrewHome, StaffName};
use crew::infra::project::Project;
use crew::manage;
use crew::memory::log::{Actor, Applied, Log};
use crew::memory::search::{self as memsearch, Hit, Status};
use crew::memory::similar::Candidate;
use crew::memory::{self, AddOutcome, Edit, Entry, Memory, NewEntry};
use crew::view::table::Table;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Args)]
pub struct MemArgs {
    /// Staff name
    staff: String,
    #[command(subcommand)]
    action: MemAction,
}

#[derive(Subcommand)]
enum MemAction {
    /// List memory entries injected in the current project (--all for every entry)
    List {
        /// Include expired entries and entries of other projects
        #[arg(long)]
        all: bool,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Search entry text; every word must appear (case-insensitive substring)
    Search {
        /// Words to look for; all of them must appear in the text
        #[arg(required = true, value_name = "WORD")]
        words: Vec<String>,
        /// Also search entries that were retired or undone, showing their status
        #[arg(long)]
        all: bool,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Show full entries by id, including fields that are not injected
    Show {
        /// Ids to show (1 to 10)
        #[arg(required = true, value_name = "ID")]
        ids: Vec<String>,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Add an entry; prints the op id
    Add {
        /// One line saying when this entry applies and what to do (required)
        #[arg(long, value_name = "TITLE")]
        title: String,
        text: String,
        /// Only inject under this project path (relative paths resolve against the cwd)
        #[arg(long)]
        project: Option<String>,
        /// Last day the entry is injected (YYYY-MM-DD)
        #[arg(long, value_parser = parse_date)]
        until: Option<NaiveDate>,
        /// Free text: who recorded it and when
        #[arg(long)]
        source: Option<String>,
        /// Only humans may change pinned entries
        #[arg(long)]
        pinned: bool,
        /// Ids of similar entries you checked and found to be a different thing; repeatable
        #[arg(long = "not-same-as", value_name = "ID")]
        not_same_as: Vec<String>,
    },
    /// Change text, title, project, or until of an entry; prints the op id
    Update {
        id: String,
        /// New text; omit to keep it
        text: Option<String>,
        /// New one-line title; a title cannot be cleared once set
        #[arg(long, value_name = "TITLE")]
        title: Option<String>,
        /// New project path; an empty string clears it
        #[arg(long)]
        project: Option<String>,
        /// Last day the entry is injected (YYYY-MM-DD); an empty string clears it
        #[arg(long)]
        until: Option<String>,
    },
    /// Retire (remove) an entry; prints the op id
    Retire { id: String },
    /// Undo an op (default: the latest op not yet undone); prints the op id
    Undo { op: Option<String> },
    /// Show the change log, oldest first
    Log {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
        /// Show only the latest N records (0 = all)
        #[arg(short = 'n', default_value_t = 20)]
        n: usize,
    },
}

pub fn run(args: MemArgs) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let staff = StaffName::parse(&args.staff)?;
    let paths = home.staff(&staff);
    if !paths.dir().is_dir() {
        return Err(crew::Error::not_found(
            format!("staff {staff} does not exist ({})", paths.dir().display()),
            "run crew staff to list existing staff, or create one with crew hire first",
        ));
    }

    match args.action {
        MemAction::List { all, json } => {
            let project = current_project()?;
            let memory = Memory::load(&paths.memory_toml())?;
            list(&memory, &project, all, json)
        }
        MemAction::Search { words, all, json } => {
            if words.iter().any(|word| word.trim().is_empty()) {
                return Err(crew::Error::invalid(
                    "search word cannot be empty",
                    "pass at least one non-empty word, e.g. crew mem fe-dev search zsh alias",
                ));
            }
            let memory = Memory::load(&paths.memory_toml())?;
            let log = Log::load(&paths.memory_log())?;
            if all {
                for line in &log.bad_lines {
                    eprintln!(
                        "crew: {} line {line} cannot be parsed; skipped",
                        paths.memory_log().display()
                    );
                }
            }
            show_search(&memsearch::search(&memory, &log, &words, all), json)
        }
        MemAction::Log { json, n } => {
            let log = Log::load(&paths.memory_log())?;
            for line in &log.bad_lines {
                eprintln!(
                    "crew: {} line {line} cannot be parsed; skipped",
                    paths.memory_log().display()
                );
            }
            show_log(&log, n, json)
        }
        MemAction::Show { ids, json } => show(&home, &staff, &ids, json),
        MemAction::Add {
            title,
            text,
            project,
            until,
            source,
            pinned,
            not_same_as,
        } => {
            let project = project.map(|p| absolute_project(&p)).transpose()?;
            let today = memory::today();
            if until.is_some_and(|d| d < today) {
                eprintln!("crew: --until is before today, so this entry will not be injected");
            }
            let new = NewEntry {
                title,
                text,
                project: project.map(|p| p.to_string_lossy().into_owned()),
                source,
                created: today,
                until,
                pinned,
            };
            let who = actor(&home, "mem add")?;
            match manage::mem_add(&home, &staff, &who, new, &not_same_as)? {
                AddOutcome::Added(applied) => {
                    report(&applied, format!("added memory {}", applied.id));
                    Ok(())
                }
                AddOutcome::Similar(candidates) => Err(similar_error(&staff, &candidates)),
            }
        }
        MemAction::Update {
            id,
            text,
            title,
            project,
            until,
        } => {
            if text.is_none() && title.is_none() && project.is_none() && until.is_none() {
                return Err(crew::Error::usage(
                    "update needs at least one of text, --title, --project, or --until",
                    format!("run crew mem {staff} show {id} to see the current fields"),
                ));
            }
            let edit = Edit {
                text,
                title,
                project: match project {
                    Some(raw) if raw.trim().is_empty() => Some(String::new()),
                    Some(raw) => Some(absolute_project(&raw)?.to_string_lossy().into_owned()),
                    None => None,
                },
                until: match until {
                    Some(raw) if raw.trim().is_empty() => Some(None),
                    Some(raw) => Some(Some(until_value(&raw)?)),
                    None => None,
                },
                base: None,
            };
            let applied =
                manage::mem_update(&home, &staff, &actor(&home, "mem update")?, &id, edit)?;
            report(&applied, format!("updated memory {}", applied.id));
            Ok(())
        }
        MemAction::Retire { id } => {
            let applied =
                manage::mem_retire(&home, &staff, &actor(&home, "mem retire")?, &id, None)?;
            report(&applied, format!("retired memory {}", applied.id));
            Ok(())
        }
        MemAction::Undo { op } => {
            let applied =
                manage::mem_undo(&home, &staff, &actor(&home, "mem undo")?, op.as_deref())?;
            report(&applied, format!("undone; memory {} restored", applied.id));
            Ok(())
        }
    }
}

/// 写操作的身份：员工会话（`role = "staff"`）在这里被拒，改走 MCP（DESIGN 第 22 条）。
fn actor(home: &CrewHome, command: &str) -> crew::Result<Actor> {
    let (caller, clear) = super::session::identify(home)?;
    caller.check_write_in(command, clear.as_deref())?;
    Ok(caller.actor())
}

/// stdout 只输出 op id（结果）；说明（以及写完要核对的地方）写到 stderr。
fn report(applied: &Applied, message: String) {
    println!("{}", applied.op);
    eprintln!("crew: {message} (op {})", applied.op);
    if let Some(note) = &applied.note {
        eprintln!("crew: {note}");
    }
}

/// 与已有条目相似时退出 1：正文列出候选，hint 说明下一步。
fn similar_error(staff: &StaffName, candidates: &[Candidate]) -> crew::Error {
    let list = candidates
        .iter()
        .map(|c| format!("  {}", c.line()))
        .collect::<Vec<_>>()
        .join("\n");
    // 每个 id 各写一次 `--not-same-as`：clap 的 `Vec<String>` 每次只收一个值，
    // 写成 `--not-same-as a b` 照抄会 exit 2（unexpected argument）。
    let ids = candidates
        .iter()
        .map(|c| format!("--not-same-as {}", c.id))
        .collect::<Vec<_>>()
        .join(" ");
    crew::Error::refused(
        format!("memory not added: these entries look like the same thing\n{list}"),
        format!(
            "update one of them instead (crew mem {staff} update <id>); if it really is a different thing, add again with {ids}"
        ),
    )
}

/// `crew mem show <id>…`：只读，员工会话里也能用（MCP 出问题时的人工兜底）。
fn show(home: &CrewHome, staff: &StaffName, ids: &[String], json: bool) -> crew::Result<()> {
    if ids.is_empty() || ids.len() > 10 {
        return Err(crew::Error::usage(
            format!("show takes 1 to 10 ids, got {}", ids.len()),
            format!("run crew mem {staff} list --all to see the ids"),
        ));
    }
    let entries = memory::get(home, staff, ids)?;
    if json {
        let rows: Vec<Value> = entries.iter().map(crew::view::entry_json).collect();
        return super::print_json(&Value::Array(rows));
    }
    for (i, entry) in entries.iter().enumerate() {
        if i > 0 {
            println!();
        }
        let mut table = Table::new();
        table.push([
            entry.id.clone(),
            entry
                .title
                .clone()
                .unwrap_or_else(|| "(no title)".to_owned()),
        ]);
        print!("{}", table.render());
        println!("  text: {}", entry.text);
        if let Some(project) = &entry.project {
            println!("  project: {project}");
        }
        if let Some(source) = &entry.source {
            println!("  source: {source}");
        }
        println!("  created: {}", entry.created);
        if let Some(until) = entry.until {
            println!("  until: {until}");
        }
        if entry.pinned {
            println!("  pinned: true");
        }
    }
    Ok(())
}

/// `--until` 的字符串形式：空串表示清除，其余按日期解析（用法错误，退出码 2）。
fn until_value(raw: &str) -> crew::Result<NaiveDate> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| {
        crew::Error::usage(
            format!("--until {raw:?} is not a date in YYYY-MM-DD format"),
            "pass --until YYYY-MM-DD, or --until \"\" to remove the expiry date",
        )
    })
}

fn current_project() -> crew::Result<Project> {
    let project = Project::detect(&current_dir()?)?;
    if let Some(warning) = project.warning() {
        eprintln!("{warning}");
    }
    Ok(project)
}

fn current_dir() -> crew::Result<PathBuf> {
    std::env::current_dir().map_err(|e| {
        crew::Error::io(
            "read the current directory",
            Path::new("."),
            e,
            "change to a directory that exists and retry",
        )
    })
}

/// `--project`：`~/` 展开成用户 home，相对路径按当前目录转成绝对路径；存在的目录在
/// git 仓库里时取主仓库根（worktree 路径归一到主仓库根），否则和以前一样只做规范化。
/// 规则在 `infra::project::root_for_write`，和读取侧的项目根一致。
fn absolute_project(raw: &str) -> crew::Result<PathBuf> {
    let expanded = match std::env::home_dir() {
        Some(home) => crew::config::expand_home(raw, &home),
        None => PathBuf::from(raw),
    };
    crew::infra::project::root_for_write(&expanded)
}

fn parse_date(s: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|_| format!("{s:?} is not a date in YYYY-MM-DD format"))
}

fn list(memory: &Memory, project: &Project, all: bool, json: bool) -> crew::Result<()> {
    let today = memory::today();
    let injected: Vec<&str> = memory
        .for_injection(today, project)
        .iter()
        .map(|e| e.id.as_str())
        .collect();
    let shown: Vec<&Entry> = memory
        .entries
        .iter()
        .filter(|e| all || injected.contains(&e.id.as_str()))
        .collect();

    if json {
        return super::print_json(&crew::view::memory_json(memory, project, all));
    }
    let mut table = Table::new();
    for e in shown {
        let mut tags = Vec::new();
        if let Some(p) = &e.project {
            tags.push(format!("project {p}"));
        }
        if let Some(until) = e.until {
            tags.push(format!("until {until}"));
        }
        if e.pinned {
            tags.push("pinned".to_owned());
        }
        if all && !injected.contains(&e.id.as_str()) {
            tags.push("not injected here".to_owned());
        }
        let mut tail = e.text.clone();
        if !tags.is_empty() {
            tail.push_str(&format!("  ({})", tags.join(", ")));
        }
        table.push([e.id.clone(), e.title.clone().unwrap_or_default(), tail]);
    }
    print!("{}", table.render());
    Ok(())
}

fn show_search(hits: &[Hit], json: bool) -> crew::Result<()> {
    if json {
        return super::print_json(&crew::view::memory_search_json(hits));
    }
    let mut table = Table::new();
    for hit in hits {
        let mut tail = hit.entry.text.clone();
        if let Status::Active = hit.status {
            // 在用的条目不加标记。
        } else {
            tail.push_str(&format!("  ({})", hit.status.as_str()));
        }
        table.push([
            hit.entry.id.clone(),
            hit.entry.title.clone().unwrap_or_default(),
            tail,
        ]);
    }
    print!("{}", table.render());
    Ok(())
}

fn show_log(log: &Log, n: usize, json: bool) -> crew::Result<()> {
    if json {
        return super::print_json(&crew::view::memory_log_json(log, n)?);
    }
    let undone = log.undone();
    let skip = if n == 0 {
        0
    } else {
        log.records.len().saturating_sub(n)
    };
    let records = &log.records[skip..];
    let mut table = Table::new();
    for r in records {
        let action = serde_json::to_value(r.action).map_err(crew::view::json_error)?;
        let action = action.as_str().unwrap_or("?");
        let text = r
            .after
            .as_ref()
            .or(r.before.as_ref())
            .map(|e| e.text.as_str())
            .unwrap_or("");
        let mut tail = text.to_owned();
        if let Some(target) = &r.undo_of {
            tail.push_str(&format!("  (undo of {target})"));
        }
        if undone.contains(r.op.as_str()) {
            tail.push_str("  (undone)");
        }
        table.push([
            r.op.clone(),
            action.to_owned(),
            r.id.clone(),
            r.by.clone(),
            tail,
        ]);
    }
    print!("{}", table.render());
    Ok(())
}
