//! `/api/staff/…` 的路由和招聘、改档案的处理函数（`App` 的第二个 impl 块）。

use super::App;
use super::body::{
    BaseBody, ConfirmBody, EditBody, HireBody, NewMemoryBody, RenameBody, Req, TextBody, UndoBody,
    UpdateMemoryBody, parse_body, parse_date, query_param, require_if_match,
};
use super::reply::{MARKDOWN, Reply, method_not_allowed};
use crate::error::{Error, Result};
use crate::infra::home::StaffName;
use crate::manage::{self, ProfileEdit};
use crate::memory::log::{Actor, Log};
use crate::memory::{self, AddOutcome, Edit, NewEntry};
use crate::staff::hire::HireSpec;
use crate::staff::template;
use crate::{infra::version, staff, view, view::markdown};
use serde_json::json;

impl App {
    pub(super) fn staff_route(&self, req: &Req<'_>, rest: &str) -> Result<Reply> {
        use tiny_http::Method::{Delete, Get, Post, Put};
        let mut parts = rest.split('/');
        let name = StaffName::parse(parts.next().unwrap_or(""))?;
        let sub: Vec<&str> = parts.collect();
        let all = staff::available(&self.home, &self.project)?;
        let entry = staff::find(&all, &name, &self.project)?;
        let home = &self.home;
        match (&req.method, sub.as_slice()) {
            (Get, []) => {
                let etag = version::of_file(&entry.paths.profile_toml())?;
                Ok(Reply::json(&view::detail_json(entry))?.etag(&etag))
            }
            (Put, []) => self.edit_profile(req, entry),
            (Delete, []) => {
                let body: ConfirmBody = parse_body(req.body)?;
                let dir = manage::delete(home, &name, &body.confirm)?;
                Reply::json(&view::deleted_json(&name, &dir))
            }
            (Post, ["rename"]) => {
                let body: RenameBody = parse_body(req.body)?;
                let new = StaffName::parse(body.name.trim())?;
                let renamed = manage::rename(home, &name, &new)?;
                for warning in &renamed.warnings {
                    eprintln!("{warning}");
                }
                Reply::json(&renamed.to_json())
            }
            (Get, ["memory"]) => {
                Reply::json(&view::memory_json(&entry.memory, &self.project, true))
            }
            (Post, ["memory"]) => {
                let body: NewMemoryBody = parse_body(req.body)?;
                let new = NewEntry {
                    title: body.title,
                    text: body.text,
                    project: body.project,
                    source: body.source,
                    created: memory::today(),
                    until: body.until.as_deref().map(parse_date).transpose()?,
                    pinned: body.pinned,
                };
                match manage::mem_add(home, &name, &Actor::Human, new, &body.not_same_as)? {
                    AddOutcome::Added(applied) => {
                        Ok(Reply::json(&view::applied_json(&applied)?)?.status(201))
                    }
                    // 409 有两种：版本冲突（conflict: true）和这里的“与已有条目相似”。
                    AddOutcome::Similar(candidates) => {
                        let similar: Vec<serde_json::Value> = candidates
                            .iter()
                            .map(|c| {
                                json!({ "id": &c.id, "title": c.title.as_deref(), "score": c.score })
                            })
                            .collect();
                        let body = json!({
                            "error": "memory is too similar to existing entries, nothing written",
                            "hint": "update one of them instead, or send not_same_as with the ids if this really is a different thing",
                            "similar": similar,
                        });
                        Ok(Reply::json(&body)?.status(409))
                    }
                }
            }
            (Get, ["memory", "log"]) => {
                let n = match query_param(req.query, "n") {
                    Some(raw) => raw.parse::<usize>().map_err(|_| {
                        Error::invalid(
                            format!("n = {raw:?} is not a non-negative integer"),
                            "n is the number of records; 0 means all",
                        )
                    })?,
                    None => 20,
                };
                let log = Log::load(&entry.paths.memory_log())?;
                Reply::json(&view::memory_log_json(&log, n)?)
            }
            (Post, ["memory", "undo"]) => {
                let body: UndoBody = parse_body(req.body)?;
                let applied = manage::mem_undo(home, &name, &Actor::Human, body.op.as_deref())?;
                Reply::json(&view::applied_json(&applied)?)
            }
            (Put, ["memory", id]) => {
                let body: UpdateMemoryBody = parse_body(req.body)?;
                let edit = Edit {
                    text: body.text,
                    title: body.title,
                    // 空串表示清除项目 / 有效期（Q6）。
                    project: body.project,
                    until: match body.until.as_deref() {
                        Some(raw) if raw.trim().is_empty() => Some(None),
                        Some(raw) => Some(Some(parse_date(raw)?)),
                        None => None,
                    },
                    base: Some(body.base),
                };
                let applied = manage::mem_update(home, &name, &Actor::Human, id, edit)?;
                Reply::json(&view::applied_json(&applied)?)
            }
            (Delete, ["memory", id]) => {
                let body: BaseBody = parse_body(req.body)?;
                let applied = manage::mem_retire(home, &name, &Actor::Human, id, Some(&body.base))?;
                Reply::json(&view::applied_json(&applied)?)
            }
            (Get, ["docs", "profile"]) => {
                let text = staff::profile_md(entry)?;
                let etag = version::of_file(&entry.paths.profile_md())?;
                let shown = text.as_deref().unwrap_or("");
                Ok(Reply::json(&json!({
                    "text": shown,
                    "html": markdown::render(shown),
                    "exists": text.is_some(),
                    "version": etag,
                }))?
                .etag(&etag))
            }
            (Put, ["docs", "profile"]) => {
                let expected = require_if_match(req)?;
                let body: TextBody = parse_body(req.body)?;
                let etag = manage::save_profile_md(home, &name, &body.text, &expected)?;
                // 存下来的档案里又抄了 profile.toml 的字段（DESIGN 第 30 条）：只提示，不拒绝。
                let warnings: Vec<_> = crate::staff::profile_md::drift(&entry.profile, &body.text)
                    .into_iter()
                    .map(|drift| json!({ "line": drift.line, "message": drift.message }))
                    .collect();
                Ok(
                    Reply::json(
                        &json!({ "version": etag, "chars": body.text.chars().count(), "warnings": warnings }),
                    )?
                    .etag(&etag),
                )
            }
            (
                _,
                [] | ["memory"] | ["memory", "log" | "undo"] | ["memory", _] | ["docs", "profile"],
            ) => Ok(method_not_allowed(req)),
            (Get, ["profile"]) => match staff::profile_md(entry)? {
                Some(text) => Ok(Reply::text(MARKDOWN, &text)),
                None => Err(Error::not_found(
                    format!("staff {name} has no PROFILE.md"),
                    "regenerate it with crew hire, or add PROFILE.md to the staff directory by hand",
                )),
            },
            (_, ["profile"]) => Ok(method_not_allowed(req)),
            _ => Err(Error::not_found(
                format!("no such path: /api/staff/{rest}"),
                "see docs/PLAN.md §4.6 and §4.7 for the staff endpoints",
            )),
        }
    }

