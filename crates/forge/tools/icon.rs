//! Draws the app icon: a cut garnet heart in a forged setting.
//!
//! `cargo run -p bloodshed-forge --example icon -- thorns|ribs|nail <out.pam> <pixels>`

use bloodshed_forge::smithy::jewel::Jewel;
use bloodshed_forge::smithy::light::film;
use bloodshed_forge::smithy::math::{Dice, V2, mix, sat, step, v2};
use bloodshed_forge::smithy::relief::{Bench, Cut, Lamp, Plate, forge};
use bloodshed_forge::smithy::stroke::{Arc4, Metal, Section, Stroke, boss, leaf, thorn, through};
use std::io::Write;

use Metal::{Gold, Iron};

/// Right half of the heart from the cleft to the point, then the left half back up. Units.
fn outline() -> Vec<V2> {
    let a = Arc4(v2(0.0, -0.50), v2(0.10, -0.92), v2(0.98, -1.00), v2(0.97, -0.24));
    let b = Arc4(v2(0.97, -0.24), v2(0.96, 0.26), v2(0.42, 0.50), v2(0.0, 1.0));
    let mut half = a.path(60);
    half.extend(b.path(60).into_iter().skip(1));
    let mut all = half.clone();
    all.extend(half.iter().rev().skip(1).take(half.len() - 2).map(|p| v2(-p.x, p.y)));
    all
}

/// The drawing: a 300 point square, with the heart's middle and size.
struct Sheet {
    mid: V2,
    k: f32,
    half: Vec<V2>,
}

