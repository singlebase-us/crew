use crate::error::{Error, Result};
use crate::home::CrewHome;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Pi,
    Claude,
    Codex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Global,
    Project,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub title: String,
    pub agent: Agent,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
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

    /// Whether this staff member may work in `dir`.
    pub fn available_in(&self, dir: &Path) -> bool {
        match self.scope {
            Scope::Global => true,
            Scope::Project => self
                .projects
                .iter()
                .any(|pattern| path_matches(pattern, dir)),
        }
    }
}

fn bytecount_newlines(bytes: &[u8]) -> usize {
    bytes.iter().filter(|&&b| b == b'\n').count()
}

/// `dir` matches when it equals or sits under the pattern; a `*` segment
/// matches any single directory name at that level.
pub fn path_matches(pattern: &str, dir: &Path) -> bool {
    let pattern = PathBuf::from(pattern);
    let mut pat = pattern.components();
    let mut cur = dir.components();
    loop {
        match (pat.next(), cur.next()) {
            (None, _) => return true,
            (Some(_), None) => return false,
            (Some(p), Some(c)) => {
                if p.as_os_str() != "*" && p != c {
                    return false;
                }
            }
        }
    }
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
        assert!(p.available_in(Path::new("/home/u/habimotion")));
        assert!(p.available_in(Path::new("/home/u/habimotion/frameway-app")));
        assert!(p.available_in(Path::new("/home/u/habimotion-wt/fix-1/src")));
        assert!(!p.available_in(Path::new("/home/u/kanzo")));
        assert!(!p.available_in(Path::new("/home/u/habimotion-wt")));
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
                .available_in(Path::new("/anywhere"))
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
}
