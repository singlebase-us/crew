//! 当前项目：工作目录、项目根、project-key，以及项目路径匹配。
//!
//! 项目根取主仓库根（Q1）：`git rev-parse --git-common-dir` 的上一级，
//! 所以同一仓库的各个 worktree 共用一个 key、一份交接和一套项目记忆。

use crate::error::{Error, Result};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    cwd: PathBuf,
    root: PathBuf,
    key: String,
    in_git: bool,
}

impl Project {
    /// 按 `cwd` 识别项目。在 git 仓库里时项目根是主仓库根；不在时用 `cwd` 本身，
    /// 调用方应把 [`Project::warning`] 写到 stderr。git 找不到或执行失败返回 `External`。
    pub fn detect(cwd: &Path) -> Result<Self> {
        Self::detect_with(cwd, |_| {})
    }

    /// 同 [`Project::detect`]，`configure` 可以调整 git 子进程（测试用来隔离用户的 git 配置）。
    pub fn detect_with(cwd: &Path, configure: impl FnOnce(&mut Command)) -> Result<Self> {
        let cwd = std::path::absolute(cwd)
            .map_err(|e| Error::io("解析路径", cwd, e, "改用绝对路径后重试"))?;
        if !cwd.is_dir() {
            return Err(Error::not_found(
                format!("目录 {} 不存在", cwd.display()),
                "检查 --cwd 或当前目录是否正确",
            ));
        }
        match git_main_root(&cwd, configure)? {
            Some(root) => Ok(Self::build(cwd, root, true)),
            None => {
                // 规范化后再算 key，避免同一目录经软链或 `..` 得到不同的 key。
                let root = cwd
                    .canonicalize()
                    .map_err(|e| Error::io("解析路径", &cwd, e, "检查目录是否存在且可访问"))?;
                Ok(Self::build(cwd, root, false))
            }
        }
    }

    /// 直接用给定的 cwd 和项目根构造（不调用 git），供纯函数和测试使用。两者都应是绝对路径。
    pub fn new(cwd: impl Into<PathBuf>, root: impl Into<PathBuf>) -> Self {
        Self::build(cwd.into(), root.into(), true)
    }

    fn build(cwd: PathBuf, root: PathBuf, in_git: bool) -> Self {
        let key = project_key(&root);
        Project {
            cwd,
            root,
            key,
            in_git,
        }
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// 项目根：主仓库根；不在 git 仓库里时是 cwd。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 交接文件名、hc label 用的 key，一定能通过 `home::is_valid_project_key`。
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn in_git(&self) -> bool {
        self.in_git
    }

    /// 不在 git 仓库时给调用方写到 stderr 的警告。
    pub fn warning(&self) -> Option<String> {
        (!self.in_git).then(|| {
            format!(
                "crew: {} 不在 git 仓库里，按该目录本身作为项目根（project-key = {}）",
                self.cwd.display(),
                self.key
            )
        })
    }

    /// 项目路径模式是否覆盖当前项目：cwd 或项目根命中任一个即可（Q1），
    /// 所以只写了主仓库路径的条目在 worktree 里也生效。
    pub fn matches(&self, pattern: &str) -> bool {
        path_matches(pattern, &self.cwd) || path_matches(pattern, &self.root)
    }
}

/// 项目根 → project-key：去掉开头的 `/`，每个路径分量里 `[A-Za-z0-9._]` 以外的字符换成 `_`，
/// 分量之间用 `-` 连接，不改大小写。根目录 `/` 没有分量，记为 `_`。
pub fn project_key(root: &Path) -> String {
    let parts: Vec<String> = root
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(
                s.to_string_lossy()
                    .chars()
                    .map(|ch| {
                        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' {
                            ch
                        } else {
                            '_'
                        }
                    })
                    .collect(),
            ),
            Component::ParentDir => Some("..".to_owned()),
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        "_".to_owned()
    } else {
        parts.join("-")
    }
}

/// `dir` 等于模式路径或在它下面时匹配；模式里单独的 `*` 分量匹配该层任意一个目录名。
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

