//! A tileable patch of forged surface, computed once and looked up everywhere.

use super::math::{Dice, V2, mix, v2};
use std::sync::{Arc, Mutex, Weak};

const N: usize = 256;

/// Surface detail: a height and its slope, periodic over `N` cells.
pub struct Grain {
    cells: Vec<[f32; 3]>,
}

fn lattice(size: usize, seed: u32) -> Vec<f32> {
    let mut dice = Dice::new(seed);
    (0..size * size).map(|_| dice.roll()).collect()
}

fn octave(l: &[f32], size: usize, x: f32, y: f32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let s = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (tx, ty) = (s(x - fx), s(y - fy));
    let ix = (fx as i64).rem_euclid(size as i64) as usize;
    let iy = (fy as i64).rem_euclid(size as i64) as usize;
    let (jx, jy) = ((ix + 1) % size, (iy + 1) % size);
    mix(mix(l[iy * size + ix], l[iy * size + jx], tx), mix(l[jy * size + ix], l[jy * size + jx], tx), ty)
}

/// One copy for all who are at work, gone when the last is done.
fn kept(at: &Mutex<Weak<Grain>>, build: impl FnOnce() -> Grain) -> Arc<Grain> {
    let mut at = at.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    at.upgrade().unwrap_or_else(|| {
        let grain = Arc::new(build());
        *at = Arc::downgrade(&grain);
        grain
    })
}

impl Grain {
    fn build(seed: u32, octaves: &[(usize, f32)]) -> Grain {
        let layers: Vec<_> = octaves
            .iter()
            .enumerate()
            .map(|(i, &(size, amp))| (lattice(size, seed + i as u32 * 7919), size, amp))
            .collect();
        let total: f32 = octaves.iter().map(|o| o.1).sum();
        let mut h = vec![0.0f32; N * N];
        for y in 0..N {
            for x in 0..N {
                let mut v = 0.0;
                for (l, size, amp) in &layers {
                    let k = *size as f32 / N as f32;
                    v += amp * octave(l, *size, x as f32 * k, y as f32 * k);
                }
                h[y * N + x] = v / total;
            }
        }
        let cells = (0..N * N)
            .map(|i| {
                let (x, y) = (i % N, i / N);
                let dx = h[y * N + (x + 1) % N] - h[y * N + (x + N - 1) % N];
                let dy = h[((y + 1) % N) * N + x] - h[((y + N - 1) % N) * N + x];
                [h[i], dx * 0.5, dy * 0.5]
            })
            .collect();
        Grain { cells }
    }

    /// Broad hammer blows: soft facets a few points wide.
    pub fn hammer() -> Arc<Grain> {
        static G: Mutex<Weak<Grain>> = Mutex::new(Weak::new());
        kept(&G, || Grain::build(11, &[(16, 1.0), (32, 0.45), (64, 0.18)]))
    }

    /// Forge scale: pits and grit.
    pub fn scale() -> Arc<Grain> {
        static G: Mutex<Weak<Grain>> = Mutex::new(Weak::new());
        kept(&G, || Grain::build(29, &[(32, 0.7), (64, 0.8), (128, 0.6), (256, 0.35)]))
    }

    /// `(height 0..1, slope)` at `p`, one unit per cell, bilinear.
    pub fn at(&self, p: V2) -> (f32, V2) {
        let (fx, fy) = (p.x.floor(), p.y.floor());
        let (tx, ty) = (p.x - fx, p.y - fy);
        let ix = (fx as i64).rem_euclid(N as i64) as usize;
        let iy = (fy as i64).rem_euclid(N as i64) as usize;
        let (jx, jy) = ((ix + 1) % N, (iy + 1) % N);
        let (a, b) = (self.cells[iy * N + ix], self.cells[iy * N + jx]);
        let (c, d) = (self.cells[jy * N + ix], self.cells[jy * N + jx]);
        let m = |i: usize| mix(mix(a[i], b[i], tx), mix(c[i], d[i], tx), ty);
        (m(0), v2(m(1), m(2)))
    }
}
