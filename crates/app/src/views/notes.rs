//! Plain notes that save themselves.

use crate::api::{self, Note};
use crate::desk::{News, Slot};
use crate::host::Ask;
use crate::look::{self, ink};
use crate::state::{Page, State, field, refill};
use crate::ui;
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, text};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// How long after the last letter a note is saved, and how long after a failed save it is tried again.
const PAUSE: f64 = 0.6;
const AGAIN: f64 = 5.0;
/// How long a quit waits for the disk before a second one goes ahead without it.
const LEAVE: f64 = 5.0;

pub struct NotesPage {
    pub notes: Vec<Note>,
    pub sel: usize,
    pub body: TextEdit,
    /// The note deleted last, until the page closes.
    pub gone: Option<Note>,
}

/// What was typed and is not known to be on disk. It outlives the page it was typed on.
#[derive(Default)]
pub struct Unsaved {
    /// The newest text of each note, the oldest change first.
    waiting: Vec<Note>,
    /// On its way to disk. One at a time, so two never race for a new note's key.
    out: Option<Note>,
    /// When to save, on the app clock.
    due: Option<f64>,
    /// Names notes that have no key yet.
    ids: u64,
    pub trouble: Option<String>,
    leave: Leave,
}

/// Somebody wants to quit.
#[derive(Clone, Copy, Default, PartialEq)]
enum Leave {
    #[default]
    No,
    /// As soon as everything is on disk. If that takes until then, the next one goes at once.
    Saved(f64),
    /// The save failed, and the page says so. Whoever quits again means it.
    Told,
}

impl Unsaved {
    /// Every text that is not known to be on disk.
    #[cfg(test)]
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.waiting.iter().chain(&self.out).map(|n| n.text.as_str())
    }
    /// Whether whoever quits now has been told that something is not saved, or waited for it in vain.
    #[cfg(test)]
    pub fn warned(&self, now: f64) -> bool {
        self.leave == Leave::Told || matches!(self.leave, Leave::Saved(until) if until <= now)
    }
    pub fn any(&self) -> bool {
        self.out.is_some() || !self.waiting.is_empty()
    }
    fn id(&mut self) -> u64 {
        self.ids += 1;
        self.ids
    }
    fn keep(&mut self, note: Note) {
        match self.waiting.iter_mut().find(|n| n.id == note.id) {
            Some(old) => *old = note,
            None => self.waiting.push(note),
        }
    }
}

