//! Ironwork for tools that draw over the whole screen: the loupe, the capture frame, the ruler,
//! the snap preview and the rings that find the pointer.
//!
//! `scale` is the device scale. Pieces are forged once for each size and kept until
//! [`forget`]; a new piece is empty for the few milliseconds that takes. All of it is inert.

use rune::{Color, El, Pixels, Shadow, el};
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, TAU};

use crate::smithy::math::{Dice, V2, mix, v2};
use crate::smithy::relief::{Bench, Cut, Lamp, forge};
use crate::smithy::stroke::{Metal, Section, Stroke, boss, line, thorn};
use crate::{Skin, ink, skins};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Piece {
    Loupe,
    Wreath,
    /// Turns clockwise from the upper left.
    Corner(u8),
}
type Key = (Piece, u32, u32, Skin);

thread_local! {
    static KEPT: RefCell<HashMap<Key, Pixels>> = RefCell::default();
}

/// Lets go of every piece. Call it when the tool closes.
pub fn forget() {
    KEPT.with_borrow_mut(HashMap::clear);
}

/// A picture `size` points square of `piece`, whose own measure is `d`.
fn picture(piece: Piece, d: f32, size: f32, scale: f32) -> El {
    let px = (size * scale).round().max(1.0) as usize;
    let skin = skins::worn();
    let key = (piece, (d * 8.0) as u32, (scale * 64.0) as u32, skin);
    let pixels = KEPT.with_borrow_mut(|kept| {
        kept.entry(key)
            .or_insert_with(|| {
                let pixels = Pixels::new();
                let to = pixels.clone();
                // A corner's shadow would be cut by its square, on a light screen visibly.
                let shadow = if matches!(piece, Piece::Corner(_)) { 0.0 } else { 0.5 };
                let work = move || {
                    let lamp = Lamp { at: v2(-1e4, -1e4), z: 1.0, reach: 1.0 };
                    let cut = Cut { x: 0, y: 0, w: px, h: px };
                    let p = forge(&Bench { skin, cut, scale, lamp, shadow, threads: 2 }, &strokes(piece, d, size));
                    to.set(p.w, p.h, p.rgba);
                };
                if rune::is_headless() {
                    work();
                } else {
                    std::thread::spawn(work);
                }
                pixels
            })
            .clone()
    });
    el().size(size, size).inert().pixels(&pixels)
}

/// A bar bent into a circle that is not quite one.
fn hoop(c: V2, r: f32, wander: f32, turns: f32, phase: f32) -> Vec<V2> {
    (0..=360)
        .map(|i| i as f32 / 360.0 * TAU)
        .map(|a| c + v2(a.cos(), a.sin()) * (r + wander * (a * turns + phase).sin()))
        .collect()
}

