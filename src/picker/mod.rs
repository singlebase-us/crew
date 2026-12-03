//! 光敲 `crew` 打开的员工选择器（PLAN §4.34，用户 2026-12-03：「像 sshm 一样」快速选员工再启动）。
//!
//! 这里只有纯函数与状态机：列哪些员工、怎么排、过滤、按键之后的状态、画面的每一行。
//! 终端的 raw mode、备用屏和按键读取在 bin 的 `cli/picker.rs`（crossterm）；回车之后走的是
//! `crew run <员工>` 同一条路径，这里不拼参数。

pub mod recent;

use crate::infra::project::Project;
use crate::staff::profile::Profile;
use crate::view::table::width;

/// 列表里的一个员工。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub title: String,
    pub agent: String,
    /// 没写 model 时为空串（用 agent 自己的默认）。
    pub model: String,
    /// 在这里不能 `crew run` 的原因（置灰，回车只显示原因）；能用时为 `None`。
    pub refused: Option<String>,
    /// 最近启动过（`recent.json` 里有它）。
    pub recent: bool,
}

/// 选择器的列表：最近启动过的排前面（新的在前），其余按 `profiles` 的顺序（`crew staff` 的顺序，
/// 即员工目录名）。不在本项目可用范围的也列出来、置灰，规则同 `crew run`（[`Profile::available_in`]）。
pub fn entries(profiles: &[Profile], project: &Project, recent: &[recent::Run]) -> Vec<Entry> {
    let entry = |profile: &Profile| Entry {
        name: profile.name.clone(),
        title: profile.title.clone(),
        agent: profile.agent.name().to_owned(),
        model: profile.model.clone().unwrap_or_default(),
        refused: (!profile.available_in(project)).then(|| {
            format!(
                "{} is not available here: add this directory to projects in its profile.toml",
                profile.name
            )
        }),
        recent: recent.iter().any(|run| run.staff == profile.name),
    };
    let mut out: Vec<Entry> = recent
        .iter()
        .filter_map(|run| profiles.iter().find(|p| p.name == run.staff))
        .map(entry)
        .collect();
    out.extend(
        profiles
            .iter()
            .filter(|p| !recent.iter().any(|run| run.staff == p.name))
            .map(entry),
    );
    out
}

/// 过滤：按空白切成几个词，每个词都要是名字或头衔的子序列（不分大小写，`fdv` 命中 `fe-dev`）。
/// 不按匹配度重排，保持「最近用过的在前」。
pub fn matches(entry: &Entry, query: &str) -> bool {
    query
        .split_whitespace()
        .all(|word| subsequence(&entry.name, word) || subsequence(&entry.title, word))
}

fn subsequence(hay: &str, needle: &str) -> bool {
    let mut hay = hay.chars().flat_map(char::to_lowercase);
    needle
        .chars()
        .flat_map(char::to_lowercase)
        .all(|c| hay.any(|h| h == c))
}

/// 选择器收到的键（由 `cli/picker.rs` 从终端事件翻译过来）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Enter,
    Esc,
    Backspace,
    /// Ctrl+C：raw mode 下不再是信号，当作退出。
    Interrupt,
    Char(char),
}

/// 浏览时 `j` `k` `q` 是命令（照 sshm），别的字直接开始过滤；搜索时每个字都进过滤框。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Browse,
    Search,
}

/// 一个键之后要做的事。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Stay,
    Quit,
    /// 恢复终端，然后 `crew run <name>`。
    Run(String),
}

/// 选择器的状态。
#[derive(Debug, Clone)]
pub struct Picker {
    entries: Vec<Entry>,
    query: String,
    mode: Mode,
    /// 过滤后留下的条目（`entries` 的下标）。
    shown: Vec<usize>,
    /// 光标在 `shown` 里的位置。
    cursor: usize,
    /// 列表第一行显示的是 `shown` 的第几项。
    top: usize,
    /// 状态行的一次性提示（回车选中不可用的员工时的原因）；下一个键清掉。
    notice: Option<String>,
}

impl Picker {
    pub fn new(entries: Vec<Entry>) -> Self {
        let shown = (0..entries.len()).collect();
        Picker {
            entries,
            query: String::new(),
            mode: Mode::Browse,
            shown,
            cursor: 0,
            top: 0,
            notice: None,
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// 光标所在的员工；过滤后一个都没有时为 `None`。
    pub fn selected(&self) -> Option<&Entry> {
        self.shown.get(self.cursor).map(|&i| &self.entries[i])
    }

    /// 处理一个键。`rows` 是列表能显示几行（翻页和滚动用）。
    pub fn key(&mut self, key: Key, rows: usize) -> Step {
        self.notice = None;
        let rows = rows.max(1);
        match key {
            Key::Interrupt | Key::Esc => return Step::Quit,
            Key::Up => self.move_by(-1),
            Key::Down => self.move_by(1),
            Key::PageUp => self.move_by(-(rows as isize)),
            Key::PageDown => self.move_by(rows as isize),
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = self.shown.len().saturating_sub(1),
            Key::Enter => {
                if let Some(entry) = self.selected() {
                    match &entry.refused {
                        None => return Step::Run(entry.name.clone()),
                        Some(reason) => self.notice = Some(reason.clone()),
                    }
                }
            }
            Key::Backspace => {
                if self.mode == Mode::Search {
                    self.query.pop();
                    if self.query.is_empty() {
                        self.mode = Mode::Browse;
                    }
                    self.refilter();
                }
            }
            Key::Char(c) => match (self.mode, c) {
                (Mode::Browse, 'j') => self.move_by(1),
                (Mode::Browse, 'k') => self.move_by(-1),
                (Mode::Browse, 'q') => return Step::Quit,
                (Mode::Browse, '/') => self.mode = Mode::Search,
                (_, c) if c.is_control() => {}
                (_, c) => {
                    self.mode = Mode::Search;
                    self.query.push(c);
                    self.refilter();
                }
            },
        }
        self.keep_visible(rows);
        Step::Stay
    }

    /// 窗口尺寸变了之后调一次，让光标留在可见范围里。
    pub fn keep_visible(&mut self, rows: usize) {
        let rows = rows.max(1);
        if self.cursor < self.top {
            self.top = self.cursor;
        } else if self.cursor >= self.top + rows {
            self.top = self.cursor + 1 - rows;
        }
        let last_top = self.shown.len().saturating_sub(rows);
        self.top = self.top.min(last_top);
    }

    fn move_by(&mut self, delta: isize) {
        let last = self.shown.len().saturating_sub(1) as isize;
        self.cursor = (self.cursor as isize + delta).clamp(0, last.max(0)) as usize;
    }

    fn refilter(&mut self) {
        self.shown = (0..self.entries.len())
            .filter(|&i| matches(&self.entries[i], &self.query))
            .collect();
        self.cursor = 0;
        self.top = 0;
    }
}

/// 一行画面的样式；颜色与反显由 `cli/picker.rs` 决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Plain,
    Title,
    /// 提示文字（灰）。
    Faint,
    Selected,
    /// 不可用的员工（灰）。
    Dim,
    SelectedDim,
    /// 状态行里的原因。
    Warn,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub style: Style,
}

/// 一屏画面。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// 恰好 `height` 行，每行不超过 `width` 列。
    pub lines: Vec<Line>,
    /// 搜索时光标停在过滤框里（列, 行）；浏览时不显示光标。
    pub cursor: Option<(usize, usize)>,
}

