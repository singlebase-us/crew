//! 员工改名（PLAN §4.28）：员工名是数据身份（DESIGN 第 24 条），改名把 crew 管的数据里的身份
//! 整体换掉——员工目录、它的 `name`、`PROFILE.md` 的模板标题、别人的 `reviews_to`、Commander
//! 预渲染提示、`crew revive` 要接回的旧终端的 `crew.staff`。人写的文字和历史日志不动。

use super::{inside_staff_root, staff_set_lock};
use crate::error::{Error, Result};
use crate::hc::{self, Claim, TerminalInfo};
use crate::infra::fsutil::{self, StaffLock};
use crate::infra::home::{CrewHome, StaffName};
use crate::infra::secrets;
use crate::launch::{commander_prompt, revive};
use crate::staff::profile::Profile;
use crate::view;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// 改名的结果；`--json` 与 `POST /api/staff/<old>/rename` 都照它输出。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renamed {
    pub from: StaffName,
    pub name: StaffName,
    /// 新的员工目录（绝对路径）。
    pub dir: PathBuf,
    /// `reviews_to` 从旧名改成新名的其他员工（目录名，按字典序）。
    pub reviews_to_updated: Vec<String>,
    /// 改打了 `crew.staff=<新名>` 的旧终端地址。
    pub relabeled: Vec<String>,
    /// 改名已完成后的提醒（改 label 失败、预渲染提示刷新失败）；CLI 写 stderr，网页显示。
    pub warnings: Vec<String>,
}

impl Renamed {
    /// `crew rename --json` 与网页接口的同一份 JSON（[`view::renamed_json`]）。
    pub fn to_json(&self) -> Value {
        view::renamed_json(
            &self.from,
            &self.name,
            &self.dir,
            &self.reviews_to_updated,
            &self.relabeled,
            &self.warnings,
        )
    }
}

/// 外部依赖：在岗实例、核对前台认领用的 `hc get`、`crew revive` 要接回的旧终端（测试里换成假的）。
pub(super) struct Hc<'a> {
    pub live: &'a dyn Fn(&StaffName) -> Result<Value>,
    pub get: &'a dyn Fn(&str) -> Result<TerminalInfo>,
    pub revivable: &'a dyn Fn(&CrewHome, &StaffName) -> Result<Vec<String>>,
}

/// 把员工 `old` 改名为 `new`。拒绝时什么都不改；写到一半失败时把已写的文件写回原样。
pub fn rename(home: &CrewHome, old: &StaffName, new: &StaffName) -> Result<Renamed> {
    let hc_deps = Hc {
        live: &hc::list_staff_instances,
        get: &hc::get_terminal,
        revivable: &revive::revivable_of,
    };
    let (mut renamed, revivable) = rename_with(home, old, new, &hc_deps)?;
    // 改名已经提交：下面的都只提醒、不回滚。
    for address in revivable {
        match hc::set_labels(&address, &[("crew.staff", new.as_str())]) {
            Ok(()) => renamed.relabeled.push(address),
            Err(e) => renamed.warnings.push(format!(
                "crew: staff {old} is renamed to {new}, but relabeling old terminal {address} failed: {}\nhint: run hc label {address} crew.staff={new} by hand, otherwise crew revive cannot bring it back",
                e.message()
            )),
        }
    }
    let mut touched = vec![old.clone(), new.clone()];
    touched.extend(
        renamed
            .reviews_to_updated
            .iter()
            .filter_map(|n| StaffName::parse(n).ok()),
    );
    for staff in &touched {
        renamed
            .warnings
            .extend(commander_prompt::refresh(home, staff));
    }
    Ok(renamed)
}

/// 一份要写的文件：原内容（写回用）与新内容。
struct Write {
    path: PathBuf,
    before: Vec<u8>,
    after: Vec<u8>,
}

