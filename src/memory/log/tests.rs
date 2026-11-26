use super::*;
use crate::memory::{AddOutcome, Edit, NewEntry, add, retire, update, update_if};

pub(crate) struct Fixture {
    _tmp: tempfile::TempDir,
    pub home: CrewHome,
    pub staff: StaffName,
}

impl Fixture {
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let staff = StaffName::parse("fe-dev").unwrap();
        fsutil::create_dir_all(home.staff(&staff).dir()).unwrap();
        Fixture {
            _tmp: tmp,
            home,
            staff,
        }
    }

    pub fn paths(&self) -> StaffPaths {
        self.home.staff(&self.staff)
    }

    pub fn memory(&self) -> Memory {
        Memory::load(&self.paths().memory_toml()).unwrap()
    }

    pub fn log(&self) -> Log {
        Log::load(&self.paths().memory_log()).unwrap()
    }

    /// memory.toml 与 memory.log 的原始字节（不存在时为空）。
    pub fn bytes(&self) -> (Vec<u8>, Vec<u8>) {
        let read = |p: std::path::PathBuf| std::fs::read(p).unwrap_or_default();
        (
            read(self.paths().memory_toml()),
            read(self.paths().memory_log()),
        )
    }

    /// 测试里大多不关心相似度：把当前条目全部当作“已核对”，让 add 只受本次要测的规则约束。
    pub fn add(&self, actor: &Actor, text: &str) -> Result<Applied> {
        self.add_with_title(actor, "测试标题", text)
    }

    pub fn add_with_title(&self, actor: &Actor, title: &str, text: &str) -> Result<Applied> {
        let ids: Vec<String> = self.memory().entries.iter().map(|e| e.id.clone()).collect();
        let mut new = new_entry(text);
        new.title = title.to_owned();
        match add(&self.home, &self.staff, actor, new, &ids)? {
            AddOutcome::Added(applied) => Ok(applied),
            AddOutcome::Similar(_) => panic!("pre-approved ids cover every candidate"),
        }
    }
}

pub(crate) fn new_entry(text: &str) -> NewEntry {
    NewEntry {
        title: "测试标题".to_owned(),
        text: text.to_owned(),
        project: None,
        source: Some("fe-dev, app, 2026-11-22".to_owned()),
        created: NaiveDate::from_ymd_opt(2026, 11, 22).unwrap(),
        until: None,
        pinned: false,
    }
}

fn is_op_id(op: &str) -> bool {
    let b = op.as_bytes();
    op.len() == 20
        && b[8] == b'-'
        && b[15] == b'-'
        && b[..8].iter().chain(&b[9..15]).all(u8::is_ascii_digit)
        && is_valid_id(&op[16..])
}

#[test]
fn add_update_retire_logged_with_before_after() {
    let f = Fixture::new();
    let human = Actor::Human;
    let added = f.add(&human, "  用 command ls  ").unwrap();
    assert_eq!(added.action, Action::Add);
    let entry = added.entry.clone().unwrap();
    assert_eq!(entry.text, "用 command ls");
    assert!(is_valid_id(&entry.id));
    assert_eq!(f.memory().entries, std::slice::from_ref(&entry));

    let updated = update(
        &f.home,
        &f.staff,
        &human,
        &entry.id,
        "用 command ls，不要用 ls",
    )
    .unwrap();
    let retired = retire(&f.home, &f.staff, &human, &entry.id).unwrap();
    assert_eq!(retired.entry, None);
    assert!(f.memory().entries.is_empty());

    let log = f.log();
    assert!(log.bad_lines.is_empty());
    let actions: Vec<Action> = log.records.iter().map(|r| r.action).collect();
    assert_eq!(actions, [Action::Add, Action::Update, Action::Retire]);
    let ops: Vec<&str> = log.records.iter().map(|r| r.op.as_str()).collect();
    assert_eq!(
        ops,
        [added.op.as_str(), updated.op.as_str(), retired.op.as_str()]
    );
    assert!(ops.iter().all(|op| is_op_id(op)), "{ops:?}");

    let mut changed = entry.clone();
    changed.text = "用 command ls，不要用 ls".to_owned();
    let r = &log.records;
    assert_eq!(
        (r[0].before.as_ref(), r[0].after.as_ref()),
        (None, Some(&entry))
    );
    assert_eq!(
        (r[1].before.as_ref(), r[1].after.as_ref()),
        (Some(&entry), Some(&changed))
    );
    assert_eq!(
        (r[2].before.as_ref(), r[2].after.as_ref()),
        (Some(&changed), None)
    );
    assert!(
        r.iter()
            .all(|r| r.by == "human" && r.id == entry.id && r.undo_of.is_none())
    );
    assert!(
        chrono::DateTime::parse_from_rfc3339(&r[0].ts).is_ok(),
        "{}",
        r[0].ts
    );

    // 每行 JSON 的字段集合与 PLAN §3.2 一致，条目快照的日期是字符串。
    let raw = std::fs::read_to_string(f.paths().memory_log()).unwrap();
    let first: serde_json::Value = serde_json::from_str(raw.lines().next().unwrap()).unwrap();
    let mut keys: Vec<&str> = first
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "action", "after", "before", "by", "id", "op", "ts", "undo_of"
        ]
    );
    assert_eq!(first["action"], "add");
    assert_eq!(first["before"], serde_json::Value::Null);
    assert_eq!(first["after"]["created"], "2026-11-22");
    assert_eq!(first["after"]["until"], serde_json::Value::Null);
    assert_eq!(raw.lines().count(), 3);
}

