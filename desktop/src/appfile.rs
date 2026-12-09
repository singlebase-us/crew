//! `app.toml`, the app's own settings on the computer it runs on (DESIGN 35,
//! ADR 0006, PLAN §4.36), and `cache.json` next to it.
//!
//! The shell parses the file and hands it to the crew page as plain JSON
//! ([`to_json`]); the page alone knows what its keys mean. Writes are per
//! key ([`Op`]) on the text just read from disk ([`apply`]), so comments,
//! key order and keys this version does not know survive, and a hand edit of
//! another key is never overwritten. The shell itself only reads its own
//! `[location]` ([`location_from`]) and the first-frame hints `ui.theme` /
//! `ui.lang` ([`ui_hints`]). Nothing here touches Tauri.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value as Json};
use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value};

use crate::launch::{Cache, Config, Location, Problem, Spot};
use crate::tray;

pub const FILE_NAME: &str = "app.toml";
pub const CACHE_NAME: &str = "cache.json";
/// A bigger file is not read: it is not a settings file someone wrote.
pub const MAX_BYTES: u64 = 256 * 1024;
/// The first line of a file the shell creates.
pub const HEADER: &str =
    "# crew app settings for this computer. Comments and unknown keys are kept.\n";
/// The shell's own table; the page may not write it.
const LOCATION: &str = "location";
const MAX_OPS: usize = 64;
const MAX_DEPTH: usize = 4;
const MAX_KEY_CHARS: usize = 64;
const MAX_STRING_BYTES: usize = 4096;
const MAX_ARRAY: usize = 256;

/// Why the file could not be used: a syntax error (with its line and
/// column, counted from 1, columns in characters) or a read error (no
/// position).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileError {
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub message: String,
}

impl FileError {
    fn unreadable(message: String) -> FileError {
        FileError {
            line: None,
            column: None,
            message,
        }
    }
}

pub fn parse(text: &str) -> Result<DocumentMut, FileError> {
    text.parse::<DocumentMut>().map_err(|e| {
        let (line, column) = e.span().map(|s| line_column(text, s.start)).unzip();
        FileError {
            line,
            column,
            message: e.message().trim().to_string(),
        }
    })
}

fn line_column(text: &str, offset: usize) -> (usize, usize) {
    let before: String = text
        .char_indices()
        .take_while(|(at, _)| *at < offset)
        .map(|(_, c)| c)
        .collect();
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, column)
}

/// The whole document as JSON (PLAN §4.36.3): tables and inline tables →
/// objects, arrays and arrays of tables → arrays, a date-time → its text,
/// `nan` / `inf` → `null`.
pub fn to_json(doc: &DocumentMut) -> Json {
    table_json(doc.as_table())
}

fn table_json(table: &dyn TableLike) -> Json {
    let mut map = Map::new();
    for (key, item) in table.iter() {
        if let Some(v) = item_json(item) {
            map.insert(key.to_string(), v);
        }
    }
    Json::Object(map)
}

fn item_json(item: &Item) -> Option<Json> {
    match item {
        Item::None => None,
        Item::Value(v) => Some(value_json(v)),
        Item::Table(t) => Some(table_json(t)),
        Item::ArrayOfTables(a) => Some(Json::Array(a.iter().map(|t| table_json(t)).collect())),
    }
}

fn value_json(value: &Value) -> Json {
    match value {
        Value::String(s) => Json::String(s.value().clone()),
        Value::Integer(i) => Json::from(*i.value()),
        Value::Float(f) => {
            serde_json::Number::from_f64(*f.value()).map_or(Json::Null, Json::Number)
        }
        Value::Boolean(b) => Json::Bool(*b.value()),
        Value::Datetime(d) => Json::String(d.display_repr().into_owned()),
        Value::Array(a) => Json::Array(a.iter().map(value_json).collect()),
        Value::InlineTable(t) => table_json(t),
    }
}

/// One change `set_app_config` asks for: set a key to a value, or remove it.
/// `path` names the key table by table (`["ui", "lang"]`); missing tables
/// are created.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Set { path: Vec<String>, value: Json },
    Remove { path: Vec<String> },
}

/// Who writes: the crew page may not touch `[location]`, the shell may.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writer {
    Page,
    Shell,
}

fn refused(reason: impl std::fmt::Display) -> Problem {
    refused_for(Writer::Page, reason)
}

/// A refused batch. The page only gets here through a bug; the shell when
/// the user's `[location]` has a shape it cannot write into.
fn refused_for(writer: Writer, reason: impl std::fmt::Display) -> Problem {
    match writer {
        Writer::Page => Problem::new(
            format!("set_app_config: {reason}; nothing was written"),
            "this is a bug in the crew page; app.toml is unchanged",
        ),
        Writer::Shell => Problem::new(
            format!("cannot save the run location in app.toml: {reason}; nothing was written"),
            "fix the [location] table in app.toml or delete it, then start again",
        ),
    }
}

