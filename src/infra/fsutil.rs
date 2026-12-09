//! 受管文件的唯一写入出口：原子替换、追加一行、员工锁。
//!
//! 受管文件（profile.toml、PROFILE.md、memory.toml、memory.log）
//! 不允许用 `std::fs::write` 直接覆盖：进程中途崩溃会留下截断的文件，
//! 而 `crew run` 读注入时不加锁，必须总能读到完整的快照。

use crate::error::{Error, Result};
use crate::infra::home::{CrewHome, StaffName};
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
                .map_err(|e| Error::io("set permissions on", &tmp_path, e, hint_permission(dir)))?;
        }
        tmp.write_all(bytes)
            .map_err(|e| Error::io("write", &tmp_path, e, hint_disk(dir)))?;
        tmp.sync_all()
            .map_err(|e| Error::io("sync", &tmp_path, e, hint_disk(dir)))?;
        drop(tmp);
        std::fs::rename(&tmp_path, &path)
            .map_err(|e| Error::io("replace", &path, e, hint_replace(dir)))?;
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
        .map_err(|e| Error::io("create", &path, e, hint_permission(dir)))?;
    let result = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| Error::io("write", &path, e, hint_disk(dir)));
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
            format!(
                "the record to append to {} contains a newline",
                path.display()
            ),
            "each log record must be a single line; serialize the value to single-line JSON before appending",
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
        .map_err(|e| Error::io("open", &path, e, hint_permission(dir)))?;

    let mut buf = Vec::with_capacity(line.len() + 2);
    if !ends_with_newline_or_empty(&mut file)
        .map_err(|e| Error::io("read", &path, e, hint_permission(dir)))?
    {
        buf.push(b'\n');
    }
    buf.extend_from_slice(line.as_bytes());
    buf.push(b'\n');
    file.write_all(&buf)
        .map_err(|e| Error::io("append to", &path, e, hint_disk(dir)))?;
    file.sync_all()
        .map_err(|e| Error::io("sync", &path, e, hint_disk(dir)))?;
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
            "create directory",
            &path,
            e,
            "check that the parent directory exists and is writable, or that CREW_HOME points to the right place",
        )
    })
}

/// 同 [`create_dir_all`]，但 unix 上新建的每一层都是 0700（只有自己能读写）；已存在的不改权限。
/// 用于网页 shell 的 shell integration 脚本目录（PLAN §4.26 V4）。
pub fn create_private_dir_all(path: &Path) -> Result<()> {
    let path = absolute(path)?;
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&path).map_err(|e| {
        Error::io(
            "create directory",
            &path,
            e,
            "check that the parent directory exists and is writable, or that CREW_HOME points to the right place",
        )
    })
}

/// 改名并 fsync 目标所在目录。用于整体搬走一个目录（例如删除员工前先把目录移出 `staff/`）。
pub fn rename(from: &Path, to: &Path) -> Result<()> {
    let from = absolute(from)?;
    let to = absolute(to)?;
    let (dir, _) = split_parent(&to)?;
    std::fs::rename(&from, &to).map_err(|e| {
        Error::io("rename", &from, e, hint_replace(dir)).context(format!("→ {}", to.display()))
    })?;
    sync_dir(dir)
}

/// 建软链 `link` → `target`。用于生成 claude 插件目录里的 `skills/<名字>`。
#[cfg(unix)]
pub fn symlink(target: &Path, link: &Path) -> Result<()> {
    let link = absolute(link)?;
    let (dir, _) = split_parent(&link)?;
    std::os::unix::fs::symlink(target, &link).map_err(|e| {
        Error::io("create symlink", &link, e, hint_permission(dir))
            .context(format!("→ {}", target.display()))
    })
}

