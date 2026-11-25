//! 会话文件增量读取：FileState/Check/Item/file_id/head_record

use super::activity::Limits;
use crate::agent::AgentKind;
use crate::agent::transcript::{Event, Line, Record};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

/// 文件身份：unix 是 `(dev, ino)`；其他平台用创建时间（变了就是被替换了）。
type FileId = (u64, u64);

#[cfg(unix)]
fn file_id(meta: &std::fs::Metadata) -> FileId {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

#[cfg(not(unix))]
fn file_id(meta: &std::fs::Metadata) -> FileId {
    let created = meta
        .created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .unwrap_or_default();
    (created.as_secs(), u64::from(created.subsec_nanos()))
}

/// 一个会话文件读到哪、读出了什么。
#[derive(Debug)]
pub(super) struct FileState {
    pub(super) path: PathBuf,
    pub(super) id: Option<FileId>,
    pub(super) offset: u64,
    /// 偏移落在一行中间，下次从下一个换行之后开始。
    pub(super) skip_to_newline: bool,
    /// 解析过的字节数（不含跳过的）。
    pub(super) read_bytes: u64,
    pub(super) skipped_bytes: u64,
    pub(super) model: Option<String>,
    pub(super) format: Option<String>,
    pub(super) known_format: Option<bool>,
    /// 最近一次读到了行的那次读取的格式检查。
    pub(super) check: Option<Check>,
    /// 发送 / 收到的次数与最近时间，按命令里的原文（目标或发送方）。
    pub(super) sends: HashMap<String, (u64, i64)>,
    pub(super) recvs: HashMap<String, (u64, i64)>,
    /// 最近活动，旧的在前；已折叠。
    pub(super) activity: VecDeque<Item>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Check {
    pub(super) rows: u64,
    pub(super) bad_rows: u64,
    pub(super) missing_rows: u64,
    pub(super) missing: Vec<&'static str>,
    pub(super) changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ItemKind {
    Tool { tool: String, hint: Option<String> },
    Send { to: String },
    Recv { from: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Item {
    pub(super) ts_ms: i64,
    pub(super) kind: ItemKind,
    pub(super) repeat: u64,
}

impl FileState {
    pub(super) fn new(path: PathBuf) -> Self {
        FileState {
            path,
            id: None,
            offset: 0,
            skip_to_newline: false,
            read_bytes: 0,
            skipped_bytes: 0,
            model: None,
            format: None,
            known_format: None,
            check: None,
            sends: HashMap::new(),
            recvs: HashMap::new(),
            activity: VecDeque::new(),
        }
    }

    pub(super) fn format_changed(&self) -> bool {
        self.check.as_ref().is_some_and(|c| c.changed)
    }

    /// 读新增的部分。`budget` 是这次请求还能读的字节数，读了多少就扣多少。
    pub(super) fn read(
        &mut self,
        agent: AgentKind,
        limits: &Limits,
        budget: &mut u64,
    ) -> std::io::Result<()> {
        let mut file = std::fs::File::open(&self.path)?;
        let meta = file.metadata()?;
        let len = meta.len();
        let id = file_id(&meta);
        if self.id.is_some() && (self.id != Some(id) || len < self.offset) {
            // 被替换或截断：当作新文件。
            *self = FileState::new(std::mem::take(&mut self.path));
        }
        if self.id.is_none() {
            self.id = Some(id);
            self.read_header(&mut file, agent, limits.head)?;
            self.jump_to(len.saturating_sub(limits.first_tail));
        } else if len - self.offset > limits.jump {
            self.jump_to(len - limits.jump);
        }
        let want = (len - self.offset).min(limits.per_file).min(*budget);
        if want == 0 {
            return Ok(());
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut buf = Vec::new();
        file.take(want).read_to_end(&mut buf)?;
        let n = buf.len() as u64;
        *budget = budget.saturating_sub(n);
        let mut start = 0;
        if self.skip_to_newline {
            let Some(i) = buf.iter().position(|b| *b == b'\n') else {
                self.offset += n;
                self.skipped_bytes += n;
                return Ok(());
            };
            start = i + 1;
            self.skip_to_newline = false;
            self.skipped_bytes += start as u64;
        }
        // 最后一行没有换行（agent 正在写）不消费。
        let Some(last) = buf[start..].iter().rposition(|b| *b == b'\n') else {
            if start == 0 && n >= limits.per_file {
                // 一行比每次的上限还长：放弃这一行，不然永远卡在这里。
                // start > 0 时剩下的是下一行的开头，下次从那里读。
                self.offset += n;
                self.skipped_bytes += n;
                self.skip_to_newline = true;
            } else {
                self.offset += start as u64;
            }
            return Ok(());
        };
        let end = start + last + 1;
        let mut check = Check::default();
        for raw in buf[start..end].split(|b| *b == b'\n') {
            let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
            if raw.is_empty() {
                continue;
            }
            check.rows += 1;
            let line = match std::str::from_utf8(raw) {
                Ok(line) => agent.transcript_line(line),
                Err(_) => Line::Bad(None),
            };
            match line {
                Line::Record(record) => self.apply(record, limits.per_node),
                Line::Skip => {}
                Line::Bad(missing) => {
                    check.bad_rows += 1;
                    if let Some(field) = missing {
                        check.missing_rows += 1;
                        if check.missing.len() < 5 && !check.missing.contains(&field) {
                            check.missing.push(field);
                        }
                    }
                }
            }
        }
        self.offset += end as u64;
        self.read_bytes += (end - start) as u64;
        if check.rows > 0 {
            check.changed = (check.bad_rows >= 10 && check.bad_rows * 5 >= check.rows)
                || (self.known_format == Some(false) && check.missing_rows > 0);
            self.check = Some(check);
        }
        Ok(())
    }

    fn jump_to(&mut self, offset: u64) {
        if offset > self.offset {
            self.skipped_bytes += offset - self.offset;
            self.offset = offset;
            self.skip_to_newline = true;
        }
    }

    /// 从文件头（最多 `head` 字节）取格式版本：尾部读取看不到第一行。
    fn read_header(
        &mut self,
        file: &mut std::fs::File,
        agent: AgentKind,
        head: u64,
    ) -> std::io::Result<()> {
        if let Some(record) = head_record(file, agent, head, |r| r.format.is_some())? {
            self.format = record.format;
            self.known_format = record.known_format;
        }
        Ok(())
    }

    fn apply(&mut self, record: Record, per_node: usize) {
        if let Some(model) = record.model {
            self.model = Some(model);
        }
        if let Some(format) = record.format {
            self.format = Some(format);
        }
        if let Some(known) = record.known_format {
            self.known_format = Some(known);
        }
        let Some(ts) = record.ts_ms else {
            return;
        };
        for event in record.events {
            let kind = match event {
                Event::Send { to } => {
                    bump(&mut self.sends, &to, ts);
                    ItemKind::Send { to }
                }
                Event::Recv { from } => {
                    bump(&mut self.recvs, &from, ts);
                    ItemKind::Recv { from }
                }
                Event::Tool { name, hint } => ItemKind::Tool { tool: name, hint },
            };
            match self.activity.back_mut() {
                Some(last) if last.kind == kind => {
                    last.repeat += 1;
                    last.ts_ms = last.ts_ms.max(ts);
                }
                _ => {
                    self.activity.push_back(Item {
                        ts_ms: ts,
                        kind,
                        repeat: 1,
                    });
                    while self.activity.len() > per_node {
                        self.activity.pop_front();
                    }
                }
            }
        }
    }
}

fn bump(map: &mut HashMap<String, (u64, i64)>, key: &str, ts: i64) {
    let entry = map.entry(key.to_owned()).or_insert((0, ts));
    entry.0 += 1;
    entry.1 = entry.1.max(ts);
}

/// 文件头（最多 `head` 字节）里第一条满足 `want` 的记录；只看完整的行。
pub(super) fn head_record(
    file: &mut std::fs::File,
    agent: AgentKind,
    head: u64,
    want: impl Fn(&Record) -> bool,
) -> std::io::Result<Option<Record>> {
    file.seek(SeekFrom::Start(0))?;
    let mut buf = Vec::new();
    file.take(head).read_to_end(&mut buf)?;
    let complete = buf.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    Ok(buf[..complete]
        .split(|b| *b == b'\n')
        .filter_map(|raw| std::str::from_utf8(raw).ok())
        .filter(|line| !line.trim().is_empty())
        .find_map(|line| match agent.transcript_line(line) {
            Line::Record(record) if want(&record) => Some(record),
            _ => None,
        }))
}
