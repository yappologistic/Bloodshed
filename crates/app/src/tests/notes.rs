//! Whatever was typed into a note is on disk or still waiting to get there, for any order of
//! typing, switching, leaving, hiding, failing saves and quitting.

use super::{Play, event, late::Dice};
use crate::desk::{Desk, EngineJob, News, Slow};
use crate::host::Ask;
use crate::scenes;
use crate::state::{Page, State};
use rune::{App, Env, Key, KeyEvent, Runtime};
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct Desktop {
    rt: Runtime<State>,
    engine: Slow,
    /// What the engine has written down, by key.
    disk: BTreeMap<String, String>,
    /// The newest text of every note, as the field showed it.
    typed: Vec<String>,
    letters: u32,
}

impl Desktop {
    fn new() -> Self {
        let (desk, engine) = Desk::slow();
        let app = crate::window(App::new(crate::spec()).init(move || scenes::over(desk)));
        let rt = app.headless_runtime(crate::ui::Fit::WHOLE.window(), Env::new(true, 1.0));
        let disk = BTreeMap::from([("k1".into(), "old".into()), ("k2".into(), "older".into())]);
        let mut all = Self { rt, engine, disk, typed: vec![], letters: 0 };
        all.frames(3);
        all
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.rt.frame(1.0 / 60.0);
        }
    }
    fn body(&self) -> Option<String> {
        if let Page::Notes(p) = self.rt.state.page() { Some(p.body.text.clone()) } else { None }
    }
    fn letter(&mut self) {
        let Some(before) = self.body() else { return };
        self.letters += 1;
        self.rt.key(KeyEvent::from(Key::Text(format!("<{}>", self.letters))));
        self.frames(1);
        let after = self.body().unwrap_or_default();
        if after != before {
            self.typed.retain(|t| *t != before);
            self.typed.push(after);
        }
    }
    /// The engine takes up its next job, and what comes of it arrives.
    fn work(&mut self, works: bool) -> bool {
        let Some(job) = self.engine.next() else { return false };
        if let EngineJob::Call { slot, seq, name, body } = job {
            let value = match name {
                "note.list" => Ok(Value::Array(
                    self.disk.iter().map(|(key, text)| json!({ "key": key, "text": text, "stamp": 1 })).collect(),
                )),
                "note.save" if !works => Err("The disk is full.".into()),
                "note.save" => {
                    let new = format!("k{}", self.disk.len() + 1);
                    let key = body["key"].as_str().filter(|k| !k.is_empty()).unwrap_or(&new).to_owned();
                    self.disk.insert(key.clone(), body["text"].as_str().unwrap().into());
                    Ok(json!({ "key": key }))
                }
                _ => return true,
            };
            self.engine.say(News::Reply { slot, seq, value });
            self.frames(1);
        }
        true
    }
    fn quits(&self) -> bool {
        self.rt.state.host.log.contains(&Ask::Quit)
    }
    fn check(&self, steps: &str) {
        for text in &self.typed {
            assert!(
                self.disk.values().any(|t| t == text)
                    || (!self.quits() && self.rt.state.unsaved.texts().any(|t| t == text)),
                "“{text}” is lost after {steps}; on disk {:?}",
                self.disk
            );
        }
    }
    fn press(&mut self, chord: &str) {
        self.rt.key(event(chord));
        self.rt.key_up(event(chord));
        self.frames(1);
    }
}

#[test]
fn the_end_of_the_program_waits_for_the_last_letters() {
    let mut p = Play::new();
    p.open("notes").press("ctrl+n").type_in("milk");
    p.rt.update(|s, _| crate::views::notes::last_words(s, std::time::Duration::from_secs(1)));
    assert!(p.diary.take().iter().any(|l| l.starts_with("call note.save") && l.contains("milk")));
    assert!(!p.rt.state.unsaved.any(), "the disk had answered");
}

#[test]
fn the_arrows_go_from_note_to_note() {
    let mut d = Desktop::new();
    d.rt.update(|s, tx| _ = s.open_view("notes", "", tx));
    while d.work(true) {}
    for (chord, text) in [("alt+down", "older"), ("alt+up", "old")] {
        d.press(chord);
        assert_eq!(d.body().as_deref(), Some(text));
    }
}

#[test]
fn nothing_typed_into_a_note_is_ever_lost() {
    for seed in 1..=80 {
        let mut dice = Dice(seed * 0x9E37_79B9);
        let mut d = Desktop::new();
        let mut steps = String::new();
        for _ in 0..60 {
            let n = dice.roll(24);
            steps += &format!("{n} ");
            match n {
                0..=6 => d.letter(),
                7 => d.press("alt+down"),
                8 => d.press("alt+up"),
                9 => d.press("ctrl+n"),
                10 => d.press("escape"),
                11 => d.rt.update(|s, _| s.hide()),
                12 => d.rt.update(|s, tx| s.show(None, tx)),
                13..=14 => d.rt.update(|s, tx| {
                    if !matches!(s.page(), Page::Notes(_)) {
                        s.open_view("notes", "", tx);
                    }
                }),
                15..=18 => _ = d.work(true),
                19..=20 => _ = d.work(false),
                21 => _ = d.rt.frame(0.7),
                22 => _ = d.rt.frame(5.5),
                _ => {
                    let mut warned = false;
                    d.rt.update(|s, tx| {
                        warned = s.unsaved.warned(tx.clock());
                        crate::views::notes::quit(s, tx.clock());
                    });
                    if warned && d.quits() {
                        break;
                    }
                }
            }
            d.frames(1);
            d.check(&steps);
            if d.quits() {
                break;
            }
        }
        if d.quits() {
            continue;
        }
        // Once the disk works again, a quit gets everything there and then ends the program.
        d.rt.update(|s, tx| crate::views::notes::quit(s, tx.clock()));
        while d.work(true) {}
        d.rt.frame(5.5);
        d.frames(1);
        while d.work(true) {}
        d.check(&format!("{steps}and quitting"));
    }
}
