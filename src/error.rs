//! 库的统一错误类型。
//!
//! 调用方通常是 agent，所以每个错误都必须带“下一步怎么做”的 `hint`；
//! 构造函数把 hint 设为必填参数，类型上就不能漏。

use std::fmt;
use std::path::Path;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// 错误分类，决定 CLI 退出码（PLAN §3.1）以及以后 MCP 的错误映射。
///
/// 分类按“调用方该怎么反应”划分，而不是按出错的模块划分，
/// 这样后续模块直接复用现有分类，不需要再加变体。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// 数据或输入不合规：未知字段、名字非法、TOML 解析失败。改正后重试。
    Invalid,
    /// 引用的对象不存在：员工、记忆条目、skill、交接。
    NotFound,
    /// 按规则拒绝：凭据命中、员工在此目录不可用、超额、undo 前置条件不满足。
    Refused,
    /// 另一个 crew 进程持有员工锁，等待超时。稍后重试即可。
    Busy,
    /// 库层发现的用法错误（clap 之外的参数组合问题）。
    Usage,
    /// 外部命令失败或找不到：hc、git、agent 二进制。
    External,
    /// 读写 crew 自己的数据文件失败。
    Io,
    /// 编辑基于的版本已过期：文件或条目在读取之后被别处改过。重新读取后再决定是否覆盖。
    Conflict,
}

impl ErrorKind {
    /// 退出码：`1` 校验失败 / 拒绝；`2` 用法错误；`3` 外部命令失败。
    pub fn exit_code(self) -> u8 {
        match self {
            ErrorKind::Invalid
            | ErrorKind::NotFound
            | ErrorKind::Refused
            | ErrorKind::Busy
            | ErrorKind::Io
            | ErrorKind::Conflict => 1,
            ErrorKind::Usage => 2,
            ErrorKind::External => 3,
        }
    }
}

#[derive(Debug)]
pub struct Error {
    kind: ErrorKind,
    message: String,
    hint: String,
    source: Option<Box<dyn std::error::Error + Send + Sync + 'static>>,
}

impl Error {
    pub fn new(kind: ErrorKind, message: impl Into<String>, hint: impl Into<String>) -> Self {
        let hint = hint.into();
        debug_assert!(
            !hint.trim().is_empty(),
            "crew::Error hint must not be empty"
        );
        Error {
            kind,
            message: message.into(),
            hint,
            source: None,
        }
    }

    pub fn invalid(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(ErrorKind::Invalid, message, hint)
    }

    pub fn not_found(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, message, hint)
    }

    pub fn refused(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(ErrorKind::Refused, message, hint)
    }

    pub fn busy(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(ErrorKind::Busy, message, hint)
    }

    pub fn conflict(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(ErrorKind::Conflict, message, hint)
    }

    pub fn usage(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(ErrorKind::Usage, message, hint)
    }

    pub fn external(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(ErrorKind::External, message, hint)
    }

    /// 文件读写失败。消息里带上动作、路径和系统错误，原始 `io::Error` 保留为 source。
    /// `action` 写英文动词原形（`read`、`write`、`create`），拼成 `failed to <action> <path>: <err>`。
    pub fn io(action: &str, path: &Path, err: std::io::Error, hint: impl Into<String>) -> Self {
        let message = format!("failed to {action} {}: {err}", path.display());
        Self::new(ErrorKind::Io, message, hint).with_source(err)
    }

    /// TOML 解析失败。只报文件名、行号和原因，不用 toml 错误的 `Display`：
    /// 它会回显出错位置的源文本，而受管文件里可能有凭据。
    pub fn toml_parse(
        file: &str,
        text: &str,
        err: &toml::de::Error,
        hint: impl Into<String>,
    ) -> Self {
        let line = err.span().map(|span| {
            let end = span.start.min(text.len());
            text.as_bytes()[..end]
                .iter()
                .filter(|&&b| b == b'\n')
                .count()
                + 1
        });
        let at = line.map(|l| format!(" at line {l}")).unwrap_or_default();
        Self::invalid(
            format!("{file}: parse error{at}: {}", err.message().trim_end()),
            hint,
        )
    }

    pub fn with_source(mut self, source: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.source = Some(Box::new(source));
        self
    }

    /// 在消息前面补上下文（例如出错的文件），保留 kind、hint 和 source。
    pub fn context(mut self, context: impl fmt::Display) -> Self {
        self.message = format!("{context}: {}", self.message);
        self
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn hint(&self) -> &str {
        &self.hint
    }

    pub fn exit_code(&self) -> u8 {
        self.kind.exit_code()
    }

    /// CLI 写到 stderr 的完整文本（不含结尾换行）。
    pub fn render(&self) -> String {
        format!("crew: {}\nhint: {}", self.message, self.hint)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|e| e as &(dyn std::error::Error + 'static))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_follow_plan() {
        assert_eq!(ErrorKind::Invalid.exit_code(), 1);
        assert_eq!(ErrorKind::NotFound.exit_code(), 1);
        assert_eq!(ErrorKind::Refused.exit_code(), 1);
        assert_eq!(ErrorKind::Busy.exit_code(), 1);
        assert_eq!(ErrorKind::Io.exit_code(), 1);
        assert_eq!(ErrorKind::Conflict.exit_code(), 1);
        assert_eq!(ErrorKind::Usage.exit_code(), 2);
        assert_eq!(ErrorKind::External.exit_code(), 3);
    }

    #[test]
    fn render_has_problem_and_hint_lines() {
        let e = Error::refused(
            "staff fe-dev is not available",
            "run crew staff to list staff",
        )
        .context("/tmp/x");
        assert_eq!(
            e.render(),
            "crew: /tmp/x: staff fe-dev is not available\nhint: run crew staff to list staff"
        );
        assert_eq!(e.kind(), ErrorKind::Refused);
    }

    #[test]
    fn io_error_keeps_source() {
        use std::error::Error as _;
        let err = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let e = Error::io("write", Path::new("/a/b"), err, "check permissions");
        assert_eq!(e.kind(), ErrorKind::Io);
        assert!(e.message().starts_with("failed to write /a/b: "));
        assert!(e.source().is_some());
    }

    #[test]
    fn toml_parse_reports_line_without_echo() {
        let text = "a = 1\nb = sk-NOT-A-REAL-KEY\n";
        let err = toml::from_str::<toml::Table>(text).unwrap_err();
        let e = Error::toml_parse("x.toml", text, &err, "fix it and retry");
        assert_eq!(e.kind(), ErrorKind::Invalid);
        assert!(
            e.message().starts_with("x.toml: parse error at line 2: "),
            "{}",
            e.message()
        );
        assert!(!e.render().contains("NOT-A-REAL-KEY"), "{}", e.render());
    }
}
