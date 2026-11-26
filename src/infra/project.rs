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
            .map_err(|e| Error::io("resolve path", cwd, e, "use an absolute path and retry"))?;
        if !cwd.is_dir() {
            return Err(Error::not_found(
                format!("directory {} does not exist", cwd.display()),
                "check that --cwd or the current directory is correct",
            ));
        }
        match git_main_root(&cwd, configure)? {
            Some(root) => Ok(Self::build(cwd, root, true)),
            None => {
                // 规范化后再算 key，避免同一目录经软链或 `..` 得到不同的 key。
                let root = cwd
                    .canonicalize()
                    .map_err(|e| Error::io("resolve", &cwd, e, "check the path is accessible"))?;
                Ok(Self::build(cwd, root, false))
            }
        }
    }

    /// 直接用给定的 cwd 和项目根构造（不调用 git），供纯函数和测试使用。两者都应是绝对路径。
    pub fn new(cwd: impl Into<PathBuf>, root: impl Into<PathBuf>) -> Self {
        Self::build(cwd.into(), root.into(), true)
    }

    fn build(cwd: PathBuf, root: PathBuf, in_git: bool) -> Self {
        let cwd = native_root(&cwd);
        let root = native_root(&root);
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
                "crew: {} is not in a git repository; using the directory itself as the project root (project-key = {})",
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

/// 路径规则按哪个平台算（PLAN §3.3）。Windows 规则写成纯函数，Linux 上也能测。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Unix,
    Windows,
}

impl Platform {
    /// 当前编译目标的规则。
    pub const NATIVE: Platform = if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Unix
    };
}

/// 写入口的路径归一：存在的目录在 git 仓库里时取主仓库根（与 [`Project::root`] 同一规则），
/// 所以传 worktree 路径写下的记忆，在 worktree 删除后仍然生效。
/// 目录不存在或不在仓库里时退回规范化后的绝对路径，和改动前的写法一致。
pub fn root_for_write(path: &Path) -> Result<PathBuf> {
    let existing = resolve_existing(path)?;
    if !existing.is_dir() {
        return Ok(native_root(&existing));
    }
    Ok(Project::detect(&existing)?.root().to_path_buf())
}

/// 路径在 linked worktree 里时返回 `(worktree 根, 主仓库根)`。这种路径上的记忆在 worktree
/// 删除后不再生效，`crew lint` 用它在迁移前先列出来。主仓库里的路径、子模块返回 `None`。
pub(crate) fn linked_worktree(path: &Path) -> Result<Option<(PathBuf, PathBuf)>> {
    let existing = resolve_existing(path)?;
    if !existing.is_dir() {
        return Ok(None);
    }
    let Some(paths) = git_paths(&existing, |_| {})? else {
        return Ok(None);
    };
    let (Some(root), Some(toplevel)) = (main_root(&paths), paths.toplevel) else {
        return Ok(None);
    };
    let toplevel = native_root(&toplevel);
    let root = native_root(&root);
    if same_path(&toplevel, &root) {
        return Ok(None);
    }
    Ok(Some((toplevel, root)))
}

/// 绝对路径，目录存在时再规范化（去掉 `.`、`..` 和软链）。
fn resolve_existing(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)
        .map_err(|e| Error::io("resolve", path, e, "use an absolute path and retry"))?;
    Ok(absolute.canonicalize().unwrap_or(absolute))
}

/// 项目根的统一写法：unix 上原样返回；原生 Windows 上去掉 `\\?\` 前缀、分隔符用 `\`、
/// 盘符大写（git 给的 `C:/…` 和 `canonicalize` 给的 `\\?\C:\…` 得到同一个写法）。
pub fn native_root(path: &Path) -> PathBuf {
    root_on(Platform::NATIVE, path)
}

/// 同 [`native_root`]，平台由参数给出。
pub fn root_on(platform: Platform, path: &Path) -> PathBuf {
    match platform {
        Platform::Unix => path.to_path_buf(),
        Platform::Windows => PathBuf::from(windows_root(&path.to_string_lossy())),
    }
}

