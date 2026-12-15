use super::*;
use crate::error::ErrorKind;

const REINSTALL: &str = "curl -fsSL https://example.invalid/install.sh | sh";

/// ADR 0012 §3.2 的样例，加一个不认识的字段（读的一方要忽略它）。
const SAMPLE: &str = r#"{
  "schema": 1, "name": "crew", "version": "0.1.0", "tag": "v0.1.0", "commit": "956b8bb",
  "date": "2026-12-20", "api_level": 9, "future_field": [1, 2],
  "notes_url": "https://github.com/singlebase-us/crew/releases/tag/v0.1.0",
  "assets": [
    { "name": "crew-0.1.0-x86_64-unknown-linux-musl.tar.gz", "kind": "cli", "os": "linux", "arch": "x86_64",
      "target": "x86_64-unknown-linux-musl", "size": 3456789, "sha256": "aa" },
    { "name": "crew-0.1.0-x64-setup.exe", "kind": "app", "os": "windows", "arch": "x86_64",
      "target": "x86_64-pc-windows-gnu", "size": 6200000, "sha256": "bb" },
    { "name": "install.sh", "kind": "installer", "os": null, "arch": null, "target": null, "size": 5000, "sha256": "cc" }
  ],
  "missing": [
    { "kind": "cli", "os": "macos", "arch": "aarch64", "reason": "no macOS SDK on the build machine" }
  ]
}"#;

#[test]
fn manifest_picks_the_asset_for_this_platform() {
    let manifest = Manifest::parse(SAMPLE.as_bytes(), REINSTALL).unwrap();
    assert_eq!(manifest.version, "0.1.0");
    assert_eq!(manifest.api_level, Some(9));
    let name = |os, arch| manifest.asset_for(os, arch).map(|a| a.name.as_str());
    assert_eq!(
        name("linux", "x86_64"),
        Some("crew-0.1.0-x86_64-unknown-linux-musl.tar.gz")
    );
    // Windows 取 app 安装包，不取 CLI 压缩包或安装脚本。
    assert_eq!(name("windows", "x86_64"), Some("crew-0.1.0-x64-setup.exe"));
    assert_eq!(name("linux", "aarch64"), None);
    assert_eq!(name("macos", "aarch64"), None);
    assert_eq!(
        manifest.missing_reason("macos", "aarch64"),
        Some("no macOS SDK on the build machine")
    );
    assert_eq!(manifest.missing_reason("linux", "aarch64"), None);
}

#[test]
fn manifest_notes_are_optional_and_kept_verbatim() {
    let manifest = Manifest::parse(SAMPLE.as_bytes(), REINSTALL).unwrap();
    assert_eq!(manifest.notes, None);
    let with_notes = r####"{"schema": 1, "version": "0.2.0",
        "notes": "### Added\n\n- A \"quoted\" thing, 中文.\n\n### Upgrade notes\n\n- Restart."}"####;
    let manifest = Manifest::parse(with_notes.as_bytes(), REINSTALL).unwrap();
    assert_eq!(
        manifest.notes.as_deref(),
        Some("### Added\n\n- A \"quoted\" thing, 中文.\n\n### Upgrade notes\n\n- Restart.")
    );
}

#[test]
fn manifest_refuses_an_unknown_schema() {
    for text in [
        r#"{"schema": 2, "version": "0.1.0"}"#,
        r#"{"version": "0.1.0"}"#,
        r#"{"schema": "1", "version": "0.1.0"}"#,
    ] {
        let err = Manifest::parse(text.as_bytes(), REINSTALL).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Refused, "{text}");
        assert_eq!(err.exit_code(), 1);
        assert!(
            err.message().contains("this crew reads schema 1"),
            "{}",
            err.message()
        );
        assert_eq!(
            err.hint(),
            format!("install the newer crew with the one-line command: {REINSTALL}")
        );
    }
}

#[test]
fn manifest_that_is_not_a_valid_release_is_an_external_error() {
    for text in [
        "not json",
        r#"{"schema": 1}"#,
        r#"{"schema": 1, "version": "0.1"}"#,
        r#"{"schema": 1, "version": "0.1.0-rc1"}"#,
        r#"{"schema": 1, "version": "0.1.0", "assets": "x"}"#,
    ] {
        let err = Manifest::parse(text.as_bytes(), REINSTALL).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::External, "{text}");
        assert!(err.message().starts_with("cannot read crew-release.json: "));
    }
}

#[test]
fn versions_are_three_numbers_compared_numerically() {
    assert!(Version::parse("0.10.0") > Version::parse("0.9.9"));
    assert!(Version::parse("1.0.0") > Version::parse("0.99.99"));
    for bad in [
        "",
        "1",
        "1.2",
        "1.2.3.4",
        "1.2.x",
        "1.2.3-rc1",
        "1..3",
        "+1.2.3",
        " 1.2.3",
    ] {
        assert_eq!(Version::parse(bad), None, "{bad:?}");
    }
}
