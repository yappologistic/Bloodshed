//! Our key among GNOME's own custom shortcuts, for the desktop that lets no app take one itself.
//! GNOME then starts `ctl toggle`. Only our entry is ever written, whoever else is on the list.

use super::env::{Env, Session, command};
use super::limit::output;
use crate::{Failure, Result};

const KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const LIST: &str = "custom-keybindings";
const OURS: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/bloodshed/";
/// Where GNOME keeps the keys it takes for itself.
const TAKEN: [&str; 4] = ["org.gnome.desktop.wm.keybindings", "org.gnome.mutter", "org.gnome.shell", KEYS];

const HELD: [(&str, &[&str]); 4] = [
    ("ctrl", &["Control", "Primary", "Ctrl", "Ctl"]),
    ("alt", &["Alt", "Mod1"]),
    ("shift", &["Shift", "Shft"]),
    ("super", &["Super", "Mod4"]),
];
/// Our names for keys that GNOME calls something else. The rest differ in capitals at most.
const NAMES: [(&str, &str); 7] = [
    ("enter", "Return"),
    ("quote", "apostrophe"),
    ("backquote", "grave"),
    ("backquote", "Above_Tab"),
    ("printscreen", "Print"),
    ("pageup", "Page_Up"),
    ("pagedown", "Page_Down"),
];

/// Makes GNOME open and close our window by `chord`, such as `ctrl+space`, in place of any key it had
/// for that. A key that GNOME uses already is refused, with what it is for.
pub fn set(chord: &str) -> Result<()> {
    let others = others()?;
    let accelerator = accelerator(chord);
    if let Some(what) = taken(chord, &others)? {
        return Err(Failure::Failed(format!("GNOME already uses this key for “{what}”.")));
    }
    let entry = format!("{KEYS}.custom-keybinding:{OURS}");
    // GNOME reads an entry once it is on the list, so it is complete by then.
    for (key, value) in [("name", "Bloodshed"), ("command", &our_command()?), ("binding", &accelerator)] {
        gsettings(&["set", &entry, key, &quoted(value)])?;
    }
    if !others.iter().any(|path| path == OURS) {
        write([&others[..], &[OURS.into()]].concat())?;
    }
    if current()?.as_deref() == Some(chord) {
        return Ok(());
    }
    Err(Failure::Failed("GNOME did not keep the shortcut.".into()))
}

/// Takes our entry away again.
pub fn unset() -> Result<()> {
    let mut paths = others()?;
    if paths.iter().any(|path| path == OURS) {
        paths.retain(|path| path != OURS);
        write(paths)?;
    }
    gsettings(&["reset-recursively", &format!("{KEYS}.custom-keybinding:{OURS}")]).map(drop)
}

/// The chord that opens us through GNOME, written as we write chords. `None` also when the entry would
/// start a copy of ours that is somewhere else by now.
pub fn current() -> Result<Option<String>> {
    if !others()?.iter().any(|path| path == OURS) || entry(OURS, "command")? != our_command()? {
        return Ok(None);
    }
    Ok(chord(&entry(OURS, "binding")?))
}

/// The paths of all custom shortcuts, ours among them.
fn others() -> Result<Vec<String>> {
    if Env::read().session != Session::Gnome {
        return Err(Failure::Unsupported("Only GNOME keeps shortcuts this way.".into()));
    }
    // A list we cannot read in full is one we must not write back.
    strings(&gsettings(&["get", KEYS, LIST])?)
        .ok_or_else(|| Failure::Failed("GNOME's list of shortcuts could not be read.".into()))
}

fn write(paths: Vec<String>) -> Result<()> {
    let paths: Vec<_> = paths.iter().map(|path| quoted(path)).collect();
    gsettings(&["set", KEYS, LIST, &format!("[{}]", paths.join(", "))]).map(drop)
}

