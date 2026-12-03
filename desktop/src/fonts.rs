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
//! The answer is cached for the life of the shell; a failure gives an empty
//! list and the pickers offer only 「Default」.

use std::process::Command;
use std::sync::OnceLock;

static FONTS: OnceLock<Vec<String>> = OnceLock::new();

/// The installed families, sorted case-insensitively, without duplicates.
pub fn installed() -> Vec<String> {
    FONTS
        .get_or_init(|| match query() {
            Ok(text) => parse(&text, Os::current()),
            Err(e) => {
                eprintln!(
                    "crew-desktop: cannot list the installed fonts: {e}\nhint: the font pickers in Settings offer only Default; check that the system font tool runs"
                );
                Vec::new()
            }
        })
        .clone()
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
            let mut c = Command::new("powershell.exe");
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
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(std::io::Error::other(format!(
            "the font tool exited with {}",
            out.status
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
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
