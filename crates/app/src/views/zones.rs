//! Draws the regions windows can be moved to, and moves the window underneath into one.

use crate::api::Zone;
use crate::look::{self, Press, ink};
use crate::state::{Page, State, field, refill};
use crate::ui;
use bloodshed_engine::{Effect, Rect};
use rune::{El, Key, KeyEvent, Phase, TextEdit, Tx, col, el, row, text};

pub struct ZonesPage {
    pub zones: Vec<Zone>,
    pub sel: usize,
    pub name: TextEdit,
    grab: Option<(Grab, Zone)>,
    undo: Vec<Vec<Zone>>,
}
#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Move,
    Size,
}

const FULL: i64 = 1000;
const STEP: i64 = 25;
/// The same as the engine takes. A zone from an import may be this small, and stand at the edge.
const LEAST: i64 = 50;
const CANVAS: (f32, f32) = (500.0, 300.0);

impl ZonesPage {
    pub fn new(s: &State) -> Self {
        let zones = if s.settings.zones.is_empty() { preset(0) } else { s.settings.zones.clone() };
        let name = field(&zones[0].name);
        Self { zones, sel: 0, name, grab: None, undo: vec![] }
    }
    pub fn status(&self, _: &State) -> String {
        "Arrows move, Shift and arrows resize, Tab picks the next".into()
    }
    fn pick(&mut self, to: usize) {
        self.sel = to.min(self.zones.len() - 1);
        refill(&mut self.name, &self.zones[self.sel].name);
    }
}

fn zone(name: &str, x: i64, y: i64, w: i64, h: i64) -> Zone {
    Zone { name: name.into(), x, y, w, h }
}
fn preset(n: usize) -> Vec<Zone> {
    match n {
        0 => vec![zone("Left", 0, 0, 500, 1000), zone("Right", 500, 0, 500, 1000)],
        1 => vec![zone("Left", 0, 0, 333, 1000), zone("Middle", 333, 0, 334, 1000), zone("Right", 667, 0, 333, 1000)],
        2 => vec![
            zone("Main", 0, 0, 650, 1000),
            zone("Top right", 650, 0, 350, 500),
            zone("Bottom right", 650, 500, 350, 500),
        ],
        _ => vec![
            zone("Top left", 0, 0, 500, 500),
            zone("Top right", 500, 0, 500, 500),
            zone("Bottom left", 0, 500, 500, 500),
            zone("Bottom right", 500, 500, 500, 500),
        ],
    }
}

/// Where a zone falls on a screen's work area. Neighbours share an edge exactly.
pub fn place(z: &Zone, work: Rect) -> Rect {
    let at = |start: i64, size: i64, part: i64| start + (size * part + FULL / 2) / FULL;
    let (x, y) = (at(work.x, work.w, z.x), at(work.y, work.h, z.y));
    Rect { x, y, w: at(work.x, work.w, z.x + z.w) - x, h: at(work.y, work.h, z.y + z.h) - y }
}

fn page(s: &mut State) -> Option<&mut ZonesPage> {
    if let Page::Zones(p) = s.page_mut() { Some(p) } else { None }
}

/// Changes the zones and saves them, keeping the old ones for undo.
fn edit(s: &mut State, tx: &mut Tx, change: impl FnOnce(&mut ZonesPage)) {
    let Some(p) = page(s) else { return };
    let before = p.zones.clone();
    change(p);
    if p.zones == before {
        return;
    }
    p.undo.push(before);
    if p.undo.len() > 100 {
        p.undo.remove(0);
    }
    keep(s, tx);
}
fn keep(s: &mut State, tx: &mut Tx) {
    let Some(zones) = page(s).map(|p| p.zones.clone()) else { return };
    s.change(tx, |set| set.zones = zones);
}

