//! Blood that holds still: the same liquid the shader draws, painted once for weak machines.

use super::light::to_srgb;
use super::math::{V3, mix, sat, step, v2, v3};
use super::noise::Grain;
use crate::Skin;
use crate::skins::dye;

/// Brightest the pool may be, in linear luminance. See `ink`'s contrast test.
pub const CEILING: f32 = 0.026;

/// A pool filling `w` by `h` points, `scale` device pixels a point: straight-alpha sRGB.
pub fn pool(w: f32, h: f32, radius: f32, scale: f32, skin: Skin) -> (u32, u32, Vec<u8>) {
    let (pw, ph) = ((w * scale).round().max(1.0) as usize, (h * scale).round().max(1.0) as usize);
    let grain = Grain::hammer();
    let slow = |x: f32, y: f32| grain.at(v2(x, y)).0;
    // Heavy places along the lower shore, as in the shader.
    let hang = |x: f32| {
        let b = |at: f32, wide: f32| (-((x - w * at) / wide).powi(2)).exp();
        b(0.17, 46.0) + 0.75 * b(0.60, 70.0) + 1.25 * b(0.88, 26.0)
    };
    let shore = |x: f32, y: f32| {
        let wander = 3.2 * (slow(x * 0.21 + 50.0, 7.0) - 0.5) + 1.3 * (slow(x * 0.7, y * 0.3 + 90.0) - 0.5);
        let down = step(-0.2 * h, 0.5 * h, y - h * 0.5);
        let r = radius.min(h * 0.5 - 2.5);
        let q = v2((x - w * 0.5).abs() - (w * 0.5 - 2.5) + r, (y - h * 0.5).abs() - (h * 0.5 - 3.5) + r);
        let out = v2(q.x.max(0.0), q.y.max(0.0)).len() + q.x.max(q.y).min(0.0) - r;
        out - wander - down * (2.2 * hang(x) - 1.2)
    };
    let mut out = Vec::with_capacity(pw * ph * 4);
    for py in 0..ph {
        for px in 0..pw {
            let (x, y) = ((px as f32 + 0.5) / scale, (py as f32 + 0.5) / scale);
            let d = shore(x, y);
            let cover = sat(0.5 - d * scale);
            if cover <= 0.0 {
                out.extend([0, 0, 0, 0]);
                continue;
            }
            let g = v2(shore(x + 0.5, y) - d, shore(x, y + 0.5) - d) * 2.0;
            let low = sat(g.y * 0.5 + 0.5);
            let patch = slow(x * 0.16, y * 0.4);
            // Thin at the shore, deep inside; what light is left after crossing it twice.
            let t = sat(-d / (6.5 * (0.55 + 1.05 * low * low + 0.75 * (patch - 0.45)).max(0.3)));
            let depth = 1.0 - (1.0 - t) * (1.0 - t);
            let mut c = v3(0.20, 0.0022, 0.0040) * (-(2.2 + 1.3 * low.max(0.35)) * depth).exp();
            c = c + v3(0.010, 0.0004, 0.0008) * (depth * (0.4 + 1.4 * patch));
            c = dye(c, skin.matter().dye);
            // Ember in the lower lip, the cold line on the upper one, one soft window.
            let lip = (1.0 - t) * t * 4.0;
            c = c + dye(v3(0.16, 0.006, 0.002), skin.matter().dye)
                * (skin.matter().shoulder * lip * low.powi(3) * step(0.30, 0.75, patch));
            let rim = (-((d + 1.1) / 0.75).powi(2)).exp() * sat(-g.y).powi(2);
            c = c + v3(0.070, 0.044, 0.052) * (rim * mix(0.4, 1.3, slow(x * 0.5, 30.0)));
            let q = v2((x - w * 0.27) / (w * 0.15), (y - h * 0.17) / 2.3);
            c = c + v3(0.040, 0.044, 0.052) * ((-q.x * q.x - q.y * q.y * if q.y < 0.0 { 1.6 } else { 0.35 }).exp() * t);
            // Rows are read through it while it slides over them: the shader's ceiling holds here too.
            let l = 0.2126 * c.x + 0.7152 * c.y + 0.0722 * c.z;
            out.extend(coded(c * (CEILING / l.max(CEILING)), cover));
        }
    }
    (pw as u32, ph as u32, out)
}

fn coded(c: V3, a: f32) -> [u8; 4] {
    let q = |v: f32| (to_srgb(v) * 255.0 + 0.5) as u8;
    [q(c.x), q(c.y), q(c.z), (a * 255.0 + 0.5) as u8]
}

/// A full moon `px` pixels across: straight-alpha sRGB, square.
pub fn moon(px: u32) -> Vec<u8> {
    let (big, fine) = (Grain::hammer(), Grain::scale());
    let n = px as usize;
    let mut out = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let q = v2((x as f32 + 0.5) / px as f32 * 2.0 - 1.0, (y as f32 + 0.5) / px as f32 * 2.0 - 1.0) * 1.03;
            let r = q.len();
            let cover = sat((1.0 - r) * px as f32 * 0.485 + 0.5);
            // Seas, rays and pits, wrapped a little round the ball.
            let p = q * (1.0 + 0.25 * r * r);
            let sea =
                step(0.47, 0.60, big.at(p * 11.0 + v2(41.0, 23.0)).0) * step(1.15, 0.2, (p - v2(-0.25, -0.25)).len());
            let (pit, slope) = fine.at(p * 26.0 + v2(9.0, 70.0));
            let light = 0.30 * (1.0 - 0.52 * sea) * mix(0.80, 1.12, pit) - 0.05 * (slope.x + slope.y).clamp(-1.0, 1.0);
            let light = light.max(0.02) * (1.0 - 0.35 * r.powi(6));
            let b = |v: f32| (to_srgb(v) * 255.0 + 0.5) as u8;
            // Old bone, not white: it is low, and behind smoke.
            out.extend([b(light), b(light * 0.90), b(light * 0.74), (cover * 242.0 + 0.5) as u8]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baked_pool_stays_under_text_and_inside_its_box() {
        for skin in Skin::ALL {
            let (w, h, px) = pool(300.0, 42.0, 15.0, 2.0, skin);
            assert_eq!((w, h), (600, 84));
            let lin = |b: u8| (f32::from(b) / 255.0).powf(2.2);
            let top =
                px.chunks(4).map(|c| 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])).fold(0.0, f32::max);
            assert!(top < CEILING * 1.08, "{top}");
            assert_eq!((px[3], px[(42 * 600 + 300) * 4 + 3]), (0, 255));
        }
    }
}