#[test]
fn undo_restores_and_is_logged() {
    let f = Fixture::new();
    let human = Actor::Human;
    let added = f.add(&human, "原文").unwrap();
    let id = added.id.clone();
    let original = added.entry.clone().unwrap();
    let updated = update(&f.home, &f.staff, &human, &id, "改过").unwrap();

    let undone = undo(&f.home, &f.staff, &human, None).unwrap();
    assert_eq!(undone.action, Action::Undo);
    assert_eq!(f.memory().entries, std::slice::from_ref(&original));
    let last = f.log().records.last().unwrap().clone();
    assert_eq!(last.op, undone.op);
    assert_eq!(last.undo_of.as_deref(), Some(updated.op.as_str()));
    assert_eq!(last.before, updated.entry);
    assert_eq!(last.after.as_ref(), Some(&original));

    // 连续 undo 往回退：下一次撤销的是 add。
    undo(&f.home, &f.staff, &human, None).unwrap();
    assert!(f.memory().entries.is_empty());
    let err = undo(&f.home, &f.staff, &human, None).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::NotFound);
    assert!(err.hint().contains("crew mem fe-dev log"), "{}", err.hint());

    // retire 的 undo 把条目放回来。
    let again = f.add(&human, "再记一条").unwrap();
    retire(&f.home, &f.staff, &human, &again.id).unwrap();
    undo(&f.home, &f.staff, &human, None).unwrap();
    assert_eq!(f.memory().entries, [again.entry.unwrap()]);
    assert_eq!(f.log().records.len(), 7);
}

#[test]
fn undo_refused_when_entry_changed_since() {
    let f = Fixture::new();
    let human = Actor::Human;
    let id = f.add(&human, "v1").unwrap().id;
    let first = update(&f.home, &f.staff, &human, &id, "v2").unwrap();
    update(&f.home, &f.staff, &human, &id, "v3").unwrap();
    let before = f.bytes();

    let err = undo(&f.home, &f.staff, &human, Some(&first.op)).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert!(err.message().contains(&first.op), "{}", err.message());
    assert!(err.hint().contains("crew mem fe-dev log"), "{}", err.hint());
    assert_eq!(f.bytes(), before);

    let err = undo(&f.home, &f.staff, &human, Some("20990101-000000-0000")).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::NotFound);
    assert_eq!(f.bytes(), before);
}

#[test]
fn undo_of_undo_reapplies() {
    let f = Fixture::new();
    let human = Actor::Human;
    let id = f.add(&human, "原文").unwrap().id;
    let updated = update(&f.home, &f.staff, &human, &id, "改过").unwrap();
    let first_undo = undo(&f.home, &f.staff, &human, None).unwrap();
    assert_eq!(f.memory().get(&id).unwrap().text, "原文");

    let redo = undo(&f.home, &f.staff, &human, Some(&first_undo.op)).unwrap();
    assert_eq!(f.memory().get(&id).unwrap().text, "改过");
    let last = f.log().records.last().unwrap().clone();
    assert_eq!(last.undo_of.as_deref(), Some(first_undo.op.as_str()));
    assert_eq!(redo.entry, updated.entry);

    // 重做之后 update 不再算已撤销，默认 undo 又会撤销它。
    let log = f.log();
    assert_eq!(log.default_undo_target().unwrap().op, updated.op);
    undo(&f.home, &f.staff, &human, None).unwrap();
    assert_eq!(f.memory().get(&id).unwrap().text, "原文");
}