/// 项目根 → project-key（当前平台的规则）。
pub fn project_key(root: &Path) -> String {
    key_on(Platform::NATIVE, root)
}

/// 项目根 → project-key。unix：去掉开头的 `/`，每个路径分量里 `[A-Za-z0-9._]` 以外的字符换成 `_`，
/// 分量之间用 `-` 连接，不改大小写；根目录 `/` 没有分量，记为 `_`。
/// Windows：盘符记为一个分量（`C:` → `c`），UNC 以 `unc`、服务器、共享三个分量开头，
/// 整个 key 转成 ASCII 小写（NTFS 默认不区分大小写，同一目录必须同一个 key）。
pub fn key_on(platform: Platform, root: &Path) -> String {
    let parts: Vec<String> = match platform {
        Platform::Unix => root
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(key_part(&s.to_string_lossy())),
                Component::ParentDir => Some("..".to_owned()),
                _ => None,
            })
            .collect(),
        Platform::Windows => {
            let (prefix, rest) = windows_split(&windows_root(&root.to_string_lossy()));
            let head: Vec<String> = match prefix {
                WinPrefix::Drive(letter) => vec![letter.to_string()],
                WinPrefix::Unc(server, share) => {
                    vec!["unc".to_owned(), key_part(&server), key_part(&share)]
                }
                WinPrefix::None => Vec::new(),
            };
            head.into_iter()
                .chain(rest.iter().map(|part| key_part(part)))
                .map(|part| part.to_ascii_lowercase())
                .collect()
        }
    };
    if parts.is_empty() {
        "_".to_owned()
    } else {
        parts.join("-")
    }
}

fn key_part(part: &str) -> String {
    part.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

/// `dir` 等于模式路径或在它下面时匹配；模式里单独的 `*` 分量匹配该层任意一个目录名。
pub fn path_matches(pattern: &str, dir: &Path) -> bool {
    matches_on(Platform::NATIVE, pattern, dir)
}

/// 两个路径是否指同一个目录（只比写法，不访问文件系统）：Windows 上忽略 ASCII 大小写、
/// `/` 与 `\` 等价、去掉 `\\?\`；unix 上逐分量相等。
pub fn same_path(a: &Path, b: &Path) -> bool {
    same_path_on(Platform::NATIVE, a, b)
}

/// 同 [`same_path`]，平台由参数给出。
pub fn same_path_on(platform: Platform, a: &Path, b: &Path) -> bool {
    match platform {
        Platform::Unix => a == b,
        Platform::Windows => {
            let a = windows_parts(&a.to_string_lossy());
            let b = windows_parts(&b.to_string_lossy());
            a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.eq_ignore_ascii_case(y))
        }
    }
}

/// 同 [`path_matches`]，平台由参数给出。Windows 上两边先规范化，逐分量比较时忽略 ASCII 大小写。
pub fn matches_on(platform: Platform, pattern: &str, dir: &Path) -> bool {
    if platform == Platform::Windows {
        let pat = windows_parts(pattern);
        let cur = windows_parts(&dir.to_string_lossy());
        return pat.len() <= cur.len()
            && pat
                .iter()
                .zip(&cur)
                .all(|(p, c)| p == "*" || p.eq_ignore_ascii_case(c));
    }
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

/// Windows 路径开头的部分。
#[derive(Debug, PartialEq, Eq)]
enum WinPrefix {
    /// 小写的盘符。
    Drive(char),
    Unc(String, String),
    None,
}

/// 去掉 `\\?\`（`\\?\UNC\srv\share` → `\\srv\share`），`/` 换成 `\`，盘符大写。
fn windows_root(raw: &str) -> String {
    let unified = raw.replace('/', "\\");
    let plain = if let Some(rest) = unified.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = unified.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        unified
    };
    let mut chars = plain.chars();
    match (chars.next(), chars.next()) {
        (Some(letter), Some(':')) if letter.is_ascii_alphabetic() => {
            format!("{}{}", letter.to_ascii_uppercase(), &plain[1..])
        }
        _ => plain,
    }
}

