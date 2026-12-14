//! Pure logic of the shell: where to run, the exact argv, how to recognise a
//! crew that speaks `serve --stdio`. Nothing here touches Tauri or spawns a process,
//! so all of it is unit-tested (PLAN §4.12).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `wsl.exe` is resolved through the Windows search path (System32).
pub const WSL_EXE: &str = "wsl.exe";

/// Sets PATH in front of crew inside the distro (see [`crew_launch`]).
pub const ENV_EXE: &str = "/usr/bin/env";

/// `crew serve --stdio` (PLAN §4.31.2): the shell talks to serve over the
/// child's stdin / stdout, so there is no port, no token and no reliance on
/// WSL2 forwarding localhost. stdin is the data channel, so when the shell
/// dies for any reason, kill -9 and Task Manager included, the OS closes it
/// and crew serve exits, also through the `wsl.exe` relay. Its presence in
/// `serve --help` is also how the shell tells a new enough crew-rs apart.
pub const STDIO_FLAG: &str = "--stdio";

/// How long to wait for the hello frame before giving up (PLAN §4.31.2).
pub const HELLO_TIMEOUT_SECS: u64 = 10;

/// Upper bound for the whole WSL probe; the script has its own, shorter
/// limits per step (PLAN §4.12「WSL 自动探测」).
pub const PROBE_TIMEOUT_SECS: u64 = 30;

/// How long a WSL distribution may take to come up before serving, on a
/// cold start (PLAN §4.12「WSL 冷启动」). Separate from [`HELLO_TIMEOUT_SECS`]:
/// the hello deadline starts only after the warm-up returned.
pub const PREWARM_TIMEOUT_SECS: u64 = 60;

/// The marker that makes the keep-awake process identifiable, so crew only
/// ever stops its own (PLAN §4.12「WSL 保活」).
pub const KEEP_AWAKE_MARKER: &str = "crew-keep-awake";

/// Where `crew serve` runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Location {
    Native,
    Wsl { distro: String },
}

impl Location {
    /// `native` or `wsl:<distro>`: `location.last` in `app.toml` and the keys
    /// of `cache.json`.
    pub fn key(&self) -> String {
        match self {
            Location::Native => "native".to_string(),
            Location::Wsl { distro } => format!("wsl:{distro}"),
        }
    }

    /// Reads [`Location::key`] back; `None` for anything else, a distro name
    /// outside `[A-Za-z0-9._-]` included.
    pub fn from_key(key: &str) -> Option<Location> {
        if key == "native" {
            return Some(Location::Native);
        }
        let distro = key.strip_prefix("wsl:")?;
        is_safe_distro_name(distro).then(|| Location::Wsl {
            distro: distro.to_string(),
        })
    }
}

/// What the shell remembers for one location (PLAN §4.12「外壳配置」).
///
/// `exe` is a path the user typed under 「高级」. Only when `pinned` does it
/// win over the bundled / detected crew; otherwise it is the last fallback.
/// A D1 config has `exe` but no `pinned`, so its path becomes that fallback.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot {
    #[serde(default)]
    pub exe: String,
    #[serde(default)]
    pub pinned: bool,
    /// The crew-rs the WSL probe found last time; checked again before use.
    #[serde(default)]
    pub found: String,
    /// PATH of the user's login shell in the distro, from the WSL probe.
    /// Empty means unknown, so the next start probes once to fill it in.
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub workdir: String,
}

impl Spot {
    /// Records what the chooser sent: a non-empty crew path pins it, an empty
    /// one unpins and keeps the old path as fallback. `crew` and `workdir`
    /// are already cleaned, and `workdir` already defaulted.
    pub fn apply_input(&mut self, crew: &str, workdir: &str) {
        if crew.is_empty() {
            self.pinned = false;
        } else {
            self.exe = crew.to_string();
            self.pinned = true;
        }
        self.workdir = workdir.to_string();
    }
}

/// The run locations the shell remembers, in memory. On disk the user's
/// choices live in `app.toml`'s `[location]` (`appfile`) and what the shell
/// found by itself (`found`, `path`) in `cache.json` ([`Cache`]); both sit in
/// the shell's config directory, never in crew's data directory (DESIGN 15,
/// 35). The serde shape is also the old `config.json` (`migrate`) and what
/// `get_state` shows the chooser.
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
    /// What to start without showing the chooser: the last location with the
    /// inputs the chooser would prefill (a crew path only when pinned, as
    /// the page's 「自动」). `None` when nothing was saved yet.
    pub fn saved_start(&self) -> Option<(Location, String, String)> {
        let loc = self.last.clone()?;
        let spot = self.spot(&loc);
        let crew = if spot.pinned { spot.exe } else { String::new() };
        Some((loc, crew, spot.workdir))
    }

    pub fn spot(&self, loc: &Location) -> Spot {
        match loc {
            Location::Native => self.native.clone(),
            Location::Wsl { distro } => self.wsl.get(distro).cloned().unwrap_or_default(),
        }
    }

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
    /// Environment for a native child. WSL children get theirs inside the
    /// argv (`/usr/bin/env`), because `wsl.exe` does not pass the host's
    /// variables on.
    pub env: Vec<(String, String)>,
}

/// A failure shown in the window: what went wrong and what to do next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub message: String,
    pub hint: String,
    pub stderr: Vec<String>,
    /// The fix is in 「高级」 (crew path), so the chooser opens it.
    pub open_advanced: bool,
    #[serde(rename = "apiMismatch", skip_serializing_if = "Option::is_none")]
    pub api_mismatch: Option<ApiMismatch>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiMismatch {
    pub app_api: u32,
    pub serve_api: u32,
    pub serve_version: Option<String>,
}

impl Problem {
    pub fn new(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Problem {
            message: message.into(),
            hint: hint.into(),
            stderr: Vec::new(),
            open_advanced: false,
            api_mismatch: None,
        }
    }

    pub fn advanced(mut self) -> Self {
        self.open_advanced = true;
        self
    }

    pub fn with_stderr(mut self, stderr: Vec<String>) -> Self {
        self.stderr = stderr;
        self
    }
}

/// `path` is the login shell's PATH (WSL only, may be empty): `wsl.exe
/// --exec` skips shell configuration, so without it crew serve cannot find
/// hc or the agents in `~/.local/bin` and the like (#163). `env` carries
/// variables the host has and the distro must see (`HC_SESSION`, W8); in WSL
/// they travel as `/usr/bin/env` arguments, natively as the child's
/// environment. `env` would take a crew path containing `=` for an
/// assignment, so such a path goes without either.
fn crew_launch(
    loc: &Location,
    crew: &str,
    workdir: &str,
    path: &str,
    env: &[(String, String)],
    sub: &[&str],
) -> Launch {
    let mut tail: Vec<String> = Vec::new();
    let through_env = !crew.contains('=') && (!path.is_empty() || !env.is_empty());
    if matches!(loc, Location::Wsl { .. }) && through_env {
        tail.push(ENV_EXE.to_string());
        if !path.is_empty() {
            tail.push(format!("PATH={path}"));
        }
        tail.extend(env.iter().map(|(k, v)| format!("{k}={v}")));
    }
    tail.push(crew.to_string());
    tail.extend(sub.iter().map(|s| s.to_string()));
    match loc {
        Location::Native => Launch {
            program: tail.remove(0),
            args: tail,
            cwd: Some(workdir.to_string()),
            env: env.to_vec(),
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
                env: Vec::new(),
            }
        }
    }
}

/// The host's `HC_SESSION`, made safe to hand to `crew serve` (W8, PLAN
/// §4.12). Empty, overly long or containing `=` or control characters means
/// 「keep the default session」rather than a broken environment.
pub fn usable_session(raw: &str) -> Option<String> {
    let ok =
        !raw.is_empty() && raw.len() <= 128 && !raw.chars().any(|c| c.is_control() || c == '=');
    ok.then(|| raw.to_string())
}

/// `crew serve --stdio` (PLAN §4.31.2).
pub fn serve_launch(
    loc: &Location,
    crew: &str,
    workdir: &str,
    path: &str,
    env: &[(String, String)],
) -> Launch {
    crew_launch(loc, crew, workdir, path, env, &["serve", STDIO_FLAG])
}

/// `crew serve --help`, used to make sure the binary is crew-rs and knows
/// `--stdio` before starting it (an old build or another program may be first
/// on PATH). No environment: `serve --help` does not depend on it.
pub fn help_launch(loc: &Location, crew: &str, workdir: &str, path: &str) -> Launch {
    crew_launch(loc, crew, workdir, path, &[], &["serve", "--help"])
}

