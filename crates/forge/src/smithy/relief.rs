//! Hammers strokes into a relief and lights it.

use super::light::{self, KEY, Site};
use super::math::{V2, V3, mix, sat, step, v2, v3};
use super::noise::Grain;
use super::stroke::{Metal, Section, Stroke};

/// A finished picture: straight-alpha sRGB, rows from the top, plus the map a shader needs to
/// relight it.
pub struct Plate {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    /// One byte a pixel, sRGB-coded: how strongly this point answers the [`Lamp`].
    pub answer: Vec<u8>,
}

/// A red lamp inside the ornament, whose light can be turned up and down later.
#[derive(Clone, Copy, Debug)]
pub struct Lamp {
    pub at: V2,
    pub z: f32,
    pub reach: f32,
}

#[derive(Clone, Copy)]
struct Cell {
    h: f32,
    n: V3,
    t: V2,
    /// Along the bar and across it, in points: tool marks follow these.
    run: V2,
    metal: Metal,
}
const EMPTY: Cell =
    Cell { h: f32::NEG_INFINITY, n: v3(0.0, 0.0, 1.0), t: v2(1.0, 0.0), run: v2(0.0, 0.0), metal: Metal::Iron };

/// A piece of the picture, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

/// Everything about a job except the strokes. Other lengths in points.
#[derive(Clone, Copy, Debug)]
pub struct Bench {
    /// What to make. Pieces of one drawing join without a seam.
    pub cut: Cut,
    /// Device pixels a point.
    pub scale: f32,
    pub lamp: Lamp,
    /// Soft shadow the metal drops on whatever is behind the window, 0..1.
    pub shadow: f32,
    pub threads: usize,
}

fn section(kind: Section, q: f32) -> (f32, f32) {
    // (height, slope magnitude) of a unit section at q = distance / radius.
    match kind {
        Section::Round => {
            let c = (1.0 - q * q).max(0.0).sqrt();
            (c, q / c.max(0.18))
        }
        Section::Blade => {
            // A ridge, very slightly hollow-ground.
            let ridge = step(0.0, 0.12, q);
            (0.92 * (1.0 - q) * (1.0 - 0.18 * q), (0.80 + 0.35 * q) * ridge)
        }
        Section::Bar => {
            if q < 0.42 {
                (0.72 - 0.05 * q * q, 0.10 * q)
            } else {
                let k = (q - 0.42) / 0.58;
                (0.711 * (1.0 - k * k * 0.95), 1.1 * step(0.0, 0.10, k) + 0.6 * k)
            }
        }
    }
}

struct Band {
    y0: usize,
    cells: Vec<Cell>,
}

