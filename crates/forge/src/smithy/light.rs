//! The room, and how metal answers it. The same room the shaders stand in: a cold lancet window
//! high on the left, night sky behind on the right, an ember bed below.

use super::math::{V3, mix, mix3, sat, step, v3};
use super::stroke::Metal;
use crate::skins::{Matter, Trim, dye};

/// Towards the window.
pub const KEY: V3 = v3(-0.4811, -0.6014, 0.6381);
const KEY_X: V3 = v3(0.7982, 0.0, 0.6024);
const KEY_Y: V3 = v3(-0.3623, 0.7988, 0.4800);

fn slab(x: f32, half: f32, soft: f32) -> f32 {
    step(half + soft, half - soft, x.abs())
}

/// Light arriving from `d` through a lobe `r` wide. `coals` 0..1 is how much of the ember bed can
/// be seen from here.
pub fn room(m: &Matter, d: V3, r: f32, coals: f32) -> V3 {
    let mut c = v3(0.0, 0.0, 0.0);
    let z = d.dot(KEY);
    if z > 0.05 {
        let (u, v) = (d.dot(KEY_X) / z, d.dot(KEY_Y) / z);
        let s = 0.04 + r * 0.95;
        let arch = (0.34 - 0.55 * (-0.28 - v).max(0.0)).max(0.0);
        let pane = slab(u, arch, s) * step(-0.85 - s, -0.85 + s, v) * step(0.70 + s, 0.70 - s, v);
        c = c + m.window * (pane * 11.0 / (1.0 + 5.0 * r));
    }
    // The clerestory: everything that faces up gets a thin cold line.
    c = c + v3(0.42, 0.50, 0.62) * (step(-0.25, -0.95, d.y) * 0.9);
    let sky = slab(d.x - 0.84, 0.12, 0.10 + r * 0.6) * step(0.55, -0.35, d.y);
    c = c + v3(0.30, 0.38, 0.52) * (sky * 0.9);
    let ember = step(0.10, 0.95, d.y + r * 0.15);
    c = c + m.coals * (ember * ember * coals);
    c + mix3(v3(0.030, 0.034, 0.042), m.bounce, sat(d.y * 0.5 + 0.5))
}

/// One lit point of a relief.
pub struct Site {
    pub matter: &'static Matter,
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
    /// How far into a burning crack, 0..1.
    pub heat: f32,
}

struct Finish {
    f0: V3,
    diffuse: V3,
    rough: f32,
}

fn finish(s: &Site) -> Finish {
    let m = s.matter;
    let trimmed = |t: &Trim, grime: f32| Finish {
        f0: mix3(t.bright, t.dirty, grime),
        diffuse: t.dust * grime,
        rough: mix(t.rough[0], t.rough[1], grime) + (s.grit - 0.5) * 0.10,
    };
    match s.metal {
        Metal::Iron => {
            let b = &m.body;
            let worn = step(b.wear.0, b.wear.1, s.proud + (s.grit - 0.5) * 0.22);
            let (from, to, most) = b.crusted;
            let crust = step(from, to, s.stain + (0.5 - s.open) * 0.30) * most;
            let (keeps, crusty) = match b.under {
                None => (1.0 - worn, b.crust),
                Some(under) => (1.0, mix3(b.crust, under, worn * worn)),
            };
            let crust = crust * keeps;
            Finish {
                f0: mix3(mix3(b.hide, b.bare, worn), crusty, crust),
                diffuse: mix3(b.hide_dust * (1.0 - worn) + b.bare_dust * worn, b.crust_dust * keeps, crust),
                rough: mix(mix(b.rough[0], b.rough[1], worn), b.rough[2], crust) + (s.grit - 0.5) * 0.10,
            }
        }
        Metal::Flesh => Finish {
            // Fibres run along it: pale where stretched, near black between them.
            f0: v3(0.055, 0.045, 0.045),
            diffuse: dye(mix3(v3(0.011, 0.0007, 0.0008), v3(0.050, 0.0034, 0.0034), step(0.30, 0.80, s.grit)), m.dye),
            rough: 0.30 + (s.stain - 0.5) * 0.12,
        },
        Metal::Garnet => {
            Finish { f0: dye(v3(0.09, 0.012, 0.014), m.gem), diffuse: dye(v3(0.02, 0.0, 0.0), m.gem), rough: 0.12 }
        }
        Metal::Gold => trimmed(
            &m.pins,
            sat(step(0.30, -0.40, s.proud) * 0.8 + (1.0 - s.open) * 0.7 + step(0.60, 0.85, s.stain) * 0.4),
        ),
        // Bright on top, dark in the hollows.
        Metal::Silver => trimmed(
            &m.trim,
            sat(step(0.35, -0.45, s.proud) * 0.75 + step(0.55, 0.85, s.stain) * 0.45 + (1.0 - s.open) * 0.6),
        ),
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
    dye(body + inner, s.matter.gem) + room(s.matter, mirror(s.n), 0.03, s.coals) * (f * mix(0.2, 1.0, s.lit))
}

/// How bright the fire in the cracks is while the heart is still.
const HEAT: f32 = 0.34;

const VIEW: V3 = v3(0.0, 0.0, 1.0);

fn mirror(n: V3) -> V3 {
    n * (2.0 * n.z) - VIEW
}

/// Radiance towards the reader, linear.
pub fn shade(s: &Site) -> V3 {
    if s.metal == Metal::Garnet {
        return cabochon(s);
    }
    let k = finish(s);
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
        glint = glint + room(s.matter, mirror((s.n + b * (off * (0.35 + k.rough))).unit()), k.rough, s.coals) * w;
    }
    // The window can be shadowed; the rest of the room only by the joint itself.
    let key = sat(s.n.dot(KEY));
    let shadow = mix(0.10, 1.0, s.lit) * mix(0.25, 1.0, s.open);
    let mut c = glint * f * shadow;
    c = c + k.diffuse
        * (s.matter.window * (key * 5.0 * s.lit)
            + s.matter.coals * (sat(s.n.y) * 1.1 * s.open * s.coals)
            + v3(0.10, 0.10, 0.12) * s.open);
    if let Some(fire) = s.matter.heat {
        // Yellow at its heart, red where it cools.
        c = c + (fire * s.heat + v3(1.0, 0.62, 0.16) * (s.heat.powi(4) * 0.8)) * HEAT;
    }
    c
}

/// How much of a small light at `to` (offset from here, height included) comes back to the
/// reader: broad body plus glint. Colour is the caller's.
pub fn answer(s: &Site, to: V3, reach: f32) -> f32 {
    let dist = to.len();
    let l = to * (1.0 / dist.max(1e-4));
    let k = finish(s);
    let h = (l + VIEW).unit();
    let a = (k.rough * k.rough).max(0.02);
    let nh = sat(s.n.dot(h));
    let d = a / ((nh * nh) * (a * a - 1.0) + 1.0);
    let spec = (d * d * 0.32).min(6.0) * k.f0.max_part();
    let fall = 1.0 / (1.0 + (dist / reach) * (dist / reach));
    // The cracks burn higher on each beat, however far from the heart they are.
    sat(s.n.dot(l)) * (0.05 + spec) * fall * fall * s.open + s.heat * 0.36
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
