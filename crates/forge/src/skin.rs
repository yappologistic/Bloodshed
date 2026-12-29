//! Controls. Each function dresses content the caller supplies and returns an element that is
//! still the caller's: add `key`, `on_press`, focus and accessibility to it as usual.
//!
//! Every plate is lit once by a shader and then left alone, so weak machines get it too. Its
//! painted twin, underneath, is what the software painter shows.

use rune::live::Binding;
use rune::{Color, El, ElementShader, Live, Shadow, Spring, el, row, text};

use crate::{Look, ink, motion, script, shaders, skins};

/// What a surface is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plate {
    /// Raised iron.
    Iron,
    /// A trough cut into iron.
    Trough,
    /// Dark red enamel, fired deep into an iron cartouche with a gold pin at each end.
    Garnet,
    /// Iron with blood standing in the groove inside its edge.
    Bled,
    /// A dark sheet rimmed in iron and a silver line.
    Card,
    /// A small round boss of dull iron.
    Boss,
    /// Wax, stamped with the nail.
    Wax,
    /// A round iron socket for a stone, held by four gold prongs.
    Socket,
    /// A small cut garnet.
    Stone,
    /// A channel in iron, blood in it up to a level.
    Channel,
    /// An iron rail, a thread of blood along it up to a level.
    Rail,
    /// Iron links.
    Chain,
}

pub(crate) fn grey(l: f32) -> Color {
    Color { r: l, g: l * 0.94, b: l * 1.02, a: 1.0 }
}
pub(crate) fn red(l: f32) -> Color {
    Color { r: l, g: l * 0.02, b: l * 0.05, a: 1.0 }
}

/// A bare surface that fills its parent. Put it first in a stack, content after it. `corner` is
/// the size of the notch in points; negative gives round ends. `seed` varies the wear.
pub fn plate(plate: Plate, corner: f32, seed: f32) -> El {
    surface(plate, corner, seed, None)
}

fn over(e: El) -> El {
    e.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).inert()
}

fn surface(plate: Plate, corner: f32, seed: f32, on: Option<&Live<f32>>) -> El {
    let (base, s) = dressed(plate, corner);
    let s = match on {
        Some(on) => s.live_f32(on.smooth(motion::SEEP).rest_within(0.004)),
        None => s.uniform_f32(0.0),
    };
    base.shader(s.uniform_f32(seed))
}

/// The level of a rail, a channel or a chain in its painted twin. A shader stands in for all that
/// is inside its element, so this shows only where there is none.
fn filled(base: El, level: impl Into<Binding<f32>>, inset: f32) -> El {
    let m = skins::worn().matter();
    let bar = el().pin(Some(inset), Some(inset), Some(inset), Some(inset)).radius(99.0).origin(0.0, 0.5);
    base.child(bar.gradient(m.dyed(red(0.52)), m.dyed(red(0.24))).live_w_frac(level))
}

