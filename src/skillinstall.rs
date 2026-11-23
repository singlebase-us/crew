//! 把 crew 自带的 skill 装进 agent 的用户级 skill 目录（DESIGN 第 18 条、PLAN §4.13）。
//!
//! 按安装目录装，不按 agent 装：pi、codex 共用 `~/.agents/skills`，claude 用 `~/.claude/skills`。
//! 只动带 crew 标记（`.crew-skill.json`）且内容没被改过的目录；软链、没有标记的目录、改过的副本
//! 一律不碰。状态判断（[`classify`]）是纯函数，读盘只在 [`inspect`] 里，写盘只经 `fsutil`。

use crate::agent::AgentKind;
use crate::bundled::{self, BundledSkill};
use crate::error::{Error, Result};
use crate::fsutil;
use crate::host::Host;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 每个装好的 skill 目录里的标记文件名。
pub const MARKER: &str = ".crew-skill.json";
/// 当前写出的标记格式版本。
pub const SCHEMA: u64 = 1;
/// skillshare 在目标目录里记它管理哪些 skill 的清单（只读，不改它）。
const SKILLSHARE_MANIFEST: &str = ".skillshare-manifest.json";
/// 残留暂存目录要放多久才清理。安装只要几毫秒；不立刻清，免得一次刷新状态删掉另一个进程
/// 正在用的暂存目录。
const STAGING_MIN_AGE: Duration = Duration::from_secs(60);

/// 一次操作需要的外部输入，由壳从进程环境构造，测试直接构造临时目录。
#[derive(Debug, Clone)]
pub struct InstallEnv {
    /// 用户 home：Linux、macOS、WSL 是 `$HOME`，原生 Windows 是 `%USERPROFILE%`。
    pub user_home: PathBuf,
    /// 调用方的 PATH，用来检测 agent。
    pub path_env: Option<OsString>,
    pub host: Host,
}

impl InstallEnv {
    /// 从当前进程构造：`std::env::home_dir()`、`PATH`、[`crate::host::current`]。
    pub fn from_process() -> Result<Self> {
        let user_home = std::env::home_dir().ok_or_else(|| {
            Error::invalid(
                "找不到用户 home 目录，不知道 skill 该装到哪里",
                if cfg!(windows) {
                    "设置 USERPROFILE 后重试"
                } else {
                    "设置 HOME 后重试"
                },
            )
        })?;
        let user_home = std::path::absolute(&user_home)
            .map_err(|e| Error::io("解析路径", &user_home, e, "把 HOME 设成绝对路径"))?;
        Ok(InstallEnv {
            host: crate::host::current(&user_home),
            path_env: std::env::var_os("PATH"),
            user_home,
        })
    }
}

/// 一个「自带 skill × 安装目录」的状态（PLAN §4.13「状态」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// 目标不存在，其他扫描目录也没有同名。
    Missing,
    /// 目标不存在，同组 agent 的其他扫描目录有同名：拒绝安装。
    Duplicate,
    /// 已装最新。
    Current,
    /// 可升级。
    Outdated,
    /// 新版本 crew 装的（版本更高或标记格式更新）：不降级。
    Newer,
    /// crew 装的，但之后被改过：不覆盖、不删除。
    Modified,
    /// 被其他来源占用：不覆盖、不删除。
    Foreign,
}

impl Status {
    /// 网页、人读输出里的说法。
    pub fn label(self) -> &'static str {
        match self {
            Status::Missing => "未装",
            Status::Duplicate => "别处已有同名",
            Status::Current => "已装最新",
            Status::Outdated => "可升级",
            Status::Newer => "已装更新的版本",
            Status::Modified => "被改过",
            Status::Foreign => "被其他来源占用",
        }
    }

    /// 目录里有 crew 标记：不带 `--agent` 的卸载只处理这些。
    pub fn has_marker(self) -> bool {
        matches!(
            self,
            Status::Current | Status::Outdated | Status::Newer | Status::Modified
        )
    }
}

/// `foreign` 时目标被谁占着。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OccupiedBy {
    /// 软链，且安装目录里 skillshare 的清单说它管这个名字。
    Skillshare,
    Symlink,
    Dir,
    File,
}

impl OccupiedBy {
    pub fn as_str(self) -> &'static str {
        match self {
            OccupiedBy::Skillshare => "skillshare",
            OccupiedBy::Symlink => "symlink",
            OccupiedBy::Dir => "dir",
            OccupiedBy::File => "file",
        }
    }
}

/// agent 是怎么检测到的。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    /// 覆盖变量或 PATH 上找得到二进制。
    Path,
    /// 配置目录存在。
    Dir,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentStatus {
    pub name: &'static str,
    pub detected: bool,
    pub via: Option<Via>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TargetStatus {
    /// 安装目录，如 `/home/u/.agents/skills`。
    pub dir: PathBuf,
    /// skill 的目标路径 `<dir>/<name>`。
    pub path: PathBuf,
    /// 读这个安装目录的 agent。
    pub agents: Vec<&'static str>,
    /// 其中至少一个 agent 被检测到：一键安装的目标。
    pub detected: bool,
    pub status: Status,
    /// 标记里的版本（有标记时）。
    pub installed_version: Option<String>,
    pub occupied_by: Option<OccupiedBy>,
    pub link_target: Option<PathBuf>,
    /// 同组 agent 的其他扫描目录里的同名条目。
    pub duplicate_of: Option<PathBuf>,
    /// `duplicate`、`modified`、`foreign` 时告诉用户怎么办。
    pub hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillStatus {
    pub name: &'static str,
    pub version: &'static str,
    pub hash: String,
    pub targets: Vec<TargetStatus>,
}

/// `crew skills status --json` 的结构。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub host: Host,
    pub agents: Vec<AgentStatus>,
    pub skills: Vec<SkillStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Installed,
    Upgraded,
    Unchanged,
    Skipped,
    Refused,
    Removed,
    Absent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActionResult {
    pub skill: &'static str,
    pub path: PathBuf,
    pub agents: Vec<&'static str>,
    pub action: Action,
    /// 操作之后的状态。
    pub status: Status,
    pub error: Option<String>,
    pub hint: Option<String>,
}

/// `crew skills install|uninstall --json` 的结构。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub host: Host,
    pub results: Vec<ActionResult>,
    /// 给人看的提醒（写 stderr），不进 JSON：例如显式指定的 agent 没检测到。
    #[serde(skip)]
    pub warnings: Vec<String>,
}

impl Outcome {
    /// 有目标被拒绝或失败：CLI 据此 exit 1。
    pub fn any_refused(&self) -> bool {
        self.results.iter().any(|r| r.action == Action::Refused)
    }
}

/// 标记文件（schema 1）。读的时候忽略未知字段，以后加字段不让旧 crew 误判。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub schema: u64,
    pub name: String,
    pub version: String,
    pub hash: String,
    /// crew 写进去的文件，`/` 分隔的相对路径，不含标记本身。
    pub files: Vec<String>,
    pub crew_version: String,
    pub installed_at: String,
}

