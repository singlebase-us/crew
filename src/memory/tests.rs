use super::*;
use crate::memory::log::Actor;

fn date(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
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

const DESIGN_SAMPLE: &str = r#"
[[entry]]
id = "7f3a"
text = "本机 zsh 的 ls 被别名成不存在的 lsd，脚本里用 command ls。"
project = ""
source = "fe-dev, habimotion, 2026-11-20"
created = 2026-11-20
until = ""
pinned = false
"#;

#[test]
fn design_sample_with_empty_strings_parses() {
    let m = Memory::parse(DESIGN_SAMPLE).unwrap();
    assert_eq!(m.entries.len(), 1);
    let e = &m.entries[0];
    assert_eq!(e.id, "7f3a");
    assert_eq!(e.project, None);
    assert_eq!(e.until, None);
    assert_eq!(e.source.as_deref(), Some("fe-dev, habimotion, 2026-11-20"));
    assert_eq!(e.created, date("2026-11-20"));
    assert!(m.problems().is_empty());
}

#[test]
fn entry_without_title_parses_and_roundtrips() {
    let m = Memory::parse(DESIGN_SAMPLE).unwrap();
    assert_eq!(m.entries[0].title, None);
    let text = m.to_toml().unwrap();
    assert!(!text.contains("title"));
    assert_eq!(Memory::parse(&text).unwrap(), m);
}

#[test]
fn entry_with_title_parses_and_roundtrips() {
    let text = "[[entry]]\n\
         id = \"0a1b\"\n\
         title = \"写脚本\"\n\
         text = \"正文\"\n\
         created = 2026-11-20\n";
    let m = Memory::parse(text).unwrap();
    assert_eq!(m.entries[0].title.as_deref(), Some("写脚本"));
    assert_eq!(m.to_toml().unwrap(), text);

    let empty = "[[entry]]\nid = \"0a1b\"\ntitle = \"\"\ntext = \"正文\"\ncreated = 2026-11-20\n";
    assert_eq!(Memory::parse(empty).unwrap().entries[0].title, None);
}

#[test]
fn expired_entries_not_injected() {
    let mut m = Memory::default();
    let mut past = entry("0001", "过期");
    past.until = Some(date("2026-11-21"));
    let mut last_day = entry("0002", "今天最后一天");
    last_day.until = Some(date("2026-11-22"));
    m.entries = vec![past, last_day, entry("0003", "不过期")];
    let project = Project::new("/x", "/x");
    let ids: Vec<&str> = m
        .for_injection(date("2026-11-22"), &project)
        .iter()
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(ids, ["0002", "0003"]);
}

#[test]
fn project_filter_matches_worktrees() {
    let mut m = Memory::default();
    let mut main_repo = entry("0001", "写主仓库路径");
    main_repo.project = Some("/home/u/app".into());
    let mut wt_only = entry("0002", "只写这个 worktree");
    wt_only.project = Some("/home/u/app-wt/feat".into());
    let mut other = entry("0003", "其他项目");
    other.project = Some("/home/u/other".into());
    m.entries = vec![main_repo, wt_only, other, entry("0004", "所有项目")];

    let today = date("2026-11-22");
    let in_worktree = Project::new("/home/u/app-wt/feat/src", "/home/u/app");
    let ids: Vec<&str> = m
        .for_injection(today, &in_worktree)
        .iter()
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(ids, ["0001", "0002", "0004"]);

    let in_main = Project::new("/home/u/app", "/home/u/app");
    let ids: Vec<&str> = m
        .for_injection(today, &in_main)
        .iter()
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(ids, ["0001", "0004"]);
}

#[test]
fn unknown_field_fails() {
    let text = "[[entry]]\nid = \"0001\"\ntext = \"a\"\ncreated = 2026-11-20\ntopic = \"x\"\n";
    let err = Memory::parse(text).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Invalid);
    assert!(err.message().contains("topic"), "{}", err.message());
    assert!(!err.hint().is_empty());
    assert!(Memory::parse("[[entries]]\nid = \"0001\"\n").is_err());
}

#[test]
fn roundtrip_preserves_order() {
    let mut a = entry("ff01", "第一条");
    a.project = Some("/home/u/app".into());
    a.source = Some("fe-dev, app, 2026-11-20".into());
    a.until = Some(date("2026-12-31"));
    a.pinned = true;
    let m = Memory {
        entries: vec![a, entry("0002", "第二条"), entry("abcd", "第三条")],
    };
    let text = m.to_toml().unwrap();
    assert_eq!(
        text,
        "[[entry]]\n\
             id = \"ff01\"\n\
             text = \"第一条\"\n\
             project = \"/home/u/app\"\n\
             source = \"fe-dev, app, 2026-11-20\"\n\
             created = 2026-11-20\n\
             until = 2026-12-31\n\
             pinned = true\n\
             \n\
             [[entry]]\n\
             id = \"0002\"\n\
             text = \"第二条\"\n\
             created = 2026-11-20\n\
             \n\
             [[entry]]\n\
             id = \"abcd\"\n\
             text = \"第三条\"\n\
             created = 2026-11-20\n"
    );
    assert_eq!(Memory::parse(&text).unwrap(), m);
    assert_eq!(Memory::default().to_toml().unwrap(), "");
    assert_eq!(Memory::parse("").unwrap(), Memory::default());
}

