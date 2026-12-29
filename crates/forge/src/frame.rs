//! The wrought frame. The window is larger than the panel it holds: ornament lives in the
//! margin, and everything outside the metal is transparent.

use rune::{Color, El, ElementShader, Live, el};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::picture::{Packed, Picture, elsewhere, lock};
use crate::smithy::growth::grow;
use crate::smithy::math::v2;
use crate::smithy::noise::Grain;
use crate::smithy::ornament::{self, Plan};
use crate::smithy::relief::{Bench, Cut, Lamp, forge};
use crate::smithy::slab::slab;
use crate::{Heart, Look, Quality, Skin, cache, ink, motion, shaders, skins};

/// Space the ornament needs around the panel, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Insets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// How far a rail's centre line lies outside the panel.
const RAIL: f32 = 5.0;
/// How far the ornament reaches in from a rail.
const REACH: f32 = 36.0;
/// The stone, in points from the top of the window, and its size.
pub(crate) const HEART_Y: f32 = 45.0;
const HEART: f32 = 78.0;
/// Half the width and the height of the part of the crown the stone's light reaches.
const GLOW: (f32, f32) = (110.0, 118.0);

/// What a set of metal was forged for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Order {
    skin: Skin,
    look: Look,
    panel: (f32, f32),
    scale: f32,
}

impl Order {
    /// Reduced motion changes nothing about metal, nor does less than an eighth of a point.
    fn key(&self) -> (u32, u32, u32, Quality, Skin) {
        let (w, h) = Frame::window(self.panel);
        ((w * 8.0) as u32, (h * 8.0) as u32, (self.scale * 64.0) as u32, self.look.quality, self.skin)
    }
    fn name(&self) -> String {
        let (w, h, scale, quality, skin) = self.key();
        format!("{}-{w}-{h}-{scale}-{quality:?}", skin.key())
    }
}

/// What the app opens with the first time it is ever run, and the metal for it. A test makes sure
/// that it is what the smithy forges today, and says how to make it again.
const FIRST: Order = Order {
    skin: Skin::Garnet,
    look: Look { quality: Quality::Full, reduced: false },
    panel: (800.0, 520.0),
    scale: 1.0,
};
static FIRST_SET: &[u8] = include_bytes!("../../../assets/first.forged");

/// Top, bottom, left and right strip, what the heart lights, and the slab the panel is cut from.
type Set = Vec<Packed>;
const ANSWER: usize = 4;
const STONE: usize = 5;

/// A whole set for another skin, waiting to be put on.
pub(crate) struct Next {
    order: Order,
    set: Set,
}

/// The skin that is being forged ahead, if any, and its metal once that is done.
#[derive(Default)]
struct Ahead {
    skin: Option<Skin>,
    next: Option<Next>,
    /// Counts what was asked for, so that work for an older question can stop.
    asked: u64,
}

impl Ahead {
    fn ask(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }
}

/// Metal nobody waits for yet is made one set at a time.
static SPARE: Mutex<()> = Mutex::new(());

/// Puts the metal of the skins on either side of `order`'s on disk, and keeps nothing else.
fn stock(order: Order, ahead: &Mutex<Ahead>, asked: u64) {
    let at = Skin::ALL.iter().position(|s| *s == order.skin).expect("a skin is one of them");
    for step in [1, Skin::ALL.len() - 1] {
        let order = Order { skin: Skin::ALL[(at + step) % Skin::ALL.len()], ..order };
        // Goes on if somebody has asked for this very skin in the meantime, and is waiting.
        let wanted = || {
            let now = lock(ahead);
            now.asked == asked || now.skin == Some(order.skin)
        };
        let _one = lock(&SPARE);
        if wanted() && !cache::has(&order.name()) {
            forged(&order, &wanted);
        }
    }
}

/// Holds the forged metal for the size it was last asked for.
///
/// Metal is worked on background threads, about a second for a new size or scale; the previous
/// picture stays until then. Call [`Frame::prepare`] early in `main` and the first window opens
/// with it ready.
pub struct Frame {
    set: [Picture; 6],
    order: Cell<Option<Order>>,
    ticket: Arc<AtomicU64>,
    ready: Live<f32>,
    /// The ticket of what hangs. Held while a set is hung, so that a late one cannot come after.
    done: Arc<Mutex<u64>>,
    ahead: Arc<Mutex<Ahead>>,
    /// See `flood.wgsl`.
    flood: Live<f32>,
    /// From which skin to which.
    flooded: Cell<Option<(Skin, Skin)>>,
}

