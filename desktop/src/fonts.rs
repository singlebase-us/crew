//! The font families installed on this machine, for the settings page's font
//! pickers (`list_fonts`). Fonts are rendered by the WebView on this machine,
//! so the list comes from here, not from crew serve (which may run in WSL).
//!
//! No crate: each platform already ships a tool that prints the families,
//! and the page checks every name by rendering it anyway (and tells
//! monospace ones apart), so a rough list is enough.
//!
//! - Windows: `InstalledFontCollection` through PowerShell (per-user fonts
//!   included), run once with no console window.
//! - Linux: `fc-list : family`.
//! - macOS: `system_profiler SPFontsDataType -json` (a few seconds, once).
//!
//! A list is cached for the life of the shell; a failure is not, so the
//! next call tries again. The tool gets [`DEADLINE`]: one that hangs is
//! killed, and the pickers offer only 「Default」 for now.
//!
//! Windows lists families under their localized names (「微软雅黑」); the
//! WebView matches those in CSS too (checked on Windows 2026-12-03).

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

static FONTS: Mutex<Option<Vec<String>>> = Mutex::new(None);

/// How long the font tool may take (PowerShell takes about 0.4 s).
const DEADLINE: Duration = Duration::from_secs(10);

/// The installed families, sorted case-insensitively, without duplicates.
pub fn installed() -> Vec<String> {
    if let Ok(cache) = FONTS.lock()
        && let Some(list) = cache.as_ref()
    {
        return list.clone();
    }
    match query() {
        Ok(text) => {
            let list = parse(&text, Os::current());
            if let Ok(mut cache) = FONTS.lock() {
                *cache = Some(list.clone());
            }
            list
        }
        Err(e) => {
            eprintln!(
                "crew-desktop: cannot list the installed fonts: {e}\nhint: the font pickers in Settings offer only Default until the next try; check that the system font tool runs"
            );
            Vec::new()
        }
    }
}

/// `powershell.exe` from System32, not whatever `PATH` finds first.
#[cfg(windows)]
fn powershell() -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    std::path::Path::new(&root).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe")
}

#[cfg(not(windows))]
fn powershell() -> std::path::PathBuf {
    "powershell.exe".into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Os {
    Windows,
    Mac,
    Other,
}

impl Os {
    fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Other
        }
    }
}

fn query() -> std::io::Result<String> {
    let mut cmd = match Os::current() {
        Os::Windows => {
            let mut c = Command::new(powershell());
            c.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Add-Type -AssemblyName System.Drawing; (New-Object System.Drawing.Text.InstalledFontCollection).Families | ForEach-Object { $_.Name }",
            ]);
            c
        }
        Os::Mac => {
            let mut c = Command::new("system_profiler");
            c.args(["SPFontsDataType", "-json"]);
            c
        }
        Os::Other => {
            let mut c = Command::new("fc-list");
            c.args([":", "family"]);
            c
        }
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes up when the settings page opens.
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // Read on a thread so a full pipe cannot stall the tool while we wait.
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("no stdout from the font tool"))?;
    let reader = thread::spawn(move || {
        let mut out = Vec::new();
        stdout.read_to_end(&mut out).map(|_| out)
    });
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > DEADLINE {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::other(format!(
                "the font tool did not finish within {} s",
                DEADLINE.as_secs()
            )));
        }
        thread::sleep(Duration::from_millis(50));
    };
    let out = reader
        .join()
        .map_err(|_| std::io::Error::other("the font tool reader panicked"))??;
    if !status.success() {
        return Err(std::io::Error::other(format!(
            "the font tool exited with {status}"
        )));
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn parse(text: &str, os: Os) -> Vec<String> {
    let names: Vec<String> = match os {
        Os::Mac => mac_families(text),
        // fc-list prints every localized name of a family, comma-separated;
        // the first one is the name CSS matches.
        Os::Other => text
            .lines()
            .filter_map(|line| line.split(',').next())
            .map(|s| s.replace('\\', ""))
            .collect(),
        Os::Windows => text.lines().map(str::to_string).collect(),
    };
    let mut out: Vec<String> = names
        .into_iter()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty() && !n.starts_with('.'))
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    out.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    out
}

/// `system_profiler -json`: `SPFontsDataType[].typefaces[].family`.
fn mac_families(text: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    value["SPFontsDataType"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|font| font["typefaces"].as_array().into_iter().flatten())
        .filter_map(|face| face["family"].as_str().map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fc_list_keeps_the_first_name_of_each_family_once() {
        let text = "DejaVu Sans Mono\nNoto Sans CJK SC,Noto Sans CJK SC Regular\ndejavu sans mono\n.Hidden\n\nCascadia\\-Code\n";
        assert_eq!(
            parse(text, Os::Other),
            ["Cascadia-Code", "DejaVu Sans Mono", "Noto Sans CJK SC"]
        );
    }

    #[test]
    fn windows_lines_are_family_names() {
        assert_eq!(
            parse("Segoe UI\r\nCascadia Mono\r\nSegoe UI\r\n", Os::Windows),
            ["Cascadia Mono", "Segoe UI"]
        );
    }

    #[test]
    fn macos_reads_the_family_of_every_typeface() {
        let text = r#"{"SPFontsDataType":[{"typefaces":[{"family":"Menlo"},{"family":"Menlo"}]},{"typefaces":[{"family":"SF Pro"}]}]}"#;
        assert_eq!(parse(text, Os::Mac), ["Menlo", "SF Pro"]);
        assert!(parse("not json", Os::Mac).is_empty());
    }
}