/// 规范化后的 Windows 路径拆成开头部分和其余分量（去掉空分量和 `.`）。
fn windows_split(root: &str) -> (WinPrefix, Vec<String>) {
    let parts = |s: &str| -> Vec<String> {
        s.split('\\')
            .filter(|p| !p.is_empty() && *p != ".")
            .map(str::to_owned)
            .collect()
    };
    if let Some(rest) = root.strip_prefix(r"\\") {
        let mut all = parts(rest).into_iter();
        let server = all.next().unwrap_or_default();
        let share = all.next().unwrap_or_default();
        return (WinPrefix::Unc(server, share), all.collect());
    }
    let mut chars = root.chars();
    if let (Some(letter), Some(':')) = (chars.next(), chars.next())
        && letter.is_ascii_alphabetic()
    {
        return (
            WinPrefix::Drive(letter.to_ascii_lowercase()),
            parts(&root[2..]),
        );
    }
    (WinPrefix::None, parts(root))
}

/// 用于比较的分量序列：盘符记作 `c:`，UNC 记作 `\\srv\share`。
fn windows_parts(raw: &str) -> Vec<String> {
    let (prefix, rest) = windows_split(&windows_root(raw));
    let head = match prefix {
        WinPrefix::Drive(letter) => Some(format!("{letter}:")),
        WinPrefix::Unc(server, share) => Some(format!(r"\\{server}\{share}")),
        WinPrefix::None => None,
    };
    head.into_iter().chain(rest).collect()
}

/// 返回主仓库根；不在 git 仓库里返回 `None`。
fn git_main_root(cwd: &Path, configure: impl FnOnce(&mut Command)) -> Result<Option<PathBuf>> {
    let Some(paths) = git_paths(cwd, configure)? else {
        return Ok(None);
    };
    match main_root(&paths) {
        Some(root) => Ok(Some(root)),
        None => Err(Error::external(
            format!(
                "cannot determine the project root of {} from git rev-parse output",
                cwd.display()
            ),
            "run inside a repository working tree (a bare repository has none)",
        )),
    }
}

/// `git rev-parse` 给出的公共 git 目录与工作树根；不在仓库里时整体为 `None`。
struct GitPaths {
    common_dir: Option<PathBuf>,
    toplevel: Option<PathBuf>,
}

/// 主仓库根：普通仓库和 worktree 的 common dir 是 `<主仓库根>/.git`；子模块的在超级仓库的
/// `.git/modules/…` 下，上一级不是工作树，这时退回当前工作树的根。
fn main_root(paths: &GitPaths) -> Option<PathBuf> {
    match (&paths.common_dir, &paths.toplevel) {
        (Some(common), _) if common.file_name().is_some_and(|n| n == ".git") => {
            common.parent().map(Path::to_path_buf)
        }
        (_, Some(top)) => Some(top.clone()),
        _ => None,
    }
}

