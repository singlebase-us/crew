//! Pure logic of the shell: where to run, the exact argv, how to read the
//! address `crew serve` prints. Nothing here touches Tauri or spawns a process,
//! so all of it is unit-tested (PLAN §4.12).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `wsl.exe` is resolved through the Windows search path (System32).
pub const WSL_EXE: &str = "wsl.exe";

/// Makes `crew serve` exit when its stdin reaches EOF (PLAN §4.6). The shell
/// holds the write end of a stdin pipe and never writes to it; when the shell
/// dies for any reason, kill -9 and Task Manager included, the OS closes that
/// end and crew serve follows, also through the `wsl.exe` relay.
pub const EXIT_ON_STDIN_CLOSE: &str = "--exit-on-stdin-close";

/// How long to wait for the address line before giving up (PLAN §4.12).
pub const URL_TIMEOUT_SECS: u64 = 10;

/// Where `crew serve` runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Location {
    Native,
    Wsl { distro: String },
}

/// The crew binary and working directory remembered for one location.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot {
    #[serde(default)]
    pub exe: String,
    #[serde(default)]
    pub workdir: String,
}

/// The shell's own settings file. It lives in the shell's config directory,
/// never in crew's data directory (DESIGN 15).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub last: Option<Location>,
    #[serde(default)]
    pub native: Spot,
    #[serde(default)]
    pub wsl: BTreeMap<String, Spot>,
}

impl Config {
    pub fn remember(&mut self, loc: &Location, spot: Spot) {
        match loc {
            Location::Native => self.native = spot,
            Location::Wsl { distro } => {
                self.wsl.insert(distro.clone(), spot);
            }
        }
        self.last = Some(loc.clone());
    }
}

/// A process to start: program, arguments and (native only) cwd.
/// For WSL the working directory travels inside the argv as `--cd`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
}

/// A failure shown in the window: what went wrong and what to do next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub message: String,
    pub hint: String,
    #[serde(default)]
    pub stderr: Vec<String>,
}

impl Problem {
    pub fn new(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Problem {
            message: message.into(),
            hint: hint.into(),
            stderr: Vec::new(),
        }
    }

    pub fn with_stderr(mut self, stderr: Vec<String>) -> Self {
        self.stderr = stderr;
        self
    }
}

fn crew_launch(loc: &Location, crew: &str, workdir: &str, sub: &[&str]) -> Launch {
    let mut tail: Vec<String> = vec![crew.to_string()];
    tail.extend(sub.iter().map(|s| s.to_string()));
    match loc {
        Location::Native => Launch {
            program: tail.remove(0),
            args: tail,
            cwd: Some(workdir.to_string()),
        },
        Location::Wsl { distro } => {
            let mut args: Vec<String> = ["-d", distro, "--cd", workdir, "--exec"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            args.extend(tail);
            Launch {
                program: WSL_EXE.to_string(),
                args,
                cwd: None,
            }
        }
    }
}

/// `crew serve --port 0 --no-open [--exit-on-stdin-close]`; `--no-open` keeps
/// crew from opening a second, browser window. `exit_on_stdin_close` comes
/// from [`help_supports_exit_on_stdin_close`]: an older crew-rs without the
/// switch still starts, just without the protection against a killed shell.
pub fn serve_launch(
    loc: &Location,
    crew: &str,
    workdir: &str,
    exit_on_stdin_close: bool,
) -> Launch {
    let mut sub = vec!["serve", "--port", "0", "--no-open"];
    if exit_on_stdin_close {
        sub.push(EXIT_ON_STDIN_CLOSE);
    }
    crew_launch(loc, crew, workdir, &sub)
}

/// `crew serve --help`, used to make sure the binary is crew-rs and knows
/// `--no-open` before starting it (the Python crew may be first on PATH).
pub fn help_launch(loc: &Location, crew: &str, workdir: &str) -> Launch {
    crew_launch(loc, crew, workdir, &["serve", "--help"])
}

pub fn help_supports_no_open(help: &str) -> bool {
    help.contains("--no-open")
}

pub fn help_supports_exit_on_stdin_close(help: &str) -> bool {
    help.contains(EXIT_ON_STDIN_CLOSE)
}

/// Decodes console output of `wsl.exe`, which is UTF-16LE unless `WSL_UTF8`
/// is set; plain UTF-8 is accepted too so either form works.
pub fn decode_console(bytes: &[u8]) -> String {
    let body = bytes.strip_prefix(&[0xff, 0xfe]).unwrap_or(bytes);
    let looks_utf16 = body.len() >= 2 && body.iter().skip(1).step_by(2).any(|b| *b == 0);
    if looks_utf16 {
        let units: Vec<u16> = body
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(body).into_owned()
    }
}

/// Parses `wsl.exe -l -q`: one distro per line, blank lines dropped.
pub fn decode_wsl_list(bytes: &[u8]) -> Vec<String> {
    decode_console(bytes)
        .lines()
        .map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\0'))
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

fn is_safe_distro_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// A distro name reaches `wsl.exe -d`, so it must be one `wsl.exe -l -q`
/// listed and contain only `[A-Za-z0-9._-]`.
pub fn check_distro(name: &str, listed: &[String]) -> Result<(), Problem> {
    if !is_safe_distro_name(name) {
        return Err(Problem::new(
            format!("WSL 发行版名字不合法：{name:?}"),
            "名字只能含字母、数字、点、下划线和短横线；从列表里重新选一个发行版",
        ));
    }
    if !listed.iter().any(|d| d == name) {
        return Err(Problem::new(
            format!("WSL 里没有名为 {name} 的发行版"),
            "用 wsl.exe -l -q 查看已安装的发行版，然后从列表里重新选",
        ));
    }
    Ok(())
}

/// The platform the shell runs on. Passed in explicitly so the Windows path
/// rules are unit-tested on Linux as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Unix,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(windows) { Os::Windows } else { Os::Unix }
    }

    /// An example native crew path for hints and the chooser page.
    pub fn example_crew(self) -> &'static str {
        match self {
            Os::Windows => r"C:\Users\<你>\crew-rs\target\release\crew.exe",
            Os::Unix => "/home/<你>/crew-rs/target/debug/crew",
        }
    }
}

