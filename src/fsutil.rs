//! 受管文件的唯一写入出口：原子替换、追加一行、员工锁。
//!
//! 受管文件（profile.toml、PROFILE.md、memory.toml、memory.log、handoffs/）
//! 不允许用 `std::fs::write` 直接覆盖：进程中途崩溃会留下截断的文件，
//! 而 `crew run` 读注入时不加锁，必须总能读到完整的快照。

use crate::error::{Error, Result};
use crate::home::{CrewHome, StaffName};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// `StaffLock::acquire` 的默认等待时间（PLAN §3.2）。
pub const LOCK_TIMEOUT: Duration = Duration::from_secs(10);
const LOCK_RETRY: Duration = Duration::from_millis(100);

/// 原子地把 `path` 的内容替换成 `bytes`。
///
/// 同目录建临时文件 `.<name>.tmp-<pid>-<rand>` → 写入 → fsync → rename 覆盖 → fsync 父目录。
/// 任一步失败都删掉临时文件，原文件保持不变。父目录必须已存在（用 [`create_dir_all`] 创建），
/// 不在这里顺手创建，免得路径拼错时悄悄建出一棵错误的目录。
/// 目标已存在时沿用它的权限位。
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let path = absolute(path)?;
    let (dir, name) = split_parent(&path)?;
    let (tmp_path, mut tmp) = create_temp(dir, name)?;

    let result = (|| {
        if let Ok(meta) = std::fs::metadata(&path) {
            tmp.set_permissions(meta.permissions())
                .map_err(|e| Error::io("设置权限", &tmp_path, e, hint_permission(dir)))?;
        }
        tmp.write_all(bytes)
            .map_err(|e| Error::io("写入", &tmp_path, e, hint_disk(dir)))?;
        tmp.sync_all()
            .map_err(|e| Error::io("同步", &tmp_path, e, hint_disk(dir)))?;
        drop(tmp);
        std::fs::rename(&tmp_path, &path)
            .map_err(|e| Error::io("替换", &path, e, hint_replace(dir)))?;
        Ok(())
    })();

    if result.is_err() {
        // 临时文件已经不重要，清理失败也不能掩盖原始错误。
        let _ = std::fs::remove_file(&tmp_path);
        return result;
    }
    sync_dir(dir)
}

/// 新建 `path` 并写入 `bytes`，再 fsync。`path` 已存在（包括指向别处的链接）时拒绝，不覆盖、不跟随。
///
/// 用于原生 Windows 上的系统提示文件（PLAN §3.6）：文件名唯一、只写一次，fsync 之后路径才交给
/// hc 或 agent，读的一方不会看到半截内容，所以不需要「临时文件 + rename」。写入失败时删掉已建的文件。
pub fn write_private_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let path = absolute(path)?;
    let (dir, _) = split_parent(&path)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| Error::io("新建", &path, e, hint_permission(dir)))?;
    let result = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| Error::io("写入", &path, e, hint_disk(dir)));
    if result.is_err() {
        drop(file);
        // 半截的文件不能留给 agent 读；清理失败也不能掩盖原始错误。
        let _ = std::fs::remove_file(&path);
    }
    result
}

/// 在 `path` 末尾追加一行（自动补 `\n`），文件不存在就创建。用于 JSONL 日志。
///
/// `line` 不能含换行，否则一条记录会被读成两条。上一次写入如果中途崩溃、
/// 留下没有换行结尾的残行，先补一个 `\n`，让新记录独占一行，残行留给读取方识别。
/// 整行用一次 `write_all` 写入 O_APPEND 文件，再 fsync。
pub fn append_line(path: &Path, line: &str) -> Result<()> {
    if line.contains(['\n', '\r']) {
        return Err(Error::invalid(
            format!("要追加到 {} 的记录含换行符", path.display()),
            "日志每条记录必须是单行；先把内容序列化成单行 JSON 再追加",
        ));
    }
    let path = absolute(path)?;
    let (dir, _) = split_parent(&path)?;
    let existed = path.exists();
    let mut file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(&path)
        .map_err(|e| Error::io("打开", &path, e, hint_permission(dir)))?;

    let mut buf = Vec::with_capacity(line.len() + 2);
    if !ends_with_newline_or_empty(&mut file)
        .map_err(|e| Error::io("读取", &path, e, hint_permission(dir)))?
    {
        buf.push(b'\n');
    }
    buf.extend_from_slice(line.as_bytes());
    buf.push(b'\n');
    file.write_all(&buf)
        .map_err(|e| Error::io("追加", &path, e, hint_disk(dir)))?;
    file.sync_all()
        .map_err(|e| Error::io("同步", &path, e, hint_disk(dir)))?;
    if !existed {
        sync_dir(dir)?;
    }
    Ok(())
}

