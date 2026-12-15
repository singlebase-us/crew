use crate::launch::Problem;
#[cfg(any(windows, test))]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
static STARTED: AtomicBool = AtomicBool::new(false);

#[cfg(any(windows, test))]
fn run_once(
    started: &AtomicBool,
    start: impl FnOnce() -> Result<(), Problem>,
) -> Result<(), Problem> {
    started
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| {
            Problem::new(
                "an update is already starting",
                "wait for the update to start",
            )
        })?;
    let result = start();
    if result.is_err() {
        started.store(false, Ordering::Release);
    }
    result
}

#[cfg(any(windows, test))]
use std::path::Path;

#[cfg(any(windows, test))]
fn valid_version(version: &str) -> bool {
    let parts: Vec<_> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()))
}

#[cfg(any(windows, test))]
fn app_updatable(windows: bool, release: bool, uninstall_exists: bool) -> bool {
    windows && release && uninstall_exists
}

pub fn is_app_updatable() -> bool {
    #[cfg(windows)]
    {
        let installed = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("uninstall.exe")))
            .is_some_and(|p| p.is_file());
        app_updatable(true, !cfg!(debug_assertions), installed)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(any(windows, test))]
fn arguments(
    version: &str,
    base: &str,
    script: &Path,
    install: &Path,
    pid: u32,
) -> Result<(Vec<String>, Vec<String>), String> {
    if !valid_version(version) {
        return Err("version must contain three numeric components".into());
    }
    let proto = if base.starts_with("https://") {
        "=https"
    } else if base.starts_with("file://") {
        "=file"
    } else {
        return Err("CREW_RELEASES_URL must start with https:// or file://".into());
    };
    let url = format!(
        "{}/download/v{version}/install.ps1",
        base.trim_end_matches('/')
    );
    let curl = vec![
        "-fsSL".into(),
        "--proto".into(),
        proto.into(),
        "--max-time".into(),
        "60".into(),
        url,
        "-o".into(),
        script.to_string_lossy().into_owned(),
    ];
    let ps = vec![
        "-NoProfile".into(),
        "-NonInteractive".into(),
        "-ExecutionPolicy".into(),
        "Bypass".into(),
        "-File".into(),
        script.to_string_lossy().into_owned(),
        "-Version".into(),
        version.into(),
        "-InstallDir".into(),
        install.to_string_lossy().into_owned(),
        "-WaitPid".into(),
        pid.to_string(),
        "-Relaunch".into(),
    ];
    Ok((curl, ps))
}

/// `CREATE_NO_WINDOW`, the creation flags of curl and of the installer. `DETACHED_PROCESS` must
/// not be added: Windows PowerShell 5.1 started without a console exits 0 and never runs `-File`
/// (real-machine run, 2026-12-14). `scripts/install-test-win.sh` reads this line and starts a real
/// `powershell.exe` with this value, so the number is written once, here.
#[cfg(any(windows, test))]
const SPAWN_FLAGS: u32 = 0x08000000;

#[cfg(windows)]
pub fn run(version: &str) -> Result<(), Problem> {
    run_once(&STARTED, || start_update(version))
}

#[cfg(windows)]
fn start_update(version: &str) -> Result<(), Problem> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const INSTALL_HINT: &str =
        "only an installed release build can update itself; install the app from the release";
    const DOWNLOAD_HINT: &str = "check the network or CREW_RELEASES_URL, then try again";
    const START_HINT: &str = "download and install the app manually from the release page";
    if !is_app_updatable() {
        return Err(Problem::new("this app cannot update itself", INSTALL_HINT));
    }
    let system = std::env::var_os("SystemRoot")
        .ok_or_else(|| Problem::new("SystemRoot is missing", START_HINT))?;
    let system32 = Path::new(&system).join("System32");
    let exe = std::env::current_exe()
        .map_err(|e| Problem::new(format!("could not locate the app: {e}"), START_HINT))?;
    let install = exe
        .parent()
        .ok_or_else(|| Problem::new("app directory is missing", START_HINT))?;
    let pid = std::process::id();
    let script = std::env::temp_dir().join(format!("crew-update-{pid}.ps1"));
    let base = std::env::var("CREW_RELEASES_URL")
        .unwrap_or_else(|_| "https://github.com/singlebase-us/crew/releases".into());
    let (curl, ps) = arguments(version, &base, &script, install, pid)
        .map_err(|e| Problem::new(e, "check the version and CREW_RELEASES_URL, then try again"))?;
    let output = Command::new(system32.join("curl.exe"))
        .args(curl)
        .creation_flags(SPAWN_FLAGS)
        .output()
        .map_err(|e| Problem::new(format!("could not start curl: {e}"), DOWNLOAD_HINT))?;
    if !output.status.success() {
        return Err(
            Problem::new(format!("download failed: {}", output.status), DOWNLOAD_HINT).with_stderr(
                crate::launch::tail_lines(&String::from_utf8_lossy(&output.stderr), 10),
            ),
        );
    }
    Command::new(system32.join("WindowsPowerShell/v1.0/powershell.exe"))
        .args(ps)
        .creation_flags(SPAWN_FLAGS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Problem::new(format!("could not start installer: {e}"), START_HINT))?;
    Ok(())
}

