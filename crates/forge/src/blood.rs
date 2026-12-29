//! Blood as interface: the selection, the hold-to-confirm fill and the vein under the query.
//!
//! Each of these owns [`Live`] values. Setting one wakes the window, moves the blood on its own
//! springs and lets the window sleep again: no view rebuild, no clock. Under every shader sits a
//! plain painted twin on the same values, which is what weak machines and the software painter
//! show.

use rune::live::Binding;
use rune::{Anim, Color, El, ElementShader, Live, Spring, el};
use std::cell::Cell;
use std::time::{Duration, Instant};

use crate::picture::Picture;
use crate::smithy::still;
use crate::{Look, Skin, ink, motion, shaders, skins};

/// Flat blood for the painted twins: dark enough that bone text on it keeps 11:1.
const DEEP: Color = Color { r: 0.0600, g: 0.0030, b: 0.0060, a: 1.0 };
const SHALLOW: Color = Color { r: 0.1150, g: 0.0036, b: 0.0085, a: 1.0 };

/// What rises in a row that is held, painted: as bright as the row's text allows, in every skin,
/// because the row it rises in is red already.
pub(crate) fn rising(skin: Skin) -> Color {
    let c = skin.matter().dyed(Color { r: 0.26, g: 0.004, b: 0.010, a: 1.0 });
    let k = 0.96 * ink::ROW / ink::luminance(c);
    Color { r: c.r * k, g: c.g * k, b: c.b * k, a: 1.0 }
}

fn painted(radius: f32) -> El {
    let m = skins::worn().matter();
    el().radius(radius)
        .gradient(m.dyed(SHALLOW), m.dyed(DEEP))
        .border(1.0, m.dyed(Color { r: 0.30, g: 0.008, b: 0.018, a: 0.55 }))
}

fn eased(live: &Live<f32>, spring: Spring) -> Binding<f32> {
    live.smooth(spring).rest_within(0.05)
}

/// One of the two bodies a [`Pool`] can hold.
struct Body {
    y: Live<f32>,
    h: Live<f32>,
    there: Live<f32>,
    rect: Live<[f32; 4]>,
}

impl Body {
    fn new() -> Body {
        Body { y: Live::new(0.0), h: Live::new(0.0), there: Live::new(0.0), rect: Live::new([0.0; 4]) }
    }
}

/// The list selection.
///
/// Put [`Pool::el`] behind the rows, filling the same scrolled content, then call
/// [`Pool::select`] with the row's top and height whenever the selection moves. Calling it from
/// `view` with an unchanged row is free.
pub struct Pool {
    bodies: [Body; 2],
    active: Cell<usize>,
    at: Cell<Option<(f32, f32)>>,
    size: Cell<(f32, f32)>,
    /// Top and bottom of the rows it may still be crossing, and when it set off for the last.
    crossed: Cell<([f32; 2], Instant)>,
    /// Two windows as large as the list, one inside the other and each moved down or up, leave
    /// only the drawn rows open. The third moves the list back to where it was.
    slid: [Live<[f32; 2]>; 3],
    dry: Live<f32>,
    /// The baked picture, and the width it was baked for.
    still: Picture,
    baked: Cell<(f32, Skin)>,
}

impl Default for Pool {
    fn default() -> Pool {
        Pool::new()
    }
}

impl Pool {
    pub fn new() -> Pool {
        Pool {
            bodies: [Body::new(), Body::new()],
            active: Cell::new(0),
            at: Cell::new(None),
            size: Cell::new((0.0, 0.0)),
            crossed: Cell::new(([0.0; 2], Instant::now())),
            slid: std::array::from_fn(|_| Live::new([0.0; 2])),
            dry: Live::new(0.0),
            still: Picture::new(),
            baked: Cell::new((0.0, Skin::Garnet)),
        }
    }

    /// Moves the blood to a row, in points from the top of [`Pool::el`]. Near rows are reached by
    /// flowing; a jump of more than eight rows, a wrap-around for one, soaks away here and wells
    /// up there.
    pub fn select(&self, look: Look, top: f32, height: f32) {
        let to = (top, height);
        if self.at.get() == Some(to) {
            return;
        }
        let flows = !look.reduced && self.at.get().is_some_and(|(y, h)| (y - top).abs() <= 8.0 * h.max(height));
        if flows {
            let b = &self.bodies[self.active.get()];
            b.y.set(top + height * 0.5);
            b.h.set(height);
            b.rect.set(self.rect(to));
        } else {
            self.bodies[self.active.get()].there.set(0.0);
            let next = if self.at.get().is_some() { 1 - self.active.get() } else { self.active.get() };
            let b = &self.bodies[next];
            b.y.snap(top + height * 0.5);
            b.h.snap(height);
            b.rect.snap(self.rect(to));
            b.there.set(1.0);
            self.active.set(next);
        }
        let from = self.at.replace(Some(to)).unwrap_or(to);
        self.draw(from, to);
    }

