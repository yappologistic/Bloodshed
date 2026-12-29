//! Plain notes that save themselves.

use crate::api::{self, Note};
use crate::desk::Slot;
use crate::look::{self, ink};
use crate::state::{Page, State, field};
use crate::ui;
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, text};
use serde_json::{Value, json};

const PAUSE: f64 = 0.6;

pub struct NotesPage {
    pub notes: Vec<Note>,
    pub sel: usize,
    pub body: TextEdit,
    /// When to save what has changed, on the app clock.
    due: Option<f64>,
    dirty: bool,
    /// Which note a save in flight belongs to, so a new one learns its key.
    saving: Option<usize>,
    /// The note deleted last, until the page closes.
    pub gone: Option<Note>,
    pub trouble: Option<String>,
}

impl NotesPage {
    pub fn unsaved(&self) -> bool {
        self.dirty
    }
    pub fn new(s: &mut State) -> Self {
        s.call(Slot::Notes, api::name::NOTE_LIST, json!({}));
        Self {
            notes: vec![],
            sel: 0,
            body: field(""),
            due: None,
            dirty: false,
            saving: None,
            gone: None,
            trouble: None,
        }
    }
    pub fn status(&self) -> String {
        if let Some(why) = &self.trouble {
            return format!("Not saved. {why}");
        }
        if self.dirty || self.saving.is_some() {
            "Saving".into()
        } else if self.notes.is_empty() {
            String::new()
        } else {
            "Saved".into()
        }
    }
}

fn page(s: &mut State) -> Option<&mut NotesPage> {
    if let Page::Notes(p) = s.page_mut() { Some(p) } else { None }
}

pub fn answer(s: &mut State, slot: Slot, value: Result<Value, String>, tx: &mut Tx) {
    let Some(p) = page(s) else {
        // The page closed while its last save was on the way.
        if let (Slot::NoteSaved, Err(why)) = (slot, value) {
            s.complain("The note was not saved", why, tx);
        }
        return;
    };
    match (slot, value) {
        (Slot::Notes, Ok(v)) => {
            p.notes = serde_json::from_value(v).unwrap_or_default();
            p.notes.sort_by_key(|n| std::cmp::Reverse(n.stamp));
            if p.notes.is_empty() || !p.body.text.is_empty() {
                p.notes.insert(0, Note { text: p.body.text.clone(), ..Note::default() });
            } else {
                p.body = field(&p.notes[0].text);
            }
            p.sel = 0;
        }
        (Slot::NoteSaved, Ok(v)) => {
            let at = p.saving.take();
            p.trouble = None;
            if let (Some(n), Some(key)) = (at.and_then(|i| p.notes.get_mut(i)), v.get("key").and_then(Value::as_str))
                && n.key.is_empty()
            {
                n.key = key.into();
            }
            // Typing went on while that save was out.
            if p.dirty {
                save(s);
            }
        }
        (_, Err(why)) => {
            p.saving = None;
            p.trouble = Some(why);
        }
        _ => {}
    }
}

fn typed(s: &mut State, tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    if p.notes.is_empty() {
        p.notes.push(Note::default());
    }
    let at = tx.clock() + PAUSE;
    (p.dirty, p.due) = (true, Some(at));
    if let Some(n) = p.notes.get_mut(p.sel) {
        n.text = p.body.text.clone();
    }
    tx.wake_at(at);
}

pub fn tick(s: &mut State, now: f64, _: &mut Tx) -> bool {
    if !page(s).is_some_and(|p| p.due.is_some_and(|d| d <= now)) {
        return false;
    }
    save(s);
    true
}

/// Sends the open note to disk. One save at a time, so two never race for a new note's key.
pub fn save(s: &mut State) {
    let Some(p) = page(s) else { return };
    p.due = None;
    if !p.dirty || p.saving.is_some() {
        return;
    }
    let Some(n) = p.notes.get_mut(p.sel) else { return };
    n.stamp = crate::clock::unix_ms();
    p.dirty = false;
    if n.key.is_empty() && n.text.trim().is_empty() {
        return;
    }
    p.saving = Some(p.sel);
    let note = n.clone();
    s.call(Slot::NoteSaved, api::name::NOTE_SAVE, serde_json::to_value(note).expect("plain data"));
}

