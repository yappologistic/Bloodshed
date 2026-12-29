//! How the window comes and goes: iron let down on its hanger. It falls the last few points,
//! lands inside a tenth of a second, and the blow starts the heart and brings the blood up in
//! the selected row. Leaving is shorter: it is drawn up and is gone.
//!
//! The reader can type from the first frame: nothing here waits, and only the picture moves.

use rune::{Anim, Curve, El, Live, Spring, Tx, WakeKey, el};
use std::cell::{Cell, RefCell};

use crate::frame::{FLOOD, Next};
use crate::{Frame, Heart, Look, Pool, Skin};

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
const CHANGE: WakeKey = WakeKey::new(0x6f74_6865_7273_6b69);

/// The window putting on another skin.
enum Change {
    None,
    /// Its metal is being forged; nothing shows yet.
    Forging,
    /// Blood is drawn, still below the window, since this time: it needs one frame first.
    Poured(f64, Next),
    /// It covers everything at this time, and then the skin changes under it.
    Rising(f64, Next),
    /// It is gone at this time.
    Draining(f64),
}

/// What the app should do after [`Door::tick`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Knell {
    #[default]
    Nothing,
    /// It landed: the time for a sound.
    Landed,
    /// It is out of sight: hide the window now, then call [`crate::rest`].
    Gone,
    /// A change of skin has come a step further: draw the view again. [`crate::worn`] is the
    /// new skin from the second step on.
    Changed,
}