/// Trims a pasted path. Explorer's "Copy as path" wraps it in double quotes,
/// which would otherwise make every Windows path look relative.
pub fn clean_path(raw: &str) -> String {
    let t = raw.trim();
    t.strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(t)
        .trim()
        .to_string()
}

/// `std::path::Path::is_absolute` for the given platform rather than the one
/// compiling this code: on Windows a drive path (`C:\`, `C:/`) or a UNC /
/// verbatim path (`\\server\share`, `\\?\C:\`); `\dir` and `C:dir` are relative.
pub fn is_absolute_on(path: &str, os: Os) -> bool {
    match os {
        Os::Unix => path.starts_with('/'),
        Os::Windows => {
            let b = path.as_bytes();
            let drive = b.len() >= 3
                && b[0].is_ascii_alphabetic()
                && b[1] == b':'
                && matches!(b[2], b'\\' | b'/');
            let unc = path.starts_with(r"\\") || path.starts_with("//");
            drive || unc
        }
    }
}

fn last_segment(path: &str, os: Os) -> &str {
    let seps: &[char] = match os {
        Os::Windows => &['\\', '/'],
        Os::Unix => &['/'],
    };
    path.rsplit(seps).next().unwrap_or(path)
}

/// On Windows people often leave out `.exe` (Explorer hides it); use
/// `<path>.exe` when `<path>` itself is not a file but that one is.
pub fn resolve_native_exe(crew: &str, os: Os, is_file: impl Fn(&str) -> bool) -> String {
    if os == Os::Windows && !last_segment(crew, os).contains('.') && !is_file(crew) {
        let with_exe = format!("{crew}.exe");
        if is_file(&with_exe) {
            return with_exe;
        }
    }
    crew.to_string()
}

