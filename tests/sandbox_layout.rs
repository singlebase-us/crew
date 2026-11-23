//! `tests/common` 按 `current_exe()` 找 crew 与假 hc / 假 agent（PLAN §4.11）。
//! 在 Linux 上与 cargo 给的 `CARGO_BIN_EXE_crew` 对照；原生 Windows 上编译期路径不存在，不比。

mod common;

#[cfg(unix)]
#[test]
fn finds_crew_like_cargo() {
    assert_eq!(
        common::crew_bin(),
        std::path::Path::new(env!("CARGO_BIN_EXE_crew"))
    );
}

#[test]
fn finds_fake_hc_and_agent() {
    assert!(common::fake_hc().is_file());
    assert!(common::fake_agent().is_file());
}
