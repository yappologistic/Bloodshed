//! How each material moves, and the named moves built from them.
//!
//! Iron is heavy and settles once. Silver is quick. Blood is viscous: it runs over the mark and
//! drags a tail, which is several springs of different age pulling on one body.

use rune::live::Binding;
use rune::{Anim, Curve, Live, Spring, SpringPair, Transition};
use std::time::Duration;

/// Heavy, no overshoot worth seeing.
pub const IRON: Spring = Spring::new(0.34, 0.04);
/// Light and exact.
pub const SILVER: Spring = Spring::new(0.18, 0.0);
/// The front of a moving body of blood.
pub const BLOOD: Spring = Spring::new(0.17, 0.10);
/// The strands behind it, near to far.
pub const STRANDS: [Spring; 4] =
    [Spring::new(0.27, 0.06), Spring::new(0.36, 0.0), Spring::new(0.31, 0.04), Spring::new(0.42, 0.0)];
/// The old puddle letting go.
pub const TAIL: Spring = Spring::new(0.38, 0.0);
/// The last drop.
pub const DRIP: Spring = Spring::new(0.52, 0.0);
/// Blood soaking into stone or out of it.
pub const SEEP: Spring = Spring::new(0.24, 0.0);

/// What a view does. Reduced motion never travels: it seeps in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// The window appears, under 180 ms.
    Open,
    Close,
    /// Into an action or a sub-view.
    Push,
    /// Back out.
    Pop,
    /// The result list changed.
    Results,
}

fn seep(secs: f32) -> Transition {
    Transition::opacity().springs(SpringPair::new(Spring::new(secs, 0.0), Spring::new(secs * 0.75, 0.0)))
}

fn carried(x: f32, y: f32, enter: Spring, exit: Spring) -> Transition {
    Transition::opacity().combined(Transition::offset(x, y)).springs(SpringPair::new(enter, exit))
}

fn slab(x: f32, enter: Spring) -> Transition {
    let comes = Transition::opacity().combined(Transition::offset(x, 0.0));
    Transition::asymmetric(comes, Transition::opacity()).springs(SpringPair::new(enter, Spring::new(0.03, 0.0)))
}

impl Move {
    /// A Rune transition for the element that makes this move. Rune plays it when a key or the
    /// pointer caused the change; for one that arrived by itself, call `tx.animated()`.
    pub fn transition(self, reduced: bool) -> Transition {
        match (self, reduced) {
            (Move::Open | Move::Push | Move::Pop, true) => seep(0.12),
            (Move::Close | Move::Results, true) => seep(0.08),
            // Set down from just above: weight, not zoom.
            (Move::Open, false) => carried(0.0, -7.0, Spring::new(0.15, 0.0), Spring::new(0.10, 0.0)),
            (Move::Close, false) => carried(0.0, 4.0, Spring::new(0.11, 0.0), Spring::new(0.10, 0.0)),
            // A slab pushed in from the side. The old page is out of the way in two frames, or the
            // two would be read through each other.
            (Move::Push, false) => slab(46.0, Spring::new(0.17, 0.10)),
            (Move::Pop, false) => slab(-34.0, Spring::new(0.16, 0.08)),
            (Move::Results, false) => seep(0.10),
        }
    }
}

/// It could not be done: iron struck from the side, that rings twice and is still.
///
/// Give [`Knock::offset`] to `live_offset` of whatever refused (the query row, a sheet) and call
/// [`Knock::strike`]. With reduced motion nothing moves; the sound and the message remain.
pub struct Knock {
    at: Live<[f32; 2]>,
}

impl Default for Knock {
    fn default() -> Knock {
        Knock::new()
    }
}

impl Knock {
    /// How far the blow throws it, in points.
    const THROW: f32 = 7.0;

    pub fn new() -> Knock {
        Knock { at: Live::new([0.0, 0.0]) }
    }
    pub fn strike(&self, reduced: bool) {
        if !reduced {
            self.at.pulse([Knock::THROW, 0.0], [0.0, 0.0], Duration::from_millis(34));
        }
    }
    pub fn offset(&self) -> Binding<[f32; 2]> {
        self.at.smooth(Spring::new(0.07, 0.0)).rest(Spring::new(0.17, 0.62)).rest_within(0.08)
    }
}

/// Anything measured in seconds of holding: linear, so the hand can judge it.
pub fn hold(seconds: f32) -> Anim {
    Curve::linear(seconds).into()
}
