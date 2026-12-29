//! The hosts file as a list of names and addresses. Reading is free; saving asks for admin rights.

use crate::api::{self, HostRow};
use crate::desk::{News, Slot};
use crate::files::{self, Outcome};
use crate::look::{self, Press, ink};
use crate::state::{Page, State, field};
use crate::ui;
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, text};
use serde_json::{Value, json};

pub struct HostsPage {
    pub rows: Vec<HostRow>,
    pub sel: usize,
    /// The entry open for editing: address, names, comment.
    pub edit: Option<[TextEdit; 3]>,
    pub trouble: Option<String>,
    pub loaded: bool,
    changed: bool,
    warned: bool,
    /// The entries on their way to disk.
    saving: Option<Vec<HostRow>>,
}

impl HostsPage {
    pub fn new(s: &mut State) -> Self {
        s.desk.deed(|_| Some(News::Files(Outcome::Hosts(files::read_hosts()))));
        Self {
            rows: vec![],
            sel: 0,
            edit: None,
            trouble: None,
            loaded: false,
            changed: false,
            warned: false,
            saving: None,
        }
    }
    /// The entries, by their place in the file. Comment lines and blanks stay in the file unseen.
    fn shown(&self) -> Vec<usize> {
        (0..self.rows.len()).filter(|&i| self.rows[i].raw.is_none()).collect()
    }
    pub fn status(&self) -> String {
        if self.saving.is_some() {
            "Waiting for admin rights".into()
        } else if self.changed {
            "Not saved yet. Saving asks for admin rights.".into()
        } else {
            files::hosts_path().display().to_string()
        }
    }
    pub fn escape(&mut self) -> Option<(&'static str, &'static str)> {
        if self.edit.take().is_some() {
            // A new entry without a name is none, and would keep the others from being saved.
            if let Some(&i) = self.shown().get(self.sel)
                && self.rows[i].names.is_empty()
            {
                self.rows.remove(i);
                self.sel = self.shown().len().saturating_sub(1);
            }
            return Some(("Edit left out", ""));
        }
        if !self.changed || self.warned {
            return None;
        }
        self.warned = true;
        Some(("Not saved.", "Press Esc again to leave anyway, or Ctrl S to save."))
    }
}

fn page(s: &mut State) -> Option<&mut HostsPage> {
    // Also with another page over it, or what comes in meanwhile is lost.
    s.stack.iter_mut().rev().find_map(|p| if let Page::Hosts(p) = p { Some(&mut **p) } else { None })
}

pub fn loaded(s: &mut State, text: Result<String, String>) {
    match text {
        Ok(text) => {
            s.call(Slot::HostsRead, api::name::HOSTS_PARSE, json!({ "text": text }));
        }
        Err(why) => {
            if let Some(p) = page(s) {
                p.trouble = Some(why);
            }
        }
    }
}

pub fn answer(s: &mut State, slot: Slot, value: Result<Value, String>, tx: &mut Tx) {
    match (slot, value) {
        (Slot::HostsRead, value) => {
            if let Some(p) = page(s) {
                match value.and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())) {
                    Ok(rows) => (p.rows, p.loaded) = (rows, true),
                    Err(why) => p.trouble = Some(why),
                }
            }
        }
        (_, Ok(v)) => {
            let text = v.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
            // An empty file would cut the machine off from itself. Something went wrong upstream.
            if text.trim().is_empty() {
                if let Some(p) = page(s) {
                    p.saving = None;
                }
                return s.complain("Nothing was saved", "The new file came out empty.", tx);
            }
            s.desk.long(move |os, tell| {
                tell(News::Files(Outcome::HostsSaved(
                    files::write_hosts(&text, &os.paths().data).map(|p| p.display().to_string()),
                )))
            });
        }
        (_, Err(why)) => {
            if let Some(p) = page(s) {
                p.saving = None;
            }
            s.complain("Nothing was saved", why, tx);
        }
    }
}

pub fn saved(s: &mut State, done: Result<String, String>, tx: &mut Tx) {
    if let Some(p) = page(s) {
        let sent = p.saving.take();
        if done.is_ok() {
            // The prompt for admin rights may have stood there for a while.
            p.changed = sent.is_some_and(|rows| rows != p.rows);
        }
    }
    match done {
        Ok(backup) => s.tell("Hosts file saved", format!("The old one is in {backup}"), tx),
        Err(why) => s.complain("Nothing was saved", why, tx),
    }
}

fn save(s: &mut State, tx: &mut Tx) {
    if !close_edit(s, tx) {
        return;
    }
    let Some(p) = page(s).filter(|p| p.changed && p.saving.is_none()) else { return };
    let rows = p.rows.clone();
    p.saving = Some(rows.clone());
    s.call(Slot::HostsText, api::name::HOSTS_WRITE, json!({ "rows": rows }));
}

fn open_edit(s: &mut State, tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    let Some(r) = p.shown().get(p.sel).map(|&i| &p.rows[i]) else { return };
    p.edit = Some([field(&r.ip), field(&r.names), field(&r.comment)]);
    tx.focus_when_shown("host-ip", false);
}

