use super::*;
use crate::memory::log::{Action, Record};
use chrono::NaiveDate;

fn date(day: &str) -> NaiveDate {
    NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap()
}

fn entry(id: &str, text: &str) -> Entry {
    Entry {
        id: id.to_owned(),
        title: None,
        text: text.to_owned(),
        project: None,
        source: None,
        created: date("2026-11-20"),
        until: None,
        pinned: false,
    }
}

fn record(op: &str, action: Action, id: &str, before: Option<&str>, after: Option<&str>) -> Record {
    Record {
        op: op.to_owned(),
        ts: "2026-11-22T10:00:00+08:00".to_owned(),
        by: "fe-dev".to_owned(),
        action,
        id: id.to_owned(),
        before: before.map(|text| entry(id, text)),
        after: after.map(|text| entry(id, text)),
        undo_of: None,
    }
}

fn undo_record(
    op: &str,
    target: &str,
    id: &str,
    before: Option<&str>,
    after: Option<&str>,
) -> Record {
    let mut record = record(op, Action::Undo, id, before, after);
    record.undo_of = Some(target.to_owned());
    record
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| (*w).to_owned()).collect()
}

#[test]
fn words_are_and_case_insensitive() {
    let memory = Memory {
        entries: vec![
            entry("0001", "本机 zsh 的 ls 被别名成不存在的 lsd"),
            entry("0002", "Rust 用 cargo fmt 再提交"),
        ],
    };
    let log = Log::default();

    let hits = search(&memory, &log, &words(&["ZSH"]), false);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].entry.id, "0001");
    assert_eq!(hits[0].status, Status::Active);

    assert_eq!(
        search(&memory, &log, &words(&["zsh", "别名"]), false).len(),
        1
    );
    assert!(search(&memory, &log, &words(&["zsh", "cargo"]), false).is_empty());
}

#[test]
fn words_match_inside_words() {
    let memory = Memory {
        entries: vec![entry("0001", "commit message in Chinese")],
    };
    let hits = search(&memory, &Log::default(), &words(&["mess"]), false);
    assert_eq!(hits.len(), 1);
}

#[test]
fn no_words_returns_nothing() {
    let memory = Memory {
        entries: vec![entry("0001", "anything")],
    };
    assert!(search(&memory, &Log::default(), &[], true).is_empty());
}

#[test]
fn history_is_hidden_without_all() {
    let log = Log {
        records: vec![record(
            "op1",
            Action::Retire,
            "0001",
            Some("zsh alias"),
            None,
        )],
        bad_lines: Vec::new(),
    };
    let memory = Memory::default();

    assert!(search(&memory, &log, &words(&["zsh"]), false).is_empty());

    let hits = search(&memory, &log, &words(&["zsh"]), true);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].status, Status::Retired);
    assert_eq!(hits[0].entry.text, "zsh alias");
}

#[test]
fn undone_add_is_reported_as_undone() {
    let log = Log {
        records: vec![
            record("op1", Action::Add, "0001", None, Some("zsh alias")),
            undo_record("op2", "op1", "0001", Some("zsh alias"), None),
        ],
        bad_lines: Vec::new(),
    };
    let hits = search(&Memory::default(), &log, &words(&["zsh"]), true);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].status, Status::Undone);
    assert_eq!(hits[0].entry.text, "zsh alias");
}

#[test]
fn undo_of_retire_puts_the_entry_back_as_active() {
    let log = Log {
        records: vec![
            record("op1", Action::Retire, "0001", Some("zsh alias"), None),
            undo_record("op2", "op1", "0001", None, Some("zsh alias")),
        ],
        bad_lines: Vec::new(),
    };
    let memory = Memory {
        entries: vec![entry("0001", "zsh alias")],
    };

    let hits = search(&memory, &log, &words(&["zsh"]), true);
    assert_eq!(hits.len(), 1, "同一个 id 只报一次：{hits:?}");
    assert_eq!(hits[0].status, Status::Active);
}

#[test]
fn latest_change_wins_for_the_same_id() {
    let log = Log {
        records: vec![
            record("op1", Action::Add, "0001", None, Some("old text")),
            record("op2", Action::Retire, "0001", Some("new text"), None),
        ],
        bad_lines: Vec::new(),
    };
    let hits = search(&Memory::default(), &log, &words(&["text"]), true);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].status, Status::Retired);
    assert_eq!(hits[0].entry.text, "new text");
}

#[test]
fn entries_still_in_the_file_are_active_only() {
    let memory = Memory {
        entries: vec![entry("0001", "zsh alias")],
    };
    let log = Log {
        records: vec![record(
            "op1",
            Action::Retire,
            "0001",
            Some("zsh alias"),
            None,
        )],
        bad_lines: Vec::new(),
    };
    let hits = search(&memory, &log, &words(&["zsh"]), true);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].status, Status::Active);
}
