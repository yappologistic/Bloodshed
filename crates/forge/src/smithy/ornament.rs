//! What is forged: the frame, drawn as strokes for any window size.

use super::math::{Dice, V2, mix, step, v2};
use super::stroke::{Arc4, Metal, Section, Stroke, boss, leaf, line, thorn, through};
use Metal::{Iron, Silver};

/// The frame's skeleton, in points from the window's top left.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub w: f32,
    pub h: f32,
    /// Centre lines of the four rails.
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// Middle of the stone at the crown.
    pub heart: V2,
}

impl Plan {
    fn cx(&self) -> f32 {
        self.w * 0.5
    }
}

/// A bar that is heavy at its ends and light in the middle.
fn rail(a: V2, b: V2, heavy: f32, light: f32) -> Stroke {
    let len = (b - a).len();
    let n = (len / 7.0).ceil().max(8.0) as usize;
    Stroke::new(Section::Bar, Iron).lift(0.9).along(
        &line(a, b, n),
        move |t| {
            let end = (t.min(1.0 - t) * len / 120.0).min(1.0);
            mix(heavy, light, end * end * (3.0 - 2.0 * end))
        },
        |_| 0.6,
    )
}

/// A cane that climbs along a rail, over and under it, and thins until it is only a thorn.
fn briar(
    out: &mut Vec<Stroke>,
    at: &dyn Fn(f32, f32) -> V2,
    len: f32,
    wave: f32,
    reach: f32,
    phase: f32,
    dice: &mut Dice,
) {
    let n = 72;
    let turn = |t: f32| phase + t * len / wave * std::f32::consts::TAU;
    let off = move |t: f32| reach * (1.0 - t).powf(0.75) * turn(t).sin();
    let path: Vec<V2> = (0..=n).map(|i| i as f32 / n as f32).map(|t| at(t * len, off(t))).collect();
    let lift = move |t: f32| 1.2 + 3.0 * turn(t).cos() * (1.0 - t * 0.5);
    let girth = |t: f32| mix(2.3, 0.6, t) * (1.0 - step(0.90, 1.0, t));
    out.push(Stroke::new(Section::Round, Iron).along(&path, girth, lift));
    // Thorns stand on the outside of each bend, alternating long and short.
    let mut t = 0.05;
    let mut k = 0;
    while t < 0.93 {
        let (p, q) = (at(t * len, off(t)), at((t + 0.01) * len, off(t + 0.01)));
        let ahead = (q - p).unit();
        let bend = turn(t).sin();
        let side = if bend.abs() < 0.25 { if k % 2 == 0 { 1.0 } else { -1.0 } } else { bend.signum() };
        // `at` may mirror the plane, so take the outside from it, not from a turn of the path.
        let outward = (at(t * len, off(t) + side) - p).unit();
        let long = if k % 3 == 0 { 7.6 } else { 4.6 } * mix(1.0, 0.55, t) * dice.between(0.8, 1.2);
        out.push(thorn(
            p,
            (outward + ahead * dice.between(0.1, 0.5)).unit(),
            long + girth(t),
            1.5 * mix(1.0, 0.6, t),
            dice.between(-0.25, 0.25),
            lift(t),
            Iron,
        ));
        t += dice.between(0.055, 0.095) * 110.0 / len;
        k += 1;
    }
}

/// Silver wire wound over a joint.
fn binding(out: &mut Vec<Stroke>, c: V2, along: V2, half: f32, turns: i32) {
    let a = along.unit();
    for i in 0..turns {
        let k = (i as f32 - (turns - 1) as f32 * 0.5) * 1.9;
        let slant = a * 0.8;
        let m = c + a * k;
        let path = [
            m - a.perp() * half - slant,
            m - a.perp() * (half * 0.5) - slant * 0.4,
            m,
            m + a.perp() * (half * 0.5) + slant * 0.4,
            m + a.perp() * half + slant,
        ];
        out.push(Stroke::new(Section::Round, Silver).along(
            &through(&path, 5),
            |_| 1.0,
            move |t| {
                let q = (t - 0.5) * 2.0;
                4.6 * (1.0 - q * q).max(0.0).sqrt() - 0.4
            },
        ));
    }
}

