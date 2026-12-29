//! Arithmetic the systems have in common: rectangles, pictures and plain numbers. All of it is
//! built and tested everywhere, whichever system uses it.
#![allow(dead_code, reason = "each system uses its own part")]

use crate::{Bitmap, Display, Failure, Record, Rect, Result, flag};

/// Makes what a system says about its displays hold together: each has a size and a scale, its work
/// area lies inside it, and exactly one is the primary, which comes first.
pub fn arrange(mut all: Vec<Display>) -> Result<Vec<Display>> {
    all.retain(|d| d.frame.w > 0 && d.frame.h > 0);
    for d in &mut all {
        d.work_area = meet(d.work_area, d.frame).unwrap_or(d.frame);
        for x in [&mut d.scale, &mut d.unit] {
            if !(x.is_finite() && *x > 0.0) {
                *x = 1.0;
            }
        }
    }
    // Where nobody names a primary display, the one at the origin comes closest.
    all.sort_by_key(|d| (!d.primary, d.frame.x.abs() + d.frame.y.abs(), d.frame.x, d.frame.y));
    for (i, d) in all.iter_mut().enumerate() {
        d.primary = i == 0;
    }
    if all.is_empty() { Err(Failure::Failed("No display is connected.".into())) } else { Ok(all) }
}

/// What a title bar, a border or a shadow takes on each side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub left: i64,
    pub right: i64,
    pub top: i64,
    pub bottom: i64,
}
impl Edges {
    pub fn between(outer: Rect, inner: Rect) -> Self {
        let (right, bottom) = (outer.x + outer.w - inner.x - inner.w, outer.y + outer.h - inner.y - inner.h);
        Self { left: inner.x - outer.x, right, top: inner.y - outer.y, bottom }
    }
    pub fn around(self, r: Rect) -> Rect {
        let (w, h) = (r.w + self.left + self.right, r.h + self.top + self.bottom);
        Rect { x: r.x - self.left, y: r.y - self.top, w, h }
    }
    pub fn within(self, r: Rect) -> Rect {
        Self { left: -self.left, right: -self.right, top: -self.top, bottom: -self.bottom }.around(r)
    }
}

/// What panels leave free of a monitor. Each is a `_NET_WM_STRUT_PARTIAL`: how deep it reaches in
/// from the left, right, top and bottom of the whole screen, then the stretch it covers of each.
/// One counts for a monitor only where it reaches in from that monitor's side.
pub fn beside_panels(monitor: Rect, whole: Rect, panels: &[[i64; 12]]) -> Rect {
    let mut free = monitor;
    for s in panels {
        let strips = [
            Rect { x: 0, y: s[4], w: s[0], h: s[5] - s[4] + 1 },
            Rect { x: whole.w - s[1], y: s[6], w: s[1], h: s[7] - s[6] + 1 },
            Rect { x: s[8], y: 0, w: s[9] - s[8] + 1, h: s[2] },
            Rect { x: s[10], y: whole.h - s[3], w: s[11] - s[10] + 1, h: s[3] },
        ];
        for (side, strip) in strips.into_iter().enumerate() {
            let Some(cut) = meet(strip, monitor) else { continue };
            let taken = match side {
                0 => Edges { left: cut.x + cut.w - monitor.x, ..Edges::default() },
                1 => Edges { right: monitor.x + monitor.w - cut.x, ..Edges::default() },
                2 => Edges { top: cut.y + cut.h - monitor.y, ..Edges::default() },
                _ => Edges { bottom: monitor.y + monitor.h - cut.y, ..Edges::default() },
            };
            // One across a whole monitor belongs to its neighbour, and panels that would leave
            // nothing between them cannot all be believed.
            free = meet(free, taken.within(monitor)).unwrap_or(free);
        }
    }
    free
}

/// Windows as they lie, front to back, with the active one first and higher stamps nearer the front.
/// Systems answer for the order and for the active window separately, and while one comes forward
/// the two disagree.
pub fn front_first(mut all: Vec<Record>) -> Vec<Record> {
    if let Some(at) = all.iter().position(|w| w.flags & flag::ACTIVE != 0) {
        all[..=at].rotate_right(1);
    }
    for (stamp, window) in (1..).zip(all.iter_mut().rev()) {
        window.stamp = stamp;
    }
    all
}

/// Where a window of this size hangs: in the middle, `top` below the upper edge, and inside.
pub fn hang(area: Rect, size: Rect, top: i64) -> Rect {
    let (w, h) = (size.w.min(area.w), size.h.min(area.h));
    Rect { x: area.x + (area.w - w) / 2, y: area.y + top.min(area.h - h), w, h }
}

