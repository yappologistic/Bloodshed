//! Forged pictures and where they are kept. A picture lives on the GPU while the window is
//! shown; what stays in memory is a packed copy, lossless and quick to open, from which it comes
//! back. While the window is hidden only the packed copy is left.

use rune::Pixels;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

static RESTING: AtomicBool = AtomicBool::new(false);
/// Every picture there is. Its lock also orders a picture that is just finished against a window
/// that is just being hidden.
static ALL: Mutex<Vec<Weak<Kept>>> = Mutex::new(Vec::new());

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Lets go of every open picture. Call it once the window is hidden; [`crate::Door`] opens them
/// again. Metal still being forged is packed and put away when it is done.
pub fn rest() {
    let all = lock(&ALL);
    if !RESTING.swap(true, Ordering::SeqCst) {
        for kept in all.iter().filter_map(Weak::upgrade) {
            kept.pixels.set(0, 0, Vec::new());
        }
    }
}

/// Opens every picture again. Returns when they are ready to draw: a few milliseconds.
pub fn wake() {
    let all = lock(&ALL);
    if RESTING.swap(false, Ordering::SeqCst) {
        std::thread::scope(|s| {
            for kept in all.iter().filter_map(Weak::upgrade) {
                s.spawn(move || kept.open());
            }
        });
    }
}

/// Bytes held in packed copies.
pub fn held() -> usize {
    lock(&ALL).iter().filter_map(Weak::upgrade).map(|k| lock(&k.packed).bytes()).sum()
}

/// Gives large blocks back to the system as soon as they are freed. Left to itself glibc keeps
/// them, for every thread that ever forged: a hundred megabytes for one window. It acts on the
/// whole program, so call it first thing in `main`; the first picture calls it at the latest.
pub fn lean_heap() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        use std::ffi::c_int;
        const TRIM_THRESHOLD: c_int = -1;
        const MMAP_THRESHOLD: c_int = -3;
        unsafe extern "C" {
            safe fn mallopt(param: c_int, value: c_int) -> c_int;
        }
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            mallopt(MMAP_THRESHOLD, 256 << 10);
            mallopt(TRIM_THRESHOLD, 512 << 10);
        });
    }
}

/// Runs `work` on a thread of its own, or here if nobody is there to see a second frame.
pub(crate) fn elsewhere(work: impl FnOnce() + Send + 'static) {
    if rune::is_headless() { work() } else { drop(std::thread::spawn(work)) }
}

struct Kept {
    pixels: Pixels,
    packed: Mutex<Packed>,
}

impl Kept {
    fn open(&self) {
        let packed = lock(&self.packed);
        if packed.w > 0 {
            self.pixels.set_gpu_only(packed.w, packed.h, packed.open());
        }
    }
}

/// A picture that can be put away and opened again. Clones are the same picture.
#[derive(Clone)]
pub(crate) struct Picture(Arc<Kept>);

impl Picture {
    pub fn new() -> Picture {
        lean_heap();
        let kept = Arc::new(Kept { pixels: Pixels::new(), packed: Mutex::default() });
        let weak = Arc::downgrade(&kept);
        // The renderer lost its copy: another screen, a new device, a full atlas.
        kept.pixels.on_reload(move |_| {
            if let Some(kept) = weak.upgrade()
                && !RESTING.load(Ordering::SeqCst)
            {
                kept.open();
            }
        });
        let mut all = lock(&ALL);
        all.retain(|k| k.strong_count() > 0);
        all.push(Arc::downgrade(&kept));
        Picture(kept)
    }

    /// Replaces the picture. Straight sRGB, rows from the top.
    pub fn set(&self, w: u32, h: u32, rgba: Vec<u8>) {
        self.hang(Packed::new(w, h, &rgba));
    }

    /// The same, already packed.
    pub fn hang(&self, packed: Packed) {
        let _order = lock(&ALL);
        *lock(&self.0.packed) = packed;
        if !RESTING.load(Ordering::SeqCst) {
            self.0.open();
        }
    }

