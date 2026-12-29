//! Things that happen by themselves, now and then. None of them takes input, blocks work, makes a
//! sound of its own or is mentioned in the app.
//!
//! | What the reader does | What happens |
//! |---|---|
//! | opens the window in the first five minutes of a day | the heart tolls thirteen times |
//! | opens it on the night of a full moon | the moon stands behind the crown |
//! | begins to type on a Friday the 13th | one bat crosses over, once |
//! | types `nosferatu` | bats burst from behind the heart |
//! | types `van helsing` | the heart stops until the window is next opened |
//! | leaves the window open and untouched | the blood dries and cracks; a key wets it |
//!
//! The app calls [`Omens::opened`], [`Omens::typed`] and [`Omens::untouched`], and passes the
//! framed panel through [`Omens::around`]. With reduced motion or on weak machines there are no
//! bats; the rest stays.

use rune::{El, ElementShader, Live, ShaderSpec, el};
use std::cell::Cell;
use std::sync::OnceLock;
use std::time::Instant;

use crate::frame::{HEART_Y, Insets};
use crate::picture::Picture;
use crate::smithy::still;
use crate::{Frame, Heart, Look, Pool, motion};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Omen {
    Midnight,
    FullMoon,
    Friday,
    Nosferatu,
    Stake,
}

/// The reader's own clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Now {
    /// Seconds since 1970, UTC.
    pub unix: i64,
    pub hour: u32,
    pub minute: u32,
    /// Day of the month, from 1.
    pub day: u32,
    /// Days since Sunday.
    pub weekday: u32,
}

impl Now {
    /// Within about eighteen hours of full, from the mean length of a month. The true moon runs up
    /// to fourteen hours before or behind that.
    pub fn full_moon(&self) -> bool {
        const MONTH: f64 = 29.530_588_853;
        /// A new moon: 6 January 2000, 18:14 UTC.
        const NEW: i64 = 947_182_440;
        let age = ((self.unix - NEW) as f64 / 86_400.0).rem_euclid(MONTH);
        (age - MONTH / 2.0).abs() < 0.75
    }
}

/// Seconds a flight lasts.
const FLIGHT: f32 = 1.5;
/// Where the sky waits, clipped away and free, while nothing flies.
const AWAY: [f32; 2] = [-9000.0, 0.0];
/// Points across the moon.
const MOON: f32 = 92.0;

fn bats_wgsl() -> &'static ShaderSpec {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    SPEC.get_or_init(|| ShaderSpec::new(include_str!("wgsl/bats.wgsl")))
}
pub(crate) fn shaders() -> [ShaderSpec; 1] {
    [bats_wgsl().clone()]
}

/// Keep one beside the [`Heart`] and the [`Frame`].
pub struct Omens {
    moon: Cell<bool>,
    disc: Picture,
    cut: Cell<u32>,
    /// How far the flight is along, how many fly, and where their sky hangs.
    flight: Live<f32>,
    bats: Live<f32>,
    sky: Live<[f32; 2]>,
    since: Cell<Option<Instant>>,
    friday: Cell<bool>,
    /// The last word acted on, so that one typing gives one omen.
    said: Cell<Option<Omen>>,
}

impl Default for Omens {
    fn default() -> Omens {
        Omens::new()
    }
}

impl Omens {
    /// Seconds without a key or a pointer after which to call [`Omens::untouched`].
    pub const DRIES_AFTER: f64 = 90.0;

    pub fn new() -> Omens {
        Omens {
            moon: Cell::new(false),
            disc: Picture::new(),
            cut: Cell::new(0),
            flight: Live::new(0.0),
            bats: Live::new(0.0),
            sky: Live::new(AWAY),
            since: Cell::new(None),
            friday: Cell::new(false),
            said: Cell::new(None),
        }
    }

    /// The window appears.
    pub fn opened(&self, now: &Now, heart: &Heart) -> Option<Omen> {
        heart.revive();
        self.said.set(None);
        self.moon.set(now.full_moon());
        self.friday.set(now.weekday == 5 && now.day == 13);
        if now.hour == 0 && now.minute < 5 {
            heart.toll(13);
            return Some(Omen::Midnight);
        }
        self.moon.get().then_some(Omen::FullMoon)
    }

    /// The query changed.
    pub fn typed(&self, query: &str, heart: &Heart) -> Option<Omen> {
        let q = query.trim();
        let omen = if q.eq_ignore_ascii_case("nosferatu") {
            Some(Omen::Nosferatu)
        } else if q.eq_ignore_ascii_case("van helsing") {
            Some(Omen::Stake)
        } else if !q.is_empty() && self.friday.replace(false) {
            self.release(1);
            return Some(Omen::Friday);
        } else {
            None
        };
        if self.said.replace(omen) == omen {
            return None;
        }
        match omen {
            Some(Omen::Nosferatu) => self.release(13),
            Some(Omen::Stake) => heart.stake(),
            _ => {}
        }
        omen
    }