impl Default for Frame {
    fn default() -> Frame {
        Frame::new()
    }
}

impl Frame {
    pub const INSETS: Insets = Insets { top: 84.0, right: 38.0, bottom: 42.0, left: 38.0 };
    /// Corner radius of the panel, for content that reaches the edge.
    pub const RADIUS: f32 = 3.0;

    pub fn new() -> Frame {
        Frame {
            set: std::array::from_fn(|_| Picture::new()),
            order: Cell::new(None),
            ticket: Arc::new(AtomicU64::new(0)),
            ready: Live::new(0.0),
            done: Arc::default(),
            ahead: Arc::default(),
            flood: Live::new(0.0),
            flooded: Cell::new(None),
        }
    }

    /// Window size for a panel of this size.
    pub fn window(panel: (f32, f32)) -> (f32, f32) {
        let i = Frame::INSETS;
        (panel.0 + i.left + i.right, panel.1 + i.top + i.bottom)
    }

    /// Starts work on the metal for this panel and device scale, if it is not already there.
    pub fn prepare(&self, look: Look, panel: (f32, f32), scale: f32) {
        let order = Order { skin: skins::worn(), look, panel, scale };
        let old = self.order.replace(Some(order));
        if old.is_some_and(|o| o.key() == order.key()) {
            return;
        }
        // Nobody should see a panel without its frame, and forging takes a second.
        if old.is_none() && order == (Order { look, scale, ..FIRST }) && !cache::has(&order.name()) {
            hang(cache::read(FIRST_SET).expect("it ships whole"), &self.set);
        }
        let mine = self.ticket.fetch_add(1, Ordering::SeqCst) + 1;
        let (to, ticket, ready, done) = (self.set.clone(), self.ticket.clone(), self.ready.clone(), self.done.clone());
        elsewhere(move || {
            let wanted = || ticket.load(Ordering::SeqCst) == mine;
            let Some(set) = forged(&order, &wanted) else { return };
            let mut done = lock(&done);
            if wanted() {
                hang(set, &to);
                *done = mine;
                ready.set(1.0);
            }
        });
    }