    pub fn pixels(&self) -> &Pixels {
        &self.0.pixels
    }
}

/// Rows in a band. Bands are packed on their own, so a big picture opens on several cores.
const BAND: usize = 192;

#[derive(Default)]
pub(crate) struct Packed {
    pub w: u32,
    pub h: u32,
    pub bands: Vec<Box<[u8]>>,
}

impl Packed {
    pub fn new(w: u32, h: u32, rgba: &[u8]) -> Packed {
        let row = w as usize * 4;
        if row == 0 || rgba.len() != row * h as usize {
            return Packed::default();
        }
        Packed { w, h, bands: rgba.chunks(row * BAND).map(|b| pack(b.as_chunks().0).into()).collect() }
    }

    fn bytes(&self) -> usize {
        self.bands.iter().map(|b| b.len()).sum()
    }

    pub fn open(&self) -> Vec<u8> {
        let row = self.w as usize * 4;
        let mut out = vec![0u8; row * self.h as usize];
        std::thread::scope(|s| {
            let mut parts = self.bands.iter().zip(out.chunks_mut((row * BAND).max(1)));
            let mine = parts.next();
            for (band, to) in parts {
                s.spawn(move || unpack(band, to.as_chunks_mut().0));
            }
            if let Some((band, to)) = mine {
                unpack(band, to.as_chunks_mut().0);
            }
        });
        out
    }
}

type Px = [u8; 4];

// One byte says how the next pixels follow from the last:
//   00nnnnnn            the same again, n + 1 times
//   01rrggbb            each channel moved by -2..=1
//   10gggggg rrrrbbbb   green moved by -32..=31, red and blue by -8..=7 more than that
//   110iiiii            the pixel last seen in slot i
//   1110nnnn nnnnnnnn   the same again, n + 65 times
//   11111110 rgb, 11111111 rgba   in full
const LONG: usize = 64 + 4096;

fn slot(p: Px) -> usize {
    (p[0] as usize * 3 + p[1] as usize * 5 + p[2] as usize * 7 + p[3] as usize * 11) & 31
}

fn pack(px: &[Px]) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len());
    let (mut last, mut seen, mut run) = ([0u8; 4], [[0u8; 4]; 32], 0usize);
    let flush = |out: &mut Vec<u8>, run: &mut usize| {
        match *run {
            0 => {}
            n @ 1..=64 => out.push((n - 1) as u8),
            n => out.extend([0xE0 | ((n - 65) >> 8) as u8, (n - 65) as u8]),
        }
        *run = 0;
    };
    for &p in px {
        if p == last {
            run += 1;
            if run == LONG {
                flush(&mut out, &mut run);
            }
            continue;
        }
        flush(&mut out, &mut run);
        let [r, g, b] = std::array::from_fn(|i| p[i].wrapping_sub(last[i]) as i8);
        let (rg, bg) = (r.wrapping_sub(g), b.wrapping_sub(g));
        if p[3] == last[3] && [r, g, b].iter().all(|d| (-2..=1).contains(d)) {
            out.push(0x40 | ((r + 2) as u8) << 4 | ((g + 2) as u8) << 2 | (b + 2) as u8);
        } else if seen[slot(p)] == p {
            out.push(0xC0 | slot(p) as u8);
        } else if p[3] == last[3] && (-32..=31).contains(&g) && (-8..=7).contains(&rg) && (-8..=7).contains(&bg) {
            out.extend([0x80 | (g + 32) as u8, ((rg + 8) as u8) << 4 | (bg + 8) as u8]);
        } else if p[3] == last[3] {
            out.extend([0xFE, p[0], p[1], p[2]]);
        } else {
            out.extend([0xFF, p[0], p[1], p[2], p[3]]);
        }
        seen[slot(p)] = p;
        last = p;
    }
    flush(&mut out, &mut run);
    out
}