pub fn help_supports_stdio(help: &str) -> bool {
    help.lines()
        .any(|line| line.trim_start().starts_with(STDIO_FLAG))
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

/// A distro name reaches `wsl.exe -d`, so it may contain only
/// `[A-Za-z0-9._-]`. Checked before any `wsl.exe -d`; whether the distro is
/// installed is [`check_distro`].
pub fn check_distro_name(name: &str) -> Result<(), Problem> {
    if is_safe_distro_name(name) {
        return Ok(());
    }
    Err(Problem::new(
        format!("invalid WSL distro name: {name:?}"),
        "a name may contain only letters, digits, dots, underscores and hyphens; pick a distro from the list again",
    ))
}

/// [`check_distro_name`], plus: `wsl.exe -l -q` listed it.
pub fn check_distro(name: &str, listed: &[String]) -> Result<(), Problem> {
    check_distro_name(name)?;
    if !listed.iter().any(|d| d == name) {
        return Err(Problem::new(
            format!("WSL has no distro named {name}"),
            "run wsl.exe -l -q to list the installed distros, then pick one from the list again",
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
            Os::Windows => r"C:\Users\<you>\crew-rs\target\release\crew.exe",
            Os::Unix => "/home/<you>/crew-rs/target/debug/crew",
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

/// Validates a typed or saved crew path before anything is started. Paths
/// must be absolute: `wsl.exe --exec` does not load shell configuration, so
/// PATH lookup would be unreliable.
pub fn check_crew_path(loc: &Location, crew: &str, os: Os) -> Result<(), Problem> {
    let crew = crew.trim();
    match loc {
        Location::Native => {
            if crew.is_empty() || !is_absolute_on(crew, os) {
                return Err(Problem::new(
                    format!("crew path must be absolute: {crew:?}"),
                    format!(
                        "enter the absolute path to the crew-rs executable (for example {}), or leave it empty to use the bundled crew",
                        os.example_crew()
                    ),
                ));
            }
            let is_exe = last_segment(crew, os)
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("exe"));
            if os == Os::Windows && !is_exe {
                return Err(Problem::new(
                    format!("crew path must point to crew.exe: {crew:?}"),
                    format!(
                        "This PC mode needs crew.exe from the Windows build of crew-rs (for example {}); when .exe is left out it is added only if that file exists; for a crew inside WSL, pick the WSL run location",
                        os.example_crew()
                    ),
                ));
            }
        }
        Location::Wsl { distro } => {
            if !crew.starts_with('/') {
                return Err(Problem::new(
                    format!("crew path in {distro} must be absolute: {crew:?}"),
                    "wsl.exe --exec does not load the shell config, so ~/.cargo/bin may not be on PATH; enter the absolute path to crew-rs in the distro, or leave it empty to let the shell search for it",
                ));
            }
        }
    }
    Ok(())
}

pub fn check_workdir(loc: &Location, workdir: &str, os: Os) -> Result<(), Problem> {
    let workdir = workdir.trim();
    match loc {
        Location::Native => {
            if workdir.is_empty() || !is_absolute_on(workdir, os) {
                let example = match os {
                    Os::Windows => r" (for example C:\Users\<you>)",
                    Os::Unix => "",
                };
                return Err(Problem::new(
                    format!("working directory must be absolute: {workdir:?}"),
                    format!(
                        "enter the absolute path of an existing directory{example}; crew serve uses it as the current project"
                    ),
                )
                .advanced());
            }
        }
        Location::Wsl { distro } => {
            if workdir != "~" && !workdir.starts_with('/') {
                return Err(Problem::new(
                    format!("working directory in {distro} must be ~ or absolute: {workdir:?}"),
                    "enter ~ or an absolute path inside the distro (do not use a Windows directory under /mnt/c)",
                )
                .advanced());
            }
        }
    }
    Ok(())
}

/// The working directory used when 「高级」 leaves it empty.
pub fn default_workdir(loc: &Location, home: &str) -> String {
    match loc {
        Location::Native => home.to_string(),
        Location::Wsl { .. } => "~".to_string(),
    }
}

/// `crew.exe` / `crew`: the file name of the crew shipped with the shell.
pub fn crew_file_name(os: Os) -> &'static str {
    match os {
        Os::Windows => "crew.exe",
        Os::Unix => "crew",
    }
}

/// The crew next to the shell executable (`std::env::current_exe()`): the
/// installer puts the matching `crew.exe` beside `crew-desktop.exe`, and a
/// development build finds the main crate's binary in the same `target/`
/// directory. `None` when the path has no directory part.
pub fn bundled_crew(shell_exe: &str, os: Os) -> Option<String> {
    let seps: &[char] = match os {
        Os::Windows => &['\\', '/'],
        Os::Unix => &['/'],
    };
    let cut = shell_exe.rfind(seps)?;
    let (dir, rest) = shell_exe.split_at(cut);
    let sep = rest.chars().next()?;
    Some(format!("{dir}{sep}{}", crew_file_name(os)))
}

/// Where the crew that is about to start came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Typed under 「高级」 and pinned.
    Pinned,
    /// Next to the shell executable.
    Bundled,
    /// The path the WSL probe found last time.
    Cached,
    /// Found by the WSL probe just now.
    Detected,
    /// A saved, unpinned path (e.g. from a D1 config).
    Saved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub exe: String,
    pub source: Source,
    /// The login PATH to start it with (WSL); empty means none.
    pub path: String,
}

/// The new values of `Spot::found` and `Spot::path` after [`resolve_crew`];
/// also one location's entry in `cache.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotCache {
    #[serde(default)]
    pub found: String,
    #[serde(default)]
    pub path: String,
}

/// `cache.json` next to `app.toml` (PLAN §4.36.2): what the shell found or
/// saw by itself, not what the user chose, so the background PATH refresh
/// never rewrites a file the user may have open, and a theme that follows
/// the system is never pinned to the colour it had that day. Deleting the
/// file loses nothing but one more probe.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cache {
    /// Keyed by [`Location::key`].
    #[serde(default)]
    pub spots: BTreeMap<String, SpotCache>,
    /// The theme the crew page last showed (`set_ui_theme`): `dark` / `light`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_theme_seen: Option<String>,
    /// The language the crew page last showed (`set_ui_lang`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_lang_seen: Option<String>,
}

impl Cache {
    /// Copies the cached `found` and `path` into the locations of `config`.
    pub fn fill(&self, config: &mut Config) {
        for (key, cached) in &self.spots {
            let Some(loc) = Location::from_key(key) else {
                continue;
            };
            let mut spot = config.spot(&loc);
            spot.found = cached.found.clone();
            spot.path = cached.path.clone();
            match loc {
                Location::Native => config.native = spot,
                Location::Wsl { distro } => {
                    config.wsl.insert(distro, spot);
                }
            }
        }
    }

    /// Records `spot`'s `found` and `path`; `false` when they were already
    /// recorded (nothing to write). Empty ones are dropped, not stored.
    pub fn note(&mut self, loc: &Location, spot: &Spot) -> bool {
        let entry = SpotCache {
            found: spot.found.clone(),
            path: spot.path.clone(),
        };
        let key = loc.key();
        if entry == SpotCache::default() {
            return self.spots.remove(&key).is_some();
        }
        if self.spots.get(&key) == Some(&entry) {
            return false;
        }
        self.spots.insert(key, entry);
        true
    }
}

/// What the WSL probe reported: the first crew-rs it found, and the
/// candidates it rejected because their `serve --help` lacks `--stdio`
/// (typically an old build or another program).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probe {
    pub found: Option<String>,
    pub rejected: Vec<String>,
    /// The login shell's PATH, already cleaned by [`clean_login_path`].
    pub path: Option<String>,
}

/// Picks the crew to start, in the order of PLAN §4.12「crew 路径」:
/// pinned path → bundled (native) / cached (WSL) → probe (WSL) → saved
/// fallback. `check(exe, path)` runs `serve --help` and fails unless it
/// knows `--stdio`; `probe` runs the WSL probe. Returns the
/// result and the new cache: a cached path that fails its check is dropped
/// so the next start probes again instead of sticking to it.
///
/// WSL also needs the login PATH (#163). While none is cached the probe runs
/// once whatever the crew source, a pinned path or a working cache included,
/// so a config from before `path` existed fills it in on its first start.
/// One start probes at most once; without a PATH crew still starts.
pub fn resolve_crew(
    loc: &Location,
    spot: &Spot,
    bundled: Option<&str>,
    os: Os,
    is_file: impl Fn(&str) -> bool,
    mut check: impl FnMut(&str, &str) -> Result<(), Problem>,
    probe: impl FnOnce() -> Result<Probe, Problem>,
) -> (Result<Resolved, Problem>, SpotCache) {
    let mut cache = SpotCache {
        found: spot.found.clone(),
        path: spot.path.clone(),
    };
    let mut use_path = |exe: &str, source: Source, path: &str| -> Result<Resolved, Problem> {
        let manual = matches!(source, Source::Pinned | Source::Saved);
        if manual {
            check_crew_path(loc, exe, os).map_err(Problem::advanced)?;
        }
        check(exe, path).map_err(|p| if manual { p.advanced() } else { p })?;
        Ok(Resolved {
            exe: exe.to_string(),
            source,
            path: path.to_string(),
        })
    };
    let saved = (!spot.exe.trim().is_empty()).then_some(spot.exe.as_str());
    let pinned = saved.filter(|_| spot.pinned);
    match loc {
        Location::Native => {
            if let Some(exe) = pinned {
                return (use_path(exe, Source::Pinned, ""), cache);
            }
            if let Some(b) = bundled.filter(|b| is_file(b)) {
                return (use_path(b, Source::Bundled, ""), cache);
            }
            if let Some(exe) = saved {
                return (use_path(exe, Source::Saved, ""), cache);
            }
            let place = bundled.unwrap_or(crew_file_name(os));
            let p = Problem::new(
                format!("bundled crew not found: {place}"),
                "rerun the crew installer to repair the installation; when developing, cargo build the main crate first so crew and crew-desktop land in the same target directory; or enter the path to the crew-rs executable under Advanced",
            )
            .advanced();
            (Err(p), cache)
        }
        Location::Wsl { distro } => {
            let mut probe = Some(probe);
            let mut run_probe = |cache: &mut SpotCache| {
                let probed = probe.take().map(|f| f());
                if let Some(Ok(Probe { path: Some(p), .. })) = &probed {
                    cache.path = p.clone();
                }
                probed
            };
            let mut probed = None;
            if cache.path.is_empty() {
                probed = run_probe(&mut cache);
            }
            if let Some(exe) = pinned {
                let path = cache.path.clone();
                return (use_path(exe, Source::Pinned, &path), cache);
            }
            if !cache.found.is_empty() {
                let (cached, path) = (cache.found.clone(), cache.path.clone());
                if let Ok(r) = use_path(&cached, Source::Cached, &path) {
                    return (Ok(r), cache);
                }
                cache.found.clear();
            }
            if probed.is_none() {
                probed = run_probe(&mut cache);
            }
            let probed = probed.unwrap_or_else(|| Ok(Probe::default()));
            let path = cache.path.clone();
            if let Ok(Probe { found: Some(p), .. }) = &probed {
                let r = use_path(p, Source::Detected, &path);
                if r.is_ok() {
                    cache.found = p.clone();
                }
                return (r, cache);
            }
            if let Some(exe) = saved {
                return (use_path(exe, Source::Saved, &path), cache);
            }
            let p = match probed {
                Err(p) => p.advanced(),
                Ok(Probe { rejected, .. }) => wsl_not_found(distro, &rejected),
            };
            (Err(p), cache)
        }
    }
}