/// Validates the remembered crew path and working directory before anything
/// is started. Paths must be absolute: `wsl.exe --exec` does not load shell
/// configuration, so PATH lookup would be unreliable.
pub fn check_spot(loc: &Location, spot: &Spot, os: Os) -> Result<(), Problem> {
    let crew = spot.exe.trim();
    let workdir = spot.workdir.trim();
    match loc {
        Location::Native => {
            if crew.is_empty() || !is_absolute_on(crew, os) {
                return Err(Problem::new(
                    format!("crew 路径必须是绝对路径：{crew:?}"),
                    format!(
                        "填 crew-rs 可执行文件的绝对路径（例如 {}）",
                        os.example_crew()
                    ),
                ));
            }
            let is_exe = last_segment(crew, os)
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("exe"));
            if os == Os::Windows && !is_exe {
                return Err(Problem::new(
                    format!("crew 路径要指向 crew.exe：{crew:?}"),
                    format!(
                        "本机模式用 Windows 版 crew-rs 的 crew.exe（例如 {}）；省略 .exe 时只在 crew.exe 存在时自动补上；WSL 里的 crew 请选 WSL 运行位置",
                        os.example_crew()
                    ),
                ));
            }
            if workdir.is_empty() || !is_absolute_on(workdir, os) {
                let example = match os {
                    Os::Windows => r"（例如 C:\Users\<你>）",
                    Os::Unix => "",
                };
                return Err(Problem::new(
                    format!("工作目录必须是绝对路径：{workdir:?}"),
                    format!("填一个已存在目录的绝对路径{example}；crew serve 把它当作「当前项目」"),
                ));
            }
        }
        Location::Wsl { distro } => {
            if !crew.starts_with('/') {
                return Err(Problem::new(
                    format!("{distro} 里的 crew 路径必须是绝对路径：{crew:?}"),
                    "wsl.exe --exec 不加载 shell 配置，~/.cargo/bin 不一定在 PATH 上；填发行版里 crew-rs 的绝对路径",
                ));
            }
            if workdir != "~" && !workdir.starts_with('/') {
                return Err(Problem::new(
                    format!("{distro} 里的工作目录必须是 ~ 或绝对路径：{workdir:?}"),
                    "填 ~ 或发行版里的绝对路径（不要用 /mnt/c 下的 Windows 目录）",
                ));
            }
        }
    }
    Ok(())
}

/// Accepts exactly `http://127.0.0.1:<port>/?token=<64 hex>` (PLAN §4.6);
/// anything else means the binary is not the `crew serve` we expect.
pub fn parse_url_line(line: &str) -> Result<String, Problem> {
    let line = line.trim_end_matches(['\r', '\n']);
    let bad = || {
        let shown: String = line.chars().take(120).collect();
        Problem::new(
            format!("crew serve 的第一行输出不是预期的地址：{shown:?}"),
            "确认 crew 路径指向 crew-rs（不是 Python 版 crew），并且版本支持 serve --port 0 --no-open",
        )
    };
    let rest = line.strip_prefix("http://127.0.0.1:").ok_or_else(bad)?;
    let (port, rest) = rest.split_once('/').ok_or_else(bad)?;
    let port_ok = !port.is_empty()
        && port.len() <= 5
        && port.chars().all(|c| c.is_ascii_digit())
        && port.parse::<u32>().is_ok_and(|p| (1..=65535).contains(&p));
    let token = rest.strip_prefix("?token=").ok_or_else(bad)?;
    let token_ok = token.len() == 64 && token.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
    if port_ok && token_ok {
        Ok(line.to_string())
    } else {
        Err(bad())
    }
}

/// The port of an address accepted by [`parse_url_line`].
pub fn url_port(url: &str) -> Option<u16> {
    url.strip_prefix("http://127.0.0.1:")?
        .split_once('/')?
        .0
        .parse()
        .ok()
}

/// The hint shown when `crew serve` exits before printing its address.
pub fn exit_hint(loc: &Location, stderr: &[String]) -> String {
    let text = stderr.join("\n");
    if text.contains("端口") || text.contains("Address already in use") {
        return "端口被占用：外壳总是用 --port 0，若仍失败，检查是否有安全软件拦截本机端口".into();
    }
    match loc {
        Location::Wsl { distro } => format!(
            "在 {distro} 里确认 crew 路径存在且可执行（wsl.exe -d {distro} --exec <crew> serve --help），再看上面的 stderr"
        ),
        Location::Native => {
            "按上面 stderr 里的提示处理；也可以在终端里手动运行同一条命令复现".into()
        }
    }
}

