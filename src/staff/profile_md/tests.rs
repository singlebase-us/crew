use super::*;
use crate::staff::profile::{Agent, Effort, Role, Scope};

fn profile(text: &str) -> Profile {
    Profile::parse_with_home(text, None).unwrap()
}

fn staff_profile() -> Profile {
    profile(
        r#"
name = "fe-dev"
title = "前端工程师"
agent = "pi"
model = "magpie/group/ds-group"
effort = "high"
scope = "global"
skills = ["commit", "diagnose"]
mcp = ["kanzo"]
"#,
    )
}

fn messages(drifts: &[Drift]) -> Vec<String> {
    drifts
        .iter()
        .map(|d| format!("{}: {}", d.line, d.message))
        .collect()
}

#[test]
fn label_lines_that_repeat_profile_toml_are_reported() {
    let text = "# fe-dev\n\n- 头衔：前端工程师\n- 使用的 agent：`pi`\n- 推理强度：high\n- 评审线：`senior-be`\n";
    let drifts = drift(&staff_profile(), text);
    assert_eq!(
        messages(&drifts),
        [
            "3: PROFILE.md repeats the title from profile.toml (前端工程师)",
            "4: PROFILE.md repeats the agent from profile.toml (pi)",
            "5: PROFILE.md repeats the effort from profile.toml (high)",
            "6: PROFILE.md names a reviewer (senior-be); who a staff member reports to is set per task with crew dispatch --report-to, not in the profile",
        ]
    );
    assert_eq!(drifts[0].hint, HINT);
}

#[test]
fn a_stale_value_is_named_on_both_sides() {
    let text = "- 使用的 agent：`claude`\n- 模型：claude-opus-5-5\n";
    let drifts = drift(&staff_profile(), text);
    assert_eq!(
        messages(&drifts),
        [
            "1: PROFILE.md says agent is claude, but profile.toml says pi",
            "2: PROFILE.md says model is claude-opus-5-5, but profile.toml says magpie/group/ds-group",
        ]
    );
}

#[test]
fn a_model_written_next_to_the_agent_is_compared_too() {
    let text = "- 使用的 agent：`pi`（模型 claude-opus-5-5）\n";
    assert_eq!(
        messages(&drift(&staff_profile(), text)),
        [
            "1: PROFILE.md repeats the agent from profile.toml (pi); it names the model claude-opus-5-5 instead of magpie/group/ds-group",
        ]
    );
    // 写的是 profile.toml 的模型时不重复报。
    let same = "- agent：`pi`（模型 magpie/group/ds-group）\n";
    assert_eq!(
        messages(&drift(&staff_profile(), same)),
        ["1: PROFILE.md repeats the agent from profile.toml (pi)"]
    );
}

#[test]
fn a_value_profile_toml_does_not_set_is_reported() {
    let text = "- 模型：claude-opus-5-5\n";
    let drifts = drift(
        &profile("name = \"pm\"\ntitle = \"产品\"\nagent = \"pi\"\nscope = \"global\"\n"),
        text,
    );
    assert_eq!(
        messages(&drifts),
        ["1: PROFILE.md names the model (claude-opus-5-5), which profile.toml does not set"]
    );
}

#[test]
fn a_review_line_in_the_profile_is_reported_as_set_per_task() {
    let commander = profile(
        "name = \"commander\"\ntitle = \"主管\"\nrole = \"commander\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let drifts = drift(&commander, "- 评审线：`owner`\n");
    assert_eq!(
        messages(&drifts),
        [
            "1: PROFILE.md names a reviewer (owner); who a staff member reports to is set per task with crew dispatch --report-to, not in the profile"
        ]
    );
}

#[test]
fn skill_sections_and_skill_items_are_reported() {
    let text = "## 常用 skill\n\n- `commit`：审查后按原子功能提交。\n- `kanzo`：任务看板。\n- `pdf`：读 PDF。\n";
    let drifts = drift(&staff_profile(), text);
    assert_eq!(
        messages(&drifts),
        [
            "1: this section lists skills, which profile.toml already loads",
            "3: `commit` comes from profile.toml, so PROFILE.md should not list it",
            "4: `kanzo` comes from profile.toml, so PROFILE.md should not list it",
        ]
    );
}

#[test]
fn a_sentence_that_starts_with_a_field_word_is_left_alone() {
    // 评审 P3-1：`- 评审：按文件:行号给出问题与修法，只读不改` 这种正文不是字段行；值也只取第一个词，
    // 不把半句话塞进提示。
    let profile = staff_profile();
    let text = [
        "# test-a",
        "- 模型：负责把需求拆成可验收的任务（这里是「模型」名词，不是字段）。",
        "- 评审：按文件:行号给出问题与修法，只读不改",
        "- 交付：截图、命令、退出码。",
        "- 头衔: 前端",
        "- 评审线：无（直接对 Commander 负责）",
    ]
    .join("\n");
    let found = drift(&profile, &text);
    assert_eq!(
        messages(&found),
        [
            "5: PROFILE.md says title is 前端, but profile.toml says 前端工程师",
            "6: PROFILE.md names a reviewer (无); who a staff member reports to is set per task with crew dispatch --report-to, not in the profile",
        ]
    );
}

#[test]
fn prose_that_mentions_the_same_words_is_left_alone() {
    let text = "\
# fe-dev

## 擅长

- **分布式与可靠性**：一致性模型、事务边界、幂等与重试。
- 把长期有效的经验沉淀到自己的记忆或 skill，把项目约定交给 Commander 转进 `AGENTS.md`。
- **eagle**：先读 `~/.agents/skills/eagle-search/SKILL.md`，再用 `eagle channels` 确认渠道可用。
- 这段话像不像 AI 写的？让一个干净上下文的模型只读这段打分。

## 职责

- 按任务简报完成分工范围内的实现、验证与报告。
";
    assert!(
        drift(&staff_profile(), text).is_empty(),
        "{:?}",
        drift(&staff_profile(), text)
    );
}

#[test]
fn bold_labels_and_other_colons_still_count() {
    let text = "- **Agent**: `pi`\n- 模型 = ds-group\n";
    let drifts = drift(&staff_profile(), text);
    assert_eq!(
        messages(&drifts),
        [
            "1: PROFILE.md repeats the agent from profile.toml (pi)",
            "2: PROFILE.md says model is ds-group, but profile.toml says magpie/group/ds-group",
        ]
    );
}

#[test]
fn an_empty_profile_is_no_drift() {
    assert!(drift(&staff_profile(), "").is_empty());
    assert!(drift(&staff_profile(), "# fe-dev\n\n负责页面。\n").is_empty());
}

#[test]
fn the_enum_helpers_are_used() {
    // 上面几个测试覆盖了所有字段；这一段只保证这一组类型在本文件里被真的用到。
    let _ = (Agent::Pi, Effort::High, Role::Staff, Scope::Global);
}
