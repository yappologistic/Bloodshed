//! Root search and every page that is a list: files, clipboard, windows, processes, snippets,
//! quicklinks and commands. Emoji share the state and draw as a grid.

use crate::api::{self, Clip};
use crate::desk::Slot;
use crate::look::{self, Fill, Pool, ink};
use crate::state::{Hold, HoldStage, State};
use crate::ui;
use bloodshed_engine::{Results, Row, RowKind, Scope};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, spacer, text};
use std::rc::Rc;

pub const ROW: f32 = 44.0;
pub const HEAD: f32 = 30.0;
const GAP: f32 = 8.0;
const CHAIN: f32 = 84.0;
/// How far the list fades out where more of it is hidden.
const FADE: f32 = 30.0;
const PAD: f32 = 4.0;
pub const EMOJI_COLUMNS: usize = 10;

pub struct ListPage {
    pub scope: Scope,
    pub query: TextEdit,
    pub rows: Rc<Vec<Row>>,
    /// Headings and rows in drawing order.
    items: Rc<Vec<Item>>,
    /// Where each row starts, from the top of the list.
    tops: Vec<f32>,
    height: f32,
    pub sel: usize,
    /// The question last asked and the one `rows` answer.
    pub asked: u64,
    pub shown: u64,
    /// The text `rows` answer, to tell a new question from the same one asked again.
    shown_text: String,
    /// The questions on their way and their texts, oldest first. The last one stays.
    asks: Vec<(u64, String)>,
    /// The user went to this row since they last typed: it is the one they mean.
    chosen: bool,
    /// This was pressed before its rows were there, and is done as soon as they are.
    pub eager: Option<Eager>,
    pub error: Option<String>,
    pub detail: Option<Detail>,
    pub pool: Pool,
    pub fill: Fill,
}

/// What waits for the best match. Its actions are not known yet, only what was pressed.
#[derive(Clone, Debug, PartialEq)]
pub enum Eager {
    Enter,
    /// Enter, but only on the row with this id.
    Row(u64),
    Shortcut(KeyEvent),
    Panel,
}

/// The row a clip belongs to, the question it came with, and the clip once it is here.
type Detail = (u64, u64, Option<Result<Clip, String>>);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Item {
    Head(u8),
    Row(usize),
    Gap(u8),
}

impl ListPage {
    pub fn new(scope: Scope) -> Self {
        let mut query = TextEdit::new("");
        query.focused = true;
        Self {
            scope,
            query,
            rows: Rc::default(),
            items: Rc::default(),
            tops: vec![],
            height: 0.0,
            sel: 0,
            asked: 0,
            shown: 0,
            shown_text: String::new(),
            asks: vec![],
            chosen: false,
            eager: None,
            error: None,
            detail: None,
            pool: Pool::new(),
            fill: Fill::new(),
        }
    }
    pub fn row(&self) -> Option<&Row> {
        self.rows.get(self.sel)
    }
    pub fn waiting(&self) -> bool {
        self.shown < self.asked
    }
    /// Whether the row under Enter is the one the user means: the best match for what they typed, or
    /// one they went to. Otherwise the rows still answer older text.
    fn sure(&self) -> bool {
        self.chosen || (self.shown > 0 && self.shown_text == self.query.text)
    }
    /// A question about what the field says now is on its way.
    pub fn ask(&mut self, seq: u64) {
        if self.asks.last().is_none_or(|(_, text)| *text != self.query.text) {
            (self.chosen, self.eager) = (false, None);
        }
        self.asked = seq;
        self.asks.push((seq, self.query.text.clone()));
    }
    pub fn grid(&self) -> bool {
        self.scope == Scope::Emoji
    }
    pub fn has_detail(&self) -> bool {
        matches!(self.scope, Scope::Clipboard | Scope::Snippets)
    }
    fn width(&self) -> f32 {
        ui::PANEL.0 - if self.has_detail() { look::PREVIEW } else { 0.0 }
    }

