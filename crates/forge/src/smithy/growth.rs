//! What a skin's frame has turned into. The drawing is the same iron frame every time; here it
//! becomes bone, rots, or burns, without moving anything the panel depends on.

use super::math::{Dice, V2, mix, sat, step, v2};
use super::noise::Grain;
use super::ornament::Plan;
use super::stroke::{Arc4, Metal, Section, Stroke, boss, leaf, line, through};
use Metal::{Garnet, Iron};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Growth {
    /// As it left the anvil.
    None,
    /// Rails are spines, ribs are ribs.
    Bone,
    /// Eaten, blistered, and dripping.
    Rot,
    /// Split by heat, with tongues of iron along the crown.
    Burnt,
}

/// The bare stretches of the four rails: from, to, and which way is out.
fn stretches(p: &Plan) -> [(V2, V2, V2); 6] {
    let (l, t, r, b, cx) = (p.left, p.top, p.right, p.bottom, p.w * 0.5);
    let (sx, sy) = (((r - l) * 0.21).min(150.0), ((b - t) * 0.30).min(136.0));
    [
        (v2(l, t + sy * 0.55), v2(l, b - sy * 0.55), v2(-1.0, 0.0)),
        (v2(r, t + sy * 0.55), v2(r, b - sy * 0.55), v2(1.0, 0.0)),
        (v2(l + sx * 0.8, b), v2(cx - 52.0, b), v2(0.0, 1.0)),
        (v2(r - sx * 0.8, b), v2(cx + 52.0, b), v2(0.0, 1.0)),
        (v2(l + sx * 0.8, t), v2(cx - 100.0, t), v2(0.0, -1.0)),
        (v2(r - sx * 0.8, t), v2(cx + 100.0, t), v2(0.0, -1.0)),
    ]
}

/// The back of the crown's arch, from its foot to near its top; `k` is -1 left, 1 right.
fn arch(p: &Plan, k: f32) -> Vec<V2> {
    let at = |(u, v): (f32, f32)| v2(p.w * 0.5 + k * u * 1.16, p.top - v * 1.16);
    let pts = [(182.0, 0.0), (140.0, 3.0), (104.0, 9.5), (74.0, 22.0), (52.0, 39.0), (31.0, 53.5), (12.0, 59.0)];
    through(&pts.map(at), 10)
}

pub fn grow(kind: Growth, plan: &Plan, strokes: Vec<Stroke>) -> Vec<Stroke> {
    match kind {
        Growth::None => strokes,
        Growth::Bone => bone(plan, strokes),
        Growth::Rot => rot(plan, strokes),
        Growth::Burnt => burnt(plan, strokes),
    }
}

/// One vertebra lying along `a`, its spine towards `n`.
fn vertebra(out: &mut Vec<Stroke>, c: V2, a: V2, n: V2, k: f32, dice: &mut Dice) {
    let long = 4.4 * k;
    // The body: a spool, waisted, with a lip at each end.
    out.push(Stroke::new(Section::Round, Iron).lift(0.95).along(
        &line(c - a * long, c + a * long, 10),
        move |t| {
            let q = (t * 2.0 - 1.0).abs();
            k * (3.2 + 1.9 * q.powi(3)) * (1.0 - 0.45 * step(0.90, 1.0, q))
        },
        |_| 1.4,
    ));
    // The spinous process, swept back and knobbed.
    let (reach, lean) = (dice.between(8.0, 11.5) * k, dice.between(0.35, 0.85));
    let tip = c + n * reach + a * (reach * lean);
    let path = Arc4(c + n * 1.0, c + n * (reach * 0.5), c + n * (reach * 0.8) + a * (reach * lean * 0.4), tip);
    out.push(Stroke::new(Section::Round, Iron).lift(0.9).weld(1.4).along(
        &path.path(12),
        move |t| k * (2.5 - 2.3 * t + 1.35 * step(0.70, 0.95, t)),
        |t| 1.8 - 0.8 * t,
    ));
    // Wings to both sides, short, seen from above.
    for side in [-1.0, 1.0] {
        let from = c + n * 0.8 + a * (side * 1.4);
        let to = c - n * (4.7 * k) + a * (side * 2.6 * k);
        out.push(Stroke::new(Section::Round, Iron).lift(0.9).weld(1.0).along(
            &line(from, to, 6),
            move |t| k * (1.7 - 0.7 * t + 0.5 * step(0.7, 1.0, t)),
            |t| 3.4 - 1.6 * t,
        ));
    }
}

