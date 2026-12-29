//! The mark, and how it arrives the first time someone opens the app: the stone is set down in
//! its seat, the thorns close round it, and it beats once. It is garnet in every skin.

use rune::{Anim, Curve, El, ElementShader, Live, ShaderSpec, Spring, Tx, WakeKey, el};
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crate::cache::kept;
use crate::picture::{Packed, Picture};
use crate::smithy::crest::{assemble, canes, metal, setting, sheet};
use crate::smithy::stroke::Stroke;
use crate::{Look, motion};

fn crest_wgsl() -> &'static ShaderSpec {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    SPEC.get_or_init(|| ShaderSpec::new(include_str!("wgsl/crest.wgsl")))
}

/// Seconds from letting go to the blow, for the thorns to close, from there to the beat, and
/// from the first sound of the beat to the second.
const LANDS: f64 = 0.15;
const CLOSES: f32 = 0.46;
const HUSH: f64 = 0.16;
const DUB: f64 = 0.17;
/// Height it falls from, in points.
const DROP: f32 = 30.0;
const WAKE: WakeKey = WakeKey::new(0x6372_6573_745f_5f5f);

/// What was just heard, for a caller that wants to sound it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stir {
    #[default]
    Nothing,
    Landed,
    /// The thorns closed.
    Closed,
    Beat,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// Hidden, or there for good.
    Still,
    /// Asked for; its metal may not be ready.
    Waiting,
    /// On screen but not let go. This and the rest last until the time given.
    Held(f64),
    Falling(f64),
    Closing(f64),
    Hushed(f64),
    Beating(f64),
}

/// Call [`Crest::arrive`] when the page with it opens and [`Crest::tick`] from the app's `poll`.
/// Drop it with the page: nothing of it is kept.
pub struct Crest {
    stone: Picture,
    thorns: Picture,
    px: Cell<u32>,
    /// The size that is ready.
    done: Arc<AtomicU32>,
    state: Cell<State>,
    reduced: Cell<bool>,
    seen: Live<f32>,
    at: Live<[f32; 2]>,
    closed: Live<f32>,
    beat: Live<f32>,
}

impl Default for Crest {
    fn default() -> Crest {
        Crest::new()
    }
}

impl Crest {
    /// Simply there, whole.
    pub fn new() -> Crest {
        Crest {
            stone: Picture::new(),
            thorns: Picture::new(),
            px: Cell::new(0),
            done: Arc::default(),
            state: Cell::new(State::Still),
            reduced: Cell::new(false),
            seen: Live::new(1.0),
            at: Live::new([0.0, 0.0]),
            closed: Live::new(1.0),
            beat: Live::new(0.0),
        }
    }

    /// Forges it for `size` points, if it is not already. Call it as early as a first run is known.
    pub fn prepare(&self, size: f32, scale: f32) {
        let px = ((size * scale).round() as u32).clamp(16, 1024);
        if self.px.replace(px) == px {
            return;
        }
        let (stone, thorns, done) = (self.stone.clone(), self.thorns.clone(), self.done.clone());
        let work = move || {
            let s = sheet();
            let forge = |strokes: &[Stroke]| metal(&s, strokes, px as usize);
            let layer = |stone, strokes: &[Stroke]| Packed::new(px, px, &assemble(&s, None, stone, &forge(strokes)));
            let set = kept(&format!("crest-{px}"), || Some(vec![layer(true, &setting(&s)), layer(false, &canes(&s))]));
            for (to, packed) in [stone, thorns].iter().zip(set.into_iter().flatten()) {
                to.hang(packed);
            }
            done.store(px, Ordering::Release);
        };
        if rune::is_headless() { work() } else { drop(std::thread::spawn(work)) }
    }

    /// Lets it come in as soon as it is forged. With reduced motion it only appears.
    pub fn arrive(&self, look: Look, tx: &mut Tx) {
        self.reduced.set(look.reduced);
        self.seen.snap(0.0);
        self.beat.snap(0.0);
        self.closed.snap(f32::from(u8::from(look.reduced)));
        self.at.snap([0.0, if look.reduced { 0.0 } else { -DROP }]);
        self.state.set(State::Waiting);
        tx.wake_at_key(WAKE, tx.clock());
    }