impl NotesPage {
    pub fn new(s: &mut State) -> Self {
        s.call(Slot::Notes, api::name::NOTE_LIST, json!({}));
        Self { notes: vec![], sel: 0, body: field(""), gone: None }
    }
    pub fn status(&self, unsaved: &Unsaved) -> String {
        if let Some(why) = &unsaved.trouble {
            return format!("Not saved. {why}");
        }
        if unsaved.any() {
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
    match (slot, value) {
        (Slot::Notes, Ok(v)) => listed(s, serde_json::from_value(v).unwrap_or_default()),
        (Slot::Notes, Err(why)) => s.complain("The notes did not open", why, tx),
        (Slot::NoteSaved, Ok(v)) => {
            arrived(s, &v);
            s.unsaved.trouble = None;
            // Something else waited for this save to end.
            if s.unsaved.due.is_none() {
                save(s);
            }
            match s.unsaved.leave {
                Leave::Saved(_) if !s.unsaved.any() => s.host.ask(Ask::Quit),
                Leave::Told => s.unsaved.leave = Leave::No,
                _ => {}
            }
        }
        (Slot::NoteSaved, Err(why)) => {
            let u = &mut s.unsaved;
            if let Some(note) = u.out.take()
                && !u.waiting.iter().any(|n| n.id == note.id)
            {
                // Behind the others, so that it does not hold them up.
                u.waiting.push(note);
            }
            let again = *u.due.get_or_insert(tx.clock() + AGAIN);
            tx.wake_at(again);
            let news = u.trouble.replace(why.clone()).is_none();
            if matches!(u.leave, Leave::Saved(_)) {
                u.leave = Leave::Told;
                s.show(None, tx);
                if page(s).is_none() {
                    s.open_view("notes", "", tx);
                }
                s.complain("A note is not saved", "Quit again to leave without it.", tx);
            } else if news && page(s).is_none() {
                s.complain("A note is not saved", why, tx);
            }
        }
        _ => {}
    }
}

/// The save on its way ended well. A new note has its key now, wherever it is.
fn arrived(s: &mut State, answer: &Value) {
    let Some(done) = s.unsaved.out.take() else { return };
    let Some(key) = answer.get("key").and_then(Value::as_str) else { return };
    let pages = s.stack.iter_mut().filter_map(|p| if let Page::Notes(p) = p { Some(p) } else { None });
    let all = pages.flat_map(|p| &mut p.notes).chain(&mut s.unsaved.waiting);
    all.filter(|n| n.id == done.id).for_each(|n| n.key = key.into());
}

/// The notes on disk, with everything typed since in its place.
fn listed(s: &mut State, mut notes: Vec<Note>) {
    notes.sort_by_key(|n| std::cmp::Reverse(n.stamp));
    let u = &mut s.unsaved;
    notes.iter_mut().for_each(|n| n.id = u.id());
    for own in u.out.iter().chain(&u.waiting) {
        match notes.iter_mut().find(|n| n.id == own.id || (!own.key.is_empty() && n.key == own.key)) {
            Some(n) => *n = own.clone(),
            None => notes.insert(0, own.clone()),
        }
    }
    // Another page may lie on top while the answer comes. There is one of these at most.
    let Some(p) = s.stack.iter_mut().find_map(|p| if let Page::Notes(p) = p { Some(p) } else { None }) else { return };
    let open = p.notes.get(p.sel).map(|n| n.id);
    p.sel = notes.iter().position(|n| Some(n.id) == open).unwrap_or(0);
    p.notes = notes;
    if p.notes.is_empty() {
        put_blank(s);
    } else if open.is_none() {
        refill(&mut p.body, &p.notes[0].text);
    }
}

fn typed(s: &mut State, tx: &mut Tx) {
    let id = s.unsaved.id();
    let Some(p) = page(s) else { return };
    // The list of notes is not here yet.
    if p.notes.is_empty() {
        p.notes.push(Note { id, ..Note::default() });
    }
    let text = p.body.text.clone();
    let Some(n) = p.notes.get_mut(p.sel) else { return };
    n.text = text;
    let note = n.clone();
    keep(s, note, tx);
}
fn keep(s: &mut State, note: Note, tx: &mut Tx) {
    let at = tx.clock() + PAUSE;
    s.unsaved.keep(note);
    s.unsaved.due = Some(at);
    if s.unsaved.leave == Leave::Told {
        s.unsaved.leave = Leave::No;
    }
    tx.wake_at(at);
}

pub fn tick(s: &mut State, now: f64, _: &mut Tx) -> bool {
    if s.unsaved.due.is_none_or(|d| d > now) {
        return false;
    }
    save(s);
    true
}

/// Sends what was typed to disk, now if nothing is on its way there, else right after it.
pub fn save(s: &mut State) {
    let u = &mut s.unsaved;
    u.due = None;
    if u.out.is_some() {
        return;
    }
    // A new note without a word in it is no note.
    u.waiting.retain(|n| !(n.key.is_empty() && n.text.trim().is_empty()));
    if u.waiting.is_empty() {
        return;
    }
    let mut note = u.waiting.remove(0);
    note.stamp = crate::clock::unix_ms();
    u.out = Some(note.clone());
    if let Some(n) = page(s).and_then(|p| p.notes.iter_mut().find(|n| n.id == note.id)) {
        n.stamp = note.stamp;
    }
    s.call(Slot::NoteSaved, api::name::NOTE_SAVE, serde_json::to_value(note).expect("plain data"));
}

/// Quits once everything typed is on disk.
pub fn quit(s: &mut State, now: f64) {
    save(s);
    match s.unsaved.leave {
        _ if !s.unsaved.any() => s.host.ask(Ask::Quit),
        Leave::No => s.unsaved.leave = Leave::Saved(now + LEAVE),
        Leave::Saved(until) if now < until => {}
        _ => s.host.ask(Ask::Quit),
    }
}

/// The program ends now, whoever wants it: the last chance to reach the disk.
pub fn last_words(s: &mut State, patience: Duration) {
    let until = Instant::now() + patience;
    save(s);
    while s.unsaved.out.is_some()
        && let Some(news) = s.desk.wait(until)
    {
        if let News::Reply { slot: Slot::NoteSaved, value, .. } = news {
            let Ok(value) = value else { return };
            arrived(s, &value);
            save(s);
        }
    }
}

fn open(s: &mut State, to: usize, tx: &mut Tx) {
    save(s);
    let Some(p) = page(s) else { return };
    if to >= p.notes.len() {
        return;
    }
    p.sel = to;
    refill(&mut p.body, &p.notes[to].text);
    tx.scroll_into_view_in("notes-list", format!("note-{to}"));
    tx.focus("note-body", false);
}

fn put_blank(s: &mut State) {
    let id = s.unsaved.id();
    put_first(s, Note { id, ..Note::default() });
}
fn put_first(s: &mut State, note: Note) {
    let Some(p) = page(s) else { return };
    let text = note.text.clone();
    p.notes.insert(0, note);
    p.sel = 0;
    if p.body.text != text {
        refill(&mut p.body, &text);
    }
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = page(s) else { return false };
    let (n, sel) = (p.notes.len(), p.sel);
    match ev.key {
        Key::Command('n') => {
            if p.notes.get(sel).is_none_or(|n| !n.text.is_empty()) {
                save(s);
                put_blank(s);
                tx.focus("note-body", false);
            }
        }
        Key::Command('s') => save(s),
        Key::Command('d') => {
            let Some(id) = p.notes.get(sel).map(|n| n.id) else { return true };
            // Its key is on the way. Without it the note would come back.
            if s.unsaved.out.as_ref().is_some_and(|n| n.id == id) {
                return true;
            }
            s.unsaved.waiting.retain(|n| n.id != id);
            let Some(p) = page(s) else { return true };
            let gone = p.notes.remove(sel);
            p.sel = sel.min(p.notes.len().saturating_sub(1));
            refill(&mut p.body, p.notes.get(p.sel).map_or("", |n| &n.text));
            let key = gone.key.clone();
            p.gone = Some(gone);
            if p.notes.is_empty() {
                put_blank(s);
            }
            if !key.is_empty() {
                s.call(Slot::Quiet, api::name::NOTE_DELETE, json!({ "key": key }));
            }
            s.tell("Note deleted.", "Ctrl Shift Z brings it back.", tx);
        }
        Key::Command('z' | 'Z') if ev.mods.shift && p.gone.is_some() => {
            let gone = p.gone.take().unwrap();
            let note = Note { key: String::new(), id: s.unsaved.id(), ..gone };
            put_first(s, note.clone());
            tx.focus("note-body", false);
            keep(s, note, tx);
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