/// 读标记的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkerRead {
    Missing,
    /// 解析不了、字段缺失或不合法、名字对不上：当作外来内容。
    Invalid,
    /// `schema` 大于 [`SCHEMA`]：新版本 crew 装的，内容规则未知。
    Future {
        version: Option<String>,
    },
    Valid(Marker),
}

/// 解析标记。`name` 是它所在目录的 skill 名，对不上就不算 crew 给这个目录写的标记。
pub fn parse_marker(bytes: &[u8], name: &str) -> MarkerRead {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return MarkerRead::Invalid;
    };
    let Some(schema) = value.get("schema").and_then(serde_json::Value::as_u64) else {
        return MarkerRead::Invalid;
    };
    if schema > SCHEMA {
        let version = value
            .get("version")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        return MarkerRead::Future { version };
    }
    match serde_json::from_value::<Marker>(value) {
        Ok(marker) if marker.schema == SCHEMA && marker.name == name && files_ok(&marker.files) => {
            MarkerRead::Valid(marker)
        }
        _ => MarkerRead::Invalid,
    }
}

/// 标记里的文件路径只能指向 skill 目录里面：不让一份伪造的标记把读取或哈希引到别处。
fn files_ok(files: &[String]) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    files.iter().all(|f| {
        f != MARKER
            && seen.insert(f.as_str())
            && f.split('/')
                .all(|c| !c.is_empty() && c != "." && c != ".." && !c.contains(['\\', ':', '\0']))
    })
}

/// 目标位置上实际有什么（[`inspect`] 读盘得到，[`classify`] 的输入）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Absent,
    Symlink {
        target: PathBuf,
        /// 安装目录里 skillshare 的清单把这个名字列为它管理的。
        skillshare: bool,
    },
    /// 普通文件或其他非目录条目。
    File,
    Dir {
        marker: MarkerRead,
        /// 目录里（除标记外）的普通文件恰好是标记的 `files`、没有软链时，这些文件的内容哈希
        /// （[`bundled::content_hash`]）；否则 `None`。
        content_hash: Option<String>,
    },
}

/// [`classify`] 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classified {
    pub status: Status,
    pub installed_version: Option<String>,
    pub occupied_by: Option<OccupiedBy>,
    pub link_target: Option<PathBuf>,
    pub duplicate_of: Option<PathBuf>,
    /// 可以卸载：带 schema 1 标记且内容和标记一致。
    pub removable: bool,
}

/// 状态分类（PLAN §4.13 状态表），纯函数。`duplicates` 是同组 agent 其他扫描目录里的同名条目，
/// `bundled_version` / `bundled_hash` 是自带内容的版本和哈希。
pub fn classify(
    found: &Found,
    duplicates: &[PathBuf],
    bundled_version: &str,
    bundled_hash: &str,
) -> Classified {
    let mut out = Classified {
        status: Status::Foreign,
        installed_version: None,
        occupied_by: None,
        link_target: None,
        duplicate_of: duplicates.first().cloned(),
        removable: false,
    };
    match found {
        Found::Absent => {
            out.status = if duplicates.is_empty() {
                Status::Missing
            } else {
                Status::Duplicate
            };
        }
        Found::Symlink { target, skillshare } => {
            out.occupied_by = Some(if *skillshare {
                OccupiedBy::Skillshare
            } else {
                OccupiedBy::Symlink
            });
            out.link_target = Some(target.clone());
        }
        Found::File => out.occupied_by = Some(OccupiedBy::File),
        Found::Dir {
            marker: MarkerRead::Missing | MarkerRead::Invalid,
            ..
        } => out.occupied_by = Some(OccupiedBy::Dir),
        Found::Dir {
            marker: MarkerRead::Future { version },
            ..
        } => {
            out.status = Status::Newer;
            out.installed_version = version.clone();
        }
        Found::Dir {
            marker: MarkerRead::Valid(marker),
            content_hash,
        } => {
            out.installed_version = Some(marker.version.clone());
            let intact = content_hash.as_deref() == Some(marker.hash.as_str());
            out.removable = intact;
            out.status = if !intact {
                Status::Modified
            } else if version_gt(&marker.version, bundled_version) {
                Status::Newer
            } else if marker.hash == bundled_hash {
                Status::Current
            } else {
                // 同版本不同内容（本地改了仓库再编译）也按内容判断，算可升级。
                Status::Outdated
            };
        }
    }
    out
}

/// `a` 的版本号高于 `b`：按 `主.次.补丁` 的数字逐段比较，忽略 `-` / `+` 之后的部分。
/// 任一边解析不了时不算更高（于是按内容哈希走升级或已是最新）。
fn version_gt(a: &str, b: &str) -> bool {
    fn parse(v: &str) -> Option<Vec<u64>> {
        let core = v.trim().split(['-', '+']).next()?;
        core.split('.').map(|p| p.parse().ok()).collect()
    }
    match (parse(a), parse(b)) {
        (Some(mut a), Some(mut b)) => {
            let len = a.len().max(b.len());
            a.resize(len, 0);
            b.resize(len, 0);
            a > b
        }
        _ => false,
    }
}

