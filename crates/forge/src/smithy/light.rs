//! The room, and how metal answers it. The same room the shaders stand in: a cold lancet window
//! high on the left, night sky behind on the right, an ember bed below.

use super::math::{V3, mix, mix3, sat, step, v3};
use super::stroke::Metal;

/// Towards the window.
pub const KEY: V3 = v3(-0.4811, -0.6014, 0.6381);
const KEY_X: V3 = v3(0.7982, 0.0, 0.6024);
const KEY_Y: V3 = v3(-0.3623, 0.7988, 0.4800);
const COLD: V3 = v3(0.86, 0.95, 1.10);
const EMBER: V3 = v3(0.95, 0.170, 0.050);

fn slab(x: f32, half: f32, soft: f32) -> f32 {
    step(half + soft, half - soft, x.abs())
}

/// Light arriving from `d` through a lobe `r` wide. `coals` 0..1 is how much of the ember bed can
/// be seen from here.
pub fn room(d: V3, r: f32, coals: f32) -> V3 {
    let mut c = v3(0.0, 0.0, 0.0);
    let z = d.dot(KEY);
    if z > 0.05 {
        let (u, v) = (d.dot(KEY_X) / z, d.dot(KEY_Y) / z);
        let s = 0.04 + r * 0.95;
        let arch = (0.34 - 0.55 * (-0.28 - v).max(0.0)).max(0.0);
        let pane = slab(u, arch, s) * step(-0.85 - s, -0.85 + s, v) * step(0.70 + s, 0.70 - s, v);
        c = c + COLD * (pane * 11.0 / (1.0 + 5.0 * r));
    }
    // The clerestory: everything that faces up gets a thin cold line.
    c = c + v3(0.42, 0.50, 0.62) * (step(-0.25, -0.95, d.y) * 0.9);
    let sky = slab(d.x - 0.84, 0.12, 0.10 + r * 0.6) * step(0.55, -0.35, d.y);
    c = c + v3(0.30, 0.38, 0.52) * (sky * 0.9);
    let ember = step(0.10, 0.95, d.y + r * 0.15);
    c = c + EMBER * (ember * ember * coals);
    c + mix3(v3(0.030, 0.034, 0.042), v3(0.050, 0.016, 0.012), sat(d.y * 0.5 + 0.5))
}

/// One lit point of a relief.
pub struct Site {
    pub n: V3,
    /// Along the stroke, for brushed highlights.
    pub t: V3,
    pub metal: Metal,
    /// 0 deep in a joint, 1 fully open.
    pub open: f32,
    /// 0 in the window's shadow.
    pub lit: f32,
    /// -1 hollow .. 1 proud: where hands and years have rubbed.
    pub proud: f32,
    /// Forge-scale height, 0..1.
    pub grit: f32,
    /// Slow stain, 0..1.
    pub stain: f32,
    /// How much of the ember bed below is in view, 0..1.
    pub coals: f32,
}

struct Skin {
    f0: V3,
    diffuse: V3,
    rough: f32,
}

fn skin(s: &Site) -> Skin {
    match s.metal {
        Metal::Iron => {
            // Black oxide, rubbed through to steel on every proud edge, rust where water sits.
            let worn = step(0.12, 0.72, s.proud + (s.grit - 0.5) * 0.22);
            let rust = step(0.62, 0.86, s.stain + (0.5 - s.open) * 0.30) * (1.0 - worn) * 0.8;
            let f0 = mix3(v3(0.042, 0.040, 0.042), v3(0.50, 0.485, 0.48), worn);
            Skin {
                f0: mix3(f0, v3(0.035, 0.020, 0.014), rust),
                diffuse: mix3(v3(0.0085, 0.0075, 0.0080), v3(0.050, 0.0135, 0.0060), rust) * (1.0 - worn),
                rough: mix(mix(0.38, 0.17, worn), 0.78, rust) + (s.grit - 0.5) * 0.10,
            }
        }
        Metal::Flesh => Skin {
            // Fibres run along it: pale where stretched, near black between them.
            f0: v3(0.055, 0.045, 0.045),
            diffuse: mix3(v3(0.011, 0.0007, 0.0008), v3(0.050, 0.0034, 0.0034), step(0.30, 0.80, s.grit)),
            rough: 0.30 + (s.stain - 0.5) * 0.12,
        },
        Metal::Gold => {
            let grime = sat(step(0.30, -0.40, s.proud) * 0.8 + (1.0 - s.open) * 0.7 + step(0.60, 0.85, s.stain) * 0.4);
            Skin {
                f0: mix3(v3(0.80, 0.50, 0.20), v3(0.13, 0.060, 0.022), grime),
                diffuse: v3(0.012, 0.006, 0.002) * grime,
                rough: mix(0.22, 0.50, grime) + (s.grit - 0.5) * 0.10,
            }
        }
        Metal::Garnet => Skin { f0: v3(0.09, 0.012, 0.014), diffuse: v3(0.02, 0.0, 0.0), rough: 0.12 },
        Metal::Silver => {
            // Bright on top, sulphide in the hollows.
            let tarnish =
                sat(step(0.35, -0.45, s.proud) * 0.75 + step(0.55, 0.85, s.stain) * 0.45 + (1.0 - s.open) * 0.6);
            Skin {
                f0: mix3(v3(0.86, 0.84, 0.80), v3(0.10, 0.082, 0.070), tarnish),
                diffuse: v3(0.006, 0.005, 0.005) * tarnish,
                rough: mix(0.17, 0.50, tarnish) + (s.grit - 0.5) * 0.10,
            }
        }
    }
}