#[test]
fn logged_but_not_applied_is_refused() {
    // 模拟“追加日志后、写 memory.toml 前”崩溃：日志里有一条没生效的 update。
    let f = Fixture::new();
    let human = Actor::Human;
    let added = f.add(&human, "原文").unwrap();
    let mut ghost = f.log().records[0].clone();
    ghost.op = "20261122-000000-beef".to_owned();
    ghost.action = Action::Update;
    ghost.before = added.entry.clone();
    let mut after = added.entry.clone().unwrap();
    after.text = "没生效".to_owned();
    ghost.after = Some(after);
    fsutil::append_line(
        &f.paths().memory_log(),
        &serde_json::to_string(&ghost).unwrap(),
    )
    .unwrap();
    // 再加一行崩溃残行。
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(f.paths().memory_log())
        .unwrap();
    std::io::Write::write_all(&mut file, b"{\"op\":\"2026").unwrap();
    drop(file);

    let log = f.log();
    assert_eq!(log.records.len(), 2);
    assert_eq!(log.bad_lines, [3]);
    let err = undo(&f.home, &f.staff, &human, None).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert_eq!(f.memory().entries, [added.entry.clone().unwrap()]);

    // 残行不阻断后续写入；撤销更早的 add 仍然可以。
    f.add(&human, "新的一条").unwrap();
    undo(&f.home, &f.staff, &human, Some(&added.op)).unwrap();
    assert!(f.memory().get(&added.id).is_none());
}

#[test]
fn staff_cannot_write_other_staff() {
    let f = Fixture::new();
    let other = Actor::Staff(StaffName::parse("be-dev").unwrap());
    let err = f.add(&other, "越权").unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert!(err.message().contains("be-dev") && err.message().contains("fe-dev"));
    assert_eq!(f.bytes(), (Vec::new(), Vec::new()));

    let me = Actor::Staff(f.staff.clone());
    let applied = f.add(&me, "自己的").unwrap();
    assert_eq!(f.log().records[0].by, "fe-dev");
    assert!(applied.entry.is_some());
}

#[test]
fn missing_staff_is_not_found() {
    let f = Fixture::new();
    let ghost = StaffName::parse("ghost").unwrap();
    let err = add(&f.home, &ghost, &Actor::Human, new_entry("x"), &[]).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::NotFound);
    assert!(!f.home.staff(&ghost).dir().exists());
}

#[test]
fn new_ids_avoid_ids_seen_in_log() {
    let f = Fixture::new();
    let human = Actor::Human;
    let gone = f.add(&human, "要退役的").unwrap();
    retire(&f.home, &f.staff, &human, &gone.id).unwrap();
    let log = f.log();
    assert!(log.used_ids().contains(gone.id.as_str()));

    // 除一个之外的 id 都在日志里出现过，生成器只能给出剩下那个。
    let mut big = Log::default();
    let template = log.records[0].clone();
    for n in 0..=u16::MAX {
        if n != 0x1234 {
            let mut r = template.clone();
            r.id = format!("{n:04x}");
            big.records.push(r);
        }
    }
    assert_eq!(new_entry_id(&Memory::default(), &big), "1234");
}

#[test]
fn actor_from_crew_staff() {
    assert_eq!(Actor::from_value(None).unwrap(), Actor::Human);
    assert_eq!(Actor::from_value(Some("")).unwrap(), Actor::Human);
    assert_eq!(
        Actor::from_value(Some("fe-dev")).unwrap(),
        Actor::Staff(StaffName::parse("fe-dev").unwrap())
    );
    let err = Actor::from_value(Some("Bad Name")).unwrap_err();
    assert!(err.hint().contains("CREW_STAFF"));
    assert_eq!(Actor::Human.label(), "human");
}

