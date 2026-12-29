//! Arithmetic that the Unix systems have in common: rectangles, pictures and plain numbers.

use crate::{Bitmap, Failure, Rect, Result};

/// The part two rectangles share.
pub fn meet(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (w, h) = ((a.x + a.w).min(b.x + b.w) - x, (a.y + a.h).min(b.y + b.h) - y);
    (w > 0 && h > 0).then_some(Rect { x, y, w, h })
}

/// The smallest rectangle around all of them.
pub fn bounds(rects: impl Iterator<Item = Rect>) -> Rect {
    rects
        .reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect { x, y, w: (a.x + a.w).max(b.x + b.w) - x, h: (a.y + a.h).max(b.y + b.h) - y }
        })
        .unwrap_or(Rect { x: 0, y: 0, w: 0, h: 0 })
}

/// Puts pictures of several displays on one canvas, at the density of the sharpest.
pub fn join(area: Rect, parts: &[(Rect, Bitmap)]) -> Bitmap {
    let density = parts.iter().map(|(r, b)| f64::from(b.width) / r.w as f64).fold(1.0, f64::max);
    let (width, height) = ((area.w as f64 * density).round() as u32, (area.h as f64 * density).round() as u32);
    let mut rgba = vec![0; width as usize * height as usize * 4];
    for (place, part) in parts {
        let at = |v: i64| (v as f64 * density).round() as u32;
        let (x0, y0) = (at(place.x - area.x), at(place.y - area.y));
        let (x1, y1) = (at(place.x - area.x + place.w).min(width), at(place.y - area.y + place.h).min(height));
        for y in y0..y1 {
            let from_y = ((y - y0) * part.height / (y1 - y0)).min(part.height - 1) as usize;
            for x in x0..x1 {
                let from_x = ((x - x0) * part.width / (x1 - x0)).min(part.width - 1) as usize;
                let (to, from) =
                    ((y as usize * width as usize + x as usize) * 4, (from_y * part.width as usize + from_x) * 4);
                rgba[to..to + 4].copy_from_slice(&part.rgba[from..from + 4]);
            }
        }
    }
    Bitmap { width, height, rgba }
}

/// Cuts `area` out of a picture of `all`, which may hold more pixels than `all` has units.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn crop(picture: Bitmap, all: Rect, area: Rect) -> Result<Bitmap> {
    let (w, h) = (i64::from(picture.width), i64::from(picture.height));
    let across = |v: i64| ((v - all.x) as f64 * w as f64 / all.w as f64).round().clamp(0.0, w as f64) as usize;
    let down = |v: i64| ((v - all.y) as f64 * h as f64 / all.h as f64).round().clamp(0.0, h as f64) as usize;
    let (x0, x1, y0, y1) = (across(area.x), across(area.x + area.w), down(area.y), down(area.y + area.h));
    if x1 <= x0 || y1 <= y0 {
        return Err(outside());
    }
    let rgba = (y0..y1)
        .flat_map(|y| {
            let row = y * w as usize;
            &picture.rgba[(row + x0) * 4..(row + x1) * 4]
        })
        .copied()
        .collect();
    Ok(Bitmap { width: (x1 - x0) as u32, height: (y1 - y0) as u32, rgba })
}

pub fn outside() -> Failure {
    Failure::Failed("That area is outside the screen.".into())
}

pub fn size(bytes: u64) -> String {
    match bytes as f64 / 1_048_576.0 {
        mb if mb >= 1024.0 => format!("{:.1} GB", mb / 1024.0),
        mb if mb >= 10.0 => format!("{mb:.0} MB"),
        mb => format!("{mb:.1} MB"),
    }
}

pub fn duration(seconds: u64) -> String {
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m {s:02}s"),
        (h, m, _) => format!("{h}h {m:02}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_well() {
        assert_eq!([size(5_000_000), size(314_572_800), size(3 << 30)], ["4.8 MB", "300 MB", "3.0 GB"]);
        assert_eq!([duration(9), duration(192), duration(7_500)], ["9s", "3m 12s", "2h 05m"]);
    }

    #[test]
    fn displays_of_different_density_join_up() {
        let solid = |w: u32, h: u32, v: u8| Bitmap { width: w, height: h, rgba: vec![v; (w * h * 4) as usize] };
        let parts =
            [(Rect { x: 0, y: 0, w: 2, h: 2 }, solid(4, 4, 1)), (Rect { x: 2, y: 0, w: 2, h: 1 }, solid(2, 1, 2))];
        let whole = join(bounds(parts.iter().map(|p| p.0)), &parts);
        assert_eq!((whole.width, whole.height), (8, 4));
        let at = |x: u32, y: u32| whole.rgba[((y * 8 + x) * 4) as usize];
        assert_eq!([at(0, 0), at(3, 3), at(4, 0), at(7, 1), at(4, 2)], [1, 1, 2, 2, 0]);
    }

    #[test]
    fn an_area_is_cut_in_the_pictures_own_pixels() {
        // Units 2×2 starting at -1, pictured at double density.
        let picture = Bitmap { width: 4, height: 4, rgba: (0..16).flat_map(|i| [i, i, i, 255]).collect() };
        let part = crop(picture.clone(), Rect { x: -1, y: 0, w: 2, h: 2 }, Rect { x: 0, y: 1, w: 9, h: 1 }).unwrap();
        assert_eq!((part.width, part.height), (2, 2));
        assert_eq!(part.rgba.iter().step_by(4).copied().collect::<Vec<u8>>(), [10, 11, 14, 15]);
        assert!(crop(picture, Rect { x: 0, y: 0, w: 2, h: 2 }, Rect { x: 5, y: 5, w: 1, h: 1 }).is_err());
    }
}
