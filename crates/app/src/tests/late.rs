//! Whatever is pressed, and however late or mixed up the answers come: the list ends with the rows
//! for what the field says, and only a row the user meant is ever run.

use super::{dressing_room, event};
use crate::api::QualityChoice;
use crate::desk::{Desk, EngineJob, News, Slow};
use crate::scenes;
use crate::state::State;
use bloodshed_engine::{Action, IngestKind, Results, Row, RowKind, Scope};
use rune::{App, Env, Key, KeyEvent, Runtime};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Type(char),
    Press(&'static str),
    Click(u8),
    View(&'static str),
    /// Something appears or goes in the world, and the list is asked for again.
    Change(u8),
    Hide,
    Show,
    /// The engine takes up its next job.
    Work,
    /// One of the finished answers arrives, not always the oldest.
    Land(u8),
}

/// Small and even, and the same on every machine.
pub struct Dice(pub u64);
impl Dice {
    pub fn roll(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % sides
    }
    fn step(&mut self) -> Step {
        let n = self.roll(8) as u8;
        match self.roll(20) {
            0..=3 => Step::Type(['a', 'b'][usize::from(n % 2)]),
            4 => Step::Press("backspace"),
            5..=6 => Step::Press("down"),
            7 => Step::Press("up"),
            8..=9 => Step::Press("enter"),
            10 => Step::Press(["escape", "ctrl+k", "alt+2"][usize::from(n % 3)]),
            11 => Step::Click(n),
            12 => Step::View(["clipboard", "files"][usize::from(n % 2)]),
            13 => Step::Change(n),
            14 => [Step::Hide, Step::Show][usize::from(n % 2)],
            15..=17 => Step::Work,
            _ => Step::Land(n),
        }
    }
}

const NAMES: [&str; 8] = ["a", "b", "ab", "ba", "aab", "abb", "bab", "aabb"];

/// What the engine finds: another order for every text, the same row under the same number.
fn found(scope: Scope, text: &str, world: u8) -> Vec<u64> {
    let mut ids: Vec<u64> =
        (0..8).filter(|i| world & (1 << i) != 0 && NAMES[*i as usize].contains(text)).map(|i| i + 1).collect();
    let salt = text.bytes().map(u64::from).sum::<u64>() + scope as u64;
    ids.sort_by_key(|id| (id * 5 + salt * 3) % 11);
    ids
}
fn row(id: u64) -> Row {
    let action = |id, label: &str| Action { id, label: label.into(), shortcut: String::new() };
    Row {
        id,
        kind: RowKind::File,
        section: 1,
        flags: 0,
        score: 0,
        title: NAMES[id as usize - 1].into(),
        subtitle: String::new(),
        icon: String::new(),
        accessory: String::new(),
        matches: vec![],
        actions: vec![action(1, "Open"), action(2, "Copy")],
    }
}

/// What the user can tell from looking.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    depth: usize,
    scope: Scope,
    text: String,
    on: Option<u64>,
    shown: u64,
}

struct Game<'a> {
    rt: &'a mut Runtime<State>,
    slow: Slow,
    world: u8,
    /// Answers worked out and not delivered, and the question every number belongs to.
    done: Vec<News>,
    asked: HashMap<u64, (Scope, String, Vec<u64>)>,
    /// The user chose the row themselves since the text last changed.
    chose: bool,
    left: HashMap<usize, bool>,
    /// Enter came before the rows did.
    armed: bool,
    acts: Vec<u64>,
}

