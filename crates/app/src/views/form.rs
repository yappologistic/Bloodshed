//! Writing a snippet or a quicklink.

use crate::api::{self, Quicklink, Snippet};
use crate::desk::Slot;
use crate::look::{self, ink};
use crate::state::{Page, State, field, refill};
use crate::ui;
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, el, row, text};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Snippet,
    Quicklink,
}

pub struct FormPage {
    pub kind: Kind,
    /// Empty for a new one.
    pub key: String,
    pub name: TextEdit,
    pub keyword: TextEdit,
    pub body: TextEdit,
    pub trouble: Option<String>,
    changed: bool,
    warned: bool,
    /// On its way to disk. Sent twice, a new one would be two.
    saving: bool,
}

impl FormPage {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            key: String::new(),
            name: field(""),
            keyword: field(""),
            body: field(""),
            trouble: None,
            changed: false,
            warned: false,
            saving: false,
        }
    }
    pub fn snippet(s: &mut State, arg: &str) -> Self {
        Self::open(s, Kind::Snippet, api::name::SNIPPET_GET, arg)
    }
    pub fn quicklink(s: &mut State, arg: &str) -> Self {
        Self::open(s, Kind::Quicklink, api::name::QUICKLINK_GET, arg)
    }
    fn open(s: &mut State, kind: Kind, name: &'static str, key: &str) -> Self {
        if !key.is_empty() {
            s.call(Slot::Form, name, json!({ "key": key }));
        }
        Self::new(kind)
    }
    pub fn title(&self) -> &'static str {
        match (self.kind, self.key.is_empty()) {
            (Kind::Snippet, true) => "New snippet",
            (Kind::Snippet, _) => "Edit snippet",
            (Kind::Quicklink, true) => "New quicklink",
            (Kind::Quicklink, _) => "Edit quicklink",
        }
    }
    pub fn status(&self) -> String {
        if self.changed { "Not saved yet".into() } else { String::new() }
    }
    /// The first Escape on unsaved work warns; the second leaves.
    pub fn escape(&mut self) -> Option<(&'static str, &'static str)> {
        if !self.changed || self.warned {
            return None;
        }
        self.warned = true;
        Some(("Not saved.", "Press Esc again to leave anyway, or Ctrl Enter to save."))
    }
}

fn page(s: &mut State) -> Option<&mut FormPage> {
    s.stack.iter_mut().rev().find_map(|p| if let Page::Form(p) = p { Some(&mut **p) } else { None })
}
fn touched(s: &mut State, _: &mut Tx) {
    if let Some(p) = page(s) {
        (p.changed, p.warned, p.trouble) = (true, false, None);
    }
}

pub fn save(s: &mut State, tx: &mut Tx) {
    let Some(p) = page(s).filter(|p| !p.saving) else { return };
    let (name, keyword, body) = (p.name.text.trim().to_owned(), p.keyword.text.trim().to_owned(), p.body.text.clone());
    let missing = if name.is_empty() {
        Some(("Give it a name first.", "form-0"))
    } else if body.trim().is_empty() {
        Some((
            if p.kind == Kind::Snippet { "Write the text it should paste." } else { "Add the link it should open." },
            "form-2",
        ))
    } else if keyword.contains(char::is_whitespace) {
        Some(("A keyword is one word, without spaces.", "form-1"))
    } else {
        None
    };
    if let Some((why, at)) = missing {
        p.trouble = Some(why.into());
        tx.announce(why, rune::LiveRegion::Assertive);
        tx.focus(at, true);
        return;
    }
    p.saving = true;
    let key = p.key.clone();
    let (call, value) = match p.kind {
        Kind::Snippet => (api::name::SNIPPET_SAVE, serde_json::to_value(Snippet { key, name, keyword, text: body })),
        Kind::Quicklink => (
            api::name::QUICKLINK_SAVE,
            serde_json::to_value(Quicklink { key, name, keyword, url: body.trim().to_owned() }),
        ),
    };
    s.call(Slot::FormSaved, call, value.expect("plain data"));
}

pub fn answer(s: &mut State, slot: Slot, value: Result<Value, String>, tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    match (slot, value) {
        (_, Err(why)) => (p.trouble, p.saving) = (Some(why), false),
        (Slot::Form, Ok(v)) => {
            let text = |name: &str| v.get(name).and_then(Value::as_str).unwrap_or_default();
            p.key = v.get("key").and_then(Value::as_str).unwrap_or_default().to_owned();
            refill(&mut p.name, text("name"));
            refill(&mut p.keyword, text("keyword"));
            refill(&mut p.body, text(if p.kind == Kind::Snippet { "text" } else { "url" }));
        }
        _ => {
            if matches!(s.page(), Page::Form(_)) {
                s.back(tx);
            } else {
                s.stack.retain(|p| !matches!(p, Page::Form(_)));
            }
            s.tell("Saved", "", tx);
        }
    }
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Enter if ev.mods.cmd && !tx.key_repeat() => save(s, tx),
        Key::Command('s') => save(s, tx),
        _ => return false,
    }
    true
}

pub fn draw(p: &FormPage) -> El {
    let snippet = p.kind == Kind::Snippet;
    let mut out = col().key("form").w_full().h_full().px(24.0).pt(10.0).pb(18.0).gap(14.0).child(
        row()
            .w_full()
            .gap(16.0)
            .child(col().grow(2.0).min_w(0.0).child(ui::field(
                "form-0",
                "Name",
                if snippet { "Work address" } else { "Search the wiki" },
                &p.name,
                |s| page(s).map(|p| &mut p.name),
                touched,
            )))
            .child(col().grow(1.0).min_w(0.0).child(ui::field(
                "form-1",
                "Keyword (optional)",
                if snippet { "addr" } else { "wiki" },
                &p.keyword,
                |s| page(s).map(|p| &mut p.keyword),
                touched,
            ))),
    );
    let about = if snippet {
        "Text. {date}, {time} and {clipboard} are filled in when you paste, {argument} with what you type after the keyword."
    } else {
        "Link. Put {query} where the words you type should go."
    };
    out = out.child(text(about).font(look::NOTE).color(ink().ash).wrap());
    out = if snippet {
        out.child(ui::area(
            "form-2",
            "Text",
            "Type or paste the text",
            &p.body,
            |s| page(s).map(|p| &mut p.body),
            touched,
        ))
    } else {
        out.child(
            look::field(ui::input(
                "form-2",
                "Link",
                "https://wiki.example.org/search?q={query}",
                &p.body,
                |s| page(s).map(|p| &mut p.body),
                touched,
            ))
            .w_full(),
        )
        .child(el().grow(1.0))
    };
    if let Some(why) = &p.trouble {
        out = out.child(
            row()
                .role("alert")
                .gap(8.0)
                .items_center()
                .child(look::glyph("warning", 16.0, ink().ember))
                .child(text(why.clone()).font(look::BODY).color(ink().bone)),
        );
    }
    out
}
