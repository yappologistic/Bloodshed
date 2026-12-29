//! Colours: type one or pick one from the screen, copy it in any form, find the ones from before.

use crate::api::{self, ColorFormat};
use crate::desk::Slot;
use crate::look::{self, ink};
use crate::state::{Page, State, field};
use crate::ui;
use rune::{El, Key, KeyEvent, TextEdit, Tx, col, el, row, spacer, text};
use serde_json::json;

const KEPT: usize = 24;

pub struct ColorPage {
    pub query: TextEdit,
    asked: u64,
    pub formats: Vec<ColorFormat>,
    pub sel: usize,
    pub hex: String,
}

impl ColorPage {
    pub fn new(s: &mut State, arg: &str) -> Self {
        let first = if arg.is_empty() { s.colors.first().cloned().unwrap_or_default() } else { arg.to_owned() };
        let mut page = Self { query: field(arg), asked: 0, formats: vec![], sel: 0, hex: String::new() };
        if !first.is_empty() {
            page.asked = s.call(Slot::Formats, api::name::COLOR_FORMATS, json!({ "hex": first }));
        }
        page
    }
}

fn page(s: &mut State) -> Option<&mut ColorPage> {
    if let Page::Color(p) = s.page_mut() { Some(p) } else { None }
}

pub fn ask(s: &mut State) {
    let Some(p) = page(s) else { return };
    let typed = p.query.text.trim().to_owned();
    let what = if typed.is_empty() { s.colors.first().cloned().unwrap_or_default() } else { typed };
    if what.is_empty() {
        if let Some(p) = page(s) {
            (p.formats, p.asked) = (vec![], 0);
        }
        return;
    }
    let seq = s.call(Slot::Formats, api::name::COLOR_FORMATS, json!({ "hex": what }));
    if let Some(p) = page(s) {
        p.asked = seq;
    }
}

/// Half a colour is no error while somebody types: the page keeps the last whole one.
pub fn answer(s: &mut State, seq: u64, value: Result<Vec<ColorFormat>, String>) {
    let Some(p) = page(s).filter(|p| p.asked == seq) else { return };
    if let Ok(formats) = value {
        p.hex = formats.iter().map(|f| f.value.as_str()).find(|v| v.starts_with('#')).unwrap_or_default().to_owned();
        p.sel = p.sel.min(formats.len().saturating_sub(1));
        p.formats = formats;
    }
}

/// Puts a colour at the front of the ones kept, and on disk.
pub fn keep(s: &mut State, hex: &str) {
    s.colors.retain(|c| !c.eq_ignore_ascii_case(hex));
    s.colors.insert(0, hex.to_uppercase());
    s.colors.truncate(KEPT);
    let all = s.colors.clone();
    s.desk.deed(move |os| {
        let path = path(os);
        let bytes = serde_json::to_vec(&all).expect("plain data");
        let done = std::fs::create_dir_all(path.parent()?).and_then(|()| std::fs::write(&path, bytes));
        done.err().map(|e| crate::desk::News::Failed { what: "keep that colour".into(), why: e.to_string() })
    });
}
fn path(os: &dyn bloodshed_platform::Platform) -> std::path::PathBuf {
    os.paths().data.join("colors.json")
}
pub fn load(s: &mut State) {
    s.desk.deed(|os| Some(crate::desk::News::Colors(serde_json::from_slice(&std::fs::read(path(os)).ok()?).ok()?)));
}

fn copy(s: &mut State, at: usize, tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    let Some(f) = p.formats.get(at) else { return };
    let (value, hex) = (f.value.clone(), p.hex.clone());
    p.sel = at;
    tx.copy(value.clone());
    if !hex.is_empty() {
        keep(s, &hex);
    }
    s.tell("Copied", value, tx);
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = page(s) else { return false };
    let (n, sel) = (p.formats.len().max(1), p.sel);
    let plain = !ev.mods.cmd && !ev.mods.alt && !ev.mods.shift;
    match ev.key {
        Key::Down if plain => p.sel = (sel + 1) % n,
        Key::Up if plain => p.sel = (sel + n - 1) % n,
        // On a colour from before it chooses that.
        Key::Enter if tx.focused().is_some_and(|k| k.contains("kept-")) => return false,
        Key::Enter if plain && !tx.key_repeat() => copy(s, sel, tx),
        Key::Command('e') => {
            s.open_view("pick-color", "", tx);
        }
        _ => return false,
    }
    true
}

pub fn draw(s: &State, p: &ColorPage) -> El {
    if p.formats.is_empty() {
        return ui::notice(
            "color",
            "Pick a colour",
            "Press Ctrl E and click anywhere on the screen, or type a colour above.",
        );
    }
    let mut left = col().w(280.0).h_full().padding(18.0).gap(12.0).child(
        el().key("swatch")
            .w_full()
            .grow(1.0)
            .min_h(80.0)
            .padding(7.0)
            .role("image")
            .label(p.hex.clone())
            .child(look::trough())
            .child(el().w_full().h_full().radius(3.0).fill(ui::parse_color(&p.hex).unwrap_or(ink().iron))),
    );
    if !s.colors.is_empty() {
        let mut kept = row().key("kept").role("listbox").label("Colours picked before").w_full().gap(6.0).flex_wrap();
        for hex in &s.colors {
            let pick = hex.clone();
            kept = kept.child(
                el().key(format!("kept-{hex}"))
                    .role("button")
                    .label(hex.clone())
                    .focusable(true)
                    .press_on_return()
                    .size(26.0, 26.0)
                    .radius(6.0)
                    .fill(ui::parse_color(hex).unwrap_or(ink().iron))
                    .border(1.0, ink().silver.alpha(0.25))
                    .on_press(move |s: &mut State, _: &mut Tx| {
                        if let Some(p) = page(s) {
                            p.query = field(&pick);
                        }
                        ask(s);
                    }),
            );
        }
        left = left.child(look::head("Picked before").color(ink().ash)).child(kept);
    }
    let mut list = col()
        .key("formats")
        .role("listbox")
        .label("Ways to write it")
        .w_full()
        .h_full()
        .padding(10.0)
        .gap(1.0)
        .scroll(rune::ScrollSpec::default());
    for (i, f) in p.formats.iter().enumerate() {
        list = list.child(
            look::cell(
                row()
                    .w_full()
                    .h(38.0)
                    .px(14.0)
                    .gap(12.0)
                    .items_center()
                    .child(text(f.label.clone()).font(look::NOTE).color(look::faint(i == p.sel)).w(70.0))
                    .child(text(f.value.clone()).font(look::MONO).color(ink().bone).shrink().truncate())
                    .child(spacer()),
                i == p.sel,
            )
            .key(format!("format-{i}"))
            .role("option")
            .a11y_selected(i == p.sel)
            .label(format!("{}: {}", f.label, f.value))
            .on_press(move |s: &mut State, tx: &mut Tx| copy(s, i, tx)),
        );
    }
    look::split(left, list)
}