    pub fn title(&self) -> &'static str {
        match self.scope {
            Scope::Root => "Search",
            Scope::Files => "Files",
            Scope::Clipboard => "Clipboard history",
            Scope::Emoji => "Emoji",
            Scope::Snippets => "Snippets",
            Scope::Quicklinks => "Quicklinks",
            Scope::Windows => "Open windows",
            Scope::Processes => "Processes",
            Scope::Commands => "Commands",
        }
    }
    pub fn hint(&self) -> &'static str {
        match self.scope {
            Scope::Root => "Search apps, files and commands",
            Scope::Files => "Search files by name",
            Scope::Clipboard => "Search what you copied",
            Scope::Emoji => "Search by name, such as “heart”",
            Scope::Snippets => "Search snippets",
            Scope::Quicklinks => "Search quicklinks",
            Scope::Windows => "Switch to a window",
            Scope::Processes => "Find a process to stop",
            Scope::Commands => "Search commands",
        }
    }
    pub fn status(&self) -> String {
        let (one, many) = match self.scope {
            Scope::Emoji => return self.row().map(|r| r.title.clone()).unwrap_or_default(),
            Scope::Root => return "Bloodshed".into(),
            _ if self.rows.is_empty() => return String::new(),
            Scope::Clipboard => ("item", "items"),
            Scope::Files => ("file", "files"),
            Scope::Windows => ("window", "windows"),
            Scope::Processes => ("process", "processes"),
            Scope::Commands => ("command", "commands"),
            Scope::Snippets => ("snippet", "snippets"),
            Scope::Quicklinks => ("quicklink", "quicklinks"),
        };
        // A full list was cut short, and is not the number there are.
        let first = if self.rows.len() < crate::state::ROWS { "" } else { "First " };
        format!("{first}{}", ui::count(self.rows.len(), one, many))
    }
    pub fn hints(&self) -> Vec<(String, &'static str)> {
        let mut out = vec![];
        if matches!(self.scope, Scope::Snippets | Scope::Quicklinks) {
            out.push(("New".to_owned(), "ctrl+n"));
        }
        if let Some(first) = self.row().and_then(|r| r.actions.first()) {
            out.push(("Actions".into(), "ctrl+k"));
            out.push((first.label.clone(), "enter"));
        }
        out
    }

    /// Why the list is empty and what to do about it.
    fn empty(&self) -> (&'static str, &'static str, String) {
        let typed = self.query.text.trim();
        if !typed.is_empty() {
            return (
                "search",
                "Nothing found",
                format!("Nothing matches “{}”. Check the spelling or type fewer letters.", ui::clip_text(typed, 40)),
            );
        }
        let (icon, title, body) = match self.scope {
            Scope::Clipboard => (
                "clipboard",
                "Nothing copied yet",
                "Copy something in any app and it shows up here. What password managers copy is left out.",
            ),
            Scope::Snippets => (
                "snippet",
                "No snippets yet",
                "Save text you type often, then find it here by name or keyword. Press Ctrl N to write the first.",
            ),
            Scope::Quicklinks => {
                ("link", "No quicklinks yet", "Save a page or a search you open often. Press Ctrl N to add the first.")
            }
            Scope::Windows => {
                ("window", "No windows to show", "None are open, or this desktop does not tell apps about them.")
            }
            Scope::Files => (
                "file",
                "No files yet",
                "The first look through your folders may still be running. You can choose folders in Settings.",
            ),
            Scope::Processes => ("process", "Reading processes", "This takes a moment."),
            _ => ("search", "Start typing", "Find apps, files and commands, or type a sum."),
        };
        (icon, title, body.into())
    }

    /// While the user types, the ranking matters more than the kinds: a heading only stands over
    /// two rows or more, and the kind at the end of each row says the rest.
    fn set_rows(&mut self, rows: Vec<Row>) {
        let typed = self.scope == Scope::Root && !self.query.text.trim().is_empty();
        let headed = |n: u8| {
            let mut group = rows.iter().filter(|r| r.section == n);
            let (one, two) = (group.next(), group.next());
            // More of what the best match is needs no introduction either.
            let more =
                rows.get(1).is_some_and(|r| r.section == n) && one.map(|r| r.kind) == rows.first().map(|r| r.kind);
            !ui::section(n).is_empty() && (!typed || (two.is_some() && !more))
        };
        let (mut items, mut tops, mut y, mut last) =
            (Vec::with_capacity(rows.len() + 8), Vec::with_capacity(rows.len()), PAD, 0);
        for (i, r) in rows.iter().enumerate() {
            if !self.grid() && r.section != last {
                if headed(r.section) {
                    items.push(Item::Head(r.section));
                    y += HEAD;
                } else if last != 0 && headed(last) {
                    // It does not belong under the heading above.
                    items.push(Item::Gap(r.section));
                    y += GAP;
                }
            }
            last = r.section;
            items.push(Item::Row(i));
            tops.push(y);
            y += height(r);
        }
        (self.rows, self.items, self.tops, self.height) = (Rc::new(rows), Rc::new(items), tops, y + PAD);
    }
}

