//! The mark: a garnet cut as a heart, in an iron seat, with two canes grown round it.

use super::jewel::Jewel;
use super::light::film;
use super::math::{Dice, V2, mix, sat, v2};
use super::relief::{Bench, Cut, Lamp, Plate, forge, spread};
use super::stroke::{Arc4, Metal, Section, Stroke, boss, leaf, thorn};
use Metal::{Gold, Iron};

/// Points across the drawing.
pub const SIDE: f32 = 300.0;

/// The logo's sheet.
pub fn sheet() -> Sheet {
    Sheet::new(v2(150.0, 146.0), 104.0)
}

/// Right half of the heart from the cleft to the point, then the left half back up. Units.
pub fn outline() -> Vec<V2> {
    let a = Arc4(v2(0.0, -0.50), v2(0.10, -0.92), v2(0.98, -1.00), v2(0.97, -0.24));
    let b = Arc4(v2(0.97, -0.24), v2(0.96, 0.26), v2(0.42, 0.50), v2(0.0, 1.0));
    let mut half = a.path(60);
    half.extend(b.path(60).into_iter().skip(1));
    let mut all = half.clone();
    all.extend(half.iter().rev().skip(1).take(half.len() - 2).map(|p| v2(-p.x, p.y)));
    all
}

/// The drawing: a square of [`SIDE`] points, with the heart's middle and size.
pub struct Sheet {
    pub mid: V2,
    pub k: f32,
    half: Vec<V2>,
}

impl Sheet {
    pub fn new(mid: V2, k: f32) -> Sheet {
        let all = outline();
        Sheet { mid, k, half: all[..121].to_vec() }
    }
    /// `t` 0 at the cleft, 1 at the point; `out` points away from the edge; `side` is 1 or -1.
    pub fn rim(&self, t: f32, out: f32, side: f32) -> V2 {
        let f = sat(t) * (self.half.len() - 1) as f32;
        let i = (f as usize).min(self.half.len() - 2);
        let p = self.half[i] + (self.half[i + 1] - self.half[i]) * (f - i as f32);
        let (a, b) = (self.half[i.saturating_sub(2)], self.half[(i + 3).min(self.half.len() - 1)]);
        let d = (b - a).unit();
        let n = v2(d.y, -d.x);
        let q = p * self.k + n * out;
        // The two halves meet on the middle line and never cross it.
        self.mid + v2(q.x.max(0.0) * side, q.y)
    }
    pub fn away(&self, t: f32, side: f32) -> V2 {
        (self.rim(t, 5.0, side) - self.rim(t, 0.0, side)).unit()
    }
    pub fn along(&self, t: f32, side: f32) -> V2 {
        (self.rim((t + 0.01).min(1.0), 0.0, side) - self.rim((t - 0.01).max(0.0), 0.0, side)).unit()
    }
    pub fn run(&self, from: f32, to: f32, out: impl Fn(f32) -> f32, side: f32) -> Vec<V2> {
        (0..=220).map(|i| i as f32 / 220.0).map(|q| self.rim(mix(from, to, q), out(q), side)).collect()
    }
}

pub const SIDES: [f32; 2] = [1.0, -1.0];

/// The seat of the stone: an iron lip, and a line of gold grains along it.
pub fn seat(s: &Sheet, out: &mut Vec<Stroke>, wide: f32, grains: usize) {
    for side in SIDES {
        out.push(Stroke::new(Section::Bar, Iron).lift(0.95).along(
            &s.run(0.0, 1.0, |_| 1.5, side),
            move |_| wide,
            |_| 2.0,
        ));
        for i in 0..grains {
            let t = (i as f32 + 0.5) / grains as f32;
            out.push(boss(s.rim(t, -wide * 0.72, side), 1.75, 5.2, 0.9, Gold));
        }
    }
}

/// The setting of the logo without its canes.
pub fn setting(s: &Sheet) -> Vec<Stroke> {
    let mut out = Vec::new();
    seat(s, &mut out, 6.0, 40);
    spike(s, &mut out);
    out
}