/// A polished garnet cabochon. Light enters under the highlight and gathers on the far side.
fn cabochon(s: &Site) -> V3 {
    let across = sat(-(s.n.x * KEY.x + s.n.y * KEY.y) * 1.25);
    let flaw = 0.55 + 0.9 * (s.stain - 0.3).max(0.0);
    let inner = v3(0.62, 0.010, 0.022) * (across * across * across * flaw * 0.9 * mix(0.3, 1.0, s.lit));
    let body = v3(0.030, 0.0010, 0.0022) * (0.4 + sat(s.n.dot(KEY)));
    let m = 1.0 - sat(s.n.z);
    let f = 0.08 + 0.92 * m * m * m * m * m * 0.6;
    body + inner + room(mirror(s.n), 0.03, s.coals) * (f * mix(0.2, 1.0, s.lit))
}

const VIEW: V3 = v3(0.0, 0.0, 1.0);

fn mirror(n: V3) -> V3 {
    n * (2.0 * n.z) - VIEW
}

/// Radiance towards the reader, linear.
pub fn shade(s: &Site) -> V3 {
    if s.metal == Metal::Garnet {
        return cabochon(s);
    }
    let k = skin(s);
    let f = {
        let m = 1.0 - sat(s.n.z);
        let m5 = m * m * m * m * m;
        // Rough metal keeps less of its grazing shine.
        k.f0 + (v3(1.0, 1.0, 1.0) - k.f0) * (m5 * (1.0 - k.rough).max(0.0))
    };
    // Drawn metal smears its reflection across the grain: look up three ways round the axis.
    let b = s.n.cross(s.t).unit();
    let mut glint = v3(0.0, 0.0, 0.0);
    for (off, w) in [(-0.28, 0.25), (0.0, 0.5), (0.28, 0.25)] {
        glint = glint + room(mirror((s.n + b * (off * (0.35 + k.rough))).unit()), k.rough, s.coals) * w;
    }
    // The window can be shadowed; the rest of the room only by the joint itself.
    let key = sat(s.n.dot(KEY));
    let shadow = mix(0.10, 1.0, s.lit) * mix(0.25, 1.0, s.open);
    let mut c = glint * f * shadow;
    c = c + k.diffuse
        * (COLD * (key * 5.0 * s.lit) + EMBER * (sat(s.n.y) * 1.1 * s.open * s.coals) + v3(0.10, 0.10, 0.12) * s.open);
    c
}

/// How much of a small light at `to` (offset from here, height included) comes back to the
/// reader: broad body plus glint. Colour is the caller's.
pub fn answer(s: &Site, to: V3, reach: f32) -> f32 {
    let dist = to.len();
    let l = to * (1.0 / dist.max(1e-4));
    let k = skin(s);
    let h = (l + VIEW).unit();
    let a = (k.rough * k.rough).max(0.02);
    let nh = sat(s.n.dot(h));
    let d = a / ((nh * nh) * (a * a - 1.0) + 1.0);
    let spec = (d * d * 0.32).min(6.0) * k.f0.max_part();
    let fall = 1.0 / (1.0 + (dist / reach) * (dist / reach));
    sat(s.n.dot(l)) * (0.05 + spec) * fall * fall * s.open
}

/// Filmic shoulder, shared with the shaders.
pub fn film(c: V3) -> V3 {
    let f = |x: f32| {
        let x = x.max(0.0);
        sat((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14))
    };
    v3(f(c.x), f(c.y), f(c.z))
}

pub fn to_srgb(x: f32) -> f32 {
    let x = sat(x);
    if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
}
