//! Chords: read from a string, matched against a key press, shown as key caps.

use rune::{Key, KeyEvent, KeyPlatform, Mods, PhysicalKeyCode, Shortcut};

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

/// Whether two hotkeys are the same keys, however they are spelled.
pub fn same(a: &str, b: &str, on: KeyPlatform) -> bool {
    matches!((Shortcut::parse_on(a, on), Shortcut::parse_on(b, on)), (Ok(a), Ok(b)) if a == b)
}

/// The hotkey a key press spells, for the recorder: `Err` says why it will not do. Hotkeys belong
/// to places on the keyboard, so `place` decides where the system tells it, not the letter typed.
/// Every hotkey has one spelling, and this is it.
pub fn record(ev: &KeyEvent, place: Option<PhysicalKeyCode>, on: KeyPlatform) -> Option<Result<String, &'static str>> {
    let key = place
        .and_then(|p| Shortcut::from_physical_key(p, Mods::NONE).ok())
        .map(|s| s.to_string())
        .or_else(|| name_of(&ev.key))?;
    let mac = on == KeyPlatform::Mac;
    let held = [
        (ev.mods.ctrl || (ev.mods.cmd && !mac), "ctrl+"),
        (ev.mods.alt, "alt+"),
        (ev.mods.shift, "shift+"),
        (ev.mods.logo || (ev.mods.cmd && mac), "super+"),
    ];
    let mods: String = held.iter().filter(|(on, _)| *on).map(|(_, name)| *name).collect();
    if mods.is_empty() || mods == "shift+" {
        return Some(Err("Add Ctrl, Alt or Super, so typing still works everywhere."));
    }
    let Ok(chord) = Shortcut::parse_on(&format!("{mods}{key}"), on) else {
        return Some(Err("A hotkey cannot use that key. Try a letter, a digit or an F key."));
    };
    let chord = chord.to_string();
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
        let press = |key, mods| record(&KeyEvent { key, mods }, None, KeyPlatform::Linux);
        assert!(press(Key::Text("a".into()), Mods { shift: true, ..Mods::NONE }).unwrap().is_err());
        assert_eq!(press(Key::Text(" ".into()), Mods { alt: true, ..Mods::NONE }), Some(Ok("alt+space".into())));
        assert!(press(Key::Command('c'), Mods { cmd: true, ctrl: true, ..Mods::NONE }).unwrap().is_err());
        assert!(press(Key::Text("é".into()), Mods { alt: true, ..Mods::NONE }).unwrap().is_err(), "no such place");
    }

    const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Mac, KeyPlatform::Linux, KeyPlatform::Windows];

    /// Every set of modifiers with a few keys, in every order and by every name: two hotkeys are
    /// the same exactly when they are the same keys.
    #[test]
    fn a_hotkey_is_its_keys_not_its_spelling() {
        for on in SYSTEMS {
            let primary = if on == KeyPlatform::Mac { 3 } else { 0 };
            let names: [Vec<&str>; 4] = std::array::from_fn(|i| {
                let own: &[&str] =
                    [&["ctrl", "Control"][..], &["alt", "OPTION"], &["shift"], &["super", "cmd", "win"]][i];
                own.iter().copied().chain((i == primary).then_some("mod")).collect()
            });
            // Each with the keys it stands for.
            let mut all: Vec<(String, (usize, usize))> = vec![];
            for held in 1..16usize {
                for (k, keys) in [&["e", "KeyE"][..], &["space"], &["enter", "return"], &["f5"]].iter().enumerate() {
                    for spelling in 0..6 {
                        let mut parts: Vec<&str> = (0..4)
                            .filter(|i| held >> i & 1 == 1)
                            .map(|i| names[i][spelling % names[i].len()])
                            .collect();
                        let n = parts.len();
                        parts.rotate_left(spelling % n);
                        if spelling > 2 {
                            parts.reverse();
                        }
                        parts.push(keys[spelling % keys.len()]);
                        all.push((parts.join(if spelling == 1 { " + " } else { "+" }), (held, k)));
                    }
                }
            }
            for (a, keys_a) in &all {
                for (b, keys_b) in &all {
                    assert_eq!(same(a, b, on), keys_a == keys_b, "{a} and {b} on {on:?}");
                }
            }
        }
    }

    /// Recorded, written to disk and read back, a hotkey is still the keys that were pressed, and
    /// already in the one spelling.
    #[test]
    fn a_recorded_hotkey_comes_back_as_pressed() {
        for on in SYSTEMS {
            let mac = on == KeyPlatform::Mac;
            for held in 0..16u8 {
                let [ctrl, alt, shift, logo] = std::array::from_fn(|i| held >> i & 1 == 1);
                let mods = Mods { ctrl, alt, shift, logo, cmd: if mac { logo } else { ctrl } };
                for (typed, place, name) in [
                    ("k", None, "k"),
                    (" ", None, "space"),
                    ("!", Some(PhysicalKeyCode::Digit1), "1"),
                    ("z", Some(PhysicalKeyCode::KeyY), "y"),
                    ("+", Some(PhysicalKeyCode::Equal), "equal"),
                ] {
                    let press = KeyEvent { key: Key::Text(typed.into()), mods };
                    let heard = record(&press, place, on).unwrap();
                    assert_eq!(heard.is_ok(), ctrl || alt || logo, "{held} {typed}");
                    let Ok(chord) = heard else { continue };
                    let mut kept = crate::api::Settings { hotkey: chord.clone(), ..Default::default() };
                    kept = serde_json::from_value(serde_json::to_value(&kept).unwrap()).unwrap();
                    let read = Shortcut::parse_on(&kept.hotkey, on).unwrap();
                    assert_eq!(read.to_string(), chord);
                    for (held, word) in [(ctrl, "ctrl"), (alt, "alt"), (shift, "shift"), (logo, "super")] {
                        assert_eq!(chord.split('+').any(|p| p == word), held, "{chord} on {on:?}");
                    }
                    assert_eq!(chord.rsplit('+').next(), Some(name));
                }
            }
        }
    }
}