/// One corner: the crown's own arch and ribs, folded round an angle. `(u, v)` runs along the
/// horizontal and the vertical rail from their crossing; negative is outside the window.
fn corner(out: &mut Vec<Stroke>, at: &dyn Fn(f32, f32) -> V2, spread: V2, dice: &mut Dice) {
    // No two corners came off the anvil alike.
    let (bow, tilt) = (dice.between(0.80, 1.16), dice.between(-2.5, 2.5));
    let lost = (dice.roll() * 9.0) as usize;
    for flip in [false, true] {
        let at = |a: f32, b: f32| if flip { at(b, a) } else { at(a, b) };
        let p = |pts: &[(f32, f32)]| -> Vec<V2> { through(&pts.iter().map(|&(u, v)| at(u, v)).collect::<Vec<_>>(), 9) };
        // The arch leaves the rail, climbs towards the corner and joins its twin in a spike.
        let len = if flip { spread.y } else { spread.x };
        let k = if flip { 2.0 - bow } else { bow };
        let arch = p(&[
            (len, 0.0),
            (len * 0.74, -2.6 * k),
            (len * 0.52, -8.0 * k),
            (len * 0.32, -14.0 * k),
            (22.0 + tilt, -18.0 * k),
            (2.0, -17.0),
            (-11.0, -18.5),
            (-26.0 + tilt, -30.0 + if flip { tilt } else { -tilt }),
        ]);
        let bias = if flip { 0.5 } else { 0.0 };
        out.push(Stroke::new(Section::Bar, Iron).lift(0.95).weld(0.8).along(
            &arch,
            |t| (0.45 + 2.6 * step(0.0, 0.5, t)) * (1.0 - step(0.80, 1.0, t)).powf(0.7) + 0.08,
            move |t| 0.9 + 0.8 * t + bias,
        ));
        // Ribs between arch and rail, each a claw turned to the corner.
        for (i, k) in [0.66, 0.50, 0.36, 0.235].iter().enumerate() {
            let u = len * (k + dice.between(-0.025, 0.025));
            let top = -[4.4, 8.4, 13.2, 17.0][i];
            let hook = dice.between(-4.0, 5.0);
            let g = [1.3, 1.8, 2.2, 2.4][i];
            let c = Arc4(
                at(u, top),
                at(u + 12.0 + 2.0 * i as f32, top * 0.45),
                at(u + 5.0, 1.5),
                at(u - 15.0 - 1.5 * i as f32 + hook, 1.0),
            );
            out.push(Stroke::new(Section::Blade, Iron).lift(1.0).weld(0.8).along(
                &c.path(24),
                move |t| g * (0.7 + 0.4 * (t * 2.6).min(1.0)) * (1.0 - t.powf(2.4)) + 0.1,
                |t| 1.6 + 3.2 * t,
            ));
        }
        // Barbs on the arch's back.
        let n = arch.len() - 1;
        for (j, f) in [0.24, 0.36, 0.47, 0.58, 0.69, 0.79].iter().enumerate() {
            let i = ((*f + dice.between(-0.035, 0.035)) * n as f32) as usize;
            let d = (arch[i + 1] - arch[i - 1]).unit();
            let away = at(0.0, -1.0) - at(0.0, 0.0);
            let m = if d.perp().dot(away) > 0.0 { d.perp() } else { -d.perp() };
            let long = [4.5, 6.0, 7.5, 9.5, 11.0, 9.0][j] * dice.between(0.72, 1.22);
            // One has snapped off.
            let long = if j + if flip { 6 } else { 0 } == lost { 3.2 } else { long };
            out.push(thorn(arch[i], m + d * dice.between(0.05, 0.75), long, 1.6 + long * 0.06, 0.0, 1.5, Iron));
        }
        // The rail itself laps its neighbour and turns up inside the arch.
        let lap = p(&[(46.0, 0.0), (16.0, 0.0), (0.0, 0.0), (-7.5, -0.6), (-12.5, 3.5), (-13.0, 11.0)]);
        out.push(Stroke::new(Section::Bar, Iron).lift(0.9).along(
            &lap,
            |t| 5.0 * (1.0 - step(0.45, 1.0, t)).powf(0.8) + 0.12,
            move |t| 0.6 + bias * 4.0 * (1.0 - (t - 0.5).abs()),
        ));
        // Silver foils in the angle, meeting in a cusp that points at the content.
        let foil = p(&[(60.0, 4.5), (40.0, 6.5), (26.0, 11.5), (17.0, 17.0)]);
        out.push(Stroke::new(Section::Round, Silver).along(&foil, |t| 0.40 + 0.75 * t, |_| 0.7));
        let drop = Arc4(at(33.0, 8.6), at(31.0, 12.0), at(26.0, 15.5), at(27.5, 20.5));
        out.push(leaf(drop, 1.1, 0.4, 0.7, Silver));
        briar(out, &|s, o| at(10.0 + s, o), len * 1.12, 62.0, 8.8, dice.between(0.0, 6.2), dice);
        binding(out, at(17.0, 0.0), at(1.0, 0.0) - at(0.0, 0.0), 6.0, 4);
    }
    out.push(leaf(Arc4(at(11.0, 11.0), at(17.0, 17.0), at(23.0, 22.0), at(33.0, 33.0)), 2.5, 0.32, 0.9, Silver));
    // A nail through the lap: garnet in a silver seat.
    for i in 0..14 {
        let a = i as f32 / 14.0 * std::f32::consts::TAU;
        let (c, s) = (a.cos() * 6.1, a.sin() * 6.1);
        out.push(boss(at(c, s), 1.15, 5.2, 1.0, Silver));
    }
    out.push(boss(at(0.0, 0.0), 5.4, 5.6, 0.72, Metal::Garnet));
}