/// 返回主仓库根；不在 git 仓库里返回 `None`。
fn git_main_root(cwd: &Path, configure: impl FnOnce(&mut Command)) -> Result<Option<PathBuf>> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(cwd)
        .args([
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
            "--show-toplevel",
        ])
        // 按 cwd 判断，不受外层 git 钩子等设置的仓库变量影响；固定英文输出以便识别“不是仓库”。
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env("LC_ALL", "C");
    configure(&mut cmd);
    let out = cmd.output().map_err(|e| {
        Error::external(
            format!("无法执行 git：{e}"),
            "确认 git 已安装且在 PATH 上；crew 用它确定项目根",
        )
        .with_source(e)
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("not a git repository") {
            return Ok(None);
        }
        return Err(Error::external(
            format!("git rev-parse 在 {} 失败：{}", cwd.display(), stderr.trim()),
            "按 git 的报错处理（例如 safe.directory），或换到不在该仓库里的目录",
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut lines = stdout.lines();
    let common_dir = lines.next().map(PathBuf::from);
    let toplevel = lines.next().map(PathBuf::from);
    // 普通仓库和 worktree 的 common dir 是 `<主仓库根>/.git`；子模块的在超级仓库的
    // `.git/modules/…` 下，上一级不是工作树，这时退回当前工作树的根。
    let root = match (common_dir, toplevel) {
        (Some(common), _) if common.file_name().is_some_and(|n| n == ".git") => {
            common.parent().map(Path::to_path_buf)
        }
        (_, Some(top)) => Some(top),
        _ => None,
    };
    match root {
        Some(root) => Ok(Some(root)),
        None => Err(Error::external(
            format!("无法从 git rev-parse 的输出确定 {} 的项目根", cwd.display()),
            "在仓库的工作树里运行（裸仓库没有工作树）",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 隔离用户和系统的 git 配置，并且不让 git 越过临时目录向上找仓库。
    fn isolate(cmd: &mut Command, tmp: &Path) {
        cmd.env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("HOME", tmp)
            .env("GIT_CEILING_DIRECTORIES", tmp.parent().unwrap_or(tmp))
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.invalid");
    }

    fn git(tmp: &Path, dir: &Path, args: &[&str]) {
        let mut cmd = Command::new("git");
        cmd.args(args).current_dir(dir);
        isolate(&mut cmd, tmp);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn detect(tmp: &Path, cwd: &Path) -> Project {
        Project::detect_with(cwd, |cmd| isolate(cmd, tmp)).unwrap()
    }

    #[test]
    fn key_normalization() {
        assert_eq!(
            project_key(Path::new("/home/p3g4s/habimotion")),
            "home-p3g4s-habimotion"
        );
        assert_eq!(project_key(Path::new("/a/b c/d")), "a-b_c-d");
        assert_eq!(project_key(Path::new("/a/B.c_d/é")), "a-B.c_d-_");
        assert_eq!(project_key(Path::new("/a/b-c")), "a-b_c");
        assert_eq!(project_key(Path::new("/")), "_");
        for p in ["/home/u/x", "/a/b c/d", "/", "/a/..b/~"] {
            assert!(
                crate::home::is_valid_project_key(&project_key(Path::new(p))),
                "{p}"
            );
        }
    }

    #[test]
    fn worktree_shares_main_key() {
        let tmp = tempfile::tempdir().unwrap();
        let tmp = tmp.path().canonicalize().unwrap();
        let repo = tmp.join("repo");
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        git(&tmp, &repo, &["init", "-q", "-b", "main"]);
        git(
            &tmp,
            &repo,
            &["commit", "-q", "--allow-empty", "-m", "init"],
        );
        let wt = tmp.join("repo-wt/feat");
        git(
            &tmp,
            &repo,
            &["worktree", "add", "-q", "-b", "feat", wt.to_str().unwrap()],
        );

        let main = detect(&tmp, &repo.join("sub"));
        let side = detect(&tmp, &wt);
        assert!(main.in_git() && side.in_git());
        assert_eq!(main.root(), repo);
        assert_eq!(side.root(), repo);
        assert_eq!(main.key(), side.key());
        assert_eq!(main.key(), project_key(&repo));
        assert_eq!(side.cwd(), wt);
        assert!(main.warning().is_none());
    }

    #[test]
    fn non_git_dir_uses_cwd() {
        let tmp = tempfile::tempdir().unwrap();
        let tmp = tmp.path().canonicalize().unwrap();
        let dir = tmp.join("plain dir");
        std::fs::create_dir(&dir).unwrap();
        let p = detect(&tmp, &dir);
        assert!(!p.in_git());
        assert_eq!(p.root(), dir);
        assert_eq!(p.cwd(), dir);
        assert_eq!(p.key(), project_key(&dir));
        let warning = p.warning().unwrap();
        assert!(warning.contains("不在 git 仓库"), "{warning}");
    }

    #[test]
    fn missing_dir_is_not_found() {
        let tmp = tempfile::tempdir().unwrap();
        let err = Project::detect(&tmp.path().join("nope")).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::NotFound);
    }

    #[test]
    fn path_matches_prefix_and_wildcard() {
        assert!(path_matches("/a/b", Path::new("/a/b")));
        assert!(path_matches("/a/b", Path::new("/a/b/c")));
        assert!(!path_matches("/a/b", Path::new("/a/bc")));
        assert!(!path_matches("/a/b", Path::new("/a")));
        assert!(path_matches("/a/*/c", Path::new("/a/x/c/d")));
        assert!(!path_matches("/a/*/c", Path::new("/a/x")));
    }

    #[test]
    fn matches_checks_cwd_and_root() {
        let p = Project::new("/home/u/app-wt/feat/src", "/home/u/app");
        assert!(p.matches("/home/u/app"));
        assert!(p.matches("/home/u/app-wt/feat"));
        assert!(p.matches("/home/u/app-wt/*"));
        assert!(!p.matches("/home/u/other"));
    }
}
