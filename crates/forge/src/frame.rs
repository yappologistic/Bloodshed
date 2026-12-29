//! The wrought frame. The window is larger than the panel it holds: ornament lives in the
//! margin, and everything outside the metal is transparent.

use rune::{El, ElementShader, Live, Pixels, ShaderSpec, el};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use crate::smithy::math::v2;
use crate::smithy::ornament::{self, Plan};
use crate::smithy::relief::{Bench, Cut, Lamp, forge};
use crate::smithy::slab::slab;
use crate::{Heart, Look, ink};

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

fn glow_wgsl() -> &'static ShaderSpec {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    SPEC.get_or_init(|| ShaderSpec::new(include_str!("wgsl/glow.wgsl")))
}
pub(crate) fn shaders() -> [ShaderSpec; 1] {
    [glow_wgsl().clone()]
}

type Key = (u32, u32, u32);

/// Holds the forged metal for the size it was last asked for.
///
/// Metal is worked on background threads, a few hundred milliseconds for a new size or scale; the
/// previous picture stays until then. Call [`Frame::prepare`] early in `main` and the first
/// window opens with it ready.
pub struct Frame {
    /// Top, bottom, left, right.
    strips: [Pixels; 4],
    answer: Pixels,
    /// The slab the panel is cut from.
    stone: Pixels,
    key: Cell<Option<Key>>,
    ticket: Arc<AtomicU64>,
    ready: Live<f32>,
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
            strips: std::array::from_fn(|_| Pixels::new()),
            answer: Pixels::new(),
            stone: Pixels::new(),
            key: Cell::new(None),
            ticket: Arc::new(AtomicU64::new(0)),
            ready: Live::new(0.0),
        }
    }

    /// Window size for a panel of this size.
    pub fn window(panel: (f32, f32)) -> (f32, f32) {
        let i = Frame::INSETS;
        (panel.0 + i.left + i.right, panel.1 + i.top + i.bottom)
    }

    /// Starts work on the metal for this panel and device scale, if it is not already there.
    pub fn prepare(&self, panel: (f32, f32), scale: f32) {
        let (w, h) = Frame::window(panel);
        let key = ((w * 8.0) as u32, (h * 8.0) as u32, (scale * 64.0) as u32);
        if self.key.replace(Some(key)) == Some(key) {
            return;
        }
        let mine = self.ticket.fetch_add(1, Ordering::SeqCst) + 1;
        let (strips, answer, stone) = (self.strips.clone(), self.answer.clone(), self.stone.clone());
        let (ticket, ready) = (self.ticket.clone(), self.ready.clone());
        let work = move || {
            let plan = plan(w, h);
            let strokes = ornament::frame(&plan);
            let cuts = cuts(w, h, scale);
            let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(6));
            let lamp = Lamp { at: plan.heart, z: 10.0, reach: 34.0 };
            let plates: Vec<_> =
                cuts.iter().map(|&cut| forge(&Bench { cut, scale, lamp, shadow: 0.55, threads }, &strokes)).collect();
            if ticket.load(Ordering::SeqCst) != mine {
                return;
            }
            let (gw, gh) = glow_px(scale);
            let from = ((w * scale * 0.5) as usize).saturating_sub(gw / 2);
            let top = &plates[0];
            let mut lit = Vec::with_capacity(gw * gh * 4);
            for y in 0..gh {
                for x in 0..gw {
                    let i = y * top.w as usize + from + x;
                    let v = if from + x < top.w as usize { top.answer.get(i).copied().unwrap_or(0) } else { 0 };
                    lit.extend([v, v, v, 255]);
                }
            }
            answer.set(gw as u32, gh as u32, lit);
            for (s, p) in strips.iter().zip(plates) {
                s.set(p.w, p.h, p.rgba);
            }
            ready.set(1.0);
            // The panel is already dark; the stone's cracks may come a moment after the iron.
            let (sw, sh, px) = slab(panel.0 + 2.0 * RAIL, panel.1 + 2.0 * RAIL, scale, threads);
            if ticket.load(Ordering::SeqCst) == mine {
                stone.set(sw, sh, px);
            }
        };
        // A headless run has nobody to wait for a second frame.
        if rune::is_headless() {
            work();
        } else {
            std::thread::spawn(work);
        }
    }

    /// Wraps `content` (laid out at exactly `panel` points). `scale` is the device scale. The
    /// result is [`Frame::window`] points in size.
    pub fn wrap(&self, look: Look, panel: (f32, f32), scale: f32, heart: &Heart, content: El) -> El {
        self.prepare(panel, scale);
        heart.prepare((HEART * scale).round() as usize);
        let i = Frame::INSETS;
        let (w, h) = Frame::window(panel);
        let mut out = el()
            .size(w, h)
            .child(
                el().absolute(i.left - RAIL, i.top - RAIL)
                    .size(panel.0 + 2.0 * RAIL, panel.1 + 2.0 * RAIL)
                    .fill(ink::VOID)
                    .pixels(&self.stone),
            )
            .child(el().absolute(i.left, i.top).size(panel.0, panel.1).child(content))
            .child(heart.el(look, HEART).absolute(w * 0.5 - HEART * 0.5, HEART_Y - HEART * 0.5));
        for (cut, strip) in cuts(w, h, scale).iter().zip(&self.strips) {
            out = out.child(
                el().absolute(cut.x as f32 / scale, cut.y as f32 / scale)
                    .size(cut.w as f32 / scale, cut.h as f32 / scale)
                    .inert()
                    .pixels(strip),
            );
        }
        if look.shaded() {
            let (gw, gh) = glow_px(scale);
            let from = ((w * scale * 0.5) as usize).saturating_sub(gw / 2);
            out = out.child(
                el().absolute(from as f32 / scale, 0.0).size(gw as f32 / scale, gh as f32 / scale).inert().shader(
                    ElementShader::new(glow_wgsl())
                        .texture(&self.answer)
                        .live_f32(heart.pulse())
                        .hide_while_compiling(),
                ),
            );
        }
        out
    }
}

fn glow_px(scale: f32) -> (usize, usize) {
    ((GLOW.0 * 2.0 * scale) as usize & !1, (GLOW.1 * scale) as usize)
}

fn plan(w: f32, h: f32) -> Plan {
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
    #[test]
    fn pieces_join_without_a_seam() {
        let (w, h) = Frame::window((300.0, 220.0));
        let strokes = ornament::frame(&plan(w, h));
        let lamp = Lamp { at: v2(w * 0.5, HEART_Y), z: 10.0, reach: 34.0 };
        let go = |cut| forge(&Bench { cut, scale: 1.0, lamp, shadow: 0.5, threads: 2 }, &strokes).rgba;
        let whole = go(Cut { x: 0, y: 60, w: 80, h: 80 });
        let lower = go(Cut { x: 0, y: 100, w: 80, h: 40 });
        let worst = whole[40 * 80 * 4..].iter().zip(&lower).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(worst <= 24, "seam differs by {worst}");
    }

    #[test]
    fn outside_the_metal_is_clear() {
        let (w, h) = Frame::window((780.0, 520.0));
        let strokes = ornament::frame(&plan(w, h));
        let lamp = Lamp { at: v2(w * 0.5, HEART_Y), z: 10.0, reach: 34.0 };
        let p = forge(
            &Bench { cut: Cut { x: 220, y: 0, w: 30, h: 40 }, scale: 1.0, lamp, shadow: 0.5, threads: 2 },
            &strokes,
        );
        assert!(p.rgba.chunks(4).all(|c| c[3] == 0));
    }
}