/// Keeps the last `n` non-empty lines.
pub fn tail_lines(text: &str, n: usize) -> Vec<String> {
    let lines: Vec<String> = text
        .lines()
        .map(|l| l.trim_end_matches(['\r', '\0']).to_string())
        .filter(|l| !l.trim().is_empty())
        .collect();
    let skip = lines.len().saturating_sub(n);
    lines.into_iter().skip(skip).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16le(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
    }

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn wsl_list_decodes_utf16le() {
        let raw = utf16le("Ubuntu\r\nDebian-12\r\n\r\n");
        assert_eq!(decode_wsl_list(&raw), strings(&["Ubuntu", "Debian-12"]));
        let mut with_bom = vec![0xff, 0xfe];
        with_bom.extend(utf16le("Ubuntu-24.04\r\n"));
        assert_eq!(decode_wsl_list(&with_bom), strings(&["Ubuntu-24.04"]));
        assert_eq!(
            decode_wsl_list(b"Ubuntu\nkali-linux\n"),
            strings(&["Ubuntu", "kali-linux"])
        );
        assert!(decode_wsl_list(&[]).is_empty());
    }

    #[test]
    fn distro_name_must_be_listed_and_safe() {
        let listed = strings(&["Ubuntu", "Debian-12", "my distro"]);
        assert!(check_distro("Ubuntu", &listed).is_ok());
        assert!(check_distro("Debian-12", &listed).is_ok());
        assert!(check_distro("Fedora", &listed).is_err());
        for bad in ["my distro", "", "-d", "a;b", "Ubuntu\n", "..\\x", "名字"] {
            let err = check_distro(bad, &listed).unwrap_err();
            assert!(err.message.contains("不合法"), "{bad:?}: {err:?}");
            assert!(!err.hint.is_empty());
        }
    }

    #[test]
    fn native_argv_exact() {
        let l = serve_launch(
            &Location::Native,
            "/opt/crew/bin/crew",
            "/home/u/proj",
            true,
        );
        assert_eq!(
            l,
            Launch {
                program: "/opt/crew/bin/crew".into(),
                args: strings(&["serve", "--port", "0", "--no-open", "--exit-on-stdin-close"]),
                cwd: Some("/home/u/proj".into()),
            }
        );
        let old = serve_launch(
            &Location::Native,
            "/opt/crew/bin/crew",
            "/home/u/proj",
            false,
        );
        assert_eq!(
            old,
            Launch {
                program: "/opt/crew/bin/crew".into(),
                args: strings(&["serve", "--port", "0", "--no-open"]),
                cwd: Some("/home/u/proj".into()),
            }
        );
        let h = help_launch(&Location::Native, "/opt/crew/bin/crew", "/home/u/proj");
        assert_eq!(h.program, "/opt/crew/bin/crew");
        assert_eq!(h.args, strings(&["serve", "--help"]));
        assert_eq!(h.cwd.as_deref(), Some("/home/u/proj"));
    }

    #[test]
    fn wsl_argv_exact() {
        let loc = Location::Wsl {
            distro: "Ubuntu".into(),
        };
        let l = serve_launch(&loc, "/home/u/crew-rs/target/debug/crew", "~", true);
        assert_eq!(
            l,
            Launch {
                program: "wsl.exe".into(),
                args: strings(&[
                    "-d",
                    "Ubuntu",
                    "--cd",
                    "~",
                    "--exec",
                    "/home/u/crew-rs/target/debug/crew",
                    "serve",
                    "--port",
                    "0",
                    "--no-open",
                    "--exit-on-stdin-close",
                ]),
                cwd: None,
            }
        );
        let old = serve_launch(&loc, "/home/u/crew-rs/target/debug/crew", "~", false);
        assert_eq!(
            old,
            Launch {
                program: "wsl.exe".into(),
                args: strings(&[
                    "-d",
                    "Ubuntu",
                    "--cd",
                    "~",
                    "--exec",
                    "/home/u/crew-rs/target/debug/crew",
                    "serve",
                    "--port",
                    "0",
                    "--no-open",
                ]),
                cwd: None,
            }
        );
        let h = help_launch(&loc, "/c", "/srv/p");
        assert_eq!(
            h.args,
            strings(&[
                "-d", "Ubuntu", "--cd", "/srv/p", "--exec", "/c", "serve", "--help"
            ])
        );
    }

    #[test]
    fn help_probe_detects_exit_on_stdin_close() {
        let new = "Usage: crew serve [OPTIONS]\n\nOptions:\n      --port <PORT>\n      --no-open\n      --exit-on-stdin-close\n          Exit (code 0) when stdin reaches EOF\n";
        assert!(help_supports_no_open(new));
        assert!(help_supports_exit_on_stdin_close(new));
        let old = "Usage: crew serve [OPTIONS]\n\nOptions:\n      --port <PORT>\n      --no-open\n";
        assert!(help_supports_no_open(old));
        assert!(!help_supports_exit_on_stdin_close(old));
        assert!(!help_supports_exit_on_stdin_close(""));
    }

    #[test]
    fn url_line_parsed() {
        let line = format!("http://127.0.0.1:54321/?token={TOKEN}");
        assert_eq!(parse_url_line(&line).unwrap(), line);
        assert_eq!(parse_url_line(&format!("{line}\r\n")).unwrap(), line);
        assert_eq!(url_port(&line), Some(54321));
    }

    #[test]
    fn bad_url_line_rejected() {
        let upper = TOKEN.to_uppercase();
        let short = &TOKEN[..63];
        let bad = [
            String::new(),
            "Serving on http://127.0.0.1:7878".to_string(),
            format!("http://localhost:7878/?token={TOKEN}"),
            format!("https://127.0.0.1:7878/?token={TOKEN}"),
            format!("http://127.0.0.1:/?token={TOKEN}"),
            format!("http://127.0.0.1:0/?token={TOKEN}"),
            format!("http://127.0.0.1:99999/?token={TOKEN}"),
            format!("http://127.0.0.1:78a8/?token={TOKEN}"),
            format!("http://127.0.0.1:7878/?token={upper}"),
            format!("http://127.0.0.1:7878/?token={short}"),
            format!("http://127.0.0.1:7878/?token={TOKEN}0"),
            format!("http://127.0.0.1:7878/?token={TOKEN}&x=1"),
            format!("http://127.0.0.1:7878/x?token={TOKEN}"),
            format!(" http://127.0.0.1:7878/?token={TOKEN}"),
        ];
        for line in bad {
            let err = parse_url_line(&line).unwrap_err();
            assert!(err.hint.contains("crew-rs"), "{line:?}");
        }
    }

    fn check_spot_unix(loc: &Location, spot: &Spot) -> Result<(), Problem> {
        check_spot(loc, spot, Os::Unix)
    }

    #[test]
    fn spot_paths_must_be_absolute() {
        let wsl = Location::Wsl {
            distro: "Ubuntu".into(),
        };
        let spot = |c: &str, w: &str| Spot {
            exe: c.into(),
            workdir: w.into(),
        };
        assert!(check_spot_unix(&wsl, &spot("/home/u/crew", "~")).is_ok());
        assert!(check_spot_unix(&wsl, &spot("/home/u/crew", "/srv")).is_ok());
        assert!(check_spot_unix(&wsl, &spot("crew", "~")).is_err());
        assert!(check_spot_unix(&wsl, &spot("/home/u/crew", "proj")).is_err());
        assert!(check_spot_unix(&wsl, &spot("/home/u/crew", "~/proj")).is_err());
        assert!(check_spot_unix(&Location::Native, &spot("crew", "/tmp")).is_err());
        assert!(check_spot_unix(&Location::Native, &spot("", "/tmp")).is_err());
    }

    #[test]
    fn config_remembers_per_location() {
        let mut c = Config::default();
        let wsl = Location::Wsl {
            distro: "Ubuntu".into(),
        };
        c.remember(
            &wsl,
            Spot {
                exe: "/c".into(),
                workdir: "~".into(),
            },
        );
        assert_eq!(c.last, Some(wsl.clone()));
        assert_eq!(c.wsl.get("Ubuntu").map(|s| s.exe.as_str()), Some("/c"));
        assert_eq!(c.native, Spot::default());
        let json = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back, c);
        assert_eq!(
            serde_json::from_str::<Config>("{}").unwrap(),
            Config::default()
        );
    }

    #[test]
    fn decode_console_reads_utf16_errors() {
        let raw = utf16le("找不到文件\r\nline2\r\n");
        assert_eq!(tail_lines(&decode_console(&raw), 1), strings(&["line2"]));
        assert_eq!(decode_console(b"plain\n"), "plain\n");
    }
    #[test]
    fn windows_native_argv_keeps_spaces_and_exe() {
        let crew = r"C:\Program Files\crew rs\crew.exe";
        let l = serve_launch(&Location::Native, crew, r"C:\Users\u\my proj", true);
        assert_eq!(
            l,
            Launch {
                program: crew.into(),
                args: strings(&["serve", "--port", "0", "--no-open", "--exit-on-stdin-close"]),
                cwd: Some(r"C:\Users\u\my proj".into()),
            }
        );
        let h = help_launch(&Location::Native, crew, r"C:\Users\u");
        assert_eq!(
            h,
            Launch {
                program: crew.into(),
                args: strings(&["serve", "--help"]),
                cwd: Some(r"C:\Users\u".into()),
            }
        );
    }

    #[test]
    fn windows_native_paths_need_drive_or_unc() {
        let spot = |c: &str, w: &str| Spot {
            exe: c.into(),
            workdir: w.into(),
        };
        let ok = |c: &str, w: &str| check_spot(&Location::Native, &spot(c, w), Os::Windows);
        assert!(ok(r"C:\Program Files\crew\crew.exe", r"C:\Users\u").is_ok());
        assert!(ok("D:/tools/crew.EXE", "D:/work").is_ok());
        assert!(ok(r"\\server\share\crew.exe", r"\\server\share\p").is_ok());
        assert!(ok(r"\\?\C:\crew\crew.exe", r"C:\").is_ok());
        for (c, w) in [
            ("crew.exe", r"C:\Users\u"),
            (r"\crew\crew.exe", r"C:\Users\u"),
            (r"C:crew.exe", r"C:\Users\u"),
            ("/home/u/crew.exe", r"C:\Users\u"),
            (r"C:\crew\crew.exe", "proj"),
            (r"C:\crew\crew.exe", r"\Users\u"),
            (r"C:\crew\crew.exe", "~"),
            (r"C:\crew\crew.exe", ""),
        ] {
            let err = ok(c, w).unwrap_err();
            assert!(err.message.contains("绝对路径"), "{c:?} {w:?}: {err:?}");
            assert!(err.hint.contains(r"C:\"), "{c:?} {w:?}: {err:?}");
        }
    }

    #[test]
    fn windows_native_crew_must_be_exe() {
        let spot = |c: &str| Spot {
            exe: c.into(),
            workdir: r"C:\Users\u".into(),
        };
        for bad in [
            r"C:\crew-rs\target\release\crew",
            r"C:\bin\crew.cmd",
            r"C:\a.b\crew",
        ] {
            let err = check_spot(&Location::Native, &spot(bad), Os::Windows).unwrap_err();
            assert!(err.message.contains("crew.exe"), "{bad:?}: {err:?}");
            assert!(err.hint.contains("WSL"), "{bad:?}: {err:?}");
        }
        // The same extensionless path is fine for a Unix native crew.
        assert!(
            check_spot(
                &Location::Native,
                &Spot {
                    exe: "/opt/crew".into(),
                    workdir: "/tmp".into()
                },
                Os::Unix
            )
            .is_ok()
        );
    }

    #[test]
    fn windows_missing_exe_suffix_is_added_when_file_exists() {
        let files = [r"C:\crew rs\crew.exe", r"C:\odd\crew"];
        let is_file = |p: &str| files.contains(&p);
        assert_eq!(
            resolve_native_exe(r"C:\crew rs\crew", Os::Windows, is_file),
            r"C:\crew rs\crew.exe"
        );
        assert_eq!(
            resolve_native_exe(r"C:\crew rs\crew.exe", Os::Windows, is_file),
            r"C:\crew rs\crew.exe"
        );
        // An existing extensionless file and a missing one are left alone.
        assert_eq!(
            resolve_native_exe(r"C:\odd\crew", Os::Windows, is_file),
            r"C:\odd\crew"
        );
        assert_eq!(
            resolve_native_exe(r"C:\none\crew", Os::Windows, is_file),
            r"C:\none\crew"
        );
        // A dot in a directory name does not count as an extension.
        let in_dotted = |p: &str| p == r"C:\v1.2\crew.exe";
        assert_eq!(
            resolve_native_exe(r"C:\v1.2\crew", Os::Windows, in_dotted),
            r"C:\v1.2\crew.exe"
        );
        // Unix never guesses a suffix.
        assert_eq!(
            resolve_native_exe("/opt/crew", Os::Unix, |_| true),
            "/opt/crew"
        );
    }

    #[test]
    fn pasted_quoted_path_is_unquoted() {
        assert_eq!(
            clean_path("  \"C:\\Program Files\\crew\\crew.exe\"  "),
            r"C:\Program Files\crew\crew.exe"
        );
        assert_eq!(clean_path(" /home/u/crew \n"), "/home/u/crew");
        assert_eq!(clean_path("\"C:\\x"), "\"C:\\x");
        assert_eq!(clean_path("\"\""), "");
    }

    #[test]
    fn decode_console_reads_native_utf8_output() {
        let line = format!("http://127.0.0.1:50123/?token={TOKEN}\n");
        assert_eq!(decode_console(line.as_bytes()), line);
        let err = "crew: 员工 fe-dev 不可用\r\n提示：用 crew staff 查看\r\n";
        assert_eq!(decode_console(err.as_bytes()), err);
        assert_eq!(
            tail_lines(&decode_console(err.as_bytes()), 1),
            strings(&["提示：用 crew staff 查看"])
        );
        assert_eq!(decode_console("中".as_bytes()), "中");
    }
}