pub(super) fn rename_with(
    home: &CrewHome,
    old: &StaffName,
    new: &StaffName,
    hc_deps: &Hc<'_>,
) -> Result<(Renamed, Vec<String>)> {
    if old == new {
        return Err(Error::invalid(
            format!("the new name {new} is the same as the current name, nothing renamed"),
            "give a different staff name",
        ));
    }
    let old_link = home.staff(old).dir().to_path_buf();
    // 符号链接（Windows 上含 junction）：锁会建进链接目标，改名只动链接本身（同删除，PLAN §4.24）。
    if std::fs::symlink_metadata(&old_link).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(Error::refused(
            format!(
                "{} is a symbolic link or junction, not a staff directory, nothing renamed",
                old_link.display()
            ),
            "crew only renames real staff/<name>/ directories; handle the link and the directory it points to by hand",
        ));
    }
    let _serial = staff_set_lock(home)?;
    let dirs = home.staff_dir_names()?;
    if !dirs.iter().any(|d| d == old.as_str()) || !old_link.is_dir() {
        return Err(Error::not_found(
            format!("staff {old} does not exist ({})", old_link.display()),
            "run crew staff --json to list existing staff",
        ));
    }
    // 员工名只有小写，但手放的 `Foo/` 在 Windows / macOS 上和 `foo` 是同一个目录。
    let new_dir = home.staff(new).dir().to_path_buf();
    if let Some(taken) = dirs.iter().find(|d| d.eq_ignore_ascii_case(new.as_str()))
        && taken != old.as_str()
    {
        return Err(taken_error(new, &home.staff_root().join(taken)));
    }
    if std::fs::symlink_metadata(&new_dir).is_ok() {
        return Err(taken_error(new, &new_dir));
    }

    let (names, warnings) = running(&(hc_deps.live)(old)?, hc_deps.get);
    if !names.is_empty() {
        return Err(Error::refused(
            format!(
                "staff {old} still has {} running instance(s) ({}), so the staff member cannot be renamed",
                names.len(),
                names.join(", ")
            ),
            format!(
                "stop these instances first, including a foreground crew run (see hc ls --label crew.staff={old}), then rename again"
            ),
        ));
    }

    // 改名之前查：认本 home 的旧终端要靠旧名的档案还在。
    let revivable = (hc_deps.revivable)(home, old)?;

    // hc 查询（每次最多 5 秒）放在员工锁之外：持锁调 hc 会让在岗员工的记忆写入等锁超时。
    // `crew run` 本来不持员工锁，持锁查在岗也挡不住并发上岗（与删除相同的残余窗口）。
    // 持全部员工锁：别人改档案（只持一把员工锁）给 reviews_to 写旧名时，要么在这之前写完、
    // 被下面改到，要么在这之后检查、发现旧名已不存在。只有持全局锁的操作会持多把员工锁。
    let mut own_lock = None;
    let mut _other_locks = Vec::new();
    for dir in &dirs {
        let Ok(name) = StaffName::parse(dir) else {
            continue;
        };
        let lock = StaffLock::acquire(home, &name)?;
        if &name == old {
            own_lock = Some(lock);
        } else {
            _other_locks.push(lock);
        }
    }

    let old_dir = inside_staff_root(home, &old_link, old)?;
    let new_dir = std::path::absolute(&new_dir).map_err(|e| {
        Error::io(
            "resolve path",
            &new_dir,
            e,
            "use an absolute CREW_HOME and retry",
        )
    })?;
    let paths = home.staff(old);
    let own_toml = paths.profile_toml();
    let before = read(&own_toml)?;
    let after = retarget_own(&before, old, new).map_err(|e| e.context(home.relative(&own_toml)))?;
    let mut writes = vec![Write {
        path: own_toml,
        before,
        after,
    }];
    let profile_md = paths.profile_md();
    if profile_md.is_file() {
        let before = read(&profile_md)?;
        if let Some(after) = retitle(&before, old, new) {
            writes.push(Write {
                path: profile_md,
                before,
                after,
            });
        }
    }
    let mut referrers = Vec::new();
    for (path, loaded) in Profile::load_all(home)? {
        let Some(dir) = path
            .parent()
            .and_then(Path::file_name)
            .and_then(|n| n.to_str())
            .map(str::to_owned)
        else {
            continue;
        };
        // 身份按目录名（同删除）；读不出的、目录名不合法的不改，lint 本来就报它们。
        if dir == old.as_str() || StaffName::parse(&dir).is_err() {
            continue;
        }
        let Ok(other) = loaded else {
            continue;
        };
        if other.reviews_to.as_deref() != Some(old.as_str()) {
            continue;
        }
        let before = read(&path)?;
        let after = retarget_reviews_to(&before, other, old, new)
            .map_err(|e| e.context(home.relative(&path)))?;
        writes.push(Write {
            path,
            before,
            after,
        });
        referrers.push(dir);
    }
    for write in &writes {
        let text = String::from_utf8_lossy(&write.after);
        secrets::check(&text, &home.relative(&write.path))?;
    }

    // 先写文件、最后改目录名：目录改名是提交点，之前失败都能写回原样。
    let mut done = 0;
    let mut failure = None;
    for write in &writes {
        if let Err(e) = fsutil::write_atomic(&write.path, &write.after) {
            failure = Some(e);
            break;
        }
        done += 1;
    }
    if failure.is_none() {
        // Windows 不允许改名含已打开文件的目录，锁文件就在员工目录里（同删除，PLAN §4.24）。
        #[cfg(windows)]
        drop(own_lock.take());
        if let Err(e) = fsutil::rename(&old_dir, &new_dir) {
            failure = Some(e);
            #[cfg(windows)]
            {
                own_lock = StaffLock::acquire(home, old).ok();
            }
        }
    }
    if let Some(e) = failure {
        let mut left = Vec::new();
        for write in writes[..done].iter().rev() {
            if fsutil::write_atomic(&write.path, &write.before).is_err() {
                left.push(write.path.display().to_string());
            }
        }
        drop(own_lock);
        if left.is_empty() {
            return Err(e);
        }
        return Err(Error::new(
            e.kind(),
            format!(
                "renaming staff {old} to {new} failed and could not be fully undone: {}",
                e.message()
            ),
            format!(
                "these files still hold the new name: {}; run crew lint and set them back by hand",
                left.join(", ")
            ),
        ));
    }
    drop(own_lock);
    referrers.sort();
    Ok((
        Renamed {
            from: old.clone(),
            name: new.clone(),
            dir: new_dir,
            reviews_to_updated: referrers,
            relabeled: Vec::new(),
            warnings,
        },
        revivable,
    ))
}