fn apply(s: &mut State, tx: &mut Tx) {
    let Some(z) = page(s).map(|p| p.zones[p.sel].clone()) else { return };
    let Some(work) = s.displays.iter().find(|d| d.primary).or(s.displays.first()).map(|d| d.work_area) else {
        return s.complain("The size of the screen is not known", "", tx);
    };
    crate::effects::perform(s, vec![Effect::MoveWindow(String::new(), place(&z, work))], None, false, tx);
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let naming = tx.text_focused();
    let Some(p) = page(s) else { return false };
    let (sel, n) = (p.sel, p.zones.len());
    let nudge = |z: &mut Zone, dx: i64, dy: i64, size: bool| {
        if size {
            z.w = (z.w + dx).clamp(LEAST, FULL - z.x);
            z.h = (z.h + dy).clamp(LEAST, FULL - z.y);
        } else {
            z.x = (z.x + dx).clamp(0, FULL - z.w);
            z.y = (z.y + dy).clamp(0, FULL - z.h);
        }
    };
    let arrow = match ev.key {
        Key::Left => Some((-STEP, 0)),
        Key::Right => Some((STEP, 0)),
        Key::Up => Some((0, -STEP)),
        Key::Down => Some((0, STEP)),
        _ => None,
    };
    match (&ev.key, arrow) {
        (_, Some((dx, dy))) if !naming => edit(s, tx, |p| nudge(&mut p.zones[sel], dx, dy, ev.mods.shift)),
        (Key::Tab, _) if !naming && !ev.mods.cmd && !ev.mods.alt => {
            // Past the last zone, Tab goes on to the name and the buttons.
            if ev.mods.shift && sel > 0 {
                p.pick(sel - 1);
            } else if !ev.mods.shift && sel + 1 < n {
                p.pick(sel + 1);
            } else {
                return false;
            }
        }
        (Key::Command('n'), _) => edit(s, tx, |p| {
            let free = (1..).map(|i| format!("Zone {i}")).find(|name| p.zones.iter().all(|z| z.name != *name));
            p.zones.push(zone(&free.expect("there is always one more"), 250, 250, 500, 500));
            p.pick(n);
        }),
        (Key::Delete | Key::Backspace, _) if !naming && n > 1 => edit(s, tx, |p| {
            p.zones.remove(sel);
            p.pick(sel.min(n - 2));
        }),
        (Key::Command('z'), _) if !naming => {
            if let Some(old) = p.undo.pop() {
                p.zones = old;
                p.pick(sel.min(p.zones.len() - 1));
                keep(s, tx);
            }
        }
        // On a button it presses that.
        (Key::Enter, _) if tx.focused().is_some_and(|k| k.contains("preset-")) => return false,
        (Key::Enter, _) if !tx.key_repeat() => apply(s, tx),
        _ => return false,
    }
    true
}

fn drag(s: &mut State, at: usize, d: &mut rune::Drag, tx: &mut Tx) {
    let Some(p) = page(s).filter(|p| at < p.zones.len()) else { return };
    match d.phase {
        Phase::Down => {
            p.pick(at);
            let corner = d.x > d.w - 22.0 && d.y > d.h - 22.0;
            p.grab = Some((if corner { Grab::Size } else { Grab::Move }, p.zones[at].clone()));
        }
        Phase::Move => {
            if let Some((how, from)) = &p.grab {
                let part = |px: f32, all: f32| ((px / all * FULL as f32) as i64 + STEP / 2).div_euclid(STEP) * STEP;
                let (dx, dy, z) = (part(d.dx, CANVAS.0), part(d.dy, CANVAS.1), &mut p.zones[at]);
                match how {
                    Grab::Move => (z.x, z.y) = ((from.x + dx).clamp(0, FULL - z.w), (from.y + dy).clamp(0, FULL - z.h)),
                    Grab::Size => {
                        (z.w, z.h) = ((from.w + dx).clamp(LEAST, FULL - z.x), (from.h + dy).clamp(LEAST, FULL - z.y))
                    }
                }
            }
        }
        Phase::Up => {
            if let Some((_, from)) = p.grab.take() {
                if d.cancelled() {
                    p.zones[at] = from;
                    return;
                }
                if p.zones[at] == from {
                    return;
                }
                let mut before = p.zones.clone();
                before[at] = from;
                p.undo.push(before);
                keep(s, tx);
            }
        }
    }
}