#[cfg(not(windows))]
pub fn run(_version: &str) -> Result<(), Problem> {
    Err(Problem::new(
        "app update is only available on Windows",
        "install the app from the release on Windows",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installer_is_started_without_a_window_and_never_detached() {
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        assert_eq!(SPAWN_FLAGS, CREATE_NO_WINDOW);
        assert_eq!(SPAWN_FLAGS & DETACHED_PROCESS, 0);
        // Every call site passes the constant itself, so no flag can be ORed in next to it.
        let source = include_str!("update.rs");
        let code = source.split("#[cfg(test)]").next().unwrap();
        assert_eq!(code.matches(".creation_flags(").count(), 2);
        assert_eq!(code.matches(".creation_flags(SPAWN_FLAGS)").count(), 2);
    }
    #[test]
    fn update_app_argv_is_exact() {
        let (curl, ps) = arguments(
            "0.1.0",
            "https://github.com/singlebase-us/crew/releases",
            Path::new("C:\\Temp\\crew-update-42.ps1"),
            Path::new("C:\\Crew"),
            42,
        )
        .unwrap();
        assert_eq!(
            curl,
            [
                "-fsSL",
                "--proto",
                "=https",
                "--max-time",
                "60",
                "https://github.com/singlebase-us/crew/releases/download/v0.1.0/install.ps1",
                "-o",
                "C:\\Temp\\crew-update-42.ps1"
            ]
        );
        assert_eq!(
            ps,
            [
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                "C:\\Temp\\crew-update-42.ps1",
                "-Version",
                "0.1.0",
                "-InstallDir",
                "C:\\Crew",
                "-WaitPid",
                "42",
                "-Relaunch"
            ]
        );
        assert_eq!(
            arguments(
                "0.1.0",
                "file:///releases/",
                Path::new("x"),
                Path::new("y"),
                1
            )
            .unwrap()
            .0,
            [
                "-fsSL",
                "--proto",
                "=file",
                "--max-time",
                "60",
                "file:///releases/download/v0.1.0/install.ps1",
                "-o",
                "x"
            ]
        );
        assert!(arguments("1.2.3;x", "https://h", Path::new("x"), Path::new("y"), 1).is_err());
        assert!(
            arguments(
                "0.1.0",
                "http://example.com",
                Path::new("x"),
                Path::new("y"),
                1
            )
            .is_err()
        );
    }
    #[test]
    fn update_app_takes_only_three_numbers() {
        for v in [
            "",
            "1.2",
            "1.2.3.4",
            "1..3",
            "1.2.3;echo",
            "1.2.-3",
            "1.2.a",
            "１.2.3",
        ] {
            assert!(!valid_version(v), "{v}");
        }
        assert!(valid_version("0.1.0"));
    }
    #[test]
    fn update_start_rejects_concurrent_calls_and_retries_after_failure() {
        let started = AtomicBool::new(false);
        run_once(&started, || {
            let problem = run_once(&started, || Ok(())).unwrap_err();
            assert_eq!(problem.message, "an update is already starting");
            Err(Problem::new("download failed", "retry"))
        })
        .unwrap_err();
        assert!(run_once(&started, || Ok(())).is_ok());
        assert!(run_once(&started, || Ok(())).is_err());
    }
    #[test]
    fn app_updatable_only_for_an_installed_release_build() {
        for w in [false, true] {
            for r in [false, true] {
                for i in [false, true] {
                    assert_eq!(app_updatable(w, r, i), w && r && i);
                }
            }
        }
    }
}
