//! Cuts the heart: a faceted garnet in a silver setting, traced with real refraction and
//! absorption, and writes the two light layers the app ships.
//!
//! `cargo run -p bloodshed-forge --example stone -- <out.stone> [preview.ppm]`

use bloodshed_forge::Skin;
use bloodshed_forge::smithy::light::{KEY, Site, answer, film, room, shade, to_srgb};
use bloodshed_forge::smithy::math::{V2, V3, mix, sat, step, v2, v3};
use bloodshed_forge::smithy::noise::Grain;
use bloodshed_forge::smithy::stroke::Metal;
use std::io::Write;

/// A silver vein: the points it runs through, and its girth at both ends.
type Wire = (&'static [(f32, f32)], f32, f32);

const SIZE: usize = 200;
const AA: usize = 4;
/// Garnet.
const N: f32 = 1.79;
/// Absorption a unit of depth: red passes, the rest does not.
const SIGMA: V3 = v3(1.75, 11.0, 9.0);

fn smax(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.max(b) + h * h * k * 0.25
}
fn smin(a: f32, b: f32, k: f32) -> f32 {
    -smax(-a, -b, k)
}

struct Lobe {
    c: V3,
    planes: Vec<(V3, f32)>,
}
impl Lobe {
    /// Planes that touch an ellipsoid at evenly spread points: a cut stone.
    fn cut(c: V3, r: V3, lean: f32, n: usize, twist: f32) -> Lobe {
        let mut planes = Vec::new();
        for i in 0..n {
            let y = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
            let a = i as f32 * 2.399_963 + twist;
            let q = (1.0 - y * y).sqrt();
            let u = v3(a.cos() * q, y, a.sin() * q);
            // Support of the ellipsoid in direction u.
            let d = v3(u.x * r.x, u.y * r.y, u.z * r.z).len();
            let (s, k) = lean.sin_cos();
            planes.push((v3(u.x * k - u.y * s, u.x * s + u.y * k, u.z), d));
        }
        Lobe { c, planes }
    }
    fn d(&self, p: V3) -> f32 {
        let q = p - self.c;
        let mut m = f32::NEG_INFINITY;
        for (n, d) in &self.planes {
            m = smax(m, q.dot(*n) - d, 0.018);
        }
        m
    }
}

struct Tube {
    pts: Vec<V3>,
    r: (f32, f32),
    open: bool,
}
impl Tube {
    fn d(&self, p: V3) -> f32 {
        let n = self.pts.len() - 1;
        let mut best = f32::INFINITY;
        for i in 0..n {
            let (a, b) = (self.pts[i], self.pts[i + 1]);
            let ab = b - a;
            let t = sat((p - a).dot(ab) / ab.dot(ab));
            let k = (i as f32 + t) / n as f32;
            // A swelling at the cut end, like a cuff.
            let cuff = if self.open { step(0.86, 0.93, k) * 0.022 } else { 0.0 };
            let r = mix(self.r.0, self.r.1, k) + cuff;
            best = best.min((p - (a + ab * t)).len() - r);
        }
        if self.open {
            // Cut square across, and hollow.
            let (e, f) = (self.pts[n], self.pts[n - 1]);
            let ax = (e - f).unit();
            let h = (p - e).dot(ax);
            let radial = ((p - e) - ax * h).len();
            best = best.max(h);
            if h > -0.16 {
                best = best.max(-(radial - self.r.1 * 0.62).max(-h - 0.14));
            }
        }
        best
    }
}

fn curve(p: &[V3], n: usize) -> Vec<V3> {
    let at = |i: isize| p[i.clamp(0, p.len() as isize - 1) as usize];
    let mut out = Vec::new();
    for i in 0..p.len() - 1 {
        for k in 0..n {
            let t = k as f32 / n as f32;
            let (a, b, c, d) = (at(i as isize - 1), at(i as isize), at(i as isize + 1), at(i as isize + 2));
            out.push(
                (b * 2.0
                    + (c - a) * t
                    + (a * 2.0 - b * 5.0 + c * 4.0 - d) * (t * t)
                    + (b * 3.0 - a - c * 3.0 + d) * (t * t * t))
                    * 0.5,
            );
        }
    }
    out.push(*p.last().unwrap());
    out
}

struct Heart {
    lobes: Vec<Lobe>,
    tubes: Vec<Tube>,
}
impl Heart {
    fn new() -> Heart {
        let lobes = vec![
            // Ventricles: long, leaning, the apex low on the right.
            Lobe::cut(v3(0.06, 0.12, 0.0), v3(0.49, 0.75, 0.40), -0.42, 44, 0.9),
            Lobe::cut(v3(-0.20, -0.06, 0.06), v3(0.40, 0.50, 0.36), 0.30, 30, 0.4),
            // The two auricles.
            Lobe::cut(v3(0.30, -0.34, -0.02), v3(0.27, 0.23, 0.25), 0.4, 22, 2.0),
            Lobe::cut(v3(-0.42, -0.36, -0.02), v3(0.20, 0.27, 0.22), -0.2, 22, 0.7),
        ];
        let mut h = Heart { lobes, tubes: Vec::new() };
        // Silver wires that lie on the stone and hold it.
        let wires: [Wire; 6] = [
            (&[(-0.02, -0.50), (0.02, -0.28), (0.13, 0.00), (0.21, 0.28), (0.33, 0.56), (0.36, 0.76)], 0.034, 0.012),
            (&[(0.06, -0.18), (0.24, -0.10), (0.38, 0.06), (0.48, 0.24)], 0.024, 0.006),
            (&[(0.15, 0.10), (0.05, 0.26), (0.03, 0.42), (0.10, 0.58)], 0.022, 0.006),
            (&[(0.22, 0.28), (0.34, 0.34), (0.44, 0.46)], 0.018, 0.005),
            (&[(-0.04, -0.44), (-0.24, -0.34), (-0.42, -0.16), (-0.48, 0.06), (-0.40, 0.28)], 0.030, 0.008),
            (&[(-0.40, -0.18), (-0.28, 0.00), (-0.24, 0.18), (-0.14, 0.34)], 0.020, 0.005),
        ];
        for (w, a, b) in wires {
            let flat: Vec<V3> = w.iter().map(|&(x, y)| v3(x, y, 0.0)).collect();
            let pts = curve(&flat, 10)
                .into_iter()
                .filter_map(|p| {
                    let mut z = 1.2;
                    for _ in 0..90 {
                        let d = h.gem(v3(p.x, p.y, z));
                        if d < 0.002 {
                            return Some(v3(p.x, p.y, z));
                        }
                        z -= d * 0.8;
                        if z < -0.2 {
                            break;
                        }
                    }
                    None
                })
                .collect::<Vec<_>>();
            h.tubes.push(Tube { pts, r: (a, b), open: false });
        }
        let vessel = |pts: &[V3], a: f32, b: f32| Tube { pts: curve(pts, 8), r: (a, b), open: true };
        // Aorta behind, the pulmonary trunk crossing in front of it, the vena cava at the side.
        h.tubes.push(vessel(
            &[
                v3(-0.05, -0.36, -0.02),
                v3(-0.10, -0.62, 0.02),
                v3(-0.02, -0.84, -0.02),
                v3(0.19, -0.88, -0.10),
                v3(0.32, -0.74, -0.18),
            ],
            0.165,
            0.125,
        ));
        h.tubes.push(vessel(&[v3(-0.09, -0.80, -0.02), v3(-0.13, -0.90, 0.02), v3(-0.16, -0.99, 0.05)], 0.07, 0.055));
        h.tubes.push(vessel(&[v3(0.04, -0.86, -0.04), v3(0.05, -0.93, -0.01), v3(0.06, -1.02, 0.04)], 0.06, 0.050));
        h.tubes.push(vessel(
            &[v3(0.02, -0.34, 0.22), v3(0.08, -0.54, 0.20), v3(0.24, -0.64, 0.12), v3(0.44, -0.66, 0.12)],
            0.140,
            0.105,
        ));
        h.tubes.push(vessel(&[v3(-0.40, -0.42, 0.0), v3(-0.38, -0.62, 0.02), v3(-0.36, -0.82, 0.08)], 0.115, 0.095));
        h
    }
    fn gem(&self, p: V3) -> f32 {
        let mut d = f32::INFINITY;
        for l in &self.lobes {
            // Distance to the lobe's ball first; most points are nowhere near.
            d = if d == f32::INFINITY { l.d(p) } else { smin(d, l.d(p), 0.05) };
        }
        d
    }
    fn silver(&self, p: V3) -> f32 {
        self.tubes.iter().map(|t| t.d(p)).fold(f32::INFINITY, |a, b| smin(a, b, 0.02))
    }
}

fn normal(f: impl Fn(V3) -> f32, p: V3) -> V3 {
    let e = 0.0025;
    v3(
        f(v3(p.x + e, p.y, p.z)) - f(v3(p.x - e, p.y, p.z)),
        f(v3(p.x, p.y + e, p.z)) - f(v3(p.x, p.y - e, p.z)),
        f(v3(p.x, p.y, p.z + e)) - f(v3(p.x, p.y, p.z - e)),
    )
    .unit()
}

/// The window is glazed in small diamonds; close up, the stone shows the lead between them.
fn leading(d: V3) -> f32 {
    let z = d.dot(KEY);
    if z < 0.05 {
        return 1.0;
    }
    let (u, v) = (d.dot(KEY.cross(v3(0.0, -1.0, 0.0)).unit()) / z, d.y / z);
    let bar = |x: f32| {
        let x = x * 4.6;
        step(0.10, 0.24, (x - x.floor() - 0.5).abs())
    };
    0.10 + 0.90 * bar(u + v * 0.62) * bar(u - v * 0.62)
}

fn schlick(c: f32) -> f32 {
    let f0 = ((N - 1.0) / (N + 1.0)).powi(2);
    f0 + (1.0 - f0) * (1.0 - c).max(0.0).powi(5)
}

fn bend(d: V3, n: V3, eta: f32) -> Option<V3> {
    let c = -d.dot(n);
    let k = 1.0 - eta * eta * (1.0 - c * c);
    (k > 0.0).then(|| (d * eta + n * (eta * c - k.sqrt())).unit())
}

/// Two layers of light: the room's, and an ember inside the stone.
type Two = (V3, V3);

fn through(h: &Heart, mut p: V3, mut d: V3, silk: &Grain) -> Two {
    let (mut own, mut ember) = (v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 0.0));
    let mut t = v3(1.0, 1.0, 1.0);
    for _ in 0..7 {
        p = p + d * 0.012;
        let mut metal = false;
        for _ in 0..90 {
            let g = -h.gem(p);
            if g < 0.0015 {
                break;
            }
            let s = g.clamp(0.004, 0.05);
            let a = v3((-SIGMA.x * s).exp(), (-SIGMA.y * s).exp(), (-SIGMA.z * s).exp());
            // The ember: a small hot place, low in the ventricle, and a haze around it.
            let e = p - v3(0.06, 0.10, -0.02);
            let r2 = e.x * e.x * 1.6 + e.y * e.y + e.z * e.z;
            let vein = silk.at(v2(p.x * 21.0 + p.z * 13.0, p.y * 21.0 - p.z * 9.0)).0;
            let hot = 24.0 * (-r2 / 0.012).exp() + 7.0 * (-r2 / 0.07).exp() * step(0.35, 0.80, vein) + 0.05;
            ember = ember + t * v3(1.0, 0.16, 0.045) * (hot * s);
            // Silk: faint inclusions that catch the window.
            let lit = step(0.55, 0.85, vein) * (0.25 + 0.75 * sat(0.5 - p.y * 0.6 - p.x * 0.5));
            own = own + t * v3(0.80, 0.10, 0.10) * ((0.03 + 0.42 * lit) * s);
            t = t * a;
            p = p + d * s;
        }
        if t.max_part() < 0.01 {
            break;
        }
        // Silver behind the stone gives a cool mirror back.
        if h.silver(p) < 0.004 {
            metal = true;
        }
        let n = -normal(|q| h.gem(q), p);
        let c = sat(-d.dot(n));
        let mirrored = d + n * (2.0 * c);
        if metal {
            t = t * 0.75;
        } else if let Some(out) = bend(d, n, N) {
            let f = schlick(sat(-out.dot(n)));
            own = own + t * room(Skin::Garnet.matter(), out, 0.10, 1.0) * (0.55 * (1.0 - f));
            t = t * f;
            if t.max_part() < 0.02 {
                break;
            }
        }
        d = mirrored.unit();
        p = p + n * 0.004;
    }
    (own, ember)
}

