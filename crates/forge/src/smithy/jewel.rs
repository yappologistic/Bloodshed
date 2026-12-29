//! A cut stone: a mesh of irregular facets in front, a deeper and finer one behind, and light
//! that goes in through one, turns on the other and comes out again.

use super::light::room;
use super::math::{Dice, V2, V3, mix, sat, v2, v3};
use crate::Skin;

/// How much of each colour a unit of depth leaves.
const SIGMA: V3 = v3(0.85, 8.5, 7.0);
const N: f32 = 1.79;
/// Where the ember lies.
const EMBER: V3 = v3(0.04, 0.42, -0.12);

struct Facet {
    a: V2,
    b: V2,
    c: V2,
    /// Height at `a`, and how it changes with x and y.
    z: f32,
    slope: V2,
    n: V3,
}

impl Facet {
    fn height(&self, p: V2) -> f32 {
        self.z + (p - self.a).dot(self.slope)
    }
    fn holds(&self, p: V2) -> bool {
        let side = |a: V2, b: V2| (b - a).perp().dot(p - a);
        let (x, y, z) = (side(self.a, self.b), side(self.b, self.c), side(self.c, self.a));
        (x >= 0.0 && y >= 0.0 && z >= 0.0) || (x <= 0.0 && y <= 0.0 && z <= 0.0)
    }
}

/// Joins points into triangles, none of whose circles holds another point.
fn triangles(points: &[V2]) -> Vec<[usize; 3]> {
    let mut all = points.to_vec();
    let n = all.len();
    all.extend([v2(-40.0, -30.0), v2(40.0, -30.0), v2(0.0, 50.0)]);
    let mut tris = vec![[n, n + 1, n + 2]];
    for i in 0..n {
        let p = all[i];
        let mut rim: Vec<(usize, usize)> = Vec::new();
        tris.retain(|t| {
            let (a, b, c) = (all[t[0]], all[t[1]], all[t[2]]);
            let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
            let (aa, bb, cc) = (a.dot(a), b.dot(b), c.dot(c));
            let o = v2(
                (aa * (b.y - c.y) + bb * (c.y - a.y) + cc * (a.y - b.y)) / d,
                (aa * (c.x - b.x) + bb * (a.x - c.x) + cc * (b.x - a.x)) / d,
            );
            if (p - o).dot(p - o) >= (a - o).dot(a - o) {
                return true;
            }
            for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                match rim.iter().position(|&e| e == (v, u) || e == (u, v)) {
                    Some(k) => {
                        rim.swap_remove(k);
                    }
                    None => rim.push((u, v)),
                }
            }
            false
        });
        tris.extend(rim.into_iter().map(|(u, v)| [u, v, i]));
    }
    tris.retain(|t| t.iter().all(|&k| k < n));
    tris
}

/// A stone cut to an outline.
pub struct Jewel {
    outline: Vec<V2>,
    front: Vec<Facet>,
    back: Vec<Facet>,
}

impl Jewel {
    /// `outline` is a closed path, about 2 units across. `seed` decides the cut.
    pub fn cut(outline: Vec<V2>, seed: u32) -> Jewel {
        let mut dice = Dice::new(seed);
        let mut j = Jewel { outline, front: Vec::new(), back: Vec::new() };
        j.front = j.mesh(&mut dice, 0.23, 0.40, 1.0);
        j.back = j.mesh(&mut dice, 0.17, 0.62, -1.0);
        j
    }

    /// Distance to the outline, positive inside.
    pub fn depth(&self, p: V2) -> f32 {
        let (mut best, mut inside) = (f32::INFINITY, false);
        let n = self.outline.len();
        for i in 0..n {
            let (a, b) = (self.outline[i], self.outline[(i + 1) % n]);
            let ab = b - a;
            let t = sat((p - a).dot(ab) / ab.dot(ab).max(1e-9));
            best = best.min((p - (a + ab * t)).len());
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * ab.x {
                inside = !inside;
            }
        }
        if inside { best } else { -best }
    }

    fn mesh(&self, dice: &mut Dice, gap: f32, tall: f32, side: f32) -> Vec<Facet> {
        let n = self.outline.len();
        let every = (n as f32 / 30.0).max(1.0);
        let mut pts: Vec<V2> = (0..30).map(|i| self.outline[((i as f32 * every) as usize).min(n - 1)] * 1.02).collect();
        // Uneven on purpose: large calm shards, small bright splinters.
        let mut tries = 0;
        while tries < 900 && pts.len() < 90 {
            tries += 1;
            let p = v2(dice.between(-1.05, 1.05), dice.between(-1.05, 1.05));
            let d = self.depth(p);
            if d < 0.05 {
                continue;
            }
            let near = gap * mix(0.62, 1.55, sat(d * 1.9)) * dice.between(0.7, 1.35);
            if pts.iter().all(|q| (*q - p).len() > near) {
                pts.push(p);
            }
        }
        let high: Vec<f32> = pts
            .iter()
            .map(|&p| {
                let d = sat(self.depth(p).max(0.0) / 0.42);
                side * tall * ((1.0 - (1.0 - d) * (1.0 - d)) + dice.between(-0.16, 0.16) * d)
            })
            .collect();
        triangles(&pts)
            .into_iter()
            .map(|t| {
                let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
                let (za, zb, zc) = (high[t[0]], high[t[1]], high[t[2]]);
                let (u, v) = (v3(b.x - a.x, b.y - a.y, zb - za), v3(c.x - a.x, c.y - a.y, zc - za));
                let m = u.cross(v);
                let slope = v2(-m.x / m.z, -m.y / m.z);
                Facet { a, b, c, z: za, slope, n: v3(-slope.x, -slope.y, 1.0).unit() }
            })
            .collect()
    }