#[test]
fn old_record_without_title_still_undoes() {
    // MI0 之前写的日志行没有 title 字段：照常解析，undo 把 text 换回 before。
    let f = Fixture::new();
    let mut memory = Memory::default();
    memory.entries.push(Entry {
        id: "0a1b".to_owned(),
        title: None,
        text: "改过".to_owned(),
        project: None,
        source: None,
        created: NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(),
        until: None,
        pinned: false,
    });
    fsutil::write_atomic(
        &f.paths().memory_toml(),
        memory.to_toml().unwrap().as_bytes(),
    )
    .unwrap();
    let line = r#"{"op":"20261120-120000-0a1b","ts":"2026-11-20T12:00:00+08:00","by":"human","action":"update","id":"0a1b","before":{"id":"0a1b","text":"原文","project":null,"source":null,"created":"2026-11-20","until":null,"pinned":false},"after":{"id":"0a1b","text":"改过","project":null,"source":null,"created":"2026-11-20","until":null,"pinned":false},"undo_of":null}"#;
    fsutil::append_line(&f.paths().memory_log(), line).unwrap();

    undo(&f.home, &f.staff, &Actor::Human, None).unwrap();
    assert_eq!(f.memory().entries[0].text, "原文");
    assert_eq!(f.memory().entries[0].title, None);
    assert_eq!(f.log().bad_lines, [] as [usize; 0]);
}

#[test]
fn untitled_record_has_no_title_key() {
    // MI1 期间旧二进制的 Snapshot 仍带 deny_unknown_fields：没有标题的条目写日志时不能多出 title 键，
    // 否则旧会话会把这些行算成 bad_lines（PLAN §4.19「旧会话照常工作」）。
    let f = Fixture::new();
    let entry = Entry {
        id: "0a1b".to_owned(),
        title: None,
        text: "原文".to_owned(),
        project: None,
        source: None,
        created: NaiveDate::from_ymd_opt(2026, 11, 22).unwrap(),
        until: None,
        pinned: false,
    };
    let memory = Memory {
        entries: vec![entry],
    };
    fsutil::write_atomic(
        &f.paths().memory_toml(),
        memory.to_toml().unwrap().as_bytes(),
    )
    .unwrap();
    update_if(
        &f.home,
        &f.staff,
        &Actor::Human,
        "0a1b",
        Edit {
            text: Some("正文".to_owned()),
            ..Edit::default()
        },
    )
    .unwrap();
    let raw = std::fs::read_to_string(f.paths().memory_log()).unwrap();
    let record: serde_json::Value = serde_json::from_str(raw.lines().next().unwrap()).unwrap();
    for side in ["before", "after"] {
        let snapshot = record[side].as_object().unwrap();
        assert!(!snapshot.contains_key("title"), "{snapshot:?}");
    }
    assert_eq!(record["after"]["text"], "正文");
    assert_eq!(f.log().bad_lines, [] as [usize; 0]);
}

#[test]
fn title_change_undo_restores_previous_title() {
    let f = Fixture::new();
    let human = Actor::Human;
    let id = f.add(&human, "正文").unwrap().id;
    let mut before = f.memory().get(&id).unwrap().clone();
    before.title = Some("旧标题".to_owned());
    let mut after = before.clone();
    after.title = Some("新标题".to_owned());
    let memory = Memory {
        entries: vec![after.clone()],
    };
    fsutil::write_atomic(
        &f.paths().memory_toml(),
        memory.to_toml().unwrap().as_bytes(),
    )
    .unwrap();
    let record = Record {
        op: "20261122-000000-0a1b".to_owned(),
        ts: "2026-11-22T00:00:00+08:00".to_owned(),
        by: "human".to_owned(),
        action: Action::Update,
        id: id.clone(),
        before: Some(before.clone()),
        after: Some(after.clone()),
        undo_of: None,
    };
    fsutil::append_line(
        &f.paths().memory_log(),
        &serde_json::to_string(&record).unwrap(),
    )
    .unwrap();

    let undone = undo(&f.home, &f.staff, &human, None).unwrap();
    assert_eq!(
        f.memory().get(&id).unwrap().title.as_deref(),
        Some("旧标题")
    );
    assert_eq!(
        undone.entry.as_ref().unwrap().title.as_deref(),
        Some("旧标题")
    );
    let last = f.log().records.last().unwrap().clone();
    assert_eq!(
        last.before.as_ref().unwrap().title.as_deref(),
        Some("新标题")
    );
    assert_eq!(
        last.after.as_ref().unwrap().title.as_deref(),
        Some("旧标题")
    );
}
