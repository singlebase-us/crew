//! `crew update`（ADR 0012 §3.6、PLAN §4.41.5）：假 release 在 `file://` 下，假安装脚本只往沙箱里装一个只会
//! 打印版本的假 crew；被更新的是沙箱里的 crew 副本。unix 专用（假脚本是 sh）。

#![cfg(unix)]

mod common;
#[path = "fixtures/release.rs"]
mod release;

use common::{RunOutput, Sandbox};
use release::{crew_copy, fake_release};
use serde_json::{Value, json};
use std::path::Path;

/// 本次构建的版本（测试二进制与被测 crew 是同一个包）。
const CURRENT: &str = env!("CARGO_PKG_VERSION");

fn run(sb: &Sandbox, exe: &Path, args: &[&str]) -> RunOutput {
    release::retry_busy(|| release::command_for(sb, exe).args(args).output()).into()
}

fn version_of(exe: &Path) -> String {
    let out = release::retry_busy(|| std::process::Command::new(exe).arg("--version").output());
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[test]
fn check_reports_newer_and_exits_0() {
    let mut sb = Sandbox::new();
    fake_release(&mut sb, "99.0.0");
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update", "--check"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        format!(
            "crew 99.0.0 is available (you have {CURRENT}); run crew update\n\n{}\n",
            release::notes_for("99.0.0")
        )
    );
    // 只读：什么都没装，副本还是原来的程序。
    assert_eq!(version_of(&exe), format!("crew {CURRENT}"));
}

#[test]
fn check_without_notes_prints_only_the_verdict() {
    let mut sb = Sandbox::new();
    let release = fake_release(&mut sb, "99.0.0");
    release.publish_with_notes("99.0.0", true, None);
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update", "--check"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        format!("crew 99.0.0 is available (you have {CURRENT}); run crew update\n")
    );
    let json = run(&sb, &exe, &["update", "--check", "--json"]).json();
    assert_eq!(json["notes"], Value::Null);
}

#[test]
fn check_says_up_to_date_when_there_is_nothing_newer() {
    let mut sb = Sandbox::new();
    fake_release(&mut sb, CURRENT);
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update", "--check"]);
    out.assert_code(0);
    assert_eq!(out.stdout, format!("crew {CURRENT} is up to date\n"));
    // 不装：假脚本一次都没被调用。
    let out = run(&sb, &exe, &["update"]);
    out.assert_code(0);
    assert_eq!(out.stdout, format!("crew {CURRENT} is up to date\n"));
}

#[test]
fn check_json_has_the_documented_fields() {
    let mut sb = Sandbox::new();
    fake_release(&mut sb, "99.0.0");
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update", "--check", "--json"]);
    out.assert_code(0);
    let asset = format!(
        "crew-99.0.0-{}-{}.tar.gz",
        std::env::consts::ARCH,
        std::env::consts::OS
    );
    assert_eq!(
        out.json(),
        json!({
            "current": CURRENT, "latest": "99.0.0", "newer": true, "build": "release",
            "exe": exe.display().to_string(), "updatable": true, "problem": null,
            "notes_url": "https://example.invalid/releases/tag/v99.0.0",
            "notes": release::notes_for("99.0.0"), "api_level": 9,
            "asset": { "name": asset, "size": 1234 },
        })
    );
}

#[test]
fn update_runs_that_versions_installer_into_the_exe_dir() {
    let mut sb = Sandbox::new();
    let release = fake_release(&mut sb, "99.0.0");
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        format!("updated crew {CURRENT} → 99.0.0 ({})\n", exe.display())
    );
    // 安装脚本的输出接到 stderr，不进 stdout。
    assert!(
        out.stderr.contains(&format!(
            "installing crew 99.0.0 into {}",
            exe.parent().unwrap().display()
        )),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("installed\n"), "{}", out.stderr);
    assert!(
        out.stderr
            .contains("already running keep the old version until they restart"),
        "{}",
        out.stderr
    );
    // 完整 argv：目录是当前程序所在目录，版本是清单里的目标版本。
    assert_eq!(
        release.installs(),
        [format!(
            "--dir {} --version 99.0.0",
            exe.parent().unwrap().display()
        )]
    );
    assert_eq!(version_of(&exe), "crew 99.0.0");
    // 下载来的脚本与日志不留在临时目录里。
    let left: Vec<_> = std::fs::read_dir(sb.tmp_dir())
        .map(|d| d.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert_eq!(left, Vec::<std::ffi::OsString>::new());
}

