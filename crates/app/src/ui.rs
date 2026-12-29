//! Pieces shared by the pages: the window's own layout, text helpers and form parts.

use crate::look::{self, Press, ink};
use crate::state::{Hold, HoldStage, Page, State};
use bloodshed_engine::RowKind;
use bloodshed_forge::motion::Move;
use rune::{
    Color, Cx, El, KeyEvent, ScrollSpec, Span, SurfaceFit, TextEdit, Tx, col, el, row, spacer, text, text_input,
};

/// The content inside the frame.
pub const PANEL: (f32, f32) = (800.0, 520.0);
pub const HEADER: f32 = 58.0;
pub const FOOTER: f32 = 40.0;

/// How large everything is, so that the whole window stays on every screen, clear of docks and bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Between the top of the free area of the screen and the window.
    pub top: f32,
    pub panel: (f32, f32),
    pub scale: f32,
}
impl Fit {
    pub const WHOLE: Self = Self { top: 120.0, panel: PANEL, scale: 1.0 };
    pub fn window(self) -> (f32, f32) {
        let (w, h) = bloodshed_forge::Frame::window(self.panel);
        ((w * self.scale).round(), (h * self.scale).round())
    }
}

/// On a small screen the window hangs a little higher, then the list gets shorter, and only then is
/// the text smaller than was asked for.
pub fn fit(s: &State) -> Fit {
    const SHORTEST: f32 = 340.0;
    let whole = bloodshed_forge::Frame::window(PANEL);
    let edges = whole.1 - PANEL.1;
    let areas = s.displays.iter().map(|d| {
        let unit = d.unit as f32;
        (d.work_area.w as f32 / unit, d.work_area.h as f32 / unit)
    });
    let (wide, high) = areas.fold((f32::MAX, f32::MAX), |a, b| (a.0.min(b.0), a.1.min(b.1)));
    let top = Fit::WHOLE.top.min(high / 10.0).round();
    let room = high - top;
    let wanted = s.settings.text_scale.clamp(0.8, 1.6);
    let scale = wanted.min(wide / whole.0).min(room / (SHORTEST + edges)).max(0.5);
    Fit { top, panel: (PANEL.0, PANEL.1.min((room / scale - edges).floor())), scale }
}

pub fn section(n: u8) -> &'static str {
    match n {
        1 => "Best match",
        2 => "Apps",
        3 => "Commands",
        4 => "Open windows",
        5 => "Files",
        6 => "Answer",
        7 => "Snippets",
        8 => "Quicklinks",
        9 => "Clipboard",
        10 => "Suggestions",
        11 => "Pinned",
        12 => "Today",
        13 => "Earlier",
        14 => "Search elsewhere",
        _ => "",
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    cx.reduced_motion(s.reduced_motion());
    let fit = fit(s);
    cx.zoom(fit.scale);
    cx.foreground(ink().bone);
    cx.focus_ring(1.5, 2.0, ink().matched);
    look::begin(s);
    let page = crate::views::draw(s, cx);
    let mut content = col()
        .w_full()
        .h_full()
        .child(header(s))
        .child(s.vein.el(look::of(s), PANEL.0))
        .child(
            el().w_full().grow(1.0).min_h(0.0).clip_x().child(
                col()
                    .key(format!("page-{}", s.stack.len()))
                    .w_full()
                    .h_full()
                    .transition(if s.back_out { Move::Pop } else { Move::Push }.transition(s.reduced_motion()))
                    .child(page),
            ),
        )
        .child(footer(s));
    if s.actions.is_some() {
        content = content.child(actions(s));
    }
    let env = cx.env().scale;
    let look = look::of(s);
    let framed = s.omens.around(look, fit.panel, env, s.frame.wrap(look, fit.panel, env, &s.heart, content));
    s.door.hang(bloodshed_forge::Frame::window(fit.panel), framed)
}

