//! Swept strokes: what a smith would draw before lighting the fire.

use super::math::{V2, mix, sat, v2};

/// Cross-section of a stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Section {
    /// A drawn rod.
    Round,
    /// Two planes meeting at a ridge: blades, spires and claws.
    Blade,
    /// A bar with a crowned face and broad chamfers.
    Bar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metal {
    Iron,
    Silver,
    Garnet,
    /// Old gold, for the smallest details only.
    Gold,
    /// Red sinew, wet. Grows out of the iron in one or two places.
    Flesh,
}

/// One point on a stroke: where, how thick, how high above the ground plane. All in points.
#[derive(Clone, Copy, Debug)]
pub struct Knot {
    pub p: V2,
    pub r: f32,
    pub z: f32,
}

#[derive(Clone, Debug)]
pub struct Stroke {
    pub knots: Vec<Knot>,
    pub section: Section,
    pub metal: Metal,
    /// Height of the section relative to its radius.
    pub lift: f32,
    /// How far this stroke melts into what is already there, in points.
    pub weld: f32,
}

/// A cubic Bézier.
#[derive(Clone, Copy, Debug)]
pub struct Arc4(pub V2, pub V2, pub V2, pub V2);

impl Arc4 {
    pub fn at(&self, t: f32) -> V2 {
        let u = 1.0 - t;
        self.0 * (u * u * u) + self.1 * (3.0 * u * u * t) + self.2 * (3.0 * u * t * t) + self.3 * (t * t * t)
    }
    pub fn heading(&self, t: f32) -> V2 {
        let u = 1.0 - t;
        ((self.1 - self.0) * (u * u) + (self.2 - self.1) * (2.0 * u * t) + (self.3 - self.2) * (t * t)).unit()
    }
    pub fn path(&self, n: usize) -> Vec<V2> {
        (0..=n).map(|i| self.at(i as f32 / n as f32)).collect()
    }
}

/// A smooth path through points.
pub fn through(points: &[V2], per: usize) -> Vec<V2> {
    let n = points.len();
    if n < 3 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(n * per);
    for i in 0..n - 1 {
        let p1 = points[i];
        let p2 = points[i + 1];
        let p0 = if i == 0 { p1 + (p1 - p2) } else { points[i - 1] };
        let p3 = if i + 2 < n { points[i + 2] } else { p2 + (p2 - p1) };
        for k in 0..per {
            let t = k as f32 / per as f32;
            let (t2, t3) = (t * t, t * t * t);
            out.push(
                (p1 * 2.0
                    + (p2 - p0) * t
                    + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2
                    + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * t3)
                    * 0.5,
            );
        }
    }
    out.push(points[n - 1]);
    out
}

impl Stroke {
    pub fn new(section: Section, metal: Metal) -> Stroke {
        Stroke { knots: Vec::new(), section, metal, lift: 1.0, weld: 0.0 }
    }
    pub fn lift(mut self, k: f32) -> Stroke {
        self.lift = k;
        self
    }
    pub fn weld(mut self, k: f32) -> Stroke {
        self.weld = k;
        self
    }
    /// Follows `path`, asking `r(t)` for radius and `z(t)` for elevation, `t` being arc length 0..1.
    pub fn along(mut self, path: &[V2], r: impl Fn(f32) -> f32, z: impl Fn(f32) -> f32) -> Stroke {
        let total: f32 = path.windows(2).map(|w| (w[1] - w[0]).len()).sum();
        let mut run = 0.0;
        for (i, &p) in path.iter().enumerate() {
            if i > 0 {
                run += (p - path[i - 1]).len();
            }
            let t = sat(run / total.max(1e-6));
            self.knots.push(Knot { p, r: r(t).max(0.0), z: z(t) });
        }
        self
    }
    /// Moves every point of the stroke.
    pub fn mapped(&self, f: impl Fn(V2) -> V2) -> Stroke {
        let mut s = self.clone();
        for k in &mut s.knots {
            k.p = f(k.p);
        }
        s
    }
}

/// A thorn: broad, concave root, hooked tip. `root` sits on the parent's axis, `dir` points out,
/// `lean` bends the tip sideways.
pub fn thorn(root: V2, dir: V2, len: f32, base: f32, lean: f32, z: f32, metal: Metal) -> Stroke {
    let d = dir.unit();
    let side = d.perp() * (lean * len);
    let curve = Arc4(root, root + d * (len * 0.42), root + d * (len * 0.74) + side * 0.22, root + d * len + side);
    Stroke::new(Section::Blade, metal).lift(0.95).weld(base * 0.5).along(
        &curve.path(14),
        move |t| base * (1.0 - t).powf(1.75) + 0.10 * (1.0 - t),
        move |t| z * (1.0 - 0.35 * t),
    )
}

/// A blade that starts and ends at nothing, fattest at `belly`.
pub fn leaf(curve: Arc4, r: f32, belly: f32, z: f32, metal: Metal) -> Stroke {
    Stroke::new(Section::Blade, metal).lift(0.85).along(
        &curve.path(28),
        move |t| {
            let k = if t < belly { t / belly } else { (1.0 - t) / (1.0 - belly) };
            r * mix(k * k * (3.0 - 2.0 * k), k, 0.35)
        },
        move |_| z,
    )
}

pub fn line(a: V2, b: V2, n: usize) -> Vec<V2> {
    (0..=n).map(|i| v2(mix(a.x, b.x, i as f32 / n as f32), mix(a.y, b.y, i as f32 / n as f32))).collect()
}

/// A round boss: one point, swept nowhere.
pub fn boss(c: V2, r: f32, z: f32, lift: f32, metal: Metal) -> Stroke {
    let e = v2(0.01, 0.0);
    Stroke::new(Section::Round, metal).lift(lift).along(&[c - e, c + e], move |_| r, move |_| z)
}
