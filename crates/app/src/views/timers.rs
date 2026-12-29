//! Timers and a stopwatch. They run on wall time, so sleep and a closed window do not stop them.

use crate::clock::{self, read_timer, span, unix_ms};
use crate::look::{self, ink};
use crate::state::{Page, State, refill};
use crate::ui;
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, spacer, text};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct Timer {
    pub label: String,
    pub total: u64,
    /// When it rings, in Unix ms. `None` while paused.
    pub ends: Option<u64>,
    pub left: u64,
}
impl Timer {
    pub fn left(&self, now: u64) -> u64 {
        self.ends.map_or(self.left, |e| e.saturating_sub(now))
    }
}

#[derive(Default)]
pub struct Timers {
    pub list: Vec<Timer>,
    pub sel: usize,
    /// The stopwatch: when it was started and what it had before.
    pub since: Option<u64>,
    pub had: u64,
    pub laps: Vec<u64>,
}
impl Timers {
    pub fn watch(&self, now: u64) -> u64 {
        self.had + self.since.map_or(0, |t| now.saturating_sub(t))
    }
}

fn start(s: &mut State, ms: u64, label: String) {
    let now = unix_ms();
    s.timers.list.push(Timer { label, total: ms, ends: Some(now + ms), left: ms });
    s.timers.sel = s.timers.list.len() - 1;
}

fn in_sight(s: &State, tx: &mut Tx) {
    tx.scroll_into_view_in("timers", format!("timer-{}", s.timers.sel));
}

fn pause(s: &mut State, at: usize) {
    let now = unix_ms();
    let Some(t) = s.timers.list.get_mut(at) else { return };
    match t.ends {
        Some(_) => {
            t.left = t.left(now);
            t.ends = None;
        }
        None => t.ends = Some(now + t.left),
    }
}

pub fn stopwatch(s: &mut State) {
    let now = unix_ms();
    let had = s.timers.watch(now);
    match s.timers.since.take() {
        Some(_) => s.timers.had = had,
        None => s.timers.since = Some(now),
    }
}

pub fn hints(s: &State, q: &TextEdit) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    if s.timers.watch(unix_ms()) > 0 && s.timers.since.is_none() {
        out.push(("Reset stopwatch", "ctrl+r"));
    }
    if s.timers.since.is_some() {
        out.push(("Lap", "ctrl+l"));
    }
    out.push((if s.timers.since.is_some() { "Stop" } else { "Stopwatch" }, "ctrl+s"));
    if !q.text.trim().is_empty() {
        out.push(("Start timer", "enter"));
    } else if let Some(t) = s.timers.list.get(s.timers.sel) {
        out.push(("Remove", "ctrl+d"));
        out.push((if t.ends.is_some() { "Pause" } else { "Go on" }, "enter"));
    }
    out
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Page::Timers(q) = s.page() else { return false };
    let typed = q.text.trim().to_owned();
    let (n, sel) = (s.timers.list.len(), s.timers.sel);
    match ev.key {
        Key::Enter if tx.key_repeat() => {}
        Key::Enter if typed.is_empty() => pause(s, sel),
        Key::Enter => match read_timer(&typed) {
            Some((ms, label)) => {
                start(s, ms, label);
                in_sight(s, tx);
                if let Page::Timers(q) = s.page_mut() {
                    refill(q, "");
                }
            }
            None => s.complain("That is not a time", "Try “25 min”, “1h30” or “90s tea”.", tx),
        },
        Key::Down | Key::Up if n > 0 => {
            s.timers.sel = (sel + if ev.key == Key::Down { 1 } else { n - 1 }) % n;
            in_sight(s, tx);
        }
        Key::Command('d') => {
            if sel < n {
                s.timers.list.remove(sel);
                s.timers.sel = sel.min(n.saturating_sub(2));
            }
        }
        Key::Command('s') => stopwatch(s),
        Key::Command('l') => {
            if s.timers.since.is_some() {
                let t = s.timers.watch(unix_ms());
                s.timers.laps.insert(0, t);
            }
        }
        Key::Command('r') => {
            if s.timers.since.is_none() {
                (s.timers.had, s.timers.laps) = (0, vec![]);
            }
        }
        _ => return false,
    }
    let _ = tx.clock();
    true
}

/// Rings what is due and asks to be woken for what comes next: only then, unless it is on screen.
pub fn tick(s: &mut State, tx: &mut Tx) -> bool {
    if s.timers.list.is_empty() && s.timers.since.is_none() {
        return false;
    }
    let now = unix_ms();
    let mut due = vec![];
    s.timers.list.retain(|t| {
        let rings = t.ends.is_some_and(|e| e <= now);
        if rings {
            due.push(t.clone());
        }
        !rings
    });
    s.timers.sel = s.timers.sel.min(s.timers.list.len().saturating_sub(1));
    for t in &due {
        ring(s, t, tx);
    }
    let shown = s.visible && matches!(s.page(), Page::Timers(_));
    let next = s.timers.list.iter().filter_map(|t| t.ends).min().map(|e| e.saturating_sub(now));
    let wait = if shown && s.timers.since.is_some() {
        Some(100)
    } else if shown && next.is_some() {
        next.map(|n| (n % 1000 + 5).min(1000))
    } else {
        next
    };
    if let Some(ms) = wait {
        tx.wake_after(Duration::from_millis(ms.max(5)));
    }
    shown || !due.is_empty()
}

