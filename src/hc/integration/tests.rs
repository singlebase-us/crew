use super::*;

#[test]
fn integration_dir_is_named_after_the_script_contents() {
    let name = dir_name();
    assert_eq!(name.len(), 16);
    assert!(
        name.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    assert_eq!(name, dir_name(), "同样的内容，同一个目录");
    // 算法：FNV-1a 64 依次喂「路径 NUL 内容 NUL」。
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed: Vec<u8> = Vec::new();
    for (path, body) in FILES {
        feed.extend_from_slice(path.as_bytes());
        feed.push(0);
        feed.extend_from_slice(body.as_bytes());
        feed.push(0);
    }
    for b in feed {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    assert_eq!(name, format!("{hash:016x}"));
}

#[test]
fn integration_dir_shape_is_checked() {
    let ok = "/home/u/.crew/cache/shell-integration/0123456789abcdef";
    assert!(is_integration_dir(ok));
    assert!(check_dir(ok).is_ok());
    for bad in [
        "home/u/.crew/cache/shell-integration/0123456789abcdef",
        "/home/u/.crew/cache/shell-integration/0123456789ABCDEF",
        "/home/u/.crew/cache/shell-integration/0123456789abcde",
        "/home/u/.crew/cache/other/0123456789abcdef",
        "/home/u/.crew/shell-integration/0123456789abcdef",
        "/home/$USER/.crew/cache/shell-integration/0123456789abcdef",
        "/home/u\"x/.crew/cache/shell-integration/0123456789abcdef",
        "/home/u\n/.crew/cache/shell-integration/0123456789abcdef",
        "/tmp/x/cache/shell-integration/0123456789abcdef/",
    ] {
        assert!(!is_integration_dir(bad), "{bad:?}");
    }
    assert_eq!(
        check_dir("/a/b`c"),
        Err("the path \"/a/b`c\" contains '`', which the shell would interpret".to_owned())
    );
    assert_eq!(
        check_dir("a/b"),
        Err("\"a/b\" is not an absolute path".to_owned())
    );
}

fn body(path: &str) -> &'static str {
    FILES
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, b)| *b)
        .unwrap()
}

/// 一行一行地找：`needles` 要按顺序出现在不同的行上。
fn in_order(text: &str, needles: &[&str]) -> bool {
    let mut lines = text.lines();
    needles
        .iter()
        .all(|needle| lines.by_ref().any(|line| line.trim() == *needle))
}

#[test]
fn bash_script_sources_bashrc_before_adding_the_hook() {
    let bash = body("crew.bash");
    assert!(
        in_order(
            bash,
            &[
                "if [ -n \"${CREWSH_INTEGRATION-}\" ]; then",
                "return 0",
                ". /etc/bash.bashrc",
                ". ~/.bashrc",
                "builtin printf '\\e]633;P;Cwd=%s\\a' \"$__crew_escaped\"",
                "PROMPT_COMMAND=(__crew_cwd \"${PROMPT_COMMAND[@]}\")",
                "PROMPT_COMMAND=\"__crew_cwd${PROMPT_COMMAND:+; $PROMPT_COMMAND}\"",
            ]
        ),
        "{bash}"
    );
    // 防重入的变量不导出：嵌套的 bash 不经 --init-file，本来就不会读这个脚本。
    assert!(!bash.contains("export CREWSH_INTEGRATION"));
}

#[test]
fn zsh_scripts_restore_the_user_zdotdir_and_histfile() {
    let env = body("zsh/.zshenv");
    assert!(
        in_order(
            env,
            &[
                "__crew_zdotdir=$ZDOTDIR",
                "ZDOTDIR=$CREWSH_USER_ZDOTDIR",
                "unset ZDOTDIR",
                "source ${ZDOTDIR:-$HOME}/.zshenv",
                "export CREWSH_USER_ZDOTDIR=${ZDOTDIR-}",
                "export ZDOTDIR=$__crew_zdotdir",
            ]
        ),
        "{env}"
    );
    let rc = body("zsh/.zshrc");
    assert!(
        in_order(
            rc,
            &[
                "export ZDOTDIR=$CREWSH_USER_ZDOTDIR",
                "unset ZDOTDIR",
                "unset CREWSH_USER_ZDOTDIR",
                "if [[ -n ${HISTFILE-} && $HISTFILE == $__crew_zdotdir/* ]]; then",
                "HISTFILE=${ZDOTDIR:-$HOME}/${HISTFILE:t}",
                "if [[ -o rcs && -r ${ZDOTDIR:-$HOME}/.zshrc ]]; then",
                "source ${ZDOTDIR:-$HOME}/.zshrc",
                "builtin printf '\\e]633;P;Cwd=%s\\a' \"$__crew_escaped\"",
                "add-zsh-hook precmd __crew_cwd",
            ]
        ),
        "{rc}"
    );
}

#[test]
fn fish_script_reports_on_fish_prompt() {
    let fish = body("crew.fish");
    assert!(
        in_order(
            fish,
            &[
                "status is-interactive; or exit",
                "function __crew_cwd --on-event fish_prompt",
                "printf '\\e]633;P;Cwd=%s\\a' (__crew_escape $PWD)",
            ]
        ),
        "{fish}"
    );
}

/// 脚本里不出现 crew 自己的环境变量名：包装命令已经 unset 了它们，脚本也不该依赖。
#[test]
fn scripts_use_only_the_crewsh_prefix() {
    for (path, body) in FILES {
        for line in body.lines() {
            assert!(
                !line.replace("CREWSH_", "").contains("CREW_"),
                "{path}: {line}"
            );
        }
    }
}
