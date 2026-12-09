//! 假 `curl`（PLAN §4.37.6，unix）：放进沙箱的 `bin/`，`PATH` 只给它加 `/usr/bin:/bin`，不联网。
//!
//! 每次调用把 argv 用 NUL 分隔追加到日志，再写 `__CALL__`。最后一个参数是 `install.sh` 时输出一段
//! 脚本（交给 `| sh` 跑）：把假 hc 复制到 `$HOME/.local/bin/hc`；是 `latest.json` 时输出清单。
//! `FAKE_CURL_MODE`：`fail` 在 stderr 打一行后 exit 6（网络不通）；`empty` 什么都不输出、exit 0
//! （`curl … | sh` 里 sh 照样以 0 退出）；`slow` 让安装脚本先睡 2 秒。

use super::{Sandbox, fake_hc};
use std::path::PathBuf;

pub const LATEST: &str = r#"{"version":"0.1.23","generation":1,"notes":"x"}"#;

pub struct FakeCurl {
    pub bin: PathBuf,
    pub log: PathBuf,
}

/// 写假 curl，并让之后启动的 crew 不带 `CREW_HC`、`PATH` 为 `<bin>:/usr/bin:/bin`。
pub fn install(sb: &mut Sandbox) -> FakeCurl {
    use std::os::unix::fs::PermissionsExt;
    let bin = sb.root().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let log = sb.root().join("curl.log");
    let hc = fake_hc();
    let script = format!(
        r#"#!/bin/sh
for a in "$@"; do printf '%s\0' "$a" >> '{log}'; done
printf '__CALL__\0' >> '{log}'
if [ "$FAKE_CURL_MODE" = fail ]; then echo "curl: (6) Could not resolve host: releases.herdr.dev" >&2; exit 6; fi
for a in "$@"; do last=$a; done
case "$last" in
  */install.sh)
    [ "$FAKE_CURL_MODE" = empty ] && exit 0
    [ "$FAKE_CURL_MODE" = slow ] && echo 'echo downloading; sleep 2'
    echo 'mkdir -p "$HOME/.local/bin" && cp '"'{hc}'"' "$HOME/.local/bin/hc" && echo installed'
    ;;
  */latest.json) printf '%s\n' '{latest}' ;;
esac
"#,
        log = log.display(),
        hc = hc.display(),
        latest = LATEST,
    );
    let curl = bin.join("curl");
    std::fs::write(&curl, script).unwrap();
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    sb.without_hc()
        .path(format!("{}:/usr/bin:/bin", bin.display()));
    FakeCurl { bin, log }
}

impl FakeCurl {
    /// 每次调用的 argv（不含程序名）。
    pub fn calls(&self) -> Vec<Vec<String>> {
        let bytes = std::fs::read(&self.log).unwrap_or_default();
        let mut calls = Vec::new();
        let mut current = Vec::new();
        for part in bytes.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            let part = String::from_utf8_lossy(part).into_owned();
            if part == "__CALL__" {
                calls.push(std::mem::take(&mut current));
            } else {
                current.push(part);
            }
        }
        calls
    }
}