/// 标题、过滤框、状态各占一行，其余是列表。
pub const CHROME_ROWS: usize = 3;

/// 列表能显示几行。
pub fn list_rows(height: usize) -> usize {
    height.saturating_sub(CHROME_ROWS).max(1)
}

/// 画一屏（`cols` 列 × `height` 行）：第 1 行标题（`place` 是当前目录），第 2 行过滤框，然后是列表，最后一行是状态或原因。
pub fn render(picker: &Picker, place: &str, cols: usize, height: usize) -> Screen {
    let rows = list_rows(height);
    let mut lines = Vec::with_capacity(height.max(CHROME_ROWS + 1));
    lines.push(line(&format!("crew run · {place}"), Style::Title, cols));
    let prompt = match (picker.mode, picker.query.is_empty()) {
        (Mode::Browse, true) => line(
            "  type to filter, / to search for j, k or q",
            Style::Faint,
            cols,
        ),
        _ => line(&format!("> {}", picker.query), Style::Plain, cols),
    };
    lines.push(prompt);

    let columns = column_widths(&picker.entries);
    if picker.shown.is_empty() {
        lines.push(line(
            &format!("  no staff matches \"{}\"", picker.query),
            Style::Faint,
            cols,
        ));
    }
    for (pos, &index) in picker.shown.iter().enumerate().skip(picker.top).take(rows) {
        let entry = &picker.entries[index];
        let selected = pos == picker.cursor;
        let mark = if selected { "> " } else { "  " };
        let mut text = format!("{mark}{}", row_text(entry, &columns));
        if entry.refused.is_some() {
            text.push_str("  (not available here)");
        }
        let style = match (selected, entry.refused.is_some()) {
            (true, false) => Style::Selected,
            (true, true) => Style::SelectedDim,
            (false, false) => Style::Plain,
            (false, true) => Style::Dim,
        };
        lines.push(line(&text, style, cols));
    }
    while lines.len() < height.saturating_sub(1) {
        lines.push(line("", Style::Plain, cols));
    }
    let status = match &picker.notice {
        Some(reason) => line(reason, Style::Warn, cols),
        None => {
            let count = format!("{}/{}", picker.shown.len(), picker.entries.len());
            let keys = match picker.mode {
                Mode::Browse => "↑↓ j k move · Enter run · type or / to filter · q Esc quit",
                Mode::Search => "↑↓ move · Enter run · Backspace edit · Esc quit",
            };
            line(&format!("{count}  {keys}"), Style::Faint, cols)
        }
    };
    lines.push(status);
    lines.truncate(height.max(1));
    let cursor = (picker.mode == Mode::Search)
        .then(|| ((2 + width(&picker.query)).min(cols.saturating_sub(1)), 1));
    Screen { lines, cursor }
}

/// 名字、头衔、agent 三列的宽度（按全部员工算，过滤时列不跳动）；模型是最后一列，不补空格。
fn column_widths(entries: &[Entry]) -> [usize; 3] {
    let mut out = [0; 3];
    for entry in entries {
        out[0] = out[0].max(width(&entry.name));
        out[1] = out[1].max(width(&entry.title));
        out[2] = out[2].max(width(&entry.agent));
    }
    out
}

fn row_text(entry: &Entry, columns: &[usize; 3]) -> String {
    let mut text = String::new();
    for (cell, w) in [&entry.name, &entry.title, &entry.agent]
        .into_iter()
        .zip(columns)
    {
        text.push_str(cell);
        text.push_str(&" ".repeat(w - width(cell) + 2));
    }
    text.push_str(&entry.model);
    text.trim_end().to_owned()
}

/// 截到 `max` 列：放不下时最后一列换成 `…`。
fn line(text: &str, style: Style, max: usize) -> Line {
    Line {
        text: fit(text, max),
        style,
    }
}

pub fn fit(text: &str, max: usize) -> String {
    if width(text) <= max {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = width(c.encode_utf8(&mut [0; 4]));
        if used + w + 1 > max {
            break;
        }
        out.push(c);
        used += w;
    }
    if max > 0 {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests;