/// 创建目录（含所有父目录），已存在不报错。
pub fn create_dir_all(path: &Path) -> Result<()> {
    let path = absolute(path)?;
    std::fs::create_dir_all(&path).map_err(|e| {
        Error::io(
            "创建目录",
            &path,
            e,
            "检查上级目录是否存在且可写，或 CREW_HOME 是否指向正确位置",
        )
    })
}

/// 改名并 fsync 目标所在目录。用于交接的 `.prev.md` 轮转等需要保留旧文件的场景。
pub fn rename(from: &Path, to: &Path) -> Result<()> {
    let from = absolute(from)?;
    let to = absolute(to)?;
    let (dir, _) = split_parent(&to)?;
    std::fs::rename(&from, &to).map_err(|e| {
        Error::io("改名", &from, e, hint_replace(dir)).context(format!("→ {}", to.display()))
    })?;
    sync_dir(dir)
}

/// 建软链 `link` → `target`。用于生成 claude 插件目录里的 `skills/<名字>`。
#[cfg(unix)]
pub fn symlink(target: &Path, link: &Path) -> Result<()> {
    let link = absolute(link)?;
    let (dir, _) = split_parent(&link)?;
    std::os::unix::fs::symlink(target, &link).map_err(|e| {
        Error::io("创建软链", &link, e, hint_permission(dir))
            .context(format!("→ {}", target.display()))
    })
}

/// 把目录 `src` 整棵复制到 `dst`（`dst` 不能已存在）。原生 Windows 上代替 [`symlink`] 生成
/// claude 插件目录里的 `skills/<名字>`：建符号链接要开发者模式或管理员权限，目录联接 std 建不了。
/// 插件目录每次上岗都重建，所以 skill 改了下次上岗自动跟上。源目录里的链接按目标内容复制。
#[cfg(windows)]
pub fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    let dst = absolute(dst)?;
    std::fs::create_dir(&dst).map_err(|e| Error::io("创建目录", &dst, e, hint_permission(&dst)))?;
    let entries = std::fs::read_dir(src)
        .map_err(|e| Error::io("读取目录", src, e, "检查该 skill 目录是否存在且可读"))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| Error::io("读取目录", src, e, "检查该 skill 目录是否存在且可读"))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let meta = std::fs::metadata(&from)
            .map_err(|e| Error::io("读取", &from, e, "检查该文件是否存在且可读"))?;
        if meta.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to).map_err(|e| {
                Error::io("复制", &from, e, hint_permission(&dst))
                    .context(format!("→ {}", to.display()))
            })?;
        }
    }
    Ok(())
}

/// 暂存目录名的前缀（PLAN §4.13「原子安装」）。以 `.` 开头，扫描 skill 的 agent 一般会跳过；
/// 崩溃后残留的暂存目录靠这个前缀加里面的 crew 标记识别、清理。
pub const STAGING_PREFIX: &str = ".crew-staging-";

/// 写好、还没换到位的目录：`<parent>/.crew-staging-<pid>-<rand>/<name>/`。
///
/// 多套一层 `<name>/`，暂存期间 `<parent>/.crew-staging-…/SKILL.md` 不存在，只扫一层的 agent
/// 不会把暂存目录当成一个 skill；放在 `parent` 里，保证和目标在同一个文件系统上，rename 才是原子的。
/// 没有交给 [`swap_dir`] 就丢弃时，析构里删掉整个暂存目录。
#[derive(Debug)]
pub struct StagedDir {
    parent: PathBuf,
    root: PathBuf,
    name: String,
}

impl StagedDir {
    /// 暂存根目录 `<parent>/.crew-staging-…`。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 写好内容的目录 `<root>/<name>`。
    pub fn dir(&self) -> PathBuf {
        self.root.join(&self.name)
    }

    /// 换到位之后的路径 `<parent>/<name>`。
    pub fn target(&self) -> PathBuf {
        self.parent.join(&self.name)
    }
}