fn bone(plan: &Plan, strokes: Vec<Stroke>) -> Vec<Stroke> {
    let mut dice = Dice::new(206);
    let mut out = Vec::with_capacity(strokes.len() + 200);
    for mut s in strokes {
        if s.metal == Iron {
            // Nothing here was ever sharpened: blades are ribs, thorns are spurs, all of it round.
            let last = s.knots.len() - 1;
            let spur = last == 14;
            let blade = s.section == Section::Blade;
            for (i, k) in s.knots.iter_mut().enumerate() {
                let t = i as f32 / last as f32;
                if spur {
                    k.r = k.r * 0.95 + 0.50 * step(0.0, 0.5, t) * (1.0 - step(0.97, 1.0, t) * 0.4);
                } else if blade {
                    // A rib has a head where it is rooted, and ends blunt.
                    k.r = k.r * (0.86 + 0.40 * step(0.14, 0.02, t)) + 0.35 * step(0.6, 1.0, t);
                }
            }
            s.section = Section::Round;
            s.lift *= 0.92;
        }
        out.push(s);
    }
    for (from, to, n) in stretches(plan) {
        let len = (to - from).len();
        let a = (to - from).unit();
        let mut s = 5.0;
        while s < len - 5.0 {
            // Largest in the middle of a stretch.
            let k = mix(0.78, 1.06, sat(s.min(len - s) / 70.0));
            vertebra(&mut out, from + a * s, a, n, k, &mut dice);
            s += 11.6 * k;
        }
    }
    out
}

fn rot(plan: &Plan, strokes: Vec<Stroke>) -> Vec<Stroke> {
    let grain = Grain::hammer();
    let mut dice = Dice::new(1348);
    let mut out = Vec::with_capacity(strokes.len() + 200);
    let mut blisters = Vec::new();
    for mut s in strokes {
        if s.metal == Iron {
            let bar = s.section == Section::Bar;
            for k in &mut s.knots {
                // Eaten thin here, swollen with salts there.
                let v = grain.at(k.p * 0.30 + v2(12.0, 71.0)).0 - 0.5;
                k.r *= (1.0 + 2.2 * v).clamp(0.55, 1.45);
                if bar && dice.roll() < 0.10 {
                    let off = v2(dice.between(-1.0, 1.0), dice.between(-1.0, 1.0)) * (k.r * 0.8);
                    let big = dice.between(0.9, 2.3);
                    blisters.push(boss(k.p + off, big, k.z + k.r * 0.45, 0.75, Iron));
                    blisters.push(boss(k.p + off * 1.7, big * 0.6, k.z + k.r * 0.3, 0.8, Iron));
                }
            }
        }
        out.push(s);
    }
    out.extend(blisters);
    // It weeps: drops of the same glass as the heart, hanging where water would.
    let drop = |out: &mut Vec<Stroke>, at: V2, len: f32, r: f32| {
        out.push(Stroke::new(Section::Round, Garnet).lift(0.9).along(
            &line(at, at + v2(0.0, len), 16),
            move |t| {
                let bulb = (-((t - 0.86) / 0.13).powi(2)).exp();
                r * (0.95 * (1.0 - t).powi(3) + 0.24 + 0.85 * bulb) * (1.0 - step(0.95, 1.0, t) * 0.6)
            },
            |t| 3.6 - 1.2 * t,
        ));
    };
    let (l, r, b, t, cx) = (plan.left, plan.right, plan.bottom, plan.top, plan.w * 0.5);
    let mut x = l + 26.0;
    while x < r - 26.0 {
        if (x - cx).abs() > 22.0 {
            let long = dice.between(5.0, 13.0) + 11.0 * dice.roll().powi(4);
            drop(&mut out, v2(x, b + 1.0), long, dice.between(1.7, 2.9));
        }
        x += if dice.roll() < 0.5 { dice.between(6.0, 14.0) } else { dice.between(24.0, 70.0) };
    }
    for k in [-1.0, 1.0] {
        let back = arch(plan, k);
        for (f, long) in [(0.30, 7.0), (0.42, 11.0), (0.56, 8.0), (0.72, 6.5)] {
            let p = back[(f * (back.len() - 1) as f32) as usize];
            drop(&mut out, p + v2(dice.between(-4.0, 4.0), 1.0), long * dice.between(0.8, 1.2), 2.0);
        }
        // Down the outer arms of the corners.
        let side = if k < 0.0 { l } else { r };
        for y in [t + 8.0, t + 34.0, (t + b) * 0.5 + 22.0] {
            drop(&mut out, v2(side + k * dice.between(1.0, 4.0), y), dice.between(10.0, 19.0), 2.1);
        }
    }
    out
}