/// Call [`Door::open`] as the window is shown, [`Door::close`] in place of hiding it, and
/// [`Door::tick`] from the app's `poll`. Wrap everything in the window in [`Door::hang`].
pub struct Door {
    state: Cell<State>,
    change: RefCell<Change>,
    now: Cell<f64>,
    look: Cell<Look>,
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
            change: RefCell::new(Change::None),
            now: Cell::new(0.0),
            look: Cell::default(),
            seen: Live::new(1.0),
            at: Live::new([0.0, 0.0]),
        }
    }

    /// The window is about to be shown. Safe at any moment, also while it is leaving.
    pub fn open(&self, look: Look, tx: &mut Tx) {
        crate::wake();
        self.look.set(look);
        let now = tx.clock();
        self.now.set(now);
        if !matches!(self.state.get(), State::Leaving(_)) {
            self.seen.snap(0.0);
            self.at.snap([0.0, if look.calm() { 0.0 } else { -DROP }]);
        }
        self.state.set(State::Held(now));
        tx.wake_at_key(WAKE, now);
    }

    /// Begins to leave. When [`Door::tick`] says [`Knell::Gone`], hide the window.
    pub fn close(&self, look: Look, tx: &mut Tx) {
        if matches!(self.state.get(), State::Shut | State::Leaving(_)) {
            return;
        }
        self.look.set(look);
        let now = tx.clock();
        self.seen.set(0.0);
        if !look.calm() {
            self.at.set([0.0, -DROP * 0.6]);
        }
        let gone = now + if look.shaded() { LEAVES } else { 0.0 };
        self.state.set(State::Leaving(gone));
        tx.wake_at_key(WAKE, gone);
    }

    /// Puts another skin on, in place of [`crate::wear`]. Nothing changes until its metal is
    /// forged, about a second; then blood rises over the window and the new skin is there when
    /// it drains, a quarter of a second in all. With reduced motion, in `Low` or while the
    /// window is hidden it changes at once. Go on calling [`Door::tick`], also while hidden, and
    /// draw the view again on [`Knell::Changed`] and after this call.
    ///
    /// The newest call counts, and asking for the skin that is worn calls a change off.
    pub fn change(&self, skin: Skin, look: Look, frame: &Frame, tx: &mut Tx) {
        self.look.set(look);
        let forging = frame.forge_ahead(skin);
        if !forging && frame.unprepared() {
            crate::wear(skin);
        }
        let mut change = self.change.borrow_mut();
        if matches!(*change, Change::None | Change::Forging) {
            *change = if forging { Change::Forging } else { Change::None };
        }
        if forging {
            tx.wake_at_key(CHANGE, tx.clock());
        }
    }

    fn step_change(&self, t: f64, frame: &Frame) -> (bool, Option<f64>) {
        let mut change = self.change.borrow_mut();
        match std::mem::replace(&mut *change, Change::None) {
            Change::None => (false, None),
            Change::Forging => match frame.take_next() {
                Some(next) if self.look.get().calm() || self.state.get() == State::Shut => {
                    frame.don(next);
                    (true, None)
                }
                Some(next) => {
                    frame.flood_from(&next);
                    *change = Change::Poured(t, next);
                    (true, Some(t + 0.012))
                }
                None if frame.forging() => {
                    *change = Change::Forging;
                    (false, Some(t + 0.03))
                }
                None => (false, None),
            },
            Change::Poured(since, next) if t < since + 0.008 => {
                *change = Change::Poured(since, next);
                (false, Some(since + 0.012))
            }
            Change::Poured(_, next) => {
                frame.flood_to(1.0);
                let until = t + f64::from(FLOOD);
                *change = Change::Rising(until, next);
                (false, Some(until))
            }
            Change::Rising(until, next) if t < until => {
                *change = Change::Rising(until, next);
                (false, Some(until))
            }
            Change::Rising(_, next) => {
                frame.don(next);
                frame.flood_to(2.0);
                let until = t + f64::from(FLOOD);
                *change = Change::Draining(until);
                (true, Some(until))
            }
            Change::Draining(until) if t < until => {
                *change = Change::Draining(until);
                (false, Some(until))
            }
            Change::Draining(_) => {
                frame.flood_over();
                // Another may have been asked for meanwhile.
                let more = frame.forging();
                if more {
                    *change = Change::Forging;
                }
                (true, more.then_some(t))
            }
        }
    }

    /// Whether the window should take keys: from the moment it is shown until it starts to leave.
    pub fn listens(&self) -> bool {
        !matches!(self.state.get(), State::Shut | State::Leaving(_))
    }

    /// Runs what is due at `t`, `poll`'s clock.
    pub fn tick(&self, t: f64, frame: &Frame, heart: &Heart, pool: Option<&Pool>, tx: &mut Tx) -> Knell {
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
        if knell != Knell::Nothing {
            // One thing at a time.
            if !matches!(*self.change.borrow(), Change::None) {
                tx.wake_at_key(CHANGE, t);
            }
            return knell;
        }
        let (changed, wake) = self.step_change(t, frame);
        if let Some(at) = wake {
            tx.wake_at_key(CHANGE, at);
        }
        if changed { Knell::Changed } else { Knell::Nothing }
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
        let look = self.look.get();
        // Seen at once: a window that fades in slowly feels late, however soon it takes keys.
        let show: Anim = match (look.shaded(), look.reduced) {
            (false, _) => Spring::NONE.into(),
            (true, reduced) => Curve::linear(if reduced { 0.11 } else { 0.06 }).into(),
        };
        // It gathers speed, meets the end of its hanger and gives a hair. Never a bounce.
        let fall: Anim = if look.calm() { Spring::NONE.into() } else { Spring::new(0.105, 0.16).into() };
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

    /// Steps a change of skin until `done`, as `poll` would. Returns when it began and ended to
    /// show, and how many views it asked for.
    fn turn(door: &Door, frame: &Frame, mut t: f64) -> (f64, f64, u32) {
        let (mut first, mut views, start) = (None, 0, t);
        loop {
            let worn = crate::worn();
            let (changed, wake) = door.step_change(t, frame);
            if changed {
                first.get_or_insert(t);
                views += 1;
            } else {
                assert_eq!(crate::worn(), worn, "it changed and nobody was told");
            }
            let Some(next) = wake else { return (first.unwrap_or(t), t, views) };
            assert!(t - start < 60.0, "never finished");
            std::thread::sleep(std::time::Duration::from_secs_f64(next - t));
            t = next;
        }
    }

    // One test, because the skin worn is one for the whole program.
    #[test]
    fn a_skin_waits_for_its_metal_and_then_comes_in_one_go() {
        let look = Look::default();
        let (door, frame) = (Door::new(), Frame::new());
        assert!(!frame.forge_ahead(Skin::Plague) && frame.unprepared(), "no window yet, nothing to forge");
        frame.prepare(look, (200.0, 140.0), 1.0);
        let ask = |skin| {
            let forging = frame.forge_ahead(skin);
            *door.change.borrow_mut() = if forging { Change::Forging } else { Change::None };
            forging
        };
        assert!(!ask(Skin::Garnet), "worn already");

        // The newest call counts, and nothing changes while the metal is on the anvil.
        assert!(ask(Skin::Plague) && ask(Skin::Ossuary));
        assert!(!door.step_change(0.0, &frame).0);
        assert_eq!(crate::worn(), Skin::Garnet);
        let (from, to, views) = turn(&door, &frame, 0.03);
        assert_eq!((crate::worn(), views), (Skin::Ossuary, 3));
        assert!(to - from < 0.32, "took {}", to - from);
        assert!(frame.ready());

        // Called off.
        assert!(ask(Skin::Ashen) && !ask(Skin::Ossuary));
        assert_eq!(turn(&door, &frame, 0.0).2, 0);
        assert_eq!(crate::worn(), Skin::Ossuary);

        // At once, with less motion or out of sight.
        door.look.set(Look { reduced: true, ..look });
        assert!(ask(Skin::Garnet));
        assert_eq!(turn(&door, &frame, 0.0).2, 1);
        assert_eq!(crate::worn(), Skin::Garnet);
    }
}