fn wsl_not_found(distro: &str, rejected: &[String]) -> Problem {
    let stderr = rejected
        .iter()
        .map(|c| {
            format!(
                "skipped {c}: serve --help has no --stdio (not crew-rs, or too old for this app)"
            )
        })
        .collect();
    Problem::new(
        format!("crew-rs not found in {distro}"),
        format!(
            "install crew-rs in {distro}: in the crew-rs repository run cargo install --path . (installs into ~/.cargo/bin), or put a built crew into ~/.local/bin; then press Start again; you can also enter its absolute path under Advanced"
        ),
    )
    .with_stderr(stderr)
    .advanced()
}

/// The probe run inside the distro by `/bin/sh -c`. A fixed string: nothing
/// the user typed is ever spliced into it.
///
/// The login shell runs interactively (`-lic`) because many setups add
/// `~/.cargo/bin` to PATH only in `.bashrc` / `.zshrc`; its output goes to a
/// temp file, not a pipe, so a background process started by an rc file cannot
/// hold the probe open, and only the lines between the two markers count, so
/// motd and rc noise are ignored. Each executable candidate must list
/// `--stdio` in `serve --help`, which rules out old builds and other
/// programs. The same login shell also reports its PATH, which crew serve is
/// started with.
pub const WSL_PROBE_SCRIPT: &str = r#"t() { if command -v timeout >/dev/null 2>&1; then timeout -k 2 "$@"; else shift; "$@"; fi; }
s=$(getent passwd "$(id -un)" 2>/dev/null | cut -d: -f7)
[ -x "$s" ] || s=$SHELL
[ -x "$s" ] || s=/bin/sh
f=$(mktemp 2>/dev/null) || f=/dev/null
t 10 "$s" -lic 'echo; echo @crew-path-begin; command -v crew; printf "@crew-login-path %s\n" "$PATH"; echo @crew-path-end' </dev/null >"$f" 2>/dev/null
p=$(sed -n '/@crew-path-begin/,/@crew-path-end/p' "$f" 2>/dev/null | sed -n 's/^@crew-login-path //p' | head -n 1)
[ -z "$p" ] || printf '@crew-probe path %s\n' "$p"
{ sed -n '/@crew-path-begin/,/@crew-path-end/p' "$f" 2>/dev/null | grep '^/'
  printf '%s\n' "$HOME/.cargo/bin/crew" "$HOME/.local/bin/crew" /usr/local/bin/crew /usr/bin/crew
} | while IFS= read -r c; do
  [ -f "$c" ] && [ -x "$c" ] || continue
  if t 5 "$c" serve --help </dev/null 2>/dev/null | grep -q -e '^ *--stdio'; then
    echo "@crew-probe ok $c"
    break
  fi
  echo "@crew-probe no $c"
done
[ "$f" = /dev/null ] || rm -f "$f"
"#;

/// `wsl.exe -d <distro> --cd ~ --exec /bin/sh -c <WSL_PROBE_SCRIPT>`. The
/// distro name has passed [`check_distro`].
pub fn wsl_probe_launch(distro: &str) -> Launch {
    Launch {
        program: WSL_EXE.to_string(),
        args: [
            "-d",
            distro,
            "--cd",
            "~",
            "--exec",
            "/bin/sh",
            "-c",
            WSL_PROBE_SCRIPT,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect(),
        cwd: None,
        env: Vec::new(),
    }
}

/// `wsl.exe -d <distro> --exec sh -c "while :; do sleep 3600; done" crew-keep-awake`
/// (W1, PLAN §4.12「WSL 保活」). One long-lived client keeps the distro from
/// idling out while the shell is closed, so hc core and the staff terminals
/// inside survive. The `$0` argument is the marker [`KEEP_AWAKE_MARKER`], which
/// stays in the process's argv (unlike `exec tail`, which would drop it), so
/// the distro can list and stop exactly these processes.
pub fn keep_awake_launch(distro: &str) -> Launch {
    Launch {
        program: WSL_EXE.to_string(),
        args: [
            "-d",
            distro,
            "--exec",
            "sh",
            "-c",
            KEEP_AWAKE_LOOP,
            KEEP_AWAKE_MARKER,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect(),
        cwd: None,
        env: Vec::new(),
    }
}

const KEEP_AWAKE_LOOP: &str = "while :; do sleep 3600; done";

/// The exact `ps -o args=` line of crew's keep-awake client. The scripts below
/// compare the whole line with `=`, not a pattern: `grep crew-keep-awake`,
/// `pgrep -f crew-keep-awake` and the `sh -c` running the script itself all
/// end with the marker too, and matching those would skip the real client and
/// kill somebody else's process (judge D2).
pub fn keep_awake_argv() -> String {
    format!("sh -c {KEEP_AWAKE_LOOP} {KEEP_AWAKE_MARKER}")
}

/// Lists crew's keep-awake processes in the distro; only the exact argv
/// [`keep_awake_argv`] counts.
pub fn keep_awake_status_script() -> String {
    format!(
        r#"ps -eo pid=,args= 2>/dev/null | while read -r p rest; do if [ "$rest" = "{}" ]; then echo "@crew-keep-awake pid $p"; fi; done"#,
        keep_awake_argv()
    )
}

/// Stops crew's keep-awake processes in the distro; same exact match as
/// [`keep_awake_status_script`]. Only crew's own client is touched, so other
/// clients the user has open keep the distro as they did before.
pub fn keep_awake_kill_script() -> String {
    format!(
        r#"ps -eo pid=,args= 2>/dev/null | while read -r p rest; do if [ "$rest" = "{}" ]; then kill "$p" 2>/dev/null && echo "@crew-keep-awake stopped $p"; fi; done"#,
        keep_awake_argv()
    )
}

/// `wsl.exe -d <distro> --exec sh -c <script>` for the two keep-awake
/// scripts; the scripts are fixed strings, nothing the user typed is spliced.
pub fn distro_script_launch(distro: &str, script: &str) -> Launch {
    Launch {
        program: WSL_EXE.to_string(),
        args: ["-d", distro, "--exec", "sh", "-c", script]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        cwd: None,
        env: Vec::new(),
    }
}

/// Pids from `@crew-keep-awake pid <n>` and `@crew-keep-awake stopped <n>`
/// lines; anything else (motd, shell noise) is ignored.
pub fn parse_keep_awake_pids(stdout: &str) -> Vec<u32> {
    stdout
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("@crew-keep-awake pid ")?.trim();
            rest.parse().ok()
        })
        .collect()
}

/// `wsl.exe -d <distro> --exec true`: starts the distro (and systemd, which
/// WSL waits for) without loading a shell (W3, PLAN §4.12「WSL 冷启动」).
/// Its budget is [`PREWARM_TIMEOUT_SECS`], so the address deadline that
/// follows is not eaten by a cold boot.
pub fn prewarm_launch(distro: &str) -> Launch {
    Launch {
        program: WSL_EXE.to_string(),
        args: ["-d", distro, "--exec", "true"]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        cwd: None,
        env: Vec::new(),
    }
}

/// Whether a fresh probe found a login PATH worth replacing the cached one
/// with (W2). The background refresh saves it for the next start.
pub fn login_path_changed(cached: &str, probed: Option<&str>) -> bool {
    probed.is_some_and(|p| !p.is_empty() && p != cached)
}

fn is_probe_path(p: &str) -> bool {
    p.starts_with('/') && !p.chars().any(char::is_control)
}