fn burnt(plan: &Plan, strokes: Vec<Stroke>) -> Vec<Stroke> {
    let mut dice = Dice::new(1666);
    let mut out = Vec::with_capacity(strokes.len() + 80);
    for mut s in strokes {
        if s.metal == Iron {
            let bar = s.section == Section::Bar;
            let last = s.knots.len() - 1;
            for (i, k) in s.knots.iter_mut().enumerate() {
                let ends = (i.min(last - i) as f32 / 4.0).min(1.0);
                // Scale came off in flakes, so the edge is broken, not wavy.
                let bite = if dice.roll() < 0.22 { dice.between(0.62, 0.80) } else { dice.between(0.94, 1.12) };
                k.r *= mix(1.0, bite, ends * if bar { 1.0 } else { 0.5 });
                k.p = k.p + v2(dice.between(-0.35, 0.35), dice.between(-0.35, 0.35)) * ends;
            }
            // A blade here and there broke in the fire.
            if s.section == Section::Blade && last > 14 && dice.roll() < 0.16 {
                let keep = s.knots.len() * 6 / 10;
                s.knots.truncate(keep);
            }
        }
        out.push(s);
    }
    // Tongues along the back of the crown and off the corners, all drawn one way by the draught.
    let tongue = |out: &mut Vec<Stroke>, root: V2, len: f32, lean: f32, z: f32| {
        // Never out of the window.
        let len = len.min(root.y - 4.0);
        if len < 5.0 {
            return;
        }
        let up = v2(0.0, -1.0);
        let c = Arc4(
            root + v2(0.0, 1.5),
            root + up * (len * 0.35) + v2(lean * 0.9, 0.0),
            root + up * (len * 0.65) - v2(lean * 0.8, 0.0),
            root + up * len + v2(lean, 0.0),
        );
        out.push(leaf(c, 1.3 + len * 0.075, 0.24, z, Iron));
    };
    for k in [-1.0, 1.0] {
        let back = arch(plan, k);
        let n = back.len() - 1;
        let mut f = 0.10;
        while f < 0.90 {
            let high = mix(9.0, 27.0, step(0.05, 0.55, f)) * dice.between(0.55, 1.15);
            tongue(&mut out, back[(f * n as f32) as usize], high, dice.between(2.0, 5.5), dice.between(0.4, 2.6));
            f += dice.between(0.035, 0.085);
        }
        let side = if k < 0.0 { plan.left } else { plan.right };
        for (dx, dy, len) in [(14.0, -17.0, 13.0), (27.0, -16.0, 19.0), (41.0, -13.0, 15.0), (58.0, -10.0, 11.0)] {
            tongue(&mut out, v2(side - k * dx, plan.top + dy), len * dice.between(0.8, 1.2), 3.0, 1.0);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Frame;

    #[test]
    fn nothing_grows_out_of_the_window_or_over_the_text() {
        for panel in [(780.0, 520.0), (520.0, 300.0)] {
            let (w, h) = Frame::window(panel);
            let i = Frame::INSETS;
            let plan = crate::frame::plan(w, h);
            for kind in [Growth::Bone, Growth::Rot, Growth::Burnt] {
                let grown = grow(kind, &plan, Vec::new());
                assert!(!grown.is_empty(), "{kind:?}");
                for k in grown.iter().flat_map(|s| &s.knots) {
                    assert!(k.p.x - k.r > 0.0 && k.p.x + k.r < w, "{kind:?} {:?}", k.p);
                    assert!(k.p.y - k.r > 0.0 && k.p.y + k.r < h, "{kind:?} {:?}", k.p);
                    // As far in as the plain frame's own rails come, and no further.
                    let over = 3.0;
                    let inside = k.p.x - k.r > i.left + over
                        && k.p.x + k.r < w - i.right - over
                        && k.p.y - k.r > i.top + over
                        && k.p.y + k.r < h - i.bottom - over;
                    assert!(!inside, "{kind:?} covers the panel at {:?}", k.p);
                }
            }
        }
    }
}