/// The reverse of [`pack`], into exactly as many pixels as were packed.
fn unpack(from: &[u8], to: &mut [Px]) {
    let mut bytes = from.iter().copied();
    let mut next = || bytes.next().unwrap_or(0);
    let (mut last, mut seen, mut at) = ([0u8; 4], [[0u8; 4]; 32], 0);
    while at < to.len() {
        let op = next();
        let run = match op {
            0..0x40 => op as usize + 1,
            0xE0..0xF0 => ((op as usize & 15) << 8 | next() as usize) + 65,
            _ => 0,
        };
        if run > 0 {
            let end = (at + run).min(to.len());
            to[at..end].fill(last);
            at = end;
            continue;
        }
        match op {
            0x40..0x80 => {
                last[0] = last[0].wrapping_add((op >> 4 & 3).wrapping_sub(2));
                last[1] = last[1].wrapping_add((op >> 2 & 3).wrapping_sub(2));
                last[2] = last[2].wrapping_add((op & 3).wrapping_sub(2));
            }
            0x80..0xC0 => {
                let (g, more) = ((op & 63).wrapping_sub(32), next());
                last[0] = last[0].wrapping_add(g).wrapping_add((more >> 4).wrapping_sub(8));
                last[1] = last[1].wrapping_add(g);
                last[2] = last[2].wrapping_add(g).wrapping_add((more & 15).wrapping_sub(8));
            }
            0xC0..0xE0 => last = seen[op as usize & 31],
            _ => {
                last[..3].fill_with(&mut next);
                if op == 0xFF {
                    last[3] = next();
                }
            }
        }
        seen[slot(last)] = last;
        to[at] = last;
        at += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smithy::math::Dice;

    fn there_and_back(w: u32, h: u32, rgba: &[u8]) -> usize {
        let p = Packed::new(w, h, rgba);
        assert!(p.open() == rgba, "{w} by {h} came back different");
        p.bytes()
    }

    #[test]
    fn packing_loses_nothing() {
        let mut dice = Dice::new(7);
        let (w, h) = (97, 500);
        // Every kind of step: runs of all lengths, small and large moves, alpha, repeats.
        let mut px: Vec<u8> = Vec::new();
        let mut last = [0u8; 4];
        while px.len() < w * h * 4 {
            let kind = dice.roll();
            let reach = if kind < 0.4 {
                2.0
            } else if kind < 0.7 {
                24.0
            } else {
                255.0
            };
            for v in last.iter_mut().take(if kind > 0.9 { 4 } else { 3 }) {
                *v = v.wrapping_add_signed(dice.between(-reach, reach) as i8);
            }
            let run = if dice.roll() < 0.02 { 6000.0 } else { 3.0 };
            for _ in 0..1 + (dice.roll() * run) as usize {
                px.extend(last);
            }
        }
        px.truncate(w * h * 4);
        there_and_back(w as u32, h as u32, &px);
        let noise: Vec<u8> = (0..w * h * 4).map(|_| (dice.roll() * 255.9) as u8).collect();
        assert!(there_and_back(w as u32, h as u32, &noise) <= noise.len() * 5 / 4);
        assert!(there_and_back(97, 500, &vec![0; w * h * 4]) < 64);
    }

    #[test]
    fn stone_packs_to_less_than_half() {
        let (w, h, px) = crate::smithy::slab::slab(200.0, 150.0, 2.0, 2, crate::Skin::Garnet);
        let packed = there_and_back(w, h, &px);
        assert!(packed * 2 < px.len(), "{packed} of {}", px.len());
    }

    #[test]
    fn hidden_pictures_leave_and_come_back() {
        let p = Picture::new();
        let px: Vec<u8> = (0..64 * 64 * 4).map(|i| (i / 7) as u8).collect();
        p.set(64, 64, px.clone());
        rest();
        assert_eq!(p.pixels().size(), (0, 0));
        // One that is finished while the window is hidden stays packed.
        let late = Picture::new();
        late.set(64, 64, px.clone());
        assert_eq!(late.pixels().size(), (0, 0));
        assert!(held() > 0);
        wake();
        for p in [&p, &late] {
            assert_eq!(p.pixels().size(), (64, 64));
            assert_eq!(p.pixels().rgba(), px);
        }
    }
}