    /// True after [`Omens::DRIES_AFTER`] quiet seconds, false at the next key or pointer. Calling
    /// it again with the same answer is free.
    pub fn untouched(&self, long: bool, pool: &Pool) {
        pool.dry(f32::from(u8::from(long)));
    }

    fn release(&self, bats: u32) {
        self.since.set(Some(Instant::now()));
        self.bats.snap(bats as f32);
        self.sky.snap([0.0, 0.0]);
        self.flight.snap(0.0);
        self.flight.set(1.0);
    }

    /// Puts what there is to see behind and before the framed panel, which is what
    /// [`Frame::wrap`] returned for the same `panel` and `scale`.
    pub fn around(&self, look: Look, panel: (f32, f32), scale: f32, framed: El) -> El {
        if self.since.get().is_some_and(|s| s.elapsed().as_secs_f32() > FLIGHT * 1.5) {
            self.since.set(None);
            self.sky.snap(AWAY);
        }
        // The sky is always there, because only a value already on screen can be seen to move.
        let sky = look.shaded() && !look.reduced;
        if !sky && !self.moon.get() {
            return framed;
        }
        let (w, h) = Frame::window(panel);
        let mut out = el().size(w, h);
        if self.moon.get() {
            let px = (MOON * scale).round() as u32;
            if self.cut.replace(px) != px {
                self.disc.set(px, px, still::moon(px));
            }
            let at = (w * 0.5 - MOON * 0.5, HEART_Y - MOON * 0.5 + 2.0);
            out = out.child(el().absolute(at.0, at.1.max(0.0)).size(MOON, MOON).inert().pixels(self.disc.pixels()));
        }
        out = out.child(framed);
        if sky {
            let sky = ElementShader::new(bats_wgsl())
                .live_f32(self.flight.smooth_with(motion::hold(FLIGHT)))
                .live_f32(&self.bats)
                .uniform_f32(w * 0.5)
                .uniform_f32(HEART_Y);
            out = out.child(el().absolute(0.0, 0.0).size(w, h).live_offset(&self.sky).inert().shader(sky));
        }
        out
    }
}

// The moon must fit above the panel, or it would show through nothing and be cut by the iron.
const _: () = {
    let i: Insets = Frame::INSETS;
    assert!(HEART_Y + MOON * 0.5 + 2.0 < i.top + 10.0);
};

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Now = Now { unix: 1_767_600_000, hour: 12, minute: 0, day: 5, weekday: 1 };

    #[test]
    fn moon_is_full_when_it_is() {
        let full = |unix| Now { unix, ..PLAIN }.full_moon();
        // Full moons of 19 August 2024, 13 January 2025 and 24 December 2026, UTC.
        for t in [1_724_092_000, 1_736_807_220, 1_798_075_680] {
            assert!(full(t), "{t}");
            assert!(!full(t + 5 * 86_400) && !full(t - 5 * 86_400), "{t}");
        }
    }

    #[test]
    fn each_opening_has_its_own_omen() {
        let (o, heart) = (Omens::new(), Heart::new());
        assert_eq!(o.opened(&PLAIN, &heart), None);
        assert!(!heart.alive());
        assert_eq!(o.opened(&Now { hour: 0, minute: 3, ..PLAIN }, &heart), Some(Omen::Midnight));
        assert!(heart.alive());
        assert_eq!(o.opened(&Now { hour: 0, minute: 5, ..PLAIN }, &heart), None);
        for (weekday, omen) in [(4, None), (5, Some(Omen::Friday))] {
            assert_eq!(o.opened(&Now { day: 13, weekday, ..PLAIN }, &heart), None);
            assert_eq!(o.typed("", &heart), None);
            assert_eq!(o.typed("a", &heart), omen);
            assert_eq!(o.typed("ab", &heart), None);
        }
        assert_eq!(o.opened(&Now { unix: 1_798_075_680, ..PLAIN }, &heart), Some(Omen::FullMoon));
    }

    #[test]
    fn a_word_is_heard_once_until_it_is_typed_again() {
        let (o, heart) = (Omens::new(), Heart::new());
        assert_eq!(o.typed("nosferat", &heart), None);
        assert_eq!(o.typed("Nosferatu", &heart), Some(Omen::Nosferatu));
        assert_eq!(o.typed("nosferatu ", &heart), None);
        assert_eq!(o.typed("", &heart), None);
        assert_eq!(o.typed("nosferatu", &heart), Some(Omen::Nosferatu));
        heart.work();
        assert_eq!(o.typed("van helsing", &heart), Some(Omen::Stake));
        assert!(!heart.alive());
        heart.work();
        assert!(!heart.alive(), "a staked heart stays still");
        o.opened(&PLAIN, &heart);
        heart.work();
        assert!(heart.alive());
    }
}