    /// Places the blood without any motion: a fresh result list, where the first row was always
    /// going to be it.
    pub fn place(&self, top: f32, height: f32) {
        let b = &self.bodies[self.active.get()];
        self.at.set(Some((top, height)));
        b.y.snap(top + height * 0.5);
        b.h.snap(height);
        b.rect.snap(self.rect((top, height)));
        b.there.snap(1.0);
        self.bodies[1 - self.active.get()].there.snap(0.0);
        self.crossed.set(([top, top + height], Instant::now()));
        self.draw((top, height), (top, height));
    }

    /// Draws only the rows the blood is in: all it crosses until its last drop has followed, then
    /// its own. The rest of the list costs nothing.
    fn draw(&self, from: (f32, f32), to: (f32, f32)) {
        let (mut rows, since) = self.crossed.get();
        if since.elapsed() > SETTLED {
            rows = [from.0, from.0 + from.1];
        }
        rows = [rows[0].min(to.0), rows[1].max(to.0 + to.1)];
        self.crossed.set((rows, Instant::now()));
        let slides = |[top, end]: [f32; 2]| slides(top, end, self.size.get().1);
        let (all, own) = (slides(rows), slides([to.0, to.0 + to.1]));
        for (i, live) in self.slid.iter().enumerate() {
            live.pulse([0.0, all[i]], [0.0, own[i]], SETTLED);
        }
    }

    /// Comes up out of the stone where it already is: the window has just opened, or the page.
    pub fn well(&self) {
        if self.at.get().is_some() {
            let there = &self.bodies[self.active.get()].there;
            there.snap(0.35);
            there.set(1.0);
        }
    }

    /// Soaks away: nothing is selected.
    pub fn clear(&self) {
        self.bodies[self.active.get()].there.set(0.0);
        self.at.set(None);
    }

    /// 0 wet, 1 a cracked crust.
    pub fn dry(&self, amount: f32) {
        self.dry.set(amount);
    }

    fn rect(&self, (top, height): (f32, f32)) -> [f32; 4] {
        [INSET, top, (self.size.get().0 - 2.0 * INSET).max(0.0), height]
    }

    /// The blood itself, `w` by `h` points: the whole scrolled content, so rows and blood scroll
    /// together. Only the visible part is ever shaded. It takes no input.
    pub fn el(&self, look: Look, w: f32, h: f32) -> El {
        if self.size.replace((w, h)) != (w, h)
            && let Some(at) = self.at.get()
        {
            self.bodies[self.active.get()].rect.snap(self.rect(at));
            self.draw(at, at);
        }
        let baked = !look.shaded();
        let body = (w - 2.0 * INSET).max(1.0);
        if baked && self.baked.replace((body, skins::worn())) != (body, skins::worn()) {
            let (pw, ph, px) = still::pool(body, 42.0, RADIUS, 2.0, skins::worn());
            self.still.set(pw, ph, px);
        }
        let mut base = el().size(w, h).inert();
        for b in &self.bodies {
            base = base.child(
                if baked { el().pixels(self.still.pixels()) } else { painted(RADIUS) }
                    .absolute(0.0, 0.0)
                    .live_rect(b.rect.smooth(if look.calm() { Spring::NONE } else { motion::SILVER }))
                    .live_opacity(eased(&b.there, if look.shaded() { motion::SEEP } else { Spring::NONE })),
            );
        }
        if !look.shaded() {
            return base;
        }
        let mut s = ElementShader::new(shaders::POOL.worn());
        for b in &self.bodies {
            s = s
                .live_f32(eased(&b.y, motion::BLOOD))
                .live_f32(eased(&b.h, motion::BLOOD))
                .live_f32(eased(&b.y, motion::TAIL))
                .live_f32(eased(&b.h, motion::TAIL));
            for strand in motion::STRANDS {
                s = s.live_f32(eased(&b.y, strand));
            }
            s = s
                .live_f32(eased(&b.y, motion::DRIP))
                .live_f32(b.there.smooth(motion::SEEP).rest_within(0.002))
                .live_f32(&b.y)
                .uniform_f32(0.0);
        }
        let blood = base.shader(
            s.uniform_f32(INSET).uniform_f32(RADIUS).live_f32(self.dry.smooth(Spring::new(2.4, 0.0))).uniform_f32(0.0),
        );
        let [down, up, back] = &self.slid;
        let slid = |e: El, by: &Live<[f32; 2]>| e.live_offset(by.smooth_with(Anim::INSTANT));
        let window = || el().size(w, h).clip_rounded(0.0).inert();
        slid(window(), down).child(slid(window(), up).child(slid(blood, back)))
    }
}