#[test]
fn update_json_prints_the_result_and_the_log_stays_on_stderr() {
    let mut sb = Sandbox::new();
    fake_release(&mut sb, "99.0.0");
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update", "--json"]);
    out.assert_code(0);
    assert_eq!(
        out.json(),
        json!({ "from": CURRENT, "to": "99.0.0", "exe": exe.display().to_string(), "problem": null })
    );
}

#[test]
fn version_flag_installs_that_version_even_when_older() {
    let mut sb = Sandbox::new();
    let release = fake_release(&mut sb, "99.0.0");
    release.publish("0.0.0", false);
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update", "--version", "0.0.0"]);
    out.assert_code(0);
    assert_eq!(
        release.installs(),
        [format!(
            "--dir {} --version 0.0.0",
            exe.parent().unwrap().display()
        )]
    );
    assert_eq!(version_of(&exe), "crew 0.0.0");
}

#[test]
fn bad_usage_exits_2() {
    let mut sb = Sandbox::new();
    fake_release(&mut sb, "99.0.0");
    let exe = crew_copy(&sb);
    for args in [
        &["update", "--version", "0.2"][..],
        &["update", "--version", "latest"],
        &["update", "--check", "--version", "0.2.0"],
    ] {
        let out = run(&sb, &exe, args);
        out.assert_code(2);
    }
    let out = run(&sb, &exe, &["update", "--version", "0.2"]);
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
}

#[test]
fn source_build_is_refused_with_a_hint() {
    let mut sb = Sandbox::new();
    let release = fake_release(&mut sb, "99.0.0");
    sb.set_env("CREW_BUILD_CHANNEL", "source");
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr
            .starts_with("crew: this crew was built from source (commit "),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("(for example make install-linux)"),
        "{}",
        out.stderr
    );
    assert_eq!(release.installs(), Vec::<String>::new());
    assert_eq!(version_of(&exe), format!("crew {CURRENT}"));

    // --check 照常告诉用户有新版本，另起一行说明为什么不会替换；JSON 里 updatable 为假、带 problem。
    let out = run(&sb, &exe, &["update", "--check"]);
    out.assert_code(0);
    assert!(
        out.stdout
            .ends_with("\nnote: this crew was built from source (commit ")
            || out
                .stdout
                .contains("\nnote: this crew was built from source (commit "),
        "{}",
        out.stdout
    );
    let check: Value = run(&sb, &exe, &["update", "--check", "--json"]).json();
    assert_eq!(check["build"], "source");
    assert_eq!(check["updatable"], false);
    assert!(
        check["problem"]["hint"]
            .as_str()
            .unwrap()
            .contains("make install-linux"),
        "{check}"
    );
}