fn open(s: &mut State, to: usize, tx: &mut Tx) {
    // A save in flight still names a note by its place: switch after it.
    save(s);
    let Some(p) = page(s) else { return };
    if to >= p.notes.len() {
        return;
    }
    p.sel = to;
    p.body = field(&p.notes[to].text);
    tx.scroll_into_view_in("notes-list", format!("note-{to}"));
    tx.focus("note-body", false);
}

fn put_first(s: &mut State, note: Note, tx: &mut Tx) {
    save(s);
    let Some(p) = page(s) else { return };
    p.notes.insert(0, note);
    p.saving = p.saving.map(|i| i + 1);
    p.sel = 0;
    p.body = field(&p.notes[0].text);
    tx.focus("note-body", false);
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = page(s) else { return false };
    let (n, sel) = (p.notes.len(), p.sel);
    match ev.key {
        Key::Command('n') => {
            if p.notes.get(sel).is_none_or(|n| !n.text.is_empty()) {
                put_first(s, Note::default(), tx);
            }
        }
        Key::Command('s') => save(s),
        Key::Command('d') => {
            if p.saving.is_some() || n == 0 {
                return true;
            }
            let gone = p.notes.remove(sel);
            (p.dirty, p.due) = (false, None);
            if p.notes.is_empty() {
                p.notes.push(Note::default());
            }
            p.sel = sel.min(p.notes.len() - 1);
            p.body = field(&p.notes[p.sel].text);
            let key = gone.key.clone();
            p.gone = Some(gone);
            if !key.is_empty() {
                s.call(Slot::Quiet, api::name::NOTE_DELETE, json!({ "key": key }));
            }
            s.tell("Note deleted.", "Ctrl Shift Z brings it back.", tx);
        }
        Key::Command('z' | 'Z') if ev.mods.shift && p.gone.is_some() => {
            let mut note = p.gone.take().unwrap();
            note.key.clear();
            put_first(s, note, tx);
            if let Some(p) = page(s) {
                p.dirty = true;
            }
            save(s);
        }
        Key::Down if ev.mods.alt && sel + 1 < n => open(s, sel + 1, tx),
        Key::Up if ev.mods.alt && sel > 0 => open(s, sel - 1, tx),
        _ => return false,
    }
    true
}

pub fn draw(p: &NotesPage) -> El {
    let mut list = col()
        .key("notes-list")
        .role("listbox")
        .label("Notes")
        .w(230.0)
        .h_full()
        .padding(8.0)
        .gap(1.0)
        .scroll(ScrollSpec::default());
    let now = crate::clock::unix_ms();
    for (i, n) in p.notes.iter().enumerate() {
        let on = i == p.sel;
        let title = n
            .text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map_or("New note".to_owned(), |l| ui::clip_text(l, 60));
        list = list.child(
            look::cell(
                col()
                    .w_full()
                    .h(50.0)
                    .px(12.0)
                    .py(7.0)
                    .gap(1.0)
                    .child(text(title.clone()).font(look::TITLE).color(ink().bone).truncate())
                    .child(
                        text(if n.stamp == 0 { "Not saved yet".into() } else { crate::clock::ago(n.stamp, now) })
                            .font(look::NOTE)
                            .color(look::faint(on)),
                    ),
                on,
            )
            .key(format!("note-{i}"))
            .role("option")
            .a11y_selected(on)
            .label(title)
            .on_press(move |s: &mut State, tx: &mut Tx| open(s, i, tx)),
        );
    }
    look::split(
        list,
        col().w_full().h_full().padding(14.0).child(ui::area(
            "note-body",
            "Note",
            "Write something. It saves itself.",
            &p.body,
            |s| page(s).map(|p| &mut p.body),
            typed,
        )),
    )
}