impl Drop for StagedDir {
    fn drop(&mut self) {
        // 失败路径上的清理；删不掉的残留由下一次 `crew skills` 按前缀和标记清理。
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// 在 `parent` 下建暂存目录，按顺序写入 `files`（`/` 分隔的相对路径和内容），每个文件
/// `sync_all`，再 fsync 建过的目录。`parent` 必须已存在。任一步失败都删掉暂存目录。
///
/// 调用方把标记文件排在第一个：中途崩溃留下的暂存目录里总有标记，下一次才认得出是 crew 的。
pub fn stage_dir(parent: &Path, name: &str, files: &[(&str, &[u8])]) -> Result<StagedDir> {
    let parent = absolute(parent)?;
    check_component(name, name)?;
    for (rel, _) in files {
        rel.split('/').try_for_each(|c| check_component(c, rel))?;
    }
    let root = create_staging_root(&parent)?;
    let staged = StagedDir {
        parent,
        root,
        name: name.to_owned(),
    };
    let top = staged.dir();
    std::fs::create_dir(&top).map_err(|e| Error::io("创建目录", &top, e, hint_permission(&top)))?;
    let mut dirs = vec![top.clone()];
    for (rel, bytes) in files {
        let path = rel.split('/').fold(top.clone(), |p, c| p.join(c));
        let dir = path.parent().unwrap_or(&top).to_path_buf();
        if !dirs.contains(&dir) {
            std::fs::create_dir_all(&dir)
                .map_err(|e| Error::io("创建目录", &dir, e, hint_permission(&top)))?;
            dirs.push(dir);
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| Error::io("新建", &path, e, hint_permission(&top)))?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|e| Error::io("写入", &path, e, hint_disk(&staged.parent)))?;
    }
    // 先同步深的目录，最后是暂存根和 parent：根目录可见时里面的目录项已经落盘。
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for dir in &dirs {
        sync_dir(dir)?;
    }
    sync_dir(&staged.root)?;
    sync_dir(&staged.parent)?;
    Ok(staged)
}

/// [`swap_dir`] 做了什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swap {
    /// 目标原来不存在。
    Created,
    /// 原来的目录被整个换掉。
    Replaced,
}

/// 把暂存好的目录换到 `<parent>/<name>`，然后删掉暂存根目录。
///
/// - `replace == false`（新装）：目标必须不存在，rename 之前再查一次；被别人抢先建了就返回
///   `Conflict`，目标不动。
/// - `replace == true`（升级）：目标必须是普通目录（不是软链）。先把它 rename 进暂存根目录的
///   `old`，再把新目录 rename 到位；第二步失败就把旧目录挪回去。两次 rename 之间目标短暂缺席，
///   但不会出现半新半旧的目录。
///
/// 换到位之后删暂存根目录失败不算失败：内容已经生效，残留由下一次 `crew skills` 清理。
pub fn swap_dir(staged: StagedDir, replace: bool) -> Result<Swap> {
    let target = staged.target();
    let dir = staged.dir();
    let current = std::fs::symlink_metadata(&target);
    let result = match (replace, &current) {
        (false, Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            rename_dir(&dir, &target).map(|()| Swap::Created)
        }
        (true, Ok(meta)) if meta.is_dir() => {
            let old = staged.root().join("old");
            rename_dir(&target, &old)?;
            match rename_dir(&dir, &target) {
                Ok(()) => Ok(Swap::Replaced),
                Err(err) => {
                    // 尽量恢复原样；恢复也失败时旧内容留在暂存目录里，不能再被析构删掉。
                    if std::fs::rename(&old, &target).is_err() {
                        std::mem::forget(staged);
                        return Err(err.context(format!("原目录暂留在 {}", old.display())));
                    }
                    Err(err)
                }
            }
        }
        (_, Err(e)) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(Error::io(
                "读取",
                &target,
                std::io::Error::new(e.kind(), e.to_string()),
                hint_permission(&staged.parent),
            ));
        }
        _ => Err(occupied(&target)),
    };
    let swap = result?;
    sync_dir(&staged.parent)?;
    drop(staged);
    Ok(swap)
}