/// Takes the edit into the list. False, with a reason on screen, if it is not a usable entry.
fn close_edit(s: &mut State, tx: &mut Tx) -> bool {
    let Some(p) = page(s) else { return false };
    let Some(edit) = &p.edit else { return true };
    let [ip, names, comment] = edit.each_ref().map(|e| e.text.trim().to_owned());
    let why = if ip.parse::<std::net::IpAddr>().is_err() {
        Some(("That address does not look right", "Use one such as 127.0.0.1 or ::1."))
    } else if names.is_empty()
        || !names.split_whitespace().all(|n| n.chars().all(|c| c.is_alphanumeric() || "-._".contains(c)))
    {
        Some(("That name does not look right", "Letters, digits, dots and dashes, with spaces between names."))
    } else {
        None
    };
    if let Some((what, why)) = why {
        s.complain(what, why, tx);
        return false;
    }
    if let Some(&i) = p.shown().get(p.sel) {
        let row = HostRow {
            on: p.rows[i].on,
            ip,
            names: names.split_whitespace().collect::<Vec<_>>().join(" "),
            comment,
            raw: None,
        };
        if p.rows[i] != row {
            p.rows[i] = row;
            (p.changed, p.warned) = (true, false);
        }
    }
    p.edit = None;
    tx.focus("hosts-list", false);
    true
}

fn add(s: &mut State, tx: &mut Tx) {
    if !close_edit(s, tx) {
        return;
    }
    let Some(p) = page(s).filter(|p| p.loaded) else { return };
    p.rows.push(HostRow { on: true, ip: "127.0.0.1".into(), ..HostRow::default() });
    p.sel = p.shown().len() - 1;
    open_edit(s, tx);
    tx.focus_when_shown("host-names", false);
}

fn flip(s: &mut State, at: usize) {
    if let Some(p) = page(s)
        && let Some(&i) = p.shown().get(at)
    {
        p.rows[i].on = !p.rows[i].on;
        (p.changed, p.warned) = (true, false);
    }
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = page(s) else { return false };
    let (n, editing) = (p.shown().len(), p.edit.is_some());
    match &ev.key {
        Key::Command('s') => save(s, tx),
        Key::Command('n') => add(s, tx),
        Key::Enter if !tx.key_repeat() => {
            if editing {
                close_edit(s, tx);
            } else {
                open_edit(s, tx);
            }
        }
        Key::Down if !editing && n > 0 => {
            p.sel = (p.sel + 1).min(n - 1);
            tx.scroll_into_view_in("hosts-list", format!("host-{}", p.sel));
        }
        Key::Up if !editing => {
            p.sel = p.sel.saturating_sub(1);
            tx.scroll_into_view_in("hosts-list", format!("host-{}", p.sel));
        }
        Key::Text(t) if t == " " && !editing => {
            let at = p.sel;
            flip(s, at);
        }
        Key::Delete if !editing => {
            if let Some(&i) = p.shown().get(p.sel) {
                p.rows.remove(i);
                (p.changed, p.warned, p.sel) = (true, false, p.sel.min(n.saturating_sub(2)));
            }
        }
        _ => return false,
    }
    true
}

pub fn draw(p: &HostsPage) -> El {
    if let Some(why) = &p.trouble {
        return ui::notice("warning", "The hosts file cannot be read", why);
    }
    if !p.loaded {
        return el();
    }
    let shown = p.shown();
    if shown.is_empty() {
        return ui::notice("hosts", "No entries yet", "Press Ctrl N to point a name at an address.");
    }
    let mut list = col()
        .key("hosts-list")
        .role("listbox")
        .label("Entries")
        .focusable(true)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(10.0)
        .gap(1.0)
        .scroll(ScrollSpec::default());
    for (at, &i) in shown.iter().enumerate() {
        let (r, on) = (&p.rows[i], at == p.sel);
        if on && let Some([ip, names, comment]) = &p.edit {
            let part = |key, name: &str, hint: &str, e: &TextEdit, k: usize, w: f32| {
                look::field(ui::input(
                    key,
                    name,
                    hint,
                    e,
                    move |s| page(s).and_then(|p| p.edit.as_mut()).map(|e| &mut e[k]),
                    |_, _| {},
                ))
                .w(w)
            };
            list = list.child(
                row()
                    .key("host-edit")
                    .w_full()
                    .h(44.0)
                    .px(8.0)
                    .gap(8.0)
                    .items_center()
                    .child(part("host-ip", "Address", "127.0.0.1", ip, 0, 180.0))
                    .child(part("host-names", "Names", "app.test", names, 1, 290.0))
                    .child(part("host-comment", "Note", "Note", comment, 2, 180.0))
                    .child(ui::button("host-done", "Done", Press::Main, |s, tx| {
                        close_edit(s, tx);
                    })),
            );
            continue;
        }
        let tint = if r.on { ink().bone } else { look::faint(on) };
        list = list.child(
            look::cell(
                row()
                    .w_full()
                    .h(40.0)
                    .px(14.0)
                    .gap(14.0)
                    .items_center()
                    .child(
                        look::switch(&format!("host-{at}"), r.on)
                            .key(format!("host-on-{at}"))
                            .role("switch")
                            .label(format!("{} on", r.names))
                            .checked(r.on)
                            .on_press(move |s: &mut State, _: &mut Tx| flip(s, at)),
                    )
                    .child(text(r.ip.clone()).font(look::MONO).color(tint).w(150.0).truncate())
                    .child(text(r.names.clone()).font(look::TITLE).color(tint).shrink().truncate())
                    .child(
                        text(r.comment.clone())
                            .font(look::NOTE)
                            .color(look::faint(on))
                            .grow(1.0)
                            .align(rune::Align::End)
                            .truncate(),
                    ),
                on,
            )
            .key(format!("host-{at}"))
            .role("option")
            .a11y_selected(on)
            .label(format!("{} at {}, {}", r.names, r.ip, if r.on { "on" } else { "off" }))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if page(s).is_some_and(|p| p.sel == at && p.edit.is_none()) {
                    open_edit(s, tx);
                } else if close_edit(s, tx)
                    && let Some(p) = page(s)
                {
                    p.sel = at;
                }
            }),
        );
    }
    col().w_full().h_full().child(list)
}
