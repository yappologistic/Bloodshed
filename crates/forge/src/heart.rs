//! The heart at the crown: it beats while the engine works, slows when the work is done and
//! stops a few seconds later, after which the window draws nothing at all.

use rune::{El, ElementShader, Live, ShaderSpec, Spring, Tx, WakeKey, el};
use std::cell::Cell;
use std::sync::OnceLock;
use std::time::Duration;

use crate::picture::Picture;
use crate::skins::{self, dye};
use crate::smithy::light::to_srgb;
use crate::smithy::math::v3;
use crate::{Look, Skin};

/// Two light layers of a garnet in silver, made by `tools/stone.rs`: what the room gives (RGBA),
/// then what an ember inside would give (RGB).
static STONE: &[u8] = include_bytes!("../../../assets/heart.stone");
const STONE_PX: usize = 200;

pub(crate) fn heart_wgsl() -> &'static ShaderSpec {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    SPEC.get_or_init(|| ShaderSpec::new(include_str!("wgsl/heart.wgsl")))
}

/// Beats a minute while something is running, and as it comes to rest.
const FAST: f32 = 104.0;
const SLOW: f32 = 50.0;
/// Seconds of beating after the last work.
const LINGER: f64 = 5.0;
/// From the first sound of a beat to the second.
const DUB: f64 = 0.17;
const WAKE: WakeKey = WakeKey::new(0x626c_6f6f_6468_6561);

/// Call [`Heart::work`] when a query leaves, [`Heart::rest`] when its answer lands, and
/// [`Heart::tick`] from the app's `poll`.
pub struct Heart {
    pub(crate) beat: Live<f32>,
    working: Cell<bool>,
    until: Cell<Option<f64>>,
    next: Cell<f64>,
    dub: Cell<f64>,
    now: Cell<f64>,
    /// Beats still to toll.
    toll: Cell<u32>,
    staked: Cell<bool>,
    px: Cell<(usize, Skin)>,
    own: Picture,
    ember: Picture,
    still: Picture,
}

impl Default for Heart {
    fn default() -> Heart {
        Heart::new()
    }
}

impl Heart {
    pub fn new() -> Heart {
        let h = Heart {
            px: Cell::new((0, Skin::Garnet)),
            own: Picture::new(),
            ember: Picture::new(),
            still: Picture::new(),
            beat: Live::new(0.0),
            working: Cell::new(false),
            until: Cell::new(None),
            next: Cell::new(0.0),
            dub: Cell::new(f64::INFINITY),
            now: Cell::new(0.0),
            toll: Cell::new(0),
            staked: Cell::new(false),
        };
        h.prepare(124);
        h
    }

    /// Cuts the stone to `px` device pixels, so that it is never drawn smaller than it is.
    pub(crate) fn prepare(&self, px: usize) {
        let px = px.clamp(16, STONE_PX);
        let want = (px, skins::worn());
        if self.px.replace(want) == want {
            return;
        }
        let [own, ember, still] = cut(px, want.1);
        for (to, from) in [(&self.own, own), (&self.ember, ember), (&self.still, still)] {
            to.set(px as u32, px as u32, from);
        }
    }

    /// Something began that the reader is waiting for.
    pub fn work(&self) {
        if self.staked.get() {
            return;
        }
        self.toll.set(0);
        self.working.set(true);
        self.until.set(Some(f64::INFINITY));
        // A slow beat already scheduled must not delay a quick one.
        self.next.set(self.next.get().min(self.now.get() + 60.0 / f64::from(FAST)));
    }

    /// It finished. The heart slows, then stops.
    pub fn rest(&self) {
        if self.working.replace(false) {
            self.until.set(Some(self.now.get() + LINGER));
        }
    }

    /// One beat, now, whatever else it was doing: something landed.
    pub fn strike(&self) {
        if !self.staked.get() {
            self.beat.pulse(1.0, 0.0, Duration::from_millis(45));
        }
    }

    /// Strikes `beats` slow, even beats and stops, unless work begins first.
    pub(crate) fn toll(&self, beats: u32) {
        if beats > 0 && !self.working.get() && !self.staked.get() {
            self.toll.set(beats);
            self.until.set(Some(f64::INFINITY));
        }
    }
    /// One last clench. It does not beat again until [`Heart::revive`].
    pub(crate) fn stake(&self) {
        self.staked.set(true);
        self.working.set(false);
        self.toll.set(0);
        self.until.set(None);
        self.dub.set(f64::INFINITY);
        self.beat.pulse(1.25, 0.0, Duration::from_millis(220));
    }
    pub(crate) fn revive(&self) {
        self.staked.set(false);
    }

    /// Whether another beat is coming.
    pub fn alive(&self) -> bool {
        self.until.get().is_some()
    }

    /// Runs the beats that are due. `t` is `poll`'s clock. Returns true on a beat, for a caller
    /// that wants to sound it. Asks for exactly one wake per beat and none once at rest.
    pub fn tick(&self, t: f64, tx: &mut Tx) -> bool {
        self.now.set(t);
        let Some(until) = self.until.get() else { return false };
        if t >= self.dub.get() {
            self.dub.set(f64::INFINITY);
            self.beat.pulse(0.62, 0.0, Duration::from_millis(40));
        }
        let mut struck = false;
        if t >= self.next.get() {
            if t >= until {
                self.until.set(None);
                tx.cancel_wake(WAKE);
                return false;
            }
            struck = true;
            self.beat.pulse(1.0, 0.0, Duration::from_millis(45));
            self.dub.set(t + DUB);
            let left = if until.is_finite() { ((until - t) / LINGER) as f32 } else { 1.0 };
            self.next.set(t + 60.0 / f64::from(SLOW + (FAST - SLOW) * left.clamp(0.0, 1.0)));
            match self.toll.get() {
                0 => {}
                n => {
                    self.toll.set(n - 1);
                    self.next.set(t + 1.2);
                    if n == 1 {
                        self.until.set(Some(t));
                    }
                }
            }
        }
        tx.wake_at_key(WAKE, self.next.get().min(self.dub.get()));
        struck
    }