fn taken_error(new: &StaffName, existing: &Path) -> Error {
    Error::refused(
        format!(
            "staff name {new} is already taken ({}), nothing renamed",
            existing.display()
        ),
        "pick another name; run crew staff --json to list existing staff",
    )
}

/// 真正在岗的实例名，和要提醒的残留认领。带 `crew.interactive=1` 但认领它的 `crew run` 已不在前台的
/// （`Claim::Stale`：被 SIGKILL、重启后换成新 shell）不算在岗，只提醒怎么摘掉 label；`hc get` 失败的
/// 照旧算在岗（拒绝的方向保守）。
fn running(
    instances: &Value,
    get: &dyn Fn(&str) -> Result<TerminalInfo>,
) -> (Vec<String>, Vec<String>) {
    let mut names = Vec::new();
    let mut notes = Vec::new();
    let terminals = instances.get("terminals").and_then(Value::as_array);
    for terminal in terminals.into_iter().flatten() {
        let address = terminal.get("address").and_then(Value::as_str);
        if let Some(info) = address.and_then(|a| get(a).ok())
            && info.claim() == Claim::Stale
        {
            notes.extend(info.stale_claim_note());
            continue;
        }
        names.extend(instance_names(
            &serde_json::json!({ "terminals": [terminal] }),
        ));
    }
    (names, notes)
}

/// 在岗实例的名字（没有名字时用地址）。
pub(super) fn instance_names(instances: &Value) -> Vec<String> {
    instances
        .get("terminals")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|t| {
            t.get("name")
                .or_else(|| t.get("address"))
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_owned()
        })
        .collect()
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| {
        Error::io(
            "read",
            path,
            e,
            "check the file exists and is readable, then rename again",
        )
    })
}

/// `PROFILE.md` 第一行正好是招聘模板写的 `# <old>` 时换成 `# <new>`，保留原换行；否则不改。
pub(super) fn retitle(text: &[u8], old: &StaffName, new: &StaffName) -> Option<Vec<u8>> {
    let end = text
        .iter()
        .position(|&b| b == b'\n')
        .map_or(text.len(), |i| i);
    let line = text[..end].strip_suffix(b"\r").unwrap_or(&text[..end]);
    if line != format!("# {old}").as_bytes() {
        return None;
    }
    let mut out = format!("# {new}").into_bytes();
    out.extend_from_slice(&text[line.len()..]);
    Some(out)
}

