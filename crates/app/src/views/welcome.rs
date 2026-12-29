//! The first run: hello, pick the hotkey, go. Escape skips it at any point.

use crate::look::{self, Press, ink};
use crate::state::{Page, State};
use crate::ui;
use rune::{El, Key, KeyEvent, Tx, col, el, row, text};

/// The least height of the panel that has room for the heart.
const HEART_FROM: f32 = 370.0;
/// The least height of a line of keys: a keycap with a little air.
const LINE: f32 = 24.0;

#[derive(Default)]
pub struct WelcomePage {
    pub step: usize,
    pub recording: bool,
    pub trouble: Option<String>,
}

impl WelcomePage {
    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.recording {
            return vec![("Keep the old one", "escape")];
        }
        vec![("Skip", "escape"), (if self.step == 2 { "Start" } else { "Next" }, "enter")]
    }
}

fn page(s: &mut State) -> Option<&mut WelcomePage> {
    if let Page::Welcome(p) = s.page_mut() { Some(p) } else { None }
}

pub fn finish(s: &mut State, tx: &mut Tx) {
    if !s.settings.first_run_done {
        s.change(tx, |set| set.first_run_done = true);
    }
    s.back(tx);
}

fn next(s: &mut State, tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    if p.step == 2 {
        return finish(s, tx);
    }
    p.step += 1;
    tx.focus("welcome-go", false);
}

/// GNOME did what its button asks. Enter goes on from here, and no longer takes it back.
pub fn gnome_done(s: &mut State, tx: &mut Tx) {
    let refused = s.gnome.as_ref().is_none_or(|g| g.refused.is_some());
    if page(s).is_some() && !refused && tx.focused().is_some_and(|k| k.contains("gnome-key")) {
        tx.focus("welcome-go", false);
    }
}

pub fn record(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        if let Some(p) = page(s) {
            (p.recording, p.trouble) = (false, None);
        }
        return true;
    }
    if let Some(heard) = crate::views::settings::heard(s, ev, "", tx) {
        recorded(s, heard, tx);
    }
    true
}

pub fn recorded(s: &mut State, chord: Result<String, String>, tx: &mut Tx) {
    match chord {
        Err(why) => {
            if let Some(p) = page(s) {
                p.trouble = Some(why);
            }
        }
        Ok(chord) => {
            if let Some(p) = page(s) {
                (p.recording, p.trouble) = (false, None);
            }
            s.change(tx, |set| set.hotkey = chord);
        }
    }
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        // A button with the keyboard's focus presses itself.
        Key::Enter
            if !tx.key_repeat()
                && !tx.focused().is_some_and(|k| {
                    ["welcome-hotkey", "copy-command", "gnome-key"].iter().any(|own| k.contains(own))
                }) =>
        {
            next(s, tx)
        }
        Key::Left if page(s).is_some_and(|p| p.step > 0) => {
            if let Some(p) = page(s) {
                p.step -= 1;
            }
        }
        Key::Right if page(s).is_some_and(|p| p.step < 2) => next(s, tx),
        _ => return false,
    }
    true
}

/// Air between two parts: `most` of it, and on a short window down to `least`.
fn air(most: f32, least: f32) -> El {
    el().h(most).min_h(least).shrink()
}