#[test]
fn quota_counts_text_chars_not_bytes() {
    let m = Memory {
        entries: vec![entry("0001", "记忆"), entry("0002", "ab")],
    };
    assert_eq!("记忆".len(), 6);
    let q = m.quota();
    assert_eq!(
        q,
        Quota {
            entries: 2,
            chars: 4
        }
    );
    assert_eq!(q.chars_left(), TOTAL_MAX_CHARS - 4);
    assert_eq!(q.entries_left(), MAX_ENTRIES - 2);

    // 300 个汉字是 900 字节，仍在单条上限内；301 个就超。
    let ok = Memory {
        entries: vec![entry("0001", &"字".repeat(ENTRY_MAX_CHARS))],
    };
    assert!(ok.problems().is_empty());
    let long = Memory {
        entries: vec![entry("0001", &"字".repeat(ENTRY_MAX_CHARS + 1))],
    };
    let problems = long.problems();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].kind(), crate::ErrorKind::Refused);
}

#[test]
fn total_and_count_limits_reported() {
    let entries: Vec<Entry> = (0..=MAX_ENTRIES)
        .map(|i| {
            entry(
                &format!("{i:04x}"),
                &"字".repeat(TOTAL_MAX_CHARS / MAX_ENTRIES),
            )
        })
        .collect();
    let m = Memory { entries };
    let q = m.quota();
    assert!(q.over());
    let messages: Vec<String> = m
        .problems()
        .iter()
        .map(|e| e.message().to_owned())
        .collect();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(messages[0].contains("entries"));
    assert!(messages[1].contains("would total"));
}

#[test]
fn problems_collects_all() {
    let m = Memory {
        entries: vec![entry("0001", "a"), entry("0001", "b"), entry("XYZ", " ")],
    };
    let messages: Vec<String> = m
        .problems()
        .iter()
        .map(|e| e.message().to_owned())
        .collect();
    assert_eq!(messages.len(), 3, "{messages:?}");
    assert!(messages[0].contains("used twice"));
    assert!(messages[1].contains("not valid"));
    assert!(messages[2].contains("empty"));
}

#[test]
fn dates_must_be_toml_dates() {
    let base = "[[entry]]\nid = \"0001\"\ntext = \"a\"\n";
    assert!(Memory::parse(&format!("{base}created = \"2026-11-20\"\n")).is_err());
    assert!(Memory::parse(&format!("{base}created = 2026-11-20T10:00:00\n")).is_err());
    assert!(
        Memory::parse(&format!(
            "{base}created = 2026-11-20\nuntil = \"2026-12-01\"\n"
        ))
        .is_err()
    );
    assert!(Memory::parse(&format!("{base}created = 2026-02-30\n")).is_err());
    let m = Memory::parse(&format!("{base}created = 2026-11-20\nuntil = 2026-12-01\n")).unwrap();
    assert_eq!(m.entries[0].until, Some(date("2026-12-01")));
}

#[test]
fn parse_error_does_not_echo_text() {
    let text = "[[entry]]\nid = \"0001\"\ntext = sk-NOT-A-REAL-KEY\ncreated = 2026-11-20\n";
    let err = Memory::parse(text).unwrap_err();
    assert!(err.message().contains("at line 3"), "{}", err.message());
    assert!(!err.render().contains("NOT-A-REAL-KEY"), "{}", err.render());
}

#[test]
fn new_id_skips_existing() {
    let m = Memory {
        entries: vec![entry("00ab", "a")],
    };
    let mut seq = [0x00ab_u16, 0x00ab, 0x1f2e].into_iter();
    assert_eq!(m.new_id_with(|| seq.next().unwrap()), "1f2e");
    let id = m.new_id_with(random_u16s());
    assert!(is_valid_id(&id) && id != "00ab", "{id}");
}

#[test]
fn load_missing_file_is_empty() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(
        Memory::load(&tmp.path().join("memory.toml")).unwrap(),
        Memory::default()
    );
}

use crate::memory::log::tests::{Fixture, new_entry};
use crate::memory::log::undo;

fn write_memory(f: &Fixture, m: &Memory) {
    std::fs::write(f.paths().memory_toml(), m.to_toml().unwrap()).unwrap();
}

fn filled(n: usize, chars: usize) -> Memory {
    let created = NaiveDate::from_ymd_opt(2026, 11, 20).unwrap();
    Memory {
        entries: (0..n)
            .map(|i| Entry {
                id: format!("{i:04x}"),
                title: None,
                text: "字".repeat(chars),
                project: None,
                source: None,
                created,
                until: None,
                pinned: false,
            })
            .collect(),
    }
}