/// 读目标位置的实际情况。`install_dir` 用来找 skillshare 的清单。不跟随软链。
pub fn inspect(install_dir: &Path, name: &str) -> Result<Found> {
    let path = install_dir.join(name);
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Found::Absent),
        Err(e) => return Err(Error::io("读取", &path, e, hint_readable(install_dir))),
    };
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(&path)
            .map_err(|e| Error::io("读取软链", &path, e, hint_readable(install_dir)))?;
        return Ok(Found::Symlink {
            target,
            skillshare: skillshare_manages(install_dir, name),
        });
    }
    if !meta.is_dir() {
        return Ok(Found::File);
    }
    let marker_path = path.join(MARKER);
    let marker = match std::fs::symlink_metadata(&marker_path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => MarkerRead::Missing,
        Ok(m) if m.is_file() => match std::fs::read(&marker_path) {
            Ok(bytes) => parse_marker(&bytes, name),
            Err(e) => return Err(Error::io("读取", &marker_path, e, hint_readable(&path))),
        },
        Ok(_) => MarkerRead::Invalid,
        Err(e) => return Err(Error::io("读取", &marker_path, e, hint_readable(&path))),
    };
    let content_hash = match &marker {
        MarkerRead::Valid(m) => dir_content_hash(&path, &m.files)?,
        _ => None,
    };
    Ok(Found::Dir {
        marker,
        content_hash,
    })
}

/// 目录里（除顶层标记外）的普通文件恰好是 `expected` 时返回它们的内容哈希；多了、少了、
/// 有软链或特殊文件都返回 `None`。
fn dir_content_hash(dir: &Path, expected: &[String]) -> Result<Option<String>> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) -> Result<bool> {
        let entries = std::fs::read_dir(dir)
            .map_err(|e| Error::io("读取目录", dir, e, hint_readable(dir)))?;
        for entry in entries {
            let entry = entry.map_err(|e| Error::io("读取目录", dir, e, hint_readable(dir)))?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                return Ok(false);
            };
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let kind = entry
                .file_type()
                .map_err(|e| Error::io("读取", &entry.path(), e, hint_readable(dir)))?;
            if kind.is_dir() {
                if !walk(&entry.path(), &rel, out)? {
                    return Ok(false);
                }
            } else if kind.is_file() {
                out.push(rel);
            } else {
                return Ok(false);
            }
        }
        Ok(true)
    }
    let mut actual = Vec::new();
    if !walk(dir, "", &mut actual)? {
        return Ok(None);
    }
    actual.retain(|f| f != MARKER);
    actual.sort();
    let mut want = expected.to_vec();
    want.sort();
    if actual != want {
        return Ok(None);
    }
    let mut contents = Vec::with_capacity(want.len());
    for rel in &want {
        let path = rel.split('/').fold(dir.to_path_buf(), |p, c| p.join(c));
        let bytes =
            std::fs::read(&path).map_err(|e| Error::io("读取", &path, e, hint_readable(dir)))?;
        contents.push((rel.as_str(), bytes));
    }
    Ok(Some(bundled::content_hash(
        contents.iter().map(|(p, b)| (*p, b.as_slice())),
    )))
}

/// 只读 skillshare 的清单，不调用 skillshare；读不到或格式不对就当作不是它管的。
fn skillshare_manages(install_dir: &Path, name: &str) -> bool {
    let Ok(bytes) = std::fs::read(install_dir.join(SKILLSHARE_MANIFEST)) else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v.get("managed")?.as_object().map(|m| m.contains_key(name)))
        .unwrap_or(false)
}

/// 一个安装目录和读它的 agent。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub dir: PathBuf,
    pub agents: Vec<AgentKind>,
}

impl Group {
    fn names(&self) -> Vec<&'static str> {
        self.agents.iter().map(|a| a.name()).collect()
    }

    /// 同组 agent 会扫描、但不是安装目录的其他目录，以及扫描它的 agent。
    fn other_dirs(&self, user_home: &Path) -> Vec<(PathBuf, AgentKind)> {
        let mut out: Vec<(PathBuf, AgentKind)> = Vec::new();
        for &kind in &self.agents {
            for dir in kind.native_skill_dirs(user_home) {
                if dir != self.dir && !out.iter().any(|(d, _)| *d == dir) {
                    out.push((dir, kind));
                }
            }
        }
        out
    }
}

/// 按 [`AgentKind::skill_install_dir`] 把 agent 分组，顺序跟 [`AgentKind::ALL`]。
pub fn groups(user_home: &Path) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for kind in AgentKind::ALL {
        let dir = kind.skill_install_dir(user_home);
        match out.iter_mut().find(|g| g.dir == dir) {
            Some(group) => group.agents.push(kind),
            None => out.push(Group {
                dir,
                agents: vec![kind],
            }),
        }
    }
    out
}

/// 测试替换的那部分环境：agent 覆盖变量的来源、残留暂存目录的最短保留时间。
struct Probe<'a> {
    env: &'a InstallEnv,
    override_of: fn(AgentKind) -> Option<OsString>,
    staging_min_age: Duration,
}

impl<'a> Probe<'a> {
    fn process(env: &'a InstallEnv) -> Self {
        Probe {
            env,
            override_of: |kind| std::env::var_os(kind.env_override()),
            staging_min_age: STAGING_MIN_AGE,
        }
    }

    fn detect(&self, kind: AgentKind) -> Option<Via> {
        let override_value = (self.override_of)(kind);
        if crate::agent::locate_with(
            kind,
            override_value.as_deref(),
            self.env.path_env.as_deref(),
        )
        .is_some()
        {
            return Some(Via::Path);
        }
        kind.config_dir(&self.env.user_home)
            .is_dir()
            .then_some(Via::Dir)
    }

    fn agents(&self) -> Vec<AgentStatus> {
        AgentKind::ALL
            .iter()
            .map(|&kind| {
                let via = self.detect(kind);
                AgentStatus {
                    name: kind.name(),
                    detected: via.is_some(),
                    via,
                }
            })
            .collect()
    }

    fn target(
        &self,
        skill: &BundledSkill,
        group: &Group,
        agents: &[AgentStatus],
    ) -> Result<(TargetStatus, bool)> {
        let user_home = &self.env.user_home;
        let path = group.dir.join(skill.name);
        let mut duplicates = Vec::new();
        let mut duplicate_agent = None;
        for (dir, kind) in group.other_dirs(user_home) {
            let candidate = dir.join(skill.name);
            if std::fs::symlink_metadata(&candidate).is_ok() {
                duplicate_agent.get_or_insert(kind);
                duplicates.push(candidate);
            }
        }
        let found = inspect(&group.dir, skill.name)?;
        let c = classify(&found, &duplicates, skill_version(skill), &skill.hash());
        let hint = hint_for(&c, &path, duplicate_agent);
        let removable = c.removable;
        let target = TargetStatus {
            dir: group.dir.clone(),
            path,
            agents: group.names(),
            detected: agents
                .iter()
                .any(|a| a.detected && group.agents.iter().any(|k| k.name() == a.name)),
            status: c.status,
            installed_version: c.installed_version,
            occupied_by: c.occupied_by,
            link_target: c.link_target,
            duplicate_of: c.duplicate_of,
            hint,
        };
        Ok((target, removable))
    }

