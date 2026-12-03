use crate::config::expand_home;
use crate::error::{Error, Result};
use crate::infra::fsutil;
use crate::infra::home::{CrewHome, is_valid_staff_name};
use crate::infra::project::Project;
use crate::infra::secrets;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Pi,
    Claude,
    Codex,
}

impl Agent {
    pub const ALL: [Agent; 3] = [Agent::Pi, Agent::Claude, Agent::Codex];

    /// profile.toml 的 `agent` 取值，也是二进制名和各处输出里的名字；启动适配的方法在 `crate::agent`。
    pub fn name(self) -> &'static str {
        match self {
            Agent::Pi => "pi",
            Agent::Claude => "claude",
            Agent::Codex => "codex",
        }
    }
}

/// 推理强度（profile.toml 的 `effort`）：统一档位，由 `crate::agent` 按 agent 翻成各自的参数。
/// 缺省不传，用 agent 自己的默认。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    pub const ALL: [Effort; 5] = [
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::Xhigh,
        Effort::Max,
    ];

    /// profile.toml 与 JSON 里的取值。
    pub fn as_str(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::Xhigh => "xhigh",
            Effort::Max => "max",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Global,
    Project,
}

/// 员工在团队里的角色（DESIGN 第 22 条）。`commander` 的上岗会话里 CLI 不受限；`staff`（缺省）的
/// 会话里 CLI 只读，写自己的数据只走 MCP。只能由人或 Commander 改 profile.toml，MCP 不提供改它的工具。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Commander,
    #[default]
    Staff,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Commander => "commander",
            Role::Staff => "staff",
        }
    }

    fn is_staff(&self) -> bool {
        *self == Role::Staff
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// 缺省 `staff`，写回时不写出缺省值，旧档案原样保持。
    #[serde(default, skip_serializing_if = "Role::is_staff")]
    pub role: Role,
    pub agent: Agent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    pub scope: Scope,
    /// 绝对路径模式；读取时把 `~` / `~/…` 展开成用户 home。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// 额外 MCP 服务器的名字（PLAN §3.5），在员工私有 mcp.toml 和 config.toml 的 `[mcp.*]` 里找。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

/// `reviews_to` 已经删掉（DESIGN 第 32 条：汇报关系由 Commander 派活时定，不写死在档案里）。旧档案里还有
/// 这一行时专门说明怎么改，不让它落成泛泛的「unknown field」。
fn reject_reviews_to(text: &str) -> Result<()> {
    let Ok(table) = text.parse::<toml::Table>() else {
        // 语法错误交给下面的完整解析报（带行号）。
        return Ok(());
    };
    if table.contains_key("reviews_to") {
        return Err(Error::invalid(
            "reviews_to is no longer a profile.toml field",
            "delete the reviews_to line; the Commander sets who a staff member reports to when dispatching (crew dispatch --report-to <instance>)",
        ));
    }
    Ok(())
}

impl Profile {
    /// 解析 profile.toml，`projects` 里的 `~` 按进程的用户 home 展开。
    pub fn parse(text: &str) -> Result<Self> {
        Self::parse_with_home(text, std::env::home_dir().as_deref())
    }

    /// 同 [`Profile::parse`]，显式给出用户 home（测试和纯函数用）。
    pub fn parse_with_home(text: &str, user_home: Option<&Path>) -> Result<Self> {
        reject_reviews_to(text)?;
        let mut profile: Profile = toml::from_str(text).map_err(|e| {
            Error::toml_parse(
                "profile.toml",
                text,
                &e,
                "fix the profile.toml fields as documented in docs/DESIGN.md, then run crew lint",
            )
        })?;
        for pattern in &mut profile.projects {
            if pattern == "~" || pattern.starts_with("~/") {
                let Some(home) = user_home else {
                    return Err(Error::invalid(
                        format!(
                            "{pattern:?} in projects needs ~ expanded, but the user home is not known"
                        ),
                        "change this entry to an absolute path, or set HOME",
                    ));
                };
                *pattern = expand_home(pattern, home).to_string_lossy().into_owned();
            }
        }
        profile.validate()?;
        Ok(profile)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error::io("read", path, e, "check the file exists and is readable"))?;
        Self::parse(&text).map_err(|e| e.context(path.display()))
    }

    /// 序列化成 TOML，字段顺序与 docs/DESIGN.md 的 profile.toml 示例一致。
    pub fn to_toml(&self) -> Result<String> {
        self.validate()?;
        let mut text = toml::to_string(self).map_err(|e| {
            Error::invalid(
                format!("failed to serialize profile.toml: {e}"),
                "check that fields like name, title and args hold nothing TOML cannot represent",
            )
        })?;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        Ok(text)
    }

    /// 原子写入 profile.toml。写入前先扫描凭据；父目录必须已存在。
    pub fn save(&self, path: &Path) -> Result<()> {
        let text = self.to_toml()?;
        secrets::check(&text, "profile.toml")?;
        fsutil::write_atomic(path, text.as_bytes())
    }

    /// 读取 `staff/*/profile.toml`，按路径排序；单个文件的错误放在各自的结果里，不中断整体。
    pub fn load_all(home: &CrewHome) -> Result<Vec<(PathBuf, Result<Profile>)>> {
        let mut out = Vec::new();
        for dir in home.staff_dir_names()? {
            let path = home.staff_root().join(dir).join("profile.toml");
            if path.is_file() {
                let profile = Profile::load(&path);
                out.push((path, profile));
            }
        }
        Ok(out)
    }

    fn validate(&self) -> Result<()> {
        if !is_valid_staff_name(&self.name) {
            return Err(Error::invalid(
                format!("name {:?} is not a valid staff name", self.name),
                "staff names start with a lowercase letter, contain only lowercase letters, digits, - and _, are at most 16 characters, and match the staff directory name",
            ));
        }
        // 相对模式永远匹配不上绝对的 cwd，员工会悄悄变成哪里都不可用。
        if let Some(pattern) = self.projects.iter().find(|p| !Path::new(p).is_absolute()) {
            return Err(Error::invalid(
                format!("{pattern:?} in projects is not an absolute path"),
                "use an absolute path or a path starting with ~/, e.g. /home/u/app or ~/app-wt/*",
            ));
        }
        crate::config::mcp::validate_refs(&self.mcp)?;
        match self.scope {
            Scope::Project if self.projects.is_empty() => Err(Error::invalid(
                "scope = \"project\" but projects is empty",
                "list at least one project path in projects, or change it to scope = \"global\"",
            )),
            Scope::Global if !self.projects.is_empty() => Err(Error::invalid(
                "scope = \"global\" cannot list projects",
                "remove projects, or change it to scope = \"project\"",
            )),
            _ => Ok(()),
        }
    }

    /// 是否可在当前项目上岗：global 总是可用，project 要求 cwd 或主仓库根命中
    /// `projects` 里的某个模式（Q1，worktree 与主仓库共用一套项目路径）。
    pub fn available_in(&self, project: &Project) -> bool {
        match self.scope {
            Scope::Global => true,
            Scope::Project => self.projects.iter().any(|pattern| project.matches(pattern)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{native, native_str, toml_str};

    /// unix 写法的测试路径：原生 Windows 上换成带盘符的写法（见 `testutil::native`）。
    fn project(cwd: &str, root: &str) -> Project {
        Project::new(native(cwd), native(root))
    }

    fn projects_toml(paths: &[&str]) -> String {
        let items: Vec<String> = paths.iter().map(|p| toml_str(&native_str(p))).collect();
        format!("projects = [{}]\n", items.join(", "))
    }

    #[test]
    fn project_staff_match_paths_and_worktrees() {
        let p = Profile::parse(&format!(
            "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"project\"\n{}skills = [\"code-review\"]\n",
            projects_toml(&["/home/u/habimotion", "/home/u/habimotion-wt/*"])
        ))
        .unwrap();
        let main = project("/home/u/habimotion", "/home/u/habimotion");
        let sub = project("/home/u/habimotion/frameway-app", "/home/u/habimotion");
        let wt = project(
            "/home/u/habimotion-wt/fix-1/src",
            "/home/u/habimotion-wt/fix-1",
        );
        let other = project("/home/u/kanzo", "/home/u/kanzo");
        let wt_root = project("/home/u/habimotion-wt", "/home/u/habimotion-wt");
        assert!(p.available_in(&main));
        assert!(p.available_in(&sub));
        assert!(p.available_in(&wt));
        assert!(!p.available_in(&other));
        assert!(!p.available_in(&wt_root));
    }

    #[test]
    fn project_staff_available_in_worktree_by_main_root() {
        let p = Profile::parse(&format!(
            "name = \"be\"\nagent = \"pi\"\nscope = \"project\"\n{}",
            projects_toml(&["/home/u/app"])
        ))
        .unwrap();
        let worktree = project("/home/u/app-wt/feat/src", "/home/u/app");
        assert!(p.available_in(&worktree));
    }

    #[test]
    fn agent_is_required_and_unknown_fields_fail() {
        assert!(Profile::parse("name = \"x\"\nscope = \"global\"").is_err());
        assert!(
            Profile::parse("name = \"x\"\nagent = \"pi\"\nscope = \"global\"\ncommand = []")
                .is_err()
        );
        assert!(Profile::parse("name = \"x\"\nagent = \"cursor\"\nscope = \"global\"").is_err());
    }

    #[test]
    fn role_defaults_to_staff_and_rejects_unknown() {
        let base = "name = \"x\"\nagent = \"pi\"\nscope = \"global\"\n";
        assert_eq!(Profile::parse(base).unwrap().role, Role::Staff);
        let commander = Profile::parse(&format!("{base}role = \"commander\"\n")).unwrap();
        assert_eq!(commander.role, Role::Commander);
        assert_eq!(
            Profile::parse(&format!("{base}role = \"staff\"\n"))
                .unwrap()
                .role,
            Role::Staff
        );
        for bad in ["admin", "Commander", ""] {
            assert!(
                Profile::parse(&format!("{base}role = \"{bad}\"\n")).is_err(),
                "{bad}"
            );
        }
        // 缺省值不写回，commander 写在 title 之后。
        assert_eq!(Profile::parse(base).unwrap().to_toml().unwrap(), base);
        assert_eq!(
            commander.to_toml().unwrap(),
            "name = \"x\"\nrole = \"commander\"\nagent = \"pi\"\nscope = \"global\"\n"
        );
    }

    #[test]
    fn codex_skills_checked_at_resolve_time_not_parse() {
        // codex 的 skill 是否可用取决于解析出的路径（skills::check_codex），解析 profile 时不拦。
        assert!(
            Profile::parse("name = \"x\"\nagent = \"codex\"\nscope = \"global\"\nskills = [\"a\"]")
                .is_ok()
        );
        assert!(
            Profile::parse(
                "name = \"x\"\nagent = \"claude\"\nscope = \"global\"\nskills = [\"a\"]"
            )
            .is_ok()
        );
    }

    #[test]
    fn scope_and_projects_must_agree() {
        assert!(Profile::parse("name = \"x\"\nagent = \"pi\"\nscope = \"project\"").is_err());
        assert!(
            Profile::parse("name = \"x\"\nagent = \"pi\"\nscope = \"global\"\nprojects = [\"/a\"]")
                .is_err()
        );
        assert!(
            Profile::parse("name = \"x\"\nagent = \"codex\"\nscope = \"global\"")
                .unwrap()
                .available_in(&Project::new("/anywhere", "/anywhere"))
        );
    }

    #[test]
    fn parse_error_reports_line_without_echo() {
        let text = "name = \"x\"\nagent = \"pi\"\nscope = \"global\"\ntoken = sk-NOT-A-REAL-KEY\n";
        let err = Profile::parse(text).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert!(err.message().contains("at line 4"), "{}", err.message());
        assert!(!err.render().contains("NOT-A-REAL-KEY"), "{}", err.render());
    }

    #[test]
    fn roundtrip_serialize() {
        let text = format!(
            r#"
name = "fe-dev"
title = "前端工程师"
agent = "pi"
model = "magpie/group/ds-group"
effort = "xhigh"
scope = "project"
{}skills = ["code-review", "/home/u/.agents/skills/commit"]
args = ["--offline"]
"#,
            projects_toml(&["/home/u/habimotion", "/home/u/habimotion-wt/*"])
        );
        let profile = Profile::parse(&text).unwrap();
        let serialized = profile.to_toml().unwrap();
        let reparsed = Profile::parse(&serialized).unwrap();
        assert_eq!(profile, reparsed);

        let order = [
            "name =",
            "title =",
            "agent =",
            "model =",
            "effort =",
            "scope =",
            "projects =",
            "skills =",
            "args =",
        ];
        let mut last = 0;
        for key in order {
            let at = serialized.find(key).unwrap_or_else(|| {
                panic!("序列化结果缺少 {key}：\n{serialized}");
            });
            assert!(at >= last, "{key} 顺序不对：\n{serialized}");
            last = at;
        }

        let minimal =
            Profile::parse("name = \"a\"\nagent = \"codex\"\nscope = \"global\"").unwrap();
        let serialized = minimal.to_toml().unwrap();
        assert_eq!(
            serialized,
            "name = \"a\"\nagent = \"codex\"\nscope = \"global\"\n"
        );
        assert_eq!(Profile::parse(&serialized).unwrap(), minimal);
    }

    #[test]
    fn effort_accepts_five_levels_only() {
        let base = "name = \"x\"\nagent = \"claude\"\nscope = \"global\"\n";
        assert_eq!(Profile::parse(base).unwrap().effort, None);
        for effort in Effort::ALL {
            let text = format!("{base}effort = \"{}\"\n", effort.as_str());
            let p = Profile::parse(&text).unwrap();
            assert_eq!(p.effort, Some(effort));
            // 写回时 effort 在 agent / model 之后、scope 之前。
            assert_eq!(
                p.to_toml().unwrap(),
                format!(
                    "name = \"x\"\nagent = \"claude\"\neffort = \"{}\"\nscope = \"global\"\n",
                    effort.as_str()
                )
            );
        }
        for bad in ["off", "minimal", "High", "ultra", ""] {
            let err = Profile::parse(&format!("{base}effort = \"{bad}\"\n")).unwrap_err();
            assert_eq!(err.kind(), crate::ErrorKind::Invalid, "{bad}");
        }
    }

    #[test]
    fn name_follows_staff_name_rules_and_reviews_to_is_refused() {
        let base = "agent = \"pi\"\nscope = \"global\"\n";
        for bad in ["A", "a/b", "1a", ""] {
            let err = Profile::parse(&format!("name = {bad:?}\n{base}")).unwrap_err();
            assert_eq!(err.kind(), crate::ErrorKind::Invalid, "{bad}");
            assert!(!err.hint().is_empty());
        }
        // DESIGN 第 32 条：汇报关系不写死在档案里，旧档案的 reviews_to 要删掉。
        let err = Profile::parse(&format!("name = \"a\"\nreviews_to = \"senior-be\"\n{base}"))
            .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert_eq!(
            err.message(),
            "reviews_to is no longer a profile.toml field"
        );
        assert!(
            err.hint().contains("crew dispatch --report-to"),
            "{}",
            err.hint()
        );
    }

    #[test]
    fn projects_must_be_absolute_and_tilde_expands() {
        let base = "name = \"a\"\nagent = \"pi\"\nscope = \"project\"\n";
        let home_dir = native("/home/u");
        let home = Some(home_dir.as_path());
        for bad in ["app", "./app", "~other/app"] {
            let err = Profile::parse_with_home(&format!("{base}projects = [{bad:?}]\n"), home)
                .unwrap_err();
            assert!(
                err.message().contains("is not an absolute path"),
                "{bad}: {}",
                err.message()
            );
        }
        let p = Profile::parse_with_home(
            &format!(
                "{base}projects = [\"~/app\", \"~\", {}]\n",
                toml_str(&native_str("/opt/x"))
            ),
            home,
        )
        .unwrap();
        assert_eq!(
            p.projects,
            [
                native_str("/home/u/app"),
                native_str("/home/u"),
                native_str("/opt/x")
            ]
        );
        let err =
            Profile::parse_with_home(&format!("{base}projects = [\"~/app\"]\n"), None).unwrap_err();
        assert!(err.hint().contains("to an absolute path"), "{}", err.hint());
    }
}
