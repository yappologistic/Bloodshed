//! One module per page. This file is the switchboard between them and the window.

pub mod about;
pub mod color;
pub mod form;
pub mod hosts;
pub mod list;
pub mod notes;
pub mod qr;
pub mod rename;
pub mod resize;
pub mod settings;
pub mod text;
pub mod timers;
pub mod welcome;
pub mod zones;

use crate::desk::Slot;
use crate::state::{Page, State};
use rune::{Cx, El, KeyEvent, Tx};
use serde_json::Value;

pub fn draw(s: &State, cx: &mut Cx<State>) -> El {
    match s.page() {
        Page::List(p) => list::draw(s, p, cx),
        Page::Form(p) => form::draw(p),
        Page::Zones(p) => zones::draw(s, p),
        Page::Text(p) => text::draw(p),
        Page::Qr(p) => qr::draw(p),
        Page::Color(p) => color::draw(s, p),
        Page::Rename(p) => rename::draw(p),
        Page::Resize(p) => resize::draw(p),
        Page::Hosts(p) => hosts::draw(p),
        Page::Notes(p) => notes::draw(p),
        Page::Timers(q) => timers::draw(s, q),
        Page::Settings(p) => settings::draw(s, p),
        Page::Welcome(p) => welcome::draw(s, p),
        Page::About => about::draw(),
    }
}

pub fn title(s: &State) -> String {
    match s.page() {
        Page::List(p) => p.title(),
        Page::Form(p) => p.title(),
        Page::Zones(_) => "Window zones",
        Page::Text(p) => return p.title(),
        Page::Qr(_) => "QR code",
        Page::Color(_) => "Colours",
        Page::Rename(_) => "Rename files",
        Page::Resize(_) => "Resize images",
        Page::Hosts(_) => "Hosts file",
        Page::Notes(_) => "Notes",
        Page::Timers(_) => "Timers",
        Page::Settings(_) => "Settings",
        Page::Welcome(_) => "Welcome",
        Page::About => "About",
    }
    .into()
}

/// The quiet line at the bottom left.
pub fn status(s: &State) -> String {
    match s.page() {
        Page::List(p) => p.status(),
        Page::Form(p) => p.status(),
        Page::Rename(p) => p.status(),
        Page::Resize(p) => p.status(),
        Page::Hosts(p) => p.status(),
        Page::Notes(p) => p.status(&s.unsaved),
        Page::Text(p) => p.status(),
        Page::Zones(p) => p.status(s),
        _ => String::new(),
    }
}

/// What the keys do here, for the bottom right. The last one matters most.
pub fn hints(s: &State) -> Vec<(String, &'static str)> {
    let all: Vec<(&str, &'static str)> = match s.page() {
        Page::List(p) => return p.hints(),
        Page::Form(_) => vec![("Save", "ctrl+enter")],
        Page::Zones(_) => vec![("Add zone", "ctrl+n"), ("Move window here", "enter")],
        Page::Text(p) => p.hints(),
        Page::Qr(_) => vec![("Save as image", "ctrl+s"), ("Copy image", "ctrl+enter")],
        Page::Color(_) => vec![("Pick from screen", "ctrl+e"), ("Copy", "enter")],
        Page::Rename(p) => p.hints(),
        Page::Resize(_) => vec![("Choose images", "ctrl+o"), ("Resize", "ctrl+enter")],
        Page::Hosts(_) => vec![("Add", "ctrl+n"), ("On or off", "space"), ("Save", "ctrl+s")],
        Page::Notes(_) => vec![("Delete", "ctrl+d"), ("New note", "ctrl+n")],
        Page::Timers(q) => timers::hints(s, q),
        Page::Settings(_) | Page::About => vec![("Back", "escape")],
        Page::Welcome(p) => p.hints(),
    };
    all.into_iter().map(|(l, c)| (l.to_owned(), c)).collect()
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match s.page() {
        Page::List(_) => list::keys(s, ev, tx),
        Page::Form(_) => form::keys(s, ev, tx),
        Page::Zones(_) => zones::keys(s, ev, tx),
        Page::Text(_) => text::keys(s, ev, tx),
        Page::Qr(_) => qr::keys(s, ev, tx),
        Page::Color(_) => color::keys(s, ev, tx),
        Page::Rename(_) => rename::keys(s, ev, tx),
        Page::Resize(_) => resize::keys(s, ev, tx),
        Page::Hosts(_) => hosts::keys(s, ev, tx),
        Page::Notes(_) => notes::keys(s, ev, tx),
        Page::Timers(_) => timers::keys(s, ev, tx),
        Page::Settings(_) => settings::keys(s, ev, tx),
        Page::Welcome(_) => welcome::keys(s, ev, tx),
        Page::About => false,
    }
}