pub fn draw(s: &State, p: &ZonesPage) -> El {
    let mut canvas = look::sunk(el().size(CANVAS.0, CANVAS.1))
        .key("zones-canvas")
        .focusable(true)
        .role("listbox")
        .label("Zones on the screen");
    let order = (0..p.zones.len()).filter(|i| *i != p.sel).chain([p.sel]);
    for i in order {
        let (z, on) = (&p.zones[i], i == p.sel);
        let at = |part: i64, all: f32| part as f32 / FULL as f32 * all;
        canvas = canvas.child(
            col()
                .absolute(at(z.x, CANVAS.0) + 3.0, at(z.y, CANVAS.1) + 3.0)
                .size(at(z.w, CANVAS.0) - 6.0, at(z.h, CANVAS.1) - 6.0)
                .key(format!("zone-{i}"))
                .role("option")
                .a11y_selected(on)
                .label(format!("{}: {}% wide, {}% tall", z.name, z.w / 10, z.h / 10))
                .center()
                .child(look::slab(on, i as f32))
                // Enamel this large would shout down the name on it.
                .child(
                    el().absolute(4.0, 4.0)
                        .size(at(z.w, CANVAS.0) - 12.0, at(z.h, CANVAS.1) - 12.0)
                        .radius(4.0)
                        .fill(ink().void.alpha(if on { 0.45 } else { 0.25 }))
                        .inert(),
                )
                .child(
                    text(z.name.clone()).font(look::TITLE).color(ink().bone).truncate().max_w(at(z.w, CANVAS.0) - 16.0),
                )
                .child(text(format!("{} × {}%", z.w / 10, z.h / 10)).font(look::NOTE).color(look::faint(on)))
                .child(
                    el().pin(None, None, Some(4.0), Some(4.0))
                        .size(12.0, 12.0)
                        .radius(3.0)
                        .border(1.0, ink().silver.alpha(0.5))
                        .inert(),
                )
                .on_drag(move |s: &mut State, d, tx| {
                    drag(s, i, d, tx);
                    crate::host::settle(s);
                }),
        );
    }
    let mut starts = col().w_full().gap(8.0).child(text("Start from").font(look::NOTE).color(ink().ash));
    for (n, name) in ["Two halves", "Three columns", "One and two", "Four corners"].into_iter().enumerate() {
        starts = starts.child(
            ui::button(format!("preset-{n}"), name, Press::Normal, move |s, tx| {
                edit(s, tx, |p| {
                    p.zones = preset(n);
                    p.pick(0);
                })
            })
            .w_full(),
        );
    }
    let side = col()
        .grow(1.0)
        .min_w(0.0)
        .h(CANVAS.1)
        .gap(16.0)
        .child(ui::field(
            "zone-name",
            "Name",
            "Left",
            &p.name,
            |s| page(s).map(|p| &mut p.name),
            |s, tx| edit(s, tx, |p| p.zones[p.sel].name = p.name.text.trim().to_owned()),
        ))
        .child(starts);
    let _ = s;
    row().w_full().h_full().px(24.0).gap(22.0).items_center().child(canvas).child(side)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_meet_without_a_gap_on_an_odd_screen() {
        let work = Rect { x: -1366, y: 27, w: 1366, h: 741 };
        for n in 0..4 {
            let area: i64 = preset(n)
                .iter()
                .map(|z| {
                    let r = place(z, work);
                    r.w * r.h
                })
                .sum();
            assert_eq!(area, work.w * work.h, "preset {n}");
        }
        assert_eq!(place(&preset(0)[1], work), Rect { x: -683, y: 27, w: 683, h: 741 });
    }
}