/// The top of the window: where you are and, on lists, what you typed.
/// Where the text of a row starts; the search field lines up with it.
const TEXT_AT: f32 = 58.0;
/// The frame has a point in each corner. Nothing to read goes nearer to the side than this.
const CORNER: f32 = 36.0;

fn header(s: &State) -> El {
    if matches!(s.page(), Page::Welcome(_)) {
        // It introduces itself, and on a short window it needs this room more than a header does.
        let short = PANEL.1 - fit(s).panel.1;
        return row().key("header").w_full().h((HEADER - short).max(14.0)).window_drag();
    }
    let inner = s.stack.len() > 1;
    let mut bar = row()
        .key("header")
        .w_full()
        .h(HEADER)
        .pl(if inner { TEXT_AT - 34.0 } else { TEXT_AT })
        .pr(CORNER)
        .gap(4.0)
        .items_center()
        .window_drag();
    if s.stack.len() > 1 {
        bar = bar.child(
            el().key("back")
                .role("button")
                .label("Back")
                .focusable(true)
                .size(30.0, 30.0)
                .radius(8.0)
                .center()
                .hover(ink().iron)
                .child(look::glyph("back", 18.0, ink().bone))
                .on_press(|s: &mut State, tx: &mut Tx| {
                    s.back(tx);
                    crate::host::settle(s);
                }),
        );
    }
    let edit = match s.page() {
        Page::List(l) => Some((&l.query, l.hint())),
        Page::Timers(q) => Some((&**q, "Set a timer, such as “10 min tea”")),
        Page::Color(p) => Some((&p.query, "Type a colour, such as #C4122B or rgb(196 18 43)")),
        _ => None,
    };
    let Some((q, hint)) = edit else {
        return bar
            .child(text(crate::views::title(s)).font(look::PAGE).color(ink().bone).truncate().role("heading").level(1))
            .child(spacer());
    };
    bar = bar.child(
        text_input(q, look::QUERY)
            .key("query")
            .label(hint)
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .color(ink().bone)
            .placeholder(hint, ink().ash)
            .on_edit_opt(|s: &mut State| match s.page_mut() {
                Page::List(l) => Some(&mut l.query),
                Page::Timers(q) => Some(q),
                Page::Color(p) => Some(&mut p.query),
                _ => None,
            })
            .on_input_change(|s: &mut State, tx: &mut Tx| {
                crate::views::typed(s, tx);
                crate::host::settle(s);
            }),
    );
    if s.stack.len() > 1 {
        bar = bar.child(look::head(crate::views::title(s)).color(ink().ash).nowrap());
    }
    bar
}

fn footer(s: &State) -> El {
    let mut bar = row().key("footer").w_full().h(FOOTER - 1.0).pl(CORNER).pr(CORNER - 8.0).gap(4.0).items_center();
    let say = |icon: &str, tint: Color, title: &str, body: &str| {
        let mut line = row()
            .gap(8.0)
            .items_center()
            .grow(1.0)
            .min_w(0.0)
            .child(look::glyph(icon, 16.0, tint))
            .child(text(title.to_owned()).font(look::NOTE).color(ink().bone).nowrap());
        if !body.is_empty() {
            line = line.child(text(body.to_owned()).font(look::NOTE).color(ink().ash).shrink().truncate());
        }
        line
    };
    bar = bar.child(match (&s.toast, &s.hotkey_trouble) {
        (Some(t), _) if t.bad => say("warning", ink().ember, &t.title, &t.body).key("toast").role("alert"),
        (Some(t), _) => say("check", ink().silver, &t.title, &t.body).key("toast").role("status"),
        (None, Some(why)) if s.stack.len() == 1 => {
            say("keyboard", ink().ember, "The hotkey is not set.", why).key("trouble").role("status")
        }
        _ => row()
            .key("rest")
            .grow(1.0)
            .min_w(0.0)
            .child(text(crate::views::status(s)).font(look::NOTE).color(ink().ash).truncate()),
    });
    // A message gets the whole line while it shows.
    let room = if s.toast.as_ref().is_some_and(|t| !t.body.is_empty()) { 1 } else { 4 };
    let hints = crate::views::hints(s);
    let skip = hints.len().saturating_sub(room);
    for (label, chord) in hints.into_iter().skip(skip) {
        bar = bar.child(hint(label, chord));
    }
    col().w_full().child(look::rule()).child(bar.live_offset(s.knock.offset()))
}