impl Game<'_> {
    fn look(&self) -> Option<Look> {
        let s = &self.rt.state;
        s.list().map(|l| Look {
            depth: s.stack.len(),
            scope: l.scope,
            text: l.query.text.clone(),
            on: l.row().map(|r| r.id),
            shown: l.shown,
        })
    }
    /// The rows on screen are for what the field says.
    fn right(&self, at: &Look) -> bool {
        self.asked.get(&at.shown).is_some_and(|(scope, text, _)| *scope == at.scope && *text == at.text)
    }
    fn work(&mut self) -> bool {
        let Some(job) = self.slow.next() else { return false };
        match job {
            EngineJob::Query { seq, scope, text, .. } => {
                let ids = found(scope, &text, self.world);
                let rows = ids.iter().map(|id| row(*id)).collect();
                self.asked.insert(seq, (scope, text, ids));
                self.done.push(News::Rows { seq, rows: Ok(Results { rows, elapsed_us: 1 }) });
            }
            EngineJob::Act { row, .. } => self.acts.push(row),
            EngineJob::Call { slot, seq, .. } => {
                self.done.push(News::Reply { slot, seq, value: Err("nothing here".into()) });
            }
            EngineJob::Ingest { .. } => {}
        }
        true
    }
    /// Everything pressed so far that wants a row run has said so by now.
    fn acts(&mut self) -> Vec<u64> {
        let mut rest = vec![];
        while let Some(job) = self.slow.next() {
            if let EngineJob::Act { row, .. } = job { self.acts.push(row) } else { rest.push(job) }
        }
        rest.into_iter().for_each(|job| self.rt.state.desk.ask(job));
        std::mem::take(&mut self.acts)
    }
    fn step(&mut self, step: Step) -> Result<(), String> {
        let (before, panel) = (self.look(), self.rt.state.actions.is_some());
        // Nobody presses a row that is not there. Keys may still come while the window leaves.
        let there = self.rt.state.visible;
        // The row this step runs at once, if it is one that runs a row.
        let mut now = None;
        let mut wants = |on: Option<u64>, seen: bool, armed: &mut bool| if seen { now = on } else { *armed = true };
        match step {
            Step::Type(c) => {
                self.rt.key(KeyEvent::from(Key::Text(c.to_string())));
            }
            Step::Press(key) => {
                if let Some(at) = before.as_ref().filter(|_| there) {
                    let seen = self.right(at) || self.chose;
                    match key {
                        // Nothing in the panel has what was typed there.
                        "enter" if panel && crate::input::found(&self.rt.state).is_empty() => {}
                        "enter" if at.on.is_some() || !seen => wants(at.on, seen, &mut self.armed),
                        "alt+2" if !panel => {
                            let second = self.rt.state.list().and_then(|l| l.rows.get(1)).map(|r| r.id);
                            if second.is_some() {
                                (now, self.chose, self.armed) = (second, true, false);
                            }
                        }
                        "ctrl+k" if !panel && !seen => self.armed = false,
                        "up" | "down" if !panel && at.on.is_some() => (self.chose, self.armed) = (true, false),
                        _ => {}
                    }
                }
                self.rt.key(event(key));
                self.rt.key_up(event(key));
            }
            Step::Click(n) => {
                let rows = self.rt.state.list().map(|l| l.rows.clone()).unwrap_or_default();
                if let Some(row) = rows.get(usize::from(n)).filter(|_| there && !panel) {
                    let id = row.id;
                    (now, self.chose, self.armed) = (Some(id), true, false);
                    self.rt.update(move |s, tx| crate::views::list::press(s, id, tx));
                }
            }
            Step::View(view) => self.rt.update(move |s, tx| {
                s.open_view(view, "", tx);
            }),
            Step::Change(n) => {
                self.world ^= 1 << n;
                self.slow.say(News::Ingested(IngestKind::Files));
                self.slow.say(News::Ingested(IngestKind::Clip));
            }
            Step::Hide => self.rt.update(|s, _| s.hide()),
            Step::Show => self.rt.update(|s, tx| s.show(None, tx)),
            Step::Work => {
                self.work();
            }
            Step::Land(n) => {
                if !self.done.is_empty() {
                    let news = self.done.remove(usize::from(n) % self.done.len());
                    self.slow.say(news);
                }
            }
        }
        self.rt.frame(1.0 / 60.0);
        let after = self.look();
        let page = |l: &Option<Look>| l.as_ref().map(|l| (l.depth, l.scope, l.text.clone()));
        let acts = self.acts();
        let Some(at) = after.clone() else { return Ok(()) };
        if let Some(panel) = self.rt.state.actions.as_ref().filter(|a| Some(a.row) != at.on) {
            return Err(format!("offers what {} can do, with {:?} selected", panel.row, at.on));
        }
        if let Some((_, _, ids)) = self.asked.get(&at.shown) {
            let rows: Vec<u64> = self.rt.state.list().unwrap().rows.iter().map(|r| r.id).collect();
            if *ids != rows {
                return Err(format!("shows {rows:?} as the answer {}, which was {ids:?}", at.shown));
            }
        }
        // What they chose on the page below, for when they come back to it.
        let left = self.left.get(&at.depth).copied().unwrap_or(false);
        if let Some(b) = before.as_ref().filter(|b| b.depth < at.depth) {
            self.left.insert(b.depth, self.chose);
        }
        let anew = before.as_ref().is_some_and(|b| b.shown > at.shown);
        if page(&before) != page(&after) || anew || !self.rt.state.visible {
            (self.chose, self.armed) = (false, false);
        }
        let landed = before.as_ref().is_none_or(|b| b.shown != at.shown && b.depth == at.depth);
        // The row they went to is gone.
        self.chose &= !landed || before.as_ref().is_some_and(|b| b.on == at.on);
        let first = at.on == self.asked.get(&at.shown).and_then(|a| a.2.first().copied());
        // Going back finds the page as it was left.
        let back = before.as_ref().is_some_and(|b| b.depth > at.depth);
        if back && self.rt.state.visible {
            self.chose = left;
        }
        // The first answer to a new text puts the best match under Enter.
        let new = landed && self.right(&at) && !before.as_ref().is_some_and(|b| self.right(b));
        if new && !self.chose && !first {
            return Err(format!("{:?} is under Enter, not the best match for “{}”", at.on, at.text));
        }
        let due = if self.armed && new { at.on } else { now };
        if self.armed && new {
            self.armed = false;
        }
        if acts != due.into_iter().collect::<Vec<_>>() {
            return Err(format!("ran {acts:?}, not {due:?}"));
        }
        Ok(())
    }
    fn end(&mut self) -> Result<(), String> {
        for _ in 0..200 {
            let busy = self.work();
            if self.done.is_empty() && !busy {
                break;
            }
            self.step(Step::Land(0))?;
        }
        let Some(at) = self.look() else { return Ok(()) };
        let (rows, right) = (
            self.rt.state.list().unwrap().rows.iter().map(|r| r.id).collect::<Vec<_>>(),
            found(at.scope, &at.text, self.world),
        );
        if rows == right { Ok(()) } else { Err(format!("ends with {rows:?} for “{}”, not {right:?}", at.text)) }
    }
}

