//! Desktop entries: finding them, reading them, and turning `Exec` into arguments.

use super::env::Env;
use crate::{Record, flag};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The groups of one file, keys as written, locale suffix included.
pub struct Entry {
    groups: Vec<(String, BTreeMap<String, String>)>,
}

impl Entry {
    pub fn parse(text: &str) -> Self {
        let mut groups: Vec<(String, BTreeMap<String, String>)> = Vec::new();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                groups.push((name.into(), BTreeMap::new()));
            } else if let (Some((key, value)), Some((_, keys))) = (line.split_once('='), groups.last_mut()) {
                keys.entry(key.trim_end().into()).or_insert_with(|| value.trim_start().into());
            }
        }
        Self { groups }
    }

    fn raw(&self, group: &str, key: &str) -> Option<&str> {
        self.groups.iter().find(|(name, _)| name == group)?.1.get(key).map(String::as_str)
    }
    fn text(&self, group: &str, key: &str) -> Option<String> {
        self.raw(group, key).map(unescape).filter(|v| !v.is_empty())
    }
    fn local(&self, group: &str, key: &str, locales: &[String]) -> Option<String> {
        locales.iter().find_map(|l| self.text(group, &format!("{key}[{l}]"))).or_else(|| self.text(group, key))
    }
    fn yes(&self, key: &str) -> bool {
        matches!(self.raw(MAIN, key), Some("true" | "1"))
    }
    fn list(&self, key: &str) -> Option<Vec<String>> {
        self.raw(MAIN, key).map(split_list)
    }
}

const MAIN: &str = "Desktop Entry";

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            // Not an escape here. `Exec` has a second round of its own.
            Some(other) => out.extend(['\\', other]),
        }
    }
    out
}

fn split_list(value: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        let item = out.last_mut().expect("never empty");
        match c {
            '\\' if chars.peek() == Some(&';') => {
                chars.next();
                item.push(';');
            }
            '\\' => {
                item.push(c);
                item.extend(chars.next());
            }
            ';' => out.push(String::new()),
            _ => item.push(c),
        }
    }
    out.iter().map(|item| unescape(item.trim())).filter(|item| !item.is_empty()).collect()
}