fn entry(path: &str, key: &str) -> Result<String> {
    let text = gsettings(&["get", &format!("{KEYS}.custom-keybinding:{path}"), key])?;
    Ok(strings(&text).and_then(|all| all.into_iter().next()).unwrap_or_default())
}

/// What GNOME or the user does with a chord already.
fn taken(wanted: &str, custom: &[String]) -> Result<Option<String>> {
    let is_it = |accelerator: &String| chord(accelerator).as_deref() == Some(wanted);
    for line in gsettings(&["list-recursively"])?.lines() {
        let mut parts = line.splitn(3, ' ');
        let (Some(schema), Some(key), Some(value)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let about_keys =
            |of: &str| schema.strip_prefix(of).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
        if TAKEN.into_iter().any(about_keys) && strings(value).is_some_and(|all| all.iter().any(is_it)) {
            return Ok(Some(key.trim_end_matches("-static").replace('-', " ")));
        }
    }
    for path in custom.iter().filter(|path| *path != OURS) {
        if is_it(&entry(path, "binding")?) {
            return entry(path, "name").map(Some);
        }
    }
    Ok(None)
}

fn gsettings(args: &[&str]) -> Result<String> {
    let mut command = command("gsettings");
    // Its errors in English, and names in any script.
    command.args(args).env_remove("LC_ALL").envs([("LC_MESSAGES", "C"), ("LC_CTYPE", "C.UTF-8")]);
    let done = output(&mut command).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Failure::Unsupported("The program gsettings is missing.".into()),
        _ => Failure::Failed(format!("gsettings: {e}")),
    })?;
    if done.status.success() {
        return Ok(String::from_utf8_lossy(&done.stdout).trim().to_owned());
    }
    let why = String::from_utf8_lossy(&done.stderr).trim().to_owned();
    Err(if why.starts_with("No such schema") { Failure::Unsupported(why) } else { Failure::Failed(why) })
}

/// How GNOME starts us. An AppImage is mounted somewhere else each time, so its file counts.
fn our_command() -> Result<String> {
    let image = std::env::var_os("APPIMAGE").filter(|_| std::env::var_os("APPDIR").is_some()).map(Into::into);
    let me = image.map_or_else(std::env::current_exe, Ok).map_err(|e| Failure::Failed(e.to_string()))?;
    let me = me.to_str().ok_or_else(|| Failure::Failed(format!("{} is not a readable path.", me.display())))?;
    // After an update the system says this of the running file. The new one has the name without it.
    let me = me.strip_suffix(" (deleted)").unwrap_or(me);
    Ok(format!("'{}' ctl toggle", me.replace('\'', r"'\''")))
}

/// `ctrl+space` as `<Control>space`.
fn accelerator(chord: &str) -> String {
    let (held, key) = chord.rsplit_once('+').unwrap_or(("", chord));
    let on = |name: &str| held.split('+').any(|part| part == name);
    let mut text: String =
        HELD.iter().filter(|(name, _)| on(name)).map(|(_, gnome)| format!("<{}>", gnome[0])).collect();
    match NAMES.iter().find(|(ours, _)| *ours == key) {
        Some((_, gnome)) => text.push_str(gnome),
        // A letter stays small and a name begins with a capital, except these.
        None if key.len() == 1 || KEPT.contains(&key) => text.push_str(key),
        None => text.extend(key[..1].to_uppercase().chars().chain(key[1..].chars())),
    }
    text
}
const KEPT: [&str; 9] =
    ["space", "minus", "equal", "comma", "period", "slash", "semicolon", "bracketleft", "bracketright"];