    /// The outline of the stone.
    pub(crate) fn shape(&self) -> &Picture {
        &self.still
    }

    pub(crate) fn pulse(&self) -> rune::live::Binding<f32> {
        self.beat.smooth(Spring::new(0.10, 0.0)).rest(Spring::new(0.50, 0.0)).rest_within(0.003)
    }

    /// The stone alone, `size` points across.
    pub fn el(&self, look: Look, size: f32) -> El {
        let base = el().size(size, size).inert().pixels(self.still.pixels());
        if !look.shaded() {
            return base;
        }
        base.shader(
            ElementShader::new(heart_wgsl())
                .texture(self.own.pixels())
                .texture(self.ember.pixels())
                .live_f32(self.pulse())
                .uniform_f32(if look.reduced { 0.0 } else { 1.0 }),
        )
    }
}

/// The two layers, and a still picture of them together, at `px` pixels.
fn cut(px: usize, skin: Skin) -> [Vec<u8>; 3] {
    let (own, ember) = STONE.split_at(STONE_PX * STONE_PX * 4);
    let table: [f32; 256] = std::array::from_fn(|i| {
        let v = i as f32 / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    let m = skin.matter();
    let q = |v: f32| (to_srgb(v) * 255.0 + 0.5) as u8;
    let mut out = [Vec::new(), Vec::new(), Vec::new()];
    let k = STONE_PX as f32 / px as f32;
    // Which source pixels fall in a target pixel, and how much of each.
    let span = |i: usize| {
        let (a, b) = (i as f32 * k, (i + 1) as f32 * k);
        (a as usize..(b.ceil() as usize).min(STONE_PX))
            .map(move |j| (j, (b.min(j as f32 + 1.0) - a.max(j as f32)).max(0.0)))
    };
    for y in 0..px {
        for x in 0..px {
            let (mut c, mut e, mut cover, mut all) = ([0.0f32; 3], [0.0f32; 3], 0.0f32, 0.0f32);
            for (sy, wy) in span(y) {
                for (sx, wx) in span(x) {
                    let i = sy * STONE_PX + sx;
                    let a = f32::from(own[i * 4 + 3]) / 255.0 * wx * wy;
                    all += wx * wy;
                    cover += a;
                    for n in 0..3 {
                        c[n] += table[own[i * 4 + n] as usize] * a;
                        e[n] += table[ember[i * 3 + n] as usize] * a;
                    }
                }
            }
            if skin != Skin::Garnet {
                // What is grey is the setting; what is red is the stone, or the fire in it.
                let grey = c[0].min(c[1]).min(c[2]);
                let g = dye(v3(c[0] - grey, 0.0, 0.0), m.gem) + m.setting * grey;
                let f = dye(v3(e[0], e[1], e[2]), m.fire);
                (c, e) = ([g.x, g.y, g.z], [f.x, f.y, f.z]);
            }
            let w = 1.0 / cover.max(1e-4);
            let a = (cover / all * 255.0 + 0.5) as u8;
            out[0].extend([q(c[0] * w), q(c[1] * w), q(c[2] * w), a]);
            out[1].extend([q(e[0] * w), q(e[1] * w), q(e[2] * w), 255]);
            let both = |n: usize| q((c[n] + e[n] * 0.22) * w);
            out[2].extend([both(0), both(1), both(2), a]);
        }
    }
    // Colour just outside the edge, so a sample between two pixels does not darken.
    let clear = out[0].clone();
    for y in 0..px {
        for x in 0..px {
            let i = y * px + x;
            if clear[i * 4 + 3] != 0 {
                continue;
            }
            let near = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
            if let Some((nx, ny)) =
                near.into_iter().find(|&(a, b)| a < px && b < px && clear[(b * px + a) * 4 + 3] != 0)
            {
                let j = (ny * px + nx) * 4;
                for layer in &mut out {
                    for n in 0..3 {
                        layer[i * 4 + n] = layer[j + n];
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stone_ships_whole_and_is_red_inside() {
        assert_eq!(STONE.len(), STONE_PX * STONE_PX * 7);
        for px in [62, 78, 124] {
            let [own, ember, still] = cut(px, Skin::Garnet);
            let mid = (px * 55 / 100 * px + px / 2) * 4;
            assert_eq!((own[mid + 3], own[3]), (255, 0));
            assert!(ember[mid] > 60 && ember[mid] > 3 * ember[mid + 1], "{:?}", &ember[mid..mid + 3]);
            assert!(still[mid] > own[mid]);
        }
    }

    #[test]
    fn beats_while_working_then_stops() {
        let h = Heart::new();
        let mut struck = Vec::new();
        h.work();
        let mut t = 0.0;
        while t < 20.0 {
            if t >= 2.0 {
                h.rest();
            }
            if h.tick(t, &mut Tx::default()) {
                struck.push(t);
            }
            t += 0.01;
        }
        let working = struck.iter().filter(|t| **t < 2.0).count();
        assert!((3..=5).contains(&working), "{struck:?}");
        assert!(struck.last().unwrap() < &7.1, "still beating at {:?}", struck.last());
        assert!(!h.alive());
        // The last gap is longer than the first: it winds down rather than switching off.
        let gap = |i: usize| struck[i + 1] - struck[i];
        assert!(gap(struck.len() - 2) > gap(0) * 1.4);
    }
}
