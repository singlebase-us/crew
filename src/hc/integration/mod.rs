//! 网页 shell 的 shell integration（PLAN §4.26「后端」V4，DESIGN 第 29 条）：照 VS Code 给 bash / zsh /
//! fish 注入脚本，只做一件事——每次显示提示符前用 `OSC 633 ; P ; Cwd=<目录>` 报当前目录。
//!
//! 脚本是二进制里的常量；`crate::shell` 起 shell 前把它们写到 `<CREW_HOME>/cache/shell-integration/<h>/`
//! （[`dir_name`]），包装命令 v2（[`super::shell_command_with`]）把这个目录当 `$1` 传给 `/bin/sh -c`，
//! 由它按 `$SHELL` 选注入方式；文件不在就和 v1 一样直接 `exec "$SHELL"`。这里只放常量和纯函数，
//! 写盘在 `crate::shell`（经 `infra::fsutil`）。

/// 目录里的文件：相对路径与内容。顺序固定，[`dir_name`] 按这个顺序算。
pub const FILES: [(&str, &str); 4] = [
    ("crew.bash", include_str!("crew.bash")),
    ("crew.fish", include_str!("crew.fish")),
    ("zsh/.zshenv", include_str!("zshenv")),
    ("zsh/.zshrc", include_str!("zshrc")),
];

/// `cache/` 下放脚本目录的那一层。
pub const CACHE_SUBDIR: &str = "shell-integration";

/// 脚本目录名：四个文件（相对路径 + NUL + 内容 + NUL，按 [`FILES`] 的顺序）的 64 位 FNV-1a，16 位小写
/// 十六进制。脚本一改就换目录：旧目录留给还没启动完的 shell，不会被改到一半的文件影响。
pub fn dir_name() -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (path, body) in FILES {
        for &b in path
            .as_bytes()
            .iter()
            .chain(b"\0")
            .chain(body.as_bytes())
            .chain(b"\0")
        {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// 路径里会被 shell 解释的字符：目录会被拼进 fish 的 `--init-command "source \"$1/crew.fish\""`，
/// 双引号里的 `"` `$` `\` 都有意义；`` ` `` 与换行顺带排除。带这些字符的目录不注入（退回 v1）。
pub const UNSAFE_CHARS: [char; 6] = ['"', '$', '`', '\\', '\n', '\r'];

/// 目录能不能放进包装命令 v2：绝对路径（`/` 开头）、不含 [`UNSAFE_CHARS`]。不合格时给出原因
/// （stderr 那一行用）。
pub fn check_dir(dir: &str) -> Result<(), String> {
    if !dir.starts_with('/') {
        return Err(format!("{dir:?} is not an absolute path"));
    }
    if let Some(c) = dir.chars().find(|c| UNSAFE_CHARS.contains(c)) {
        return Err(format!(
            "the path {dir:?} contains {c:?}, which the shell would interpret"
        ));
    }
    Ok(())
}

/// 归属判定用：`dir` 是不是包装命令 v2 会传的那种目录——[`check_dir`] 合格，并以
/// `/cache/shell-integration/<16 位小写十六进制>` 结尾。不管是哪个 `<CREW_HOME>`（换过数据目录的旧
/// shell 也认）。
pub fn is_integration_dir(dir: &str) -> bool {
    let Some((parent, name)) = dir.rsplit_once('/') else {
        return false;
    };
    check_dir(dir).is_ok()
        && parent.ends_with(&format!("/cache/{CACHE_SUBDIR}"))
        && name.len() == 16
        && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests;