fn march(f: impl Fn(V3) -> f32, o: V3, d: V3, far: f32) -> Option<V3> {
    let mut t = 0.0;
    for _ in 0..160 {
        let p = o + d * t;
        let s = f(p);
        if s < 0.0012 {
            return Some(p);
        }
        t += s * 0.85;
        if t > far {
            break;
        }
    }
    None
}

fn sample(h: &Heart, p: V2, grain: (&Grain, &Grain)) -> Option<Two> {
    // A long lens.
    let eye = v3(0.0, -0.05, 9.0);
    let d = (v3(p.x, p.y, 0.0) - eye).unit();
    let o = eye + d * 7.4;
    let hit = march(|q| h.gem(q).min(h.silver(q)), o, d, 3.2)?;
    let ember_at = v3(0.06, 0.10, 0.10);
    if h.silver(hit) < h.gem(hit) {
        let n = normal(|q| h.silver(q), hit);
        let q = v2(hit.x * 30.0, hit.y * 30.0 + hit.z * 17.0);
        let (dent, slope) = grain.0.at(q * 2.6);
        let (grit, fine) = grain.1.at(q * 6.0);
        let n = v3(n.x - slope.x * 1.0 - fine.x * 0.4, n.y - slope.y * 1.0 - fine.y * 0.4, n.z).unit();
        let lit = if march(|q| h.gem(q).min(h.silver(q)), hit + n * 0.02, KEY, 1.2).is_some() { 0.12 } else { 1.0 };
        let near = |r: f32| sat(h.gem(hit + n * r).min(h.silver(hit + n * r)) / r);
        let open = (near(0.05) * near(0.12)).sqrt();
        let up = v3(0.0, 1.0, 0.0);
        let s = Site {
            heat: 0.0,
            matter: Skin::Garnet.matter(),
            n,
            t: up.cross(n).unit(),
            metal: Metal::Silver,
            open,
            lit,
            proud: (open - 0.80) * 1.3 + (dent - 0.5) * 2.2,
            grit,
            stain: dent * 1.15,
            coals: 0.7,
        };
        let red = v3(1.0, 0.035, 0.05) * (answer(&s, (ember_at - hit) * 28.0 + n * 6.0, 26.0) * 1.2);
        return Some((shade(&s) * 0.62, red));
    }
    let n = normal(|q| h.gem(q), hit);
    let c = sat(-d.dot(n));
    let f = schlick(c);
    let (own, ember) = through(h, hit - n * 0.006, bend(d, n, 1.0 / N)?, grain.0);
    // The setting shades the stone where they meet.
    let seat = mix(0.35, 1.0, sat(h.silver(hit) / 0.05));
    // Hand-polished: facets are not quite flat, so the window breaks up in them.
    let (_, w) = grain.0.at(v2(hit.x * 24.0 + 7.0, hit.y * 24.0 + hit.z * 9.0));
    let m = v3(n.x - w.x * 1.6, n.y - w.y * 1.6, n.z).unit();
    let back = d + m * (-2.0 * d.dot(m));
    let shine = room(Skin::Garnet.matter(), back, 0.06, 0.6) * (f * 0.80 * leading(back));
    Some(((own * 1.15 + shine) * seat, ember * seat))
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("where to write the stone");
    let h = Heart::new();
    let grain = (Grain::hammer(), Grain::scale());
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    let rows: Vec<std::sync::Mutex<Vec<[f32; 7]>>> = (0..SIZE).map(|_| std::sync::Mutex::new(Vec::new())).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let y = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if y >= SIZE {
                        break;
                    }
                    let mut row = Vec::with_capacity(SIZE);
                    for x in 0..SIZE {
                        let (mut a, mut b, mut n) = (v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 0.0), 0.0);
                        for k in 0..AA * AA {
                            let (i, j) = ((k % AA) as f32, (k / AA) as f32);
                            let at = |v: usize, s: f32| ((v as f32 + (s + 0.5) / AA as f32) / SIZE as f32 - 0.5) * 2.24;
                            if let Some((l, e)) = sample(&h, v2(at(x, i), at(y, j) - 0.10), (&grain.0, &grain.1)) {
                                a = a + film(l);
                                b = b + v3(e.x / (1.0 + e.x), e.y / (1.0 + e.y), e.z / (1.0 + e.z));
                                n += 1.0;
                            }
                        }
                        let k = 1.0 / f32::max(n, 1.0);
                        row.push([a.x * k, a.y * k, a.z * k, n / (AA * AA) as f32, b.x * k, b.y * k, b.z * k]);
                    }
                    *rows[y].lock().unwrap() = row;
                }
            });
        }
    });
    let px: Vec<[f32; 7]> = rows.into_iter().flat_map(|r| r.into_inner().unwrap()).collect();
    let q = |v: f32| (to_srgb(v) * 255.0 + 0.5) as u8;
    // Room light with coverage, then ember light, both sRGB-coded.
    let mut bytes = Vec::with_capacity(SIZE * SIZE * 7);
    for p in &px {
        bytes.extend([q(p[0]), q(p[1]), q(p[2]), (p[3] * 255.0 + 0.5) as u8]);
    }
    for p in &px {
        bytes.extend([q(p[4]), q(p[5]), q(p[6])]);
    }
    std::fs::write(&out, bytes).expect("write the stone");
    if let Some(path) = args.next() {
        let mut f = std::io::BufWriter::new(std::fs::File::create(path).expect("preview"));
        writeln!(f, "P6 {} {} 255", SIZE * 3, SIZE).unwrap();
        for y in 0..SIZE {
            for beat in [0.0, 0.35, 1.0] {
                for p in &px[y * SIZE..(y + 1) * SIZE] {
                    let c = |i: usize| p[i] + p[i + 4] * (0.06 + beat * 0.9);
                    let bg = 0.012 * (1.0 - p[3]);
                    f.write_all(&[q(c(0) * p[3] + bg), q(c(1) * p[3] + bg), q(c(2) * p[3] + bg)]).unwrap();
                }
            }
        }
    }
}