/// 删除 `<parent>/<name>` 这个目录：先 rename 进新建的暂存根目录，再删暂存根目录。
/// agent 看到的目录要么完整、要么不存在，不会读到删了一半的内容。目标必须是普通目录。
/// rename 之后删除失败不算失败：目标已经不在了，残留由下一次 `crew skills` 清理。
pub fn retire_dir(parent: &Path, name: &str) -> Result<()> {
    let parent = absolute(parent)?;
    check_component(name, name)?;
    let target = parent.join(name);
    match std::fs::symlink_metadata(&target) {
        Ok(meta) if meta.is_dir() => {}
        _ => return Err(occupied(&target)),
    }
    let root = create_staging_root(&parent)?;
    if let Err(err) = rename_dir(&target, &root.join("old")) {
        let _ = std::fs::remove_dir(&root);
        return Err(err);
    }
    sync_dir(&parent)?;
    let _ = std::fs::remove_dir_all(&root);
    Ok(())
}

fn create_staging_root(parent: &Path) -> Result<PathBuf> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let pid = std::process::id();
    loop {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let rand = u64::from(nanos) ^ seq.rotate_left(32);
        let root = parent.join(format!("{STAGING_PREFIX}{pid}-{rand:x}"));
        match std::fs::create_dir(&root) {
            Ok(()) => return Ok(root),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(Error::io("创建目录", &root, e, hint_permission(parent))),
        }
    }
}

fn check_component(component: &str, whole: &str) -> Result<()> {
    let bad = component.is_empty()
        || component == "."
        || component == ".."
        || component.contains(['\\', ':', '\0']);
    if bad {
        return Err(Error::invalid(
            format!("{whole} 不是合法的相对路径"),
            "用 / 分隔的相对路径，不含 .、..、\\、: 和空段",
        ));
    }
    Ok(())
}

fn rename_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::rename(from, to).map_err(|e| {
        // Linux 上换到一个非空目录会失败（ENOTEMPTY）；Windows 上目标存在就失败。
        if std::fs::symlink_metadata(to).is_ok() && std::fs::symlink_metadata(from).is_ok() {
            return occupied(to);
        }
        let hint = if cfg!(windows) {
            "关掉正在使用这个 skill 的 agent（以及打开了其中文件的编辑器）后重试".to_owned()
        } else {
            hint_permission(to.parent().unwrap_or(to))
        };
        Error::io("改名", from, e, hint).context(format!("→ {}", to.display()))
    })
}

fn occupied(target: &Path) -> Error {
    Error::conflict(
        format!("{} 刚被占用，未写入", target.display()),
        "目标刚被占用，重新查看状态后再试（crew skills status）",
    )
}

/// 删除整个目录树；不存在不报错。只用于 crew 自己生成、可随时重建的缓存目录。
pub fn remove_dir_all(path: &Path) -> Result<()> {
    let path = absolute(path)?;
    match std::fs::remove_dir_all(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::io(
            "删除目录",
            &path,
            e,
            "检查目录权限；这是可重建的缓存，也可以手工删除后重试",
        )),
    }
}

/// 删除单个文件；不存在不报错。只用于 crew 自己生成、可随时重建的缓存文件。
pub fn remove_file(path: &Path) -> Result<()> {
    let path = absolute(path)?;
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::io(
            "删除文件",
            &path,
            e,
            "检查文件权限；这是可重建的缓存，也可以手工删除后重试",
        )),
    }
}

/// 员工级排他锁：持有期间其他 crew 进程不能改该员工的记忆、日志与交接。
///
/// 锁文件是 `staff/<name>/.lock`，用 `File::try_lock`（Linux 上是 `flock`）。
/// 锁跟随打开的文件描述，guard 析构或进程退出时自动释放，不会留下“死锁文件”。
#[derive(Debug)]
pub struct StaffLock {
    file: File,
    path: PathBuf,
}

impl StaffLock {
    /// 默认最多等 [`LOCK_TIMEOUT`]。
    pub fn acquire(home: &CrewHome, staff: &StaffName) -> Result<Self> {
        Self::acquire_timeout(home, staff, LOCK_TIMEOUT)
    }

    /// 每 100ms 重试一次，超过 `timeout` 返回 `ErrorKind::Busy`。`timeout` 为 0 时只试一次。
    /// 员工目录必须已存在：锁不负责创建员工。
    pub fn acquire_timeout(home: &CrewHome, staff: &StaffName, timeout: Duration) -> Result<Self> {
        let paths = home.staff(staff);
        if !paths.dir().is_dir() {
            return Err(Error::not_found(
                format!("员工 {staff} 不存在（{}）", paths.dir().display()),
                "用 crew staff 查看已有员工，或先用 crew hire 新建",
            ));
        }
        let path = paths.lock_file();
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| Error::io("打开锁文件", &path, e, hint_permission(paths.dir())))?;