/// 把目录 `src` 整棵复制到 `dst`（`dst` 不能已存在）。原生 Windows 上代替 [`symlink`] 生成
/// claude 插件目录里的 `skills/<名字>`：建符号链接要开发者模式或管理员权限，目录联接 std 建不了。
/// 插件目录每次上岗都重建，所以 skill 改了下次上岗自动跟上。源目录里的链接按目标内容复制。
#[cfg(windows)]
pub fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    let dst = absolute(dst)?;
    std::fs::create_dir(&dst)
        .map_err(|e| Error::io("create directory", &dst, e, hint_permission(&dst)))?;
    let entries = std::fs::read_dir(src)
        .map_err(|e| Error::io("read", src, e, "check the directory exists and is readable"))?;
    for entry in entries {
        let entry = entry
            .map_err(|e| Error::io("read", src, e, "check the directory exists and is readable"))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let meta = std::fs::metadata(&from)
            .map_err(|e| Error::io("read", &from, e, "check the file exists and is readable"))?;
        if meta.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to).map_err(|e| {
                Error::io("copy", &from, e, hint_permission(&dst))
                    .context(format!("→ {}", to.display()))
            })?;
        }
    }
    Ok(())
}

/// 删除整个目录树；不存在不报错。只用于 `cache/` 下的目录：可随时重建的生成物，以及删除员工时
/// 先移进 `cache/deleting/` 的员工目录（PLAN §4.24）。
pub fn remove_dir_all(path: &Path) -> Result<()> {
    let path = absolute(path)?;
    match std::fs::remove_dir_all(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::io(
            "remove directory",
            &path,
            e,
            "check directory permissions; this is a rebuildable cache, so you can also delete it by hand and retry",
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
            "remove file",
            &path,
            e,
            "check file permissions; this is a rebuildable cache, so you can also delete it by hand and retry",
        )),
    }
}

/// 在 `dir`（安装任务传系统临时目录）下新建只有自己能读写的文件 `<prefix><pid>-<随机>.<ext>`，返回路径与
/// 写句柄。用 `create_new`，不跟随、不覆盖已有的文件；unix 上权限 0600。用于安装脚本的输出（PLAN §4.37.2：
/// 接管道时 serve 一退出脚本就被 SIGPIPE 杀掉），删除也经 [`remove_file`]。
pub fn create_private_temp_in(dir: &Path, prefix: &str, ext: &str) -> Result<(PathBuf, File)> {
    let dir = absolute(dir)?;
    let pid = std::process::id();
    loop {
        let rand = crate::infra::random::hex::<8>()?;
        let path = dir.join(format!("{prefix}{pid}-{rand}.{ext}"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(Error::io(
                    "create temporary file",
                    &path,
                    e,
                    hint_permission(&dir),
                ));
            }
        }
    }
}

/// 员工级排他锁：持有期间其他 crew 进程不能改该员工的记忆与日志。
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
                format!("staff {staff} does not exist ({})", paths.dir().display()),
                "run crew staff to list existing staff, or run crew hire to create one first",
            ));
        }
        let path = paths.lock_file();
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| Error::io("open lock file", &path, e, hint_permission(paths.dir())))?;

        let what = format!("staff {staff}");
        lock_until(&file, &path, timeout, &what, paths.dir())?;
        Ok(StaffLock { file, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// 每 100ms 试一次 `file.try_lock()`，超过 `timeout` 返回 `Busy`；`what` 写进报错（「谁在写什么」）。
fn lock_until(file: &File, path: &Path, timeout: Duration, what: &str, dir: &Path) -> Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(e)) => {
                return Err(Error::io("lock", path, e, hint_permission(dir)));
            }
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(Error::busy(
                format!(
                    "timed out after {:.1}s waiting for lock {}: another crew process is writing {what}",
                    timeout.as_secs_f64(),
                    path.display()
                ),
                format!(
                    "retry later; if no other crew process is running, use fuser {} to see who holds the lock",
                    path.display()
                ),
            ));
        }
        std::thread::sleep(LOCK_RETRY.min(deadline - now));
    }
}