    pub(super) fn hire(&self, req: &Req<'_>) -> Result<Reply> {
        let body: HireBody = parse_body(req.body)?;
        let spec = HireSpec {
            name: StaffName::parse(&body.name)?,
            agent: body.agent,
            title: body.title,
            scope: body.scope,
            projects: body.projects,
            model: body.model,
            effort: body.effort,
            reviews_to: body.reviews_to,
            skills: body.skills,
            mcp: body.mcp,
            args: body.args,
            template: body.template,
            lang: match &body.ui_lang {
                Some(tag) => template::lang_from_ui(tag)?,
                None => template::os_lang(),
            },
        };
        let _name = spec.name.clone();
        let hired = manage::hire_checked(&self.home, spec)?;
        Ok(Reply::json(&view::hired_json(&hired))?.status(201))
    }

    fn edit_profile(&self, req: &Req<'_>, entry: &staff::Available) -> Result<Reply> {
        let expected = require_if_match(req)?;
        let body: EditBody = parse_body(req.body)?;
        let name = entry.paths.name().clone();
        let edit = ProfileEdit {
            title: body.title,
            agent: body.agent,
            model: body.model,
            effort: body.effort,
            scope: body.scope,
            projects: body.projects,
            reviews_to: body.reviews_to,
            skills: body.skills,
            mcp: body.mcp,
            args: body.args,
        };
        let profile = manage::edit_profile(&self.home, &name, edit, &expected)?;
        // 改完后员工可能已不在当前项目可用（改了 scope / projects），详情照样按新 profile 返回。
        let updated = staff::Available {
            profile,
            paths: entry.paths.clone(),
            memory: entry.memory.clone(),
        };
        let etag = version::of_file(&entry.paths.profile_toml())?;
        Ok(Reply::json(&view::detail_json(&updated))?.etag(&etag))
    }
}