/// Half of the crown: a costal arch, with ribs that close over the stone. `at(u, v)`: `u` out
/// from the middle, `v` up from the top rail.
fn crown(out: &mut Vec<Stroke>, at: &dyn Fn(f32, f32) -> V2, dice: &mut Dice) {
    let p = |pts: &[(f32, f32)]| -> Vec<V2> { through(&pts.iter().map(|&(u, v)| at(u, v)).collect::<Vec<_>>(), 10) };
    // The arch springs from the rail far out and rises to the spire.
    let arch = p(&[
        (182.0, 0.0),
        (140.0, 3.0),
        (104.0, 9.5),
        (74.0, 22.0),
        (52.0, 39.0),
        (31.0, 53.5),
        (12.0, 59.0),
        (0.0, 64.0),
    ]);
    out.push(Stroke::new(Section::Bar, Iron).lift(0.95).along(
        &arch,
        |t| 0.5 + 2.7 * step(0.0, 0.45, t) * (1.0 - 0.35 * step(0.75, 1.0, t)),
        |t| 0.8 + 1.2 * t,
    ));
    // Ribs: rooted on the arch, sweeping out and down, tips turned in on the heart.
    type Rib = [(f32, f32); 4];
    let ribs: [(Rib, f32); 4] = [
        ([(27.0, 55.0), (46.0, 52.0), (34.0, 33.0), (13.5, 39.0)], 2.7),
        ([(44.0, 45.0), (58.0, 36.0), (41.0, 15.0), (13.0, 26.0)], 2.7),
        ([(61.0, 32.0), (66.0, 20.0), (43.0, 2.5), (9.0, 12.5)], 2.5),
        ([(82.0, 18.5), (80.0, 11.0), (64.0, 3.0), (39.0, 6.5)], 1.9),
    ];
    for (i, (r, girth)) in ribs.iter().enumerate() {
        let c = Arc4(at(r[0].0, r[0].1), at(r[1].0, r[1].1), at(r[2].0, r[2].1), at(r[3].0, r[3].1));
        let g = *girth;
        out.push(Stroke::new(Section::Blade, Iron).lift(1.05).weld(1.0).along(
            &c.path(30),
            move |t| g * (0.75 + 0.45 * (t * 2.6).min(1.0)) * (1.0 - t.powf(2.6)) + 0.10,
            // They pass in front of the stone.
            move |t| 1.5 + 5.5 * step(0.15, 0.85, t),
        ));
        if i < 3 {
            let (b, d) = (c.at(0.30), c.heading(0.30));
            let outward = at(100.0, 60.0) - at(40.0, 30.0);
            let n = if d.perp().dot(outward) > 0.0 { d.perp() } else { -d.perp() };
            out.push(thorn(b, n + d * 0.3, 6.5 - i as f32, 1.5, 0.2, 2.2, Iron));
        }
    }
    // Barbs along the outside of the arch, shorter as it comes down.
    let total = arch.len() - 1;
    for (k, f) in [0.97, 0.86, 0.75, 0.64, 0.54, 0.44, 0.34].iter().enumerate() {
        let i = (*f * total as f32) as usize;
        let d = (arch[(i + 1).min(total)] - arch[i.saturating_sub(1)]).unit();
        let up = at(0.0, 1.0) - at(0.0, 0.0);
        let n = if d.perp().dot(up) > 0.0 { d.perp() } else { -d.perp() };
        let len = [15.0, 11.0, 12.5, 9.0, 8.5, 6.5, 5.0][k];
        out.push(thorn(arch[i], n - d * dice.between(0.35, 0.6), len, 2.0 * (len / 15.0).powf(0.35), 0.0, 1.8, Iron));
    }
}

