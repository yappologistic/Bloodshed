//! The panel: a slab of black stone, cracked and stained, so dark that it is felt more than seen.

use super::light::to_srgb;
use super::math::{V2, mix, sat, step, v2, v3};
use super::noise::Grain;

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
fn crack(p: V2) -> (f32, f32) {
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

/// The slab, `w` by `h` points at `scale` pixels a point: opaque sRGB.
pub fn slab(w: f32, h: f32, scale: f32, threads: usize) -> (u32, u32, Vec<u8>) {
    let (pw, ph) = ((w * scale).round().max(1.0) as usize, (h * scale).round().max(1.0) as usize);
    let (big, fine) = (Grain::hammer(), Grain::scale());
    let mut out = vec![255u8; pw * ph * 4];
    let row = |y: usize, line: &mut [u8]| {
        for (x, px) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let p = v2((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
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
            // Darkest at the edges, where the iron stands over it.
            let edge = p.x.min(w - p.x).min(p.y).min(h - p.y);
            l *= mix(0.22, 1.0, step(-6.0, 74.0, edge));
            let l = l.min(CEILING);
            // Old stains went brown-red.
            let red = step(0.52, 0.80, big.at(p * 0.24 + v2(77.0, 190.0)).0);
            let c = v3(l * mix(1.05, 1.75, red), l * mix(0.96, 0.80, red), l * mix(1.04, 0.84, red));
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
        let (w, h, px) = slab(400.0, 260.0, 1.0, 2);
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