/// The painted twin, and a shader that still wants its level and its seed.
fn dressed(plate: Plate, corner: f32) -> (El, ElementShader) {
    let base = over(el()).radius(if corner < 0.0 { 99.0 } else { corner * 0.6 });
    let m = skins::worn().matter();
    let (grey, red) = (|l| m.plated(grey(l)), |l| m.dyed(red(l)));
    let (rim, under) = (grey(0.16), grey(0.012));
    let base = match plate {
        Plate::Iron => base.gradient(grey(0.034), grey(0.012)).border_gradient(1.0, rim, under),
        Plate::Bled => base.gradient(grey(0.030), grey(0.011)).border_gradient(1.0, rim, ink().garnet),
        Plate::Trough => base.fill(grey(0.0028)).border_gradient(1.0, under, grey(0.075)),
        Plate::Garnet => base.gradient(red(0.075), red(0.17)).border_gradient(1.0, red(0.42), red(0.05)),
        Plate::Card => base.fill(grey(0.0036)).border_gradient(1.5, rim, under),
        Plate::Boss => base.radius(99.0).gradient(grey(0.085), grey(0.020)).border_gradient(1.0, rim, under),
        Plate::Wax => base.radius(99.0).gradient(red(0.34), red(0.10)),
        Plate::Socket => base.radius(99.0).fill(grey(0.0028)).border_gradient(3.0, grey(0.11), under),
        Plate::Stone => base.radius(99.0).gradient(red(0.05), red(0.30)),
        Plate::Channel | Plate::Rail => base.radius(99.0).fill(grey(0.006)).border_gradient(1.0, under, grey(0.075)),
        Plate::Chain => base.radius(99.0).fill(grey(0.0028)).border_gradient(1.0, grey(0.16), grey(0.05)),
    };
    let s = ElementShader::new(shaders::PLATE.worn()).uniform_f32(f32::from(plate as u8)).uniform_f32(corner);
    (base, s)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Button {
    #[default]
    Plain,
    /// The one thing this view is for.
    Primary,
    /// It destroys something.
    Danger,
}

/// Height of a button or a field, in points.
pub const CONTROL: f32 = 34.0;

/// The keyboard's ring: a pale line outside the edge.
pub fn focus(e: El) -> El {
    e.focus_ring(1.5, 2.0, ink().matched).focus_ring_radius(5.0)
}

pub fn button(look: Look, kind: Button, content: El) -> El {
    let of = match kind {
        Button::Plain => Plate::Iron,
        Button::Primary => Plate::Garnet,
        Button::Danger => Plate::Bled,
    };
    let e = row()
        .h(CONTROL)
        .px(16.0)
        .gap(8.0)
        .items_center()
        .justify_center()
        .child(plate(of, 5.0, f32::from(kind as u8) + 1.0))
        .child(content)
        .hover_brightness(1.22)
        .press_brightness(0.82);
    // Iron gives under the thumb, a little.
    focus(if look.reduced { e } else { e.press_offset(0.0, 1.0) })
}

/// Behind selected text.
pub fn selection() -> Color {
    skins::worn().matter().dyed(Color { r: 0.22, g: 0.006, b: 0.014, a: 0.85 })
}

/// Around a text input the caller supplies. The caret is fresh blood.
pub fn field(input: El) -> El {
    row()
        .h(CONTROL)
        .px(12.0)
        .items_center()
        .child(plate(Plate::Trough, 5.0, 4.0))
        .child(input.caret(ink().arterial, selection()))
        .focus_within_ring(1.5, 1.0, Color { a: 0.75, ..ink().matched })
        .focus_ring_radius(5.0)
}

/// A setting that is on or off: a trough that fills with blood, and an iron boss that takes a
/// stone as it slides over.
pub struct Switch {
    on: Live<f32>,
    at: Live<[f32; 2]>,
}

impl Switch {
    pub const SIZE: (f32, f32) = (46.0, 24.0);

    pub fn new(on: bool) -> Switch {
        Switch { on: Live::new(f32::from(u8::from(on))), at: Live::new(Switch::seat(on)) }
    }
    fn seat(on: bool) -> [f32; 2] {
        [if on { 22.0 } else { 0.0 }, 0.0]
    }
    /// Moves it. Free when nothing changed, so `view` may call it with the stored setting.
    pub fn set(&self, on: bool) {
        self.on.set(f32::from(u8::from(on)));
        self.at.set(Switch::seat(on));
    }
    pub fn el(&self, look: Look) -> El {
        let slide = if look.reduced { Spring::NONE } else { motion::IRON.with_duration(0.20) };
        let shown = || self.on.smooth(motion::SEEP).rest_within(0.004);
        let e = el().size(Switch::SIZE.0, Switch::SIZE.1).child(surface(Plate::Trough, -1.0, 5.0, Some(&self.on)));
        let knob = el()
            .absolute(2.0, 2.0)
            .size(20.0, 20.0)
            .live_offset(self.at.smooth(slide).rest_within(0.05))
            .inert()
            .child(plate(Plate::Boss, 0.0, 6.0))
            .child(over(el()).child(plate(Plate::Stone, 0.0, 7.0)).live_opacity(shown()));
        focus(e.child(knob)).focus_ring_radius(14.0)
    }
}

/// Across the socket of a [`Check`] and the knob of a [`Slider`].
const SOCKET: f32 = 22.0;

/// A choice that is made or not: a socket, empty or holding a stone.
pub struct Check {
    on: Live<f32>,
}

impl Check {
    pub const SIZE: f32 = SOCKET;

    pub fn new(on: bool) -> Check {
        Check { on: Live::new(f32::from(u8::from(on))) }
    }
    /// Free when nothing changed, so `view` may call it with the stored setting.
    pub fn set(&self, on: bool) {
        self.on.set(f32::from(u8::from(on)));
    }
    pub fn el(&self) -> El {
        let stone = over(el()).child(plate(Plate::Stone, 0.0, 3.0));
        let e = el()
            .size(SOCKET, SOCKET)
            .child(plate(Plate::Socket, 0.0, 1.0))
            .child(stone.live_opacity(self.on.smooth(motion::SEEP).rest_within(0.004)));
        focus(e).focus_ring_radius(99.0)
    }
}

/// An amount: a garnet in its socket, running on an iron rail.
///
/// Give the element `on_drag` and `on_step`, and turn the pointer into a value with
/// [`Slider::value`].
pub struct Slider {
    level: Live<f32>,
    at: Live<[f32; 2]>,
}

impl Slider {
    pub const HEIGHT: f32 = SOCKET;

    /// `value` is 0..=1.
    pub fn new(value: f32) -> Slider {
        Slider { level: Live::new(value.clamp(0.0, 1.0)), at: Live::new([0.0, 0.0]) }
    }
    /// The value under a pointer `x` points from the left of a slider `w` points wide.
    pub fn value(x: f32, w: f32) -> f32 {
        ((x - SOCKET * 0.5) / (w - SOCKET).max(1.0)).clamp(0.0, 1.0)
    }
    fn seat(value: f32, w: f32) -> f32 {
        value * (w - SOCKET).max(0.0)
    }
    /// Shows `value`, 0..=1, on a rail `w` points long. The stone is always exactly under the
    /// pointer: nothing here lags.
    pub fn el(&self, value: f32, w: f32) -> El {
        let value = value.clamp(0.0, 1.0);
        self.level.set(value);
        self.at.set([Slider::seat(value, w), 0.0]);
        let (base, s) = dressed(Plate::Rail, 0.0);
        let knob = el()
            .absolute(0.0, 0.0)
            .size(SOCKET, SOCKET)
            .live_offset(&self.at)
            .inert()
            .child(plate(Plate::Socket, 0.0, 2.0))
            .child(plate(Plate::Stone, 0.0, 5.0));
        let e = el()
            .size(w, SOCKET)
            .child(filled(base, &self.level, 8.0).shader(s.live_f32(&self.level).uniform_f32(1.0)))
            .child(knob);
        focus(e).focus_ring_radius(12.0)
    }
}

/// How far along a job is: blood let into a channel. For work of unknown length use a
/// [`Vein`](crate::Vein).
pub struct Channel {
    level: Live<f32>,
}

impl Channel {
    pub const HEIGHT: f32 = 14.0;

    pub fn new(level: f32) -> Channel {
        Channel { level: Live::new(level.clamp(0.0, 1.0)) }
    }
    /// 0..=1. The blood runs to it.
    pub fn set(&self, level: f32) {
        self.level.set(level.clamp(0.0, 1.0));
    }
    pub fn el(&self, look: Look, w: f32) -> El {
        let run = if look.reduced { Spring::NONE } else { motion::TAIL };
        let (base, s) = dressed(Plate::Channel, 0.0);
        let level = || self.level.smooth(run).rest_within(0.001);
        let shader = s.live_f32(level()).uniform_f32(2.0);
        el().size(w, Channel::HEIGHT).inert().child(filled(base, level(), 3.0).shader(shader))
    }
}

/// Height of a chain, in points.
pub const CHAIN: f32 = 12.0;

/// Links as wide as the caller makes them, parting when the level nears 1. See
/// [`Fill::chain`](crate::Fill::chain).
pub(crate) fn chain(level: impl Fn() -> Binding<f32>) -> El {
    let (base, s) = dressed(Plate::Chain, 0.0);
    el().h(CHAIN).inert().child(filled(base, level(), 3.0).shader(s.live_f32(level()).uniform_f32(1.0)))
}

/// Holds [`tab`]s: add them as children.
pub fn tabs() -> El {
    row().h(CONTROL).px(3.0).gap(2.0).items_center().child(plate(Plate::Trough, 5.0, 8.0))
}
pub fn tab(selected: bool, content: El) -> El {
    let mut e = row().h(CONTROL - 6.0).px(14.0).items_center();
    if selected {
        e = e.child(plate(Plate::Iron, 4.0, 9.0));
    }
    focus(e.child(content).hover_brightness(1.2))
}

/// One key of a shortcut.
pub fn key(label: &str) -> El {
    row()
        .h(20.0)
        .min_w(20.0)
        .px(6.0)
        .items_center()
        .justify_center()
        .child(plate(Plate::Iron, 3.0, 10.0))
        .child(text(label).font(script::SMALL).color(ink().bone))
}

const FALL: Shadow =
    Shadow { x: 0.0, y: 10.0, blur: 28.0, spread: 0.0, color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.55 }, inset: false };