/// AppKit measures up from the bottom of the primary display, everything else here measures down
/// from its top. Gives the whole points inside: the Dock can end between two, and a window asked to
/// reach under it is made smaller.
pub fn flipped(primary_height: f64, x: f64, y: f64, w: f64, h: f64) -> Rect {
    let (left, top) = (x.ceil() as i64, (primary_height - y - h).ceil() as i64);
    let (right, bottom) = ((x + w).floor() as i64, (primary_height - y).floor() as i64);
    Rect { x: left, y: top, w: right - left, h: bottom - top }
}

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
    fn a_dock_between_two_points_takes_both() {
        assert_eq!(flipped(768.0, 0.0, 59.5, 1024.0, 683.5), Rect { x: 0, y: 25, w: 1024, h: 683 });
        // A 1440x900 primary with a 24 point menu bar and an 80 point Dock.
        assert_eq!(flipped(900.0, 0.0, 80.0, 1440.0, 796.0), Rect { x: 0, y: 24, w: 1440, h: 796 });
        // A taller display to the right, its bottom 300 points below the primary's.
        assert_eq!(flipped(900.0, 1440.0, -300.0, 1920.0, 1080.0), Rect { x: 1440, y: 120, w: 1920, h: 1080 });
    }

    /// Made-up numbers, the same on every run (splitmix64).
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, from: i64, to: i64) -> i64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            from + ((z ^ (z >> 31)) % (to - from + 1) as u64) as i64
        }
        fn part(&mut self) -> f64 {
            [0.0, 0.25, 0.5, 1.0 / 3.0, 0.8, 0.9999][self.roll(0, 5) as usize]
        }
        /// Up to four monitors, each at its own scale and none over another, some left of or above
        /// the first.
        fn monitors(&mut self) -> Vec<Rect> {
            let mut all = vec![Rect { x: 0, y: 0, w: self.roll(320, 7680), h: self.roll(320, 4320) }];
            for _ in 0..self.roll(0, 3) {
                let scale = [1.0, 1.25, 1.5, 5.0 / 3.0, 2.0][self.roll(0, 4) as usize];
                let size = |v: i64| (v as f64 / scale).round() as i64;
                let (w, h) = (size(self.roll(640, 7680)), size(self.roll(480, 4320)));
                let (so_far, along) = (bounds(all.iter().copied()), self.roll(-h, h));
                let (x, y) = match self.roll(0, 3) {
                    0 => (so_far.x - w, along),
                    1 => (so_far.x + so_far.w, along),
                    2 => (along, so_far.y - h),
                    _ => (along, so_far.y + so_far.h),
                };
                all.push(Rect { x, y, w, h });
            }
            all
        }
    }

    fn holds(outer: Rect, r: Rect) -> bool {
        r.w > 0 && r.h > 0 && meet(outer, r) == Some(r)
    }

    #[test]
    fn any_displays_hold_together_whatever_the_system_says() {
        let mut dice = Dice(1);
        for _ in 0..20_000 {
            const ODD: [f64; 6] = [0.0, -1.0, f64::NAN, f64::INFINITY, 1.0, 1.5];
            let said: Vec<Display> = dice
                .monitors()
                .into_iter()
                .enumerate()
                .map(|(i, frame)| Display {
                    id: i.to_string(),
                    frame: if dice.roll(0, 9) == 0 { Rect { w: dice.roll(-5, 0), ..frame } } else { frame },
                    work_area: Edges {
                        left: dice.roll(-50, 5000),
                        right: dice.roll(-50, 5000),
                        top: dice.roll(-50, 3000),
                        bottom: dice.roll(-50, 3000),
                    }
                    .within(frame),
                    scale: ODD[dice.roll(0, 5) as usize],
                    unit: ODD[dice.roll(0, 5) as usize],
                    primary: dice.roll(0, 2) == 0,
                })
                .collect();
            let real: Vec<&Display> = said.iter().filter(|d| d.frame.w > 0).collect();
            let Ok(all) = arrange(said.clone()) else {
                assert!(real.is_empty());
                continue;
            };
            assert_eq!(all.len(), real.len());
            assert!(all[0].primary && all[1..].iter().all(|d| !d.primary));
            let before = |d: &Display| *real.iter().find(|r| r.id == d.id).unwrap();
            assert!(before(&all[0]).primary || real.iter().all(|d| !d.primary), "the system's own choice counts");
            for d in &all {
                assert!(
                    [d.scale, d.unit].iter().all(|x| x.is_finite() && *x > 0.0) && holds(d.frame, d.work_area),
                    "{d:?}"
                );
                let kept = meet(before(d).work_area, d.frame);
                assert!(kept.is_none_or(|k| k == d.work_area), "{d:?} lost room that was free");
            }
        }
    }

    #[test]
    fn any_panels_leave_a_place_that_none_of_them_covers() {
        let mut dice = Dice(2);
        for _ in 0..20_000 {
            // X11 puts the corner of the whole screen at the origin.
            let made = dice.monitors();
            let all = bounds(made.iter().copied());
            let whole = Rect { x: 0, y: 0, ..all };
            let monitors: Vec<Rect> = made.into_iter().map(|m| Rect { x: m.x - all.x, y: m.y - all.y, ..m }).collect();
            // Panels along the edges of monitors, thin enough that all of them leave room.
            let (mut struts, mut panels) = (vec![], vec![]);
            for _ in 0..dice.roll(0, 5) {
                let m = monitors[dice.roll(0, monitors.len() as i64 - 1) as usize];
                let (side, deep) = (dice.roll(0, 3) as usize, dice.roll(1, 40));
                let panel = match side {
                    0 => Rect { w: deep, ..m },
                    1 => Rect { x: m.x + m.w - deep, w: deep, ..m },
                    2 => Rect { h: deep, ..m },
                    _ => Rect { y: m.y + m.h - deep, h: deep, ..m },
                };
                let mut strut = [0; 12];
                strut[side] = [panel.x + deep, whole.w - panel.x, panel.y + deep, whole.h - panel.y][side];
                let along = if side < 2 { (m.y, m.y + m.h - 1) } else { (m.x, m.x + m.w - 1) };
                (strut[4 + side * 2], strut[5 + side * 2]) = along;
                struts.push(strut);
                panels.push((m, panel));
            }
            for m in &monitors {
                let free = beside_panels(*m, whole, &struts);
                assert!(holds(*m, free), "{m:?} {struts:?} left {free:?}");
                for (_, panel) in panels.iter().filter(|(owner, _)| owner == m) {
                    assert_eq!(meet(free, *panel), None, "{panel:?} covers {free:?}");
                }
            }
            // Nonsense from a broken panel may cost space, never sense.
            let wild: Vec<[i64; 12]> = (0..3).map(|_| std::array::from_fn(|_| dice.roll(0, 9000))).collect();
            assert!(monitors.iter().all(|m| holds(*m, beside_panels(*m, whole, &wild))));
        }
    }

    #[test]
    fn any_free_part_a_mac_reports_holds_all_of_ours() {
        let mut dice = Dice(3);
        for _ in 0..20_000 {
            let monitors = dice.monitors();
            let height = monitors[0].h as f64;
            for m in monitors {
                // The menu bar and the Dock end wherever its size and the scale put them.
                let mut edge = |most| dice.roll(0, most) as f64 + dice.part();
                let (left, right, top, bottom) = (edge(90), edge(90), edge(40), edge(90));
                let (x, y) = (m.x as f64 + left, height - (m.y + m.h) as f64 + bottom);
                let (w, h) = (m.w as f64 - left - right, m.h as f64 - top - bottom);
                let ours = flipped(height, x, y, w, h);
                let (low, high) = (height - (ours.y + ours.h) as f64, height - ours.y as f64);
                let (from, to, slack) = (ours.x as f64, (ours.x + ours.w) as f64, 1e-6);
                let inside = from >= x - slack && to <= x + w + slack && low >= y - slack && high <= y + h + slack;
                assert!(inside, "{ours:?} leaves {:?}", (x, y, w, h));
                assert!(ours.w as f64 > w - 2.0 && ours.h as f64 > h - 2.0, "no more than a point is lost a side");
            }
        }
    }

    #[test]
    fn the_active_window_is_first_and_the_rest_keep_their_order() {
        // Every place among up to six windows, and none.
        for count in 0..=6 {
            for active in 0..=count {
                let window = |i: usize| Record {
                    key: i.to_string(),
                    stamp: [7, 0, 7, 3, 9, 1][i],
                    flags: if i == active { flag::ACTIVE | flag::MINIMIZED } else { flag::MINIMIZED },
                    ..Record::default()
                };
                let all = front_first((0..count).map(window).collect());
                let mut want: Vec<_> = (0..count).filter(|i| *i != active).map(|i| i.to_string()).collect();
                if active < count {
                    want.insert(0, active.to_string());
                }
                assert_eq!(all.iter().map(|w| w.key.clone()).collect::<Vec<_>>(), want);
                assert!(all.windows(2).all(|w| w[0].stamp > w[1].stamp), "nearer the front is higher");
            }
        }
    }

    #[test]
    fn a_window_of_any_size_hangs_inside_any_display() {
        let mut dice = Dice(5);
        for _ in 0..20_000 {
            for area in dice.monitors() {
                let (size, top) = (Rect { w: dice.roll(1, 5000), h: dice.roll(1, 5000), ..area }, dice.roll(0, 500));
                let at = hang(area, size, top);
                assert!(holds(area, at), "{size:?} hangs out of {area:?}: {at:?}");
                assert!((at.w, at.h) == (size.w, size.h) || size.w > area.w || size.h > area.h);
                assert!(((at.x - area.x) - (area.x + area.w - at.x - at.w)).abs() <= 1, "in the middle");
                assert!(at.y == area.y + top || at.y + at.h == area.y + area.h, "as low as asked, or as it can");
            }
        }
    }

    #[test]
    fn any_window_lands_where_it_should_whatever_its_borders() {
        let mut dice = Dice(4);
        for _ in 0..20_000 {
            let mut some = || {
                let (x, y) = (dice.roll(-8000, 8000), dice.roll(-8000, 8000));
                Rect { x, y, w: dice.roll(1, 8000), h: dice.roll(1, 8000) }
            };
            let (outer, seen, to) = (some(), some(), some());
            let edges = Edges::between(outer, seen);
            assert_eq!((edges.around(seen), edges.within(outer)), (outer, seen));
            assert_eq!(edges.within(edges.around(to)), to);
        }
    }

    #[test]
    fn numbers_read_well() {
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
