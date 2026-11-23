//! Pure logic of the shell: where to run, the exact argv, how to read the
//! address `crew serve` prints. Nothing here touches Tauri or spawns a process,
//! so all of it is unit-tested (PLAN §4.12).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `wsl.exe` is resolved through the Windows search path (System32).
pub const WSL_EXE: &str = "wsl.exe";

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

/// `crew serve --port 0 --no-open`; `--no-open` keeps crew from opening a
/// second, browser window.
pub fn serve_launch(loc: &Location, crew: &str, workdir: &str) -> Launch {
    crew_launch(loc, crew, workdir, &["serve", "--port", "0", "--no-open"])
}

/// `crew serve --help`, used to make sure the binary is crew-rs and knows
/// `--no-open` before starting it (the Python crew may be first on PATH).
pub fn help_launch(loc: &Location, crew: &str, workdir: &str) -> Launch {
    crew_launch(loc, crew, workdir, &["serve", "--help"])
}

pub fn help_supports_no_open(help: &str) -> bool {
    help.contains("--no-open")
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

/// Validates the remembered crew path and working directory before anything
/// is started. Paths must be absolute: `wsl.exe --exec` does not load shell
/// configuration, so PATH lookup would be unreliable.
pub fn check_spot(loc: &Location, spot: &Spot) -> Result<(), Problem> {
    let crew = spot.exe.trim();
    let workdir = spot.workdir.trim();
    match loc {
        Location::Native => {
            if crew.is_empty() || !std::path::Path::new(crew).is_absolute() {
                return Err(Problem::new(
                    format!("crew 路径必须是绝对路径：{crew:?}"),
                    "填 crew-rs 可执行文件的绝对路径（例如 /home/<你>/crew-rs/target/debug/crew）",
                ));
            }
            if workdir.is_empty() || !std::path::Path::new(workdir).is_absolute() {
                return Err(Problem::new(
                    format!("工作目录必须是绝对路径：{workdir:?}"),
                    "填一个已存在目录的绝对路径；crew serve 把它当作「当前项目」",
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
        let l = serve_launch(&Location::Native, "/opt/crew/bin/crew", "/home/u/proj");
        assert_eq!(
            l,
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
        let l = serve_launch(&loc, "/home/u/crew-rs/target/debug/crew", "~");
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

    #[test]
    fn spot_paths_must_be_absolute() {
        let wsl = Location::Wsl {
            distro: "Ubuntu".into(),
        };
        let spot = |c: &str, w: &str| Spot {
            exe: c.into(),
            workdir: w.into(),
        };
        assert!(check_spot(&wsl, &spot("/home/u/crew", "~")).is_ok());
        assert!(check_spot(&wsl, &spot("/home/u/crew", "/srv")).is_ok());
        assert!(check_spot(&wsl, &spot("crew", "~")).is_err());
        assert!(check_spot(&wsl, &spot("/home/u/crew", "proj")).is_err());
        assert!(check_spot(&wsl, &spot("/home/u/crew", "~/proj")).is_err());
        assert!(check_spot(&Location::Native, &spot("crew", "/tmp")).is_err());
        assert!(check_spot(&Location::Native, &spot("", "/tmp")).is_err());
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
}