fn play(rt: &mut Runtime<State>, steps: &[Step]) -> Result<(), String> {
    let (desk, slow) = Desk::slow();
    rt.update(move |s, tx| {
        let frame = std::mem::take(&mut s.frame);
        *s = State::new(desk, crate::host::Host::default());
        (s.frame, s.visible, s.settings.first_run_done) = (frame, true, true);
        s.settings.quality = QualityChoice::Low;
        s.requery();
        tx.focus("query", false);
    });
    rt.frame(1.0 / 60.0);
    let (done, asked, acts) = (vec![], HashMap::new(), vec![]);
    let mut game = Game { rt, slow, world: 0xff, done, asked, chose: false, left: HashMap::new(), armed: false, acts };
    for (n, step) in steps.iter().enumerate() {
        game.step(*step).map_err(|why| format!("step {}, {step:?}: {why}", n + 1))?;
    }
    game.end().map_err(|why| format!("at the end: {why}"))
}

#[test]
fn late_answers_never_show_or_run_the_wrong_row() {
    let _turn = dressing_room();
    let app = crate::window(App::new(scenes::spec()));
    let mut rt = app.headless_runtime(crate::ui::Fit::WHOLE.window(), Env::new(true, 1.0));
    rt.frame(0.1);
    let games = std::env::var("BLOODSHED_GAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(300);
    for seed in 1..=games {
        let mut dice = Dice(u64::wrapping_mul(seed, 0x9e37_79b9_7f4a_7c15) | 1);
        let mut steps: Vec<Step> = (0..4 + dice.roll(24)).map(|_| dice.step()).collect();
        let Err(mut why) = play(&mut rt, &steps) else { continue };
        // Leave out whatever is not needed to see it.
        let mut at = steps.len();
        while at > 0 {
            at -= 1;
            let mut fewer = steps.clone();
            fewer.remove(at);
            if let Err(still) = play(&mut rt, &fewer) {
                (steps, why, at) = (fewer, still, steps.len() - 1);
            }
        }
        panic!("game {seed}: {steps:?}\n{why}");
    }
}
