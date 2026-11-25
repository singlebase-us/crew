//! skill 名 → 目录的解析（Q10）。
//!
//! 顺序固定：员工私有 `skills/` → `config.toml` 的 `skill_paths`。
//! 私有 skill 自动加载；`profile.toml` 的 `skills` 可以写名字，也可以写绝对路径。
//! 每个 skill 目录必须含 `SKILL.md`。

use crate::config::{Config, expand_home};
use crate::error::{Error, Result};
use std::path::{Path, PathBuf};

/// 默认的全局 skill 搜索路径（相对用户 home）。
pub const DEFAULT_SKILL_DIRS: [&str; 3] = [".agents/skills", ".claude/skills", ".pi/agent/skills"];

pub const SKILL_FILE: &str = "SKILL.md";
const SKILL_NAME_MAX: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSkill {
    /// 注入时使用的名字：目录 basename。
    pub name: String,
    pub dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Resolver {
    private_dir: PathBuf,
    search_paths: Vec<PathBuf>,
}

impl Resolver {
    pub fn new(private_dir: impl Into<PathBuf>, search_paths: Vec<PathBuf>) -> Self {
        Resolver {
            private_dir: private_dir.into(),
            search_paths,
        }
    }

    /// 按配置构造：没写 `skill_paths` 时使用默认的三个全局目录。
    pub fn from_config(private_dir: impl Into<PathBuf>, config: &Config, user_home: &Path) -> Self {
        let search_paths = match &config.skill_paths {
            Some(paths) => paths
                .iter()
                .map(|path| expand_home(path, user_home))
                .collect(),
            None => default_paths(user_home),
        };
        Self::new(private_dir, search_paths)
    }

    pub fn private_dir(&self) -> &Path {
        &self.private_dir
    }

    pub fn search_paths(&self) -> &[PathBuf] {
        &self.search_paths
    }

    /// 解析一个 `skills` 条目：绝对路径直接校验，否则按名字搜索。
    pub fn resolve(&self, entry: &str) -> Result<ResolvedSkill> {
        let path = Path::new(entry);
        if path.is_absolute() {
            return resolved(entry, path);
        }
        if !is_valid_skill_name(entry) {
            return Err(Error::invalid(
                format!("invalid skill name {entry:?}"),
                "skill names may only contain lowercase letters, digits, - and _, and must not start with -; you can also pass an absolute path",
            ));
        }
        for root in std::iter::once(&self.private_dir).chain(self.search_paths.iter()) {
            let candidate = root.join(entry);
            if candidate.join(SKILL_FILE).is_file() {
                return Ok(ResolvedSkill {
                    name: entry.to_owned(),
                    dir: candidate,
                });
            }
        }
        let searched = self
            .searched_dirs()
            .iter()
            .map(|dir| dir.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        Err(Error::not_found(
            format!("skill {entry:?} does not exist (searched: {searched})"),
            format!(
                "put the skill into {}, or add its directory to skill_paths in config.toml",
                self.private_dir.join(entry).join(SKILL_FILE).display()
            ),
        ))
    }

    /// 自动加载私有 skill，再按声明顺序加载 `entries`，同一个目录只保留一次。
    /// 两个不同目录解析出同一个名字时报错：claude 插件目录按名字建 `skills/<name>`，
    /// agent 也按名字区分 skill，同名只会让其中一个悄悄失效。
    pub fn resolve_all(&self, entries: &[String]) -> Result<Vec<ResolvedSkill>> {
        let mut out: Vec<ResolvedSkill> = Vec::new();
        for skill in private_skills(&self.private_dir)? {
            push_unique(&mut out, skill)?;
        }
        for entry in entries {
            push_unique(&mut out, self.resolve(entry)?)?;
        }
        Ok(out)
    }

    /// 实际会被搜索的目录，顺序与 [`Self::resolve`] 一致。
    pub fn searched_dirs(&self) -> Vec<PathBuf> {
        std::iter::once(self.private_dir.clone())
            .chain(self.search_paths.iter().cloned())
            .collect()
    }
}

/// 按 agent 自己会扫描的目录（`native_dirs`）把员工的 skill 分成三类。判断按目录名：
/// agent 同名时保留自己先发现的那份，crew 再传一次只会让它读两遍（DESIGN 第 11 条）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Split {
    /// agent 看不到、需要 crew 传参的。
    pub pass: Vec<ResolvedSkill>,
    /// agent 自己已经能发现的（包括被覆盖的），不再传。
    pub native: Vec<ResolvedSkill>,
    /// 员工的 skill 与 agent 自带的同名但不是同一个目录：agent 只会用后者（第二项）。
    pub shadowed: Vec<(ResolvedSkill, PathBuf)>,
}

pub fn split_native(skills: &[ResolvedSkill], native_dirs: &[PathBuf]) -> Split {
    let mut split = Split::default();
    for skill in skills {
        let native = native_dirs
            .iter()
            .map(|dir| dir.join(&skill.name))
            .find(|dir| dir.join(SKILL_FILE).is_file());
        match native {
            None => split.pass.push(skill.clone()),
            Some(native) => {
                if !same_dir(&native, &skill.dir) {
                    split.shadowed.push((skill.clone(), native));
                }
                split.native.push(skill.clone());
            }
        }
    }
    split
}

/// skillshare 等工具用软链分发，同一个 skill 在不同目录下指向同一份源，按真实路径比较。
fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// agent 自己发现不了、crew 又没法传进去的 skill（目前只有 codex 会遇到）。
pub fn unloadable(agent: &str, skill: &ResolvedSkill, native_dirs: &[PathBuf]) -> Error {
    Error::refused(
        format!(
            "{agent} cannot load skill {} ({}): {agent} only discovers skills in {}",
            skill.name,
            skill.dir.display(),
            native_dirs
                .iter()
                .map(|d| d.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        "put this skill into one of the directories above (e.g. sync it to ~/.agents/skills with skillshare), or remove it from skills in profile.toml / the staff-private skills/ directory, or switch the staff to pi / claude",
    )
}

/// 被 agent 自带同名 skill 覆盖的说明（lint 报告、run 警告共用）。
pub fn shadowed_message(skill: &ResolvedSkill, native: &Path) -> (String, String) {
    (
        format!(
            "skill {} ({}) has the same name as a skill bundled with the agent ({}); the agent only uses the latter",
            skill.name,
            skill.dir.display(),
            native.display()
        ),
        "rename the staff skill, or delete it and use the agent's bundled copy".to_owned(),
    )
}

pub fn default_paths(user_home: &Path) -> Vec<PathBuf> {
    DEFAULT_SKILL_DIRS
        .iter()
        .map(|dir| crate::infra::home::under_user_home(user_home, dir))
        .collect()
}

fn resolved(entry: &str, dir: &Path) -> Result<ResolvedSkill> {
    if !dir.join(SKILL_FILE).is_file() {
        return Err(Error::not_found(
            format!("skill directory {} is missing {SKILL_FILE}", dir.display()),
            format!(
                "put a {SKILL_FILE} into {}, or remove this entry from skills in profile.toml",
                dir.display()
            ),
        ));
    }
    Ok(ResolvedSkill {
        name: dir
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(entry)
            .to_owned(),
        dir: dir.to_path_buf(),
    })
}

fn private_skills(dir: &Path) -> Result<Vec<ResolvedSkill>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(Error::io(
                "read",
                dir,
                e,
                "check permissions on the staff-private skills/ directory",
            ));
        }
    };
    let mut skills = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|e| Error::io("read", dir, e, "check permissions on that directory"))?;
        let path = entry.path();
        if !path.is_dir() || !path.join(SKILL_FILE).is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        skills.push(ResolvedSkill {
            name: name.to_owned(),
            dir: path,
        });
    }
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(skills)
}

