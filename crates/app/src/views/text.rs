//! Text tools: type or paste on top, read the result below. Also shows what a script printed.

use crate::api::{self, TextResult, TextTool};
use crate::desk::Slot;
use crate::look::{self, ink};
use crate::state::{Page, State, field};
use crate::ui;
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, row, text};
use serde_json::{Value, json};

pub struct TextPage {
    /// Set when the page only shows something: its title.
    reading: Option<String>,
    pub tools: Vec<TextTool>,
    pub sel: usize,
    want: String,
    pub input: TextEdit,
    pub output: TextEdit,
    pub trouble: Option<String>,
    asked: u64,
}

impl TextPage {
    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }
    pub fn new(s: &mut State, arg: &str) -> Self {
        s.call(Slot::TextTools, api::name::TEXT_LIST, json!({}));
        Self {
            reading: None,
            tools: vec![],
            sel: 0,
            want: arg.into(),
            input: field(""),
            output: field(""),
            trouble: None,
            asked: 0,
        }
    }
    pub fn reading(title: String, body: &str) -> Self {
        Self {
            reading: Some(title),
            tools: vec![],
            sel: 0,
            want: String::new(),
            input: field(""),
            output: field(body),
            trouble: None,
            asked: 0,
        }
    }
    fn tool(&self) -> Option<&TextTool> {
        self.tools.get(self.sel)
    }
    pub fn title(&self) -> String {
        self.reading.clone().unwrap_or_else(|| "Text tools".into())
    }
    pub fn status(&self) -> String {
        let n = self.output.text.chars().count();
        if n == 0 { String::new() } else { ui::count(n, "character", "characters") }
    }
    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        let mut out = vec![];
        if self.tool().is_some_and(|t| !t.live) {
            out.push(("Make another", "ctrl+r"));
        }
        if self.reading.is_none() {
            out.push(("Next tool", "alt+n"));
        }
        out.push(("Copy result", "ctrl+enter"));
        out
    }
}

fn page(s: &mut State) -> Option<&mut TextPage> {
    if let Page::Text(p) = s.page_mut() { Some(p) } else { None }
}

/// Runs the chosen tool on what is typed.
pub fn run(s: &mut State) {
    let Some(p) = page(s) else { return };
    let Some(tool) = p.tool() else { return };
    if tool.live && p.input.text.is_empty() {
        p.asked = 0;
        p.output = field("");
        p.trouble = None;
        return;
    }
    let body = json!({ "id": tool.id, "input": p.input.text });
    let seq = s.call(Slot::TextOutput, api::name::TEXT_RUN, body);
    if let Some(p) = page(s) {
        p.asked = seq;
    }
}

pub fn answer(s: &mut State, slot: Slot, seq: u64, value: Result<Value, String>, tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    match (slot, value) {
        (Slot::TextTools, Ok(v)) => {
            p.tools = serde_json::from_value(v).unwrap_or_default();
            p.sel = p.tools.iter().position(|t| t.id == p.want).unwrap_or(0);
            tx.scroll_into_view_in("tools", format!("tool-{}", p.sel));
            run(s);
        }
        (Slot::TextOutput, Ok(v)) if seq == p.asked => {
            let r: TextResult = serde_json::from_value(v).unwrap_or_default();
            p.output = field(&r.output);
            p.trouble = r.error;
        }
        (Slot::TextOutput, Err(why)) if seq == p.asked => p.trouble = Some(why),
        (_, Err(why)) if slot == Slot::TextTools => p.trouble = Some(why),
        _ => {}
    }
}

fn choose(s: &mut State, to: usize, tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    if to >= p.tools.len() {
        return;
    }
    p.sel = to;
    p.trouble = None;
    tx.scroll_into_view_in("tools", format!("tool-{to}"));
    tx.announce(p.tools[to].label.clone(), rune::LiveRegion::Polite);
    run(s);
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = page(s) else { return false };
    let (n, sel) = (p.tools.len().max(1), p.sel);
    let is = |c: &str| matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case(c));
    match &ev.key {
        Key::Down if ev.mods.alt => choose(s, (sel + 1) % n, tx),
        Key::Up if ev.mods.alt => choose(s, (sel + n - 1) % n, tx),
        _ if ev.mods.alt && !ev.mods.cmd && is("n") => choose(s, (sel + 1) % n, tx),
        _ if ev.mods.alt && !ev.mods.cmd && is("p") => choose(s, (sel + n - 1) % n, tx),
        Key::Command('r') => run(s),
        Key::Enter if ev.mods.cmd && !tx.key_repeat() => {
            let out = p.output.text.clone();
            if out.is_empty() {
                return true;
            }
            tx.copy(out);
            if ev.mods.shift {
                s.aim = None;
                crate::effects::paste(s, 0);
            } else {
                s.tell("Copied", "", tx);
            }
        }
        _ => return false,
    }
    true
}

pub fn draw(p: &TextPage) -> El {
    let output =
        col().key("text-out-box").w_full().grow(1.0).min_h(0.0).padding(12.0).scroll(ScrollSpec::default()).child(
            match (&p.trouble, p.output.text.is_empty()) {
                (Some(why), _) => {
                    text(why.clone()).font(look::BODY).color(ink().ember).wrap().w_full().key("text-out").role("alert")
                }
                (None, true) => text("The result shows up here").font(look::BODY).color(ink().ash),
                _ => text(ui::clip_text(&p.output.text, 20_000))
                    .font(look::MONO)
                    .color(ink().bone)
                    .wrap()
                    .w_full()
                    .key("text-out")
                    .role("status")
                    .label("Result"),
            },
        );
    if p.reading.is_some() {
        return col().w_full().h_full().padding(14.0).child(look::well(output).w_full().grow(1.0).min_h(0.0));
    }
    let mut tools = col()
        .key("tools")
        .role("listbox")
        .label("Tools")
        .w(210.0)
        .h_full()
        .px(8.0)
        .py(8.0)
        .gap(1.0)
        .scroll(ScrollSpec::default());
    for (i, t) in p.tools.iter().enumerate() {
        tools = tools.child(
            look::cell(
                row()
                    .w_full()
                    .h(32.0)
                    .px(12.0)
                    .items_center()
                    .child(text(t.label.clone()).font(look::BODY).color(ink().bone).truncate()),
                i == p.sel,
            )
            .key(format!("tool-{i}"))
            .role("option")
            .a11y_selected(i == p.sel)
            .label(t.label.clone())
            .on_press(move |s: &mut State, tx: &mut Tx| choose(s, i, tx)),
        );
    }
    let (hint, live) = p.tool().map_or(("", true), |t| (t.hint.as_str(), t.live));
    let hint = if hint.is_empty() { "Type or paste text" } else { hint };
    let mut work = col().w_full().h_full().padding(14.0).gap(12.0);
    if live || !p.input.text.is_empty() {
        work = work.child(ui::area(
            "text-in",
            "Text to change",
            hint,
            &p.input,
            |s| page(s).map(|p| &mut p.input),
            |s, _| run(s),
        ));
    } else {
        work = work.child(
            row().w_full().gap(10.0).items_center().child(
                look::field(ui::input(
                    "text-in",
                    "Options",
                    hint,
                    &p.input,
                    |s| page(s).map(|p| &mut p.input),
                    |s, _| run(s),
                ))
                .grow(1.0),
            ),
        );
    }
    look::split(tools, work.child(look::well(output).w_full().grow(1.0).min_h(0.0)))
}