fn hammer(strokes: &[Stroke], s: f32, o: V2, w: usize, y0: usize, y1: usize) -> Band {
    let mut cells = vec![EMPTY; w * (y1 - y0)];
    // One stroke at a time in its own layer row by row, so a stroke's own segments join without
    // seams and its weld is against what came before it.
    let mut own: Vec<Cell> = Vec::new();
    for st in strokes {
        let (mut lo, mut hi) = (v2(1e9, 1e9), v2(-1e9, -1e9));
        for k in &st.knots {
            lo = v2(lo.x.min(k.p.x - k.r - o.x), lo.y.min(k.p.y - k.r - o.y));
            hi = v2(hi.x.max(k.p.x + k.r - o.x), hi.y.max(k.p.y + k.r - o.y));
        }
        let bx0 = ((lo.x * s).floor().max(0.0) as usize).min(w);
        let bx1 = ((hi.x * s).ceil().max(0.0) as usize + 1).min(w);
        let by0 = ((lo.y * s).floor().max(0.0) as usize).clamp(y0, y1);
        let by1 = ((hi.y * s).ceil().max(0.0) as usize + 1).clamp(y0, y1);
        if bx0 >= bx1 || by0 >= by1 {
            continue;
        }
        let (bw, bh) = (bx1 - bx0, by1 - by0);
        own.clear();
        own.resize(bw * bh, EMPTY);
        // Every bar was worked on its own: start its marks somewhere else.
        let mut gone = st.knots[0].p.x * 7.31 + st.knots[0].p.y * 3.17;
        for pair in st.knots.windows(2) {
            let (mut a, mut b) = (pair[0], pair[1]);
            a.p = a.p - o;
            b.p = b.p - o;
            let rm = a.r.max(b.r) + 0.5 / s;
            let sx0 = (((a.p.x.min(b.p.x) - rm) * s).floor().max(bx0 as f32) as usize).max(bx0);
            let sx1 = (((a.p.x.max(b.p.x) + rm) * s).ceil().max(0.0) as usize + 1).min(bx1);
            let sy0 = (((a.p.y.min(b.p.y) - rm) * s).floor().max(by0 as f32) as usize).max(by0);
            let sy1 = (((a.p.y.max(b.p.y) + rm) * s).ceil().max(0.0) as usize + 1).min(by1);
            let ab = b.p - a.p;
            let len2 = ab.dot(ab).max(1e-9);
            let dir = ab.unit();
            let start = gone;
            gone += len2.sqrt();
            for y in sy0..sy1 {
                for x in sx0..sx1 {
                    let p = v2((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
                    let t = sat((p - a.p).dot(ab) / len2);
                    let c = a.p + ab * t;
                    let r = mix(a.r, b.r, t);
                    let off = p - c;
                    let d = off.len();
                    if d >= r || r < 1e-3 {
                        continue;
                    }
                    let (k, slope) = section(st.section, d / r);
                    let h = mix(a.z, b.z, t) + k * r * st.lift;
                    let o = &mut own[(y - by0) * bw + x - bx0];
                    if h > o.h {
                        let out = off * (1.0 / d.max(1e-6));
                        let g = slope * st.lift;
                        // A taper leans the surface towards the tip.
                        let run = dir * ((a.r - b.r) / len2.sqrt() * k);
                        *o = Cell {
                            h,
                            n: v3(out.x * g + run.x, out.y * g + run.y, 1.0).unit(),
                            t: dir,
                            run: v2(start + t * len2.sqrt(), off.dot(dir.perp())),
                            metal: st.metal,
                        };
                    }
                }
            }
        }
        for y in 0..bh {
            for x in 0..bw {
                let n = own[y * bw + x];
                if n.h == f32::NEG_INFINITY {
                    continue;
                }
                let c = &mut cells[(y + by0 - y0) * w + x + bx0];
                if c.h == f32::NEG_INFINITY {
                    *c = n;
                } else if st.weld > 0.0 && (n.h - c.h).abs() < st.weld {
                    let k = sat(0.5 + 0.5 * (n.h - c.h) / st.weld);
                    let nn = (c.n * (1.0 - k) + n.n * k).unit();
                    let h = mix(c.h, n.h, k) + st.weld * k * (1.0 - k) * 0.5;
                    *c = Cell {
                        h,
                        n: nn,
                        t: if k > 0.5 { n.t } else { c.t },
                        run: if k > 0.5 { n.run } else { c.run },
                        metal: if k > 0.5 { n.metal } else { c.metal },
                    };
                } else if n.h > c.h {
                    *c = n;
                }
            }
        }
    }
    Band { y0, cells }
}

/// A cheap wide blur of height (clamped to the ground), for joints and proud edges. Works at a
/// quarter of the resolution.
struct Soft {
    w: usize,
    h: usize,
    k: usize,
    v: Vec<f32>,
}
impl Soft {
    fn new(src: &[Cell], w: usize, h: usize, k: usize, radius: usize, f: impl Fn(&Cell) -> f32) -> Soft {
        let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
        let mut v = vec![0.0f32; sw * sh];
        for (y, row) in v.chunks_mut(sw).enumerate() {
            for (x, o) in row.iter_mut().enumerate() {
                let (mut sum, mut n) = (0.0, 0.0);
                for yy in (y * k..((y + 1) * k).min(h)).step_by(2.min(k)) {
                    for xx in (x * k..((x + 1) * k).min(w)).step_by(2.min(k)) {
                        sum += f(&src[yy * w + xx]);
                        n += 1.0;
                    }
                }
                *o = sum / n;
            }
        }
        for _ in 0..2 {
            v = blur_x(&v, sw, radius);
            v = blur_y(&v, sw, sh, radius);
        }
        Soft { w: sw, h: sh, k, v }
    }
    fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = ((x / self.k as f32 - 0.5).max(0.0), (y / self.k as f32 - 0.5).max(0.0));
        let (ix, iy) = ((x as usize).min(self.w - 1), (y as usize).min(self.h - 1));
        let (jx, jy) = ((ix + 1).min(self.w - 1), (iy + 1).min(self.h - 1));
        let (tx, ty) = (sat(x - ix as f32), sat(y - iy as f32));
        let g = |x: usize, y: usize| self.v[y * self.w + x];
        mix(mix(g(ix, iy), g(jx, iy), tx), mix(g(ix, jy), g(jx, jy), tx), ty)
    }
}
fn blur_x(v: &[f32], w: usize, r: usize) -> Vec<f32> {
    let mut out = vec![0.0; v.len()];
    let n = (2 * r + 1) as f32;
    for (row, o) in v.chunks(w).zip(out.chunks_mut(w)) {
        let at = |i: isize| if i < 0 || i >= w as isize { 0.0 } else { row[i as usize] };
        let mut sum: f32 = (-(r as isize)..=r as isize).map(at).sum();
        for (x, o) in o.iter_mut().enumerate() {
            *o = sum / n;
            sum += at(x as isize + r as isize + 1) - at(x as isize - r as isize);
        }
    }
    out
}
fn blur_y(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut out = vec![0.0; v.len()];
    let n = (2 * r + 1) as f32;
    let mut sum = vec![0.0f32; w];
    for y in 0..=r.min(h - 1) {
        for x in 0..w {
            sum[x] += v[y * w + x];
        }
    }
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] = sum[x] / n;
            if y + r + 1 < h {
                sum[x] += v[(y + r + 1) * w + x];
            }
            if y >= r {
                sum[x] -= v[(y - r) * w + x];
            }
        }
    }
    out
}

