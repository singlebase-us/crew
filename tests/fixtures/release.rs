//! 自更新测试的公共件（`tests/cli_update.rs`、`tests/serve_update.rs` 用 `#[path]` 引入，不经网络）：
//! 在沙箱里摆一个 `file://` 的假 release（目录布局同 ADR 0012 §3.2：最新版 `latest/download/<资产>`，
//! 指定版本 `download/v<版本>/<资产>`）、一份假 `install.sh`（记 argv，再装一个只会打印版本的假 crew），
//! 以及一份沙箱里的 crew 副本。**更新只许碰这份副本**：真的 `target/debug/crew` 是各 worktree 共用的，
//! 假脚本也拒绝装到沙箱之外的目录。

use super::common::{Sandbox, crew_bin};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 假安装脚本。`FAKE_INSTALL_MODE`：`fail` 打一行后 exit 4；`keep` 什么都不装、exit 0（版本不变）；
/// `slow` 先睡 3 秒再装。
const INSTALL_SH: &str = r#"#!/bin/sh
printf '%s\n' "$*" >> "$FAKE_INSTALL_LOG"
dir=''; version=''
while [ $# -gt 0 ]; do
  case "$1" in
    --dir) dir=$2; shift 2;;
    --version) version=$2; shift 2;;
    *) shift;;
  esac
done
case "$dir" in
  "$FAKE_INSTALL_ROOT"/*) ;;
  *) echo "refusing to install into $dir" >&2; exit 9;;
esac
echo "installing crew $version into $dir"
[ "$FAKE_INSTALL_MODE" = fail ] && { echo "disk full"; exit 4; }
[ "$FAKE_INSTALL_MODE" = keep ] && exit 0
[ "$FAKE_INSTALL_MODE" = slow ] && sleep 3
tmp="$dir/.crew.new.$$"
printf '#!/bin/sh\necho "crew %s"\n' "$version" > "$tmp"
chmod 755 "$tmp"
mv -f "$tmp" "$dir/crew"
echo installed
"#;

pub struct FakeRelease {
    pub root: PathBuf,
    /// 假安装脚本每次被调用时的 argv（一次一行，`$*`）。
    pub install_log: PathBuf,
}

/// 摆一个最新版是 `version` 的假 release，并让之后启动的 crew 用它（`CREW_RELEASES_URL`）、当作发布构建
/// （`CREW_BUILD_CHANNEL=release`）。
pub fn fake_release(sb: &mut Sandbox, version: &str) -> FakeRelease {
    let root = sb.root().join("releases");
    let install_log = sb.root().join("install.log");
    let release = FakeRelease {
        root: root.clone(),
        install_log: install_log.clone(),
    };
    release.publish(version, true);
    let sandbox_root = sb.root().to_path_buf();
    sb.set_env("CREW_RELEASES_URL", format!("file://{}", root.display()))
        .set_env("CREW_BUILD_CHANNEL", "release")
        .set_env("FAKE_INSTALL_LOG", &install_log)
        .set_env("FAKE_INSTALL_ROOT", sandbox_root);
    release
}

/// 假清单里的更新日志：多行、带子标题与反引号，页面与 `--check` 都要原样带过。
pub fn notes_for(version: &str) -> String {
    format!(
        "### Added\n\n- Fake feature of {version}, with `code`.\n\n### Upgrade notes\n\n- Restart `crew serve`."
    )
}

impl FakeRelease {
    /// 摆 `download/v<version>/`；`latest` 为真时同时摆 `latest/download/`。清单带 `notes_for(version)`。
    pub fn publish(&self, version: &str, latest: bool) {
        self.publish_with_notes(version, latest, Some(&notes_for(version)));
    }

    /// 同 `publish`，`notes` 为 `None` 时清单里没有 `notes` 字段（ADR 0012 增补之前的旧清单）。
    pub fn publish_with_notes(&self, version: &str, latest: bool, notes: Option<&str>) {
        let asset = format!(
            "crew-{version}-{}-{}.tar.gz",
            std::env::consts::ARCH,
            std::env::consts::OS
        );
        let mut manifest = json!({
            "schema": 1, "name": "crew", "version": version, "tag": format!("v{version}"),
            "commit": "abc1234", "date": "2026-12-20", "api_level": 9,
            "notes_url": format!("https://example.invalid/releases/tag/v{version}"),
            "assets": [
                { "name": asset, "kind": "cli", "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
                  "target": "x", "size": 1234, "sha256": "0".repeat(64) },
                { "name": "install.sh", "kind": "installer", "os": null, "arch": null, "target": null,
                  "size": INSTALL_SH.len(), "sha256": "1".repeat(64) },
            ],
            "missing": [],
        });
        if let Some(notes) = notes {
            manifest["notes"] = json!(notes);
        }
        let mut dirs = vec![self.root.join("download").join(format!("v{version}"))];
        if latest {
            dirs.push(self.root.join("latest").join("download"));
        }
        for dir in dirs {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("crew-release.json"), manifest.to_string()).unwrap();
            std::fs::write(dir.join("install.sh"), INSTALL_SH).unwrap();
        }
    }

    /// 假安装脚本被调用的次数与每次的参数。
    pub fn installs(&self) -> Vec<String> {
        std::fs::read_to_string(&self.install_log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

/// 沙箱里的 crew 副本 `<沙箱>/bin/crew`（更新要换掉的就是它），返回它的路径。
pub fn crew_copy(sb: &Sandbox) -> PathBuf {
    let bin = sb.root().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let exe = bin.join("crew");
    std::fs::copy(crew_bin(), &exe).unwrap();
    exe
}

/// 与 `sb.command()` 同一份环境与工作目录、只是程序换成 `exe`。
pub fn command_for(sb: &Sandbox, exe: &Path) -> Command {
    let base = sb.command();
    let mut cmd = Command::new(exe);
    cmd.env_clear();
    for (key, value) in base.get_envs() {
        if let Some(value) = value {
            cmd.env(key, value);
        }
    }
    if let Some(dir) = base.get_current_dir() {
        cmd.current_dir(dir);
    }
    cmd
}

/// 并行的测试线程刚拷完 crew 副本时，别的线程此刻 fork 出的子进程还带着那个写句柄，exec 会得到
/// `ETXTBSY`（"Text file busy"）；句柄在子进程 exec 后就关了，稍等重试即可。
pub fn retry_busy<T>(mut spawn: impl FnMut() -> std::io::Result<T>) -> T {
    for _ in 0..100 {
        match spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            other => return other.expect("启动 crew"),
        }
    }
    spawn().expect("启动 crew")
}