        let deadline = Instant::now() + timeout;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(StaffLock { file, path }),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(e)) => {
                    return Err(Error::io("加锁", &path, e, hint_permission(paths.dir())));
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(Error::busy(
                    format!(
                        "另一个 crew 进程正在写员工 {staff}，等待 {:.1}s 后仍未拿到锁 {}",
                        timeout.as_secs_f64(),
                        path.display()
                    ),
                    format!(
                        "稍后重试；如果确认没有其他 crew 进程在运行，用 fuser {} 查看谁占着锁",
                        path.display()
                    ),
                ));
            }
            std::thread::sleep(LOCK_RETRY.min(deadline - now));
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for StaffLock {
    fn drop(&mut self) {
        // 关闭文件描述同样会释放 flock；显式 unlock 只是让释放时机不依赖 File 的析构顺序。
        let _ = self.file.unlock();
    }
}

fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).map_err(|e| Error::io("解析路径", path, e, "改用绝对路径后重试"))
}

fn split_parent(path: &Path) -> Result<(&Path, &str)> {
    let name = path.file_name().and_then(|n| n.to_str());
    match (path.parent(), name) {
        (Some(dir), Some(name)) => Ok((dir, name)),
        _ => Err(Error::invalid(
            format!("{} 不是可写入的文件路径", path.display()),
            "传入指向具体文件的路径（文件名须为 UTF-8）",
        )),
    }
}