    /// 清理所有安装目录里崩溃残留的暂存目录（PLAN §4.13「原子安装」第 3 步）。
    fn clean_staging(&self) -> Result<()> {
        for group in groups(&self.env.user_home) {
            clean_staging_in(&group.dir, self.staging_min_age)?;
        }
        Ok(())
    }

    fn status(&self) -> Result<Report> {
        self.clean_staging()?;
        let agents = self.agents();
        let groups = groups(&self.env.user_home);
        let mut skills = Vec::new();
        for skill in bundled::SKILLS {
            let targets = groups
                .iter()
                .map(|g| self.target(skill, g, &agents).map(|(t, _)| t))
                .collect::<Result<Vec<_>>>()?;
            skills.push(SkillStatus {
                name: skill.name,
                version: skill_version(skill),
                hash: skill.hash(),
                targets,
            });
        }
        Ok(Report {
            host: self.env.host.clone(),
            agents,
            skills,
        })
    }

    /// 要操作的安装目录。`targets` 给出时映射到它们的安装目录（pi、codex 只算一次）。
    fn chosen(&self, targets: &[AgentKind]) -> Vec<Group> {
        groups(&self.env.user_home)
            .into_iter()
            .filter(|g| g.agents.iter().any(|k| targets.contains(k)))
            .collect()
    }

    fn install(&self, targets: Option<&[AgentKind]>) -> Result<Outcome> {
        let report = self.status()?;
        let mut warnings = Vec::new();
        let chosen: Vec<Group> = match targets {
            Some(targets) => {
                for &kind in targets {
                    let detected = report
                        .agents
                        .iter()
                        .any(|a| a.name == kind.name() && a.detected);
                    if !detected {
                        warnings.push(format!(
                            "没有检测到 {}，仍装到 {}",
                            kind.name(),
                            kind.skill_install_dir(&self.env.user_home).display()
                        ));
                    }
                }
                self.chosen(targets)
            }
            None => {
                let detected: Vec<AgentKind> = AgentKind::ALL
                    .into_iter()
                    .filter(|k| {
                        report
                            .agents
                            .iter()
                            .any(|a| a.name == k.name() && a.detected)
                    })
                    .collect();
                if detected.is_empty() {
                    return Err(Error::refused(
                        "没有检测到 pi、claude、codex 中的任何一个，不知道把 skill 装给谁",
                        "用 --agent 指定，例如 crew skills install --agent claude",
                    ));
                }
                self.chosen(&detected)
            }
        };
        let mut results = Vec::new();
        for skill in bundled::SKILLS {
            for group in &chosen {
                results.push(self.install_one(skill, group, &report.agents)?);
            }
        }
        Ok(Outcome {
            host: self.env.host.clone(),
            results,
            warnings,
        })
    }

    fn install_one(
        &self,
        skill: &BundledSkill,
        group: &Group,
        agents: &[AgentStatus],
    ) -> Result<ActionResult> {
        let (before, _) = self.target(skill, group, agents)?;
        let attempt = match before.status {
            Status::Missing => {
                Some(write_skill(skill, &group.dir, false).map(|()| Action::Installed))
            }
            Status::Outdated => {
                Some(write_skill(skill, &group.dir, true).map(|()| Action::Upgraded))
            }
            Status::Current => Some(Ok(Action::Unchanged)),
            Status::Newer => Some(Ok(Action::Skipped)),
            Status::Duplicate | Status::Modified | Status::Foreign => None,
        };
        // 写过盘（成功或中途失败）就重新查看，报告操作之后的真实状态。
        let wrote = matches!(before.status, Status::Missing | Status::Outdated);
        let (action, error, hint) = match attempt {
            Some(Ok(action)) => (action, None, None),
            Some(Err(err)) => (
                Action::Refused,
                Some(err.message().to_owned()),
                Some(err.hint().to_owned()),
            ),
            None => (
                Action::Refused,
                Some(refusal(&before, false)),
                before.hint.clone(),
            ),
        };
        let after = if wrote {
            self.target(skill, group, agents)?.0.status
        } else {
            before.status
        };
        Ok(ActionResult {
            skill: skill.name,
            path: before.path,
            agents: before.agents,
            action,
            status: after,
            error,
            hint,
        })
    }

    fn uninstall(&self, targets: Option<&[AgentKind]>) -> Result<Outcome> {
        let report = self.status()?;
        let chosen = match targets {
            Some(targets) => self.chosen(targets),
            None => groups(&self.env.user_home),
        };
        let mut results = Vec::new();
        for skill in bundled::SKILLS {
            for group in &chosen {
                let (before, removable) = self.target(skill, group, &report.agents)?;
                if targets.is_none() && !before.status.has_marker() {
                    continue;
                }
                let (action, error, hint) = match before.status {
                    Status::Missing | Status::Duplicate => (Action::Absent, None, None),
                    Status::Current | Status::Outdated | Status::Newer if removable => {
                        match fsutil::retire_dir(&group.dir, skill.name) {
                            Ok(()) => (Action::Removed, None, None),
                            Err(err) => (
                                Action::Refused,
                                Some(err.message().to_owned()),
                                Some(err.hint().to_owned()),
                            ),
                        }
                    }
                    _ => (
                        Action::Refused,
                        Some(refusal(&before, true)),
                        Some(before.hint.clone().unwrap_or_else(|| {
                            "这个 skill 是更新版本的 crew 装的（标记格式更新），用那个版本的 crew 卸载".to_owned()
                        })),
                    ),
                };
                let status = match action {
                    Action::Removed => self.target(skill, group, &report.agents)?.0.status,
                    _ => before.status,
                };
                results.push(ActionResult {
                    skill: skill.name,
                    path: before.path,
                    agents: before.agents,
                    action,
                    status,
                    error,
                    hint,
                });
            }
        }
        Ok(Outcome {
            host: self.env.host.clone(),
            results,
            warnings: Vec::new(),
        })
    }
}

/// 查看安装状态。会顺带清理崩溃残留的暂存目录（只删带 crew 标记的）。
pub fn status(env: &InstallEnv) -> Result<Report> {
    Probe::process(env).status()
}