/// Reads `set_app_config`'s `ops`: `[{op: "set", path, value} | {op:
/// "remove", path}]`, nothing else.
pub fn ops_from_json(raw: &Json) -> Result<Vec<Op>, Problem> {
    let list = raw
        .as_array()
        .ok_or_else(|| refused("ops must be an array"))?;
    list.iter()
        .enumerate()
        .map(|(i, entry)| {
            let bad = |what: &str| refused(format!("operation {i}: {what}"));
            let obj = entry.as_object().ok_or_else(|| bad("not an object"))?;
            let path = obj
                .get("path")
                .and_then(Json::as_array)
                .and_then(|p| {
                    p.iter()
                        .map(|s| s.as_str().map(str::to_string))
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| bad("path must be an array of strings"))?;
            let fields = obj.len();
            match obj.get("op").and_then(Json::as_str) {
                Some("set") if fields == 3 => {
                    let value = obj.get("value").cloned().ok_or_else(|| bad("no value"))?;
                    Ok(Op::Set { path, value })
                }
                Some("remove") if fields == 2 => Ok(Op::Remove { path }),
                Some("set" | "remove") => Err(bad("unexpected fields")),
                _ => Err(bad("op must be set or remove")),
            }
        })
        .collect()
}

/// The structural rules of PLAN §4.36.5; a single bad operation refuses
/// the whole batch.
pub fn check(ops: &[Op], writer: Writer) -> Result<(), Problem> {
    if writer == Writer::Page && !(1..=MAX_OPS).contains(&ops.len()) {
        return Err(refused(format!(
            "expected 1 to {MAX_OPS} operations, got {}",
            ops.len()
        )));
    }
    for (i, op) in ops.iter().enumerate() {
        let bad = |what: String| refused_for(writer, format!("operation {i}: {what}"));
        let (Op::Set { path, .. } | Op::Remove { path }) = op;
        if !(1..=MAX_DEPTH).contains(&path.len()) {
            return Err(bad(format!("the path must have 1 to {MAX_DEPTH} keys")));
        }
        // The length limit is for the page; the shell's keys are distro
        // names it has already checked, and they may be longer.
        let max = match writer {
            Writer::Page => MAX_KEY_CHARS,
            Writer::Shell => usize::MAX,
        };
        for key in path {
            let chars = key.chars().count();
            if !(1..=max).contains(&chars) || key.chars().any(char::is_control) {
                return Err(bad(format!(
                    "key {key:?} must be 1 to {MAX_KEY_CHARS} characters without control characters"
                )));
            }
        }
        if writer == Writer::Page && path[0] == LOCATION {
            return Err(bad(
                "[location] belongs to the shell; pick the run location in the chooser".into(),
            ));
        }
        if let Op::Set { value, .. } = op {
            check_value(value, true).map_err(bad)?;
        }
    }
    Ok(())
}

fn check_value(value: &Json, top: bool) -> Result<(), String> {
    match value {
        Json::Null | Json::Object(_) => Err("a value cannot be null or an object".into()),
        Json::String(s) if s.len() > MAX_STRING_BYTES => {
            Err(format!("a string may not exceed {MAX_STRING_BYTES} bytes"))
        }
        Json::Array(_) if !top => {
            Err("an array may only hold strings, numbers and booleans".into())
        }
        Json::Array(items) if items.len() > MAX_ARRAY => {
            Err(format!("an array may not exceed {MAX_ARRAY} items"))
        }
        Json::Array(items) => items.iter().try_for_each(|v| check_value(v, false)),
        Json::String(_) | Json::Bool(_) | Json::Number(_) => Ok(()),
    }
}

/// JSON → TOML (PLAN §4.36.3): a number serde_json holds as `i64` becomes
/// an integer, every other number a float. Only for checked values.
fn to_toml(value: &Json) -> Value {
    match value {
        Json::Bool(b) => Value::from(*b),
        Json::Number(n) => match n.as_i64() {
            Some(i) => Value::from(i),
            None => Value::from(n.as_f64().unwrap_or(0.0)),
        },
        Json::String(s) => Value::from(s.as_str()),
        Json::Array(items) => Value::Array(items.iter().map(to_toml).collect::<Array>()),
        Json::Null | Json::Object(_) => Value::from(""),
    }
}

fn syntax_problem(e: &FileError) -> Problem {
    let message = match (e.line, e.column) {
        (Some(line), Some(column)) => format!(
            "app.toml has a syntax error at line {line}, column {column}; nothing was written"
        ),
        _ => format!("cannot read app.toml: {}; nothing was written", e.message),
    };
    Problem::new(
        message,
        "fix the file or delete it, then change the setting again",
    )
}

/// Applies `ops` to `text` (`None`: the file does not exist). `Ok(None)`
/// when the result is the same text, so the caller writes nothing; a new
/// file starts with [`HEADER`]. Refused, with nothing changed, when an
/// operation breaks [`check`], the text does not parse, or a table on the
/// path is a plain value.
pub fn apply(text: Option<&str>, ops: &[Op], writer: Writer) -> Result<Option<String>, Problem> {
    check(ops, writer)?;
    let mut doc = match text {
        Some(t) => parse(t).map_err(|e| syntax_problem(&e))?,
        None => DocumentMut::new(),
    };
    for (i, op) in ops.iter().enumerate() {
        let done = match op {
            Op::Set { path, value } => set(doc.as_table_mut(), path, value),
            Op::Remove { path } => remove(doc.as_table_mut(), path),
        };
        done.map_err(|what| refused_for(writer, format!("operation {i}: {what}")))?;
    }
    let mut out = doc.to_string();
    if text.is_some_and(uses_crlf) {
        out = to_crlf(&out);
    }
    Ok(match text {
        Some(t) if out == t => None,
        Some(_) => Some(out),
        None if out.is_empty() => None,
        None => Some(format!("{HEADER}\n{out}")),
    })
}

/// Whether the file's lines end in CRLF (Notepad on Windows), judged by
/// its first line break. toml_edit writes LF only.
fn uses_crlf(text: &str) -> bool {
    text.find('\n').is_some_and(|at| text[..at].ends_with('\r'))
}

/// Turns every LF that is not already part of a CRLF into CRLF, so a write
/// changes only the lines it touched.
fn to_crlf(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 16);
    let mut prev = '\0';
    for c in text.chars() {
        if c == '\n' && prev != '\r' {
            out.push('\r');
        }
        out.push(c);
        prev = c;
    }
    out
}

fn dotted(path: &[String]) -> String {
    path.join(".")
}

fn set(root: &mut Table, path: &[String], value: &Json) -> Result<(), String> {
    let Some((leaf, parents)) = path.split_last() else {
        return Err("empty path".into());
    };
    let mut table: &mut dyn TableLike = root;
    for (depth, key) in parents.iter().enumerate() {
        if table.get(key).is_none_or(Item::is_none) {
            let mut fresh = Table::new();
            // Only `[a.b]` is written for a new `a.b`, not an empty `[a]`.
            fresh.set_implicit(true);
            table.insert(key, Item::Table(fresh));
        }
        let here = &path[..=depth];
        table = table
            .get_mut(key)
            .and_then(Item::as_table_like_mut)
            .ok_or_else(|| format!("{} is not a table", dotted(here)))?;
    }
    match table.get_mut(leaf) {
        Some(Item::Value(old)) if !old.is_inline_table() => {
            // JSON from the page cannot tell 1 from 1.0, so a number for a
            // float key stays a float and compares as one.
            let new = match (&*old, value) {
                (Value::Float(f), Json::Number(n)) => match n.as_f64() {
                    Some(x) if x == *f.value() => return Ok(()),
                    Some(x) => Value::from(x),
                    None => to_toml(value),
                },
                _ if value_json(old) == *value => return Ok(()),
                _ => to_toml(value),
            };
            // Keeps what surrounds the old value, a trailing comment included.
            let decor = old.decor().clone();
            let mut new = new;
            *new.decor_mut() = decor;
            *old = new;
            Ok(())
        }
        Some(Item::None) | None => {
            table.insert(leaf, Item::Value(to_toml(value)));
            Ok(())
        }
        Some(_) => Err(format!(
            "{} is a table; only single values can be set",
            dotted(path)
        )),
    }
}

fn remove(root: &mut Table, path: &[String]) -> Result<(), String> {
    let Some((leaf, parents)) = path.split_last() else {
        return Err("empty path".into());
    };
    let mut table: &mut dyn TableLike = root;
    for key in parents {
        // A key under something that is not a table cannot exist.
        match table.get_mut(key).and_then(Item::as_table_like_mut) {
            Some(t) => table = t,
            None => return Ok(()),
        }
    }
    match table.get(leaf) {
        Some(Item::Value(v)) if !v.is_inline_table() => {
            table.remove(leaf);
            Ok(())
        }
        Some(Item::None) | None => Ok(()),
        Some(_) => Err(format!(
            "{} is a table; only single values can be removed",
            dotted(path)
        )),
    }
}