#[test]
fn over_quota_add_refused_with_hint() {
    let f = Fixture::new();
    let human = Actor::Human;

    // 条数满了。
    write_memory(&f, &filled(MAX_ENTRIES, 10));
    let before = f.bytes();
    let err = f.add(&human, "第 41 条").unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert!(err.hint().contains("retire"), "{}", err.hint());
    assert_eq!(f.bytes(), before);

    // 字数满了：39 条 × 150 字 = 5850，再加 151 字超过 6000。
    write_memory(&f, &filled(MAX_ENTRIES - 1, 150));
    let before = f.bytes();
    let err = f.add(&human, &"字".repeat(151)).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert!(err.hint().contains("retire"), "{}", err.hint());
    assert_eq!(f.bytes(), before);
    f.add(&human, &"字".repeat(150)).unwrap();

    // 单条超长。
    let err = f
        .add(&human, &"字".repeat(ENTRY_MAX_CHARS + 1))
        .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);

    // 已经超额（手工改过）时，retire 仍然可以执行。
    write_memory(&f, &filled(MAX_ENTRIES + 2, 200));
    retire(&f.home, &f.staff, &human, "0000").unwrap();
    assert_eq!(f.memory().entries.len(), MAX_ENTRIES + 1);
}

#[test]
fn pinned_refused_for_staff_allowed_for_human() {
    let f = Fixture::new();
    let human = Actor::Human;
    let me = Actor::Staff(f.staff.clone());

    let mut pinned = new_entry("只有人能改");
    pinned.pinned = true;
    let err = add(&f.home, &f.staff, &me, pinned.clone()).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert!(err.message().contains("pinned"), "{}", err.message());
    assert!(!err.hint().is_empty());

    let added = add(&f.home, &f.staff, &human, pinned).unwrap();
    let id = added.id.clone();
    let before = f.bytes();
    for err in [
        update(&f.home, &f.staff, &me, &id, "员工改").unwrap_err(),
        retire(&f.home, &f.staff, &me, &id).unwrap_err(),
        undo(&f.home, &f.staff, &me, None).unwrap_err(),
    ] {
        assert_eq!(err.kind(), crate::ErrorKind::Refused, "{}", err.message());
    }
    assert_eq!(f.bytes(), before);

    update(&f.home, &f.staff, &human, &id, "人改").unwrap();
    assert_eq!(f.memory().get(&id).unwrap().text, "人改");
    assert!(f.memory().get(&id).unwrap().pinned);
    retire(&f.home, &f.staff, &human, &id).unwrap();

    // 员工照常写自己的非 pinned 条目。
    let own = f.add(&me, "员工自己的").unwrap();
    update(&f.home, &f.staff, &me, &own.id, "员工改自己的").unwrap();
}

#[test]
fn credential_refused_nothing_written() {
    let f = Fixture::new();
    let human = Actor::Human;
    let kept = f.add(&human, "正常的一条").unwrap();
    let before = f.bytes();

    let err = f.add(&human, "key 是 sk-FAKE0000000000000000").unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert!(!err.render().contains("sk-FAKE"), "{}", err.render());
    assert_eq!(f.bytes(), before);

    let mut in_source = new_entry("正常内容");
    in_source.source = Some("api_key: FAKEFAKE8".to_owned());
    assert!(add(&f.home, &f.staff, &human, in_source).is_err());
    assert_eq!(f.bytes(), before);

    let err = update(&f.home, &f.staff, &human, &kept.id, "token = FAKEFAKEFAKE").unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert!(!err.render().contains("FAKEFAKEFAKE"), "{}", err.render());
    assert_eq!(f.bytes(), before);
}

#[test]
fn update_and_retire_unknown_id_not_found() {
    let f = Fixture::new();
    let err = update(&f.home, &f.staff, &Actor::Human, "ffff", "x").unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::NotFound);
    assert!(err.hint().contains("list --all"), "{}", err.hint());
    let err = retire(&f.home, &f.staff, &Actor::Human, "ffff").unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::NotFound);
    assert_eq!(f.bytes(), (Vec::new(), Vec::new()));
}

#[test]
fn add_rejects_relative_project_and_unchanged_update() {
    let f = Fixture::new();
    let mut rel = new_entry("x");
    rel.project = Some("app".to_owned());
    let err = add(&f.home, &f.staff, &Actor::Human, rel).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Invalid);

    let added = f.add(&Actor::Human, "同样的内容").unwrap();
    let err = update(&f.home, &f.staff, &Actor::Human, &added.id, " 同样的内容 ").unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Invalid);
    assert_eq!(f.log().records.len(), 1);
}

#[test]
fn stale_base_is_conflict_and_writes_nothing() {
    let f = Fixture::new();
    let added = f.add(&Actor::Human, "原文").unwrap();
    let before = f.bytes();
    let err = update_if(
        &f.home,
        &f.staff,
        &Actor::Human,
        &added.id,
        "新文",
        Some("旧的"),
    )
    .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Conflict);
    let err = retire_if(&f.home, &f.staff, &Actor::Human, &added.id, Some("旧的")).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Conflict);
    assert_eq!(f.bytes(), before);

    update_if(
        &f.home,
        &f.staff,
        &Actor::Human,
        &added.id,
        "新文",
        Some("原文"),
    )
    .unwrap();
    retire_if(&f.home, &f.staff, &Actor::Human, &added.id, Some("新文")).unwrap();
    assert!(f.memory().entries.is_empty());
}