/// The login PATH as reported by the probe, made safe to pass on: nothing
/// with control characters, only absolute segments (first occurrence of
/// each, order kept). `None` when nothing is left.
pub fn clean_login_path(raw: &str) -> Option<String> {
    if raw.chars().any(char::is_control) {
        return None;
    }
    let mut kept: Vec<&str> = Vec::new();
    for seg in raw.split(':') {
        if seg.starts_with('/') && !kept.contains(&seg) {
            kept.push(seg);
        }
    }
    (!kept.is_empty()).then(|| kept.join(":"))
}

/// Reads the probe's stdout. Only `@crew-probe ok|no <absolute path>` and
/// `@crew-probe path <PATH>` lines count; everything else (motd, rc output,
/// `wsl.exe` notices) is ignored.
pub fn parse_probe(stdout: &str) -> Probe {
    let mut probe = Probe::default();
    for line in stdout.lines() {
        let line = line.trim_end_matches(['\r', '\0']);
        let Some(rest) = line.strip_prefix("@crew-probe ") else {
            continue;
        };
        if let Some(p) = rest.strip_prefix("path ") {
            if probe.path.is_none() {
                probe.path = clean_login_path(p);
            }
        } else if let Some(p) = rest.strip_prefix("ok ") {
            if is_probe_path(p) && probe.found.is_none() {
                probe.found = Some(p.to_string());
            }
        } else if let Some(p) = rest.strip_prefix("no ")
            && is_probe_path(p)
            && !probe.rejected.iter().any(|r| r == p)
        {
            probe.rejected.push(p.to_string());
        }
    }
    probe
}

/// PLAN §4.31.3: serve's api level must equal the one this app speaks. When
/// it does not, the chooser says which side is behind and how to update it;
/// pressing Start again checks again.
pub fn check_api(
    loc: &Location,
    expected: u32,
    hello: &crate::backend::Hello,
) -> Result<(), Problem> {
    if hello.api == expected {
        return Ok(());
    }
    let (behind, how) = match loc {
        Location::Wsl { distro } => (
            if hello.api < expected { format!("the crew in {distro}") } else { "this app".to_string() },
            if hello.api < expected {
                format!("update crew-rs in {distro} (in the crew-rs checkout run make install-linux, or install the matching release), then press Start")
            } else {
                "install the crew app that matches the crew in this distribution (make install-windows, or the matching installer), then press Start".to_string()
            },
        ),
        Location::Native => (
            "the bundled crew".to_string(),
            "reinstall the crew app so that crew.exe and crew-desktop.exe come from the same build, or clear the crew path under Advanced, then press Start".to_string(),
        ),
    };
    let mut problem = Problem::new(
        format!(
            "{behind} is out of step: crew serve speaks api {} (build {} {}), this app speaks api {expected}",
            hello.api, hello.build.version, hello.build.commit
        ),
        how,
    );
    problem.api_mismatch = Some(ApiMismatch {
        app_api: expected,
        serve_api: hello.api,
        serve_version: (!hello.build.version.is_empty()).then(|| hello.build.version.clone()),
    });
    Err(problem)
}