fn create_temp(dir: &Path, name: &str) -> Result<(PathBuf, File)> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let pid = std::process::id();
    loop {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let rand = u64::from(nanos) ^ seq.rotate_left(32);
        let tmp_path = dir.join(format!(".{name}.tmp-{pid}-{rand:x}"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
        {
            Ok(file) => return Ok((tmp_path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(Error::io(
                    "创建临时文件",
                    &tmp_path,
                    e,
                    hint_permission(dir),
                ));
            }
        }
    }
}

fn ends_with_newline_or_empty(file: &mut File) -> std::io::Result<bool> {
    let len = file.seek(SeekFrom::End(0))?;
    if len == 0 {
        return Ok(true);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0u8; 1];
    file.read_exact(&mut last)?;
    Ok(last[0] == b'\n')
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> Result<()> {
    File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|e| Error::io("同步目录", dir, e, hint_disk(dir)))
}

/// std 在 Windows 上没有对目录 fsync 的接口（打开目录要 `FILE_FLAG_BACKUP_SEMANTICS`），
/// 而 NTFS 的目录项改动由文件系统日志保证，rename 返回后元数据不会在崩溃后回退，所以是空操作。
#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> Result<()> {
    Ok(())
}

fn hint_permission(dir: &Path) -> String {
    format!("检查 {} 是否存在且当前用户可写", dir.display())
}

/// 原子替换失败。Windows 上 `rename` 是 `MoveFileExW(MOVEFILE_REPLACE_EXISTING)`，
/// 目标文件被别的程序占用（打开时没有共享删除权限）就会失败，这是最常见的原因。
fn hint_replace(dir: &Path) -> String {
    if cfg!(windows) {
        format!(
            "关闭占用该文件的程序（编辑器、杀毒软件等）后重试；仍失败则{}",
            hint_permission(dir)
        )
    } else {
        hint_permission(dir)
    }
}

fn hint_disk(dir: &Path) -> String {
    format!("检查 {} 所在磁盘是否已满或只读", dir.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorKind;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    fn dir_entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn home_with_staff(name: &str) -> (tempfile::TempDir, CrewHome, StaffName) {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let staff = StaffName::parse(name).unwrap();
        create_dir_all(home.staff(&staff).dir()).unwrap();
        (tmp, home, staff)
    }

    #[test]
    fn write_private_new_refuses_existing() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("hc-a-1-2.md");
        write_private_new(&path, b"first").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"first");

        let err = write_private_new(&path, b"second").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Io);
        assert!(!err.hint().is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), b"first", "已有文件不被覆盖");
        assert_eq!(dir_entries(tmp.path()), ["hc-a-1-2.md"]);
    }

    #[test]
    fn write_atomic_replaces_content_and_leaves_no_temp() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("memory.toml");
        write_atomic(&path, b"first").unwrap();
        write_atomic(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(dir_entries(tmp.path()), ["memory.toml"]);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_keeps_existing_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("f");
        write_atomic(&path, b"a").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_atomic(&path, b"b").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_failure_keeps_old_content() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("ro");
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("profile.toml");
        write_atomic(&path, b"old").unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();

        // root 不受目录权限约束，这条测试在 root 下无法构造失败场景。
        let probe = dir.join("probe");
        let enforced = File::create(&probe).is_err();
        let _ = std::fs::remove_file(&probe);

        let result = write_atomic(&path, b"new");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();

        assert!(enforced, "当前用户能写只读目录（root？），无法验证失败路径");
        let err = result.unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Io);
        assert!(!err.hint().is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert_eq!(dir_entries(&dir), ["profile.toml"]);
    }

    /// Windows 上替换的目标被别的程序占用时：std 打开的文件带共享删除权限，不挡替换；
    /// 没有共享删除权限的打开（多数编辑器、`type` 之类）会让替换失败，原内容不变、不留临时文件。
    #[cfg(windows)]
    #[test]
    fn replace_while_reader_open() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x1;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("memory.toml");
        write_atomic(&path, b"old").unwrap();

        let reader = File::open(&path).unwrap();
        write_atomic(&path, b"new").unwrap();
        drop(reader);
        assert_eq!(std::fs::read(&path).unwrap(), b"new");

        let locker = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        let err = write_atomic(&path, b"newer").unwrap_err();
        drop(locker);
        assert_eq!(err.kind(), ErrorKind::Io);
        assert!(
            err.hint().contains("关闭占用该文件的程序"),
            "{}",
            err.hint()
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(dir_entries(tmp.path()), ["memory.toml"]);
    }

    #[test]
    fn write_atomic_requires_existing_parent() {
        let tmp = tempfile::tempdir().unwrap();
        let err = write_atomic(&tmp.path().join("missing/f"), b"x").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Io);
        assert!(!tmp.path().join("missing").exists());
    }

    #[test]
    fn append_line_appends_and_repairs_torn_tail() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("memory.log");
        append_line(&path, r#"{"op":1}"#).unwrap();
        append_line(&path, r#"{"op":2}"#).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\"op\":1}\n{\"op\":2}\n"
        );

        // 模拟上次写到一半崩溃：残行没有换行结尾。
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(br#"{"op":3"#).unwrap();
        drop(f);
        append_line(&path, r#"{"op":4}"#).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{\"op\":1}\n{\"op\":2}\n{\"op\":3\n{\"op\":4}\n"
        );
    }

    #[test]
    fn append_line_rejects_newlines() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("memory.log");
        let err = append_line(&path, "a\nb").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid);
        assert!(!path.exists());
    }

    #[test]
    fn lock_excludes_second_holder() {
        let (_tmp, home, staff) = home_with_staff("fe-dev");
        let first = StaffLock::acquire(&home, &staff).unwrap();
        assert_eq!(first.path(), home.staff(&staff).lock_file());

        let err = StaffLock::acquire_timeout(&home, &staff, Duration::ZERO).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Busy);

        drop(first);
        StaffLock::acquire_timeout(&home, &staff, Duration::ZERO).unwrap();
    }

    #[test]
    fn lock_times_out_with_hint() {
        let (_tmp, home, staff) = home_with_staff("fe-dev");
        let _held = StaffLock::acquire(&home, &staff).unwrap();
        let start = Instant::now();
        let err =
            StaffLock::acquire_timeout(&home, &staff, Duration::from_millis(200)).unwrap_err();
        let waited = start.elapsed();
        assert_eq!(err.kind(), ErrorKind::Busy);
        assert!(!err.hint().is_empty());
        assert!(err.message().contains("fe-dev"));
        assert!(waited >= Duration::from_millis(200), "只等了 {waited:?}");
        assert!(waited < Duration::from_secs(2), "等了 {waited:?}");
    }

    #[test]
    fn lock_requires_existing_staff() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let staff = StaffName::parse("ghost").unwrap();
        let err = StaffLock::acquire_timeout(&home, &staff, Duration::ZERO).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert!(!home.staff(&staff).dir().exists());
    }

    #[test]
    fn rename_moves_file() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a.md");
        let b = tmp.path().join("a.prev.md");
        write_atomic(&a, b"x").unwrap();
        rename(&a, &b).unwrap();
        assert_eq!(dir_entries(tmp.path()), ["a.prev.md"]);
    }

    #[test]
    fn stage_then_swap_dir_is_atomic_rename() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path();
        let target = parent.join("teamup");

        // 暂存期间：内容在 .crew-staging-…/teamup/ 下，目标不存在，暂存根下没有 SKILL.md。
        let staged = stage_dir(
            parent,
            "teamup",
            &[
                (".crew-skill.json", b"{}"),
                ("SKILL.md", b"v1"),
                ("ref/a.md", b"a"),
            ],
        )
        .unwrap();
        let root_name = staged.root().file_name().unwrap().to_str().unwrap();
        assert!(root_name.starts_with(STAGING_PREFIX), "{root_name}");
        assert_eq!(staged.dir(), staged.root().join("teamup"));
        assert!(!staged.root().join("SKILL.md").exists());
        assert_eq!(std::fs::read(staged.dir().join("ref/a.md")).unwrap(), b"a");
        assert!(!target.exists());
        #[cfg(unix)]
        let staged_ino = {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(staged.dir()).unwrap().ino()
        };

        assert_eq!(swap_dir(staged, false).unwrap(), Swap::Created);
        assert_eq!(dir_entries(parent), ["teamup"], "暂存目录已删");
        assert_eq!(std::fs::read(target.join("SKILL.md")).unwrap(), b"v1");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let ino = std::fs::metadata(&target).unwrap().ino();
            assert_eq!(ino, staged_ino, "整个目录是 rename 过去的，不是逐个复制");
        }

        // 新装时目标已存在：拒绝，目标不动，暂存目录清掉。
        let again = stage_dir(parent, "teamup", &[("SKILL.md", b"x")]).unwrap();
        let err = swap_dir(again, false).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Conflict);
        assert!(err.hint().contains("刚被占用"), "{}", err.hint());
        assert_eq!(dir_entries(parent), ["teamup"]);
        assert_eq!(std::fs::read(target.join("SKILL.md")).unwrap(), b"v1");

        // 升级：整个目录被换掉，旧版本独有的文件不残留。
        let next = stage_dir(parent, "teamup", &[("SKILL.md", b"v2")]).unwrap();
        assert_eq!(swap_dir(next, true).unwrap(), Swap::Replaced);
        assert_eq!(dir_entries(parent), ["teamup"]);
        assert_eq!(dir_entries(&target), ["SKILL.md"]);
        assert_eq!(std::fs::read(target.join("SKILL.md")).unwrap(), b"v2");

        // 升级时目标已不在：拒绝，不凭空建出来。
        retire_dir(parent, "teamup").unwrap();
        assert!(dir_entries(parent).is_empty(), "{:?}", dir_entries(parent));
        let late = stage_dir(parent, "teamup", &[("SKILL.md", b"v3")]).unwrap();
        assert_eq!(
            swap_dir(late, true).unwrap_err().kind(),
            ErrorKind::Conflict
        );
        assert!(dir_entries(parent).is_empty());
    }

    #[test]
    fn stage_dir_rejects_escaping_paths() {
        let tmp = tempfile::tempdir().unwrap();
        for bad in ["../x", "a//b", "/abs", "a/./b", r"a\b", "C:x"] {
            let err = stage_dir(tmp.path(), "s", &[(bad, b"x")]).unwrap_err();
            assert_eq!(err.kind(), ErrorKind::Invalid, "{bad}");
        }
        assert_eq!(
            stage_dir(tmp.path(), "..", &[]).unwrap_err().kind(),
            ErrorKind::Invalid
        );
        assert!(dir_entries(tmp.path()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn retire_dir_refuses_symlink() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        create_dir_all(&real).unwrap();
        symlink(&real, &tmp.path().join("teamup")).unwrap();
        let err = retire_dir(tmp.path(), "teamup").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Conflict);
        assert!(tmp.path().join("teamup").is_symlink());
        assert_eq!(dir_entries(tmp.path()), ["real", "teamup"]);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_and_remove_dir_all() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("target");
        create_dir_all(&target).unwrap();
        let tree = tmp.path().join("tree");
        create_dir_all(&tree).unwrap();
        symlink(&target, &tree.join("link")).unwrap();
        assert_eq!(std::fs::read_link(tree.join("link")).unwrap(), target);
        remove_dir_all(&tree).unwrap();
        assert!(!tree.exists());
        assert!(target.exists(), "删除目录树不应跟随软链");
        remove_dir_all(&tree).unwrap();
    }
}