/// The parts of a step from top to bottom. On a short window the heart gets smaller first and with
/// it the air, never the text; what still does not fit scrolls. See `air`.
pub fn draw(s: &State, p: &WelcomePage) -> El {
    let say =
        |t: &str| text(t.to_owned()).font(look::BODY).color(ink().ash).align(rune::Align::Center).wrap().max_w(440.0);
    let head = |t: &str| text(t.to_owned()).font(look::PAGE).color(ink().bone).role("heading").level(1);
    let mut parts: Vec<El> = Vec::new();
    match p.step {
        0 => {
            // Smaller than this it is a smudge, and the name says the same.
            if ui::fit(s).panel.1 >= HEART_FROM {
                let come = bloodshed_forge::motion::Move::Open.transition(s.reduced_motion());
                let heart = look::crest(150.0).h_full();
                parts.push(el().w(150.0).h(150.0).min_h(44.0).shrink_by(4.0).transition(come).child(heart));
                parts.push(air(12.0, 8.0));
            }
            parts.push(look::wordmark());
            parts.push(air(12.0, 4.0));
            let what = "Everything on this computer, a few letters away.";
            parts.push(text(what).font(look::QUERY).color(ink().bone).align(rune::Align::Center));
            parts.push(air(12.0, 6.0));
            parts.push(say("Open apps and files, move windows, find what you copied, work things out. All of it by keyboard, and none of it leaves this computer."));
        }
        1 => {
            let help = super::settings::desktop_key(s);
            // What has to be done on this desktop comes before what is only good to know.
            let brief = help.is_some() && ui::fit(s).panel.1 < 480.0;
            parts.push(head("Pick your hotkey"));
            parts.push(air(16.0, 6.0));
            if !brief {
                parts.push(say("It shows and hides Bloodshed from anywhere."));
                parts.push(air(16.0, 8.0));
            }
            let ask = |s: &mut State, _: &mut Tx| {
                if let Some(p) = page(s) {
                    (p.recording, p.trouble) = (true, None);
                }
            };
            parts.push(super::settings::recorder(
                "welcome-hotkey".into(),
                "Hotkey",
                &s.settings.hotkey,
                p.recording,
                ask,
            ));
            if !brief {
                parts.push(air(16.0, 8.0));
                parts.push(say(if p.recording {
                    "Press the keys you want, all at once."
                } else {
                    "Click it to choose other keys. You can change it later in Settings."
                }));
            }
            if let Some(why) = &p.trouble {
                parts.push(air(16.0, 6.0));
                parts.push(text(why.clone()).font(look::NOTE).color(ink().ember).role("alert"));
            }
            if let Some(help) = help {
                parts.push(air(16.0, 6.0));
                parts.push(el().w(480.0).child(help));
            }
        }
        _ => {
            parts.push(head("That is all there is to learn"));
            parts.push(air(18.0, 6.0));
            let line = |keys: &[String], what: &str| {
                let mut caps = row().w(130.0).gap(5.0).justify_end();
                for k in keys {
                    caps = caps.child(look::cap(k));
                }
                let what = text(what.to_owned()).font(look::BODY).color(ink().bone);
                row().gap(16.0).h(30.0).min_h(LINE).shrink().items_center().child(caps).child(what)
            };
            let caps = |k: &str| crate::keys::caps(k);
            let all = [
                (crate::keys::hotkey_caps(&s.settings.hotkey), "Show or hide"),
                (vec!["↑".into(), "↓".into()], "Choose"),
                (vec!["Enter".into()], "Open"),
                (caps("ctrl+k"), "See what else a result can do"),
                (vec!["Esc".into()], "Clear, go back, close"),
                (caps("ctrl+,"), "Settings"),
            ];
            let lines = col().h(30.0 * all.len() as f32).min_h(LINE * all.len() as f32).shrink();
            parts.push(all.iter().fold(lines, |lines, (keys, what)| lines.child(line(keys, what))));
        }
    }
    // The parts are the scrolling room's own children: they give way first, and then it scrolls.
    let mut room = col()
        .key(format!("welcome-room-{}", p.step))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(rune::ScrollSpec::default())
        .child(el().grow(1.0));
    for (i, part) in parts.into_iter().enumerate() {
        room = room.child(part.key(format!("welcome-part-{i}")));
    }
    room = room.child(el().grow(1.0));
    let mut dots = row().key("welcome-dots").gap(8.0).role("status").label(format!("Step {} of 3", p.step + 1));
    for i in 0..3 {
        dots = dots.child(el().size(7.0, 7.0).radius(3.5).fill(if i == p.step {
            ink().arterial
        } else {
            ink().ash.alpha(0.35)
        }));
    }
    col()
        .key("welcome")
        .w_full()
        .h_full()
        .pb(20.0)
        .items_center()
        .child(room)
        .child(el().h(14.0))
        .child(dots)
        .child(el().h(16.0))
        .child(ui::button("welcome-go", if p.step == 2 { "Start" } else { "Next" }, Press::Main, next))
}
