//! The first run: hello, pick the hotkey, go. Escape skips it at any point.

use crate::look::{self, Press, ink};
use crate::state::{Page, State};
use crate::ui;
use rune::{El, Key, KeyEvent, Tx, col, el, row, text};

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

pub fn draw(s: &State, p: &WelcomePage) -> El {
    let say =
        |t: &str| text(t.to_owned()).font(look::BODY).color(ink().ash).align(rune::Align::Center).wrap().max_w(440.0);
    let head = |t: &str| text(t.to_owned()).font(look::PAGE).color(ink().bone).role("heading").level(1);
    let body = match p.step {
        0 => col().center().gap(12.0)
            .child(el().key("crest").transition(bloodshed_forge::motion::Move::Open.transition(s.reduced_motion())).child(look::crest(150.0)))
            .child(look::wordmark())
            .child(text("Everything on this computer, a few letters away.").font(look::QUERY).color(ink().bone).align(rune::Align::Center))
            .child(say("Open apps and files, move windows, find what you copied, work things out. All of it by keyboard, and none of it leaves this computer.")),
        1 => {
            let mut out = col().center().gap(16.0).child(head("Pick your hotkey")).child(say("It shows and hides Bloodshed from anywhere."))
                .child(super::settings::recorder("welcome-hotkey".into(), "Hotkey", &s.settings.hotkey, p.recording, |s, _| if let Some(p) = page(s) { (p.recording, p.trouble) = (true, None); }))
                .child(say(if p.recording { "Press the keys you want, all at once." } else { "Click it to choose other keys. You can change it later in Settings." }));
            if let Some(why) = &p.trouble { out = out.child(text(why.clone()).font(look::NOTE).color(ink().ember).role("alert")); }
            if let Some(help) = super::settings::desktop_key(s) { out = out.child(el().w(480.0).child(help)); }
            out
        }
        _ => {
            let line = |keys: &[&str], what: &str| {
                let mut caps = row().w(130.0).gap(5.0).justify_end();
                for k in keys { caps = caps.child(look::cap(k)); }
                row().gap(16.0).h(30.0).items_center().child(caps).child(text(what.to_owned()).font(look::BODY).color(ink().bone))
            };
            let hotkey = crate::keys::hotkey_caps(&s.settings.hotkey);
            let hotkey: Vec<&str> = hotkey.iter().map(String::as_str).collect();
            let more = crate::keys::caps("ctrl+k");
            let set = crate::keys::caps("ctrl+,");
            col().center().gap(18.0).child(head("That is all there is to learn"))
                .child(col().child(line(&hotkey, "Show or hide")).child(line(&["↑", "↓"], "Choose")).child(line(&["Enter"], "Open"))
                    .child(line(&[&more[0], &more[1]], "See what else a result can do")).child(line(&["Esc"], "Clear, go back, close")).child(line(&[&set[0], &set[1]], "Settings")))
        }
    };
    let mut dots = row().gap(8.0).role("status").label(format!("Step {} of 3", p.step + 1));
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
        .child(el().w_full().grow(1.0).min_h(0.0).center().child(body))
        .child(dots)
        .child(el().h(16.0))
        .child(ui::button("welcome-go", if p.step == 2 { "Start" } else { "Next" }, Press::Main, next))
}