    fn ahead(&self) -> MutexGuard<'_, Ahead> {
        lock(&self.ahead)
    }

    /// Forges the skins beside the worn one onto the disk, for when somebody is about to try them:
    /// the list of skins is open. [`Door::change`](crate::Door::change) does the same around the
    /// skin it is given. Without [`crate::keep_in`] there is nowhere to put them.
    pub fn browse(&self) {
        let Some(order) = self.order.get().filter(|_| cache::keeps()) else { return };
        let (ahead, order) = (self.ahead.clone(), Order { skin: skins::worn(), ..order });
        let asked = lock(&ahead).ask();
        elsewhere(move || stock(order, &ahead, asked));
    }

    /// Starts forging another skin for the window as it is, and changes nothing yet. The newest
    /// call counts. False if there is nothing to forge: it is worn already, or no window was ever
    /// prepared.
    pub(crate) fn forge_ahead(&self, skin: Skin) -> bool {
        let mut ahead = self.ahead();
        // While blood rises, the skin under it is as good as worn.
        let worn = self.flooded.get().map_or(skins::worn(), |(_, to)| to);
        let order = self.order.get().map(|o| Order { skin, ..o }).filter(|_| skin != worn);
        let Some(order) = order else {
            *ahead = Ahead { asked: ahead.asked + 1, ..Ahead::default() };
            return false;
        };
        if ahead.skin.replace(skin) == Some(skin) {
            return true;
        }
        ahead.next = None;
        let asked = ahead.ask();
        drop(ahead);
        let shared = self.ahead.clone();
        elsewhere(move || {
            let one = lock(&SPARE);
            let Some(set) = forged(&order, &|| lock(&shared).skin == Some(skin)) else { return };
            drop(one);
            let mut ahead = lock(&shared);
            if ahead.skin == Some(skin) {
                ahead.next = Some(Next { order, set });
            }
            drop(ahead);
            if cache::keeps() {
                stock(order, &shared, asked);
            }
        });
        true
    }

    /// Whether another skin is being forged, or waits to be put on.
    pub(crate) fn forging(&self) -> bool {
        self.ahead().skin.is_some()
    }
    pub(crate) fn unprepared(&self) -> bool {
        self.order.get().is_none()
    }

    /// The set forged ahead, once it is done.
    pub(crate) fn take_next(&self) -> Option<Next> {
        let mut ahead = self.ahead();
        let next = ahead.next.take()?;
        ahead.skin = None;
        Some(next)
    }

    /// Puts it on, colours and all.
    pub(crate) fn don(&self, next: Next) {
        skins::wear(next.order.skin);
        // Whatever was still being forged is for the old skin.
        let mine = self.ticket.fetch_add(1, Ordering::SeqCst) + 1;
        let mut done = lock(&self.done);
        hang(next.set, &self.set);
        self.order.set(Some(next.order));
        *done = mine;
    }

    /// Has the blood drawn over the window from the next view on, at `level`: see `flood.wgsl`.
    pub(crate) fn flood_from(&self, next: &Next) {
        self.flood.snap(0.0);
        self.flooded.set(Some((skins::worn(), next.order.skin)));
    }
    pub(crate) fn flood_to(&self, level: f32) {
        self.flood.set(level);
    }
    pub(crate) fn flood_over(&self) {
        self.flooded.set(None);
    }

    /// Whether the picture on screen is the one last asked for: this size, scale and skin.
    pub fn ready(&self) -> bool {
        // One that is just being hung is not there yet.
        self.done.try_lock().is_ok_and(|done| *done == self.ticket.load(Ordering::SeqCst))
    }

    /// Wraps `content` (laid out at exactly `panel` points). `scale` is the device scale. The
    /// result is [`Frame::window`] points in size.
    pub fn wrap(&self, look: Look, panel: (f32, f32), scale: f32, heart: &Heart, content: El) -> El {
        self.prepare(look, panel, scale);
        heart.prepare((HEART * scale).round() as usize);
        let i = Frame::INSETS;
        let (w, h) = Frame::window(panel);
        // The shaders of a skin that is being forged are compiled meanwhile, out of sight under
        // the slab, so that nothing is missing when it is put on. Their place is always there: were
        // it to come and go, the panel would move in the tree and lose the keyboard.
        let mut warming = el().absolute(i.left + 20.0, i.top + 20.0).size(1.0, 1.0).inert();
        if let Some(skin) = self.ahead().skin.filter(|_| look.shaded()) {
            for d in shaders::DRESSED {
                let shader = ElementShader::new(d.of(skin)).hide_while_compiling();
                warming = warming.child(el().absolute(0.0, 0.0).size(1.0, 1.0).inert().shader(shader));
            }
        }
        let mut out = el()
            .size(w, h)
            .child(warming)
            .child(
                el().absolute(i.left - RAIL, i.top - RAIL)
                    .size(panel.0 + 2.0 * RAIL, panel.1 + 2.0 * RAIL)
                    .fill(ink().void)
                    .pixels(self.set[STONE].pixels()),
            )
            .child(el().absolute(i.left, i.top).size(panel.0, panel.1).child(content))
            .child(heart.el(look, HEART).absolute(w * 0.5 - HEART * 0.5, HEART_Y - HEART * 0.5));
        for (cut, strip) in cuts(w, h, scale).iter().zip(&self.set) {
            out = out.child(
                el().absolute(cut.x as f32 / scale, cut.y as f32 / scale)
                    .size(cut.w as f32 / scale, cut.h as f32 / scale)
                    .inert()
                    .pixels(strip.pixels()),
            );
        }
        if look.shaded() {
            let (gw, gh) = glow_px(w, scale, skins::worn());
            let from = ((w * scale * 0.5) as usize).saturating_sub(gw / 2);
            out = out.child(
                el().absolute(from as f32 / scale, 0.0).size(gw as f32 / scale, gh as f32 / scale).inert().shader(
                    ElementShader::new(shaders::GLOW.worn())
                        .texture(self.set[ANSWER].pixels())
                        .live_f32(heart.pulse())
                        .hide_while_compiling(),
                ),
            );
        }
        if let Some((was, skin)) = self.flooded.get().filter(|_| look.shaded()) {
            let of = |skin: Skin| skin.matter().dyed(Color { r: 0.20, g: 0.0026, b: 0.0058, a: 1.0 });
            let (old, new) = (of(was), of(skin));
            let piece = |x: f32, y: f32, w0: f32, h0: f32, mask: Option<&Picture>| {
                let mut s = ElementShader::new(&*shaders::FLOOD)
                    .hide_while_compiling()
                    .live_f32(self.flood.smooth_with(motion::hold(FLOOD)));
                for v in [x, y, if mask.is_some() { 1.0 } else { 0.0 }, w, h, 0.0, 0.0] {
                    s = s.uniform_f32(v);
                }
                for v in [old.r, old.g, old.b, 0.0, new.r, new.g, new.b, 0.0] {
                    s = s.uniform_f32(v);
                }
                if let Some(mask) = mask {
                    s = s.texture(mask.pixels());
                }
                el().absolute(x, y).size(w0, h0).inert().shader(s)
            };
            let (r, half) = (RAIL, HEART * 0.5);
            out = out.child(piece(i.left - r, i.top - r, panel.0 + 2.0 * r, panel.1 + 2.0 * r, None)).child(piece(
                w * 0.5 - half,
                HEART_Y - half,
                HEART,
                HEART,
                Some(heart.shape()),
            ));
            for (cut, strip) in cuts(w, h, scale).iter().zip(&self.set) {
                let v = |n: usize| n as f32 / scale;
                out = out.child(piece(v(cut.x), v(cut.y), v(cut.w), v(cut.h), Some(strip)));
            }
        }
        out
    }
}