fn strokes(piece: Piece, d: f32, size: f32) -> Vec<Stroke> {
    let c = v2(size * 0.5, size * 0.5);
    let mut out = Vec::new();
    let mut dice = Dice::new(405 + d as u32);
    match piece {
        Piece::Loupe => {
            let r = d * 0.5;
            // A heavy hoop, a silver lip against the glass, one cane wound round the outside.
            out.push(Stroke::new(Section::Bar, Metal::Iron).lift(1.0).along(
                &hoop(c, r + 4.0, 0.0, 1.0, 0.0),
                |_| 4.4,
                |_| 3.0,
            ));
            out.push(Stroke::new(Section::Round, Metal::Silver).along(
                &hoop(c, r + 0.4, 0.0, 1.0, 0.0),
                |_| 0.9,
                |_| 6.0,
            ));
            let cane = hoop(c, r + 7.6, 2.0, 9.0, 0.6);
            out.push(Stroke::new(Section::Round, Metal::Iron).along(
                &cane,
                |_| 1.7,
                |t| 5.0 + 2.6 * (t * TAU * 9.0).cos(),
            ));
            let mut a = 0.2;
            while a < TAU {
                let dir = v2(a.cos(), a.sin());
                let at = cane[(a / TAU * 360.0) as usize];
                out.push(thorn(
                    at,
                    dir + dir.perp() * dice.between(-0.9, 0.9),
                    dice.between(5.0, 9.5),
                    1.7,
                    dice.between(-0.3, 0.3),
                    5.0,
                    Metal::Iron,
                ));
                a += if dice.roll() < 0.35 { 0.13 } else { dice.between(0.28, 0.62) };
            }
            for q in 0..4 {
                let a = (q as f32 + 0.5) * FRAC_PI_2;
                out.push(boss(c + v2(a.cos(), a.sin()) * (r + 4.0), 1.7, 6.0, 0.9, Metal::Gold));
            }
        }
        Piece::Wreath => {
            let r = d * 0.5;
            let turns = (d / 22.0).round().max(3.0);
            for (phase, girth) in [(0.0, 1.9), (3.1, 1.5)] {
                let cane = hoop(c, r, 2.4, turns, phase);
                out.push(Stroke::new(Section::Round, Metal::Iron).along(
                    &cane,
                    move |_| girth,
                    move |t| 4.0 + 2.2 * (t * TAU * turns + phase).cos(),
                ));
                let mut a = dice.between(0.0, 0.5);
                while a < TAU {
                    let dir = v2(a.cos(), a.sin()) * if dice.roll() < 0.3 { -1.0 } else { 1.0 };
                    let at = cane[(a / TAU * 360.0) as usize];
                    out.push(thorn(
                        at,
                        dir + dir.perp() * dice.between(-1.0, 1.0),
                        dice.between(5.0, 9.0),
                        1.6,
                        0.2,
                        4.5,
                        Metal::Iron,
                    ));
                    a += dice.between(9.0, 26.0) / r;
                }
            }
        }
        Piece::Corner(turn) => {
            // Drawn for the upper left, then turned: the light stays where it is.
            let a = CORNER - ARM;
            let mut raw = vec![
                Stroke::new(Section::Bar, Metal::Iron).along(
                    &line(v2(a, a), v2(CORNER, a), 40),
                    |t| mix(2.6, 0.5, t * t),
                    |_| 3.0,
                ),
                Stroke::new(Section::Bar, Metal::Iron).along(
                    &line(v2(a, a), v2(a, CORNER), 40),
                    |t| mix(2.6, 0.5, t * t),
                    |_| 3.0,
                ),
                thorn(v2(a + 1.0, a + 1.0), v2(-1.0, -1.0), 11.0, 2.6, 0.0, 4.0, Metal::Iron),
                thorn(v2(a + 11.0, a), v2(0.5, -1.0), 6.5, 1.7, 0.2, 3.5, Metal::Iron),
                thorn(v2(a, a + 15.0), v2(-1.0, 0.4), 6.0, 1.7, -0.2, 3.5, Metal::Iron),
            ];
            raw.push(boss(v2(a, a), 1.6, 6.0, 0.9, Metal::Gold));
            let spin = f32::from(turn) * FRAC_PI_2;
            out.extend(raw.iter().map(|s| s.mapped(|p| c + (p - c).turned(spin))));
        }
    }
    out
}

/// How far the loupe's ring and its thorns reach beyond the glass, in points.
pub const LOUPE_RIM: f32 = 20.0;

/// The ring of the loupe, for glass `d` points across. Lay it over the glass, whose edge it
/// covers: it is `d + 2 * LOUPE_RIM` points square, transparent inside.
pub fn loupe(scale: f32, d: f32) -> El {
    picture(Piece::Loupe, d, d + 2.0 * LOUPE_RIM, scale)
}

/// Room a wreath needs around its diameter, on every side.
pub const WREATH_RIM: f32 = 14.0;

/// Two canes twisted into a ring `d` points across: they close on the pointer. The element is
/// `d + 2 * WREATH_RIM` points square.
pub fn wreath(scale: f32, d: f32) -> El {
    picture(Piece::Wreath, d, d + 2.0 * WREATH_RIM, scale)
}

/// The square a corner is drawn in, and the length of its arms.
const CORNER: f32 = 44.0;
const ARM: f32 = 30.0;

/// Four iron corners standing just outside a `w` by `h` box; left out when they would touch.
fn corners(mut e: El, scale: f32, w: f32, h: f32) -> El {
    if w < 2.0 * ARM || h < 2.0 * ARM {
        return e;
    }
    // The arms' centre lines run 2 points outside the box.
    let out = CORNER - ARM + 2.0;
    let (r, b) = (w + out - CORNER, h + out - CORNER);
    for (turn, x, y) in [(0, -out, -out), (1, r, -out), (2, r, b), (3, -out, b)] {
        e = e.child(picture(Piece::Corner(turn), ARM, CORNER, scale).absolute(x, y));
    }
    e
}