/// Lets a page use Escape for itself. True if it did.
pub fn escape(s: &mut State, tx: &mut Tx) -> bool {
    match s.page_mut() {
        Page::Form(p) => p.escape().is_some_and(|(title, body)| {
            s.tell(title, body, tx);
            true
        }),
        Page::Hosts(p) => p.escape().is_some_and(|(title, body)| {
            s.tell(title, body, tx);
            true
        }),
        Page::Timers(q) if !q.text.is_empty() => {
            crate::state::refill(q, "");
            true
        }
        Page::Color(p) if !p.query.text.is_empty() => {
            crate::state::refill(&mut p.query, "");
            color::ask(s);
            true
        }
        Page::Welcome(_) => {
            welcome::finish(s, tx);
            true
        }
        Page::Settings(_) => settings::escape(s),
        _ => false,
    }
}

/// The field at the top changed.
pub fn typed(s: &mut State, tx: &mut Tx) {
    match s.page() {
        Page::List(l) => {
            s.omens.typed(&l.query.text, &s.heart);
            s.requery();
        }
        Page::Color(_) => color::ask(s),
        _ => {}
    }
    s.hold = None;
    let _ = tx;
}

/// A page is about to close.
pub fn leaving(s: &mut State, _tx: &mut Tx) {
    if let Page::Notes(_) = s.page() {
        notes::save(s);
    }
}

/// Time passed. True if something on screen changed.
pub fn tick(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    timers::tick(s, tx) | notes::tick(s, now, tx)
}

/// An answer to a [`State::call`]. Pages that are gone let theirs fall.
pub fn answer(s: &mut State, slot: Slot, seq: u64, value: Result<Value, String>, tx: &mut Tx) {
    match slot {
        Slot::Settings | Slot::SettingsSaved | Slot::Exported | Slot::Imported => settings::answer(s, slot, value, tx),
        Slot::Problems => {
            s.problems = value.ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            if let Some(first) = s.problems.first().cloned() {
                s.complain("Something needs a look", first, tx);
            }
        }
        Slot::Commands => {
            if let Ok(commands) = read(value) {
                s.commands = commands;
            }
        }
        Slot::Detail => list::detail_came(s, seq, read(value)),
        Slot::PasteClip | Slot::CopyClip => match read(value) {
            Ok(clip) => crate::clip::fetched(s, clip, matches!(slot, Slot::PasteClip), tx),
            Err(why) => s.complain("Could not get that back", why, tx),
        },
        Slot::Form | Slot::FormSaved => form::answer(s, slot, value, tx),
        Slot::Notes | Slot::NoteSaved => notes::answer(s, slot, value, tx),
        Slot::TextTools | Slot::TextOutput => text::answer(s, slot, seq, value, tx),
        Slot::Qr => qr::answer(s, seq, read(value)),
        Slot::Formats => color::answer(s, seq, read(value)),
        Slot::RenamePlan => rename::answer(s, seq, read(value)),
        Slot::HostsRead | Slot::HostsText => hosts::answer(s, slot, value, tx),
        Slot::Quiet => {
            if let Err(why) = value {
                s.complain("That did not work", why, tx);
            }
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(value: Result<Value, String>) -> Result<T, String> {
    serde_json::from_value(value?).map_err(|e| format!("The engine sent something unreadable: {e}"))
}

pub fn files(s: &mut State, outcome: crate::files::Outcome, tx: &mut Tx) {
    use crate::files::Outcome::*;
    match outcome {
        Images(found, skipped) => resize::images(s, found, skipped, tx),
        Resized { done, folder, failed } => resize::done(s, done, folder, failed, tx),
        Renamed { pairs, undone, result } => rename::done(s, pairs, undone, result, tx),
        Hosts(text) => hosts::loaded(s, text),
        HostsSaved(done) => hosts::saved(s, done, tx),
    }
}
