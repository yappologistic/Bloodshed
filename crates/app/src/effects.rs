//! The one place an engine [`Effect`] becomes something the machine does.

use crate::api;
use crate::desk::{EngineJob, News, Slot};
use crate::state::{Hold, HoldStage, State};
use bloodshed_engine::{Effect, Record};
use bloodshed_platform::{Failure, System, flag};
use rune::Tx;
use serde_json::json;
use std::time::{Duration, Instant};

/// What a held key sends when it was this side that asked.
const AGREED: &str = "yes";

fn final_words(verb: &str) -> Option<&'static str> {
    match verb {
        "restart" => Some("Restart the computer? Unsaved work is lost."),
        "shutdown" => Some("Shut the computer down? Unsaved work is lost."),
        "logout" => Some("Log out? Unsaved work is lost."),
        _ => None,
    }
}

/// Performs `effects` in order. `from` is the row and action they came from, for a question that
/// has to be asked before they are; `agreed` says it was asked and the user meant it.
pub fn perform(s: &mut State, effects: Vec<Effect>, from: Option<(u64, u16)>, agreed: bool, tx: &mut Tx) {
    let asks = effects.iter().any(|e| matches!(e, Effect::Confirm { .. }));
    for effect in effects {
        match effect {
            Effect::OpenPath(p) => {
                s.hide();
                s.desk.os("open that", move |os| os.open_path(&p));
            }
            Effect::OpenUrl(u) => {
                s.hide();
                s.desk.os("open that link", move |os| os.open_url(&u));
            }
            Effect::LaunchApp(key) => {
                let token = tx.activation_token().map(str::to_owned);
                s.hide();
                s.desk.os("start that app", move |os| {
                    os.set_activation_token(token);
                    os.launch_app(&key)
                });
            }
            Effect::CopyText(text) => {
                tx.copy(text);
                s.tell("Copied", "", tx);
            }
            Effect::PasteText { text, back } => {
                tx.copy(text);
                paste(s, back);
            }
            Effect::PasteClip(key) => crate::clip::fetch(s, &key, true),
            Effect::CopyClip(key) => crate::clip::fetch(s, &key, false),
            Effect::FocusWindow(key) => {
                s.hide();
                s.desk.os("switch to that window", move |os| os.focus_window(&key));
            }
            Effect::MoveWindow(key, to) => {
                s.hide();
                s.desk.os("move that window", move |os| {
                    let key = if key.is_empty() { active(os)? } else { key };
                    os.move_window(&key, to)
                });
            }
            Effect::KillProcess { pid, force } => {
                s.desk.os("stop that process", move |os| os.kill(pid, force));
                crate::index::processes(s);
            }
            // Most systems do these at once. Unless the question was already answered, ask it.
            Effect::System(verb) if !agreed && final_words(&verb).is_some() => {
                if let Some((row, action)) = from {
                    question(s, row, action, final_words(&verb).unwrap_or_default().to_owned(), AGREED.into(), tx);
                }
            }
            Effect::System(verb) => system(s, &verb, tx),
            Effect::RunScript { path, args } => crate::scripts::run(s, path, args),
            Effect::PushView { view, arg } => {
                // Run by its hotkey, it finds the window hidden.
                if !s.visible && !is_overlay(&view) {
                    s.show(None, tx);
                }
                if !s.open_view(&view, &arg, tx) {
                    s.complain("That page does not exist", view, tx);
                }
            }
            Effect::Toast { title, body } => s.tell(title, body, tx),
            Effect::Reveal(p) => {
                s.hide();
                s.desk.os("show that in its folder", move |os| os.reveal(&p));
            }
            Effect::Hide => s.hide(),
            Effect::Confirm { prompt, token } => {
                if let Some((row, action)) = from {
                    question(s, row, action, prompt, token, tx);
                }
            }
        }
    }
    // Pinning, deleting and the like change what the list should say.
    if !asks && s.visible {
        s.requery();
    }
}

/// Asks on the row itself, where the answer is given. A command run by its hotkey has no row on
/// screen yet: it is looked up by name first, and asks again from there.
fn question(s: &mut State, row: u64, action: u16, prompt: String, token: String, tx: &mut Tx) {
    let there = s.visible && s.list().and_then(|l| l.row()).is_some_and(|r| r.id == row);
    let command = s.commands.iter().find(|c| c.id == row.to_string()).map(|c| c.title.clone());
    if let Some(title) = command.filter(|t| !there && s.list().is_none_or(|l| l.query.text != *t)) {
        s.show(None, tx);
        s.search(&title, tx);
        if let Some(list) = s.list_mut() {
            list.eager = Some(crate::views::list::Eager::Row(row));
        }
        return;
    }
    tx.announce(&prompt, rune::LiveRegion::Assertive);
    s.hold = Some(Hold { row, action, token, prompt, stage: HoldStage::Asked });
}

/// After this, whoever chose it has moved on, and the keys could land anywhere. Tests may run on a
/// computer that is busy with other things.
pub const PASTE_WITHIN: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 2 });

/// Whether another window than `under` is certainly in front. Some desktops know a window only by
/// its title, which changes: a window that is gone, with the same app in front, may still be the one.
fn elsewhere(os: &dyn bloodshed_platform::Platform, under: &Record) -> bool {
    let all = os.windows().unwrap_or_default();
    let front = all.iter().find(|w| w.flags & flag::ACTIVE != 0);
    front
        .is_some_and(|f| f.key != under.key && (f.subtitle != under.subtitle || all.iter().any(|w| w.key == under.key)))
}