/// Around a region being captured, `w` by `h` points.
pub fn capture(scale: f32, w: f32, h: f32) -> El {
    // A light line and a dark one, so that it shows on anything.
    let line = |d: f32| el().pin(Some(d), Some(d), Some(d), Some(d)).inert();
    let e = el()
        .size(w.max(1.0), h.max(1.0))
        .inert()
        .child(line(-1.0).border(1.0, ink().void.alpha(0.7)))
        .child(line(0.0).border(1.0, ink().silver.alpha(0.85)));
    corners(e, scale, w, h)
}

/// Where a window is about to go, `w` by `h` points: dark glass, blood along its edge.
pub fn snap(scale: f32, w: f32, h: f32) -> El {
    let pane = el()
        .size(w.max(1.0), h.max(1.0))
        .inert()
        .fill(ink().void.alpha(0.42))
        .child(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).box_shadow(Shadow {
            x: 0.0,
            y: 0.0,
            blur: 30.0,
            spread: 0.0,
            color: ink().garnet.alpha(0.6),
            inset: true,
        }))
        .border(1.5, ink().arterial.alpha(0.85));
    corners(pane, scale, w, h)
}

/// A measured box, `w` by `h` points, ticked along its top and left edges every `unit` points:
/// pass the size of ten pixels. Every fifth tick is longer.
pub fn ruler(w: f32, h: f32, unit: f32) -> El {
    let ink = ink().arterial;
    let mut e = el().size(w.max(1.0), h.max(1.0)).inert().border(1.0, ink).fill(Color { a: 0.07, ..ink });
    // Ticks closer than 5 points are noise.
    let step = if unit >= 5.0 { unit } else { unit * 5.0 };
    if step < 5.0 {
        return e;
    }
    for i in 1..((w.max(h) / step) as usize).min(600) {
        let (at, long) = (i as f32 * step, if i % 5 == 0 { 9.0 } else { 5.0 });
        if at < w - 1.0 {
            e = e.child(el().absolute(at, -long).size(1.0, long).fill(ink));
        }
        if at < h - 1.0 {
            e = e.child(el().absolute(-long, at).size(long, 1.0).fill(ink));
        }
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plate(piece: Piece, d: f32, size: f32) -> (usize, Vec<u8>) {
        let px = size as usize;
        let lamp = Lamp { at: v2(-1e4, -1e4), z: 1.0, reach: 1.0 };
        let cut = Cut { x: 0, y: 0, w: px, h: px };
        let p = forge(
            &Bench { skin: Skin::Garnet, cut, scale: 1.0, lamp, shadow: 0.0, threads: 2 },
            &strokes(piece, d, size),
        );
        (px, p.rgba)
    }

    #[test]
    fn glass_is_clear_and_nothing_is_cut_off() {
        let (n, px) = plate(Piece::Loupe, 120.0, 120.0 + 2.0 * LOUPE_RIM);
        let (m, wreath) = plate(Piece::Wreath, 100.0, 100.0 + 2.0 * WREATH_RIM);
        assert_eq!(px[(n / 2 * n + n / 2) * 4 + 3], 0, "the glass must stay clear");
        assert!(px[(n / 2 * n + 16) * 4 + 3] > 200, "there is a ring");
        for (n, px) in [(n, &px), (m, &wreath)] {
            for i in 0..n {
                for at in [i, (n - 1) * n + i, i * n, i * n + n - 1] {
                    assert_eq!(px[at * 4 + 3], 0, "a thorn is cut off at {i}");
                }
            }
        }
    }

    #[test]
    fn corners_leave_the_region_clear() {
        for (turn, inner) in [(0u8, (40, 40)), (1, (4, 40)), (2, (4, 4)), (3, (40, 4))] {
            let (n, px) = plate(Piece::Corner(turn), ARM, CORNER);
            assert_eq!(px[(inner.1 * n + inner.0) * 4 + 3], 0, "corner {turn} covers the region");
            assert!(px.chunks(4).any(|p| p[3] > 200));
        }
    }
}