/// The hint shown when `crew serve` exits before saying hello.
pub fn exit_hint(loc: &Location) -> String {
    match loc {
        Location::Wsl { distro } => format!(
            "check in {distro} that the crew path exists and is executable (wsl.exe -d {distro} --exec crew serve --help), then read the stderr above"
        ),
        Location::Native => {
            "follow the hint in the stderr above; you can also run the same command by hand in a terminal to reproduce".into()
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

    #[test]
    fn exit_hint_names_the_place_to_look() {
        let native = exit_hint(&Location::Native);
        assert!(native.contains("run the same command by hand"), "{native}");
        let wsl = exit_hint(&ubuntu());
        assert!(wsl.contains("Ubuntu"), "{wsl}");
        assert!(wsl.contains("crew serve --help"), "{wsl}");
    }

    fn hello(api: u32) -> crate::backend::Hello {
        crate::backend::Hello {
            api,
            build: crate::backend::Build {
                version: "0.0.1".into(),
                commit: "abc1234".into(),
            },
        }
    }

    /// PLAN §4.31.3: equal api levels only; the message names the side that
    /// is behind and the hint says how to update it.
    #[test]
    fn check_api_wants_equal_levels_and_says_who_to_update() {
        assert!(check_api(&ubuntu(), 2, &hello(2)).is_ok());
        let old_crew = check_api(&ubuntu(), 2, &hello(1)).unwrap_err();
        assert_eq!(
            old_crew.message,
            "the crew in Ubuntu is out of step: crew serve speaks api 1 (build 0.0.1 abc1234), this app speaks api 2"
        );
        assert!(
            old_crew.hint.contains("make install-linux"),
            "{}",
            old_crew.hint
        );
        let old_app = check_api(&ubuntu(), 2, &hello(3)).unwrap_err();
        assert!(
            old_app.message.starts_with("this app is out of step"),
            "{}",
            old_app.message
        );
        assert!(
            old_app.hint.contains("make install-windows"),
            "{}",
            old_app.hint
        );
        let native = check_api(&Location::Native, 2, &hello(1)).unwrap_err();
        assert!(
            native.hint.contains("reinstall the crew app"),
            "{}",
            native.hint
        );
    }

    #[test]
    fn api_mismatch_is_structured_only_for_mismatches() {
        let problem = check_api(&ubuntu(), 9, &hello(10)).unwrap_err();
        assert_eq!(
            serde_json::to_value(problem).unwrap()["apiMismatch"],
            serde_json::json!({"appApi": 9, "serveApi": 10, "serveVersion": "0.0.1"})
        );
        let mut missing = hello(8);
        missing.build = serde_json::from_str(r#"{"commit":"a"}"#).unwrap();
        assert_eq!(missing.build.version, "");
        assert_eq!(
            serde_json::to_value(check_api(&ubuntu(), 9, &missing).unwrap_err()).unwrap()["apiMismatch"]
                ["serveVersion"],
            serde_json::Value::Null
        );
        assert!(
            serde_json::to_value(Problem::new("x", "y"))
                .unwrap()
                .get("apiMismatch")
                .is_none()
        );
    }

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
    fn saved_start_uses_last_location_and_pinned_path_only() {
        let mut config = Config::default();
        assert_eq!(config.saved_start(), None);

        let ubuntu = Location::Wsl {
            distro: "Ubuntu".into(),
        };
        config.remember(
            &ubuntu,
            Spot {
                exe: "/old/crew".into(),
                pinned: false,
                found: "/home/u/.cargo/bin/crew".into(),
                path: "/usr/bin".into(),
                workdir: "~".into(),
            },
        );
        assert_eq!(
            config.saved_start(),
            Some((ubuntu.clone(), String::new(), "~".into()))
        );

        config.remember(
            &Location::Native,
            Spot {
                exe: "C:\\crew\\crew.exe".into(),
                pinned: true,
                workdir: "C:\\Users\\u".into(),
                ..Spot::default()
            },
        );
        assert_eq!(
            config.saved_start(),
            Some((
                Location::Native,
                "C:\\crew\\crew.exe".into(),
                "C:\\Users\\u".into()
            ))
        );
    }

    #[test]
    fn distro_name_must_be_listed_and_safe() {
        let listed = strings(&["Ubuntu", "Debian-12", "my distro"]);
        assert!(check_distro("Ubuntu", &listed).is_ok());
        assert!(check_distro("Debian-12", &listed).is_ok());
        assert!(check_distro("Fedora", &listed).is_err());
        for bad in ["my distro", "", "-d", "a;b", "Ubuntu\n", "..\\x", "名字"] {
            let err = check_distro(bad, &listed).unwrap_err();
            assert!(
                err.message.contains("invalid WSL distro name"),
                "{bad:?}: {err:?}"
            );
            assert!(!err.hint.is_empty());
        }
    }

    #[test]
    fn native_argv_exact() {
        let l = serve_launch(
            &Location::Native,
            "/opt/crew/bin/crew",
            "/home/u/proj",
            "",
            &[],
        );
        assert_eq!(
            l,
            Launch {
                program: "/opt/crew/bin/crew".into(),
                args: strings(&["serve", "--stdio"]),
                cwd: Some("/home/u/proj".into()),
                env: Vec::new(),
            }
        );
        let h = help_launch(&Location::Native, "/opt/crew/bin/crew", "/home/u/proj", "");
        assert_eq!(h.program, "/opt/crew/bin/crew");
        assert_eq!(h.args, strings(&["serve", "--help"]));
        assert_eq!(h.cwd.as_deref(), Some("/home/u/proj"));
    }

    #[test]
    fn wsl_argv_exact() {
        let loc = Location::Wsl {
            distro: "Ubuntu".into(),
        };
        let l = serve_launch(&loc, "/home/u/crew-rs/target/debug/crew", "~", "", &[]);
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
                    "--stdio",
                ]),
                cwd: None,
                env: Vec::new(),
            }
        );
        let h = help_launch(&loc, "/c", "/srv/p", "");
        assert_eq!(
            h.args,
            strings(&[
                "-d", "Ubuntu", "--cd", "/srv/p", "--exec", "/c", "serve", "--help"
            ])
        );
    }

    /// The shell starts only a crew whose `serve --help` lists `--stdio` as an
    /// option (a mention in some other option's text does not count).
    #[test]
    fn help_probe_wants_the_stdio_option() {
        let new = "Usage: crew serve [OPTIONS]\n\nOptions:\n      --port <PORT>\n      --no-open\n      --stdio\n          Serve the desktop app over stdin/stdout frames\n";
        assert!(help_supports_stdio(new));
        let old = "Usage: crew serve [OPTIONS]\n\nOptions:\n      --port <PORT>\n      --no-open\n      --exit-on-stdin-close\n          not --stdio\n";
        assert!(!help_supports_stdio(old));
        assert!(!help_supports_stdio(""));
    }

    fn check_spot(loc: &Location, spot: &Spot, os: Os) -> Result<(), Problem> {
        check_crew_path(loc, &spot.exe, os)?;
        check_workdir(loc, &spot.workdir, os)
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
            ..Spot::default()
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
    fn a_location_key_reads_back_only_for_a_safe_distro() {
        for loc in [
            Location::Native,
            Location::Wsl {
                distro: "Ubuntu-24.04".into(),
            },
        ] {
            assert_eq!(Location::from_key(&loc.key()), Some(loc));
        }
        assert_eq!(
            Location::Wsl {
                distro: "Ubuntu".into()
            }
            .key(),
            "wsl:Ubuntu"
        );
        for bad in [
            "",
            "wsl:",
            "wsl:bad name",
            "wsl:-x",
            "Native",
            "wsl",
            "local",
        ] {
            assert_eq!(Location::from_key(bad), None, "{bad}");
        }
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
                ..Spot::default()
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
        let l = serve_launch(&Location::Native, crew, r"C:\Users\u\my proj", "", &[]);
        assert_eq!(
            l,
            Launch {
                program: crew.into(),
                args: strings(&["serve", "--stdio"]),
                cwd: Some(r"C:\Users\u\my proj".into()),
                env: Vec::new(),
            }
        );
        let h = help_launch(&Location::Native, crew, r"C:\Users\u", "");
        assert_eq!(
            h,
            Launch {
                program: crew.into(),
                args: strings(&["serve", "--help"]),
                cwd: Some(r"C:\Users\u".into()),
                env: Vec::new(),
            }
        );
    }

    #[test]
    fn windows_native_paths_need_drive_or_unc() {
        let spot = |c: &str, w: &str| Spot {
            exe: c.into(),
            workdir: w.into(),
            ..Spot::default()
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
            assert!(
                err.message.contains("must be absolute"),
                "{c:?} {w:?}: {err:?}"
            );
            assert!(err.hint.contains(r"C:\"), "{c:?} {w:?}: {err:?}");
        }
    }

    #[test]
    fn windows_native_crew_must_be_exe() {
        let spot = |c: &str| Spot {
            exe: c.into(),
            workdir: r"C:\Users\u".into(),
            ..Spot::default()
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
                    workdir: "/tmp".into(),
                    ..Spot::default()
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
        let line = "CREW-STDIO/1\n".to_string();
        assert_eq!(decode_console(line.as_bytes()), line);
        let err = "crew: staff fe-dev is not available\r\nhint: run crew staff to list them\r\n";
        assert_eq!(decode_console(err.as_bytes()), err);
        assert_eq!(
            tail_lines(&decode_console(err.as_bytes()), 1),
            strings(&["hint: run crew staff to list them"])
        );
        assert_eq!(decode_console("中".as_bytes()), "中");
    }

    #[test]
    fn bundled_crew_sits_next_to_shell_exe() {
        assert_eq!(
            bundled_crew(
                r"C:\Users\u\AppData\Local\Programs\crew\crew-desktop.exe",
                Os::Windows
            )
            .as_deref(),
            Some(r"C:\Users\u\AppData\Local\Programs\crew\crew.exe")
        );
        assert_eq!(
            bundled_crew(r"D:\my apps\crew\crew-desktop.exe", Os::Windows).as_deref(),
            Some(r"D:\my apps\crew\crew.exe")
        );
        assert_eq!(
            bundled_crew("C:/tools/crew-desktop.exe", Os::Windows).as_deref(),
            Some("C:/tools/crew.exe")
        );
        assert_eq!(
            bundled_crew(r"\\?\C:\crew\crew-desktop.exe", Os::Windows).as_deref(),
            Some(r"\\?\C:\crew\crew.exe")
        );
        assert_eq!(
            bundled_crew("/home/u/crew-rs/target/debug/crew-desktop", Os::Unix).as_deref(),
            Some("/home/u/crew-rs/target/debug/crew")
        );
        // A backslash is an ordinary file-name character on Unix.
        assert_eq!(
            bundled_crew(r"/opt/a\b/crew-desktop", Os::Unix).as_deref(),
            Some(r"/opt/a\b/crew")
        );
        assert_eq!(bundled_crew("crew-desktop.exe", Os::Windows), None);
        assert_eq!(bundled_crew("crew-desktop", Os::Unix), None);
    }

    /// A `check` that accepts the listed paths (with `--exit-on-stdin-close`)
    /// and records every path it was asked about.
    fn checker<'a>(
        good: &'a [&'a str],
        seen: &'a std::cell::RefCell<Vec<String>>,
    ) -> impl FnMut(&str, &str) -> Result<(), Problem> + 'a {
        move |p: &str, _path: &str| {
            seen.borrow_mut().push(p.to_string());
            if good.contains(&p) {
                Ok(())
            } else {
                Err(Problem::new(format!("{p} serve --help 失败"), "x"))
            }
        }
    }

    fn no_probe() -> Result<Probe, Problem> {
        panic!("native mode never probes")
    }

    #[test]
    fn native_order_pinned_then_bundled_then_saved() {
        let bundled = r"C:\Programs\crew\crew.exe";
        let saved = r"C:\dev\crew.exe";
        let spot = |pinned| Spot {
            exe: saved.into(),
            pinned,
            workdir: r"C:\Users\u".into(),
            ..Spot::default()
        };
        let seen = std::cell::RefCell::new(Vec::new());
        let both = [bundled, saved];
        let run = |spot: &Spot, exists: &[&str]| {
            seen.borrow_mut().clear();
            let exists: Vec<String> = exists.iter().map(|s| s.to_string()).collect();
            let (r, cache) = resolve_crew(
                &Location::Native,
                spot,
                Some(bundled),
                Os::Windows,
                |p| exists.iter().any(|e| e == p),
                checker(&both, &seen),
                no_probe,
            );
            assert_eq!(cache, SpotCache::default());
            r
        };
        // Pinned wins even though the bundled crew exists.
        let r = run(&spot(true), &[bundled, saved]).unwrap();
        assert_eq!((r.exe.as_str(), r.source), (saved, Source::Pinned));
        // Unpinned: the bundled crew first ...
        let r = run(&spot(false), &[bundled, saved]).unwrap();
        assert_eq!((r.exe.as_str(), r.source), (bundled, Source::Bundled));
        assert_eq!(*seen.borrow(), strings(&[bundled]));
        // ... the saved path only when there is none next to the shell.
        let r = run(&spot(false), &[saved]).unwrap();
        assert_eq!((r.exe.as_str(), r.source), (saved, Source::Saved));
        // Nothing saved: the bundled crew is used without any configuration.
        let r = run(&Spot::default(), &[bundled]).unwrap();
        assert_eq!((r.exe.as_str(), r.source), (bundled, Source::Bundled));
    }

    #[test]
    fn native_without_any_crew_opens_advanced() {
        let seen = std::cell::RefCell::new(Vec::new());
        let (r, _) = resolve_crew(
            &Location::Native,
            &Spot::default(),
            Some("/home/u/crew-rs/target/debug/crew"),
            Os::Unix,
            |_| false,
            checker(&[], &seen),
            no_probe,
        );
        let p = r.unwrap_err();
        assert!(p.message.contains("bundled crew not found"), "{p:?}");
        assert!(
            p.message.contains("/home/u/crew-rs/target/debug/crew"),
            "{p:?}"
        );
        assert!(
            p.hint.contains("installer") && p.hint.contains("Advanced"),
            "{p:?}"
        );
        assert!(p.open_advanced);
        assert!(seen.borrow().is_empty());
    }

    #[test]
    fn pinned_path_fails_without_fallback() {
        let seen = std::cell::RefCell::new(Vec::new());
        let bundled = r"C:\Programs\crew\crew.exe";
        let spot = Spot {
            exe: r"C:\gone\crew.exe".into(),
            pinned: true,
            ..Spot::default()
        };
        let (r, _) = resolve_crew(
            &Location::Native,
            &spot,
            Some(bundled),
            Os::Windows,
            |_| true,
            checker(&[bundled], &seen),
            no_probe,
        );
        let p = r.unwrap_err();
        assert!(p.open_advanced, "{p:?}");
        assert_eq!(*seen.borrow(), strings(&[r"C:\gone\crew.exe"]));
        // A pinned path that breaks the path rules is rejected before running it.
        seen.borrow_mut().clear();
        let rel = Spot {
            exe: "crew.exe".into(),
            pinned: true,
            ..Spot::default()
        };
        let (r, _) = resolve_crew(
            &Location::Native,
            &rel,
            Some(bundled),
            Os::Windows,
            |_| true,
            checker(&[bundled], &seen),
            no_probe,
        );
        let p = r.unwrap_err();
        assert!(
            p.message.contains("must be absolute") && p.open_advanced,
            "{p:?}"
        );
        assert!(seen.borrow().is_empty());
    }

    const LOGIN_PATH: &str = "/home/u/.local/bin:/usr/local/bin:/usr/bin:/bin";

    fn ubuntu() -> Location {
        Location::Wsl {
            distro: "Ubuntu".into(),
        }
    }

    #[test]
    fn wsl_order_cached_then_probe_then_saved() {
        let seen = std::cell::RefCell::new(Vec::new());
        let cached = "/home/u/.cargo/bin/crew";
        let detected = "/home/u/.local/bin/crew";
        let saved = "/home/u/crew-rs/target/debug/crew";
        let good = [cached, detected, saved];
        let probes = std::cell::Cell::new(0);
        let probe = |found: Option<&str>| {
            let probes = &probes;
            let found = found.map(str::to_string);
            move || {
                probes.set(probes.get() + 1);
                Ok(Probe {
                    found,
                    rejected: Vec::new(),
                    path: Some(LOGIN_PATH.into()),
                })
            }
        };
        let spot = |found: &str| Spot {
            exe: saved.into(),
            found: found.into(),
            path: LOGIN_PATH.into(),
            workdir: "~".into(),
            ..Spot::default()
        };
        let resolve = |spot: &Spot, found: Option<&str>| {
            resolve_crew(
                &ubuntu(),
                spot,
                None,
                Os::Unix,
                |_| panic!("WSL paths are not checked on the Windows side"),
                checker(&good, &seen),
                probe(found),
            )
        };
        // A working cached path and PATH: no probe at all.
        let (r, f) = resolve(&spot(cached), Some(detected));
        let r = r.unwrap();
        assert_eq!((r.source, r.path.as_str()), (Source::Cached, LOGIN_PATH));
        assert_eq!(f.path, LOGIN_PATH);
        assert_eq!((f.found.as_str(), probes.get()), (cached, 0));
        // No cache: probe, and remember what it found.
        let (r, f) = resolve(&spot(""), Some(detected));
        let r = r.unwrap();
        assert_eq!((r.exe.as_str(), r.source), (detected, Source::Detected));
        assert_eq!((f.found.as_str(), probes.get()), (detected, 1));
        // Probe finds nothing: the saved (D1) path is the fallback.
        let (r, f) = resolve(&spot(""), None);
        let r = r.unwrap();
        assert_eq!((r.exe.as_str(), r.source), (saved, Source::Saved));
        assert_eq!((f.found.as_str(), probes.get()), ("", 2));
        // A pinned path skips cache and probe.
        let pinned = Spot {
            pinned: true,
            ..spot(cached)
        };
        let (r, f) = resolve(&pinned, Some(detected));
        let r = r.unwrap();
        assert_eq!((r.exe.as_str(), r.source), (saved, Source::Pinned));
        assert_eq!((f.found.as_str(), probes.get()), (cached, 2));
    }

    #[test]
    fn stale_cached_wsl_path_is_reprobed() {
        let seen = std::cell::RefCell::new(Vec::new());
        let stale = "/home/u/.cargo/bin/crew";
        let fresh = "/home/u/.local/bin/crew";
        let spot = Spot {
            found: stale.into(),
            path: "/old/bin".into(),
            workdir: "~".into(),
            ..Spot::default()
        };
        let (r, f) = resolve_crew(
            &ubuntu(),
            &spot,
            None,
            Os::Unix,
            |_| true,
            checker(&[fresh], &seen),
            || {
                Ok(Probe {
                    found: Some(fresh.into()),
                    rejected: Vec::new(),
                    path: Some(LOGIN_PATH.into()),
                })
            },
        );
        let r = r.unwrap();
        assert_eq!((r.source, r.path.as_str()), (Source::Detected, LOGIN_PATH));
        // The re-probe also replaces the cached PATH.
        assert_eq!(
            f,
            SpotCache {
                found: fresh.into(),
                path: LOGIN_PATH.into()
            }
        );
        assert_eq!(*seen.borrow(), strings(&[stale, fresh]));
        // Stale cache and nothing found: the cache is cleared, not kept.
        let (r, f) = resolve_crew(
            &ubuntu(),
            &spot,
            None,
            Os::Unix,
            |_| true,
            checker(&[], &seen),
            || Ok(Probe::default()),
        );
        assert!(r.is_err());
        assert_eq!(f.found, "");
        // A probe without a PATH keeps the old one rather than none.
        assert_eq!(f.path, "/old/bin");
    }

    #[test]
    fn wsl_not_found_explains_install_and_opens_advanced() {
        let seen = std::cell::RefCell::new(Vec::new());
        let (r, f) = resolve_crew(
            &ubuntu(),
            &Spot {
                workdir: "~".into(),
                ..Spot::default()
            },
            None,
            Os::Unix,
            |_| true,
            checker(&[], &seen),
            || {
                Ok(Probe {
                    found: None,
                    rejected: strings(&["/home/u/.local/bin/crew"]),
                    path: None,
                })
            },
        );
        let p = r.unwrap_err();
        assert_eq!(f, SpotCache::default());
        assert_eq!(p.message, "crew-rs not found in Ubuntu");
        assert!(p.hint.contains("cargo install --path ."), "{p:?}");
        assert!(p.hint.contains("~/.local/bin"), "{p:?}");
        assert!(p.hint.contains("Advanced"), "{p:?}");
        assert!(p.open_advanced);
        assert_eq!(p.stderr.len(), 1);
        assert!(p.stderr[0].contains("/home/u/.local/bin/crew"));
        assert!(p.stderr[0].contains("not crew-rs"));
        assert!(seen.borrow().is_empty());
        // A probe that failed (e.g. timed out) is reported, with 「高级」 open.
        let (r, _) = resolve_crew(
            &ubuntu(),
            &Spot::default(),
            None,
            Os::Unix,
            |_| true,
            checker(&[], &seen),
            || Err(Problem::new("查找超时", "x")),
        );
        let p = r.unwrap_err();
        assert_eq!(p.message, "查找超时");
        assert!(p.open_advanced);
    }

    #[test]
    fn wsl_probe_argv_exact() {
        let l = wsl_probe_launch("Ubuntu-24.04");
        assert_eq!(l.program, "wsl.exe");
        assert_eq!(
            l.args,
            vec![
                "-d".to_string(),
                "Ubuntu-24.04".into(),
                "--cd".into(),
                "~".into(),
                "--exec".into(),
                "/bin/sh".into(),
                "-c".into(),
                WSL_PROBE_SCRIPT.into(),
            ]
        );
        assert_eq!(l.cwd, None);
    }

    #[test]
    fn wsl_probe_script_is_fixed() {
        let s = WSL_PROBE_SCRIPT;
        // Login shell, interactive, between markers, into a file.
        assert!(s.contains(r#""$s" -lic 'echo; echo @crew-path-begin; command -v crew; printf "@crew-login-path %s\n" "$PATH"; echo @crew-path-end' </dev/null >"$f""#));
        // The login PATH: only from between the markers, first line only.
        assert!(s.contains(r#"sed -n 's/^@crew-login-path //p' | head -n 1)"#));
        assert!(s.contains(r#"printf '@crew-probe path %s\n' "$p""#));
        assert!(s.contains("sed -n '/@crew-path-begin/,/@crew-path-end/p'"));
        // Candidates after the login shell's answer, in order.
        let dirs = [
            "\"$HOME/.cargo/bin/crew\"",
            "\"$HOME/.local/bin/crew\"",
            "/usr/local/bin/crew",
            "/usr/bin/crew",
        ];
        let pos: Vec<usize> = dirs.iter().map(|d| s.find(d).unwrap()).collect();
        assert!(pos.windows(2).all(|w| w[0] < w[1]), "{pos:?}");
        // Each candidate must list --stdio as an option; time limits on both steps.
        assert!(
            s.contains(r#"t 5 "$c" serve --help </dev/null 2>/dev/null | grep -q -e '^ *--stdio'"#)
        );
        assert!(s.contains("t 10 \"$s\""));
        assert!(s.contains("echo \"@crew-probe ok $c\""));
        assert!(s.contains("echo \"@crew-probe no $c\""));
    }

    #[test]
    fn probe_output_tolerates_noise() {
        let out = "Welcome to Ubuntu 24.04 LTS\r\n * Documentation:  https://help.ubuntu.com\n/usr/games/fortune says hi\n@crew-path-begin\n\u{1b}]0;title\u{7}@crew-probe ok /fake\n@crew-probe ok /home/u/.cargo/bin/crew\r\n@crew-probe ok /home/u/.local/bin/crew\n";
        assert_eq!(
            parse_probe(out),
            Probe {
                found: Some("/home/u/.cargo/bin/crew".into()),
                rejected: Vec::new(),
                path: None,
            }
        );
        // Relative or control-character paths are not trusted.
        assert_eq!(
            parse_probe("@crew-probe ok crew\n@crew-probe ok /a\u{7}b\n"),
            Probe::default()
        );
    }

    #[test]
    fn probe_output_empty_finds_nothing() {
        assert_eq!(parse_probe(""), Probe::default());
        assert_eq!(parse_probe("\n\r\n"), Probe::default());
    }

    #[test]
    fn probe_output_rejected_candidates_listed() {
        let out = "@crew-probe no /home/u/.local/bin/crew\n@crew-probe no /home/u/.local/bin/crew\n@crew-probe ok /home/u/.cargo/bin/crew\n";
        assert_eq!(
            parse_probe(out),
            Probe {
                found: Some("/home/u/.cargo/bin/crew".into()),
                rejected: strings(&["/home/u/.local/bin/crew"]),
                path: None,
            }
        );
        assert_eq!(
            parse_probe("@crew-probe no /usr/bin/crew\n"),
            Probe {
                found: None,
                rejected: strings(&["/usr/bin/crew"]),
                path: None,
            }
        );
    }

    #[test]
    fn wsl_argv_with_login_path_exact() {
        let crew = "/home/u/.local/bin/crew";
        let l = serve_launch(&ubuntu(), crew, "/srv/p", LOGIN_PATH, &[]);
        assert_eq!(
            l,
            Launch {
                program: "wsl.exe".into(),
                args: strings(&[
                    "-d",
                    "Ubuntu",
                    "--cd",
                    "/srv/p",
                    "--exec",
                    "/usr/bin/env",
                    &format!("PATH={LOGIN_PATH}"),
                    crew,
                    "serve",
                    "--stdio",
                ]),
                cwd: None,
                env: Vec::new(),
            }
        );
        let h = help_launch(&ubuntu(), crew, "~", LOGIN_PATH);
        assert_eq!(
            h.args,
            strings(&[
                "-d",
                "Ubuntu",
                "--cd",
                "~",
                "--exec",
                "/usr/bin/env",
                &format!("PATH={LOGIN_PATH}"),
                crew,
                "serve",
                "--help",
            ])
        );
        // No PATH: exactly the old argv.
        let h = help_launch(&ubuntu(), crew, "~", "");
        assert_eq!(
            h.args,
            strings(&[
                "-d", "Ubuntu", "--cd", "~", "--exec", crew, "serve", "--help"
            ])
        );
        // env would read a crew path with `=` as an assignment.
        let odd = "/opt/a=b/crew";
        let h = help_launch(&ubuntu(), odd, "~", LOGIN_PATH);
        assert_eq!(
            h.args,
            strings(&[
                "-d", "Ubuntu", "--cd", "~", "--exec", odd, "serve", "--help"
            ])
        );
        // Native never gets it.
        let n = help_launch(&Location::Native, "/opt/crew", "/home/u", LOGIN_PATH);
        assert_eq!(n.program, "/opt/crew");
        assert_eq!(n.args, strings(&["serve", "--help"]));
    }

    #[test]
    fn probe_output_reads_login_path() {
        let out = format!(
            "motd\n@crew-probe path {LOGIN_PATH}\r\n@crew-probe path /second\n@crew-probe ok /home/u/.local/bin/crew\n"
        );
        let p = parse_probe(&out);
        assert_eq!(p.path.as_deref(), Some(LOGIN_PATH));
        assert_eq!(p.found.as_deref(), Some("/home/u/.local/bin/crew"));
        // Relative and empty segments dropped, duplicates once, order kept.
        assert_eq!(
            clean_login_path("/a/bin::.:bin:/usr/bin:/a/bin:~/x").as_deref(),
            Some("/a/bin:/usr/bin")
        );
        assert_eq!(clean_login_path(""), None);
        assert_eq!(clean_login_path(".:bin"), None);
        assert_eq!(clean_login_path("/usr/bin\u{1b}[0m:/bin"), None);
        assert_eq!(parse_probe("@crew-probe path \n").path, None);
        assert_eq!(parse_probe("@crew-login-path /usr/bin\n").path, None);
    }

    #[test]
    fn wsl_login_path_probed_once_when_missing() {
        let seen = std::cell::RefCell::new(Vec::new());
        let paths = std::cell::RefCell::new(Vec::new());
        let cached = "/home/u/.cargo/bin/crew";
        let pinned = "/opt/crew/bin/crew";
        let detected = "/home/u/.local/bin/crew";
        let probes = std::cell::Cell::new(0);
        let resolve = |spot: &Spot| {
            seen.borrow_mut().clear();
            paths.borrow_mut().clear();
            resolve_crew(
                &ubuntu(),
                spot,
                None,
                Os::Unix,
                |_| true,
                |exe: &str, path: &str| {
                    seen.borrow_mut().push(exe.to_string());
                    paths.borrow_mut().push(path.to_string());
                    Ok(())
                },
                || {
                    probes.set(probes.get() + 1);
                    Ok(Probe {
                        found: Some(detected.into()),
                        rejected: Vec::new(),
                        path: Some(LOGIN_PATH.into()),
                    })
                },
            )
        };
        // Old config: a working cache but no PATH → one probe, cache kept,
        // and the help check already runs with the PATH.
        let old = Spot {
            found: cached.into(),
            workdir: "~".into(),
            ..Spot::default()
        };
        let (r, f) = resolve(&old);
        let r = r.unwrap();
        assert_eq!((r.exe.as_str(), r.source), (cached, Source::Cached));
        assert_eq!(r.path, LOGIN_PATH);
        assert_eq!(probes.get(), 1);
        assert_eq!(*paths.borrow(), strings(&[LOGIN_PATH]));
        assert_eq!(
            f,
            SpotCache {
                found: cached.into(),
                path: LOGIN_PATH.into()
            }
        );
        // Next start with the filled-in cache: no probe.
        let next = Spot {
            path: f.path.clone(),
            ..old.clone()
        };
        let (r, _) = resolve(&next);
        assert_eq!(r.unwrap().path, LOGIN_PATH);
        assert_eq!(probes.get(), 1);
        // Pinned path without PATH: probed for the PATH only, pinned still wins.
        let pin = Spot {
            exe: pinned.into(),
            pinned: true,
            workdir: "~".into(),
            ..Spot::default()
        };
        let (r, f) = resolve(&pin);
        let r = r.unwrap();
        assert_eq!((r.exe.as_str(), r.source), (pinned, Source::Pinned));
        assert_eq!(r.path, LOGIN_PATH);
        assert_eq!(probes.get(), 2);
        assert_eq!(*seen.borrow(), strings(&[pinned]));
        assert_eq!(f.path, LOGIN_PATH);
        // Nothing cached at all: a single probe serves both crew and PATH.
        let (r, f) = resolve(&Spot {
            workdir: "~".into(),
            ..Spot::default()
        });
        let r = r.unwrap();
        assert_eq!((r.source, r.path.as_str()), (Source::Detected, LOGIN_PATH));
        assert_eq!(probes.get(), 3);
        assert_eq!(
            f,
            SpotCache {
                found: detected.into(),
                path: LOGIN_PATH.into()
            }
        );
    }

    #[test]
    fn wsl_probe_failure_still_starts_without_path() {
        let seen = std::cell::RefCell::new(Vec::new());
        let cached = "/home/u/.cargo/bin/crew";
        let spot = Spot {
            found: cached.into(),
            workdir: "~".into(),
            ..Spot::default()
        };
        for probed in [
            Err(Problem::new("查找超时", "x")),
            Ok(Probe {
                found: None,
                rejected: Vec::new(),
                path: None,
            }),
        ] {
            let (r, f) = resolve_crew(
                &ubuntu(),
                &spot,
                None,
                Os::Unix,
                |_| true,
                checker(&[cached], &seen),
                || probed,
            );
            let r = r.unwrap();
            assert_eq!((r.source, r.path.as_str()), (Source::Cached, ""));
            assert_eq!(
                f,
                SpotCache {
                    found: cached.into(),
                    path: String::new()
                }
            );
        }
    }

    #[test]
    fn legacy_config_path_becomes_fallback() {
        // config.json written by the D1 shell: exe was mandatory.
        let d1 = r#"{
  "last": { "kind": "wsl", "distro": "Ubuntu" },
  "native": { "exe": "C:\\dev\\crew-rs\\target\\release\\crew.exe", "workdir": "C:\\Users\\u" },
  "wsl": { "Ubuntu": { "exe": "/home/u/crew-rs/target/debug/crew", "workdir": "~" } }
}"#;
        let c: Config = serde_json::from_str(d1).unwrap();
        assert_eq!(c.last, Some(ubuntu()));
        let native = c.spot(&Location::Native);
        assert_eq!(native.exe, r"C:\dev\crew-rs\target\release\crew.exe");
        assert!(!native.pinned);
        assert_eq!(native.found, "");
        assert_eq!(native.workdir, r"C:\Users\u");
        let wsl = c.spot(&ubuntu());
        assert!(!wsl.pinned);
        assert_eq!(wsl.exe, "/home/u/crew-rs/target/debug/crew");
        // No login PATH yet, so the next start probes once for it.
        assert_eq!(wsl.path, "");
        // So an installed shell prefers its bundled crew over the old path.
        let seen = std::cell::RefCell::new(Vec::new());
        let bundled = r"C:\Programs\crew\crew.exe";
        let (r, _) = resolve_crew(
            &Location::Native,
            &native,
            Some(bundled),
            Os::Windows,
            |_| true,
            checker(&[bundled], &seen),
            no_probe,
        );
        assert_eq!(r.unwrap().source, Source::Bundled);
        // Saving it again writes the new fields; reading that back is lossless.
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
        assert_eq!(
            c.spot(&Location::Wsl {
                distro: "Debian".into()
            }),
            Spot::default()
        );
    }

    #[test]
    fn manual_input_pins_and_empty_unpins() {
        let mut spot = Spot {
            exe: "/old/crew".into(),
            found: "/home/u/.cargo/bin/crew".into(),
            ..Spot::default()
        };
        spot.apply_input("/new/crew", "/srv");
        assert_eq!(
            spot,
            Spot {
                exe: "/new/crew".into(),
                pinned: true,
                found: "/home/u/.cargo/bin/crew".into(),
                path: String::new(),
                workdir: "/srv".into(),
            }
        );
        spot.apply_input("", "~");
        assert_eq!(
            spot,
            Spot {
                exe: "/new/crew".into(),
                pinned: false,
                found: "/home/u/.cargo/bin/crew".into(),
                path: String::new(),
                workdir: "~".into(),
            }
        );
    }

    #[test]
    fn empty_workdir_uses_default() {
        assert_eq!(
            default_workdir(&Location::Native, r"C:\Users\u"),
            r"C:\Users\u"
        );
        assert_eq!(default_workdir(&ubuntu(), r"C:\Users\u"), "~");
        assert!(check_workdir(&ubuntu(), "~", Os::Windows).is_ok());
        let p = check_workdir(&Location::Native, "", Os::Windows).unwrap_err();
        assert!(p.open_advanced);
    }

    /// W1 (PLAN §4.12「WSL 保活」): one long-lived WSL client, and the marker
    /// stays in its argv so the distro can list and stop exactly these.
    #[test]
    fn keep_awake_launch_is_one_wsl_client_marked_in_its_argv() {
        let l = keep_awake_launch("Ubuntu");
        assert_eq!(l.program, WSL_EXE);
        assert_eq!(
            l.args,
            strings(&[
                "-d",
                "Ubuntu",
                "--exec",
                "sh",
                "-c",
                "while :; do sleep 3600; done",
                "crew-keep-awake",
            ])
        );
        assert_eq!(l.cwd, None);
        assert!(l.env.is_empty());
    }

    /// The status and kill scripts must match only a process whose argv ends
    /// with crew's marker: the `sh -c` running the script also contains the
    /// marker, and other clients the user has open must never be touched.
    #[test]
    fn keep_awake_scripts_match_only_a_trailing_marker() {
        // The scripts compare the whole argv, so a user's `grep
        // crew-keep-awake` or a `pgrep -f crew-keep-awake` is neither counted
        // as crew's client nor killed (judge D2).
        let dir = std::env::temp_dir().join(format!(
            "crew-desktop-ka-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let ps = dir.join("ps");
        std::fs::write(&ps, "#!/bin/sh\ncat \"$KA_PS_FIXTURE\"\n").expect("fake ps");

        let fixture = dir.join("ps.txt");
        // One real client, then processes whose argv merely ends with the
        // marker: a user's grep, a pgrep, a tail, and the script's own sh.
        std::fs::write(
            &fixture,
            [
                "  1111 sh -c while :; do sleep 3600; done crew-keep-awake",
                "  2222 grep crew-keep-awake",
                "  3333 pgrep -f crew-keep-awake",
                "  4444 tail -f /tmp/log crew-keep-awake",
                "  5555 sh -c ps -eo pid=,args= | while read -r p rest; do if [ \"$rest\" = \"sh -c while :; do sleep 3600; done crew-keep-awake\" ]; then echo crew-keep-awake",
                "  6666 /bin/bash -c exec -a crew-keep-awake crew-keep-awake",
            ]
            .join("\n"),
        )
        .expect("fixture");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&ps).expect("meta").permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&ps, perms).expect("chmod");
            let path = format!(
                "{}:{}",
                dir.display(),
                std::env::var("PATH").unwrap_or_default()
            );
            let run = |script: &str| {
                let out = std::process::Command::new("sh")
                    .arg("-c")
                    .arg(script)
                    .env("PATH", &path)
                    .env("KA_PS_FIXTURE", &fixture)
                    .output()
                    .expect("run script");
                String::from_utf8_lossy(&out.stdout).into_owned()
            };
            assert_eq!(
                run(&keep_awake_status_script()),
                "@crew-keep-awake pid 1111\n"
            );
            // `kill` is a shell builtin, so the fake is a function that
            // shadows it for this run.
            let killed = run(&format!(
                "kill() {{ echo \"@killed $1\"; }}\n{}",
                keep_awake_kill_script()
            ));
            assert_eq!(killed, "@killed 1111\n@crew-keep-awake stopped 1111\n");
        }
        let _ = std::fs::remove_dir_all(&dir);
        for script in [keep_awake_status_script(), keep_awake_kill_script()] {
            assert!(
                script.contains(&format!(r#"[ "$rest" = "{}" ]"#, keep_awake_argv())),
                "{script}"
            );
            assert!(script.contains("crew-keep-awake"), "{script}");
            assert!(!script.contains("pkill"), "{script}");
            assert!(!script.contains("*crew-keep-awake"), "{script}");
        }
        assert!(keep_awake_kill_script().contains(r#"kill "$p""#));
        assert!(keep_awake_status_script().contains(r#"echo "@crew-keep-awake pid $p""#));
    }

    #[test]
    fn parse_keep_awake_pids_reads_only_the_marked_lines() {
        let out = "Welcome to Ubuntu\n@crew-keep-awake pid 4321\n\n@crew-keep-awake pid 99\n@crew-keep-awake stopped 7\nnoise\n";
        assert_eq!(parse_keep_awake_pids(out), vec![4321, 99]);
        assert!(parse_keep_awake_pids("@crew-keep-awake pid x\n").is_empty());
        assert!(parse_keep_awake_pids("").is_empty());
    }

    /// W3: a cold distro may take up to a minute to come up, and that budget
    /// must not be taken out of the address deadline.
    #[test]
    fn prewarm_has_its_own_budget_before_the_address_deadline() {
        let l = prewarm_launch("Ubuntu");
        assert_eq!(l.program, WSL_EXE);
        assert_eq!(l.args, strings(&["-d", "Ubuntu", "--exec", "true"]));
        assert_eq!(PREWARM_TIMEOUT_SECS, 60);
        const { assert!(PREWARM_TIMEOUT_SECS > HELLO_TIMEOUT_SECS) };
    }

    /// W2: only a probe that found a different, non-empty PATH replaces the
    /// cached one; the background refresh does nothing otherwise.
    #[test]
    fn login_path_changed_only_for_a_new_non_empty_path() {
        assert!(login_path_changed(
            "/usr/bin",
            Some("/usr/bin:/home/u/.bun/bin")
        ));
        assert!(!login_path_changed("/usr/bin", Some("/usr/bin")));
        assert!(!login_path_changed("/usr/bin", Some("")));
        assert!(!login_path_changed("/usr/bin", None));
    }

    /// W8: WSL does not inherit the host's variables, so a session the shell
    /// itself runs in travels as an `/usr/bin/env` argument.
    #[test]
    fn wsl_serve_carries_the_session_through_env() {
        let session = vec![("HC_SESSION".to_string(), "crew-x".to_string())];
        let l = serve_launch(&ubuntu(), "/home/u/crew", "/srv/p", LOGIN_PATH, &session);
        assert!(l.env.is_empty(), "WSL takes it in the argv");
        assert_eq!(
            l.args,
            strings(&[
                "-d",
                "Ubuntu",
                "--cd",
                "/srv/p",
                "--exec",
                "/usr/bin/env",
                "PATH=/home/u/.local/bin:/usr/local/bin:/usr/bin:/bin",
                "HC_SESSION=crew-x",
                "/home/u/crew",
                "serve",
                "--stdio",
            ])
        );
    }

    #[test]
    fn native_serve_gets_the_session_as_an_environment_variable() {
        let session = vec![("HC_SESSION".to_string(), "crew-x".to_string())];
        let l = serve_launch(&Location::Native, "/opt/crew", "/srv/p", "", &session);
        assert_eq!(l.program, "/opt/crew");
        assert_eq!(l.env, session);
        assert_eq!(l.args, strings(&["serve", "--stdio"]));
    }

    /// `serve --help` does not need the session, so the probe argv stays the
    /// same as before W8.
    #[test]
    fn help_and_probe_argv_carry_no_session() {
        let h = help_launch(&ubuntu(), "/home/u/crew", "/srv/p", LOGIN_PATH);
        assert!(!h.args.iter().any(|a| a.starts_with("HC_SESSION=")));
        let p = wsl_probe_launch("Ubuntu");
        assert!(!p.args.iter().any(|a| a.starts_with("HC_SESSION=")));
    }

    #[test]
    fn usable_session_rejects_what_would_break_the_environment() {
        assert_eq!(usable_session("crew-x"), Some("crew-x".to_string()));
        assert_eq!(usable_session(""), None);
        assert_eq!(usable_session("a=b"), None);
        assert_eq!(usable_session("a\nb"), None);
        assert_eq!(usable_session(&"x".repeat(129)), None);
        assert_eq!(usable_session(&"x".repeat(128)), Some("x".repeat(128)));
    }
}