/// Splits an `Exec` line and drops or fills its field codes. `None` if the quoting is broken.
fn arguments(exec: &str, icon: Option<&str>, name: &str, file: &Path) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut chars = exec.chars().peekable();
    loop {
        while chars.next_if(|c| c.is_ascii_whitespace()).is_some() {}
        if chars.peek().is_none() {
            return Some(out);
        }
        // An argument of nothing but codes that stood for nothing is none at all; `""` is an empty one.
        let (mut arg, mut text, mut codes, mut quote) = (String::new(), false, false, None);
        while let Some(c) = chars.next_if(|c| quote.is_some() || !c.is_ascii_whitespace()) {
            match c {
                '"' | '\'' if quote.is_none() => quote = Some(c),
                _ if quote == Some(c) => quote = None,
                '\\' if quote != Some('\'') => {
                    arg.push(chars.next()?);
                    text = true;
                }
                // In quotes only the codes in use count: a shell line may hold `date +%H`.
                '%' if quote.is_none() || chars.peek().is_some_and(|c| "%ckifFuU".contains(*c)) => {
                    codes = true;
                    match chars.next()? {
                        '%' => arg.push('%'),
                        'c' => arg.push_str(name),
                        'k' => arg.push_str(&file.to_string_lossy()),
                        'i' => {
                            if let Some(icon) = icon.filter(|_| quote.is_none()) {
                                out.extend(["--icon".into(), icon.into()]);
                            }
                            continue;
                        }
                        // Files and URLs, which a plain launch has none of, and the retired codes.
                        _ => continue,
                    }
                    text = true;
                }
                _ => {
                    arg.push(c);
                    text = true;
                }
            }
        }
        if quote.is_some() {
            return None;
        }
        if text || !codes {
            out.push(arg);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Start {
    Command {
        args: Vec<String>,
        folder: Option<PathBuf>,
        terminal: bool,
    },
    /// The app has no command, only a D-Bus name. The action is empty for a plain start.
    Bus {
        id: String,
        action: String,
    },
}

/// Every `.desktop` file, the first of each id winning, as `(id, path)`.
pub fn files(env: &Env) -> Vec<(String, PathBuf)> {
    fn walk(dir: &Path, prefix: &str, depth: u8, out: &mut Vec<(String, PathBuf)>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let (path, name) = (entry.path(), entry.file_name());
            let Some(name) = name.to_str() else { continue };
            if name.ends_with(".desktop") {
                out.push((format!("{prefix}{name}"), path));
            } else if depth < 4 && path.is_dir() {
                walk(&path, &format!("{prefix}{name}-"), depth + 1, out);
            }
        }
    }
    let mut seen = HashSet::new();
    let mut all = Vec::new();
    for dir in &env.data_dirs {
        walk(&dir.join("applications"), "", 0, &mut all);
    }
    all.retain(|(id, _)| seen.insert(id.clone()));
    all
}

/// An entry for a launcher, with the names its windows and processes go by, in lower case.
pub struct App {
    pub record: Record,
    pub names: Vec<String>,
}

/// What this user should see in a launcher, extra actions included.
pub fn apps(env: &Env) -> Vec<App> {
    let mut out: Vec<App> = files(env)
        .into_iter()
        .filter_map(|(id, path)| {
            // A file someone else is writing, or a dangling Flatpak link, is not worth failing over.
            let text = String::from_utf8_lossy(&std::fs::read(&path).ok()?).into_owned();
            let stamp = std::fs::metadata(&path)
                .ok()
                .and_then(|m| m.modified().ok()?.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            Some(entries(env, &id, &Entry::parse(&text), stamp))
        })
        .flatten()
        .collect();
    out.sort_by_cached_key(|a| (a.record.title.to_lowercase(), a.record.key.clone()));
    out
}

fn entries(env: &Env, id: &str, entry: &Entry, stamp: u64) -> Vec<App> {
    let locales = &env.locales;
    let here = |key| entry.list(key).map(|l: Vec<String>| l.iter().any(|d| env.desktops.contains(d)));
    let shown = entry.raw(MAIN, "Type").is_none_or(|t| t == "Application")
        && !entry.yes("Hidden")
        && !entry.yes("NoDisplay")
        && here("OnlyShowIn") != Some(false)
        && here("NotShowIn") != Some(true)
        && entry.text(MAIN, "TryExec").is_none_or(|program| env.find(&program).is_some())
        && (entry.text(MAIN, "Exec").is_some() || entry.yes("DBusActivatable"));
    let Some(name) = entry.local(MAIN, "Name", locales).filter(|_| shown) else { return vec![] };

    let generic = entry.local(MAIN, "GenericName", locales);
    let comment = entry.local(MAIN, "Comment", locales);
    let mut words: Vec<String> = Vec::new();
    // Someone may know an app by its English name, its command or what it is.
    words.extend(entry.text(MAIN, "Name").filter(|n| *n != name));
    words.extend(generic.clone());
    let keywords =
        locales.iter().find_map(|l| entry.list(&format!("Keywords[{l}]"))).or_else(|| entry.list("Keywords"));
    words.extend(keywords.unwrap_or_default());
    let command = entry.text(MAIN, "Exec").and_then(|e| command_name(&e));
    let class = entry.text(MAIN, "StartupWMClass");
    let bare = id.trim_end_matches(".desktop");
    let names = [class.as_deref(), Some(bare), bare.rsplit('.').next(), command.as_deref()]
        .into_iter()
        .flatten()
        .map(str::to_lowercase)
        .collect();
    words.extend(command);
    words.extend(class);
    let mut seen = HashSet::new();
    words.retain(|w| seen.insert(w.to_lowercase()));
    let icon = entry.local(MAIN, "Icon", locales).unwrap_or_default();

    let mut out = vec![App {
        names,
        record: Record {
            key: id.into(),
            title: name.clone(),
            subtitle: generic.or(comment).unwrap_or_default(),
            keywords: words.join(" "),
            icon: icon.clone(),
            stamp,
            flags: 0,
        },
    }];
    for action in entry.list("Actions").unwrap_or_default() {
        let group = format!("Desktop Action {action}");
        let Some(title) = entry.local(&group, "Name", locales) else { continue };
        out.push(App {
            names: vec![],
            record: Record {
                key: format!("{id}#{action}"),
                title,
                subtitle: name.clone(),
                keywords: name.clone(),
                icon: entry.local(&group, "Icon", locales).unwrap_or_else(|| icon.clone()),
                stamp,
                flags: flag::ACTION,
            },
        });
    }
    out
}

/// The program a user would type, past wrappers that say nothing about the app.
fn command_name(exec: &str) -> Option<String> {
    let args = arguments(exec, None, "", Path::new(""))?;
    let mut args = args.iter().skip_while(|a| a.as_str() == "env" || a.ends_with("/env") || a.contains('='));
    let first = args.next()?.rsplit('/').next()?.to_owned();
    match first.as_str() {
        "flatpak" => args.find_map(|a| a.strip_prefix("--command=")).map(Into::into),
        "sh" | "bash" | "python3" | "gapplication" | "snap" => None,
        _ => Some(first),
    }
}

/// How to start `key`, which is a desktop id with an optional `#action`.
pub fn start(env: &Env, key: &str) -> Option<Start> {
    let (id, action) = key.split_once('#').unwrap_or((key, ""));
    let (_, path) = files(env).into_iter().find(|(found, _)| found == id)?;
    let entry = Entry::parse(&String::from_utf8_lossy(&std::fs::read(&path).ok()?));
    start_entry(env, id, &path, &entry, action)
}

fn start_entry(env: &Env, id: &str, path: &Path, entry: &Entry, action: &str) -> Option<Start> {
    let group = if action.is_empty() { MAIN.to_owned() } else { format!("Desktop Action {action}") };
    if let Some(exec) = entry.text(&group, "Exec") {
        let icon = entry.local(MAIN, "Icon", &env.locales);
        let name = entry.local(MAIN, "Name", &env.locales).unwrap_or_default();
        let args = arguments(&exec, icon.as_deref(), &name, path)?;
        if args.is_empty() {
            return None;
        }
        let folder = entry.text(MAIN, "Path").map(PathBuf::from).filter(|p| p.is_dir());
        return Some(Start::Command { args, folder, terminal: entry.yes("Terminal") });
    }
    entry
        .yes("DBusActivatable")
        .then(|| Start::Bus { id: id.trim_end_matches(".desktop").into(), action: action.into() })
}

#[cfg(test)]
#[path = "desktop_tests.rs"]
mod tests;