/// The shell's `[location]` (PLAN §4.36.2) read from the document's JSON. A
/// bad field falls back to its default; the second value names each one
/// (key and reason, never the value) for stderr.
pub fn location_from(doc: &Json) -> (Config, Vec<String>) {
    let mut config = Config::default();
    let mut bad = Vec::new();
    let Some(loc) = doc.get(LOCATION) else {
        return (config, bad);
    };
    let Some(loc) = loc.as_object() else {
        bad.push(format!("{LOCATION}: expected a table"));
        return (config, bad);
    };
    if let Some(last) = loc.get("last") {
        match last.as_str().and_then(Location::from_key) {
            Some(l) => config.last = Some(l),
            None => bad.push(format!(
                "{LOCATION}.last: expected \"native\" or \"wsl:<distribution>\""
            )),
        }
    }
    if let Some(native) = loc.get("native") {
        config.native = spot_from(native, &format!("{LOCATION}.native"), &mut bad);
    }
    match loc.get("wsl") {
        None => {}
        Some(Json::Object(distros)) => {
            for (distro, spot) in distros {
                let key = format!("{LOCATION}.wsl.{distro}");
                if Location::from_key(&format!("wsl:{distro}")).is_none() {
                    bad.push(format!(
                        "{key}: a distribution name has only letters, digits, '.', '_' and '-'"
                    ));
                    continue;
                }
                config
                    .wsl
                    .insert(distro.clone(), spot_from(spot, &key, &mut bad));
            }
        }
        Some(_) => bad.push(format!("{LOCATION}.wsl: expected a table")),
    }
    (config, bad)
}

fn spot_from(raw: &Json, key: &str, bad: &mut Vec<String>) -> Spot {
    let mut spot = Spot::default();
    let Some(table) = raw.as_object() else {
        bad.push(format!("{key}: expected a table"));
        return spot;
    };
    for (field, target) in [("crew", &mut spot.exe), ("workdir", &mut spot.workdir)] {
        match table.get(field) {
            None => {}
            Some(Json::String(s)) => *target = s.clone(),
            Some(_) => bad.push(format!("{key}.{field}: expected a string")),
        }
    }
    match table.get("pinned") {
        None => {}
        Some(Json::Bool(b)) => spot.pinned = *b,
        Some(_) => bad.push(format!("{key}.pinned: expected true or false")),
    }
    spot
}

fn spot_path(loc: &Location, field: &str) -> Vec<String> {
    let mut path = vec![LOCATION.to_string()];
    match loc {
        Location::Native => path.push("native".into()),
        Location::Wsl { distro } => {
            path.push("wsl".into());
            path.push(distro.clone());
        }
    }
    path.push(field.to_string());
    path
}

fn spot_ops(loc: &Location, spot: &Spot, skip_defaults: bool) -> Vec<Op> {
    let fields = [
        ("crew", Json::from(spot.exe.as_str()), spot.exe.is_empty()),
        ("pinned", Json::from(spot.pinned), !spot.pinned),
        (
            "workdir",
            Json::from(spot.workdir.as_str()),
            spot.workdir.is_empty(),
        ),
    ];
    fields
        .into_iter()
        .filter(|(_, _, default)| !(skip_defaults && *default))
        .map(|(field, value, default)| {
            let path = spot_path(loc, field);
            if default {
                Op::Remove { path }
            } else {
                Op::Set { path, value }
            }
        })
        .collect()
}

fn last_op(loc: &Location) -> Op {
    Op::Set {
        path: vec![LOCATION.into(), "last".into()],
        value: Json::from(loc.key()),
    }
}

/// Every location of `config` as operations, default fields left out (the
/// migration from `config.json`). `found` and `path` belong in the cache.
pub fn location_ops(config: &Config) -> Vec<Op> {
    let mut ops: Vec<Op> = config.last.iter().map(last_op).collect();
    ops.extend(spot_ops(&Location::Native, &config.native, true));
    for (distro, spot) in &config.wsl {
        let loc = Location::Wsl {
            distro: distro.clone(),
        };
        ops.extend(spot_ops(&loc, spot, true));
    }
    ops
}

/// A start remembered `spot` for `loc`: it becomes `last`, and a field set
/// back to its default is removed from the file.
pub fn remember_ops(loc: &Location, spot: &Spot) -> Vec<Op> {
    let mut ops = vec![last_op(loc)];
    ops.extend(spot_ops(loc, spot, false));
    ops
}

/// What the shell takes from `[ui]` for the first frame and the chooser:
/// a fixed theme (`dark` / `light`; `system` and anything else is none) and
/// a well-formed language tag.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UiHints {
    pub theme: Option<String>,
    pub lang: Option<String>,
}

pub fn ui_hints(doc: &Json) -> UiHints {
    let ui = doc.get("ui");
    let field = |name: &str| ui.and_then(|u| u.get(name)).and_then(Json::as_str);
    UiHints {
        theme: field("theme")
            .filter(|t| matches!(*t, "dark" | "light"))
            .map(str::to_string),
        lang: field("lang")
            .filter(|l| tray::is_lang(l))
            .map(str::to_string),
    }
}

/// `get_state`'s `(ui_lang, ui_theme)` and the first frame's theme:
/// `app.toml` first, then what the page last showed (`cache.json`).
pub fn first_frame(hints: &UiHints, cache: &Cache) -> (Option<String>, Option<String>) {
    let lang = hints
        .lang
        .clone()
        .or_else(|| cache.ui_lang_seen.clone().filter(|l| tray::is_lang(l)));
    let theme = hints.theme.clone().or_else(|| {
        cache
            .ui_theme_seen
            .clone()
            .filter(|t| matches!(t.as_str(), "dark" | "light"))
    });
    (lang, theme)
}

/// What is on disk, as the shell last saw it; two equal snapshots mean
/// nothing changed (AT2 compares them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Snapshot {
    Missing,
    Text(String),
    /// Unusable: too large, not UTF-8 or unreadable. `mark` is what tells
    /// it apart next time (the bytes, or length and modification time).
    Bad {
        mark: Vec<u8>,
        error: FileError,
    },
}

pub fn snapshot(path: &Path) -> Snapshot {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Snapshot::Missing,
        Err(e) => return unreadable(e.to_string()),
    };
    if meta.len() > MAX_BYTES {
        let mark = format!("{} {:?}", meta.len(), meta.modified().ok());
        return Snapshot::Bad {
            mark: mark.into_bytes(),
            error: FileError::unreadable(format!(
                "the file is larger than {} KiB",
                MAX_BYTES / 1024
            )),
        };
    }
    match std::fs::read(path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => Snapshot::Text(text),
            Err(e) => Snapshot::Bad {
                mark: e.into_bytes(),
                error: FileError::unreadable("the file is not UTF-8 text".into()),
            },
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Snapshot::Missing,
        Err(e) => unreadable(e.to_string()),
    }
}

fn unreadable(message: String) -> Snapshot {
    Snapshot::Bad {
        mark: message.clone().into_bytes(),
        error: FileError::unreadable(message),
    }
}