/// Seconds the blood takes to rise, and again to drain.
pub(crate) const FLOOD: f32 = 0.13;

/// Everything for an order, or nothing if it is no longer wanted.
fn forged(order: &Order, wanted: &dyn Fn() -> bool) -> Option<Set> {
    cache::kept(&order.name(), || forge_all(order, wanted))
}

fn forge_all(order: &Order, wanted: &dyn Fn() -> bool) -> Option<Set> {
    // Held here so that the pieces share it.
    let _grain = (Grain::hammer(), Grain::scale());
    let (w, h) = Frame::window(order.panel);
    let (skin, scale) = (order.skin, order.scale);
    let plan = plan(w, h);
    let strokes = grow(skin.matter().growth, &plan, ornament::frame(&plan));
    let lamp = Lamp { at: plan.heart, z: 10.0, reach: 34.0 };
    let (mut set, mut answer) = (Vec::new(), Packed::default());
    for cut in cuts(w, h, scale) {
        let p = forge(&Bench { skin, cut, scale, lamp, shadow: 0.55, threads: threads() }, &strokes);
        if !wanted() {
            return None;
        }
        // The top strip is the first.
        if set.is_empty() {
            let (gw, gh) = glow_px(w, scale, skin);
            let from = ((w * scale * 0.5) as usize).saturating_sub(gw / 2);
            // Light has no fine detail: one texel for every two by two pixels.
            let mut lit = Vec::with_capacity(gw * gh);
            for y in (0..gh).step_by(2) {
                for x in (from..from + gw).step_by(2) {
                    let at = |x: usize, y: usize| {
                        let i = y * p.w as usize + x;
                        if x < p.w as usize { u32::from(p.answer.get(i).copied().unwrap_or(0)) } else { 0 }
                    };
                    let v = ((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8;
                    lit.extend([v, v, v, 255]);
                }
            }
            answer = Packed::new(gw as u32 / 2, gh as u32 / 2, &lit);
        }
        set.push(Packed::new(p.w, p.h, &p.rgba));
    }
    // The slab is cut at one pixel a point whatever the screen: in the dark nobody can tell, and
    // at twice the scale it is a quarter of the memory.
    let fine = scale.min(1.0) * if order.look.shaded() { 1.0 } else { 0.5 };
    let (sw, sh, px) = slab(order.panel.0 + 2.0 * RAIL, order.panel.1 + 2.0 * RAIL, fine, threads(), skin);
    set.extend([answer, Packed::new(sw, sh, &px)]);
    Some(set)
}

fn hang(set: Set, to: &[Picture; 6]) {
    for (to, packed) in to.iter().zip(set) {
        to.hang(packed);
    }
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get().min(6))
}

/// How much of the top strip answers the heart: all of it, where there is fire in the metal.
fn glow_px(w: f32, scale: f32, skin: Skin) -> (usize, usize) {
    let wide = if skin.matter().heat.is_some() { w } else { GLOW.0 * 2.0 };
    ((wide * scale) as usize & !1, (GLOW.1 * scale) as usize & !1)
}

pub(crate) fn plan(w: f32, h: f32) -> Plan {
    let i = Frame::INSETS;
    Plan {
        w,
        h,
        left: i.left - RAIL,
        top: i.top - RAIL,
        right: w - i.right + RAIL,
        bottom: h - i.bottom + RAIL,
        heart: v2(w * 0.5, HEART_Y),
    }
}

/// The four strips of the window that hold metal, in device pixels: top, bottom, left, right.
fn cuts(w: f32, h: f32, scale: f32) -> [Cut; 4] {
    let i = Frame::INSETS;
    let px = |v: f32| (v * scale).round() as usize;
    let (pw, ph) = (px(w), px(h));
    let (t, b, s) = (px(i.top + REACH).min(ph / 2), px(i.bottom + REACH).min(ph / 2), px(i.left + REACH).min(pw / 2));
    let mid = ph - t - b;
    [
        Cut { x: 0, y: 0, w: pw, h: t },
        Cut { x: 0, y: ph - b, w: pw, h: b },
        Cut { x: 0, y: t, w: s, h: mid },
        Cut { x: pw - s, y: t, w: s, h: mid },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_tile_the_window_edge_at_every_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for panel in [(780.0, 520.0), (640.0, 333.0), (1200.0, 801.0)] {
                let (w, h) = Frame::window(panel);
                let [t, b, l, r] = cuts(w, h, scale);
                assert_eq!(t.h + l.h + b.h, (h * scale).round() as usize);
                assert_eq!((l.y, r.y, b.y), (t.h, t.h, t.h + l.h));
                assert_eq!(r.x + r.w, t.w);
            }
        }
    }

    /// Two pieces cut from one drawing must agree where they meet.
    fn bench(skin: Skin, cut: Cut, threads: usize) -> Bench {
        let lamp = Lamp { at: v2(170.0, HEART_Y), z: 10.0, reach: 34.0 };
        Bench { skin, cut, scale: 1.0, lamp, shadow: 0.5, threads }
    }

    /// Forged with this machine's own sines, so only one kind of machine compares it.
    #[test]
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    fn the_set_that_ships_is_what_is_forged_today() {
        let now = forge_all(&FIRST, &|| true).unwrap();
        if std::env::var_os("FORGE_FIRST").is_some() {
            let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/first.forged");
            return std::fs::write(file, cache::coded(&now)).unwrap();
        }
        let ships = cache::read(FIRST_SET).unwrap();
        let same = |(a, b): (&Packed, &Packed)| (a.w, a.h, a.open()) == (b.w, b.h, b.open());
        assert!(
            ships.len() == now.len() && ships.iter().zip(&now).all(same),
            "run this test once with FORGE_FIRST=1 to forge it again"
        );
    }

    /// However many hands work on it, and whichever comes first, in every skin.
    #[test]
    fn the_same_order_gives_the_same_pixels() {
        let (w, h) = Frame::window((300.0, 220.0));
        let strokes = ornament::frame(&plan(w, h));
        for skin in Skin::ALL {
            let go = |threads| {
                let p = forge(&bench(skin, Cut { x: 0, y: 20, w: 120, h: 230 }, threads), &strokes);
                (p.rgba, p.answer, slab(90.0, 70.0, 1.0, threads, skin))
            };
            let one = go(1);
            for threads in 2..=5 {
                assert!(go(threads) == one, "{} differs on {threads} threads", skin.key());
            }
        }
    }

    #[test]
    fn pieces_join_without_a_seam() {
        let (w, h) = Frame::window((300.0, 220.0));
        let strokes = ornament::frame(&plan(w, h));
        let go = |cut| forge(&bench(Skin::Garnet, cut, 2), &strokes).rgba;
        let whole = go(Cut { x: 0, y: 60, w: 80, h: 80 });
        let lower = go(Cut { x: 0, y: 100, w: 80, h: 40 });
        let worst = whole[40 * 80 * 4..].iter().zip(&lower).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(worst <= 24, "seam differs by {worst}");
    }

    #[test]
    fn outside_the_metal_is_clear() {
        let (w, h) = Frame::window((780.0, 520.0));
        let strokes = ornament::frame(&plan(w, h));
        let p = forge(&bench(Skin::Garnet, Cut { x: 220, y: 0, w: 30, h: 40 }, 2), &strokes);
        assert!(p.rgba.chunks(4).all(|c| c[3] == 0));
    }
}