fn git_paths(cwd: &Path, configure: impl FnOnce(&mut Command)) -> Result<Option<GitPaths>> {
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
            format!("cannot run git: {e}"),
            "check that git is installed and on PATH; crew uses it to find the project root",
        )
        .with_source(e)
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("not a git repository") {
            return Ok(None);
        }
        return Err(Error::external(
            format!(
                "git rev-parse failed in {}: {}",
                cwd.display(),
                stderr.trim()
            ),
            "fix what git reports (e.g. safe.directory), or switch to a directory outside that repository",
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut lines = stdout.lines();
    Ok(Some(GitPaths {
        common_dir: lines.next().map(PathBuf::from),
        toplevel: lines.next().map(PathBuf::from),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    /// 隔离用户和系统的 git 配置，并且不让 git 越过临时目录向上找仓库。
    ///
    /// 先清掉从测试进程继承的 `GIT_*`：`git rebase -x` 之类会导出 `GIT_DIR`，不清掉的话
    /// 下面的 `git init` 会作用到调用方的真仓库。
    fn isolate(cmd: &mut Command, tmp: &Path) {
        for (key, _) in std::env::vars_os() {
            if is_git_var(&key) {
                cmd.env_remove(&key);
            }
        }
        cmd.env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("HOME", tmp)
            .env("GIT_CEILING_DIRECTORIES", tmp.parent().unwrap_or(tmp))
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.invalid");
    }

    /// 环境变量名是否属于 git 的 `GIT_*` 家族。Windows 的环境变量名不区分大小写。
    fn is_git_var(key: &OsStr) -> bool {
        let key = key.to_string_lossy();
        if cfg!(windows) {
            key.to_ascii_lowercase().starts_with("git_")
        } else {
            key.starts_with("GIT_")
        }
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
        // unix 规则：所有平台上都按参数测，原生 Windows 的规则见 windows_key_drive_unc_and_case。
        assert_eq!(
            key_on(Platform::Unix, Path::new("/home/p3g4s/habimotion")),
            "home-p3g4s-habimotion"
        );
        assert_eq!(key_on(Platform::Unix, Path::new("/a/b c/d")), "a-b_c-d");
        assert_eq!(key_on(Platform::Unix, Path::new("/a/B.c_d/é")), "a-B.c_d-_");
        assert_eq!(key_on(Platform::Unix, Path::new("/a/b-c")), "a-b_c");
        assert_eq!(key_on(Platform::Unix, Path::new("/")), "_");
        for p in ["/home/u/x", "/a/b c/d", "/", "/a/..b/~"] {
            assert!(
                crate::infra::home::is_valid_project_key(&key_on(Platform::Unix, Path::new(p))),
                "{p}"
            );
        }
    }

    #[test]
    fn windows_key_drive_unc_and_case() {
        let key = |p: &str| key_on(Platform::Windows, Path::new(p));
        assert_eq!(key(r"C:\Users\u\my app"), "c-users-u-my_app");
        assert_eq!(key(r"c:\users\U\My App"), "c-users-u-my_app");
        assert_eq!(key("C:/Users/u/my app"), "c-users-u-my_app");
        assert_eq!(key(r"\\?\C:\Users\u\my app"), "c-users-u-my_app");
        assert_eq!(key(r"D:\"), "d");
        assert_eq!(key(r"D:\Users\u\my app"), "d-users-u-my_app");
        assert_eq!(key(r"\\srv\share\x"), "unc-srv-share-x");
        assert_eq!(key(r"\\?\UNC\srv\share\x"), "unc-srv-share-x");
        assert_eq!(key("//Srv/Share/x"), "unc-srv-share-x");
        for p in [r"C:\Users\u\é", r"D:\", r"\\srv\share", r"C:\a\..b\~"] {
            assert!(crate::infra::home::is_valid_project_key(&key(p)), "{p}");
        }
        // unix 规则不变。
        assert_eq!(key_on(Platform::Unix, Path::new("/home/U/x")), "home-U-x");
    }

    #[test]
    fn windows_paths_match_ignoring_case_and_separator() {
        let m = |pat: &str, dir: &str| matches_on(Platform::Windows, pat, Path::new(dir));
        assert!(m(r"C:\Users\u\app", r"C:\Users\u\app"));
        assert!(m("c:/users/U/APP", r"C:\Users\u\app\src"));
        assert!(m(r"C:\Users\u\app", r"\\?\C:\Users\u\app"));
        assert!(m("C:/a/*", r"C:\a\x\y"));
        assert!(m(r"c:\a\*", r"C:\A\x"));
        assert!(!m("C:/a/*", r"C:\a"));
        assert!(!m(r"C:\a\b", r"C:\a\bc"));
        assert!(!m(r"C:\a", r"D:\a"));
        assert!(!m("/a", r"C:\a"));
        assert!(m(r"\\srv\share\x", r"\\?\UNC\SRV\share\x\y"));
        let same = |a: &str, b: &str| same_path_on(Platform::Windows, Path::new(a), Path::new(b));
        assert!(same(r"c:\users\U\App", r"C:\Users\u\app"));
        assert!(same(r"\\?\C:\a\", "C:/a"));
        assert!(!same(r"C:\a", r"C:\a\b"));
        // unix 仍区分大小写。
        assert!(!matches_on(Platform::Unix, "/A", Path::new("/a")));
        assert!(!same_path_on(
            Platform::Unix,
            Path::new("/A"),
            Path::new("/a")
        ));
    }

    #[test]
    fn windows_root_strips_verbatim_prefix() {
        let root = |p: &str| root_on(Platform::Windows, Path::new(p));
        assert_eq!(
            root(r"\\?\C:\Users\u\app"),
            PathBuf::from(r"C:\Users\u\app")
        );
        assert_eq!(root("c:/Users/u/app"), PathBuf::from(r"C:\Users\u\app"));
        assert_eq!(
            root(r"\\?\UNC\srv\share\x"),
            PathBuf::from(r"\\srv\share\x")
        );
        assert_eq!(root(r"D:\"), PathBuf::from(r"D:\"));
        assert_eq!(
            root_on(Platform::Unix, Path::new("/home/u/app")),
            PathBuf::from("/home/u/app")
        );
    }

    #[test]
    fn git_var_family_is_recognised() {
        assert!(is_git_var(OsStr::new("GIT_DIR")));
        assert!(is_git_var(OsStr::new("GIT_CONFIG_GLOBAL")));
        assert!(!is_git_var(OsStr::new("GIT")));
        assert!(!is_git_var(OsStr::new("PATH")));
        #[cfg(windows)]
        assert!(is_git_var(OsStr::new("git_dir")));
    }

    #[test]
    fn worktree_shares_main_key() {
        let tmp = tempfile::tempdir().unwrap();
        let tmp = native_root(&tmp.path().canonicalize().unwrap());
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
    fn write_root_is_main_root_only_inside_a_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let tmp = native_root(&tmp.path().canonicalize().unwrap());
        let plain = tmp.join("plain dir");
        std::fs::create_dir(&plain).unwrap();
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
        std::fs::create_dir_all(wt.join("sub")).unwrap();

        // 仓库里的任何目录（主仓库、子目录、worktree）都归一到主仓库根。
        assert_eq!(root_for_write(&repo).unwrap(), repo);
        assert_eq!(root_for_write(&repo.join("sub")).unwrap(), repo);
        assert_eq!(root_for_write(&wt).unwrap(), repo);
        assert_eq!(root_for_write(&wt.join("sub")).unwrap(), repo);
        // 不是仓库的目录、不存在的目录保持原来的写法。
        assert_eq!(root_for_write(&plain).unwrap(), plain);
        let gone = tmp.join("gone");
        assert_eq!(root_for_write(&gone).unwrap(), gone);
    }

    #[test]
    fn linked_worktree_finds_main_root() {
        let tmp = tempfile::tempdir().unwrap();
        let tmp = native_root(&tmp.path().canonicalize().unwrap());
        let plain = tmp.join("plain dir");
        std::fs::create_dir(&plain).unwrap();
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

        assert_eq!(
            linked_worktree(&wt).unwrap(),
            Some((wt.clone(), repo.clone()))
        );
        // 主仓库本身、主仓库里的子目录都不是 worktree。
        assert_eq!(linked_worktree(&repo).unwrap(), None);
        assert_eq!(linked_worktree(&repo.join("sub")).unwrap(), None);
        assert_eq!(linked_worktree(&plain).unwrap(), None);
        assert_eq!(linked_worktree(&tmp.join("gone")).unwrap(), None);
    }

    #[test]
    fn non_git_dir_uses_cwd() {
        let tmp = tempfile::tempdir().unwrap();
        let tmp = native_root(&tmp.path().canonicalize().unwrap());
        let dir = tmp.join("plain dir");
        std::fs::create_dir(&dir).unwrap();
        let p = detect(&tmp, &dir);
        assert!(!p.in_git());
        assert_eq!(p.root(), dir);
        assert_eq!(p.cwd(), dir);
        assert_eq!(p.key(), project_key(&dir));
        let warning = p.warning().unwrap();
        assert!(warning.contains("is not in a git repository"), "{warning}");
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
