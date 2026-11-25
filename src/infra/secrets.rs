//! 凭据扫描：所有受管写入在落盘前都要过这一层（PLAN §3.2）。
//!
//! 模式沿用 teamup SPEC §4 的 7 条。命中时只报行号和模式名，绝不回显原文，
//! 因为错误信息会进入终端、日志，甚至被 agent 带进下一次模型调用。

use crate::error::{Error, Result};
use regex_lite::Regex;
use std::sync::OnceLock;

/// 7 条（模式名, 正则）。模式名是给人看的，不含命中原文。
pub const PATTERNS: [(&str, &str); 7] = [
    ("OpenAI key (sk-…)", r"sk-[A-Za-z0-9_-]{16,}"),
    ("GitHub token (gh?_…)", r"gh[pousr]_[A-Za-z0-9]{20,}"),
    ("AWS access key (AKIA…)", r"AKIA[0-9A-Z]{16}"),
    ("Slack token (xox?-…)", r"xox[abprs]-"),
    ("private key", r"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
    (
        "API key/token/secret/password assignment",
        r"(?i)(api[_-]?key|token|secret|password)\s*[:=]\s*\S{8,}",
    ),
    ("long hex digest", r"[0-9a-fA-F]{41,}"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// 1-based 行号。
    pub line: usize,
    pub pattern: &'static str,
}

impl Hit {
    /// 给人看的描述，只含行号和模式名；可以安全地写进错误信息。
    pub fn describe(&self) -> String {
        format!(
            "line {} looks like it contains a secret ({})",
            self.line, self.pattern
        )
    }
}

/// 逐行扫描，每行最多报一个模式（第一个命中的）。空文本返回空列表。
pub fn scan(text: &str) -> Vec<Hit> {
    let regexes = compiled();
    let mut hits = Vec::new();
    for (index, line) in text.lines().enumerate() {
        for ((label, _), regex) in PATTERNS.iter().zip(regexes) {
            if regex.is_match(line) {
                hits.push(Hit {
                    line: index + 1,
                    pattern: label,
                });
                break;
            }
        }
    }
    hits
}

/// 命中就返回 `Refused`，调用方据此拒绝写入；错误里不含命中原文。
pub fn check(text: &str, what: &str) -> Result<()> {
    match scan(text).first() {
        Some(hit) => Err(Error::refused(
            format!("{what} {}", hit.describe()),
            "remove the secret and write again; record only how to obtain a secret, never put it into crew data files",
        )),
        None => Ok(()),
    }
}

fn compiled() -> &'static [Regex] {
    static REGEXES: OnceLock<Vec<Regex>> = OnceLock::new();
    REGEXES.get_or_init(|| {
        PATTERNS
            .iter()
            .map(|(_, source)| {
                Regex::new(source)
                    .unwrap_or_else(|e| panic!("invalid built-in secret pattern: {source}: {e}"))
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // 全部是明显伪造的值；测试失败时也不应把样本原文带进输出。
    const SAMPLES: [(&str, &str); 7] = [
        ("OpenAI key (sk-…)", "sk-FAKE0000000000000000"),
        ("GitHub token (gh?_…)", "ghp_FAKE0000000000000000"),
        ("AWS access key (AKIA…)", "AKIAFAKE000000000000"),
        ("Slack token (xox?-…)", "xoxb-FAKE"),
        ("private key", "-----BEGIN FAKE PRIVATE KEY-----"),
        (
            "API key/token/secret/password assignment",
            "api_key: FAKEFAKE8",
        ),
        (
            "long hex digest",
            "0123456789abcdef0123456789abcdef012345678",
        ),
    ];

    #[test]
    fn each_pattern_hits() {
        for (label, sample) in SAMPLES {
            let hits = scan(sample);
            assert_eq!(hits.len(), 1, "wrong hit count for {label}");
            assert_eq!(hits[0].pattern, label);
            assert_eq!(hits[0].line, 1);
        }
    }

    #[test]
    fn git_sha_40_passes() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(sha.len(), 40);
        assert!(scan(sha).is_empty());
        assert!(scan(&format!("commit {sha}")).is_empty());
    }

    #[test]
    fn hit_reports_line_not_text() {
        let secret = "api_key: FAKE-SECRET-9";
        let text = format!("first line\n{secret}\nthird line\n");
        let hits = scan(&text);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 2);

        let rendered = hits[0].describe();
        assert!(rendered.contains("line 2"), "{rendered}");
        assert!(!rendered.contains("FAKE-SECRET-9"), "{rendered}");

        let err = check(&text, "test file").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(!err.render().contains("FAKE-SECRET-9"), "{}", err.render());
        assert!(err.render().contains("line 2"), "{}", err.render());
    }
}