/// Space between the pool and the edge of the list.
const INSET: f32 = 5.0;
const RADIUS: f32 = 15.0;
/// How far each of a [`Pool`]'s windows moves so that only `top` to `end`, and what spills over,
/// is left of a list of height `h`. Neither window may leave the list, or it would cut it.
fn slides(top: f32, end: f32, h: f32) -> [f32; 3] {
    let (down, up) = ((top - SPILL).max(0.0), (h - end - SPILL).max(0.0));
    [down, -down - up, up]
}

/// How far blood reaches out of its rows: beads, sag, the film on the stone and a spring that
/// runs over its mark.
const SPILL: f32 = 26.0;
/// After this long the last drop is home.
const SETTLED: Duration = Duration::from_millis(1200);

/// Hold to confirm: blood rises in a row until it is full.
///
/// Press: [`Fill::begin`]. Release early: [`Fill::cancel`]. The app decides when the time is up;
/// [`Fill::HOLD`] is the length the rise is drawn for.
pub struct Fill {
    level: Live<f32>,
}

impl Default for Fill {
    fn default() -> Fill {
        Fill::new()
    }
}

impl Fill {
    /// Seconds from empty to full.
    pub const HOLD: f32 = 0.9;

    pub fn new() -> Fill {
        Fill { level: Live::new(0.0) }
    }

    /// The key went down.
    pub fn begin(&self) {
        self.level.set(1.0);
    }
    /// It came up too early: the blood drains, faster than it rose.
    pub fn cancel(&self) {
        self.level.set(0.0);
    }
    /// Empty at once.
    pub fn reset(&self) {
        self.level.snap(0.0);
    }
    /// Drive it by hand, 0..=1.
    pub fn at(&self, level: f32) {
        self.level.snap(level.clamp(0.0, 1.0));
    }

    fn rise(&self) -> Binding<f32> {
        self.level.smooth_with(motion::hold(Fill::HOLD)).rest(Spring::new(0.22, 0.0))
    }

    /// Lay this under the row's text, over the [`Pool`], at the row's size. It takes no input.
    pub fn el(&self, look: Look, w: f32, h: f32, radius: f32) -> El {
        let top = rising(skins::worn());
        let deep = Color { r: top.r * 0.42, g: top.g * 0.42, b: top.b * 0.42, a: 1.0 };
        let liquid = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).gradient(top, deep);
        let base = el().size(w, h).clip_rounded(radius).inert().child(liquid.origin(0.5, 1.0).live_h_frac(self.rise()));
        if !look.shaded() {
            return base;
        }
        base.shader(
            ElementShader::new(shaders::FILL.worn())
                .live_f32(self.rise())
                .live_f32(self.level.smooth_with(motion::hold(Fill::HOLD * 1.12)).rest(Spring::new(0.34, 0.0)))
                .uniform_f32(radius)
                .uniform_f32(0.0),
        )
    }

    /// A chain across the row, for an action that needs its key held. It reddens as the blood
    /// rises and parts when the hold is done. `w` by [`skin::CHAIN`](crate::skin::CHAIN) points.
    pub fn chain(&self, w: f32) -> El {
        crate::skin::chain(|| self.rise()).w(w)
    }
}

/// Progress along the query field, fed from the heart above it.
pub struct Vein {
    fill: Live<f32>,
    throb: Live<f32>,
}

impl Default for Vein {
    fn default() -> Vein {
        Vein::new()
    }
}

impl Vein {
    /// Height the element needs, in points.
    pub const HEIGHT: f32 = 14.0;