/// Runs `f` over `n` jobs on up to `threads` threads, keeping order.
fn spread<T: Send>(n: usize, threads: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    if threads <= 1 {
        return (0..n).map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<Option<T>> = (0..n).map(|_| None).collect();
    let slots: Vec<std::sync::Mutex<&mut Option<T>>> = out.iter_mut().map(std::sync::Mutex::new).collect();
    std::thread::scope(|sc| {
        for _ in 0..threads.min(n) {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    let v = f(i);
                    **slots[i].lock().unwrap() = Some(v);
                }
            });
        }
    });
    drop(slots);
    out.into_iter().map(|v| v.unwrap()).collect()
}

/// Forges and lights `strokes`, later ones over earlier ones where they are higher.
pub fn forge(bench: &Bench, strokes: &[Stroke]) -> Plate {
    // Work at three to four samples a point, whatever the screen has.
    let ss = (3.0 / bench.scale).ceil().max(1.0) as usize;
    let s = bench.scale * ss as f32;
    // Neighbours outside the cut still shade it.
    let pad = (7.0 * bench.scale).ceil() as usize;
    let (cw, ch) = (bench.cut.w, bench.cut.h);
    let (ow, oh) = (cw + 2 * pad, ch + 2 * pad);
    let origin = v2((bench.cut.x as f32 - pad as f32) / bench.scale, (bench.cut.y as f32 - pad as f32) / bench.scale);
    let (w, h) = (ow * ss, oh * ss);
    let rows = 64 * ss;
    let bands =
        spread(oh.div_ceil(64), bench.threads, |i| hammer(strokes, s, origin, w, i * rows, ((i + 1) * rows).min(h)));
    let mut cells = Vec::with_capacity(w * h);
    for b in bands {
        debug_assert_eq!(b.y0 * w, cells.len());
        cells.extend(b.cells);
    }
    let ground = |c: &Cell| if c.h > 0.0 { c.h } else { 0.0 };
    let near = Soft::new(&cells, w, h, 2, (0.55 * s / 2.0).round().max(1.0) as usize, ground);
    let wide = Soft::new(&cells, w, h, 4, (2.2 * s / 4.0).round().max(1.0) as usize, ground);
    let drop =
        Soft::new(&cells, w, h, 4, (2.6 * s / 4.0).round().max(1.0) as usize, |c| if c.h > 0.0 { 1.0 } else { 0.0 });
    let (hammered, scale) = (Grain::hammer(), Grain::scale());
    let lamp = bench.lamp;

    let lit = |x: usize, y: usize| -> (V3, f32) {
        let c = cells[y * w + x];
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let p = v2(fx / s, fy / s) + origin;
        // Hammer blows are longer than they are wide; the file ran along the bar.
        let across = c.t.perp();
        let along = |g: V2, k: V2| c.t * (g.x * k.x) + across * (g.y * k.y);
        let (blow, file) = (v2(1.5, 2.2), v2(0.9, 15.0));
        let (dent, g) = hammered.at(v2(c.run.x * blow.x, c.run.y * blow.y));
        let dslope = along(g, blow * (1.0 / 2.2));
        let (grit, g) = scale.at(v2(c.run.x * file.x, c.run.y * file.y));
        let gslope = along(g, file * (1.0 / 15.0));
        let (stain, _) = hammered.at(p * 0.55 + v2(91.0, 17.0));
        let (dk, gk) = match c.metal {
            Metal::Iron => (3.0, 0.85),
            Metal::Silver | Metal::Gold => (1.1, 0.45),
            Metal::Flesh => (1.6, 1.3),
            Metal::Garnet => (0.0, 0.0),
        };
        let n = v3(c.n.x - dslope.x * dk - gslope.x * gk, c.n.y - dslope.y * dk - gslope.y * gk, c.n.z).unit();
        // Shadow of taller metal between here and the window.
        let mut shade = 1.0f32;
        let slope = KEY.z / (KEY.x * KEY.x + KEY.y * KEY.y).sqrt();
        let dir = v2(KEY.x, KEY.y).unit();
        for i in 1..=10 {
            let far = 0.45 * i as f32 * (1.0 + 0.08 * i as f32);
            let (sx, sy) = (fx + dir.x * far * s, fy + dir.y * far * s);
            if sx < 0.0 || sy < 0.0 || sx >= w as f32 || sy >= h as f32 {
                break;
            }
            let o = ground(&cells[sy as usize * w + sx as usize]);
            shade = shade.min(1.0 - sat((o - (c.h + far * slope)) / (0.35 + 0.14 * far)));
        }
        let (a, b) = (near.at(fx, fy), wide.at(fx, fy));
        let open = sat(1.0 - (b - c.h).max(0.0) * 0.55 - (a - c.h).max(0.0) * 0.9);
        let site = Site {
            n,
            t: v3(c.t.x, c.t.y, 0.0),
            metal: c.metal,
            open,
            lit: shade,
            proud: (c.h - a) * 2.1 + (dent - 0.5) * 0.42 - 0.12,
            grit,
            stain,
            coals: step(0.40, 0.72, hammered.at(p * 0.30 + v2(33.0, 140.0)).0),
        };
        let to = v3(lamp.at.x - p.x, lamp.at.y - p.y, lamp.z - c.h);
        (light::shade(&site), light::answer(&site, to, lamp.reach))
    };

    let rows = spread(ch, bench.threads, |cy| {
        let oy = cy + pad;
        let mut px = vec![0u8; cw * 4];
        let mut an = vec![0u8; cw];
        for cx in 0..cw {
            let ox = cx + pad;
            let (mut c, mut cover, mut ans) = (v3(0.0, 0.0, 0.0), 0.0f32, 0.0f32);
            for y in oy * ss..(oy + 1) * ss {
                for x in ox * ss..(ox + 1) * ss {
                    if cells[y * w + x].h > f32::NEG_INFINITY {
                        let (l, a) = lit(x, y);
                        // Average after the film: a lone glint must not eat its neighbours.
                        c = c + light::film(l);
                        ans += a;
                        cover += 1.0;
                    }
                }
            }
            let all = (ss * ss) as f32;
            let k = 1.0 / cover.max(1.0);
            let a = cover / all;
            // The shadow falls away from the window.
            let (fx, fy) = (((ox * ss) as f32) + 0.5, ((oy * ss) as f32) + 0.5);
            let sh = sat(drop.at((fx - 1.6 * s).max(0.0), (fy - 2.6 * s).max(0.0)) * 1.5) * bench.shadow;
            let out = a + sh * (1.0 - a);
            if out > 0.0 {
                let c = c * (k * a / out);
                let q = |v: f32| (light::to_srgb(v) * 255.0 + 0.5) as u8;
                px[cx * 4..cx * 4 + 4].copy_from_slice(&[q(c.x), q(c.y), q(c.z), (out * 255.0 + 0.5) as u8]);
            }
            an[cx] = (light::to_srgb(ans * k * a) * 255.0 + 0.5) as u8;
        }
        (px, an)
    });
    let mut plate = Plate {
        w: cw as u32,
        h: ch as u32,
        rgba: Vec::with_capacity(cw * ch * 4),
        answer: Vec::with_capacity(cw * ch),
    };
    for (px, an) in rows {
        plate.rgba.extend(px);
        plate.answer.extend(an);
    }
    plate
}