/// Iron gone to flesh: strands that leave a joint together, part, and lie down along the bar.
fn sinew(out: &mut Vec<Stroke>, path: &[V2], strands: usize, dice: &mut Dice) {
    let n = path.len() - 1;
    for k in 0..strands {
        let lane = (k as f32 + 0.5) / strands as f32 * 2.0 - 1.0;
        let (sway, turns, end) = (dice.between(0.6, 1.8), dice.between(5.0, 9.0), dice.between(0.62, 1.0));
        let last = ((n as f32 * end) as usize).max(4);
        let strand: Vec<V2> = (0..=last)
            .map(|i| {
                let t = i as f32 / n as f32;
                let d = (path[(i + 1).min(n)] - path[i.saturating_sub(1)]).unit();
                // Bunched at the root, widest a third of the way, gathered again at the end.
                let fan = 1.2 + 3.4 * step(0.0, 0.40, t) * (1.0 - step(0.45, 1.0, t) * 0.75);
                path[i] + d.perp() * (lane * fan + sway * (t * turns + k as f32 * 1.9).sin())
            })
            .collect();
        let girth = dice.between(0.7, 1.5);
        let high = dice.between(3.0, 5.5);
        out.push(Stroke::new(Section::Round, Metal::Flesh).weld(0.9).along(
            &strand,
            move |t| girth * step(-0.02, 0.16, t) * (1.25 - 0.95 * t) * (1.0 - step(0.80, 1.0, t)) + 0.10,
            move |t| high * (1.0 - 0.45 * t) + (t * 11.0 + lane * 5.0).sin() * 0.8,
        ));
    }
}