    pub fn new() -> Vein {
        Vein { fill: Live::new(0.0), throb: Live::new(0.0) }
    }
    /// A query left: blood sets out from the heart.
    pub fn run(&self) {
        self.fill.set(0.72);
    }
    /// How far along the work is, 0..=1, when that is known.
    pub fn progress(&self, amount: f32) {
        self.fill.set(amount.clamp(0.0, 1.0));
    }
    /// The answer is here: the vein fills, throbs once and empties.
    pub fn arrive(&self) {
        self.fill.pulse(1.0, 0.0, std::time::Duration::from_millis(120));
        self.throb.pulse(1.0, 0.0, std::time::Duration::from_millis(60));
    }
    /// Empty and still.
    pub fn rest(&self) {
        self.fill.set(0.0);
    }

    pub fn el(&self, look: Look, w: f32) -> El {
        let fill = || self.fill.smooth(Spring::new(0.30, 0.0)).rest(Spring::new(0.55, 0.0)).rest_within(0.002);
        let base = el()
            .size(w, Vein::HEIGHT)
            .inert()
            .child(el().absolute(0.0, Vein::HEIGHT * 0.5 - 0.5).size(w, 1.0).fill(ink().seam))
            .child(
                el().absolute(0.0, Vein::HEIGHT * 0.5 - 1.0)
                    .size(w, 2.0)
                    .radius(1.0)
                    .gradient(ink().arterial, skins::worn().matter().dyed(SHALLOW))
                    .origin(0.5, 0.5)
                    .live_w_frac(fill()),
            );
        if !look.shaded() {
            return base;
        }
        base.shader(
            ElementShader::new(shaders::VEIN.worn())
                .live_f32(fill())
                .live_f32(self.fill.smooth(Spring::new(0.5, 0.0)).rest_within(0.002))
                .live_f32(self.throb.smooth(Spring::new(0.10, 0.0)).rest(Spring::new(0.60, 0.0)).rest_within(0.002))
                .uniform_f32(0.5),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smithy::math::Dice;

    /// What the two windows and the list inside them leave open, and where the list ends up.
    fn open(top: f32, end: f32, h: f32) -> ([f32; 2], f32) {
        let [a, b, c] = slides(top, end, h);
        ([a.max(a + b), (a + h).min(a + b + h)], a + b + c)
    }

    #[test]
    fn only_the_rows_with_blood_are_drawn_and_none_of_it_is_cut() {
        let mut dice = Dice::new(41);
        for _ in 0..20_000 {
            let h = 42.0 + 4000.0 * dice.roll();
            let top = (h - 42.0) * dice.roll();
            let end = top + 42.0 + (h - 42.0 - top) * dice.roll();
            let ([from, to], list) = open(top, end, h);
            assert!(list.abs() < 0.01, "the list moved by {list}");
            assert!(from <= (top - SPILL).max(0.0) + 0.01 && to >= (end + SPILL).min(h) - 0.01, "cut at {from}..{to}");
            assert!(to - from <= end - top + 2.0 * SPILL + 0.01, "{from}..{to} is more than {top}..{end}");
        }
    }

    #[test]
    fn a_band_covers_all_it_crosses() {
        let mut dice = Dice::new(42);
        for _ in 0..300 {
            let pool = Pool::new();
            pool.size.set((700.0, 4200.0));
            pool.place(0.0, 42.0);
            let mut all = [0.0_f32, 42.0];
            for _ in 0..8 {
                let top = 42.0 * (100.0 * dice.roll()).floor();
                pool.select(Look::default(), top, 42.0);
                all = [all[0].min(top), all[1].max(top + 42.0)];
                assert_eq!(pool.crossed.get().0, all);
                // At rest again, it is its own row.
                assert_eq!(pool.slid.each_ref().map(|l| l.get()[1]), slides(top, top + 42.0, 4200.0));
            }
        }
    }

    #[test]
    fn the_last_drop_is_home_before_the_band_closes() {
        for spring in [motion::BLOOD, motion::TAIL, motion::DRIP, motion::SEEP].into_iter().chain(motion::STRANDS) {
            // Eight rows of the tallest kind, to within what can be seen.
            let secs = spring.settling_duration_from(0.0, 0.0, 8.0 * 60.0, 0.05);
            assert!(secs < SETTLED.as_secs_f32(), "{spring:?} takes {secs} s");
        }
    }
}