    fn at(mesh: &[Facet], p: V2) -> Option<&Facet> {
        mesh.iter().find(|f| f.holds(p))
    }

    /// Where a ray from `o` along `d` meets a mesh. `None` when it leaves by the side.
    fn meet(mesh: &[Facet], o: V3, d: V3) -> Option<(V3, &Facet)> {
        let toward = if d.z < 0.0 { -1.0 } else { 1.0 };
        let (mut lo, mut hi) = (0.0f32, 1.6f32);
        // The gap to the surface only closes along the way: halve it.
        for _ in 0..13 {
            let m = 0.5 * (lo + hi);
            let p = o + d * m;
            let through = Jewel::at(mesh, v2(p.x, p.y)).is_none_or(|f| (p.z - f.height(v2(p.x, p.y))) * toward >= 0.0);
            if through { hi = m } else { lo = m }
        }
        let p = o + d * lo;
        Jewel::at(mesh, v2(p.x, p.y)).map(|f| (p, f))
    }

    /// Light coming to the eye at `p`: the room's, and that of an ember in the middle.
    pub fn shade(&self, p: V2) -> (V3, V3) {
        let none = v3(0.0, 0.0, 0.0);
        let Some(f) = Jewel::at(&self.front, p) else { return (none, none) };
        let eye = v3(0.0, 0.0, -1.0);
        let c = sat(f.n.z);
        let fresnel = 0.08 + 0.92 * (1.0 - c).powi(5);
        let m = Skin::Garnet.matter();
        let mut own = room(m, eye + f.n * (2.0 * c), 0.30, 0.7) * (fresnel * 0.55) * v3(1.0, 0.50, 0.55);
        let mut ember = none;
        let mut left = v3(1.0, 1.0, 1.0) * (1.0 - fresnel);
        let mut o = v3(p.x, p.y, f.height(p) - 0.004);
        let Some(mut d) = bend(eye, f.n, 1.0 / N) else { return (own, ember) };
        for turn in 0..5 {
            let down = d.z < 0.0;
            let hit = Jewel::meet(if down { &self.back } else { &self.front }, o, d);
            let far = hit.as_ref().map_or(0.5, |(q, _)| (*q - o).len());
            left = left * v3((-SIGMA.x * far).exp(), (-SIGMA.y * far).exp(), (-SIGMA.z * far).exp());
            let Some((q, g)) = hit else { break };
            let n = if down { g.n } else { -g.n };
            if down {
                // An ember low in the stone. The back facets are what shows it, each in its own
                // measure, so the glow is broken up as the cut is.
                let to = v3(EMBER.x - q.x, EMBER.y - q.y, EMBER.z - q.z);
                let near = 1.0 / (1.0 + to.dot(to) * 9.0);
                let faces = sat(n.dot(to.unit()));
                ember = ember + left * v3(1.0, 0.032, 0.022) * (near * near * faces.powi(3) * 7.0);
            }
            let c = sat(-d.dot(n));
            if let Some(out) = bend(d, n, N) {
                let f0 = 0.08 + 0.92 * (1.0 - sat(-out.dot(n))).powi(5);
                // Out through the back there is only the dark setting.
                let seen = if down { v3(0.012, 0.012, 0.014) } else { room(m, out, 0.07, 1.0) };
                own = own + left * seen * (1.0 - f0);
                left = left * f0;
            }
            if left.max_part() < 0.02 || turn == 4 {
                break;
            }
            d = (d + n * (2.0 * c)).unit();
            o = q + d * 0.004;
        }
        (own, ember)
    }
}

/// The direction light takes through a surface, unless it is thrown back.
pub fn bend(d: V3, n: V3, eta: f32) -> Option<V3> {
    let c = -d.dot(n);
    let k = 1.0 - eta * eta * (1.0 - c * c);
    (k > 0.0).then(|| (d * eta + n * (eta * c - k.sqrt())).unit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_covers_its_outline_with_uneven_facets() {
        let round: Vec<V2> =
            (0..90).map(|i| i as f32 / 90.0 * std::f32::consts::TAU).map(|a| v2(a.cos(), a.sin())).collect();
        let j = Jewel::cut(round, 7);
        let mut area: Vec<f32> = j.front.iter().map(|f| ((f.b - f.a).perp().dot(f.c - f.a) * 0.5).abs()).collect();
        area.sort_by(f32::total_cmp);
        assert!(area.len() > 30, "{} facets", area.len());
        let (small, large) = (area[area.len() / 10], area[area.len() * 9 / 10]);
        // An even mesh stays under 1.5.
        assert!(large > 2.5 * small, "too even: {small} to {large}");
        for i in 0..400 {
            let a = i as f32 * 2.4;
            let p = v2(a.cos(), a.sin()) * ((i as f32 / 400.0).sqrt() * 0.97);
            assert!(Jewel::at(&j.front, p).is_some() && Jewel::at(&j.back, p).is_some(), "hole at {p:?}");
        }
    }
}
