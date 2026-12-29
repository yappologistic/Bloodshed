//! Chords: read from a string, matched against a key press, shown as key caps.

use rune::{Key, KeyEvent};

/// A shortcut inside the window. `primary` is Command on macOS and Control elsewhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    pub primary: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

impl Chord {
    pub fn parse(s: &str) -> Option<Self> {
        let mut chord = Self { primary: false, alt: false, shift: false, key: String::new() };
        for part in s.split('+').map(|p| p.trim().to_ascii_lowercase()) {
            match part.as_str() {
                "ctrl" | "control" | "cmd" | "command" | "mod" | "primary" => chord.primary = true,
                "alt" | "option" => chord.alt = true,
                "shift" => chord.shift = true,
                "" => return None,
                "return" => chord.key = "enter".into(),
                "del" => chord.key = "delete".into(),
                key if chord.key.is_empty() => chord.key = key.into(),
                _ => return None,
            }
        }
        (!chord.key.is_empty()).then_some(chord)
    }

    pub fn matches(&self, ev: &KeyEvent) -> bool {
        self.primary == ev.mods.cmd
            && self.alt == ev.mods.alt
            && self.shift == ev.mods.shift
            && name_of(&ev.key).is_some_and(|k| k == self.key)
    }

    pub fn caps(&self) -> Vec<String> {
        let mac = cfg!(target_os = "macos");
        let mut caps = vec![];
        if self.primary {
            caps.push(if mac { "⌘" } else { "Ctrl" }.to_owned());
        }
        if self.alt {
            caps.push(if mac { "⌥" } else { "Alt" }.to_owned());
        }
        if self.shift {
            caps.push(if mac { "⇧" } else { "Shift" }.to_owned());
        }
        caps.push(cap(&self.key));
        caps
    }
}

/// Key caps for a chord string, or the string itself when it is not one.
pub fn caps(s: &str) -> Vec<String> {
    Chord::parse(s).map_or_else(|| vec![s.to_owned()], |c| c.caps())
}

/// Key caps for a global hotkey, where Control and Super are different keys.
pub fn hotkey_caps(s: &str) -> Vec<String> {
    let mac = cfg!(target_os = "macos");
    s.split('+')
        .map(|part| match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => {
                if mac {
                    "⌃".into()
                } else {
                    "Ctrl".into()
                }
            }
            "alt" | "option" => {
                if mac {
                    "⌥".into()
                } else {
                    "Alt".into()
                }
            }
            "shift" => {
                if mac {
                    "⇧".into()
                } else {
                    "Shift".into()
                }
            }
            "super" | "cmd" | "meta" | "win" => {
                if mac {
                    "⌘".into()
                } else if cfg!(windows) {
                    "Win".into()
                } else {
                    "Super".into()
                }
            }
            key => cap(key),
        })
        .collect()
}

fn cap(key: &str) -> String {
    match key {
        "enter" => "Enter".into(),
        "escape" => "Esc".into(),
        "backspace" => "Backspace".into(),
        "delete" => "Del".into(),
        "tab" => "Tab".into(),
        "space" => "Space".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "pageup" => "PgUp".into(),
        "pagedown" => "PgDn".into(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => {
            let mut c = k.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    }
}

fn name_of(key: &Key) -> Option<String> {
    Some(
        match key {
            Key::Enter => "enter",
            Key::Escape => "escape",
            Key::Backspace => "backspace",
            Key::Delete => "delete",
            Key::Tab => "tab",
            Key::Up => "up",
            Key::Down => "down",
            Key::Left => "left",
            Key::Right => "right",
            Key::Home => "home",
            Key::End => "end",
            Key::PageUp => "pageup",
            Key::PageDown => "pagedown",
            Key::Text(t) if t == " " => "space",
            Key::Text(t) => return Some(t.to_lowercase()),
            Key::Command(c) => return Some(c.to_lowercase().collect()),
            _ => return None,
        }
        .to_owned(),
    )
}

/// The hotkey a key press spells, for the recorder: `Err` says why it will not do.
pub fn record(ev: &KeyEvent) -> Option<Result<String, &'static str>> {
    let key = name_of(&ev.key)?;
    let mut parts: Vec<&str> = vec![];
    if ev.mods.ctrl || (ev.mods.cmd && !cfg!(target_os = "macos")) {
        parts.push("ctrl");
    }
    if ev.mods.alt {
        parts.push("alt");
    }
    if ev.mods.shift {
        parts.push("shift");
    }
    if ev.mods.logo || (ev.mods.cmd && cfg!(target_os = "macos")) {
        parts.push("super");
    }
    let alone = parts.is_empty() || parts == ["shift"];
    if alone {
        return Some(Err("Add Ctrl, Alt or Super, so typing still works everywhere."));
    }
    parts.push(&key);
    let chord = parts.join("+");
    if matches!(
        chord.as_str(),
        "alt+tab" | "ctrl+c" | "ctrl+v" | "ctrl+x" | "ctrl+z" | "alt+f4" | "super+c" | "super+v"
    ) {
        return Some(Err("Other apps need that one. Try another."));
    }
    Some(Ok(chord))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    #[test]
    fn a_chord_reads_matches_and_shows() {
        let c = Chord::parse("ctrl+shift+C").unwrap();
        assert!(c.primary && c.shift && !c.alt);
        assert!(c.matches(&KeyEvent { key: Key::Command('c'), mods: Mods { cmd: true, shift: true, ..Mods::NONE } }));
        assert!(!c.matches(&KeyEvent { key: Key::Command('c'), mods: Mods { cmd: true, ..Mods::NONE } }));
        #[cfg(not(target_os = "macos"))]
        assert_eq!(c.caps(), ["Ctrl", "Shift", "C"]);
        assert!(Chord::parse("ctrl+").is_none() && Chord::parse("a+b").is_none());
    }

    #[test]
    fn the_recorder_refuses_what_would_break_typing() {
        let press = |key, mods| record(&KeyEvent { key, mods });
        assert!(press(Key::Text("a".into()), Mods { shift: true, ..Mods::NONE }).unwrap().is_err());
        assert_eq!(press(Key::Text(" ".into()), Mods { alt: true, ..Mods::NONE }), Some(Ok("alt+space".into())));
        #[cfg(not(target_os = "macos"))]
        assert!(press(Key::Command('c'), Mods { cmd: true, ctrl: true, ..Mods::NONE }).unwrap().is_err());
    }
}