/// A label with the keys that do it. Pressing it does it too.
fn hint(label: String, chord: &'static str) -> El {
    let mut out = row()
        .key(format!("hint-{chord}"))
        .role("button")
        .label(label.clone())
        .focusable(true)
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .radius(6.0)
        .items_center()
        .hover(ink().iron)
        .child(text(label).font(look::NOTE).color(ink().bone).nowrap());
    for cap in crate::keys::caps(chord) {
        out = out.child(look::cap(&cap));
    }
    out.on_press(move |s: &mut State, tx: &mut Tx| {
        if let Some(ev) = event(chord) {
            crate::input::down(s, &ev, tx);
        }
    })
}

/// The key press a chord stands for.
pub fn event(chord: &str) -> Option<KeyEvent> {
    use rune::{Key, Mods};
    let c = crate::keys::Chord::parse(chord)?;
    let key = match c.key.as_str() {
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "tab" => Key::Tab,
        "delete" => Key::Delete,
        "backspace" => Key::Backspace,
        "space" => Key::Text(" ".into()),
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        k => {
            // Half of a name would pass for a letter.
            let ch = k.parse().ok()?;
            if c.primary { Key::Command(ch) } else { Key::Text(ch.to_string()) }
        }
    };
    Some(KeyEvent {
        key,
        mods: Mods {
            cmd: c.primary,
            ctrl: c.primary && !cfg!(target_os = "macos"),
            alt: c.alt,
            shift: c.shift,
            ..Mods::NONE
        },
    })
}

fn actions(s: &State) -> El {
    let (Some(r), Some(a)) = (s.list().and_then(|l| l.row()), &s.actions) else { return el() };
    let found = crate::input::found(s);
    let sel = a.sel.min(found.len().saturating_sub(1));
    let mut menu = col()
        .key("actions-list")
        .role("listbox")
        .label("Actions")
        .w_full()
        .px(6.0)
        .pb(6.0)
        .gap(1.0)
        .max_h(300.0)
        .scroll(ScrollSpec::default());
    if found.is_empty() {
        menu = menu.child(text("No such action").font(look::BODY).color(ink().ash).padding(10.0));
    }
    for (at, &nth) in found.iter().enumerate() {
        let action = &r.actions[nth];
        let mut line = row()
            .w_full()
            .h(36.0)
            .px(10.0)
            .gap(5.0)
            .items_center()
            .child(text(action.label.clone()).font(look::BODY).color(ink().bone).grow(1.0).truncate());
        let chord = if nth == 0 && action.shortcut.is_empty() { "enter" } else { &action.shortcut };
        if !chord.is_empty() {
            for cap in crate::keys::caps(chord) {
                line = line.child(look::cap(&cap));
            }
        }
        menu = menu.child(
            look::cell(line, at == sel)
                .key(format!("action-{nth}"))
                .role("option")
                .a11y_selected(at == sel)
                .label(action.label.clone())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::input::close_actions(s, tx);
                    crate::views::list::run(s, nth, tx);
                }),
        );
    }
    let field = text_input(&a.query, look::BODY)
        .key("actions-query")
        .label("Find an action")
        .single_line()
        .w_full()
        .color(ink().bone)
        .placeholder("Find an action", ink().ash)
        .on_edit_opt(|s: &mut State| s.actions.as_mut().map(|a| &mut a.query))
        .on_input_change(|s: &mut State, _: &mut Tx| {
            if let Some(a) = &mut s.actions {
                a.sel = 0;
            }
        });
    look::card(
        col()
            .w(330.0)
            .child(row().w_full().h(40.0).px(16.0).items_center().child(field))
            .child(look::rule())
            .child(el().h(6.0))
            .child(menu),
    )
    .key("actions")
    .role("dialog")
    .label(format!("Actions for {}", r.title))
    .pin(None, None, Some(10.0), Some(FOOTER + 6.0))
    .modal(true, |s: &mut State| s.actions = None)
}