    /// Runs what is due at `t`, `poll`'s clock. Asks for no wake once it has arrived.
    pub fn tick(&self, t: f64, tx: &mut Tx) -> Stir {
        let (stir, wake) = self.step(t);
        if let Some(at) = wake {
            tx.wake_at_key(WAKE, at);
        }
        stir
    }

    fn step(&self, t: f64) -> (Stir, Option<f64>) {
        let close = f64::from(CLOSES);
        let (stir, next, wait) = match self.state.get() {
            State::Still => return (Stir::Nothing, None),
            State::Held(at) | State::Falling(at) | State::Closing(at) | State::Hushed(at) | State::Beating(at)
                if t < at =>
            {
                return (Stir::Nothing, Some(at));
            }
            State::Waiting if self.px.get() == 0 || self.done.load(Ordering::Acquire) != self.px.get() => {
                return (Stir::Nothing, Some(t + 0.03));
            }
            State::Waiting => (Stir::Nothing, State::Held(t + 0.012), 0.012),
            State::Held(_) => {
                self.seen.set(1.0);
                self.at.set([0.0, 0.0]);
                let next = if self.reduced.get() { State::Still } else { State::Falling(t + LANDS) };
                (Stir::Nothing, next, LANDS)
            }
            State::Falling(_) => {
                self.closed.set(1.0);
                (Stir::Landed, State::Closing(t + close), close)
            }
            State::Closing(_) => (Stir::Closed, State::Hushed(t + HUSH), HUSH),
            State::Hushed(_) => {
                self.beat.pulse(1.0, 0.0, Duration::from_millis(50));
                (Stir::Beat, State::Beating(t + DUB), DUB)
            }
            State::Beating(_) => {
                self.beat.pulse(0.62, 0.0, Duration::from_millis(45));
                (Stir::Nothing, State::Still, 0.0)
            }
        };
        self.state.set(next);
        (stir, (next != State::Still).then_some(t + wait))
    }

    /// The mark, `size` points across. `scale` is the device scale.
    pub fn el(&self, look: Look, size: f32, scale: f32) -> El {
        self.prepare(size, scale);
        let reduced = self.reduced.get();
        let fade: Anim = Curve::linear(if reduced { 0.14 } else { 0.08 }).into();
        let fall: Anim = if reduced { Spring::NONE.into() } else { Spring::new(0.16, 0.10).into() };
        let close = self.closed.smooth_with(motion::hold(CLOSES));
        let out = el().size(size, size).inert();
        let out = if look.shaded() {
            let pulse = self.beat.smooth(Spring::new(0.10, 0.0)).rest(Spring::new(0.55, 0.0)).rest_within(0.003);
            let shader = ElementShader::new(crest_wgsl()).hide_while_compiling();
            let shader = shader.texture(self.stone.pixels()).texture(self.thorns.pixels());
            out.child(el().size(size, size).shader(shader.live_f32(close).live_f32(pulse)))
        } else {
            let layer = |p: &Picture| el().absolute(0.0, 0.0).size(size, size).pixels(p.pixels());
            out.child(layer(&self.stone)).child(layer(&self.thorns).live_opacity(close))
        };
        out.live_opacity(self.seen.smooth_with(fade)).live_offset(self.at.smooth_with(fall).rest_within(0.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lands_closes_beats_once_and_is_still() {
        let crest = Crest::new();
        assert_eq!(crest.step(1.0), (Stir::Nothing, None), "not asked for");
        crest.state.set(State::Waiting);
        assert!(crest.step(1.0).1.is_some(), "it waits for its metal");
        assert_eq!(crest.state.get(), State::Waiting);
        crest.px.set(64);
        crest.done.store(64, Ordering::Release);
        let (mut t, mut heard) = (1.1, Vec::new());
        loop {
            let (stir, wake) = crest.step(t);
            heard.extend((stir != Stir::Nothing).then_some(stir));
            let Some(next) = wake else { break };
            assert!(next > t, "it asked for no time to pass");
            t = next;
        }
        assert_eq!(heard, [Stir::Landed, Stir::Closed, Stir::Beat]);
        assert!(t - 1.1 < 1.0, "took {}", t - 1.1);
        assert_eq!((crest.seen.get(), crest.closed.get(), crest.at.get()), (1.0, 1.0, [0.0, 0.0]));

        crest.reduced.set(true);
        crest.state.set(State::Held(2.0));
        assert_eq!(crest.step(2.1), (Stir::Nothing, None), "with less motion it appears and nothing beats");
    }
}
