//! 光敲 `crew` 时的员工选择器（PLAN §4.34）：只在交互终端里打开，回车后走 `crew run <员工>`
//! 同一条路径（[`super::run::launch`]）。
//!
//! 这里只做终端读写：raw mode、备用屏、按键翻译、把 `crew::picker::render` 算好的行画出来。
//! 列表、过滤、排序、可用性都在库里（`crew::picker`）。终端状态由 [`Terminal`] 守着：正常退出、
//! 出错返回和 panic 都会把 raw mode 与备用屏还原，不留残屏。

use std::io::{IsTerminal, Write};
use std::path::Path;

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::style::{Attribute, Color, Print, ResetColor, SetAttribute, SetForegroundColor};
use crossterm::{cursor, execute, queue, terminal};

use crew::infra::home::CrewHome;
use crew::infra::project::Project;
use crew::picker::{self, Key, Picker, Step, Style};
use crew::staff::profile::Profile;

/// 光敲 `crew`、而且 stdin 与 stdout 都是终端：打开选择器。被脚本或 agent 调用（不是终端）时
/// 照旧交给 clap，输出与以前一样。
pub fn wanted() -> bool {
    std::env::args_os().len() == 1
        && std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
}

pub fn run() -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let cwd = std::env::current_dir().map_err(|e| {
        crew::Error::io(
            "read the current directory",
            Path::new("."),
            e,
            "cd into an existing directory and retry",
        )
    })?;
    let project = Project::detect(&cwd)?;
    let profiles: Vec<Profile> = Profile::load_all(&home)?
        .into_iter()
        .filter_map(|(_, profile)| profile.ok())
        .collect();
    if profiles.is_empty() {
        return Err(crew::Error::not_found(
            format!("no staff in {}", home.root().display()),
            "hire one with crew hire <name> --agent <agent> --title <title>, then run crew again",
        ));
    }
    let entries = picker::entries(&profiles, &project, &picker::recent::load(&home));
    let place = place(&cwd);
    let chosen = {
        let mut term = Terminal::enter()?;
        choose(&mut term, Picker::new(entries), &place)?
        // `term` 在这里析构：先还原终端，再启动 agent。
    };
    match chosen {
        Some(staff) => super::run::launch(staff, Vec::new()),
        None => Ok(()),
    }
}

/// 标题里的当前目录：家目录下写成 `~/…`。
fn place(cwd: &Path) -> String {
    match std::env::home_dir() {
        Some(home) if cwd.starts_with(&home) => {
            let rest = cwd.strip_prefix(&home).unwrap_or(cwd);
            if rest.as_os_str().is_empty() {
                "~".to_owned()
            } else {
                format!("~/{}", rest.display())
            }
        }
        _ => cwd.display().to_string(),
    }
}

fn choose(term: &mut Terminal, mut picker: Picker, place: &str) -> crew::Result<Option<String>> {
    loop {
        let (cols, height) = term.size();
        picker.keep_visible(picker::list_rows(height));
        term.draw(&picker::render(&picker, place, cols, height))?;
        let Some(key) = read_key()? else { continue };
        match picker.key(key, picker::list_rows(height)) {
            Step::Stay => {}
            Step::Quit => return Ok(None),
            Step::Run(name) => return Ok(Some(name)),
        }
    }
}