/// An answer to a query came in.
pub fn land(s: &mut State, seq: u64, rows: Result<Results, String>, tx: &mut Tx) {
    let Some(list) = s.list_mut() else { return };
    // Older than what is on screen, or another page's.
    let Some(at) = list.asks.iter().position(|a| a.0 == seq).filter(|_| seq > list.shown) else { return };
    list.asks.drain(..at);
    let text = list.asks[0].1.clone();
    let fresh = text != list.shown_text || list.shown == 0;
    let kept = list.row().map(|r| r.id);
    match rows {
        Ok(results) => {
            list.set_rows(results.rows);
            list.error = None;
        }
        Err(why) => {
            list.set_rows(vec![]);
            list.error = Some(why);
        }
    }
    list.shown = seq;
    let same = kept.and_then(|id| list.rows.iter().position(|r| r.id == id));
    list.chosen &= same.is_some();
    // New text puts the best match under Enter. The same question again keeps the user's place, and
    // so does a row they went to in the meantime.
    let place = if fresh && !list.chosen { 0 } else { same.unwrap_or(if fresh { 0 } else { list.sel }) };
    list.sel = place.min(list.rows.len().saturating_sub(1));
    match list.tops.get(list.sel) {
        Some(top) => list.pool.place(*top, height(&list.rows[list.sel])),
        None => list.pool.clear(),
    }
    if fresh {
        list.shown_text = text;
        if !list.chosen {
            tx.scroll_to_instant("list", 0.0, 0.0);
        }
    }
    let waiting = list.waiting();
    let eager = if list.sure() { list.eager.take() } else { None };
    let on = list.row().map(|r| r.id);
    // What it lists is another row's.
    if s.actions.as_ref().is_some_and(|a| Some(a.row) != on) {
        crate::input::close_actions(s, tx);
    }
    if s.hold.as_ref().is_some_and(|h| Some(h.row) != on) {
        s.hold = None;
    }
    if !waiting && s.quality() == bloodshed_forge::Quality::Full {
        s.heart.rest();
        s.vein.arrive();
    }
    if let Some((_, token)) = s.reply.take_if(|(asked, _)| seq >= *asked) {
        let found =
            s.list()
                .map(|l| {
                    l.rows
                        .iter()
                        .map(|r| {
                            if r.subtitle.is_empty() { r.title.clone() } else { format!("{}\t{}", r.title, r.subtitle) }
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
        crate::cli::reply(s, token, 0, found);
    }
    detail(s);
    match eager {
        Some(Eager::Enter) => run(s, 0, tx),
        Some(Eager::Row(id)) => {
            if let Some(at) = s.list().and_then(|l| l.rows.iter().position(|r| r.id == id)) {
                select(s, at, tx);
                run(s, 0, tx);
            }
        }
        Some(Eager::Shortcut(ev)) => {
            shortcut(s, &ev, tx);
        }
        Some(Eager::Panel) => crate::input::open_actions(s, tx),
        None => {}
    }
}

/// Asks for the selected row's contents where the page shows them.
fn detail(s: &mut State) {
    let Some(list) = s.list_mut().filter(|l| l.has_detail()) else { return };
    let Some(id) = list.row().map(|r| r.id) else {
        list.detail = None;
        return;
    };
    if list.detail.as_ref().is_some_and(|(of, ..)| *of == id) {
        return;
    }
    let name = if list.scope == Scope::Snippets { api::name::SNIPPET_GET } else { api::name::CLIP_GET };
    let seq = s.call(Slot::Detail, name, serde_json::json!({ "id": id.to_string() }));
    if let Some(l) = s.list_mut() {
        l.detail = Some((id, seq, None));
    }
}

pub fn detail_came(s: &mut State, seq: u64, value: Result<Clip, String>) {
    if let Some((_, asked, held)) = s.list_mut().and_then(|l| l.detail.as_mut())
        && *asked == seq
    {
        *held = Some(value);
    }
}

pub fn select(s: &mut State, to: usize, tx: &mut Tx) {
    let look = look::of(s);
    let Some(list) = s.list_mut() else { return };
    let to = to.min(list.rows.len().saturating_sub(1));
    (list.chosen, list.eager) = (!list.rows.is_empty(), None);
    if to == list.sel {
        return;
    }
    list.sel = to;
    if let Some(top) = list.tops.get(to) {
        list.pool.select(look, *top, height(&list.rows[to]));
    }
    if to == 0 {
        tx.scroll_to_y("list", 0.0);
    } else {
        tx.scroll_into_view_in("list", row_key(&list.rows[to]));
    }
    s.hold = None;
    look::sound(s, look::Sound::Move);
    detail(s);
}

/// An answer is what was asked for, and is set to be read across the room.
fn height(r: &Row) -> f32 {
    if r.kind == RowKind::Answer { 78.0 } else { ROW }
}

/// The words at the end of a row. In a mixed list they say what it is.
fn kind(list: &ListPage, r: &Row) -> String {
    if list.scope != Scope::Root || !r.accessory.is_empty() {
        return r.accessory.clone();
    }
    match r.kind {
        RowKind::App => "App",
        RowKind::File => "File",
        RowKind::Command => "Command",
        RowKind::Clip => "Clipboard",
        RowKind::Snippet => "Snippet",
        RowKind::Quicklink => "Quicklink",
        RowKind::Emoji => "Emoji",
        RowKind::Window => "Window",
        RowKind::Process => "Process",
        RowKind::Script => "Script",
        RowKind::Answer | RowKind::Fallback => "",
    }
    .into()
}

pub fn row_key(r: &Row) -> String {
    format!("row-{}", r.id)
}

/// Runs action number `nth` of the selected row.
pub fn run(s: &mut State, nth: usize, _tx: &mut Tx) {
    if later(s, Eager::Enter) {
        return;
    }
    let Some(list) = s.list() else { return };
    let Some(row) = list.row() else { return };
    let (id, flags, Some(action)) = (row.id, row.flags, row.actions.get(nth).map(|a| a.id)) else { return };
    s.actions = None;
    look::sound(s, look::Sound::Accept);
    crate::effects::act(s, id, action, flags);
}

/// While the rows answer older text, puts off what was pressed rather than do it to the wrong one.
pub fn later(s: &mut State, what: Eager) -> bool {
    let Some(list) = s.list_mut().filter(|l| !l.sure()) else { return false };
    list.eager = Some(what);
    true
}

/// Runs the action of the selected row with this shortcut, such as Ctrl+Shift+C.
fn shortcut(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let hit = s.list().and_then(ListPage::row).and_then(|r| {
        r.actions.iter().position(|a| crate::keys::Chord::parse(&a.shortcut).is_some_and(|c| c.matches(ev)))
    });
    if let Some(nth) = hit
        && !tx.key_repeat()
        && !later(s, Eager::Shortcut(ev.clone()))
    {
        run(s, nth, tx);
    }
    hit.is_some()
}

/// A click or a tap on the row with this id.
pub fn press(s: &mut State, id: u64, tx: &mut Tx) {
    if let Some(i) = s.list().and_then(|l| l.rows.iter().position(|r| r.id == id)) {
        select(s, i, tx);
        run(s, 0, tx);
        crate::host::settle(s);
    }
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let repeat = tx.key_repeat();
    let Some(list) = s.list() else { return false };
    let (n, sel, grid) = (list.rows.len(), list.sel, list.grid());
    let (adds, empty) = (matches!(list.scope, Scope::Snippets | Scope::Quicklinks), list.query.text.is_empty());
    let plain = !ev.mods.cmd && !ev.mods.alt && !ev.mods.shift;
    let step = |s: &mut State, by: isize, tx: &mut Tx| {
        if n == 0 {
            return;
        }
        let to = sel as isize + by;
        // Holding an arrow stops at the end; a fresh press of one goes round.
        let stop = repeat || by.abs() > 1;
        let to = if to < 0 {
            if stop { 0 } else { n - 1 }
        } else if to as usize >= n {
            if stop { n - 1 } else { 0 }
        } else {
            to as usize
        };
        select(s, to, tx);
    };
    let (line, hop) = if grid { (EMOJI_COLUMNS as isize, EMOJI_COLUMNS as isize * 4) } else { (1, 8) };
    match &ev.key {
        Key::Down if plain => step(s, line, tx),
        Key::Up if plain => step(s, -line, tx),
        Key::Command('n') if adds => {
            let view = if s.list().is_some_and(|l| l.scope == Scope::Snippets) { "snippet" } else { "quicklink" };
            s.open_view(view, "", tx);
        }
        Key::Command('n') if !ev.mods.shift => step(s, line, tx),
        Key::Command('p') if !ev.mods.shift => step(s, -line, tx),
        Key::Right if plain && grid && empty => step(s, 1, tx),
        Key::Left if plain && grid && empty => step(s, -1, tx),
        Key::Tab if grid && !ev.mods.cmd && !ev.mods.alt => step(s, if ev.mods.shift { -1 } else { 1 }, tx),
        Key::PageDown => step(s, hop, tx),
        Key::PageUp => step(s, -hop, tx),
        Key::Home if ev.mods.cmd => select(s, 0, tx),
        Key::End if ev.mods.cmd => select(s, n.saturating_sub(1), tx),
        Key::Enter if plain => {
            if !repeat {
                run(s, 0, tx);
            }
        }
        Key::Text(t) if ev.mods.alt && !ev.mods.cmd && matches!(t.as_bytes(), [b'1'..=b'9']) => {
            let to = usize::from(t.as_bytes()[0] - b'1');
            if to < n {
                select(s, to, tx);
                run(s, 0, tx);
            }
        }
        _ => {
            return shortcut(s, ev, tx);
        }
    }
    true
}

pub fn draw(s: &State, list: &ListPage, cx: &mut Cx<State>) -> El {
    let scale = cx.env().scale;
    if let Some(why) = &list.error {
        return ui::notice("warning", "Search stopped working", why);
    }
    if list.rows.is_empty() {
        // Nothing yet is not the same as nothing found: wait for the answer before saying so.
        if list.waiting() || list.shown == 0 {
            return el();
        }
        let (icon, title, body) = list.empty();
        return ui::notice(icon, title, &body);
    }
    if list.grid() {
        return grid(list);
    }
    let list_el = rows(s, list, scale);
    if !list.has_detail() {
        return list_el;
    }
    row().w_full().h_full().child(list_el).child(preview(s, list, scale))
}

fn rows(s: &State, list: &ListPage, scale: f32) -> El {
    let (items, keys, heights) = (list.items.clone(), list.items.clone(), list.items.clone());
    let (keyed, measured) = (list.rows.clone(), list.rows.clone());
    let w = list.width();
    let pool = list.pool.el(look::of(s), w, list.height).absolute(0.0, 0.0);
    let body = col()
        .key("rows")
        .absolute(0.0, PAD)
        .w(w)
        .px(look::EDGE)
        .virtual_row_heights(move |_: &State, i| match heights.get(i) {
            Some(Item::Head(_)) => HEAD,
            Some(Item::Gap(_)) => GAP,
            Some(Item::Row(r)) => measured.get(*r).map_or(ROW, height),
            None => ROW,
        })
        .virtual_row_heights_version(list.shown)
        .virtual_rows(
            items.len(),
            ROW,
            move |_: &State, i| match keys.get(i) {
                Some(Item::Row(r)) => row_key(&keyed[*r]).into(),
                // One section can hold only one heading, so its number is a key.
                Some(Item::Head(h)) => format!("head-{h}").into(),
                Some(Item::Gap(n)) => format!("gap-{n}").into(),
                None => "gone".into(),
            },
            move |s: &State, i| {
                let Some(list) = s.list() else { return el() };
                match items.get(i) {
                    Some(Item::Head(h)) => ui::section_head(ui::section(*h)),
                    Some(Item::Row(at)) => list.rows.get(*at).map_or_else(el, |r| line(s, list, *at, r, scale)),
                    Some(Item::Gap(_)) | None => el(),
                }
            },
        );
    col()
        .key("list")
        .role("listbox")
        .label("Results")
        .w(w)
        .h_full()
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(look::fade(FADE))
        .child(el().size(w, list.height).child(pool).child(body))
}

fn line(s: &State, list: &ListPage, i: usize, r: &Row, scale: f32) -> El {
    let (on, tall) = (i == list.sel, height(r));
    let hold = s.hold.as_ref().filter(|h| on && h.row == r.id);
    let mut words = row().grow(1.0).min_w(0.0).gap(10.0).items_center();
    if let Some(h) = hold {
        words = words.child(text(h.prompt.clone()).font(look::TITLE).color(ink().bone).truncate());
    } else if tall > ROW {
        words = words.child(
            col()
                .min_w(0.0)
                .shrink()
                .gap(1.0)
                .child(text(r.title.clone()).font(look::ANSWER).color(ink().bone).truncate())
                .child(text(r.subtitle.clone()).font(look::NOTE).color(look::faint(on)).truncate_middle()),
        );
    } else {
        words = words.child(ui::highlighted(&r.title, &r.matches, on).font(look::TITLE).shrink().truncate());
        if !r.subtitle.is_empty() {
            words = words.child(
                // The title keeps its room until there is nothing left of this.
                text(r.subtitle.clone()).font(look::NOTE).color(look::faint(on)).shrink_by(1000.0).truncate_middle(),
            );
        }
    }
    let end = match hold {
        Some(h) => row().gap(14.0).items_center().child(list.fill.chain(CHAIN)).child(ui::hold_hint(s, h)),
        None => text(kind(list, r)).font(look::NOTE).color(look::faint(on)).nowrap(),
    };
    let body = row()
        .key("line")
        .w_full()
        .h(tall)
        .px(14.0)
        .gap(13.0)
        .items_center()
        .child(ui::row_icon(s, &r.icon, r.kind, on, scale))
        .child(words)
        .child(end);
    let w = list.width() - 2.0 * look::EDGE;
    let mut out = el().w_full().h(tall);
    if hold.is_some() {
        // There while the row still asks: what appears already poured has nothing left to rise.
        out = out.child(list.fill.el(look::of(s), w, tall, 11.0).key("fill").absolute(0.0, 0.0));
    }
    let id = r.id;
    out.child(body)
        .key(row_key(r))
        .role("option")
        .a11y_selected(on)
        .position_in_set(i + 1, list.rows.len())
        .label(match (hold, r.subtitle.is_empty()) {
            (Some(h), _) => h.prompt.clone(),
            (_, true) => r.title.clone(),
            _ => format!("{}, {}", r.title, r.subtitle),
        })
        .on_press(move |s: &mut State, tx: &mut Tx| press(s, id, tx))
        .on_secondary_press(move |s: &mut State, _, tx: &mut Tx| {
            if let Some(i) = s.list().and_then(|l| l.rows.iter().position(|r| r.id == id)) {
                select(s, i, tx);
                crate::input::open_actions(s, tx);
            }
        })
}

fn grid(list: &ListPage) -> El {
    let (keys, n) = (list.rows.clone(), list.rows.len());
    let cell = (ui::PANEL.0 - 2.0 * 12.0) / EMOJI_COLUMNS as f32;
    let cells = col()
        .key("cells")
        .w_full()
        .virtual_grid(
            n,
            (cell, look::CELL),
            move |_: &State, i| keys.get(i).map_or("gone".into(), |r| row_key(r).into()),
            move |s: &State, i| {
                let Some((list, r)) = s.list().and_then(|l| Some((l, l.rows.get(i)?))) else { return el() };
                let on = i == list.sel;
                let (id, face) = (
                    r.id,
                    if r.icon.is_empty() || r.icon.starts_with("glyph:") { r.title.clone() } else { r.icon.clone() },
                );
                el().w_full()
                    .h_full()
                    .padding(3.0)
                    .child(look::tile(text(face).font(look::EMOJI).color(ink().bone), on))
                    .key(row_key(r))
                    .role("option")
                    .a11y_selected(on)
                    .label(r.title.clone())
                    .on_press(move |s: &mut State, tx: &mut Tx| press(s, id, tx))
            },
        )
        .virtual_grid_cols(EMOJI_COLUMNS);
    col()
        .key("list")
        .role("listbox")
        .label("Emoji")
        .w_full()
        .h_full()
        .px(12.0)
        .py(6.0)
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(look::fade(FADE))
        .child(cells)
}

/// What the selected clip or snippet holds.
fn preview(s: &State, list: &ListPage, scale: f32) -> El {
    let pane = |body: El| {
        row()
            .key("preview")
            .w(look::PREVIEW)
            .h_full()
            .child(look::upright())
            .child(col().grow(1.0).min_w(0.0).h_full().padding(18.0).child(body))
    };
    let clip = match &list.detail {
        Some((_, _, Some(Ok(clip)))) => clip,
        Some((_, _, Some(Err(why)))) => return pane(text(why.clone()).font(look::BODY).color(ink().ash).wrap()),
        _ => return pane(el()),
    };
    let mut facts: Vec<(&str, String)> = vec![];
    if !clip.source.is_empty() {
        facts.push(("From", clip.source.clone()));
    }
    if clip.stamp > 0 && list.scope == Scope::Clipboard {
        facts.push(("Copied", crate::clock::ago(clip.stamp, crate::clock::unix_ms())));
    }
    let content = match clip.kind.as_str() {
        "image" => {
            facts.push(("Size", format!("{} × {}", clip.width, clip.height)));
            match s.icons.picture(&clip.path, look::PREVIEW - 37.0, scale) {
                Some(image) => el()
                    .key("preview-image")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .pixels_fit(image.pixels(), rune::SurfaceFit::Fit)
                    .role("image")
                    .label("Copied image"),
                None => el().w_full().grow(1.0).center().child(look::glyph("image", 44.0, ink().ash)),
            }
        }
        "color" => col()
            .w_full()
            .grow(1.0)
            .gap(12.0)
            .child(
                el().w_full()
                    .h(140.0)
                    .radius(10.0)
                    .fill(ui::parse_color(&clip.text).unwrap_or(ink().iron))
                    .border(1.0, ink().silver.alpha(0.2)),
            )
            .child(text(clip.text.clone()).font(look::MONO).color(ink().bone)),
        _ => {
            facts.push(("Length", ui::count(clip.text.chars().count(), "character", "characters")));
            col()
                .key("preview-text")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(text(ui::clip_text(&clip.text, 6000)).font(look::MONO).color(ink().bone).wrap().w_full())
        }
    };
    let mut table = col().w_full().gap(5.0);
    for (name, value) in facts {
        table = table.child(
            row()
                .w_full()
                .gap(12.0)
                .child(text(name).font(look::NOTE).color(ink().ash))
                .child(spacer())
                .child(text(value).font(look::NOTE).color(ink().bone).shrink().truncate()),
        );
    }
    pane(col().w_full().h_full().gap(12.0).child(content).child(look::rule()).child(table))
}

/// Starts, stops or resets the blood that rises in a row being held.
pub fn pour(s: &State, hold: Option<&Hold>) {
    let Some(list) = s.list() else { return };
    match hold.map(|h| h.stage) {
        Some(HoldStage::Filling { .. }) => list.fill.begin(),
        Some(HoldStage::Asked) => list.fill.cancel(),
        None => list.fill.reset(),
    }
}
