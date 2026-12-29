//! The panel: a slab so dark that it is felt more than seen.

use super::light::to_srgb;
use super::math::{V2, V3, mix, sat, step, v2, v3};
use super::noise::Grain;
use crate::Skin;
use crate::skins::Slab;

/// Brightest the slab may be, in linear luminance: secondary text keeps better than 6:1 on it.
pub const CEILING: f32 = 0.0062;

fn hash(i: i32, j: i32) -> V2 {
    let mut h = (i as u32).wrapping_mul(0x9E37_79B1) ^ (j as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 13;
    let k = h.wrapping_mul(0x297A_2D39);
    v2((h & 0xffff) as f32 / 65535.0, (k >> 16) as f32 / 65535.0)
}

/// Distance to the nearest crack, in cells, and a number for the plate it runs round.
pub(super) fn crack(p: V2) -> (f32, f32) {
    let (i, j) = (p.x.floor() as i32, p.y.floor() as i32);
    let (mut near, mut at, mut id) = (f32::INFINITY, v2(0.0, 0.0), 0.0);
    for y in j - 1..=j + 1 {
        for x in i - 1..=i + 1 {
            let h = hash(x, y);
            let q = v2(x as f32, y as f32) + h - p;
            if q.dot(q) < near {
                (near, at, id) = (q.dot(q), q, h.x);
            }
        }
    }
    let mut edge = f32::INFINITY;
    for y in j - 2..=j + 2 {
        for x in i - 2..=i + 2 {
            let q = v2(x as f32, y as f32) + hash(x, y) - p;
            let across = q - at;
            if across.dot(across) > 1e-5 {
                edge = edge.min(((at + q) * 0.5).dot(across.unit()));
            }
        }
    }
    (edge, id)
}

/// Two grains to work with: broad and fine.
type Grains<'a> = (&'a Grain, &'a Grain);

/// Black stone, cracked and stained.
fn stone(p: V2, (big, fine): Grains) -> V3 {
    let (cloud, _) = big.at(p * 0.16 + v2(20.0, 60.0));
    let (stain, warp) = big.at(p * 0.45 + v2(130.0, 11.0));
    let (grit, lean) = fine.at(p * 1.7);
    // Cracks wander, and heal over in places.
    let q = p * (1.0 / 118.0) + v2(warp.x, warp.y) * 0.22 + v2(cloud, stain) * 0.35;
    let (wide, plate) = crack(q);
    let (thin, _) = crack(q * 2.7 + v2(9.0, 4.0));
    let open = step(0.44, 0.60, cloud);
    let gap = (1.0 - step(0.0, 0.016, wide)) * (0.45 + 0.55 * stain);
    let hair = (1.0 - step(0.0, 0.020, thin)) * open * 0.55;
    let lip = step(0.012, 0.022, wide) * (1.0 - step(0.022, 0.046, wide)) * 0.35;
    let mut l = 0.0021 * mix(0.75, 1.30, plate) * mix(0.70, 1.45, stain) * mix(0.86, 1.16, grit);
    l += 0.0009 * sat(-(lean.x + lean.y) * 1.4) + 0.0011 * lip;
    l *= (1.0 - 0.72 * gap) * (1.0 - 0.5 * hair);
    // Old stains went brown-red.
    let red = step(0.52, 0.80, big.at(p * 0.24 + v2(77.0, 190.0)).0);
    v3(l * mix(1.05, 1.75, red), l * mix(0.96, 0.80, red), l * mix(1.04, 0.84, red))
}

/// Many coats of oxblood lacquer, crazed as they shrank, polished by sleeves.
fn lacquer(p: V2, (big, fine): Grains) -> V3 {
    let (cloud, _) = big.at(p * 0.12 + v2(60.0, 20.0));
    let (coat, warp) = big.at(p * 0.40 + v2(13.0, 140.0));
    let (dust, _) = fine.at(p * 1.3 + v2(90.0, 5.0));
    let q = p * (1.0 / 25.0) + v2(warp.x, warp.y) * 0.5 + v2(cloud, coat) * 1.4;
    let (net, tile) = crack(q);
    // Crazed where it was thick, whole where it was thin.
    let crazed = step(0.40, 0.62, big.at(p * 0.21 + v2(5.0, 77.0)).0);
    let line = (1.0 - step(0.012, 0.050, net)) * mix(0.12, 1.0, crazed);
    let depth = mix(0.55, 1.35, coat) * mix(0.92, 1.08, tile * crazed + 0.5 * (1.0 - crazed));
    let mut c = v3(0.0108, 0.00085, 0.00105) * depth;
    // Under the top coat, darker cloud.
    c = c * mix(0.62, 1.12, step(0.30, 0.66, cloud));
    c = c * (1.0 - 0.62 * line);
    // Gold dust was sifted between two of the coats, and most of it has sunk.
    let speck = step(0.80, 0.90, dust) * step(0.48, 0.70, cloud);
    c = c + v3(0.0085, 0.0046, 0.0011) * (speck * 0.55);
    c + polish(p, big, v3(0.0021, 0.0014, 0.0011))
}

/// Volcanic glass, broken once and never touched again.
fn obsidian(p: V2, (big, fine): Grains) -> V3 {
    let (slow, bend) = big.at(p * 0.10 + v2(31.0, 88.0));
    let (veil, _) = big.at(p * 0.26 + v2(150.0, 40.0));
    let mut c = v3(0.00125, 0.00105, 0.00205) * mix(0.70, 1.30, slow);
    // The glass set in sheets as it ran: hair-thin bands, violet where the light is right.
    let run = p.x * 0.24 + p.y * 0.97 + (slow - 0.5) * 210.0 + (bend.x + bend.y) * 60.0;
    let band = |pitch: f32, sharp: i32| (0.5 + 0.5 * (run * std::f32::consts::TAU / pitch).sin()).powi(sharp);
    let sheet = band(31.0, 22) + 0.55 * band(12.5, 9) * band(97.0, 2);
    c = c + v3(0.0024, 0.0015, 0.0056) * (sheet * step(0.42, 0.66, veil));
    // Two blows, each with its rings running out from where it fell and closing up as they go.
    for (at, reach, turn) in [(v2(-60.0, 560.0), 620.0, 0.0), (v2(850.0, -40.0), 470.0, 2.0)] {
        let d = p - at;
        let far = d.len();
        // The scar has a border, and the rings live inside it.
        let border = reach * 0.80 + (slow - 0.5) * 260.0;
        let inside = step(border + 1.0, border - 1.0, far);
        let k = (far + (slow - 0.5) * 60.0).max(1.0);
        let ring = (reach * 0.23 * (k / 60.0).ln() * 0.42 + turn).sin();
        // A ripple is steep on the side it came from and long on the other; one side faces the window.
        let lit = sat(ring).powi(3) * 0.75 + sat(-ring) * 0.12;
        c = c * mix(1.0, 0.80, inside) + v3(0.0016, 0.0017, 0.0030) * (lit * inside * step(20.0, 140.0, far));
        c = c + v3(0.0042, 0.0042, 0.0066) * ((1.0 - step(0.2, 1.2, (far - border).abs())) * mix(0.3, 1.0, veil));
    }
    let (seed, _) = fine.at(p * 1.1 + v2(3.0, 9.0));
    c = c + v3(0.0040, 0.0036, 0.0070) * (step(0.86, 0.93, seed) * 0.5);
    c + polish(p, big, v3(0.0012, 0.0013, 0.0022))
}

/// Tomb plaster: trowelled, damp-stained, fallen away in places to the coat beneath.
fn plaster(p: V2, (big, fine): Grains) -> V3 {
    let (cloud, _) = big.at(p * 0.14 + v2(44.0, 9.0));
    let (damp, warp) = big.at(p * 0.36 + v2(101.0, 60.0));
    let (sand, lean) = fine.at(p * 2.3);
    // Strokes of the trowel, in arcs.
    let c0 = v2(210.0, 900.0);
    let arc = (p - c0).len() + (cloud - 0.5) * 90.0;
    let (trowel, slope) = fine.at(v2(arc * 0.42, (p.x - p.y) * 0.012 + 40.0));
    let mut l = 0.0037 * mix(0.80, 1.18, cloud) * mix(0.93, 1.07, sand) * mix(0.84, 1.14, trowel);
    l += 0.0010 * sat(-(lean.x + lean.y) * 1.2) + 0.0009 * sat(-slope.x * 2.2);
    // The top coat has come off: a step down, darker, with a lit lower lip.
    let field = big.at(p * 0.075 + v2(12.0, 133.0)).0 + (warp.x - warp.y) * 0.045 + (sand - 0.5) * 0.018;
    let gone = step(0.640, 0.652, field);
    let shade = step(0.620, 0.641, field) * (1.0 - gone);
    let lip = step(0.652, 0.658, field) * (1.0 - step(0.658, 0.674, field));
    l *= 1.0 - 0.27 * gone;
    l *= 1.0 - 0.22 * lip;
    l += 0.0007 * shade;
    // Cracks, few and long, each with a lit lower lip. They run on under the loss.
    let (hair, _) = crack(
        v2(p.x * 0.75 - p.y * 0.45, p.x * 0.30 + p.y * 0.55) * (1.0 / 190.0)
            + v2(warp.x, warp.y) * 0.42
            + v2(cloud, damp) * 0.5,
    );
    let open = mix(0.006, 0.013, cloud);
    l += 0.0009 * step(open, open * 1.5, hair) * (1.0 - step(open * 1.5, open * 3.0, hair));
    l *= 1.0 - 0.80 * (1.0 - step(open * 0.4, open, hair));
    // Damp climbed it from below and dried in rings.
    let tide = damp + (p.y - 300.0) * 0.0006;
    let ring = (-((tide - 0.60) / 0.012).powi(2)).exp() * 0.30;
    let wet = step(0.55, 0.64, tide);
    let c = v3(1.10, 0.99, 0.80) * l;
    let brown = v3(1.16, 0.90, 0.62) * (l * 0.72);
    c * (1.0 - wet * 0.8) + brown * (wet * 0.8) + v3(0.0010, 0.0007, 0.0004) * ring
}

/// Slate with water on it: cleaved in steps, beaded, and running.
fn slate(p: V2, (big, fine): Grains) -> V3 {
    let (cloud, bend) = big.at(p * 0.11 + v2(70.0, 15.0));
    let (veil, _) = big.at(p * 0.33 + v2(20.0, 111.0));
    let (grit, lean) = fine.at(v2(p.x * 0.9, p.y * 2.6));
    // Cleavage: terraces whose edges catch the window.
    let level = (p.x * 0.34 + p.y) * 0.021 + cloud * 5.0 + (bend.x + bend.y) * 2.0 + (grit - 0.5) * 0.16;
    let f = level - level.floor();
    let edge = (1.0 - step(0.0, 0.050, f)) * step(0.38, 0.62, veil);
    let under = step(0.90, 1.0, f) * step(0.38, 0.62, veil);
    let tread = hash(level.floor() as i32, 7).x;
    let mut l = 0.0029 * mix(0.66, 1.38, tread) * mix(0.85, 1.12, grit);
    l += 0.0006 * sat(-(lean.x + lean.y) * 1.4);
    l *= 1.0 - 0.55 * under;
    let mut c = v3(0.74, 1.08, 1.00) * l + v3(0.0020, 0.0032, 0.0029) * edge;
    // Something green lives in the damp of it.
    let moss = step(0.54, 0.72, big.at(p * 0.27 + v2(9.0, 50.0)).0) * mix(0.4, 1.0, grit);
    c = c * (1.0 - 0.45 * moss) + v3(0.0010, 0.0025, 0.0004) * moss;
    // Runnels: they wander down, darken what they wet and carry a thread of light.
    for i in [0, 3, 4, 7] {
        let h = hash(i, 91);
        let x = (i as f32 + h.x) * 94.0;
        let way = x + 16.0 * (big.at(v2(i as f32 * 21.0, p.y * 0.17)).0 - 0.5) + 3.0 * (p.y * 0.05 + h.y * 9.0).sin();
        let d = p.x - way;
        let long = step(-20.0, 30.0, p.y - h.y * 260.0) * step(1.0, 0.7, (p.y - h.y * 260.0) / (190.0 + 240.0 * h.x));
        let wet = (1.0 - step(0.8, 2.6, d.abs())) * long;
        c = c * (1.0 - 0.40 * wet) + v3(0.0024, 0.0034, 0.0032) * ((-((d + 0.7) / 0.5).powi(2)).exp() * long * 0.8);
    }
    // Beads stand on it, each with its own small window.
    let q = p * (1.0 / 19.0);
    let (i, j) = (q.x.floor() as i32, q.y.floor() as i32);
    let h = hash(i + 300, j + 40);
    if h.x > 0.62 {
        let r = 0.05 + 0.10 * (h.x - 0.62) / 0.38;
        let d = q - v2(i as f32 + 0.25 + 0.5 * h.y, j as f32 + 0.25 + 0.5 * h.x);
        let t = d.len() / r;
        if t < 1.0 {
            c = c * 0.70 + v3(0.0018, 0.0028, 0.0025) * sat((d.x + d.y) / r);
            let s = d - v2(-0.35, -0.38) * r;
            c = c + v3(0.0075, 0.0085, 0.0085) * (1.0 - step(0.10, 0.30, s.len() / r));
        }
    }
    c + polish(p, big, v3(0.0007, 0.0011, 0.0010))
}

/// Charred boards: checked by the fire into scales along the grain, with a little life left in
/// the deepest checks near the edges.
fn char(p: V2, (big, fine): Grains) -> V3 {
    let board = (p.y / 88.0).floor();
    let y = p.y - board * 88.0;
    let own = hash(board as i32, 17);
    let shift = own.x * 400.0;
    let (cloud, warp) = big.at(p * 0.16 + v2(own.x * 90.0, own.y * 90.0));
    let (grain, lean) = fine.at(v2((p.x + shift) * 0.10, p.y * 1.5 + 9.0 * cloud));
    // Scales are longer than they are high, and turned a little by the grain.
    let q = v2((p.x + shift) / 54.0, y / 14.0 + own.y * 7.0) + v2(warp.x, warp.y) * 1.6 + v2(cloud, grain) * 0.35;
    let (check, plate) = crack(q);
    let open = 1.0 - step(0.015, 0.085, check);
    let lip = step(0.085, 0.12, check) * (1.0 - step(0.12, 0.23, check));
    let mut l = 0.0021 * mix(0.60, 1.45, plate) * mix(0.72, 1.24, grain);
    // Scales are pillowed and shine like graphite on the side of the window.
    l += 0.0013 * lip * mix(0.2, 1.0, cloud) + 0.0008 * sat(-lean.y * 1.6);
    l *= 1.0 - 0.80 * open;
    // Boards meet in a dark joint.
    let joint = 1.0 - step(0.6, 2.4, y.min(88.0 - y));
    l *= 1.0 - 0.75 * joint;
    let ash = step(0.60, 0.74, big.at(p * 0.31 + v2(140.0, 3.0)).0) * step(0.45, 0.75, grain);
    l += 0.0014 * ash;
    let live = open * step(0.57, 0.70, big.at(p * 0.23 + v2(61.0, 18.0)).0);
    v3(1.05, 0.97, 0.94) * l + v3(0.0125, 0.0019, 0.0001) * (live * live)
}

/// What a polished surface gives back of the window: two tall panes, bent by the surface.
fn polish(p: V2, big: &Grain, c: V3) -> V3 {
    let (_, lean) = big.at(p * 0.07 + v2(8.0, 3.0));
    let u = p.x - 0.42 * p.y - 150.0 + lean.x * 260.0;
    let pane = |at: f32, half: f32| step(half + 34.0, half - 20.0, (u - at).abs());
    c * ((pane(0.0, 62.0) + 0.6 * pane(168.0, 40.0)) * step(430.0, 40.0, p.y))
}

/// The slab, `w` by `h` points at `scale` pixels a point: opaque sRGB.
pub fn slab(w: f32, h: f32, scale: f32, threads: usize, skin: Skin) -> (u32, u32, Vec<u8>) {
    let (pw, ph) = ((w * scale).round().max(1.0) as usize, (h * scale).round().max(1.0) as usize);
    let (big, fine) = (Grain::hammer(), Grain::scale());
    let surface = match skin.matter().slab {
        Slab::Stone => stone,
        Slab::Lacquer => lacquer,
        Slab::Obsidian => obsidian,
        Slab::Plaster => plaster,
        Slab::Slate => slate,
        Slab::Char => char,
    };
    let mut out = vec![255u8; pw * ph * 4];
    let row = |y: usize, line: &mut [u8]| {
        for (x, px) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let p = v2((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
            // Darkest at the edges, where the iron stands over it.
            let edge = p.x.min(w - p.x).min(p.y).min(h - p.y);
            let c = surface(p, (&big, &fine)) * mix(0.22, 1.0, step(-6.0, 74.0, edge));
            let l = 0.2126 * c.x + 0.7152 * c.y + 0.0722 * c.z;
            let c = c * (CEILING / l.max(CEILING));
            // Dithered, or the dark would come out in steps.
            let grit = fine.at(p * 1.7).0;
            let b = |v: f32| (to_srgb(v) * 255.0 + 0.35 + 0.3 * grit) as u8;
            px[..3].copy_from_slice(&[b(c.x), b(c.y), b(c.z)]);
        }
    };
    let tall = ph.div_ceil(threads.max(1));
    std::thread::scope(|s| {
        for (i, part) in out.chunks_mut(tall * pw * 4).enumerate() {
            let row = &row;
            s.spawn(move || part.chunks_exact_mut(pw * 4).enumerate().for_each(|(y, line)| row(i * tall + y, line)));
        }
    });
    (pw as u32, ph as u32, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slab_is_never_brighter_than_text_allows_and_dims_to_its_edges() {
        for skin in Skin::ALL {
            let (w, h, px) = slab(400.0, 260.0, 1.0, 2, skin);
            let lin = |b: u8| {
                let v = f32::from(b) / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            let lum = |x: u32, y: u32| {
                let i = ((y * w + x) * 4) as usize;
                0.2126 * lin(px[i]) + 0.7152 * lin(px[i + 1]) + 0.0722 * lin(px[i + 2])
            };
            let mean = |x0: u32, x1: u32| {
                let mut s = 0.0;
                for y in 60..h - 60 {
                    for x in x0..x1 {
                        assert!(lum(x, y) <= CEILING * 1.15);
                        s += lum(x, y);
                    }
                }
                s / ((x1 - x0) * (h - 120)) as f32
            };
            assert!(mean(0, 12) < mean(180, 220) * 0.6);
        }
    }
}