impl Sheet {
    fn new(mid: V2, k: f32) -> Sheet {
        let all = outline();
        Sheet { mid, k, half: all[..121].to_vec() }
    }
    /// `t` 0 at the cleft, 1 at the point; `out` points away from the edge; `side` is 1 or -1.
    fn rim(&self, t: f32, out: f32, side: f32) -> V2 {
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
    fn away(&self, t: f32, side: f32) -> V2 {
        (self.rim(t, 5.0, side) - self.rim(t, 0.0, side)).unit()
    }
    fn along(&self, t: f32, side: f32) -> V2 {
        (self.rim((t + 0.01).min(1.0), 0.0, side) - self.rim((t - 0.01).max(0.0), 0.0, side)).unit()
    }
    fn run(&self, from: f32, to: f32, out: impl Fn(f32) -> f32, side: f32) -> Vec<V2> {
        (0..=220).map(|i| i as f32 / 220.0).map(|q| self.rim(mix(from, to, q), out(q), side)).collect()
    }
}

const SIDES: [f32; 2] = [1.0, -1.0];

/// The seat of the stone: an iron lip, and a line of gold grains along it.
fn seat(s: &Sheet, out: &mut Vec<Stroke>, wide: f32, grains: usize) {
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

/// Two canes grown round the seat, all thorns.
fn thorns(s: &Sheet) -> Vec<Stroke> {
    let mut out = Vec::new();
    let mut dice = Dice::new(77);
    seat(s, &mut out, 6.0, 40);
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
    spike(s, &mut out);
    out
}

fn spike(s: &Sheet, out: &mut Vec<Stroke>) {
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

/// Two great horns that make the outline, and ribs that close over the stone from them.
fn ribs(s: &Sheet) -> Vec<Stroke> {
    let mut out = Vec::new();
    seat(s, &mut out, 4.6, 0);
    for side in SIDES {
        let girth = |q: f32| 1.0 + 12.0 * step(0.0, 0.35, q) * (1.0 - step(0.45, 1.0, q)).powf(0.8);
        out.push(Stroke::new(Section::Blade, Iron).lift(1.0).weld(2.0).along(
            &s.run(0.02, 1.0, |q| 9.0 + 5.0 * (q * 3.1).sin(), side),
            girth,
            |q| 5.0 + 4.0 * q,
        ));
        // A second, slimmer horn rides on the shoulder and leaves it as a barb.
        let up = s.run(0.62, 0.16, |q| 12.0 + 26.0 * q * q, side);
        out.push(Stroke::new(Section::Blade, Iron).lift(1.0).weld(2.0).along(
            &up,
            |q| 0.4 + 7.0 * (1.0 - q).powf(0.8) * step(0.0, 0.25, q),
            |q| 4.0 + 4.0 * q,
        ));
        // Ribs.
        for (t, reach, g) in [(0.22, 62.0, 7.2), (0.43, 68.0, 7.4), (0.63, 50.0, 6.4), (0.80, 32.0, 5.0)] {
            let (root, away, along) = (s.rim(t, 10.0, side), s.away(t, side), s.along(t, side));
            let c = Arc4(
                root - along * 8.0,
                root - away * (reach * 0.15) - along * 20.0,
                root - away * (reach * 0.72) - along * 12.0,
                root - away * reach + along * 12.0,
            );
            out.push(Stroke::new(Section::Blade, Iron).lift(1.05).weld(1.5).along(
                &c.path(160),
                move |q| g * (0.6 + 0.4 * (q * 3.0).min(1.0)) * (1.0 - q.powf(2.2)) + 0.3,
                |q| 6.0 + 9.0 * step(0.0, 0.6, q),
            ));
            out.push(boss(root - along * 5.0, 3.1, 17.0, 0.9, Gold));
        }
        for (t, long, lean) in
            [(0.17, 40.0, -0.5), (0.33, 44.0, -0.2), (0.49, 40.0, 0.25), (0.64, 34.0, 0.5), (0.78, 27.0, 0.7)]
        {
            out.push(thorn(
                s.rim(t, 9.0, side),
                s.away(t, side) + s.along(t, side) * lean,
                long,
                8.0,
                -0.25 * side,
                5.0,
                Iron,
            ));
        }
    }
    spike(s, &mut out);
    out
}

/// A plain worn setting, and one long thorn driven through.
fn nail(s: &Sheet) -> (Vec<Stroke>, Vec<Stroke>) {
    let mut front = Vec::new();
    seat(s, &mut front, 8.5, 34);
    let cane = |p: &[V2], a: f32, b: f32, z: f32| {
        Stroke::new(Section::Blade, Iron).lift(1.0).along(
            &through(p, 70),
            move |q| mix(a, b, q.powf(1.3)) * step(-0.02, 0.34, q),
            move |_| z,
        )
    };
    let m = s.mid;
    front.push(cane(
        &[m + v2(140.0, -140.0), m + v2(108.0, -100.0), m + v2(62.0, -56.0), m + v2(24.0, -12.0)],
        13.0,
        9.0,
        12.0,
    ));
    front.push(thorn(m + v2(112.0, -104.0), v2(-0.5, -1.0), 34.0, 8.0, 0.25, 12.0, Iron));
    front.push(thorn(m + v2(90.0, -84.0), v2(1.0, 0.35), 36.0, 8.0, -0.25, 12.0, Iron));
    for i in 0..3 {
        let c = m + v2(74.0 - i as f32 * 4.6, -68.0 + i as f32 * 5.0);
        let path: Vec<V2> = (0..=40).map(|k| k as f32 / 20.0 - 1.0).map(|q| c + v2(0.74, 0.67) * (q * 13.0)).collect();
        front.push(Stroke::new(Section::Round, Gold).along(
            &path,
            |_| 2.6,
            |q| 12.0 + 13.0 * (1.0 - (2.0 * q - 1.0).powi(2)).max(0.0).sqrt(),
        ));
    }
    let back = vec![cane(
        &[m + v2(-30.0, 40.0), m + v2(-68.0, 82.0), m + v2(-104.0, 112.0), m + v2(-138.0, 134.0)],
        12.0,
        0.3,
        2.0,
    )];
    (back, front)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [kind, out, size] = &args[..] else { panic!("icon thorns|ribs|nail <out.pam> <pixels>") };
    let size: usize = size.parse().expect("pixels");
    let (sheet, back, front) = match kind.as_str() {
        "thorns" => {
            let s = Sheet::new(v2(150.0, 146.0), 104.0);
            (Sheet::new(s.mid, s.k), Vec::new(), thorns(&s))
        }
        "ribs" => {
            let s = Sheet::new(v2(150.0, 146.0), 106.0);
            (Sheet::new(s.mid, s.k), Vec::new(), ribs(&s))
        }
        _ => {
            let s = Sheet::new(v2(150.0, 150.0), 112.0);
            let (b, f) = nail(&s);
            (s, b, f)
        }
    };
    let bench = Bench {
        cut: Cut { x: 0, y: 0, w: size, h: size },
        scale: size as f32 / 300.0,
        lamp: Lamp { at: sheet.mid, z: 34.0, reach: 95.0 },
        shadow: 0.0,
        threads: 4,
    };
    let (back, front) = (forge(&bench, &back), forge(&bench, &front));
    let jewel = Jewel::cut(outline(), 23);
    let lin = |b: u8| (f32::from(b) / 255.0).powf(2.2);
    let mut f = std::io::BufWriter::new(std::fs::File::create(out).expect("write the icon"));
    write!(f, "P7\nWIDTH {size}\nHEIGHT {size}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").unwrap();
    // Iron up and to the left keeps the window off the stone.
    let shade = |x: usize, y: usize| {
        let sum: f32 = (1..=6)
            .map(|k| k * size / 150)
            .map(|o| f32::from(front.rgba[(y.saturating_sub(o) * size + x.saturating_sub(o / 2)) * 4 + 3]) / 255.0)
            .sum();
        1.0 - 0.60 * sum / 6.0
    };
    let k = 300.0 / size as f32;
    for i in 0..size * size {
        let (x, y) = (i % size, i / size);
        let (mut gem, mut cover) = ([0.0f32; 3], 0.0f32);
        for s in 0..9 {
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
            let answer = lin(p.answer[i]) * 0.9;
            let c = |n: usize, l: f32| lin(p.rgba[i * 4 + n]) * 1.75 + answer * l;
            ([c(0, 1.0), c(1, 0.035), c(2, 0.05)], f32::from(p.rgba[i * 4 + 3]) / 255.0)
        };
        let (mut c, mut a) = ([0.0f32; 3], 0.0f32);
        for (layer, over) in [metal(&back), (gem.map(|v| v * dim), cover / 9.0), metal(&front)] {
            for n in 0..3 {
                c[n] = layer[n] * over + c[n] * (1.0 - over);
            }
            a = over + a * (1.0 - over);
        }
        let px = c.map(|v| (sat(v / a.max(1e-4)).powf(1.0 / 2.2) * 255.0 + 0.5) as u8);
        f.write_all(&[px[0], px[1], px[2], (a * 255.0 + 0.5) as u8]).unwrap();
    }
}
