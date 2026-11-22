use anyhow::{Context, Result, bail};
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
        let profile: Profile = toml::from_str(text)?;
        profile.validate()?;
        Ok(profile)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("parse {}", path.display()))
    }

    fn validate(&self) -> Result<()> {
        if self.name.is_empty() {
            bail!("name is empty");
        }
        if self.agent == Agent::Codex && !self.skills.is_empty() {
            bail!("codex does not support fixed skills; leave skills empty");
        }
        match self.scope {
            Scope::Project if self.projects.is_empty() => bail!("scope = \"project\" needs at least one entry in projects"),
            Scope::Global if !self.projects.is_empty() => bail!("scope = \"global\" must not list projects"),
            _ => Ok(()),
        }
    }

    /// Whether this staff member may work in `dir`.
    pub fn available_in(&self, dir: &Path) -> bool {
        match self.scope {
            Scope::Global => true,
            Scope::Project => self.projects.iter().any(|pattern| path_matches(pattern, dir)),
        }
    }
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
        assert!(Profile::parse("name = \"x\"\nagent = \"pi\"\nscope = \"global\"\ncommand = []").is_err());
        assert!(Profile::parse("name = \"x\"\nagent = \"cursor\"\nscope = \"global\"").is_err());
    }

    #[test]
    fn codex_cannot_have_fixed_skills() {
        assert!(Profile::parse("name = \"x\"\nagent = \"codex\"\nscope = \"global\"\nskills = [\"a\"]").is_err());
        assert!(Profile::parse("name = \"x\"\nagent = \"claude\"\nscope = \"global\"\nskills = [\"a\"]").is_ok());
    }

    #[test]
    fn scope_and_projects_must_agree() {
        assert!(Profile::parse("name = \"x\"\nagent = \"pi\"\nscope = \"project\"").is_err());
        assert!(Profile::parse("name = \"x\"\nagent = \"pi\"\nscope = \"global\"\nprojects = [\"/a\"]").is_err());
        assert!(Profile::parse("name = \"x\"\nagent = \"codex\"\nscope = \"global\"").unwrap().available_in(Path::new("/anywhere")));
    }
}