/// `<Primary>space` as `ctrl+space`. `None` for nothing, and for modifiers we have no name for.
fn chord(accelerator: &str) -> Option<String> {
    let (mut rest, mut on) = (accelerator, [false; 4]);
    while let Some((name, after)) = rest.strip_prefix('<').and_then(|rest| rest.split_once('>')) {
        on[HELD.iter().position(|(_, gnome)| gnome.iter().any(|g| g.eq_ignore_ascii_case(name)))?] = true;
        rest = after;
    }
    let named = NAMES.iter().find(|(_, gnome)| gnome.eq_ignore_ascii_case(rest));
    let key = named.map_or_else(|| rest.to_lowercase(), |(ours, _)| (*ours).to_owned());
    let held = HELD.iter().zip(on).filter(|(_, on)| *on).map(|((name, _), _)| *name);
    (!key.is_empty()).then(|| held.chain([&*key]).collect::<Vec<_>>().join("+"))
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\\', r"\\").replace('\'', r"\'"))
}

/// The strings in a printed value, one or a list of them. `None` for any other kind.
fn strings(value: &str) -> Option<Vec<String>> {
    let value = value.strip_prefix("@as ").unwrap_or(value);
    let list = value.strip_prefix('[').and_then(|v| v.strip_suffix(']'));
    let (mut rest, mut all) = (list.unwrap_or(value).trim(), vec![]);
    while !rest.is_empty() {
        let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        let (mut text, mut chars) = (String::new(), rest[1..].chars());
        loop {
            match chars.next()? {
                c if c == quote => break,
                '\\' => text.push(match chars.next()? {
                    // Written out only for signs that cannot be printed, which no path or key has.
                    'u' | 'U' => return None,
                    'n' => '\n',
                    't' => '\t',
                    c => c,
                }),
                c => text.push(c),
            }
        }
        all.push(text);
        rest = chars.as_str().trim_start();
        rest = match rest.strip_prefix(',') {
            Some(more) if list.is_some() && !more.trim().is_empty() => more.trim_start(),
            None if rest.is_empty() => rest,
            _ => return None,
        };
    }
    (list.is_some() || all.len() == 1).then_some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key and every way to hold the modifiers.
    #[test]
    fn a_chord_goes_to_gnome_and_comes_back() {
        let keys = super::super::x11::hotkey::keys();
        assert!(keys.len() > 70);
        for key in keys {
            for held in 0..16 {
                let held = HELD.iter().enumerate().filter(|(i, _)| held >> i & 1 == 1).map(|(_, (name, _))| *name);
                let ours = held.chain([key]).collect::<Vec<_>>().join("+");
                assert_eq!(chord(&accelerator(&ours)).as_ref(), Some(&ours));
            }
        }
        for (ours, gnome) in [
            ("ctrl+space", "<Control>space"),
            ("alt+shift+backquote", "<Alt><Shift>grave"),
            ("super+pageup", "<Super>Page_Up"),
            ("ctrl+f5", "<Control>F5"),
            ("ctrl+k", "<Control>k"),
        ] {
            assert_eq!(accelerator(ours), gnome);
        }
        for (gnome, ours) in [
            ("<Primary><Mod1>Delete", Some("ctrl+alt+delete")),
            ("<Shift><Super>Above_Tab", Some("shift+super+backquote")),
            ("<ctrl>SPACE", Some("ctrl+space")),
            ("<Hyper>space", None),
            ("", None),
        ] {
            assert_eq!(chord(gnome).as_deref(), ours, "{gnome}");
        }
    }

    #[test]
    fn printed_values_are_read_whole_or_not_at_all() {
        let nasty = [r"it's", r#"say "hi""#, r"back\slash", "a, b", "", "ünï"];
        for text in nasty {
            assert_eq!(strings(&quoted(text)), Some(vec![text.to_owned()]));
        }
        let list = nasty.map(quoted).join(", ");
        assert_eq!(strings(&format!("[{list}]")), Some(nasty.map(str::to_owned).to_vec()));
        assert_eq!(strings(r#""it's""#), Some(vec!["it's".to_owned()]));
        assert_eq!(strings("@as []"), Some(vec![]));
        for odd in ["", "true", "uint32 5", "['a'", "['a' 'b']", "['a',]", "'a', 'b'", "[1, 2]", r"['\u0007']"] {
            assert_eq!(strings(odd), None, "{odd}");
        }
    }
}