/// 读到一个选择器认识的键；窗口尺寸变化等别的事件返回 `None`（调用方重画）。
fn read_key() -> crew::Result<Option<Key>> {
    let event = event::read().map_err(|e| io_error("read a key from the terminal", e))?;
    let Event::Key(KeyEvent {
        code,
        modifiers,
        kind,
        ..
    }) = event
    else {
        return Ok(None);
    };
    // Windows 控制台按下、松开各报一次；只认按下（和自动重复）。
    if kind == KeyEventKind::Release {
        return Ok(None);
    }
    let ctrl = modifiers.contains(KeyModifiers::CONTROL);
    Ok(match code {
        KeyCode::Char('c') if ctrl => Some(Key::Interrupt),
        KeyCode::Char('n') if ctrl => Some(Key::Down),
        KeyCode::Char('p') if ctrl => Some(Key::Up),
        KeyCode::Char(_) if ctrl || modifiers.contains(KeyModifiers::ALT) => None,
        KeyCode::Char(c) => Some(Key::Char(c)),
        KeyCode::Up => Some(Key::Up),
        KeyCode::Down => Some(Key::Down),
        KeyCode::PageUp => Some(Key::PageUp),
        KeyCode::PageDown => Some(Key::PageDown),
        KeyCode::Home => Some(Key::Home),
        KeyCode::End => Some(Key::End),
        KeyCode::Enter => Some(Key::Enter),
        KeyCode::Esc => Some(Key::Esc),
        KeyCode::Backspace => Some(Key::Backspace),
        _ => None,
    })
}

/// 选择器占着的终端：raw mode + 备用屏 + 隐藏光标。析构时还原；panic 时由 panic hook 还原。
struct Terminal {
    out: std::io::Stdout,
}

impl Terminal {
    fn enter() -> crew::Result<Terminal> {
        terminal::enable_raw_mode().map_err(|e| io_error("switch the terminal to raw mode", e))?;
        let mut out = std::io::stdout();
        if let Err(e) = execute!(out, terminal::EnterAlternateScreen, cursor::Hide) {
            restore();
            return Err(io_error("open the alternate screen", e));
        }
        // panic 时先还原终端再打印 panic 信息，否则信息落在备用屏里、终端停在 raw mode。
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore();
            previous(info);
        }));
        Ok(Terminal { out })
    }

    fn size(&self) -> (usize, usize) {
        terminal::size()
            .map(|(cols, rows)| (usize::from(cols), usize::from(rows)))
            .unwrap_or((80, 24))
    }

    fn draw(&mut self, screen: &picker::Screen) -> crew::Result<()> {
        let out = &mut self.out;
        let result = (|| -> std::io::Result<()> {
            queue!(out, cursor::Hide)?;
            for (row, line) in screen.lines.iter().enumerate() {
                queue!(
                    out,
                    cursor::MoveTo(0, row as u16),
                    terminal::Clear(terminal::ClearType::CurrentLine)
                )?;
                match line.style {
                    Style::Plain => {}
                    Style::Title => queue!(out, SetAttribute(Attribute::Bold))?,
                    Style::Faint | Style::Dim => queue!(out, SetForegroundColor(Color::DarkGrey))?,
                    Style::Selected => queue!(out, SetAttribute(Attribute::Reverse))?,
                    Style::SelectedDim => queue!(
                        out,
                        SetAttribute(Attribute::Reverse),
                        SetForegroundColor(Color::DarkGrey)
                    )?,
                    Style::Warn => queue!(out, SetForegroundColor(Color::Yellow))?,
                }
                queue!(
                    out,
                    Print(&line.text),
                    SetAttribute(Attribute::Reset),
                    ResetColor
                )?;
            }
            if let Some((col, row)) = screen.cursor {
                queue!(out, cursor::MoveTo(col as u16, row as u16), cursor::Show)?;
            }
            out.flush()
        })();
        result.map_err(|e| io_error("draw the staff picker", e))
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        restore();
        // 换回默认的 panic hook（`enter` 之前就是它）：之后的 panic 不再去动终端。
        let _ = std::panic::take_hook();
    }
}

/// 还原终端：离开备用屏、显示光标、关 raw mode。可以重复调用。
fn restore() {
    let _ = execute!(
        std::io::stdout(),
        terminal::LeaveAlternateScreen,
        cursor::Show
    );
    let _ = terminal::disable_raw_mode();
}

fn io_error(action: &str, e: std::io::Error) -> crew::Error {
    crew::Error::io(
        action,
        Path::new("<terminal>"),
        e,
        "run crew in an interactive terminal, or use crew run <staff> directly",
    )
}