/// 自己的 profile.toml：只改 `name` 那一行（它自己的 `reviews_to` 指向自己时也改那一行），其余字节、
/// 注释、`~` 写法原样保留。改完再解析一遍，核对只变了这两个字段。
fn retarget_own(before: &[u8], old: &StaffName, new: &StaffName) -> Result<Vec<u8>> {
    let text = utf8(before)?;
    let current = Profile::parse(text)?;
    let mut after = set_top_level_string(text, "name", None, new.as_str())
        .ok_or_else(|| unrewritable("name", new))?;
    let mut expected = current.clone();
    expected.name = new.to_string();
    if current.reviews_to.as_deref() == Some(old.as_str()) {
        after = set_top_level_string(&after, "reviews_to", Some(old.as_str()), new.as_str())
            .ok_or_else(|| unrewritable("reviews_to", new))?;
        expected.reviews_to = Some(new.to_string());
    }
    verify(&after, &expected, new)
}

/// 别人的 profile.toml：只改 `reviews_to = "<old>"` 那一行。
fn retarget_reviews_to(
    before: &[u8],
    current: Profile,
    old: &StaffName,
    new: &StaffName,
) -> Result<Vec<u8>> {
    let text = utf8(before)?;
    let after = set_top_level_string(text, "reviews_to", Some(old.as_str()), new.as_str())
        .ok_or_else(|| unrewritable("reviews_to", new))?;
    let mut expected = current;
    expected.reviews_to = Some(new.to_string());
    verify(&after, &expected, new)
}

fn verify(after: &str, expected: &Profile, new: &StaffName) -> Result<Vec<u8>> {
    match Profile::parse(after) {
        Ok(parsed) if &parsed == expected => Ok(after.as_bytes().to_vec()),
        _ => Err(Error::invalid(
            format!(
                "cannot change only the staff name in this file while renaming to {new}, nothing renamed"
            ),
            "write name and reviews_to as single-line strings at the top of profile.toml (e.g. reviews_to = \"lead\"), then rename again",
        )),
    }
}

fn unrewritable(key: &str, new: &StaffName) -> Error {
    Error::invalid(
        format!(
            "cannot find a single-line {key} = \"...\" at the top of the file while renaming to {new}, nothing renamed"
        ),
        format!(
            "write {key} as a single-line string before any [table] in profile.toml, then rename again"
        ),
    )
}

fn utf8(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes).map_err(|_| {
        Error::invalid(
            "profile.toml is not valid UTF-8, nothing renamed",
            "fix the file (crew lint shows what is wrong), then rename again",
        )
    })
}

/// 把顶层（第一个 `[表]` 之前）第一行 `key = "值"` / `key = '值'` 的值换成 `value`（写成 `"value"`），
/// 行里其余部分（缩进、空格、行尾注释、换行符）不动。`expect` 给出时原值必须等于它。
/// 找不到这样一行（多行字符串、带转义、写在表里、点分键）时返回 `None`。
pub(super) fn set_top_level_string(
    text: &str,
    key: &str,
    expect: Option<&str>,
    value: &str,
) -> Option<String> {
    let mut out = String::with_capacity(text.len() + value.len());
    let mut done = false;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with('[') {
            // 进了表：后面的同名键属于表，不是顶层字段。
            if !done {
                return None;
            }
        }
        if !done && let Some(replaced) = replace_value(line, key, expect, value) {
            out.push_str(&replaced);
            done = true;
            continue;
        }
        out.push_str(line);
    }
    done.then_some(out)
}

fn replace_value(line: &str, key: &str, expect: Option<&str>, value: &str) -> Option<String> {
    let after_key = line.trim_start().strip_prefix(key)?.trim_start();
    let after_eq = after_key.strip_prefix('=')?.trim_start();
    let quote = after_eq
        .chars()
        .next()
        .filter(|c| *c == '"' || *c == '\'')?;
    let body = &after_eq[1..];
    if body.starts_with(quote) {
        // `""` 空串或 `"""` 多行串：员工名不会是这样，不碰。
        return None;
    }
    let end = body.find(quote)?;
    let current = &body[..end];
    if quote == '"' && current.contains('\\') {
        return None;
    }
    if expect.is_some_and(|e| e != current) {
        return None;
    }
    let head = &line[..line.len() - after_eq.len()];
    let tail = &body[end + 1..];
    Some(format!("{head}\"{value}\"{tail}"))
}