/// 缓存目录里的排他锁（例如 Commander 预渲染的 `prompts/.lock`）：语义同 [`StaffLock`]，
/// 锁文件不存在就创建，父目录必须已存在。
#[derive(Debug)]
pub struct FileLock {
    file: File,
}

impl FileLock {
    /// 最多等 [`LOCK_TIMEOUT`]；`what` 是被保护的东西，写进超时报错。
    pub fn acquire(path: &Path, what: &str) -> Result<Self> {
        let dir = path.parent().unwrap_or(path);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|e| Error::io("open lock file", path, e, hint_permission(dir)))?;
        lock_until(&file, path, LOCK_TIMEOUT, what, dir)?;
        Ok(FileLock { file })
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

impl Drop for StaffLock {
    fn drop(&mut self) {
        // 关闭文件描述同样会释放 flock；显式 unlock 只是让释放时机不依赖 File 的析构顺序。
        let _ = self.file.unlock();
    }
}

fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path)
        .map_err(|e| Error::io("resolve path", path, e, "use an absolute path and retry"))
}

fn split_parent(path: &Path) -> Result<(&Path, &str)> {
    let name = path.file_name().and_then(|n| n.to_str());
    match (path.parent(), name) {
        (Some(dir), Some(name)) => Ok((dir, name)),
        _ => Err(Error::invalid(
            format!("{} is not a writable file path", path.display()),
            "pass a path that points to a file (the file name must be UTF-8)",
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
                    "create temporary file",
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
        .map_err(|e| Error::io("sync directory", dir, e, hint_disk(dir)))
}

/// std 在 Windows 上没有对目录 fsync 的接口（打开目录要 `FILE_FLAG_BACKUP_SEMANTICS`），
/// 而 NTFS 的目录项改动由文件系统日志保证，rename 返回后元数据不会在崩溃后回退，所以是空操作。
#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> Result<()> {
    Ok(())
}

fn hint_permission(dir: &Path) -> String {
    format!(
        "check that {} exists and is writable by the current user",
        dir.display()
    )
}

/// 原子替换失败。Windows 上 `rename` 是 `MoveFileExW(MOVEFILE_REPLACE_EXISTING)`，
/// 目标文件被别的程序占用（打开时没有共享删除权限）就会失败，这是最常见的原因。
fn hint_replace(dir: &Path) -> String {
    if cfg!(windows) {
        format!(
            "close the program holding the file (editor, antivirus, etc.) and retry; if it still fails, {}",
            hint_permission(dir)
        )
    } else {
        hint_permission(dir)
    }
}

fn hint_disk(dir: &Path) -> String {
    format!(
        "check that the disk holding {} is not full or read-only",
        dir.display()
    )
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
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"first",
            "existing file is not overwritten"
        );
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

        assert!(
            enforced,
            "the current user can write to a read-only directory (root?), cannot verify the failure path"
        );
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
            err.hint().contains("close the program holding the file"),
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
        assert!(
            waited >= Duration::from_millis(200),
            "only waited {waited:?}"
        );
        assert!(waited < Duration::from_secs(2), "waited {waited:?}");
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
        assert!(
            target.exists(),
            "removing a directory tree must not follow symlinks"
        );
        remove_dir_all(&tree).unwrap();
    }

    #[test]
    fn private_temp_file_is_owner_only_and_unique() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, _file_a) = create_private_temp_in(tmp.path(), "crew-x-", "log").unwrap();
        let (b, _file_b) = create_private_temp_in(tmp.path(), "crew-x-", "log").unwrap();
        assert_ne!(a, b);
        for path in [&a, &b] {
            assert_eq!(path.parent(), Some(tmp.path()));
            let name = path.file_name().unwrap().to_str().unwrap();
            let prefix = format!("crew-x-{}-", std::process::id());
            assert!(
                name.starts_with(&prefix) && name.ends_with(".log"),
                "{name}"
            );
            #[cfg(unix)]
            assert_eq!(
                std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        remove_file(&a).unwrap();
        assert!(!a.exists());
    }
}