/// Icon, headline and a sentence, in the middle of an empty page.
pub fn notice(icon: &str, title: &str, body: &str) -> El {
    col()
        .key("notice")
        .role("status")
        .grow(1.0)
        .w_full()
        .h_full()
        .center()
        .gap(6.0)
        .pb(20.0)
        .child(look::glyph(icon, 44.0, ink().ash))
        .child(el().h(8.0))
        .child(text(title.to_owned()).font(look::PAGE).color(ink().bone))
        .child(text(body.to_owned()).font(look::BODY).color(ink().ash).align(rune::Align::Center).wrap().max_w(400.0))
}

pub fn section_head(name: &str) -> El {
    row()
        .w_full()
        .h(crate::views::list::HEAD)
        .px(14.0)
        .pb(5.0)
        .items_end()
        .child(look::head(name).color(ink().ash).role("heading").level(2))
}

pub const ICON: f32 = 26.0;
pub fn row_icon(s: &State, icon: &str, kind: RowKind, on: bool, scale: f32) -> El {
    match s.icons.look(icon, kind, ICON, scale) {
        crate::icons::Look::Image(image) => el().size(ICON, ICON).pixels_fit(image.pixels(), SurfaceFit::Fit),
        crate::icons::Look::Glyph(name) => {
            el().size(ICON, ICON).center().child(look::glyph(name, 20.0, look::faint(on)))
        }
    }
}

/// A row title with the letters that matched picked out.
pub fn highlighted(title: &str, hits: &[(u16, u16)], on: bool) -> El {
    let tint = if on { ink().bone } else { ink().matched };
    let spans: Vec<Span> = hits
        .iter()
        .filter_map(|&(start, len)| {
            let (start, end) = (usize::from(start), usize::from(start) + usize::from(len));
            // A range the engine got wrong costs its highlight, not the window.
            (len > 0 && title.get(start..end).is_some()).then(|| Span {
                start: start as u32,
                end: end as u32,
                color: Some(tint),
                weight: Some(720.0),
                ..Span::default()
            })
        })
        .collect();
    let line = text(title.to_owned()).color(ink().bone);
    if spans.is_empty() { line } else { line.spans(spans) }
}

pub fn hold_hint(s: &State, h: &Hold) -> El {
    let words = match (h.stage, crate::input::can_hold(s)) {
        (HoldStage::Filling { .. }, _) => "Keep holding",
        (_, true) => "Hold",
        (_, false) => "Press again",
    };
    row()
        .gap(6.0)
        .items_center()
        .child(text(words).font(look::NOTE).color(ink().bone).nowrap())
        .child(look::cap("Enter"))
}

/// At most `most` characters, cut on a character boundary with an ellipsis.
pub fn clip_text(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_owned(),
    }
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

pub fn parse_color(text: &str) -> Option<Color> {
    let hex = text.trim();
    if hex.starts_with('#') { rune::hex(hex) } else { None }
}

pub fn button(key: impl Into<String>, label: &str, how: Press, run: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let label = label.to_owned();
    look::button(row().child(text(label.clone()).font(look::BODY).color(ink().bone).nowrap()), how)
        .key(key.into())
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut State, tx: &mut Tx| {
            run(s, tx);
            crate::host::settle(s);
        })
}

