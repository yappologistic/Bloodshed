//! What the app asks of `forge`, under names that say what a thing is for. Views use only this.

use crate::state::State;
use bloodshed_forge::script;
use bloodshed_forge::skin::{self, Button, Plate, Switch};
use bloodshed_forge::sound;
pub use bloodshed_forge::{Fill, Look, Pool, ink};
use rune::tok::TextStyle;
use rune::{Color, El, col, el, row, text};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

pub const EDGE: f32 = 6.0;
pub const CELL: f32 = 76.0;
pub const PREVIEW: f32 = 330.0;

pub const QUERY: TextStyle = script::QUERY;
pub const TITLE: TextStyle = script::ROW;
pub const BODY: TextStyle = script::BODY;
pub const NOTE: TextStyle = script::NOTE;
pub const MONO: TextStyle = script::MONO;
pub const ANSWER: TextStyle = script::ANSWER;
const HEAD: TextStyle = script::HEAD;
pub const PAGE: TextStyle = script::TITLE;
pub const WORDMARK: TextStyle = script::WORDMARK;
pub const EMOJI: TextStyle = TextStyle { size: 30.0, line_height: 38.0, ..script::ROW };

thread_local! {
    /// How the window is drawn this frame. Set once at the top of the view.
    static NOW: Cell<Look> = const { Cell::new(Look { quality: bloodshed_forge::Quality::Full, reduced: false }) };
    /// Switches keep where they are between frames, by key.
    static SWITCHES: RefCell<HashMap<String, Switch>> = RefCell::default();
}
pub fn of(s: &State) -> Look {
    Look { quality: s.quality(), reduced: s.reduced_motion() }
}
pub fn begin(s: &State) {
    NOW.set(of(s));
}
pub fn now() -> Look {
    NOW.get()
}
/// Lets go of what only a visible window needs.
pub fn rest() {
    SWITCHES.with_borrow_mut(HashMap::clear);
}

/// A small heading, in the plain capitals of the face: its round A is read as an R at this size.
pub fn head(words: impl Into<String>) -> El {
    text(words.into()).font(HEAD).font_features([(*b"ss01", 1)])
}

/// How wide a list fades at an edge with more behind it. The fade comes and goes with the length of
/// the list, and each time the whole window is painted again: too dear for a letter typed without a
/// card.
pub fn fade(width: f32) -> f32 {
    if now().quality == bloodshed_forge::Quality::Full { width } else { 0.0 }
}

/// The quieter text on a row.
pub fn faint(on: bool) -> Color {
    if on { ink().ash_on_blood } else { ink().ash }
}

pub use bloodshed_forge::sound::Sound;
pub fn sound(s: &State, which: Sound) {
    if s.settings.sounds {
        sound::play(which);
    }
}

/// Something selected where no pool flows, a tab or a menu line, is red enamel.
pub fn cell(body: El, on: bool) -> El {
    if on {
        el().w_full().child(skin::plate(Plate::Garnet, 5.0, 3.0)).child(body)
    } else {
        body.radius(5.0).hover(ink().iron)
    }
}
/// The same for one square of a grid.
pub fn tile(content: El, on: bool) -> El {
    let base = el().w_full().h_full().center();
    if on {
        base.child(skin::plate(Plate::Garnet, 5.0, 3.0)).child(content)
    } else {
        base.radius(5.0).hover(ink().iron).child(content)
    }
}
/// A piece of a layout: iron, or enamel when it is the one that keys move.
pub fn slab(on: bool, seed: f32) -> El {
    skin::plate(if on { Plate::Garnet } else { Plate::Iron }, 7.0, 20.0 + seed)
}
/// The hollow that something is set in.
pub fn trough() -> El {
    skin::plate(Plate::Trough, 6.0, 6.0)
}
/// The heart in its thorns.
pub fn crest(size: f32) -> El {
    thread_local!(static ART: rune::Pixels = {
        let art = image::load_from_memory(include_bytes!("../assets/heart.png")).expect("our own picture").into_rgba8();
        rune::Pixels::from_rgba(art.width(), art.height(), art.into_raw())
    });
    ART.with(|art| el().size(size, size).pixels_fit(art, rune::SurfaceFit::Fit)).inert()
}
pub fn rule() -> El {
    skin::divider()
}
pub fn upright() -> El {
    el().w(1.0).h_full().fill(ink().seam)
}
pub fn cap(label: &str) -> El {
    skin::key(label)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Normal,
    Main,
    Danger,
}
pub fn button(content: El, how: Press) -> El {
    skin::button(
        now(),
        match how {
            Press::Normal => Button::Plain,
            Press::Main => Button::Primary,
            Press::Danger => Button::Danger,
        },
        content,
    )
}
pub fn field(input: El) -> El {
    skin::field(input)
}
/// Sunken ground under what is added next. `base` has to be empty still.
pub fn sunk(base: El) -> El {
    base.child(skin::plate(Plate::Trough, 5.0, 4.0))
}
/// Sunken ground for a page of text.
pub fn well(body: El) -> El {
    el().child(skin::plate(Plate::Trough, 5.0, 4.0)).child(body.w_full().h_full())
}
pub fn card(body: El) -> El {
    skin::card(body)
}
pub fn tabs() -> El {
    skin::tabs()
}
pub fn tab(content: El, on: bool) -> El {
    skin::tab(on, content)
}
pub fn switch(key: &str, on: bool) -> El {
    SWITCHES.with_borrow_mut(|all| {
        let held = all.entry(key.to_owned()).or_insert_with(|| Switch::new(on));
        held.set(on);
        held.el(now())
    })
}
/// A drawn sign for a kind of thing.
pub fn glyph(name: &str, size: f32, color: Color) -> El {
    match bloodshed_forge::glyph::named(name) {
        Some(sign) => rune::icon(sign, size).color(color).inert(),
        None => el().size(size, size).inert(),
    }
}
pub fn wordmark() -> El {
    text("Bloodshed").font(WORDMARK).color(ink().bone)
}
/// Two columns with a seam between.
pub fn split(left: El, right: El) -> El {
    row().w_full().h_full().child(left).child(upright()).child(col().grow(1.0).min_w(0.0).h_full().child(right))
}
