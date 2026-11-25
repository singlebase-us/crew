//! 数据目录（`CREW_HOME`，默认 `~/.crew`）的定位与各文件路径。
//!
//! 所有受管文件的路径只在这里拼接，其他模块不手写 `"staff"`、`"memory.toml"`
//! 之类的字面量；员工名和 project-key 在拼路径前校验，杜绝 `../` 穿越。

use crate::error::{Error, Result};
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};

/// 员工名的最大长度（PLAN §3.3：`^[a-z][a-z0-9_-]{0,15}$`）。
pub const STAFF_NAME_MAX: usize = 16;

/// 已通过校验的员工名。拿到它就说明可以安全地拼进路径。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StaffName(String);

impl StaffName {
    pub fn parse(name: &str) -> Result<Self> {
        if is_valid_staff_name(name) {
            Ok(StaffName(name.to_owned()))
        } else {
            Err(Error::invalid(
                format!("invalid staff name {name:?}"),
                format!(
                    "staff names must start with a lowercase letter, contain only lowercase letters, digits, - and _, be at most {STAFF_NAME_MAX} characters long, e.g. fe-dev"
                ),
            ))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for StaffName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for StaffName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

pub fn is_valid_staff_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    name.len() <= STAFF_NAME_MAX
        && first.is_ascii_lowercase()
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// project-key 只允许 `[A-Za-z0-9._-]`，且不能是 `.` / `..`，保证它只是一个文件名。
pub fn is_valid_project_key(key: &str) -> bool {
    !key.is_empty()
        && key != "."
        && key != ".."
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// 数据目录。`root` 一定是绝对路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrewHome {
    root: PathBuf,
}

impl CrewHome {
    /// 按进程环境定位：`CREW_HOME` 优先，否则 `<用户 home>/.crew`。
    pub fn from_env() -> Result<Self> {
        let env = std::env::var_os("CREW_HOME");
        Self::resolve(env.as_deref(), std::env::home_dir().as_deref())
    }

    /// 纯函数版本，便于测试：`crew_home_env` 是 `CREW_HOME` 的值，`user_home` 是用户 home。
    /// 空的 `CREW_HOME` 当作未设置。
    pub fn resolve(crew_home_env: Option<&OsStr>, user_home: Option<&Path>) -> Result<Self> {
        match crew_home_env.filter(|v| !v.is_empty()) {
            Some(dir) => Self::at(dir),
            None => match user_home {
                Some(home) => Self::at(home.join(".crew")),
                None => Err(Error::invalid(
                    "cannot find the user home directory, so the crew data directory cannot be located",
                    "set CREW_HOME to the data directory, e.g. CREW_HOME=$HOME/.crew",
                )),
            },
        }
    }

    /// 以给定目录为数据目录；相对路径按当前目录转成绝对路径（不要求目录已存在）。
    pub fn at(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        let root = std::path::absolute(root).map_err(|e| {
            Error::io(
                "resolve data directory",
                root,
                e,
                "check that CREW_HOME is a valid path, or use an absolute path",
            )
        })?;
        Ok(CrewHome { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 相对 `CREW_HOME` 的写法，分量之间一律用 `/`（`staff/fe-dev/profile.toml`）：这是给人和
    /// agent 看的标识，原生 Windows 上也和文档、`--json` 的约定一致。不在 `CREW_HOME` 下时原样返回。
    pub fn relative(&self, path: &Path) -> String {
        match path.strip_prefix(&self.root) {
            Ok(rel) => rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/"),
            Err(_) => path.display().to_string(),
        }
    }

    /// `config.toml`：全局设置（可选文件）。
    pub fn config_toml(&self) -> PathBuf {
        self.root.join("config.toml")
    }

    /// `protocol.md`：可选的成员规程覆盖文件；存在时整体替换内置规程（Q2）。
    pub fn protocol_md(&self) -> PathBuf {
        self.root.join("protocol.md")
    }

    /// `staff/`：所有员工目录的父目录。
    pub fn staff_root(&self) -> PathBuf {
        self.root.join("staff")
    }

    /// `archive/staff/`：归档员工的目录，每个员工一个 `<name>-<YYYYmmdd-HHMMSS>/`（PLAN §4.7）。
    /// `crew staff`、`crew lint` 只扫 `staff/`，归档后的员工不再出现。
    pub fn archive_staff_root(&self) -> PathBuf {
        self.root.join("archive").join("staff")
    }

    /// `cache/`：可随时删除重建的生成物（例如 claude 插件目录）。
    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    /// `cache/claude-plugin/<staff>/`：claude 上岗时生成的插件目录（PLAN §3.4）。
    pub fn claude_plugin_dir(&self, name: &StaffName) -> PathBuf {
        self.cache_dir().join("claude-plugin").join(name.as_str())
    }

    /// `cache/pi-extension/<staff>.js`：pi 上岗时生成的额外 MCP 扩展（PLAN §3.5）。
    pub fn pi_extension_file(&self, name: &StaffName) -> PathBuf {
        self.cache_dir()
            .join("pi-extension")
            .join(format!("{}.js", name.as_str()))
    }

    /// 某个员工的各文件路径。只拼路径，不检查是否存在。
    pub fn staff(&self, name: &StaffName) -> StaffPaths {
        StaffPaths {
            name: name.clone(),
            dir: self.staff_root().join(name.as_str()),
        }
    }

    /// `staff/` 下所有子目录名（按字典序），不校验名字是否合法——留给 lint 报告。
    /// `staff/` 不存在时返回空列表。
    pub fn staff_dir_names(&self) -> Result<Vec<String>> {
        let root = self.staff_root();
        let entries = match std::fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(Error::io("read", &root, e, "check permissions on staff/")),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry =
                entry.map_err(|e| Error::io("read", &root, e, "check permissions on staff/"))?;
            let is_dir = entry
                .file_type()
                .map_err(|e| Error::io("read", &entry.path(), e, "check permissions on that file"))?
                .is_dir();
            if is_dir {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        names.sort();
        Ok(names)
    }
}

/// 一个员工目录 `staff/<name>/` 下的路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffPaths {
    name: StaffName,
    dir: PathBuf,
}

impl StaffPaths {
    pub fn name(&self) -> &StaffName {
        &self.name
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn profile_toml(&self) -> PathBuf {
        self.dir.join("profile.toml")
    }

    pub fn profile_md(&self) -> PathBuf {
        self.dir.join("PROFILE.md")
    }

    pub fn memory_toml(&self) -> PathBuf {
        self.dir.join("memory.toml")
    }

    pub fn memory_log(&self) -> PathBuf {
        self.dir.join("memory.log")
    }

    /// `skills/`：员工私有 skill，每个子目录一个 skill（Q10：自动加载）。
    pub fn skills_dir(&self) -> PathBuf {
        self.dir.join("skills")
    }

    /// `mcp.toml`：员工私有的额外 MCP 服务器（PLAN §3.5：自动加载）。
    pub fn mcp_toml(&self) -> PathBuf {
        self.dir.join("mcp.toml")
    }

    pub fn handoffs_dir(&self) -> PathBuf {
        self.dir.join("handoffs")
    }

    /// `handoffs/<key>.md`
    pub fn handoff(&self, project_key: &str) -> Result<PathBuf> {
        Ok(self
            .handoffs_dir()
            .join(format!("{}.md", checked_key(project_key)?)))
    }

    /// `handoffs/<key>.prev.md`：写入新交接前轮转出来的旧版本。
    pub fn handoff_prev(&self, project_key: &str) -> Result<PathBuf> {
        Ok(self
            .handoffs_dir()
            .join(format!("{}.prev.md", checked_key(project_key)?)))
    }

    /// `.lock`：`StaffLock` 使用的锁文件。
    pub fn lock_file(&self) -> PathBuf {
        self.dir.join(".lock")
    }
}

fn checked_key(key: &str) -> Result<&str> {
    if is_valid_project_key(key) {
        Ok(key)
    } else {
        Err(Error::invalid(
            format!("invalid project-key {key:?}"),
            "project-key may only contain letters, digits and . _ -; the project module generates it from the project root, do not write it by hand",
        ))
    }
}

/// 用户 home 下的固定相对路径（`.agents/skills` 这类以 `/` 分隔的写法），按分量拼接：
/// 原生 Windows 上得到 `C:\Users\u\.agents\skills`，不混用分隔符（PLAN §4.11 第 10 项）。
pub fn under_user_home(user_home: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(user_home.to_path_buf(), |path, part| path.join(part))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::native;

    #[test]
    fn staff_name_rules() {
        for ok in ["a", "fe-dev", "a_1", "senior-be", "abcdefghijklmnop"] {
            assert!(StaffName::parse(ok).is_ok(), "{ok} should be valid");
        }
        let too_long = "abcdefghijklmnopq";
        assert_eq!(too_long.len(), 17);
        for bad in [
            "A", "1a", "a/b", too_long, "", "-a", "a b", "a.b", "..", "fé",
        ] {
            let err = StaffName::parse(bad).expect_err(bad);
            assert_eq!(err.kind(), crate::ErrorKind::Invalid);
            assert!(!err.hint().is_empty());
        }
    }

    #[test]
    #[cfg(unix)]
    fn crew_home_env_overrides_default() {
        let user_home = Path::new("/home/u");
        let env = OsStr::new("/data/crew");
        let home = CrewHome::resolve(Some(env), Some(user_home)).unwrap();
        assert_eq!(home.root(), Path::new("/data/crew"));

        let home = CrewHome::resolve(None, Some(user_home)).unwrap();
        assert_eq!(home.root(), Path::new("/home/u/.crew"));

        let home = CrewHome::resolve(Some(OsStr::new("")), Some(user_home)).unwrap();
        assert_eq!(home.root(), Path::new("/home/u/.crew"));

        let err = CrewHome::resolve(None, None).unwrap_err();
        assert!(err.hint().contains("CREW_HOME"));
    }

    #[test]
    fn relative_crew_home_becomes_absolute() {
        let home = CrewHome::resolve(Some(OsStr::new("rel/crew")), None).unwrap();
        assert!(home.root().is_absolute());
        assert!(home.root().ends_with("rel/crew"));
    }

    /// 原生 Windows：默认数据目录是 `%USERPROFILE%\\.crew`（`std::env::home_dir()` 读 `USERPROFILE`）。
    #[test]
    #[cfg(windows)]
    fn crew_home_env_overrides_default() {
        let user_home = Path::new(r"C:\Users\u");
        let home = CrewHome::resolve(Some(OsStr::new(r"D:\data\crew")), Some(user_home)).unwrap();
        assert_eq!(home.root(), Path::new(r"D:\data\crew"));

        let home = CrewHome::resolve(None, Some(user_home)).unwrap();
        assert_eq!(home.root(), Path::new(r"C:\Users\u\.crew"));

        let home = CrewHome::resolve(Some(OsStr::new("")), Some(user_home)).unwrap();
        assert_eq!(home.root(), Path::new(r"C:\Users\u\.crew"));

        let err = CrewHome::resolve(None, None).unwrap_err();
        assert!(err.hint().contains("CREW_HOME"));
    }

    #[test]
    fn under_user_home_joins_by_component() {
        let path = under_user_home(&native("/home/u"), ".pi/agent/skills");
        assert_eq!(path, native("/home/u/.pi/agent/skills"));
        // 按字符串比较：Windows 上 Path 相等不区分分隔符，这里要锁定不混用。
        assert_eq!(
            path.display().to_string(),
            native("/home/u/.pi/agent/skills").display().to_string()
        );
    }

    #[test]
    fn relative_uses_forward_slash() {
        let home = CrewHome::at(std::env::temp_dir().join("c")).unwrap();
        let s = home.staff(&StaffName::parse("fe-dev").unwrap());
        assert_eq!(
            home.relative(&s.profile_toml()),
            "staff/fe-dev/profile.toml"
        );
        let outside = std::env::temp_dir().join("elsewhere");
        assert_eq!(home.relative(&outside), outside.display().to_string());
    }

    #[test]
    fn staff_paths_layout() {
        let home = CrewHome::at(native("/c")).unwrap();
        let s = home.staff(&StaffName::parse("fe-dev").unwrap());
        assert_eq!(s.dir(), native("/c/staff/fe-dev"));
        assert_eq!(s.profile_toml(), native("/c/staff/fe-dev/profile.toml"));
        assert_eq!(s.profile_md(), native("/c/staff/fe-dev/PROFILE.md"));
        assert_eq!(s.memory_toml(), native("/c/staff/fe-dev/memory.toml"));
        assert_eq!(s.memory_log(), native("/c/staff/fe-dev/memory.log"));
        assert_eq!(s.skills_dir(), native("/c/staff/fe-dev/skills"));
        assert_eq!(s.lock_file(), native("/c/staff/fe-dev/.lock"));
        assert_eq!(
            s.handoff("home-u-kanzo").unwrap(),
            native("/c/staff/fe-dev/handoffs/home-u-kanzo.md")
        );
        assert_eq!(
            s.handoff_prev("home-u-kanzo").unwrap(),
            native("/c/staff/fe-dev/handoffs/home-u-kanzo.prev.md")
        );
        assert_eq!(home.config_toml(), native("/c/config.toml"));
        assert_eq!(home.protocol_md(), native("/c/protocol.md"));
        assert_eq!(
            home.claude_plugin_dir(s.name()),
            native("/c/cache/claude-plugin/fe-dev")
        );
    }

    #[test]
    fn project_key_cannot_escape_handoffs_dir() {
        let home = CrewHome::at("/c").unwrap();
        let s = home.staff(&StaffName::parse("a").unwrap());
        for bad in ["", ".", "..", "a/b", "../x", "a b"] {
            assert!(s.handoff(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn staff_dir_names_lists_dirs_sorted() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        assert!(home.staff_dir_names().unwrap().is_empty());
        std::fs::create_dir_all(home.staff_root().join("zed")).unwrap();
        std::fs::create_dir_all(home.staff_root().join("amy")).unwrap();
        std::fs::write(home.staff_root().join("stray.txt"), "").unwrap();
        assert_eq!(home.staff_dir_names().unwrap(), ["amy", "zed"]);
    }
}
