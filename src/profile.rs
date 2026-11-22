use crate::error::{Error, Result};
use crate::fsutil;
use crate::home::CrewHome;
use crate::project::Project;
use crate::secrets;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Pi,
    Claude,
    Codex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Global,
    Project,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub title: String,
    pub agent: Agent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviews_to: Option<String>,
    pub scope: Scope,
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub args: Vec<String>,
}

impl Profile {
    pub fn parse(text: &str) -> Result<Self> {
        // 只报行号和原因，不用 toml 错误的 Display：它会回显源文本，可能带出凭据。
        let profile: Profile = toml::from_str(text).map_err(|e| {
            let line = e
                .span()
                .map(|span| bytecount_newlines(&text.as_bytes()[..span.start.min(text.len())]) + 1);
            let at = line.map(|l| format!("第 {l} 行：")).unwrap_or_default();
            Error::invalid(
                format!("profile.toml 解析失败：{at}{}", e.message().trim_end()),
                "按 docs/DESIGN.md 的 profile.toml 字段修正，然后运行 crew lint",
            )
        })?;
        profile.validate()?;
        Ok(profile)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error::io("读取", path, e, "检查文件是否存在且可读"))?;
        Self::parse(&text).map_err(|e| e.context(path.display()))
    }

    /// 序列化成 TOML，字段顺序与 docs/DESIGN.md 的 profile.toml 示例一致。
    pub fn to_toml(&self) -> Result<String> {
        self.validate()?;
        let mut text = toml::to_string(self).map_err(|e| {
            Error::invalid(
                format!("profile.toml 序列化失败：{e}"),
                "检查 name、title、args 等字段是否含 TOML 无法表示的内容",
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
        if self.name.is_empty() {
            return Err(Error::invalid(
                "name 为空",
                "在 profile.toml 里填写 name，且与员工目录名一致",
            ));
        }
        if self.agent == Agent::Codex && !self.skills.is_empty() {
            return Err(Error::invalid(
                "codex 不支持固定 skill",
                "删除 skills，或把 agent 改成 pi / claude",
            ));
        }
        match self.scope {
            Scope::Project if self.projects.is_empty() => Err(Error::invalid(
                "scope = \"project\" 但 projects 为空",
                "在 projects 里至少写一个项目路径，或改成 scope = \"global\"",
            )),
            Scope::Global if !self.projects.is_empty() => Err(Error::invalid(
                "scope = \"global\" 不能列出 projects",
                "删除 projects，或改成 scope = \"project\"",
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

fn bytecount_newlines(bytes: &[u8]) -> usize {
    bytes.iter().filter(|&&b| b == b'\n').count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = r#"
name = "fe-dev"
agent = "pi"
scope = "project"
projects = ["/home/u/habimotion", "/home/u/habimotion-wt/*"]
skills = ["code-review"]
"#;

    #[test]
    fn project_staff_match_paths_and_worktrees() {
        let p = Profile::parse(PROJECT).unwrap();
        let main = Project::new("/home/u/habimotion", "/home/u/habimotion");
        let sub = Project::new("/home/u/habimotion/frameway-app", "/home/u/habimotion");
        let wt = Project::new(
            "/home/u/habimotion-wt/fix-1/src",
            "/home/u/habimotion-wt/fix-1",
        );
        let other = Project::new("/home/u/kanzo", "/home/u/kanzo");
        let wt_root = Project::new("/home/u/habimotion-wt", "/home/u/habimotion-wt");
        assert!(p.available_in(&main));
        assert!(p.available_in(&sub));
        assert!(p.available_in(&wt));
        assert!(!p.available_in(&other));
        assert!(!p.available_in(&wt_root));
    }

    #[test]
    fn project_staff_available_in_worktree_by_main_root() {
        let p = Profile::parse(
            "name = \"be\"\nagent = \"pi\"\nscope = \"project\"\nprojects = [\"/home/u/app\"]\n",
        )
        .unwrap();
        let worktree = Project::new("/home/u/app-wt/feat/src", "/home/u/app");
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
    fn codex_cannot_have_fixed_skills() {
        assert!(
            Profile::parse("name = \"x\"\nagent = \"codex\"\nscope = \"global\"\nskills = [\"a\"]")
                .is_err()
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
        assert!(err.message().contains("第 4 行"), "{}", err.message());
        assert!(!err.render().contains("NOT-A-REAL-KEY"), "{}", err.render());
    }

    #[test]
    fn roundtrip_serialize() {
        let text = r#"
name = "fe-dev"
title = "前端工程师"
agent = "pi"
model = "magpie/group/ds-group"
reviews_to = "senior-be"
scope = "project"
projects = ["/home/u/habimotion", "/home/u/habimotion-wt/*"]
skills = ["code-review", "/home/u/.agents/skills/commit"]
args = ["--thinking", "high"]
"#;
        let profile = Profile::parse(text).unwrap();
        let serialized = profile.to_toml().unwrap();
        let reparsed = Profile::parse(&serialized).unwrap();
        assert_eq!(profile, reparsed);

        let order = [
            "name =",
            "title =",
            "agent =",
            "model =",
            "reviews_to =",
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
        assert!(!serialized.contains("model ="));
        assert!(!serialized.contains("reviews_to ="));
        assert_eq!(Profile::parse(&serialized).unwrap(), minimal);
    }
}