/// `get_app_config`'s reply (PLAN §4.36.5).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct View {
    pub path: String,
    pub revision: u64,
    pub exists: bool,
    /// `{}` when the file does not exist, `null` when it cannot be used.
    pub doc: Option<Json>,
    pub error: Option<FileError>,
}

/// `app.toml` as the shell holds it: the last snapshot, its revision and the
/// last document that parsed. Callers keep it behind one lock, so reading,
/// changing and writing the file never interleave within the shell.
#[derive(Debug)]
pub struct AppFile {
    path: PathBuf,
    seen: Snapshot,
    revision: u64,
    view: View,
    good: Json,
    /// How many times a read found bytes the shell had not seen (a hand
    /// edit), whoever read: the watcher, or a write re-reading first. The
    /// shell's own writes do not count.
    outside: u64,
}

impl AppFile {
    /// Reads the file; revision 1.
    pub fn load(path: PathBuf) -> AppFile {
        let mut file = AppFile {
            view: View {
                path: path.display().to_string(),
                revision: 0,
                exists: false,
                doc: None,
                error: None,
            },
            path,
            seen: Snapshot::Missing,
            revision: 0,
            good: Json::Object(Map::new()),
            outside: 0,
        };
        let now = snapshot(&file.path);
        file.take(now);
        file
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn view(&self) -> View {
        self.view.clone()
    }

    /// The last document that parsed (`{}` while there is none): a syntax
    /// error made while the app runs keeps the shell on the previous one.
    pub fn good_doc(&self) -> &Json {
        &self.good
    }

    fn take(&mut self, now: Snapshot) {
        self.revision += 1;
        let (exists, doc, error) = match &now {
            Snapshot::Missing => (false, Some(Json::Object(Map::new())), None),
            Snapshot::Text(text) => match parse(text) {
                Ok(d) => (true, Some(to_json(&d)), None),
                Err(e) => (true, None, Some(e)),
            },
            Snapshot::Bad { error, .. } => (true, None, Some(error.clone())),
        };
        if let Some(d) = &doc {
            self.good = d.clone();
        }
        self.view = View {
            path: self.path.display().to_string(),
            revision: self.revision,
            exists,
            doc,
            error,
        };
        self.seen = now;
    }

    /// Reads the file again; `true` (and a new revision) when it changed.
    pub fn refresh(&mut self) -> bool {
        let now = snapshot(&self.path);
        if now == self.seen {
            return false;
        }
        self.outside += 1;
        self.take(now);
        true
    }

    /// The count of changes made outside the shell seen so far ([`refresh`]).
    /// A write right after a hand edit takes the edit in, so the watcher
    /// compares this count rather than trusting its own `refresh` alone.
    ///
    /// [`refresh`]: AppFile::refresh
    pub fn outside_changes(&self) -> u64 {
        self.outside
    }

    /// Applies `ops` to what is on disk now, not to a copy read earlier, and
    /// writes the result atomically. Unchanged text is not written and keeps
    /// the revision.
    pub fn write(&mut self, ops: &[Op], writer: Writer) -> Result<View, Problem> {
        check(ops, writer)?;
        self.refresh();
        let out = match &self.seen {
            Snapshot::Missing => apply(None, ops, writer)?,
            Snapshot::Text(text) => apply(Some(text), ops, writer)?,
            Snapshot::Bad { error, .. } => return Err(syntax_problem(error)),
        };
        if let Some(out) = out {
            write_atomic(&self.path, out.as_bytes()).map_err(|e| {
                Problem::new(
                    format!("cannot write {}: {e}; the file is unchanged", self.path.display()),
                    "close any program that holds the file open, or check the permissions on its folder, then change the setting again",
                )
            })?;
            self.take(Snapshot::Text(out));
        }
        Ok(self.view())
    }
}

/// Same-directory temp file → fsync → rename → (unix) fsync the directory,
/// so a crash leaves the old file or the new one, never half of one.
///
/// A symlink (dotfiles managed with stow and the like) stays a link: the
/// file it points to is replaced. On unix the new file keeps the old one's
/// permissions (Commander 2026-12-08, AT1 review P2-4). An `Err` means the
/// file is unchanged; a folder that cannot be flushed after the rename is
/// only reported on stderr, since the new text is already in place.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let target = real_target(path)?;
    let dir = target
        .parent()
        .ok_or_else(|| std::io::Error::other("the path has no parent directory"))?;
    let name = target
        .file_name()
        .ok_or_else(|| std::io::Error::other("the path has no file name"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        ".{}.tmp-{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        #[cfg(unix)]
        if let Ok(old) = std::fs::metadata(&target) {
            std::fs::set_permissions(&tmp, old.permissions())?;
        }
        std::fs::rename(&tmp, &target)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written?;
    #[cfg(unix)]
    if let Err(e) = std::fs::File::open(dir).and_then(|d| d.sync_all()) {
        eprintln!(
            "crew-desktop: wrote {}, but could not flush its folder to disk: {e}\nhint: the change is in place; only a power loss right now could bring back the previous version",
            target.display()
        );
    }
    Ok(())
}

/// `path` itself, or the file a symlink at `path` points to (also when
/// that file does not exist yet).
pub fn real_target(path: &Path) -> std::io::Result<PathBuf> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => match std::fs::canonicalize(path) {
            Ok(real) => Ok(real),
            Err(_) => {
                let link = std::fs::read_link(path)?;
                Ok(match path.parent() {
                    Some(dir) => dir.join(link),
                    None => link,
                })
            }
        },
        _ => Ok(path.to_path_buf()),
    }
}

/// `cache.json`; missing or unreadable is an empty cache (the message says
/// why, for stderr), since everything in it can be found again.
pub fn load_cache(path: &Path) -> (Cache, Option<String>) {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(c) => (c, None),
            Err(e) => (
                Cache::default(),
                Some(format!("cannot parse {}: {e}", path.display())),
            ),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Cache::default(), None),
        Err(e) => (
            Cache::default(),
            Some(format!("cannot read {}: {e}", path.display())),
        ),
    }
}

pub fn save_cache(path: &Path, cache: &Cache) -> Result<(), Problem> {
    let fail = |e: &dyn std::fmt::Display| {
        Problem::new(
            format!("cannot write {}: {e}", path.display()),
            "check that the app's config folder is writable; the next start probes again",
        )
    };
    let text = serde_json::to_string_pretty(cache).map_err(|e| fail(&e))?;
    write_atomic(path, text.as_bytes()).map_err(|e| fail(&e))
}

/// A folder under the system temp folder, removed on drop (the shell's
/// tests do not pull in `tempfile`).
#[cfg(test)]
pub(crate) struct Scratch(pub PathBuf);