/// Puts what was just copied into the app underneath, and the cursor `back` characters from its end.
pub fn paste(s: &mut State, back: u32) {
    let (chosen, under) = s.aim.take().unwrap_or_else(|| (Instant::now(), s.under.clone()));
    s.hide();
    s.desk.os("paste into the app underneath", move |os| {
        // The app needs a moment with the keyboard before it can take the shortcut.
        std::thread::sleep(Duration::from_millis(60));
        if chosen.elapsed() > PASTE_WITHIN {
            return Err(Failure::Failed("It took too long. It is copied, so you can paste it yourself.".into()));
        }
        if under.is_some_and(|under| elsewhere(os, &under)) {
            return Err(Failure::Failed(
                "Another window is in front now. It is copied, so you can paste it yourself.".into(),
            ));
        }
        os.paste(back)
    });
}

fn active(os: &dyn bloodshed_platform::Platform) -> bloodshed_platform::Result<String> {
    os.active_window()?
        .map(|w| w.key)
        .ok_or_else(|| bloodshed_platform::Failure::Failed("No window has the focus.".into()))
}

fn system(s: &mut State, verb: &str, tx: &mut Tx) {
    let what = match verb {
        "lock" => System::Lock,
        "sleep" => System::Sleep,
        "restart" => System::Restart,
        "shutdown" => System::ShutDown,
        "logout" => System::LogOut,
        "empty-trash" => System::EmptyTrash,
        "volume-up" => System::VolumeUp,
        "volume-down" => System::VolumeDown,
        "mute" => System::Mute,
        "keep-awake" => {
            s.keep_awake = !s.keep_awake;
            let on = s.keep_awake;
            s.desk.os("keep the computer awake", move |os| os.keep_awake(on));
            return s.tell(if on { "Keeping the computer awake" } else { "The computer may sleep again" }, "", tx);
        }
        "always-on-top" | "always-on-top-off" => {
            let on = verb == "always-on-top";
            s.hide();
            return s.desk.os("change which window stays on top", move |os| {
                let key = active(os)?;
                os.set_always_on_top(&key, on)
            });
        }
        "quit" => return crate::views::notes::quit(s, tx.clock()),
        // The engine saved one itself. Ours would undo it at the next change.
        "settings-changed" => {
            s.call(Slot::Settings, api::name::SETTINGS_GET, json!({}));
            return;
        }
        other => return s.complain("This version cannot do that", other, tx),
    };
    if !matches!(what, System::VolumeUp | System::VolumeDown | System::Mute | System::EmptyTrash) {
        s.hide();
    }
    let note = what == System::EmptyTrash;
    s.desk.deed(move |os| match os.system(what) {
        Ok(()) if note => Some(News::Told { title: "Trash emptied".into(), body: String::new() }),
        Ok(()) => None,
        Err(e) => Some(News::Failed { what: "do that".into(), why: e.to_string() }),
    });
}

/// Bit 0 of a row's flags: its actions need the work area of the screen the window is on.
const NEEDS_SCREEN: u16 = 1;

/// Asks the engine to run an action, finding out first what the action needs to know.
pub fn act(s: &mut State, row: u64, action: u16, flags: u16) {
    s.aim = Some((Instant::now(), s.under.clone()));
    if flags & NEEDS_SCREEN == 0 {
        return s.desk.ask(EngineJob::Act { row, action, arg: String::new() });
    }
    // Once this window is out of the way, the active one is the one to work on.
    let was = s.visible;
    s.hide();
    s.desk.deed(move |os| {
        if was {
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        let displays = os.displays().ok()?;
        let middle = active(os).and_then(|key| os.window_frame(&key)).ok().map(|f| (f.x + f.w / 2, f.y + f.h / 2));
        let holds = |r: &bloodshed_engine::Rect| {
            middle.is_some_and(|(x, y)| (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y))
        };
        let area = displays
            .iter()
            .find(|d| holds(&d.frame))
            .or(displays.iter().find(|d| d.primary))
            .or(displays.first())
            .map(|d| d.work_area);
        Some(match area {
            Some(r) => News::Act {
                row,
                action,
                arg: serde_json::json!({ "x": r.x, "y": r.y, "w": r.w, "h": r.h }).to_string(),
            },
            None => News::Failed { what: "move that window".into(), why: "No display was found.".into() },
        })
    });
}

/// Runs a command by its key, from a hotkey or `ctl run`. False if there is no such command.
pub fn run_command(s: &mut State, key: &str, tx: &mut Tx) -> bool {
    if let Some((row, flags)) =
        s.commands.iter().find(|c| c.key == key).and_then(|c| Some((c.id.parse().ok()?, c.flags)))
    {
        act(s, row, 1, flags);
        return true;
    }
    if s.open_view(key, "", tx) {
        if !is_overlay(key) {
            s.show(None, tx);
        }
        return true;
    }
    s.show(None, tx);
    s.complain("There is no such command", key, tx);
    false
}

pub fn is_overlay(view: &str) -> bool {
    matches!(view, "pick-color" | "ruler" | "capture" | "find-pointer")
}
