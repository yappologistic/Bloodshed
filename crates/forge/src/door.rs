//! How the window comes and goes: iron let down on its hanger. It falls the last few points,
//! lands inside a tenth of a second, and the blow starts the heart and brings the blood up in
//! the selected row. Leaving is shorter: it is drawn up and is gone.
//!
//! The reader can type from the first frame: nothing here waits, and only the picture moves.

use rune::{Anim, Curve, El, Live, Spring, Tx, WakeKey, el};
use std::cell::Cell;

use crate::{Heart, Look, Pool};

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Shut,
    /// Placed above its rest and not yet let go: it needs one frame on screen first.
    Held(f64),
    /// Falling, until this time.
    Falling(f64),
    Open,
    /// Leaving, until this time.
    Leaving(f64),
}

/// Seconds from letting go to the blow.
const LANDS: f64 = 0.095;
/// Seconds a departure takes.
const LEAVES: f64 = 0.11;
/// Height it falls from, in points. The frame's shadow has room for it.
const DROP: f32 = 13.0;
const WAKE: WakeKey = WakeKey::new(0x6875_6e67_646f_6f72);

/// What the app should do after [`Door::tick`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Knell {
    #[default]
    Nothing,
    /// It landed: the time for a sound.
    Landed,
    /// It is out of sight: hide the window now.
    Gone,
}

/// Call [`Door::open`] as the window is shown, [`Door::close`] in place of hiding it, and
/// [`Door::tick`] from the app's `poll`. Wrap everything in the window in [`Door::hang`].
pub struct Door {
    state: Cell<State>,
    now: Cell<f64>,
    reduced: Cell<bool>,
    seen: Live<f32>,
    at: Live<[f32; 2]>,
}

impl Default for Door {
    fn default() -> Door {
        Door::new()
    }
}

impl Door {
    /// Starts open, for a window that is simply there.
    pub fn new() -> Door {
        Door {
            state: Cell::new(State::Open),
            now: Cell::new(0.0),
            reduced: Cell::new(false),
            seen: Live::new(1.0),
            at: Live::new([0.0, 0.0]),
        }
    }

    /// The window is about to be shown. Safe at any moment, also while it is leaving.
    pub fn open(&self, look: Look, tx: &mut Tx) {
        self.reduced.set(look.reduced);
        let now = tx.clock();
        self.now.set(now);
        if !matches!(self.state.get(), State::Leaving(_)) {
            self.seen.snap(0.0);
            self.at.snap([0.0, if look.reduced { 0.0 } else { -DROP }]);
        }
        self.state.set(State::Held(now));
        tx.wake_at_key(WAKE, now);
    }

    /// Begins to leave. When [`Door::tick`] says [`Knell::Gone`], hide the window.
    pub fn close(&self, look: Look, tx: &mut Tx) {
        if matches!(self.state.get(), State::Shut | State::Leaving(_)) {
            return;
        }
        self.reduced.set(look.reduced);
        let now = tx.clock();
        self.seen.set(0.0);
        if !look.reduced {
            self.at.set([0.0, -DROP * 0.6]);
        }
        self.state.set(State::Leaving(now + LEAVES));
        tx.wake_at_key(WAKE, now + LEAVES);
    }

    /// Whether the window should take keys: from the moment it is shown until it starts to leave.
    pub fn listens(&self) -> bool {
        !matches!(self.state.get(), State::Shut | State::Leaving(_))
    }

    /// Runs what is due at `t`, `poll`'s clock.
    pub fn tick(&self, t: f64, heart: &Heart, pool: Option<&Pool>, tx: &mut Tx) -> Knell {
        let (knell, wake) = self.step(t);
        if let Some(at) = wake {
            tx.wake_at_key(WAKE, at);
        }
        if knell == Knell::Landed {
            heart.strike();
            if let Some(pool) = pool {
                pool.well();
            }
        }
        knell
    }

    fn step(&self, t: f64) -> (Knell, Option<f64>) {
        let before = self.now.replace(t);
        match self.state.get() {
            // The same poll that placed it: come back for the next frame.
            State::Held(since) if t <= since || before == since && t - since < 0.004 => {
                (Knell::Nothing, Some(since + 0.008))
            }
            State::Held(_) => {
                self.seen.set(1.0);
                self.at.set([0.0, 0.0]);
                self.state.set(State::Falling(t + LANDS));
                (Knell::Nothing, Some(t + LANDS))
            }
            State::Falling(until) if t >= until => {
                self.state.set(State::Open);
                (Knell::Landed, None)
            }
            State::Leaving(until) if t >= until => {
                self.state.set(State::Shut);
                (Knell::Gone, None)
            }
            State::Falling(until) | State::Leaving(until) => (Knell::Nothing, Some(until)),
            State::Shut | State::Open => (Knell::Nothing, None),
        }
    }

    /// Hangs the window's whole content, `size` points, on the door.
    pub fn hang(&self, size: (f32, f32), content: El) -> El {
        let reduced = self.reduced.get();
        // Seen at once: a window that fades in slowly feels late, however soon it takes keys.
        let show: Anim = Curve::linear(if reduced { 0.11 } else { 0.06 }).into();
        // It gathers speed, meets the end of its hanger and gives a hair. Never a bounce.
        let fall: Anim = if reduced { Spring::NONE.into() } else { Spring::new(0.105, 0.16).into() };
        el().size(size.0, size.1)
            .child(content)
            .live_opacity(self.seen.smooth_with(show))
            .live_offset(self.at.smooth_with(fall).rest_within(0.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the steps as `poll` would, each at the wake the last one asked for.
    fn run(door: &Door, mut t: f64) -> (Knell, f64) {
        for _ in 0..10 {
            let (knell, wake) = door.step(t);
            if knell != Knell::Nothing {
                return (knell, t);
            }
            t = wake.expect("a door that moves asks to be woken");
        }
        panic!("it never arrived");
    }

    #[test]
    fn lands_within_the_time_given_and_then_sleeps() {
        let door = Door::new();
        door.now.set(5.0);
        door.state.set(State::Held(5.0));
        assert!(door.listens(), "typing works before it lands");
        let (knell, at) = run(&door, 5.0);
        assert_eq!(knell, Knell::Landed);
        assert!(at - 5.0 < 0.18, "took {}", at - 5.0);
        assert_eq!((door.seen.get(), door.at.get()), (1.0, [0.0, 0.0]));
        assert_eq!(door.step(at + 1.0), (Knell::Nothing, None));
    }

    #[test]
    fn is_gone_once_and_stops_listening_at_once() {
        let door = Door::new();
        door.state.set(State::Leaving(3.0 + LEAVES));
        assert!(!door.listens());
        assert_eq!(door.step(3.0).0, Knell::Nothing);
        assert_eq!(run(&door, 3.0).0, Knell::Gone);
        assert_eq!(door.step(9.0), (Knell::Nothing, None));
    }
}
