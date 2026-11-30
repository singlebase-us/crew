//! Opens a link from the crew serve page in the system's default browser
//! (PLAN §4.12「外部链接」). Only std: the commands every desktop already has,
//! no opener plugin and no IPC for the page. Callers pass only `http` /
//! `https` URLs ([`crate::page::navigation`], [`crate::page::new_window`]).

use std::io;
use std::process::{Command, Stdio};
use std::thread;

use tauri::Url;

/// Starts the default browser on `url` and does not wait for it; a thread
/// reaps the launcher so it does not linger as a zombie.
pub fn open(url: &Url) -> io::Result<()> {
    let mut child = command(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// The launcher for `url` on this platform. The URL is one argument, never
/// passed through a shell; `Url` serialises it with spaces and quotes
/// percent-encoded, so it stays one argument on Windows too.
fn command(url: &Url) -> Command {
    #[cfg(windows)]
    {
        // `rundll32 url.dll,FileProtocolHandler` hands the URL to the
        // registered protocol handler, as `start` would, but without `cmd`
        // (which would treat `&` in a query as a command separator). The
        // full path keeps a `rundll32.exe` in the current directory out.
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let mut cmd = Command::new(
            std::path::Path::new(&root)
                .join("System32")
                .join("rundll32.exe"),
        );
        cmd.arg("url.dll,FileProtocolHandler").arg(url.as_str());
        cmd
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("/usr/bin/open");
        cmd.arg(url.as_str());
        cmd
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let mut cmd = Command::new("xdg-open");
        cmd.arg(url.as_str());
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(cmd: &Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_url_is_a_single_argument_with_no_shell() {
        let url = Url::parse("https://example.com/a b?x=1&y=\"2\"#f").unwrap();
        let cmd = command(&url);
        let program = cmd.get_program().to_string_lossy().into_owned();
        let last = "https://example.com/a%20b?x=1&y=%222%22#f".to_string();
        #[cfg(windows)]
        {
            assert!(program.ends_with("\\System32\\rundll32.exe"), "{program}");
            assert_eq!(
                args(&cmd),
                ["url.dll,FileProtocolHandler".to_string(), last]
            );
        }
        #[cfg(target_os = "macos")]
        {
            assert_eq!(program, "/usr/bin/open");
            assert_eq!(args(&cmd), [last]);
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            assert_eq!(program, "xdg-open");
            assert_eq!(args(&cmd), [last]);
        }
    }
}