/// 安装或升级。`targets` 为 `None` 时装到检测到的 agent 的安装目录，一个都没检测到时返回
/// `Refused`。单个目标被拒绝不算整体失败，看 [`Outcome::any_refused`]。
pub fn install(env: &InstallEnv, targets: Option<&[AgentKind]>) -> Result<Outcome> {
    Probe::process(env).install(targets)
}

/// 卸载。`targets` 为 `None` 时只处理带 crew 标记的目标。
pub fn uninstall(env: &InstallEnv, targets: Option<&[AgentKind]>) -> Result<Outcome> {
    Probe::process(env).uninstall(targets)
}

fn skill_version(skill: &BundledSkill) -> &'static str {
    // `bundled::tests::content_hash_pinned_to_version` 保证自带的 skill 都有版本号。
    skill.version().unwrap_or("0.0.0")
}

/// 写入自带内容：标记排第一，崩溃残留的暂存目录里总有标记，下一次才认得出来。
fn write_skill(skill: &BundledSkill, install_dir: &Path, replace: bool) -> Result<()> {
    let marker = Marker {
        schema: SCHEMA,
        name: skill.name.to_owned(),
        version: skill_version(skill).to_owned(),
        hash: skill.hash(),
        files: skill.files.iter().map(|f| f.path.to_owned()).collect(),
        crew_version: env!("CARGO_PKG_VERSION").to_owned(),
        installed_at: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
    };
    let mut marker_bytes = serde_json::to_vec_pretty(&marker).map_err(|e| {
        Error::invalid(
            format!("序列化 {MARKER} 失败：{e}"),
            "这是 crew 的缺陷，请报告",
        )
    })?;
    marker_bytes.push(b'\n');
    let mut files: Vec<(&str, &[u8])> = vec![(MARKER, marker_bytes.as_slice())];
    files.extend(skill.files.iter().map(|f| (f.path, f.bytes)));
    fsutil::create_dir_all(install_dir)?;
    let staged = fsutil::stage_dir(install_dir, skill.name, &files)?;
    fsutil::swap_dir(staged, replace).map(|_| ())
}

/// 删除 `install_dir` 里崩溃残留的 `.crew-staging-*`：只删真实目录、放置超过 `min_age`、
/// 且每个子目录都带可解析的 crew 标记（或者是空的）的；别的一律不碰。
fn clean_staging_in(install_dir: &Path, min_age: Duration) -> Result<()> {
    let entries = match std::fs::read_dir(install_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(Error::io(
                "读取目录",
                install_dir,
                e,
                hint_readable(install_dir),
            ));
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(fsutil::STAGING_PREFIX) {
            continue;
        }
        let root = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&root) else {
            continue;
        };
        let old_enough = meta
            .modified()
            .ok()
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|age| age >= min_age);
        if meta.is_dir() && old_enough && staging_is_ours(&root) {
            fsutil::remove_dir_all(&root)?;
        }
    }
    Ok(())
}

fn staging_is_ours(root: &Path) -> bool {
    let Ok(children) = std::fs::read_dir(root) else {
        return false;
    };
    children.flatten().all(|child| {
        let path = child.path();
        let is_dir = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir());
        let marker = path.join(MARKER);
        is_dir
            && std::fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file())
            && std::fs::read(&marker).is_ok_and(|bytes| {
                bundled::SKILLS.iter().any(|s| {
                    matches!(
                        parse_marker(&bytes, s.name),
                        MarkerRead::Valid(_) | MarkerRead::Future { .. }
                    )
                })
            })
    })
}

/// `duplicate`、`modified`、`foreign` 的处理建议（PLAN §4.13 原文）。
fn hint_for(c: &Classified, path: &Path, duplicate_agent: Option<AgentKind>) -> Option<String> {
    match c.status {
        Status::Duplicate => {
            let dup = c.duplicate_of.as_deref().unwrap_or(path);
            let agent = duplicate_agent.map_or("agent", AgentKind::name);
            Some(format!(
                "{} 已有同名 skill，{agent} 会读到两份；删掉它或保留它、不用 crew 装",
                dup.display()
            ))
        }
        Status::Modified => Some(format!(
            "{} 是 crew 装的，但之后被改过；要保留改动，删掉里面的 {MARKER}，它就成了你自己的副本；要换回 crew 的版本，先自己删掉这个目录",
            path.display()
        )),
        Status::Foreign if c.occupied_by == Some(OccupiedBy::Skillshare) => {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            Some(format!(
                "这个 skill 由 skillshare 分发；要改用 crew 安装，先在 skillshare 里停用它（例如 skillshare target <目标> --add-exclude {name} 后 skillshare sync），再点安装"
            ))
        }
        Status::Foreign => Some(format!(
            "{} 不是 crew 装的，crew 不会覆盖；不需要它时自己删掉或改名后再装",
            path.display()
        )),
        _ => None,
    }
}

/// 拒绝时的错误说明。
fn refusal(t: &TargetStatus, uninstall: bool) -> String {
    let path = t.path.display();
    let verb = if uninstall { "删除" } else { "覆盖" };
    match t.status {
        Status::Duplicate => format!(
            "{path} 未安装：{} 已有同名 skill",
            t.duplicate_of.as_deref().unwrap_or(&t.path).display()
        ),
        Status::Modified => format!("{path} 是 crew 装的，但之后被改过，crew 不会{verb}"),
        Status::Foreign => format!(
            "{path} 被其他来源占用（{}），crew 不会{verb}",
            t.occupied_by.map_or("dir", OccupiedBy::as_str)
        ),
        _ => format!("{path} 是更新版本的 crew 装的，这个版本的 crew 不会{verb}"),
    }
}