fn push_unique(out: &mut Vec<ResolvedSkill>, skill: ResolvedSkill) -> Result<()> {
    match out.iter().find(|existing| existing.name == skill.name) {
        Some(existing) if existing.dir == skill.dir => Ok(()),
        Some(existing) => Err(Error::invalid(
            format!(
                "skill name {} conflicts: {} and {}",
                skill.name,
                existing.dir.display(),
                skill.dir.display()
            ),
            "remove one of them from skills in profile.toml, or rename one of the directories",
        )),
        None => {
            out.push(skill);
            Ok(())
        }
    }
}

/// `^[a-z0-9_][a-z0-9_-]{0,31}$`：与 skill 目录名的用法一致，拒绝路径分隔符。允许 `_` 开头，
/// 因为 skillshare 把带命名空间的 skill 分发成 `_<仓库>__<名字>`；`-` 开头会被 agent 当成选项，仍然拒绝。
pub fn is_valid_skill_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    name.len() <= SKILL_NAME_MAX
        && (first.is_ascii_lowercase() || first.is_ascii_digit() || first == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_skill(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(SKILL_FILE), "# skill\n").unwrap();
    }

    #[test]
    fn resolve_order_private_then_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let private = tmp.path().join("staff/fe-dev/skills");
        let global = tmp.path().join("global-skills");
        write_skill(&private.join("alpha"));
        write_skill(&global.join("alpha"));
        write_skill(&global.join("beta"));

        let resolver = Resolver::new(&private, vec![global.clone()]);

        assert_eq!(
            resolver.resolve("alpha").unwrap().dir,
            private.join("alpha")
        );
        assert_eq!(resolver.resolve("beta").unwrap().dir, global.join("beta"));

        let all = resolver
            .resolve_all(&["beta".to_owned(), "alpha".to_owned()])
            .unwrap();
        assert_eq!(
            all,
            vec![
                ResolvedSkill {
                    name: "alpha".to_owned(),
                    dir: private.join("alpha"),
                },
                ResolvedSkill {
                    name: "beta".to_owned(),
                    dir: global.join("beta"),
                },
            ]
        );
    }

    #[test]
    fn absolute_path_must_contain_skill_md() {
        let tmp = tempfile::tempdir().unwrap();
        let resolver = Resolver::new(tmp.path().join("private"), Vec::new());

        let missing = tmp.path().join("no-md");
        std::fs::create_dir_all(&missing).unwrap();
        let err = resolver.resolve(missing.to_str().unwrap()).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::NotFound);
        assert!(err.message().contains(SKILL_FILE));
        assert!(!err.hint().is_empty());

        let ok = tmp.path().join("with-md");
        write_skill(&ok);
        assert_eq!(
            resolver.resolve(ok.to_str().unwrap()).unwrap(),
            ResolvedSkill {
                name: "with-md".to_owned(),
                dir: ok,
            }
        );
    }

    #[test]
    fn missing_skill_error_lists_searched_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let private = tmp.path().join("private");
        let first = tmp.path().join("first");
        let second = tmp.path().join("second");
        let resolver = Resolver::new(&private, vec![first.clone(), second.clone()]);

        let err = resolver.resolve("ghost").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::NotFound);
        for dir in [&private, &first, &second] {
            assert!(
                err.message().contains(&dir.display().to_string()),
                "{} is not in {}",
                dir.display(),
                err.message()
            );
        }
        assert!(!err.hint().is_empty());
    }

    #[test]
    fn config_paths_use_defaults_when_absent() {
        let home = Path::new("/home/u");
        let config = Config::default();
        let resolver = Resolver::from_config("/c/staff/a/skills", &config, home);
        assert_eq!(
            resolver.search_paths(),
            &[
                PathBuf::from("/home/u/.agents/skills"),
                PathBuf::from("/home/u/.claude/skills"),
                PathBuf::from("/home/u/.pi/agent/skills"),
            ]
        );

        let opt = crate::testutil::native("/opt/skills");
        let config = Config::parse(&format!(
            "skill_paths = [\"~/mine\", {}]",
            crate::testutil::toml_str(&opt.display().to_string())
        ))
        .unwrap();
        let resolver = Resolver::from_config("/c/staff/a/skills", &config, home);
        assert_eq!(
            resolver.search_paths(),
            &[PathBuf::from("/home/u/mine"), opt]
        );
    }

    #[test]
    fn skill_names_reject_paths_and_uppercase() {
        for ok in [
            "a",
            "code-review",
            "a_1",
            "2026",
            "_eagle-eye__eagle-search",
        ] {
            assert!(is_valid_skill_name(ok), "{ok}");
        }
        for bad in [
            "",
            "Code",
            "-a",
            "a/b",
            "../x",
            "a.b",
            "abcdefghijklmnopqrstuvwxyz1234567",
        ] {
            assert!(!is_valid_skill_name(bad), "{bad}");
        }
    }

    #[test]
    fn same_name_from_different_dirs_conflicts() {
        let tmp = tempfile::tempdir().unwrap();
        let private = tmp.path().join("private");
        let other = tmp.path().join("other/alpha");
        write_skill(&private.join("alpha"));
        write_skill(&other);
        let resolver = Resolver::new(&private, Vec::new());

        // 名字解析到私有目录，与自动加载的是同一个目录，不算冲突。
        assert_eq!(
            resolver.resolve_all(&["alpha".to_owned()]).unwrap().len(),
            1
        );

        let err = resolver
            .resolve_all(&[other.to_str().unwrap().to_owned()])
            .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert!(err.message().contains("alpha"), "{}", err.message());
        assert!(!err.hint().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn split_native_by_name() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mk = |dir: &str| {
            let d = root.join(dir);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(SKILL_FILE), "# s\n").unwrap();
            d
        };
        let source = mk("source/commit");
        std::fs::create_dir_all(root.join("native")).unwrap();
        std::os::unix::fs::symlink(&source, root.join("native/commit")).unwrap();
        let native_diag = mk("native/diagnose");
        let other_commit = std::fs::canonicalize(&source).unwrap();
        let private_diag = mk("private/diagnose");
        let private_alpha = mk("private/alpha");
        let skill = |name: &str, dir: &Path| ResolvedSkill {
            name: name.to_owned(),
            dir: dir.to_path_buf(),
        };
        let split = split_native(
            &[
                skill("commit", &other_commit),
                skill("diagnose", &private_diag),
                skill("alpha", &private_alpha),
            ],
            &[root.join("missing"), root.join("native")],
        );
        assert_eq!(split.pass, [skill("alpha", &private_alpha)]);
        assert_eq!(
            split.native,
            [
                skill("commit", &other_commit),
                skill("diagnose", &private_diag)
            ]
        );
        // 软链到同一份源不算覆盖；内容不同的同名私有 skill 算。
        assert_eq!(
            split.shadowed,
            [(skill("diagnose", &private_diag), native_diag)]
        );
    }
}