/// A one-line field with a name above it.
pub fn field(
    key: impl Into<String>,
    name: &str,
    hint: &str,
    edit: &TextEdit,
    lens: impl for<'a> Fn(&'a mut State) -> Option<&'a mut TextEdit> + 'static,
    changed: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(text(name.to_owned()).font(look::NOTE).color(ink().ash))
        .child(look::field(input(key, name, hint, edit, lens, changed)).w_full())
}

pub fn input(
    key: impl Into<String>,
    name: &str,
    hint: &str,
    edit: &TextEdit,
    lens: impl for<'a> Fn(&'a mut State) -> Option<&'a mut TextEdit> + 'static,
    changed: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    text_input(edit, look::BODY)
        .key(key.into())
        .label(name.to_owned())
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(ink().bone)
        .placeholder(hint.to_owned(), ink().ash)
        .on_edit_opt(lens)
        .on_input_change(changed)
}

/// A field for text of any length: it takes the room there is and scrolls the rest. Tab leaves it.
pub fn area(
    key: &'static str,
    name: &str,
    hint: &str,
    edit: &TextEdit,
    lens: impl for<'a> Fn(&'a mut State) -> Option<&'a mut TextEdit> + 'static,
    changed: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    look::well(
        // The scrolling belongs around the input: an input that scrolls itself takes no focus.
        col()
            .key(format!("{key}-room"))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .padding(12.0)
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(look::fade(16.0))
            .child(
                text_input(edit, look::MONO)
                    .key(key)
                    .label(name.to_owned())
                    .w_full()
                    .grow(1.0)
                    .return_inserts_newline(true)
                    .color(ink().bone)
                    .placeholder(hint.to_owned(), ink().ash)
                    .on_edit_opt(lens)
                    .on_input_change(changed),
            ),
    )
    .w_full()
    .grow(1.0)
    .min_h(0.0)
}

/// A setting: what it is on the left, its control on the right.
pub fn setting(name: &str, about: &str, control: El) -> El {
    let mut words =
        col().grow(1.0).min_w(0.0).gap(1.0).child(text(name.to_owned()).font(look::TITLE).color(ink().bone));
    if !about.is_empty() {
        words = words.child(text(about.to_owned()).font(look::NOTE).color(ink().ash).wrap());
    }
    row().w_full().gap(24.0).py(11.0).items_center().child(words).child(control)
}

pub fn switch(key: &'static str, name: &str, on: bool, flip: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    look::switch(key, on)
        .key(key)
        .role("switch")
        .label(name.to_owned())
        .checked(on)
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut State, tx: &mut Tx| {
            flip(s, tx);
            crate::host::settle(s);
        })
}

/// One choice out of a few, side by side. Left and Right move between them.
pub fn choices<T: Copy + PartialEq + 'static>(
    key: &'static str,
    name: &str,
    now: T,
    all: &[(T, &'static str)],
    pick: impl Fn(&mut State, T, &mut Tx) + Clone + 'static,
) -> El {
    let mut out = look::tabs().key(key).role("radiogroup").label(name.to_owned()).focus_group().focus_follows();
    for &(value, label) in all {
        let (on, pick) = (value == now, pick.clone());
        out = out.child(
            look::tab(text(label).font(look::BODY).color(ink().bone).nowrap(), on)
                .key(format!("{key}-{label}"))
                .role("radio")
                .checked(on)
                .label(label)
                .focusable(true)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    pick(s, value, tx);
                    crate::host::settle(s);
                }),
        );
    }
    out
}

/// A page's content with room around it, scrolling when it must.
pub fn sheet(key: &'static str) -> El {
    col().key(key).w_full().h_full().px(24.0).pt(10.0).pb(20.0).gap(14.0).scroll(ScrollSpec::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_between_characters() {
        assert_eq!(clip_text("дуже довгий рядок", 4), "дуже…");
        assert_eq!(clip_text("короткий", 40), "короткий");
    }
}