#[test]
fn unwritable_dir_is_refused_with_a_hint() {
    use std::os::unix::fs::PermissionsExt;
    let mut sb = Sandbox::new();
    fake_release(&mut sb, "99.0.0");
    let exe = crew_copy(&sb);
    let bin = exe.parent().unwrap();
    std::fs::set_permissions(bin, std::fs::Permissions::from_mode(0o555)).unwrap();
    let restore = || std::fs::set_permissions(bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    // root 不受目录权限限制，这时没法造出「不可写」，跳过。
    if std::fs::File::create(bin.join(".probe")).is_ok() {
        restore();
        return;
    }
    let out = run(&sb, &exe, &["update"]);
    restore();
    out.assert_refused_with_hint();
    assert!(
        out.stderr
            .contains(&format!("cannot write to {}", bin.display())),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("sh -s -- --dir ~/.local/bin"),
        "{}",
        out.stderr
    );
}

#[test]
fn network_failure_exits_3_with_hint() {
    let mut sb = Sandbox::new();
    fake_release(&mut sb, "99.0.0");
    let nowhere = format!("file://{}/nowhere", sb.root().display());
    sb.set_env("CREW_RELEASES_URL", nowhere);
    let exe = crew_copy(&sb);
    for args in [&["update", "--check"][..], &["update"]] {
        let out = run(&sb, &exe, args);
        out.assert_code(3);
        assert!(
            out.stderr.starts_with("crew: cannot fetch file://") && out.stderr.contains("\nhint: "),
            "{}",
            out.stderr
        );
        assert!(
            out.stderr
                .contains("hint: the release is not public yet, or the version does not exist")
                || out.stderr.contains("hint: check the network or proxy"),
            "{}",
            out.stderr
        );
    }
}

#[test]
fn releases_url_must_be_https_or_file() {
    let mut sb = Sandbox::new();
    fake_release(&mut sb, "99.0.0");
    sb.set_env("CREW_RELEASES_URL", "http://example.invalid/releases");
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update", "--check"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr
            .starts_with("crew: CREW_RELEASES_URL must start with https:// or file://"),
        "{}",
        out.stderr
    );
}

#[test]
fn unknown_manifest_schema_exits_1_with_the_one_line_command() {
    let mut sb = Sandbox::new();
    let release = fake_release(&mut sb, "99.0.0");
    let path = release.root.join("latest/download/crew-release.json");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("\"schema\":1", "\"schema\":2")).unwrap();
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update", "--check"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("this crew reads schema 1")
            && out
                .stderr
                .contains("hint: install the newer crew with the one-line command: curl -fsSL "),
        "{}",
        out.stderr
    );
}

#[test]
fn installer_that_leaves_the_old_version_exits_3() {
    let mut sb = Sandbox::new();
    sb.set_env("FAKE_INSTALL_MODE", "keep");
    let release = fake_release(&mut sb, "99.0.0");
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update"]);
    out.assert_code(3);
    assert!(
        out.stderr.contains(&format!(
            "crew: the install script finished but {} still reports {CURRENT}\nhint: ",
            exe.display()
        )),
        "{}",
        out.stderr
    );
    assert_eq!(release.installs().len(), 1);
    assert_eq!(out.stdout, "");
}

#[test]
fn failing_installer_exits_3_and_shows_its_output() {
    let mut sb = Sandbox::new();
    sb.set_env("FAKE_INSTALL_MODE", "fail");
    fake_release(&mut sb, "99.0.0");
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update", "--json"]);
    out.assert_code(3);
    assert!(out.stderr.contains("disk full"), "{}", out.stderr);
    assert!(
        out.stderr
            .contains("crew: the install script exited with code 4\nhint: "),
        "{}",
        out.stderr
    );
    let result = out.json();
    assert_eq!(result["to"], "99.0.0");
    assert_eq!(
        result["problem"]["error"],
        "the install script exited with code 4"
    );
    assert_eq!(version_of(&exe), format!("crew {CURRENT}"));
}

#[test]
fn installer_is_not_run_when_the_release_has_no_build_for_this_platform() {
    let mut sb = Sandbox::new();
    let release = fake_release(&mut sb, "99.0.0");
    let path = release.root.join("latest/download/crew-release.json");
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    manifest["assets"] = json!([]);
    manifest["missing"] = json!([{
        "kind": "cli", "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
        "reason": "no SDK on the build machine"
    }]);
    std::fs::write(&path, manifest.to_string()).unwrap();
    let exe = crew_copy(&sb);
    let out = run(&sb, &exe, &["update"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("crew 99.0.0 has no build for")
            && out.stderr.contains("(no SDK on the build machine)"),
        "{}",
        out.stderr
    );
    assert_eq!(release.installs(), Vec::<String>::new());
}