/// Everything, back to front.
pub fn frame(plan: &Plan) -> Vec<Stroke> {
    let p = *plan;
    let mut dice = Dice::new(1897);
    let mut out = Vec::new();
    let (l, t, r, b, cx) = (p.left, p.top, p.right, p.bottom, p.cx());
    // Rails, with a silver line let in along the inside.
    out.push(rail(v2(l, t), v2(cx, t), 5.0, 2.5));
    out.push(rail(v2(r, t), v2(cx, t), 5.0, 2.5));
    out.push(rail(v2(l, b), v2(r, b), 5.0, 2.5));
    out.push(rail(v2(l, t), v2(l, b), 5.0, 2.5));
    out.push(rail(v2(r, t), v2(r, b), 5.0, 2.5));
    let i = 6.2;
    for (a, c) in [
        (v2(l + 40.0, t + i), v2(r - 40.0, t + i)),
        (v2(l + 40.0, b - i), v2(r - 40.0, b - i)),
        (v2(l + i, t + 40.0), v2(l + i, b - 40.0)),
        (v2(r - i, t + 40.0), v2(r - i, b - 40.0)),
    ] {
        out.push(Stroke::new(Section::Round, Silver).along(
            &line(a, c, 60),
            |t| 0.62 * (t.min(1.0 - t) * 14.0).min(1.0),
            |_| 0.2,
        ));
    }
    // A few thorns on the bare lengths, never evenly.
    let mut bare = |out: &mut Vec<Stroke>, a: V2, c: V2, n: V2| {
        let len = (c - a).len();
        let mut s = dice.between(6.0, 30.0);
        while s < len - 6.0 {
            let long = dice.between(3.5, 10.5);
            out.push(thorn(
                a + (c - a) * (s / len),
                n + (c - a).unit() * dice.between(-0.8, 0.8),
                long + 2.0,
                2.1,
                dice.between(-0.3, 0.3),
                0.8,
                Iron,
            ));
            // In twos and threes with long bare stretches, as they grow.
            s += if dice.roll() < 0.45 { dice.between(6.0, 13.0) } else { dice.between(34.0, 96.0) };
        }
    };
    let (sx, sy) = (((r - l) * 0.21).min(150.0), ((b - t) * 0.30).min(136.0));
    bare(&mut out, v2(l, t + sy + 14.0), v2(l, b - sy - 14.0), v2(-1.0, 0.0));
    bare(&mut out, v2(r, t + sy + 14.0), v2(r, b - sy - 14.0), v2(1.0, 0.0));
    bare(&mut out, v2(l + sx + 14.0, b), v2(cx - 46.0, b), v2(0.0, 1.0));
    bare(&mut out, v2(cx + 46.0, b), v2(r - sx - 14.0, b), v2(0.0, 1.0));
    for (x, y, kx, ky, seed) in [(l, t, 1.0, 1.0, 3), (r, t, -1.0, 1.0, 4), (l, b, 1.0, -1.0, 5), (r, b, -1.0, -1.0, 6)]
    {
        corner(&mut out, &move |u, v| v2(x + kx * u, y + ky * v), v2(sx, sy), &mut Dice::new(seed));
    }
    // Half-way down each side, a small answering blade.
    let mid = (t + b) * 0.5;
    for (x, k) in [(l, -1.0), (r, 1.0)] {
        out.push(leaf(
            Arc4(v2(x, mid - 30.0), v2(x + k * 9.0, mid - 14.0), v2(x + k * 9.0, mid - 4.0), v2(x + k * 23.0, mid)),
            2.8,
            0.45,
            1.2,
            Iron,
        ));
        out.push(leaf(
            Arc4(v2(x, mid + 30.0), v2(x + k * 9.0, mid + 14.0), v2(x + k * 9.0, mid + 4.0), v2(x + k * 23.0, mid)),
            2.8,
            0.45,
            1.2,
            Iron,
        ));
        binding(&mut out, v2(x, mid), v2(0.0, 1.0), 4.6, 4);
    }
    // Two joints have gone to flesh: the lower left corner, and where the arch springs on the right.
    let mut raw = Dice::new(1431);
    let low = through(
        &[
            v2(l - 9.0, b + 16.0),
            v2(l + 6.0, b + 6.0),
            v2(l + 34.0, b + 1.0),
            v2(l + 74.0, b + 2.5),
            v2(l + sx * 0.95, b),
        ],
        14,
    );
    sinew(&mut out, &low, 7, &mut raw);
    let rise = through(&[v2(l - 9.0, b + 16.0), v2(l - 4.0, b - 4.0), v2(l, b - 30.0), v2(l - 2.0, b - 66.0)], 14);
    sinew(&mut out, &rise, 5, &mut raw);
    if r - cx > 230.0 {
        let spring = through(
            &[
                v2(cx + 78.0, t - 33.0),
                v2(cx + 116.0, t - 12.5),
                v2(cx + 150.0, t - 4.5),
                v2(cx + 196.0, t - 0.5),
                v2(cx + 268.0, t + 0.5),
            ],
            14,
        );
        sinew(&mut out, &spring, 6, &mut raw);
    }
    // The foot: three blades and a binding.
    for (dx, dy, g) in [(-15.0, 17.0, 2.6), (15.0, 17.0, 2.6), (0.0, 28.0, 3.6)] {
        out.push(leaf(
            Arc4(
                v2(cx + dx * 0.2, b - 4.0),
                v2(cx + dx * 0.9, b + dy * 0.2),
                v2(cx + dx * 1.2, b + dy * 0.6),
                v2(cx + dx * 0.9, b + dy),
            ),
            g,
            0.35,
            1.0,
            Iron,
        ));
    }
    for k in [-1.0, 1.0] {
        out.push(leaf(
            Arc4(
                v2(cx + k * 4.0, b),
                v2(cx + k * 20.0, b - 1.0),
                v2(cx + k * 34.0, b + 9.0),
                v2(cx + k * 50.0, b + 7.0),
            ),
            2.6,
            0.3,
            1.2,
            Iron,
        ));
    }
    binding(&mut out, v2(cx, b), v2(1.0, 0.0), 5.0, 4);
    // The crown, with a spike under the stone.
    // Two silver links from the arch: the heart hangs.
    for (y, r) in [(9.5, 2.3), (13.0, 2.0)] {
        let ring: Vec<V2> = (0..=16)
            .map(|i| i as f32 / 16.0 * std::f32::consts::TAU)
            .map(|a| v2(cx + a.cos() * r, y + a.sin() * r * 1.25))
            .collect();
        out.push(Stroke::new(Section::Round, Silver).along(
            &ring,
            |_| 0.85,
            move |f| 1.6 + if (f * 2.0) as i32 % 2 == 0 { 1.2 } else { -0.4 },
        ));
    }
    for k in [-1.0, 1.0] {
        crown(&mut out, &move |u, v| v2(cx + k * u * 1.16, t - v * 1.16), &mut Dice::new(8));
    }
    out.push(leaf(Arc4(v2(cx, t - 10.0), v2(cx, t), v2(cx, t + 6.0), v2(cx, t + 17.0)), 3.4, 0.35, 3.4, Silver));
    binding(&mut out, v2(cx - 15.0, t), v2(1.0, 0.0), 4.4, 2);
    binding(&mut out, v2(cx + 15.0, t), v2(1.0, 0.0), 4.4, 2);
    out
}
