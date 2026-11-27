//! 记忆条目的相似度：TF-IDF 余弦，用来在写入时查重（MI2）和给 lint 的近重复提示判分。
//!
//! 分词按 PLAN §4.19：ASCII 按 `[A-Za-z0-9_]+` 切词并转小写；汉字按相邻两字切，
//! 单独的汉字自成一词。比较的文本是 `title` 与 `text` 拼起来（见 [`compare_text`]）。
//! 词权重是 `ln((N+1)/(df+1)) + 1`，N 是语料里的文档数、df 是含该词的文档数；
//! 语料由调用方给出，必须包含参与比较的文档，不在语料里的词权重按 0 计。
//!
//! 只用集合、不算词频：短记忆里重复一次同一个词不代表更像，
//! 阈值是按这个算法在真实记忆上回放定出来的（ADR 0001）。

use super::Entry;
use std::collections::{BTreeMap, BTreeSet};

/// 写入时拒绝并列出候选的相似度阈值。
pub const CANDIDATE_THRESHOLD: f64 = 0.15;
/// `crew lint` 报近重复提示的阈值；只提示、不拦截，所以比写入时宽松。
pub const LINT_THRESHOLD: f64 = 0.30;
/// 写入被拒时一轮最多列出的候选数。放行判定数的是全部候选，不是这一轮列出来的那些
/// （见 `memory::ops` 的 `uncovered_candidates`）。
pub const MAX_CANDIDATES: usize = 3;

/// 一条已有条目与新条目的相似度。
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: String,
    /// 候选条目的标题；旧条目没有标题时为 `None`。
    pub title: Option<String>,
    pub score: f64,
}

impl Candidate {
    /// 拒绝消息里的一行：`[id] 标题 (分数)`。
    pub fn line(&self) -> String {
        format!(
            "[{}] {} ({:.2})",
            self.id,
            self.title.as_deref().unwrap_or("(no title)"),
            self.score
        )
    }
}

/// 参与相似度比较的文本：`title`（去掉首尾空白）与 `text` 拼起来。
pub fn compare_text(entry: &Entry) -> String {
    match entry.title.as_deref().map(str::trim) {
        Some(title) if !title.is_empty() => format!("{title}\n{}", entry.text),
        _ => entry.text.clone(),
    }
}

/// 两段文本在给定语料下的余弦相似度，取值 `0.0..=1.0`。
///
/// `corpus` 必须包含 `a` 和 `b`（可以包含更多文档）；不在语料里的词不参与计算。
pub fn score(a: &str, b: &str, corpus: &[&str]) -> f64 {
    let weights = weights(corpus);
    cosine(&tokens(a), &tokens(b), &weights)
}

/// 一组文本里相似度不低于 `threshold` 的每一对（只报 `i < j`），按分数降序。
///
/// 语料就是 `texts` 本身；词权重只算一次，适合 lint 这种一次性比较整批条目的场景。
pub fn near_duplicates(texts: &[&str], threshold: f64) -> Vec<(usize, usize, f64)> {
    let weights = weights(texts);
    let tokenized: Vec<BTreeSet<String>> = texts.iter().map(|text| tokens(text)).collect();
    let mut pairs = Vec::new();
    for i in 0..tokenized.len() {
        for j in i + 1..tokenized.len() {
            let score = cosine(&tokenized[i], &tokenized[j], &weights);
            if score >= threshold {
                pairs.push((i, j, score));
            }
        }
    }
    pairs.sort_by(|a, b| b.2.total_cmp(&a.2));
    pairs
}

/// 找出与 `new` 相似度不低于 `threshold` 的已有条目，按分数降序，不截断。
///
/// 调用方要按这里的**全部**结果判「核对过了」（`not_same_as` 得覆盖全部才放行）；
/// 只想展示前几条时再自己截到 [`MAX_CANDIDATES`]，别在这里丢尾巴。
/// `entries` 应包含该员工的全部有效条目；与 `new` 同 id 的条目（更新自己时）跳过。
pub fn candidates(new: &Entry, entries: &[Entry], threshold: f64) -> Vec<Candidate> {
    let mut docs: Vec<String> = entries.iter().map(compare_text).collect();
    docs.push(compare_text(new));
    let refs: Vec<&str> = docs.iter().map(String::as_str).collect();
    let weights = weights(&refs);
    let new_tokens = tokens(refs[refs.len() - 1]);
    let mut found: Vec<Candidate> = Vec::new();
    for (entry, doc) in entries.iter().zip(&refs) {
        if entry.id == new.id {
            continue;
        }
        let score = cosine(&new_tokens, &tokens(doc), &weights);
        if score >= threshold {
            found.push(Candidate {
                id: entry.id.clone(),
                title: entry.title.clone(),
                score,
            });
        }
    }
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    found
}

fn tokens(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut ascii = String::new();
    let mut han: Vec<char> = Vec::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            push_han(&mut out, &mut han);
            ascii.push(c.to_ascii_lowercase());
        } else if is_han(c) {
            flush_ascii(&mut out, &mut ascii);
            han.push(c);
        } else {
            flush_ascii(&mut out, &mut ascii);
            push_han(&mut out, &mut han);
        }
    }
    flush_ascii(&mut out, &mut ascii);
    push_han(&mut out, &mut han);
    out
}

fn is_han(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c)
}

fn flush_ascii(out: &mut BTreeSet<String>, ascii: &mut String) {
    if !ascii.is_empty() {
        out.insert(std::mem::take(ascii));
    }
}

fn push_han(out: &mut BTreeSet<String>, han: &mut Vec<char>) {
    match han.len() {
        0 => {}
        1 => {
            out.insert(han[0].to_string());
        }
        _ => {
            for pair in han.windows(2) {
                out.insert(pair.iter().collect());
            }
        }
    }
    han.clear();
}

fn weights(corpus: &[&str]) -> BTreeMap<String, f64> {
    let n = corpus.len() as f64;
    let mut df: BTreeMap<String, usize> = BTreeMap::new();
    for doc in corpus {
        for token in tokens(doc) {
            *df.entry(token).or_insert(0) += 1;
        }
    }
    df.into_iter()
        .map(|(token, seen)| (token, ((n + 1.0) / (seen as f64 + 1.0)).ln() + 1.0))
        .collect()
}

fn weight(weights: &BTreeMap<String, f64>, token: &str) -> f64 {
    weights.get(token).copied().unwrap_or(0.0)
}

fn norm(tokens: &BTreeSet<String>, weights: &BTreeMap<String, f64>) -> f64 {
    tokens
        .iter()
        .map(|token| weight(weights, token).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn cosine(a: &BTreeSet<String>, b: &BTreeSet<String>, weights: &BTreeMap<String, f64>) -> f64 {
    let dot: f64 = a
        .iter()
        .filter(|token| b.contains(*token))
        .map(|token| weight(weights, token).powi(2))
        .sum();
    let (na, nb) = (norm(a, weights), norm(b, weights));
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb)
    }
}

#[cfg(test)]
mod tests;