/// The shadow is cast by a plain shape under the plate, because a shaded element draws only
/// inside its own box.
fn raised(of: Plate, corner: f32, seed: f32) -> El {
    over(el()).child(over(el()).radius(corner).fill(ink().void).box_shadow(FALL)).child(plate(of, corner, seed))
}

/// A menu, a sheet of actions, any raised surface with things on it.
pub fn card(content: El) -> El {
    el().px(9.0).py(9.0).child(raised(Plate::Card, 7.0, 11.0)).child(content)
}

/// A short message. `bad` is for something that failed.
pub fn toast(bad: bool, content: El) -> El {
    row()
        .min_h(38.0)
        .px(18.0)
        .gap(10.0)
        .items_center()
        .child(raised(if bad { Plate::Bled } else { Plate::Card }, 6.0, 12.0))
        .child(content)
}

/// A hairline that thins to nothing at both ends.
pub fn divider() -> El {
    let clear = Color { a: 0.0, ..ink().silver };
    let mid = Color { a: 0.16, ..ink().silver };
    el().h(1.0)
        .w_full()
        .inert()
        .linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, clear), (0.12, mid), (0.88, mid), (1.0, clear)])
}

/// The title of a group in a list or a page. Its capitals are the plain ones: at this size the
/// broken A reads as an R.
pub fn head(label: &str) -> El {
    let title = text(label).font(script::HEAD).font_features([(*b"ss01", 1)]).color(ink().ash);
    row().h(30.0).px(14.0).items_center().child(title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_seats_stay_inside_the_trough() {
        for on in [false, true] {
            let x = 2.0 + Switch::seat(on)[0];
            assert!(x >= 2.0 && x + 20.0 <= Switch::SIZE.0 - 2.0);
        }
        assert_ne!(Switch::seat(true), Switch::seat(false));
    }

    #[test]
    fn slider_puts_the_stone_under_the_pointer() {
        let w = 240.0;
        for v in [0.0, 0.25, 0.5, 1.0] {
            let middle = Slider::seat(v, w) + SOCKET * 0.5;
            assert!((Slider::value(middle, w) - v).abs() < 1e-5);
        }
        assert_eq!(Slider::value(-50.0, w), 0.0);
        assert_eq!(Slider::value(900.0, w), 1.0);
    }

    #[test]
    fn plate_kinds_match_the_shader() {
        let wgsl = include_str!("wgsl/plate.wgsl");
        for (kind, name) in [
            (Plate::Iron, "0 raised iron"),
            (Plate::Trough, "1 a trough"),
            (Plate::Garnet, "2 enamel"),
            (Plate::Bled, "3 iron with blood"),
            (Plate::Card, "4 a card"),
            (Plate::Boss, "5 dull boss"),
            (Plate::Wax, "6 wax"),
            (Plate::Socket, "7 a socket"),
            (Plate::Stone, "8 a cut stone"),
            (Plate::Channel, "9 a channel"),
            (Plate::Rail, "10 a rail"),
            (Plate::Chain, "11 a chain"),
        ] {
            assert!(wgsl.contains(name) && name.starts_with(&(kind as u8).to_string()), "{name}");
        }
    }
}
