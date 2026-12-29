//! Where every key goes. The window hears a key before the focused field does; what this module
//! leaves alone reaches the field, so typing always works.

use crate::state::{Actions, HOLD_SECONDS, HoldStage, Page, State};
use crate::views::{self, list};
use rune::{Key, KeyEvent, Tx};

pub fn down(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !s.door.listens() {
        return true;
    }
    // A second Enter right after the one that closed the window is meant for nothing here.
    if !s.visible {
        return true;
    }
    s.touch(tx);
    let taken = route(s, ev, tx);
    crate::host::settle(s);
    taken
}

fn route(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // The hotkey recorder hears everything, even what means something elsewhere.
    match s.page() {
        Page::Settings(p) if p.recording.is_some() => return views::settings::record(s, ev, tx),
        Page::Welcome(p) if p.recording => return views::welcome::record(s, ev, tx),
        _ => {}
    }
    if s.hold.is_some() && hold(s, ev, tx) {
        return true;
    }
    if s.actions.is_some() {
        return actions(s, ev, tx);
    }
    let plain = !ev.mods.cmd && !ev.mods.alt && !ev.mods.shift;
    match &ev.key {
        Key::Escape => escape(s, tx),
        Key::Command('k') if !ev.mods.shift => open_actions(s, tx),
        Key::Command(',') => {
            if !matches!(s.page(), Page::Settings(_)) {
                s.open_view("settings", "", tx);
            }
        }
        Key::Command('w') => s.close(tx),
        // Nothing left to delete: the key means "back".
        Key::Backspace
            if plain && !tx.key_repeat() && s.stack.len() > 1 && s.list().is_some_and(|l| l.query.text.is_empty()) =>
        {
            return s.back(tx);
        }
        _ => return views::keys(s, ev, tx),
    }
    true
}

pub fn up(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    if ev.key != Key::Enter {
        return false;
    }
    let Some(h) = s.hold.as_mut().filter(|h| matches!(h.stage, HoldStage::Filling { .. })) else { return false };
    h.stage = HoldStage::Asked;
    list::pour(s, s.hold.as_ref());
    true
}

/// Whether holding a key is a fair thing to ask. Without it, a second press confirms.
pub fn can_hold(s: &State) -> bool {
    !s.screen_reader
}

fn hold(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let mut still = true;
    match ev.key {
        Key::Enter if tx.key_repeat() => return true,
        Key::Enter => {
            let until = tx.clock() + if can_hold(s) { HOLD_SECONDS } else { 0.0 };
            tx.wake_at(until);
            if let Some(h) = &mut s.hold {
                h.stage = HoldStage::Filling { until };
            }
        }
        Key::Escape => s.hold = None,
        // Anything else means the user has moved on, and the key does what it always does.
        _ => {
            s.hold = None;
            still = false;
        }
    }
    list::pour(s, s.hold.as_ref());
    still
}

/// Escape: put away a complaint, clear what was typed, go back, close.
fn escape(s: &mut State, tx: &mut Tx) {
    if s.toast.as_ref().is_some_and(|t| t.bad) {
        s.toast = None;
        return;
    }
    if let Some(list) = s.list_mut()
        && !list.query.text.is_empty()
    {
        crate::state::refill(&mut list.query, "");
        s.requery();
        return;
    }
    if !views::escape(s, tx) && !s.back(tx) {
        s.close(tx);
    }
}

pub fn open_actions(s: &mut State, tx: &mut Tx) {
    if list::later(s, list::Eager::Panel) {
        return;
    }
    let Some(row) = s.list().and_then(|l| l.row()).filter(|r| !r.actions.is_empty()).map(|r| r.id) else { return };
    s.actions = Some(Actions { row, ..Actions::default() });
    tx.focus_when_shown("actions-query", false);
}

pub fn close_actions(s: &mut State, tx: &mut Tx) {
    s.actions = None;
    tx.focus("query", false);
}

/// The actions that match what is typed in the panel, by their place in the row's own list.
pub fn found(s: &State) -> Vec<usize> {
    let (Some(row), Some(a)) = (s.list().and_then(|l| l.row()), &s.actions) else { return vec![] };
    let typed = a.query.text.trim().to_lowercase();
    row.actions.iter().enumerate().filter(|(_, x)| x.label.to_lowercase().contains(&typed)).map(|(i, _)| i).collect()
}

fn actions(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let found = found(s);
    let n = found.len();
    let Some(a) = &mut s.actions else { return false };
    let sel = a.sel.min(n.saturating_sub(1));
    match ev.key {
        Key::Escape | Key::Command('k') => close_actions(s, tx),
        Key::Down | Key::Command('n') => {
            if n > 0 {
                a.sel = (sel + 1) % n
            }
        }
        Key::Up | Key::Command('p') => {
            if n > 0 {
                a.sel = (sel + n - 1) % n
            }
        }
        Key::Enter => {
            if let Some(&nth) = found.get(sel)
                && !tx.key_repeat()
            {
                close_actions(s, tx);
                list::run(s, nth, tx);
            }
        }
        Key::Tab => {}
        // The row's shortcuts work with the panel open too.
        _ => {
            let hit = s.list().and_then(|l| l.row()).and_then(|r| {
                r.actions.iter().position(|a| crate::keys::Chord::parse(&a.shortcut).is_some_and(|c| c.matches(ev)))
            });
            let Some(nth) = hit else { return false };
            close_actions(s, tx);
            list::run(s, nth, tx);
        }
    }
    true
}