fn hint_readable(dir: &Path) -> String {
    format!("检查 {} 是否存在且当前用户可读", dir.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorKind;

    fn env(home: &Path) -> InstallEnv {
        InstallEnv {
            user_home: home.to_path_buf(),
            path_env: None,
            host: crate::host::describe("linux", None, None, home),
        }
    }

    /// 不读进程里的 `CREW_PI` 等变量，残留暂存目录立即可清。
    fn probe(env: &InstallEnv) -> Probe<'_> {
        Probe {
            env,
            override_of: |_| None,
            staging_min_age: Duration::ZERO,
        }
    }

    fn teamup() -> &'static BundledSkill {
        bundled::SKILLS.iter().find(|s| s.name == "teamup").unwrap()
    }

    fn marker_json(name: &str, version: &str, hash: &str, files: &[&str]) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "schema": 1, "name": name, "version": version, "hash": hash, "files": files,
            "crew_version": "0.0.1", "installed_at": "2026-11-24T10:00:00+08:00",
        }))
        .unwrap()
    }

    /// 目录树里所有条目的相对路径（目录以 `/` 结尾）和文件内容，用来断言「没动过」。
    fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries {
                let path = entry.unwrap().path();
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let meta = std::fs::symlink_metadata(&path).unwrap();
                if meta.is_symlink() {
                    let target = std::fs::read_link(&path).unwrap();
                    out.push((
                        format!("{rel}@"),
                        target.to_string_lossy().as_bytes().to_vec(),
                    ));
                } else if meta.is_dir() {
                    out.push((format!("{rel}/"), Vec::new()));
                    walk(root, &path, out);
                } else {
                    out.push((rel, std::fs::read(&path).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, dir, &mut out);
        out.sort();
        out
    }

    fn names(dir: &Path) -> Vec<String> {
        tree(dir).into_iter().map(|(n, _)| n).collect()
    }

    #[test]
    fn pi_and_codex_share_agents_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        assert_eq!(
            groups(home),
            [
                Group {
                    dir: home.join(".agents").join("skills"),
                    agents: vec![AgentKind::Pi, AgentKind::Codex],
                },
                Group {
                    dir: home.join(".claude").join("skills"),
                    agents: vec![AgentKind::Claude],
                },
            ]
        );

        let env = env(home);
        let out = probe(&env)
            .install(Some(&[AgentKind::Pi, AgentKind::Codex]))
            .unwrap();
        assert_eq!(
            out.results.len(),
            1,
            "pi、codex 只装一次：{:?}",
            out.results
        );
        let r = &out.results[0];
        assert_eq!(r.path, home.join(".agents").join("skills").join("teamup"));
        assert_eq!(r.agents, ["pi", "codex"]);
        assert_eq!((r.action, r.status), (Action::Installed, Status::Current));
        assert_eq!(
            out.warnings.len(),
            2,
            "两个 agent 都没检测到：{:?}",
            out.warnings
        );
        assert!(!out.any_refused());
        assert_eq!(
            names(home),
            [
                ".agents/",
                ".agents/skills/",
                ".agents/skills/teamup/",
                ".agents/skills/teamup/.crew-skill.json",
                ".agents/skills/teamup/SKILL.md",
            ],
            "不写 ~/.pi/agent/skills、~/.codex/skills，不留暂存目录"
        );
        let dir = &r.path;
        assert_eq!(
            std::fs::read(dir.join("SKILL.md")).unwrap(),
            teamup().files[0].bytes
        );
        let MarkerRead::Valid(marker) =
            parse_marker(&std::fs::read(dir.join(MARKER)).unwrap(), "teamup")
        else {
            panic!("标记应合法");
        };
        assert_eq!(marker.schema, 1);
        assert_eq!(marker.version, teamup().version().unwrap());
        assert_eq!(marker.hash, teamup().hash());
        assert_eq!(marker.files, ["SKILL.md"]);
        assert_eq!(marker.crew_version, env!("CARGO_PKG_VERSION"));

        let again = probe(&env).install(Some(&[AgentKind::Codex])).unwrap();
        assert_eq!(again.results[0].action, Action::Unchanged);
    }

    #[test]
    fn classify_table() {
        let (v, h) = ("2.2.0", "21-aaaa");
        let valid = |version: &str, hash: &str, content: Option<&str>| Found::Dir {
            marker: MarkerRead::Valid(Marker {
                schema: 1,
                name: "teamup".into(),
                version: version.into(),
                hash: hash.into(),
                files: vec!["SKILL.md".into()],
                crew_version: "0.0.1".into(),
                installed_at: String::new(),
            }),
            content_hash: content.map(str::to_owned),
        };
        let dup = PathBuf::from("/h/.pi/agent/skills/teamup");
        let row = |found: &Found, dups: &[PathBuf]| classify(found, dups, v, h);

        // missing / duplicate
        let c = row(&Found::Absent, &[]);
        assert_eq!((c.status, c.removable), (Status::Missing, false));
        let c = row(&Found::Absent, std::slice::from_ref(&dup));
        assert_eq!(c.status, Status::Duplicate);
        assert_eq!(c.duplicate_of.as_ref(), Some(&dup));
        // current（另一个扫描目录有同名时照常，只给出 duplicate_of）
        let c = row(&valid(v, h, Some(h)), std::slice::from_ref(&dup));
        assert_eq!((c.status, c.removable), (Status::Current, true));
        assert_eq!(c.installed_version.as_deref(), Some(v));
        assert_eq!(c.duplicate_of.as_ref(), Some(&dup));
        // outdated：旧版本；同版本不同内容也算
        let c = row(&valid("2.1.0", "9-old", Some("9-old")), &[]);
        assert_eq!((c.status, c.removable), (Status::Outdated, true));
        assert_eq!(
            row(&valid(v, "9-old", Some("9-old")), &[]).status,
            Status::Outdated
        );
        // newer：版本更高，或标记格式更新（后者不能卸载）
        let c = row(&valid("2.10.0", "9-new", Some("9-new")), &[]);
        assert_eq!((c.status, c.removable), (Status::Newer, true));
        let future = Found::Dir {
            marker: MarkerRead::Future {
                version: Some("3.0.0".into()),
            },
            content_hash: None,
        };
        let c = row(&future, &[]);
        assert_eq!((c.status, c.removable), (Status::Newer, false));
        assert_eq!(c.installed_version.as_deref(), Some("3.0.0"));
        // modified：文件对不上，或内容哈希不等于标记哈希；版本更高也先算被改过
        for found in [
            valid(v, h, None),
            valid(v, h, Some("21-bbbb")),
            valid("9.0.0", h, None),
        ] {
            let c = row(&found, &[]);
            assert_eq!(
                (c.status, c.removable),
                (Status::Modified, false),
                "{found:?}"
            );
        }
        // foreign：软链、文件、没有标记或标记无效的目录
        let link = Found::Symlink {
            target: PathBuf::from("/repo/skills/teamup"),
            skillshare: false,
        };
        let c = row(&link, &[]);
        assert_eq!(
            (c.status, c.occupied_by),
            (Status::Foreign, Some(OccupiedBy::Symlink))
        );
        assert_eq!(c.link_target, Some(PathBuf::from("/repo/skills/teamup")));
        assert_eq!(row(&Found::File, &[]).occupied_by, Some(OccupiedBy::File));
        for marker in [MarkerRead::Missing, MarkerRead::Invalid] {
            let c = row(
                &Found::Dir {
                    marker,
                    content_hash: None,
                },
                &[],
            );
            assert_eq!(
                (c.status, c.occupied_by),
                (Status::Foreign, Some(OccupiedBy::Dir))
            );
            assert!(!c.removable);
        }
        assert!(version_gt("2.2.1", "2.2.0"));
        assert!(version_gt("3", "2.9.9"));
        assert!(!version_gt("2.2.0", "2.2"));
        assert!(!version_gt("2.2.0-rc.1", "2.2.0"));
        assert!(!version_gt("x", "1.0.0"));
    }

    #[cfg(unix)]
    #[test]
    fn skillshare_symlink_reported_as_skillshare() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let skills = home.join(".agents").join("skills");
        std::fs::create_dir_all(&skills).unwrap();
        let source = tmp.path().join("skillshare").join("teamup");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("SKILL.md"), "mine").unwrap();
        std::os::unix::fs::symlink(&source, skills.join("teamup")).unwrap();
        let env = env(&home);

        let target = |p: &Probe| {
            let report = p.status().unwrap();
            report.skills[0].targets[0].clone()
        };
        let t = target(&probe(&env));
        assert_eq!(
            (t.status, t.occupied_by),
            (Status::Foreign, Some(OccupiedBy::Symlink))
        );
        assert_eq!(t.link_target.as_deref(), Some(source.as_path()));
        assert!(t.hint.unwrap().contains("不是 crew 装的"));

        std::fs::write(
            skills.join(SKILLSHARE_MANIFEST),
            r#"{"managed": {"teamup": "symlink"}, "updated_at": "x"}"#,
        )
        .unwrap();
        let t = target(&probe(&env));
        assert_eq!(
            (t.status, t.occupied_by),
            (Status::Foreign, Some(OccupiedBy::Skillshare))
        );
        assert!(t.hint.unwrap().contains("--add-exclude teamup"));

        let before = tree(tmp.path());
        let out = probe(&env).install(Some(&[AgentKind::Pi])).unwrap();
        assert_eq!(out.results[0].action, Action::Refused);
        assert!(
            out.results[0]
                .error
                .as_ref()
                .unwrap()
                .contains("skillshare")
        );
        let out = probe(&env).uninstall(Some(&[AgentKind::Pi])).unwrap();
        assert_eq!(out.results[0].action, Action::Refused);
        assert_eq!(
            probe(&env).uninstall(None).unwrap().results,
            [],
            "默认只卸带标记的"
        );
        assert_eq!(tree(tmp.path()), before, "软链和它指向的内容都没动");
    }

    #[test]
    fn marker_unknown_fields_ignored_and_future_schema_is_newer() {
        let mut value: serde_json::Value =
            serde_json::from_slice(&marker_json("teamup", "2.2.0", "1-ab", &["SKILL.md"])).unwrap();
        value["added_later"] = serde_json::json!({"x": 1});
        let bytes = serde_json::to_vec(&value).unwrap();
        let MarkerRead::Valid(marker) = parse_marker(&bytes, "teamup") else {
            panic!("未知字段应被忽略");
        };
        assert_eq!(
            (marker.version.as_str(), marker.hash.as_str()),
            ("2.2.0", "1-ab")
        );

        let future = br#"{"schema": 2, "version": "3.0.0", "layout": "whatever"}"#;
        assert_eq!(
            parse_marker(future, "teamup"),
            MarkerRead::Future {
                version: Some("3.0.0".into())
            }
        );
        let found = Found::Dir {
            marker: parse_marker(future, "teamup"),
            content_hash: None,
        };
        assert_eq!(classify(&found, &[], "2.2.0", "1-ab").status, Status::Newer);

        let invalid: [&[u8]; 7] = [
            b"not json",
            br#"{"name": "teamup"}"#,
            br#"{"schema": 0, "name": "teamup", "version": "1", "hash": "h", "files": [], "crew_version": "", "installed_at": ""}"#,
            br#"{"schema": 1, "name": "teamup", "version": "1", "files": [], "crew_version": "", "installed_at": ""}"#,
            &marker_json("other", "1", "h", &["SKILL.md"]),
            &marker_json("teamup", "1", "h", &["../escape"]),
            &marker_json("teamup", "1", "h", &[MARKER]),
        ];
        for bytes in invalid {
            assert_eq!(
                parse_marker(bytes, "teamup"),
                MarkerRead::Invalid,
                "{}",
                String::from_utf8_lossy(bytes)
            );
        }
    }

    #[test]
    fn detected_by_path_or_config_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let pi = bin.join(if cfg!(windows) { "pi.exe" } else { "pi" });
        std::fs::write(&pi, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&pi, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut env = env(&home);
        env.path_env = Some(bin.clone().into_os_string());

        let report = probe(&env).status().unwrap();
        let via = |name: &str| {
            report
                .agents
                .iter()
                .find(|a| a.name == name)
                .unwrap()
                .clone()
        };
        assert_eq!(via("pi").via, Some(Via::Path));
        assert_eq!(via("codex").via, Some(Via::Dir));
        assert_eq!((via("claude").detected, via("claude").via), (false, None));
        let targets = &report.skills[0].targets;
        assert_eq!(
            targets
                .iter()
                .map(|t| (t.agents.clone(), t.detected))
                .collect::<Vec<_>>(),
            [(vec!["pi", "codex"], true), (vec!["claude"], false)]
        );
        assert_eq!(
            serde_json::to_value(&report.agents).unwrap(),
            serde_json::json!([
                {"name": "pi", "detected": true, "via": "path"},
                {"name": "claude", "detected": false, "via": null},
                {"name": "codex", "detected": true, "via": "dir"},
            ])
        );

        // 不带 --agent：只装到检测到的 agent 的安装目录。
        let out = probe(&env).install(None).unwrap();
        assert_eq!(out.results.len(), 1);
        assert_eq!(out.results[0].agents, ["pi", "codex"]);
        assert!(out.warnings.is_empty());
        assert!(!home.join(".claude").exists());

        // 一个都没检测到：拒绝，并提示用 --agent。
        let empty = tmp.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let env = self::env(&empty);
        let err = probe(&env).install(None).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Refused);
        assert!(err.hint().contains("--agent"), "{}", err.hint());
        assert_eq!(names(&empty), Vec::<String>::new());
    }

    #[test]
    fn upgrade_replaces_whole_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let skills = home.join(".claude").join("skills");
        let dir = skills.join("teamup");
        std::fs::create_dir_all(dir.join("extra")).unwrap();
        std::fs::write(dir.join("SKILL.md"), "old").unwrap();
        std::fs::write(dir.join("extra").join("notes.md"), "x").unwrap();
        let old_hash =
            bundled::content_hash([("SKILL.md", &b"old"[..]), ("extra/notes.md", &b"x"[..])]);
        std::fs::write(
            dir.join(MARKER),
            marker_json(
                "teamup",
                "2.1.0",
                &old_hash,
                &["SKILL.md", "extra/notes.md"],
            ),
        )
        .unwrap();
        let env = env(home);
        let t = probe(&env).status().unwrap().skills[0].targets[1].clone();
        assert_eq!(t.status, Status::Outdated);
        assert_eq!(t.installed_version.as_deref(), Some("2.1.0"));

        let out = probe(&env).install(Some(&[AgentKind::Claude])).unwrap();
        assert_eq!(
            (out.results[0].action, out.results[0].status),
            (Action::Upgraded, Status::Current)
        );
        assert_eq!(
            names(&skills),
            ["teamup/", "teamup/.crew-skill.json", "teamup/SKILL.md"],
            "旧版本独有的文件不残留，暂存目录已删"
        );
        assert_eq!(
            std::fs::read(dir.join("SKILL.md")).unwrap(),
            teamup().files[0].bytes
        );

        // 版本更高的不降级。
        let newer_hash = bundled::content_hash([("SKILL.md", &b"new"[..])]);
        std::fs::write(dir.join("SKILL.md"), "new").unwrap();
        std::fs::write(
            dir.join(MARKER),
            marker_json("teamup", "99.0.0", &newer_hash, &["SKILL.md"]),
        )
        .unwrap();
        let before = tree(home);
        let out = probe(&env).install(Some(&[AgentKind::Claude])).unwrap();
        assert_eq!(
            (out.results[0].action, out.results[0].status),
            (Action::Skipped, Status::Newer)
        );
        assert_eq!(tree(home), before);
    }

    #[test]
    fn uninstall_removes_marked_and_refuses_modified() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let env = env(home);
        let p = probe(&env);
        p.install(Some(&[AgentKind::Claude, AgentKind::Pi]))
            .unwrap();
        let other = home.join(".claude").join("skills").join("mine");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("SKILL.md"), "mine").unwrap();

        // 改过的副本：安装、卸载都拒绝，内容不动。
        let modified = home.join(".agents").join("skills").join("teamup");
        std::fs::write(modified.join("SKILL.md"), "edited").unwrap();
        let before = tree(&modified);
        let out = p.uninstall(None).unwrap();
        let by_path = |path: &Path| out.results.iter().find(|r| r.path == path).unwrap().clone();
        let r = by_path(&modified);
        assert_eq!((r.action, r.status), (Action::Refused, Status::Modified));
        assert!(r.hint.unwrap().contains(MARKER));
        assert!(out.any_refused());
        assert_eq!(tree(&modified), before);
        let installed = p.install(Some(&[AgentKind::Codex])).unwrap();
        assert_eq!(installed.results[0].action, Action::Refused);
        assert_eq!(tree(&modified), before);

        // 带标记、没改过的被删除；同目录的其他 skill 不动。
        let r = by_path(&home.join(".claude").join("skills").join("teamup"));
        assert_eq!((r.action, r.status), (Action::Removed, Status::Missing));
        assert_eq!(
            names(&home.join(".claude").join("skills")),
            ["mine/", "mine/SKILL.md"]
        );

        // 已经不在：absent。
        let out = p.uninstall(Some(&[AgentKind::Claude])).unwrap();
        assert_eq!(out.results[0].action, Action::Absent);
        assert!(!out.any_refused());
    }

    #[test]
    fn duplicate_in_pi_dir_refuses_install() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let pi_copy = home.join(".pi").join("agent").join("skills").join("teamup");
        std::fs::create_dir_all(&pi_copy).unwrap();
        std::fs::write(pi_copy.join("SKILL.md"), "own").unwrap();
        let env = env(home);
        let out = probe(&env).install(Some(&[AgentKind::Codex])).unwrap();
        let r = &out.results[0];
        assert_eq!((r.action, r.status), (Action::Refused, Status::Duplicate));
        assert!(
            r.hint.as_ref().unwrap().contains("pi 会读到两份"),
            "{:?}",
            r.hint
        );
        assert!(!home.join(".agents").exists());
    }

    #[test]
    fn leftover_staging_cleaned_only_with_marker() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let skills = home.join(".agents").join("skills");
        let put = |rel: &str, bytes: &[u8]| {
            let path = skills.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        };
        let marker = marker_json("teamup", "2.2.0", "1-ab", &["SKILL.md"]);
        // crew 的：新内容和挪进来的旧目录都带标记；空的暂存根目录。
        put(".crew-staging-1-a/teamup/.crew-skill.json", &marker);
        put(".crew-staging-1-a/teamup/SKILL.md", b"x");
        put(".crew-staging-2-b/old/.crew-skill.json", &marker);
        std::fs::create_dir_all(skills.join(".crew-staging-3-c")).unwrap();
        // 不是 crew 的：没有标记、混了没标记的子目录、同前缀的文件、不带前缀的目录。
        put(".crew-staging-4-d/teamup/SKILL.md", b"x");
        put(".crew-staging-5-e/teamup/.crew-skill.json", &marker);
        put(".crew-staging-5-e/other/SKILL.md", b"x");
        put(".crew-staging-6-f", b"file");
        put("teamup-copy/.crew-skill.json", &marker);
        let env = env(home);

        // 刚建的不清：可能是另一个进程正在用的暂存目录。
        clean_staging_in(&skills, STAGING_MIN_AGE).unwrap();
        assert!(skills.join(".crew-staging-1-a").exists());

        probe(&env).status().unwrap();
        let mut top: Vec<String> = std::fs::read_dir(&skills)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        top.sort();
        assert_eq!(
            top,
            [
                ".crew-staging-4-d",
                ".crew-staging-5-e",
                ".crew-staging-6-f",
                "teamup-copy"
            ]
        );
    }
}
