//! Blood that holds still: the same liquid the shader draws, painted once for weak machines.

use super::light::to_srgb;
use super::math::{Dice, V3, mix, sat, step, v2, v3};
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

/// The moon's radius in its picture, of half the side. The rest is haze.
pub const DISC: f32 = 0.84;

/// A full moon `px` pixels across: straight-alpha sRGB, square.
pub fn moon(px: u32) -> Vec<u8> {
    let (big, fine) = (Grain::hammer(), Grain::scale());
    let mut dice = Dice::new(1969);
    // Few great craters and many small ones. The young ones have rays.
    let craters: Vec<_> = (0..90)
        .map(|i| {
            let (a, far) = (dice.between(0.0, std::f32::consts::TAU), dice.roll().sqrt());
            let wide = 0.018 + 0.13 * dice.roll().powi(5);
            (v2(a.cos(), a.sin()) * (far * 0.95), wide, if i % 18 == 0 { 0.16 } else { 0.0 })
        })
        .collect();
    let at = |i: u32| ((i as f32 + 0.5) / px as f32 * 2.0 - 1.0) / DISC;
    let mut out = Vec::with_capacity((px * px * 4) as usize);
    for (y, x) in (0..px).flat_map(|y| (0..px).map(move |x| (at(y), at(x)))) {
        let q = v2(x, y);
        let r = q.len();
        if r > 1.0 {
            // Thin cloud, lit from behind.
            let halo = sat(1.0 - (r - 1.0) / (1.0 / DISC - 1.0)).powi(2);
            out.extend(coded(v3(0.30, 0.27, 0.24), 0.20 * halo));
            continue;
        }
        let p = q * (1.0 + 0.25 * r * r);
        let shape = big.at(p * 10.0 + v2(41.0, 23.0)).0;
        let sea = step(0.36, 0.54, shape + 0.20 * (0.5 - (p - v2(-0.28, -0.22)).len()));
        let (pit, slope) = fine.at(p * 24.0 + v2(9.0, 70.0));
        let mut light = mix(0.52, 0.130, sea) * mix(0.66, 1.16, pit) - 0.050 * (slope.x + slope.y).clamp(-1.0, 1.0);
        for &(c, wide, rays) in &craters {
            // Towards the edge they are seen from the side.
            let away = (q - c) * (1.0 / wide);
            let out = c.unit();
            let long = away.dot(out) / (1.0 - 0.75 * c.dot(c)).max(0.25).sqrt();
            let d = v2(long, away.dot(out.perp()));
            let far = d.len();
            if far < 1.5 {
                // A floor in shade, a wall lit from the upper left and one that is not.
                let wall = (-((far - 1.0) / 0.22).powi(2)).exp();
                light += 0.26 * wall * away.unit().dot(v2(0.7, 0.7)) - 0.09 * step(1.0, 0.6, far);
            } else if rays > 0.0 && far < 14.0 {
                let a = away.y.atan2(away.x);
                let ray = (a * 7.0 + 9.0 * wide).sin().max(0.0).powi(4) + 0.7 * (a * 4.0 + 2.0).sin().max(0.0).powi(6);
                light += rays * ray * (1.0 - far / 14.0).powi(2);
            }
        }
        let light = light.clamp(0.012, 0.80) * (1.0 - 0.62 * r.powi(5));
        // Old bone, colder in the seas: it is low, and behind smoke.
        let c = v3(light, light * mix(0.90, 0.95, sea), light * mix(0.76, 0.98, sea));
        out.extend(coded(c, mix(0.20, 0.97, sat((1.0 - r) * px as f32 * 0.22))));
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
