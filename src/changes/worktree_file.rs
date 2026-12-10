//! 工作区文件读取。调用方提供本轮 status 中的路径，读取时再核对实际父目录。

use super::parse;
use crate::error::{Error, Result};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const REFRESH: &str = "refresh the list; the file may have been committed or reverted";

pub(super) fn validate(path: &str) -> Result<&Path> {
    if path.len() > 4096
        || path.contains('\0')
        || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        || (cfg!(windows) && (path.contains('\\') || path.contains(':')))
    {
        return Err(Error::invalid(
            format!("invalid worktree path {path:?}"),
            "use a relative path inside the worktree",
        ));
    }
    Ok(Path::new(path))
}

#[derive(Debug)]
pub(super) enum Contents {
    Bytes(Vec<u8>),
    TooLarge(u64),
}

pub(super) fn checked_path(
    root: &Path,
    path: &str,
    address: &str,
    status: &parse::Status<'_>,
) -> Result<PathBuf> {
    let relative = validate(path)?;
    if !status
        .files
        .iter()
        .any(|file| file.path == path.as_bytes() || file.orig == Some(path.as_bytes()))
    {
        return Err(Error::not_found(
            format!("{path} is not among the uncommitted changes of {address}"),
            REFRESH,
        ));
    }
    let root = fs::canonicalize(root).map_err(|err| Error::io("resolve", root, err, REFRESH))?;
    let parent = root.join(relative.parent().unwrap_or(Path::new("")));
    let resolved =
        fs::canonicalize(&parent).map_err(|err| Error::io("resolve", &parent, err, REFRESH))?;
    if !resolved.starts_with(&root) {
        return Err(Error::refused(
            format!("{path} leads outside the worktree through a symbolic link"),
            "use a path whose parent is inside the worktree",
        ));
    }
    Ok(resolved.join(
        relative
            .file_name()
            .ok_or_else(|| Error::invalid("missing file name", REFRESH))?,
    ))
}

pub(super) fn read(
    root: &Path,
    path: &str,
    address: &str,
    status: &parse::Status<'_>,
    cap: u64,
) -> Result<Contents> {
    let full = checked_path(root, path, address, status)?;
    let read_error = |err| Error::io("read", &full, err, REFRESH);
    let metadata = fs::symlink_metadata(&full).map_err(read_error)?;
    if metadata.is_dir() {
        return Err(Error::refused(
            format!("{path} is a nested repository"),
            "open the nested repository separately",
        ));
    }
    let bytes = if metadata.file_type().is_symlink() {
        let target = fs::read_link(&full).map_err(read_error)?;
        #[cfg(unix)]
        let bytes = {
            use std::os::unix::ffi::OsStrExt;
            target.as_os_str().as_bytes().to_vec()
        };
        #[cfg(not(unix))]
        let bytes = target.to_string_lossy().into_owned().into_bytes();
        bytes
    } else {
        if !metadata.is_file() {
            return Err(Error::refused(
                format!("{path} is not a regular file"),
                "choose a regular file or symbolic link",
            ));
        }
        if metadata.len() > cap {
            return Ok(Contents::TooLarge(metadata.len()));
        }
        let file = File::open(&full).map_err(read_error)?;
        let mut bytes = Vec::new();
        (&file)
            .take(cap.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(read_error)?;
        if bytes.len() as u64 > cap {
            return Ok(Contents::TooLarge(
                file.metadata()
                    .map_err(read_error)?
                    .len()
                    .max(bytes.len() as u64),
            ));
        }
        bytes
    };
    if bytes.len() as u64 > cap {
        return Ok(Contents::TooLarge(bytes.len() as u64));
    }
    Ok(Contents::Bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorKind;

    #[test]
    fn only_listed_relative_paths_are_read() {
        let root = tempfile::tempdir().unwrap();
        for path in ["/f", "d/../f", "d/./f", "d//f", "d/f/"] {
            assert_eq!(validate(path).unwrap_err().kind(), ErrorKind::Invalid);
        }
        fs::write(root.path().join("f"), b"abc").unwrap();
        assert_eq!(
            read(
                root.path(),
                "f",
                "t1",
                &parse::status(b"1 M. N... 100644 100644 100644 a a other\0").unwrap(),
                5
            )
            .unwrap_err()
            .kind(),
            ErrorKind::NotFound
        );
        assert!(matches!(
            read(
                root.path(),
                "f",
                "t1",
                &parse::status(b"1 M. N... 100644 100644 100644 a a f\0").unwrap(),
                2
            )
            .unwrap(),
            Contents::TooLarge(3)
        ));
    }

    #[test]
    #[cfg(unix)]
    fn a_linked_middle_directory_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        fs::write(other.path().join("f"), b"outside").unwrap();
        std::os::unix::fs::symlink(other.path(), root.path().join("d")).unwrap();
        let err = read(
            root.path(),
            "d/f",
            "t1",
            &parse::status(b"1 M. N... 100644 100644 100644 a a d/f\0").unwrap(),
            100,
        )
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Refused);
        assert_eq!(
            err.message(),
            "d/f leads outside the worktree through a symbolic link"
        );
    }

    #[test]
    #[cfg(unix)]
    fn final_symlink_is_read_as_link_text() {
        let root = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("target", root.path().join("link")).unwrap();
        assert!(
            matches!(read(root.path(), "link", "t1", &parse::status(b"1 M. N... 100644 100644 100644 a a link\0").unwrap(), 100).unwrap(), Contents::Bytes(data) if data == b"target")
        );
    }
}