/// Two canes grown round the seat, all thorns.
pub fn canes(s: &Sheet) -> Vec<Stroke> {
    let mut out = Vec::new();
    let mut dice = Dice::new(77);
    for side in SIDES {
        for (phase, girth) in [(0.4f32, 6.2f32), (3.5, 5.0)] {
            let turn = move |q: f32| phase + side * 0.5 + q * 15.0;
            let off = move |q: f32| 8.5 + 7.0 * turn(q).sin();
            let path = s.run(0.03, 0.985, off, side);
            out.push(Stroke::new(Section::Round, Iron).lift(1.0).along(
                &path,
                move |q| girth * (0.55 + 0.45 * (q * std::f32::consts::PI).sin()),
                move |q| 5.0 + 4.0 * turn(q).cos(),
            ));
            let mut q = 0.05;
            while q < 0.96 {
                let i = (q * 220.0) as usize;
                let (away, along) = (s.away(mix(0.03, 0.985, q), side), s.along(mix(0.03, 0.985, q), side));
                let outer = turn(q).sin() > -0.3;
                let dir = if outer { away } else { -away } + along * dice.between(-0.9, 0.9);
                let long = if outer { dice.between(16.0, 34.0) } else { dice.between(9.0, 13.0) };
                out.push(thorn(
                    path[i],
                    dir,
                    long + girth,
                    4.4,
                    dice.between(-0.3, 0.3),
                    6.0 + 3.0 * turn(q).cos(),
                    Iron,
                ));
                // Bare stretches and crowded ones, as they grow.
                q += if dice.roll() < 0.35 { dice.between(0.03, 0.05) } else { dice.between(0.085, 0.16) };
            }
        }
        // Horns at the cleft, curling into it.
        out.push(leaf(
            Arc4(
                s.rim(0.10, 10.0, side),
                s.rim(0.03, 26.0, side),
                s.rim(0.0, 34.0, side),
                s.rim(0.0, 6.0, side) + v2(side * 3.0, 0.0),
            ),
            6.5,
            0.3,
            9.0,
            Iron,
        ));
    }
    out
}

/// The spike at the foot, and the gold nail in it.
pub fn spike(s: &Sheet, out: &mut Vec<Stroke>) {
    let foot = s.rim(1.0, 0.0, 1.0);
    out.push(leaf(
        Arc4(foot + v2(0.0, -20.0), foot + v2(0.0, -4.0), foot + v2(0.0, 12.0), foot + v2(0.0, 32.0)),
        9.0,
        0.4,
        9.0,
        Iron,
    ));
    out.push(boss(foot + v2(0.0, -4.0), 4.6, 16.0, 0.8, Gold));
}

/// Forges strokes of a drawing `size` pixels across. Always black iron, whatever is worn.
pub fn metal(s: &Sheet, strokes: &[Stroke], size: usize) -> Plate {
    let bench = Bench {
        skin: crate::Skin::Garnet,
        cut: Cut { x: 0, y: 0, w: size, h: size },
        scale: size as f32 / SIDE,
        lamp: Lamp { at: s.mid, z: 34.0, reach: 95.0 },
        shadow: 0.0,
        threads: 4,
    };
    forge(&bench, strokes)
}

/// Metal over the stone, if there is one, over more metal: straight-alpha sRGB.
pub fn assemble(sheet: &Sheet, back: Option<&Plate>, stone: bool, front: &Plate) -> Vec<u8> {
    let size = front.w as usize;
    let jewel = Jewel::cut(outline(), 23);
    let lin = |b: u8| (f32::from(b) / 255.0).powf(2.2);
    // Iron up and to the left keeps the window off the stone.
    let shade = |x: usize, y: usize| {
        let sum: f32 = (1..=6)
            .map(|k| k * size / 150)
            .map(|o| f32::from(front.rgba[(y.saturating_sub(o) * size + x.saturating_sub(o / 2)) * 4 + 3]) / 255.0)
            .sum();
        1.0 - 0.60 * sum / 6.0
    };
    let k = SIDE / size as f32;
    let pixel = |x: usize, y: usize| {
        let (mut gem, mut cover) = ([0.0f32; 3], 0.0f32);
        for s in 0..if stone { 9 } else { 0 } {
            let p = v2((x as f32 + (s % 3) as f32 / 3.0 + 0.17) * k, (y as f32 + (s / 3) as f32 / 3.0 + 0.17) * k);
            let p = (p - sheet.mid) * (1.0 / sheet.k);
            if jewel.depth(p) > 0.0 {
                let (own, ember) = jewel.shade(p);
                let c = film(own * 1.05 + ember * 1.15);
                gem = [gem[0] + c.x, gem[1] + c.y, gem[2] + c.z];
                cover += 1.0;
            }
        }
        let dim = shade(x, y) / f32::max(cover, 1.0);
        let metal = |p: &Plate| {
            let i = y * size + x;
            let answer = lin(p.answer[i]) * 0.9;
            let c = |n: usize, l: f32| lin(p.rgba[i * 4 + n]) * 1.75 + answer * l;
            ([c(0, 1.0), c(1, 0.035), c(2, 0.05)], f32::from(p.rgba[i * 4 + 3]) / 255.0)
        };
        let (mut c, mut a) = ([0.0f32; 3], 0.0f32);
        let layers = [back.map(metal), Some((gem.map(|v| v * dim), cover / 9.0)), Some(metal(front))];
        for (layer, over) in layers.into_iter().flatten() {
            for n in 0..3 {
                c[n] = layer[n] * over + c[n] * (1.0 - over);
            }
            a = over + a * (1.0 - over);
        }
        let px = c.map(|v| (sat(v / a.max(1e-4)).powf(1.0 / 2.2) * 255.0 + 0.5) as u8);
        [px[0], px[1], px[2], (a * 255.0 + 0.5) as u8]
    };
    spread(size, 4, |y| (0..size).flat_map(|x| pixel(x, y)).collect::<Vec<u8>>()).concat()
}