fn ring(s: &mut State, t: &Timer, tx: &mut Tx) {
    let title = if t.label.is_empty() { "Time is up".to_owned() } else { format!("Time is up: {}", t.label) };
    let body = format!("{} have passed.", clock::span(t.total, false));
    // Its own, or the next one to ring would take its place before anybody saw it.
    crate::host::notify(&format!("bloodshed.timer.{}", t.ends.unwrap_or_default()), &title, &body, true);
    s.tell(title, body, tx);
}

pub fn draw(s: &State, q: &TextEdit) -> El {
    let now = unix_ms();
    let t = &s.timers;
    let mut left = col()
        .key("timers")
        .role("listbox")
        .label("Timers")
        .w(430.0)
        .h_full()
        .padding(10.0)
        .gap(2.0)
        .scroll(ScrollSpec::default());
    if !q.text.trim().is_empty() {
        let say = read_timer(&q.text).map_or("Type a time first, then a name if you like".to_owned(), |(ms, label)| {
            if label.is_empty() {
                format!("Enter starts {}", span(ms, false))
            } else {
                format!("Enter starts {} for “{}”", span(ms, false), ui::clip_text(&label, 40))
            }
        });
        left = left.child(
            row()
                .w_full()
                .h(36.0)
                .px(14.0)
                .items_center()
                .child(text(say).font(look::BODY).color(ink().ash).role("status")),
        );
    }
    if t.list.is_empty() && q.text.is_empty() {
        left = left.child(ui::notice("timer", "No timers", "Type a time above and press Enter.").w_full());
    }
    for (i, timer) in t.list.iter().enumerate() {
        let on = i == t.sel;
        let left_ms = timer.left(now);
        // Round up, so a fresh minute reads 1:00 and the last second reads 0:01.
        let shown = span(left_ms.div_ceil(1000) * 1000, false);
        let name =
            if timer.label.is_empty() { format!("{} timer", span(timer.total, false)) } else { timer.label.clone() };
        let part = 1.0 - left_ms as f32 / timer.total.max(1) as f32;
        left = left.child(
            look::cell(
                col()
                    .w_full()
                    .h(62.0)
                    .px(14.0)
                    .pt(9.0)
                    .gap(7.0)
                    .child(
                        row()
                            .w_full()
                            .items_center()
                            .gap(10.0)
                            .child(text(name.clone()).font(look::TITLE).color(ink().bone).shrink().truncate())
                            .child(
                                text(if timer.ends.is_none() { "Paused" } else { "" })
                                    .font(look::NOTE)
                                    .color(look::faint(on))
                                    .nowrap(),
                            )
                            .child(spacer())
                            .child(text(shown.clone()).font(look::PAGE).color(ink().bone).nowrap()),
                    )
                    .child(el().w_full().h(3.0).radius(1.5).fill(ink().bone.alpha(0.16)).child(
                        el().h(3.0).radius(1.5).w(382.0 * part.clamp(0.0, 1.0)).fill(if on {
                            ink().bone
                        } else {
                            ink().arterial
                        }),
                    )),
                on,
            )
            .key(format!("timer-{i}"))
            .role("option")
            .a11y_selected(on)
            .label(format!("{name}, {shown} left"))
            .on_press(move |s: &mut State, _: &mut Tx| {
                if s.timers.sel == i {
                    pause(s, i);
                } else {
                    s.timers.sel = i;
                }
            }),
        );
    }
    let ms = t.watch(now);
    let mut right = col()
        .w_full()
        .h_full()
        .padding(20.0)
        .gap(10.0)
        .items_center()
        .child(look::head("Stopwatch").color(ink().ash))
        .child(text(span(ms, true)).font(look::ANSWER).color(ink().bone).role("timer").label("Stopwatch"));
    if !t.laps.is_empty() {
        let mut laps = col().key("laps").w_full().grow(1.0).min_h(0.0).gap(6.0).pt(8.0).scroll(ScrollSpec::default());
        for (i, lap) in t.laps.iter().enumerate() {
            let before = t.laps.get(i + 1).copied().unwrap_or(0);
            laps = laps.child(
                row()
                    .w_full()
                    .child(text(format!("Lap {}", t.laps.len() - i)).font(look::BODY).color(ink().ash))
                    .child(spacer())
                    .child(text(span(lap - before, true)).font(look::MONO).color(ink().bone)),
            );
        }
        right = right.child(laps);
    }
    look::split(left, right)
}