#[cfg(test)]
impl Scratch {
    pub fn new(name: &str) -> Scratch {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "crew-desktop-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

#[cfg(test)]
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use crate::launch::SpotCache;

    // Page keys appear in these tests only as dotted paths or TOML text: the
    // shell's source never names one as a quoted string (PLAN §4.36.3 check).
    fn path(dotted: &str) -> Vec<String> {
        dotted.split('.').map(str::to_string).collect()
    }

    fn set_op(dotted: &str, value: Json) -> Op {
        Op::Set {
            path: path(dotted),
            value,
        }
    }

    fn page(text: &str, ops: &[Op]) -> Result<Option<String>, Problem> {
        apply(Some(text), ops, Writer::Page)
    }

    fn json_of(text: &str) -> Json {
        to_json(&parse(text).unwrap())
    }

    #[test]
    fn toml_turns_into_plain_json() {
        let text = r#"title = "x"
when = 1979-05-27T07:32:00Z
day = 1979-05-27
odd = nan
far = -inf
list = [1, "two", true, 2.5]

[ui]
lang = "en"
point = { x = 1, y = 2.5, deep = { ok = false } }

[ui.sub]
n = -3

[[tabs]]
name = "a"

[[tabs]]
name = "b"
"#;
        assert_eq!(
            json_of(text),
            json!({
                "title": "x",
                "when": "1979-05-27T07:32:00Z",
                "day": "1979-05-27",
                "odd": null,
                "far": null,
                "list": [1, "two", true, 2.5],
                "ui": {
                    "lang": "en",
                    "point": {"x": 1, "y": 2.5, "deep": {"ok": false}},
                    "sub": {"n": -3},
                },
                "tabs": [{"name": "a"}, {"name": "b"}],
            })
        );
        // Integers stay integers in JSON, floats stay floats.
        let v = json_of("i = 14\nf = 1.0\n");
        assert!(v["i"].is_i64());
        assert!(v["f"].is_f64());
    }

    #[test]
    fn a_parse_error_names_line_and_column() {
        // The second `=` is line 3, column 7 counted in characters: 「名字」
        // is two characters but six bytes (column 11 in bytes).
        let text = "a = 1\n\n\"名字\" == 2\n";
        let e = parse(text).unwrap_err();
        assert_eq!((e.line, e.column), (Some(3), Some(7)), "{e:?}");
        assert!(!e.message.is_empty());
        assert!(!e.message.contains('\n'), "no snippet: {e:?}");
    }

    #[test]
    fn set_keeps_comments_and_unknown_keys() {
        let text = r#"# my settings

[ui]
# the language I like
lang = "en" # keep me
theme = "dark"

[future]
x = 1 # from a newer version

[odd.table]
y = [1, 2]
"#;
        let out = page(text, &[set_op("ui.lang", json!("zh-CN"))])
            .unwrap()
            .unwrap();
        assert_eq!(
            out,
            r#"# my settings

[ui]
# the language I like
lang = "zh-CN" # keep me
theme = "dark"

[future]
x = 1 # from a newer version

[odd.table]
y = [1, 2]
"#
        );
        // A new key goes to the end of its table.
        let out = page(&out, &[set_op("ui.font", json!("Inter"))])
            .unwrap()
            .unwrap();
        assert!(
            out.contains("theme = \"dark\"\nfont = \"Inter\"\n\n[future]"),
            "{out}"
        );
    }

    #[test]
    fn set_creates_missing_tables_and_quotes_odd_keys() {
        let workdir = Op::Set {
            path: vec![
                "location".into(),
                "wsl".into(),
                "Ubuntu-24.04".into(),
                "workdir".into(),
            ],
            value: json!("~/work"),
        };
        let out = apply(None, &[workdir], Writer::Shell).unwrap().unwrap();
        let out = apply(
            Some(&out),
            &[set_op("terminal.theme.fixed", json!("dracula"))],
            Writer::Page,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            out,
            format!(
                "{HEADER}\n[location.wsl.\"Ubuntu-24.04\"]\nworkdir = \"~/work\"\n\n[terminal.theme]\nfixed = \"dracula\"\n"
            )
        );
        assert_eq!(
            json_of(&out)["location"]["wsl"]["Ubuntu-24.04"]["workdir"],
            "~/work"
        );
    }

    #[test]
    fn remove_drops_only_that_key() {
        let text = "# top\n[ui]\nlang = \"en\" # mine\ntheme = \"light\"\n\n[future]\nx = 1\n";
        let out = page(
            text,
            &[Op::Remove {
                path: path("ui.lang"),
            }],
        )
        .unwrap()
        .unwrap();
        assert_eq!(out, "# top\n[ui]\ntheme = \"light\"\n\n[future]\nx = 1\n");
        // A key that is not there, or under a value that is not a table.
        for gone in ["ui.nothing", "nowhere.at.all", "future.x.deeper"] {
            let op = Op::Remove { path: path(gone) };
            assert_eq!(page(&out, &[op]).unwrap(), None, "{gone}");
        }
    }

    /// PLAN §4.39.4: `[keys]` is written as `<command> = "key"` or a string
    /// array (`[]` unbinds). The shell needs no change for it; this pins that.
    #[test]
    fn a_string_array_round_trips_and_an_equal_array_writes_nothing() {
        let ops = [
            set_op("keys.close_tab", json!(["mod+shift+w", "mod+alt+w"])),
            set_op("keys.focus_pane_8", json!([])),
            set_op("keys.help", json!("f1")),
        ];
        let out = apply(None, &ops, Writer::Page).unwrap().unwrap();
        assert_eq!(
            out,
            format!(
                "{HEADER}\n[keys]\nclose_tab = [\"mod+shift+w\", \"mod+alt+w\"]\nfocus_pane_8 = []\nhelp = \"f1\"\n"
            )
        );
        let back = json_of(&out);
        assert_eq!(
            back["keys"]["close_tab"],
            json!(["mod+shift+w", "mod+alt+w"])
        );
        assert_eq!(back["keys"]["focus_pane_8"], json!([]));
        assert_eq!(back["keys"]["help"], json!("f1"));
        // Writing the same values again changes no byte.
        assert_eq!(page(&out, &ops).unwrap(), None);
        // A hand-written file: a single-quoted backslash and a comment survive a
        // write to another command, and the array keeps its spacing.
        let text = "[keys]\nsplit_right = 'mod+\\' # mine\nclose_tab = [ \"mod+alt+w\" ]\n";
        assert_eq!(json_of(text)["keys"]["split_right"], json!("mod+\\"));
        let out = page(text, &[set_op("keys.help", json!(["f1", "f2"]))])
            .unwrap()
            .unwrap();
        assert_eq!(
            out,
            "[keys]\nsplit_right = 'mod+\\' # mine\nclose_tab = [ \"mod+alt+w\" ]\nhelp = [\"f1\", \"f2\"]\n"
        );
        let same = [
            set_op("keys.split_right", json!("mod+\\")),
            set_op("keys.close_tab", json!(["mod+alt+w"])),
        ];
        assert_eq!(page(text, &same).unwrap(), None);
    }

    #[test]
    fn integers_stay_integers_and_floats_stay_floats() {
        let out = apply(
            None,
            &[
                set_op("t.size", json!(14)),
                set_op("t.height", json!(1.2)),
                set_op("t.neg", json!(-5)),
            ],
            Writer::Page,
        )
        .unwrap()
        .unwrap();
        assert!(
            out.ends_with("[t]\nsize = 14\nheight = 1.2\nneg = -5\n"),
            "{out}"
        );
        let back = json_of(&out);
        assert_eq!(back["t"], json!({"size": 14, "height": 1.2, "neg": -5}));
        assert!(back["t"]["size"].is_i64() && back["t"]["height"].is_f64());
        // JSON cannot tell 1 from 1.0: a float key set to an equal number is
        // unchanged, and set to another one stays a float.
        let floats = "[t]\nzoom_level = 1.0\nh = 1.5\n";
        assert_eq!(
            page(floats, &[set_op("t.zoom_level", json!(1))]).unwrap(),
            None
        );
        assert_eq!(
            page(floats, &[set_op("t.h", json!(2))]).unwrap().as_deref(),
            Some("[t]\nzoom_level = 1.0\nh = 2.0\n")
        );
    }

    #[test]
    fn a_crlf_file_keeps_its_line_endings() {
        let text = "# mine\r\n[ui]\r\nlang = \"en\" # keep\r\ntheme = \"dark\"\r\n\r\n[future]\r\nx = 1\r\n";
        let out = page(text, &[set_op("ui.lang", json!("zh-CN"))])
            .unwrap()
            .unwrap();
        assert_eq!(out, text.replace("\"en\"", "\"zh-CN\""));
        // A new key gets a CRLF too, and nothing has a bare LF.
        let out = page(&out, &[set_op("ui.font", json!("Inter"))])
            .unwrap()
            .unwrap();
        assert!(
            out.contains("theme = \"dark\"\r\nfont = \"Inter\"\r\n\r\n[future]"),
            "{out:?}"
        );
        assert_eq!(out.matches('\n').count(), out.matches("\r\n").count());
        // The current value writes nothing.
        assert_eq!(page(text, &[set_op("ui.lang", json!("en"))]).unwrap(), None);
        // An LF file stays LF.
        let lf = text.replace("\r\n", "\n");
        let out = page(&lf, &[set_op("ui.lang", json!("zh-CN"))])
            .unwrap()
            .unwrap();
        assert!(!out.contains('\r'));
    }

    /// The new text arrives by rename, not by writing into the old file: a
    /// hard link to the old file keeps the old text (AT1 review P2-6).
    #[cfg(unix)]
    #[test]
    fn a_write_replaces_the_file_by_rename() {
        let dir = Scratch::new("rename");
        let file = dir.0.join(FILE_NAME);
        let keep = dir.0.join("keep");
        std::fs::write(&file, "[ui]\nlang = \"en\"\n").unwrap();
        std::fs::hard_link(&file, &keep).unwrap();
        let mut app = AppFile::load(file.clone());
        app.write(&[set_op("ui.lang", json!("zh-CN"))], Writer::Page)
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&keep).unwrap(),
            "[ui]\nlang = \"en\"\n"
        );
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "[ui]\nlang = \"zh-CN\"\n"
        );
        let mut names: Vec<String> = std::fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, [FILE_NAME, "keep"]);
    }

    /// A symlinked app.toml (dotfiles) stays a link and the file it points to
    /// gets the change; the mode is kept (Commander 2026-12-08, P2-4).
    #[cfg(unix)]
    #[test]
    fn a_symlink_stays_a_link_and_the_mode_is_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Scratch::new("symlink");
        let dotfiles = dir.0.join("dotfiles");
        let config = dir.0.join("config");
        std::fs::create_dir_all(&dotfiles).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        let real = dotfiles.join("app.toml");
        let link = config.join(FILE_NAME);
        std::fs::write(&real, "[ui]\nlang = \"en\"\n").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut app = AppFile::load(link.clone());
        let view = app
            .write(&[set_op("ui.lang", json!("zh-CN"))], Writer::Page)
            .unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_to_string(&real).unwrap(),
            "[ui]\nlang = \"zh-CN\"\n"
        );
        assert_eq!(
            std::fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(view.doc, Some(json!({"ui": {"lang": "zh-CN"}})));
        // No temp file left in either folder.
        for d in [&dotfiles, &config] {
            assert_eq!(std::fs::read_dir(d).unwrap().count(), 1, "{}", d.display());
        }
        // A link to a file that is not there yet: the file is created there.
        std::fs::remove_file(&real).unwrap();
        let mut app = AppFile::load(link.clone());
        app.write(&[set_op("ui.lang", json!("en"))], Writer::Page)
            .unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(
            std::fs::read_to_string(&real)
                .unwrap()
                .ends_with("[ui]\nlang = \"en\"\n")
        );
    }

    #[test]
    fn ops_refuse_objects_long_paths_and_the_location_table() {
        let text = "[ui]\nlang = \"en\"\n";
        let too_many: Vec<Op> = (0..65)
            .map(|i| set_op(&format!("a.k{i}"), json!(i)))
            .collect();
        let refused_ops: Vec<(&str, Vec<Op>)> = vec![
            ("object", vec![set_op("ui.lang", json!({"a": 1}))]),
            ("null", vec![set_op("ui.lang", Json::Null)]),
            ("five keys", vec![set_op("a.b.c.d.e", json!(1))]),
            ("65 ops", too_many),
            ("no ops", vec![]),
            ("location", vec![set_op("location.last", json!("native"))]),
            (
                "remove location",
                vec![Op::Remove {
                    path: path("location.native.crew"),
                }],
            ),
            ("empty key", vec![set_op("ui..lang", json!(1))]),
            ("control char", vec![set_op("ui.la\nng", json!(1))]),
            (
                "long key",
                vec![set_op(&format!("ui.{}", "k".repeat(65)), json!(1))],
            ),
            (
                "long string",
                vec![set_op("ui.font", json!("f".repeat(4097)))],
            ),
            ("nested array", vec![set_op("ui.list", json!([[1]]))]),
            ("long array", vec![set_op("ui.list", json!(vec![1; 257]))]),
            (
                "table on the path",
                vec![set_op("ui.lang.deeper", json!(1))],
            ),
            ("table as the leaf", vec![set_op("ui", json!(1))]),
            // One bad op refuses the good one before it as well.
            (
                "mixed",
                vec![
                    set_op("ui.lang", json!("zh-CN")),
                    set_op("ui.x", Json::Null),
                ],
            ),
        ];
        for (what, ops) in refused_ops {
            let e = page(text, &ops).expect_err(what);
            assert!(e.message.ends_with("nothing was written"), "{what}: {e:?}");
        }
        // The edges that are allowed.
        let ok = vec![
            set_op("a.b.c.d", json!(1)),
            set_op(&format!("ui.{}", "k".repeat(64)), json!("f".repeat(4096))),
            set_op("ui.list", json!(vec![1; 256])),
        ];
        assert!(page(text, &ok).unwrap().is_some());
        // The shell may write its own table, and more than 64 ops.
        let mut shell: Vec<Op> = (0..65)
            .map(|i| set_op(&format!("location.k{i}"), json!(i)))
            .collect();
        shell.push(set_op("location.last", json!("native")));
        assert!(apply(Some(text), &shell, Writer::Shell).unwrap().is_some());
    }

    #[test]
    fn ops_from_json_takes_set_and_remove_only() {
        let ops = ops_from_json(&json!([
            {"op": "set", "path": ["ui", "lang"], "value": "en"},
            {"op": "remove", "path": ["ui", "font"]},
        ]))
        .unwrap();
        assert_eq!(
            ops,
            [
                set_op("ui.lang", json!("en")),
                Op::Remove {
                    path: path("ui.font")
                }
            ]
        );
        for bad in [
            json!({"op": "set"}),
            json!([{"op": "put", "path": ["a"], "value": 1}]),
            json!([{"op": "set", "path": ["a"]}]),
            json!([{"op": "set", "path": "a", "value": 1}]),
            json!([{"op": "set", "path": ["a", 1], "value": 1}]),
            json!([{"op": "remove", "path": ["a"], "value": 1}]),
            json!([{"op": "set", "path": ["a"], "value": 1, "extra": 1}]),
            json!(["set"]),
        ] {
            let e = ops_from_json(&bad).expect_err(&bad.to_string());
            assert!(e.message.ends_with("nothing was written"), "{e:?}");
        }
    }

    #[test]
    fn a_broken_file_refuses_every_write() {
        let text = "[ui]\nlang = \"en\"\nzoom_level = \n";
        for op in [
            set_op("ui.lang", json!("zh-CN")),
            Op::Remove {
                path: path("ui.lang"),
            },
        ] {
            let e = page(text, &[op]).unwrap_err();
            assert_eq!(
                e.message,
                "app.toml has a syntax error at line 3, column 14; nothing was written"
            );
            assert_eq!(
                e.hint,
                "fix the file or delete it, then change the setting again"
            );
        }
        // And through the file, which stays byte for byte as it was.
        let dir = Scratch::new("broken");
        let file = dir.0.join(FILE_NAME);
        std::fs::write(&file, text).unwrap();
        let mut app = AppFile::load(file.clone());
        let view = app.view();
        assert_eq!((view.exists, view.doc.clone()), (true, None));
        assert_eq!(
            view.error.as_ref().map(|e| (e.line, e.column)),
            Some((Some(3), Some(14)))
        );
        let e = app
            .write(&[set_op("ui.lang", json!("zh-CN"))], Writer::Page)
            .unwrap_err();
        assert!(e.message.contains("line 3, column 14"), "{e:?}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
        assert_eq!(app.view().revision, view.revision);
    }

    #[test]
    fn ops_apply_to_the_text_on_disk_not_to_a_cached_copy() {
        let dir = Scratch::new("on-disk");
        let file = dir.0.join(FILE_NAME);
        std::fs::write(&file, "[ui]\nlang = \"en\"\n").unwrap();
        let mut app = AppFile::load(file.clone());
        assert_eq!(app.view().revision, 1);
        // Someone edits the file by hand after the page read it.
        std::fs::write(&file, "[ui]\nlang = \"en\"\ntheme = \"light\" # by hand\n").unwrap();
        let view = app
            .write(&[set_op("ui.font", json!("Inter"))], Writer::Page)
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "[ui]\nlang = \"en\"\ntheme = \"light\" # by hand\nfont = \"Inter\"\n"
        );
        assert_eq!(
            view.doc,
            Some(json!({"ui": {"lang": "en", "theme": "light", "font": "Inter"}}))
        );
        // One revision for the hand edit seen, one for the write.
        assert_eq!(view.revision, 3);
        assert_eq!(view.path, file.display().to_string());
        // No temp file left behind.
        let names: Vec<String> = std::fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, [FILE_NAME]);
    }

    #[test]
    fn applying_the_current_value_changes_no_bytes() {
        let text = "[ui]\nlang   =   \"en\"   # spaced\nsize = 14\nh = 1.5\non = true\n";
        let same = [
            set_op("ui.lang", json!("en")),
            set_op("ui.size", json!(14)),
            set_op("ui.h", json!(1.5)),
            set_op("ui.on", json!(true)),
        ];
        assert_eq!(page(text, &same).unwrap(), None);
        let dir = Scratch::new("same");
        let file = dir.0.join(FILE_NAME);
        std::fs::write(&file, text).unwrap();
        let mut app = AppFile::load(file.clone());
        let view = app.write(&same, Writer::Page).unwrap();
        assert_eq!(view.revision, 1);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }

    #[test]
    fn a_new_file_starts_with_the_header() {
        let dir = Scratch::new("new");
        let file = dir.0.join(FILE_NAME);
        let mut app = AppFile::load(file.clone());
        let view = app.view();
        assert_eq!(
            (view.revision, view.exists, view.doc, view.error),
            (1, false, Some(json!({})), None)
        );
        // Removing from a file that is not there writes nothing.
        let none = [Op::Remove {
            path: path("ui.lang"),
        }];
        assert!(!app.write(&none, Writer::Page).unwrap().exists);
        assert!(!file.exists());
        let view = app
            .write(&[set_op("ui.theme", json!("dark"))], Writer::Page)
            .unwrap();
        assert_eq!((view.revision, view.exists), (2, true));
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "# crew app settings for this computer. Comments and unknown keys are kept.\n\n[ui]\ntheme = \"dark\"\n"
        );
    }

    #[test]
    fn an_oversized_or_non_utf8_file_is_an_error() {
        let dir = Scratch::new("bad");
        let file = dir.0.join(FILE_NAME);
        let mut big = "# padding\n".repeat(26215).into_bytes();
        big.resize(MAX_BYTES as usize + 1, b'\n');
        let cases: [(&str, Vec<u8>); 2] = [
            ("larger than 256 KiB", big),
            ("not UTF-8", b"[ui]\nlang = \"\xff\"\n".to_vec()),
        ];
        for (why, bytes) in cases {
            std::fs::write(&file, &bytes).unwrap();
            let mut app = AppFile::load(file.clone());
            let view = app.view();
            assert_eq!((view.exists, view.doc.clone()), (true, None), "{why}");
            let e = view.error.unwrap();
            assert_eq!((e.line, e.column), (None, None), "{why}");
            assert!(e.message.contains(why), "{why}: {e:?}");
            let p = app
                .write(&[set_op("ui.lang", json!("en"))], Writer::Page)
                .unwrap_err();
            assert_eq!(
                p.message,
                format!("cannot read app.toml: the file is {why}; nothing was written")
                    .replace("the file is not UTF-8", "the file is not UTF-8 text")
            );
            assert_eq!(std::fs::read(&file).unwrap(), bytes, "{why}");
        }
        // Exactly 256 KiB is still read.
        std::fs::write(&file, vec![b'\n'; MAX_BYTES as usize]).unwrap();
        assert_eq!(AppFile::load(file).view().error, None);
    }

    #[test]
    fn location_round_trips_through_app_toml() {
        let spot = |exe: &str, pinned: bool, workdir: &str| Spot {
            exe: exe.into(),
            pinned,
            workdir: workdir.into(),
            found: "/cached/crew".into(),
            path: "/usr/bin".into(),
        };
        let mut config = Config {
            last: Some(Location::Wsl {
                distro: "Ubuntu-24.04".into(),
            }),
            native: spot(r"C:\crew\crew.exe", true, r"C:\Users\u"),
            ..Config::default()
        };
        config
            .wsl
            .insert("Ubuntu-24.04".into(), spot("", false, "~/work"));
        config
            .wsl
            .insert("Debian".into(), spot("/opt/crew", false, ""));
        let text = apply(None, &location_ops(&config), Writer::Shell)
            .unwrap()
            .unwrap();
        assert_eq!(
            text,
            format!(
                r#"{HEADER}
[location]
last = "wsl:Ubuntu-24.04"

[location.native]
crew = 'C:\crew\crew.exe'
pinned = true
workdir = 'C:\Users\u'

[location.wsl.Debian]
crew = "/opt/crew"

[location.wsl."Ubuntu-24.04"]
workdir = "~/work"
"#
            )
        );
        let (back, bad) = location_from(&json_of(&text));
        assert!(bad.is_empty(), "{bad:?}");
        // Everything but the cached fields, which live in cache.json.
        let mut expected = config.clone();
        for s in std::iter::once(&mut expected.native).chain(expected.wsl.values_mut()) {
            s.found.clear();
            s.path.clear();
        }
        assert_eq!(back, expected);
        // A start that unpins and clears the path removes those keys.
        let mut native = config.native.clone();
        native.apply_input("", "");
        let text = apply(
            Some(&text),
            &remember_ops(&Location::Native, &native),
            Writer::Shell,
        )
        .unwrap()
        .unwrap();
        assert!(
            text.contains("last = \"native\"\n\n[location.native]\ncrew = 'C:\\crew\\crew.exe'\n\n[location.wsl.Debian]"),
            "{text}"
        );
        // A distro name longer than the page's 64-character key limit is
        // still the shell's to write.
        let long = Location::Wsl {
            distro: "d".repeat(65),
        };
        assert!(
            apply(Some(&text), &remember_ops(&long, &native), Writer::Shell)
                .unwrap()
                .is_some()
        );
        // A hand-written `location = 3` refuses the shell's write, and says so
        // without blaming the page.
        let p = apply(
            Some("location = 3\n"),
            &remember_ops(&long, &native),
            Writer::Shell,
        )
        .unwrap_err();
        assert_eq!(
            p.message,
            "cannot save the run location in app.toml: operation 0: location is not a table; nothing was written"
        );
        assert_eq!(
            p.hint,
            "fix the [location] table in app.toml or delete it, then start again"
        );
    }

    #[test]
    fn a_bad_location_field_falls_back_and_is_named() {
        let doc = json_of(
            r#"[location]
last = "wsl:bad name"

[location.native]
crew = "/c"
pinned = "yes"
workdir = 3

[location.wsl.Ubuntu]
pinned = true

[location.wsl."bad name"]
crew = "/x"
"#,
        );
        let (config, bad) = location_from(&doc);
        assert_eq!(config.last, None);
        assert_eq!(
            config.native,
            Spot {
                exe: "/c".into(),
                ..Spot::default()
            }
        );
        assert!(config.wsl["Ubuntu"].pinned);
        assert_eq!(config.wsl.len(), 1);
        assert_eq!(
            bad,
            [
                "location.last: expected \"native\" or \"wsl:<distribution>\"",
                "location.native.workdir: expected a string",
                "location.native.pinned: expected true or false",
                "location.wsl.bad name: a distribution name has only letters, digits, '.', '_' and '-'",
            ]
        );
        let (_, bad) = location_from(&json!({"location": 1}));
        assert_eq!(bad, ["location: expected a table"]);
        assert_eq!(location_from(&json!({})), (Config::default(), vec![]));
    }

    #[test]
    fn ui_hints_prefer_app_toml_then_the_cache() {
        let cache = |lang: Option<&str>, theme: Option<&str>| Cache {
            ui_lang_seen: lang.map(str::to_string),
            ui_theme_seen: theme.map(str::to_string),
            spots: [("native".to_string(), SpotCache::default())].into(),
        };
        let some = |s: &str| Some(s.to_string());
        let cases = [
            // app.toml wins.
            (
                json!({"ui": {"lang": "zh-CN", "theme": "light"}}),
                cache(Some("en"), Some("dark")),
                (some("zh-CN"), some("light")),
            ),
            // system (or nothing) in app.toml: what the page last showed.
            (
                json!({"ui": {"theme": "system"}}),
                cache(Some("en"), Some("dark")),
                (some("en"), some("dark")),
            ),
            (json!({}), cache(None, None), (None, None)),
            // Bad values on either side are none.
            (
                json!({"ui": {"lang": "zh CN!", "theme": "pink"}}),
                cache(Some("<b>"), Some("grey")),
                (None, None),
            ),
            (
                json!({"ui": "dark"}),
                cache(None, Some("light")),
                (None, some("light")),
            ),
        ];
        for (doc, cache, expected) in cases {
            assert_eq!(first_frame(&ui_hints(&doc), &cache), expected, "{doc}");
        }
    }

    #[test]
    fn cache_json_round_trips_and_a_bad_one_is_empty() {
        let dir = Scratch::new("cache");
        let file = dir.0.join(CACHE_NAME);
        assert_eq!(load_cache(&file), (Cache::default(), None));
        let mut cache = Cache {
            ui_theme_seen: Some("dark".into()),
            ..Cache::default()
        };
        let spot = Spot {
            found: "/home/u/.cargo/bin/crew".into(),
            path: "/usr/bin".into(),
            ..Spot::default()
        };
        let ubuntu = Location::Wsl {
            distro: "Ubuntu".into(),
        };
        assert!(cache.note(&ubuntu, &spot));
        assert!(!cache.note(&ubuntu, &spot));
        save_cache(&file, &cache).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            r#"{
  "spots": {
    "wsl:Ubuntu": {
      "found": "/home/u/.cargo/bin/crew",
      "path": "/usr/bin"
    }
  },
  "ui_theme_seen": "dark"
}"#
        );
        assert_eq!(load_cache(&file), (cache.clone(), None));
        let mut config = Config::default();
        cache.fill(&mut config);
        assert_eq!(config.spot(&ubuntu).found, spot.found);
        assert_eq!(config.last, None);
        // Emptied fields drop the entry.
        assert!(cache.note(&ubuntu, &Spot::default()));
        assert!(cache.spots.is_empty());
        std::fs::write(&file, "{not json").unwrap();
        let (c, e) = load_cache(&file);
        assert_eq!(c, Cache::default());
        assert!(e.unwrap().starts_with("cannot parse "));
    }
}
