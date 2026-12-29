//! Every page in every state worth looking at, over a made-up machine. Only in debug builds:
//! `bloodshed --list-scenes`, then `bloodshed --scene root --snap root.png --scale 2`.

pub mod machine;

use crate::state::{Hold, HoldStage, Page, State, field};
use crate::{stage, ui, views};
use rune::{AppSpec, Tx};
use std::cell::Cell;

type Play = fn(&mut State, &mut Tx);
thread_local! { static PLAY: Cell<Option<Play>> = const { Cell::new(None) }; }

pub fn wanted(args: &[String]) -> bool {
    args.iter()
        .any(|a| matches!(a.as_str(), "--scene" | "--list-scenes" | "--snap" | "--tree" | "--strip" | "--script"))
}

/// A state over the made-up machine, with everything it asked for already answered.
pub fn state() -> State {
    over(machine::desk())
}
pub fn over(desk: crate::desk::Desk) -> State {
    let mut s = State::new(desk, crate::host::Host::default());
    s.visible = true;
    (s.settings.first_run_done, s.read) = (true, true);
    s.colors = ["#C4122B", "#1E6F5C", "#F2C14E", "#2D3142", "#EDE6DA", "#7A4988"].map(str::to_owned).to_vec();
    s.requery();
    s.call(crate::desk::Slot::Commands, crate::api::name::COMMAND_LIST, serde_json::json!({}));
    s.displays = machine::displays();
    s
}

pub fn spec() -> AppSpec<State> {
    AppSpec { scenes: SCENES, poll: Some(poll), init: state, ..crate::spec() }
}

fn poll(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(play) = PLAY.take() {
        settle(s, tx);
        play(s, tx);
        changed = true;
    }
    // The made-up engine answers at once, and an answer can lead to another question.
    for _ in 0..8 {
        if !crate::state::poll(s, t, tx) {
            break;
        }
        changed = true;
    }
    changed
}

pub fn run() {
    rune::run(spec());
}

fn typed(s: &mut State, text: &str) {
    if let Some(l) = s.list_mut() {
        l.query = field(text);
        l.query.focused = true;
    }
    s.requery();
}
fn settle(s: &mut State, tx: &mut Tx) {
    for _ in 0..8 {
        if !crate::state::poll(s, 0.0, tx) {
            break;
        }
    }
}
fn open(s: &mut State, view: &str, tx: &mut Tx) {
    s.open_view(view, "", tx);
    settle(s, tx);
}
fn pick(s: &mut State, n: usize, tx: &mut Tx) {
    views::list::select(s, n, tx);
    settle(s, tx);
}

/// Sets a scene by its name.
#[cfg(test)]
pub fn stage(name: &str, s: &mut State, tx: &mut Tx) {
    SCENES.iter().find(|(n, _)| *n == name).expect("a scene").1(s);
    PLAY.take().expect("a scene to play")(s, tx);
}

macro_rules! scenes {
    ($($name:literal => $play:expr),+ $(,)?) => {
        pub const SCENES: &[(&str, fn(&mut State))] = &[$(($name, |_| { let play: Play = $play; PLAY.set(Some(play)); })),+];
    };
}

scenes! {
    "root" => |_, _| {},
    "root-typed" => |s, _| typed(s, "fi"),
    "root-answer" => |s, _| typed(s, "129.50 * 1.2"),
    "root-second" => |s, tx| pick(s, 2, tx),
    "root-long" => |s, _| typed(s, "long"),
    "root-nothing" => |s, _| typed(s, "zzqx"),
    "root-error" => |s, _| typed(s, "!broken"),
    "root-low" => |s, _| s.settings.quality = crate::api::QualityChoice::Low,
    "root-large" => |s, _| s.settings.text_scale = 1.3,
    "root-small-screen" => |s, _| s.displays[0].work_area.h = 560,
    "actions" => |s, tx| { typed(s, "fi"); settle(s, tx); crate::input::open_actions(s, tx); },
    "actions-nothing" => |s, tx| { crate::input::open_actions(s, tx); if let Some(a) = &mut s.actions { a.query = field("dance"); } },
    "hold" => |s, tx| hold(s, false, tx),
    "hold-filling" => |s, tx| hold(s, true, tx),
    "toast" => |s, tx| s.tell("Copied", "", tx),
    "toast-bad" => |s, tx| s.complain("Could not start that app", "The program “/opt/very/long/path/to/a/program/that/is/gone/bin/start” was not found.", tx),
    "hotkey-trouble" => |s, _| s.hotkey_trouble = Some("Ctrl + Space: another app already uses it".into()),
    "files" => |s, tx| { open(s, "files", tx); typed(s, "report"); },
    "clipboard" => |s, tx| open(s, "clipboard", tx),
    "clipboard-image" => |s, tx| { open(s, "clipboard", tx); pick(s, 1, tx); },
    "clipboard-color" => |s, tx| { open(s, "clipboard", tx); pick(s, 2, tx); },
    "clipboard-long" => |s, tx| { open(s, "clipboard", tx); pick(s, 4, tx); },
    "clipboard-empty" => |s, tx| { machine::empty(); open(s, "clipboard", tx); },
    "emoji" => |s, tx| { open(s, "emoji", tx); pick(s, 13, tx); },
    "snippets" => |s, tx| open(s, "snippets", tx),
    "snippets-empty" => |s, tx| { machine::empty(); open(s, "snippets", tx); },
    "snippet-new" => |s, tx| open(s, "snippet", tx),
    "snippet-edit" => |s, tx| { s.open_view("snippet", "1", tx); settle(s, tx); },
    "snippet-trouble" => |s, tx| { open(s, "snippet", tx); views::form::save(s, tx); },
    "quicklinks" => |s, tx| open(s, "quicklinks", tx),
    "quicklink-new" => |s, tx| open(s, "quicklink", tx),
    "windows" => |s, tx| open(s, "windows", tx),
    "windows-empty" => |s, tx| { machine::empty(); open(s, "windows", tx); },
    "processes" => |s, tx| open(s, "processes", tx),
    "commands" => |s, tx| open(s, "commands", tx),
    "zones" => |s, tx| open(s, "zones", tx),
    "text" => |s, tx| { open(s, "text", tx); if let Page::Text(p) = s.page_mut() { p.input = field("the quick brown fox\nшвидка бура лисиця"); } views::text::run(s); },
    "text-empty" => |s, tx| open(s, "text", tx),
    "text-trouble" => |s, tx| { s.open_view("text", "json", tx); settle(s, tx); if let Page::Text(p) = s.page_mut() { p.input = field("{\"a\": 1,}"); } views::text::run(s); },
    "script-output" => |s, tx| s.push(Page::Text(Box::new(views::text::TextPage::reading("Disk space".into(), "Filesystem      Size  Used Avail Use%\n/dev/nvme0n1p2  468G  211G  234G  48%\n/dev/nvme0n1p1  511M   32M  480M   7%"))), tx),
    "qr" => |s, tx| { s.open_view("qr", machine::LINK, tx); },
    "qr-empty" => |s, tx| open(s, "qr", tx),
    "color" => |s, tx| open(s, "color", tx),
    "color-empty" => |s, tx| { s.colors.clear(); open(s, "color", tx); },
    "rename" => |s, tx| { open(s, "rename", tx); if let Page::Rename(p) = s.page_mut() { p.find = field("IMG_"); p.replace = field("Lisbon "); } views::rename::add(s, &machine::photos(), tx); },
    "rename-clash" => |s, tx| { open(s, "rename", tx); if let Page::Rename(p) = s.page_mut() { p.find = field("clash"); } views::rename::add(s, &machine::photos(), tx); },
    "rename-empty" => |s, tx| open(s, "rename", tx),
    "resize" => |s, tx| { open(s, "resize", tx); views::resize::images(s, machine::pictures(), 1, tx); if let Page::Resize(p) = s.page_mut() { p.width = field("1200"); } },
    "resize-empty" => |s, tx| open(s, "resize", tx),
    "hosts" => |s, tx| hosts(s, tx),
    "hosts-edit" => |s, tx| { hosts(s, tx); settle(s, tx); if let Some(ev) = ui::event("enter") { views::hosts::keys(s, &ev, tx); } },
    "notes" => |s, tx| open(s, "notes", tx),
    "notes-empty" => |s, tx| { machine::empty(); open(s, "notes", tx); },
    "timers" => |s, tx| { machine::timers(s); open(s, "timers", tx); },
    "timers-typed" => |s, tx| { open(s, "timers", tx); if let Page::Timers(q) = s.page_mut() { **q = field("25 min focus"); } },
    "timers-empty" => |s, tx| open(s, "timers", tx),
    "settings" => |s, tx| open(s, "settings", tx),
    "settings-recording" => |s, tx| { open(s, "settings", tx); if let Page::Settings(p) = s.page_mut() { p.recording = Some(String::new()); p.trouble = Some("Other apps need that one. Try another.".into()); } },
    "settings-trouble" => |s, tx| { s.hotkey_trouble = Some("This desktop does not let apps set global hotkeys.".into()); open(s, "settings", tx); },
    "settings-gnome" => |s, tx| { gnome(s, None, None); open(s, "settings", tx); },
    "settings-gnome-set" => |s, tx| { gnome(s, Some("ctrl+space"), None); open(s, "settings", tx); },
    "settings-gnome-taken" => |s, tx| { gnome(s, None, Some("GNOME already uses this key for “Switch to next input source”.")); open(s, "settings", tx); },
    "settings-problems" => |s, tx| {
        s.problems = vec!["The picture of a deleted clipping could not be removed: permission denied.".into()];
        open(s, "settings", tx);
    },
    "settings-appearance" => |s, tx| { s.seen.set(crate::state::Seen { software: true, ..Default::default() }); s.open_view("settings", "appearance", tx); },
    "settings-skin" => |s, tx| { s.open_view("settings", "appearance", tx); if let Page::Settings(p) = s.page_mut() { p.trying = Some(bloodshed_forge::Skin::Nightshade); } },
    "skin-reliquary" => |s, tx| { s.settings.skin = "reliquary".into(); s.dress(tx); },
    "skin-nightshade" => |s, tx| { s.settings.skin = "nightshade".into(); s.dress(tx); },
    "skin-ossuary" => |s, tx| { s.settings.skin = "ossuary".into(); s.dress(tx); },
    "skin-plague" => |s, tx| { s.settings.skin = "plague".into(); s.dress(tx); },
    "skin-ashen" => |s, tx| { s.settings.skin = "ashen".into(); s.dress(tx); },
    "settings-hotkeys" => |s, tx| { s.settings.hotkeys.insert("clipboard".into(), "ctrl+shift+v".into()); s.settings.aliases.insert("emoji".into(), "em".into()); s.open_view("settings", "hotkeys", tx); },
    "settings-clipboard" => |s, tx| { s.settings.clip_excluded = vec!["Banking".into(), "Private notes".into()]; s.open_view("settings", "clipboard", tx); },
    "settings-files" => |s, tx| { s.settings.file_roots = vec!["/home/mira/Documents".into(), "/home/mira/Projects/a rather long folder name that goes on and on/deeper/still".into()]; s.open_view("settings", "files", tx); },
    "settings-scripts" => |s, tx| { s.open_view("settings", "scripts", tx); },
    "settings-backup" => |s, tx| { s.open_view("settings", "backup", tx); },
    "welcome" => |s, tx| open(s, "welcome", tx),
    "welcome-hotkey" => |s, tx| welcome(s, 1, tx),
    "welcome-by-hand" => |s, tx| { s.hotkey_trouble = Some("This desktop does not let apps set global hotkeys.".into()); welcome(s, 1, tx); },
    "welcome-gnome" => |s, tx| { gnome(s, None, None); welcome(s, 1, tx); },
    "welcome-gnome-set" => |s, tx| { gnome(s, Some("ctrl+space"), None); welcome(s, 1, tx); },
    "welcome-gnome-refused" => |s, tx| { gnome(s, None, Some("GNOME did not take the key.")); welcome(s, 1, tx); },
    "welcome-ready" => |s, tx| welcome(s, 2, tx),
    "about" => |s, tx| open(s, "about", tx),
    "stage-loupe" => |s, _| overlay(s, stage::Tool::Loupe),
    "stage-ruler" => |s, _| overlay(s, stage::Tool::Ruler),
    "stage-capture" => |s, _| overlay(s, stage::Tool::Capture),
}

/// GNOME on Wayland: with our key, without it, or with the reason why it was refused.
pub fn gnome(s: &mut State, key: Option<&str>, refused: Option<&str>) {
    if key.is_none() {
        s.hotkey_trouble = Some("Ctrl + Space: this desktop does not let apps set global hotkeys".into());
    }
    s.gnome = Some(crate::state::Gnome { key: key.map(str::to_owned), refused: refused.map(str::to_owned) });
}
fn welcome(s: &mut State, step: usize, tx: &mut Tx) {
    open(s, "welcome", tx);
    if let Page::Welcome(p) = s.page_mut() {
        p.step = step;
    }
}
fn hosts(s: &mut State, tx: &mut Tx) {
    s.open_view("hosts", "", tx);
    // This machine's own hosts file is on its way; the made-up one lands after it.
    settle(s, tx);
    views::hosts::loaded(s, Ok(machine::HOSTS.into()));
}
fn hold(s: &mut State, filling: bool, tx: &mut Tx) {
    open(s, "processes", tx);
    pick(s, 1, tx);
    let row = s.list().and_then(|l| l.row()).map_or(0, |r| r.id);
    let stage = if filling { HoldStage::Filling { until: 1e9 } } else { HoldStage::Asked };
    s.hold = Some(Hold {
        row,
        action: 2,
        token: "yes".into(),
        prompt: "Stop files? Unsaved work in it is lost.".into(),
        stage,
    });
    if filling && let Some(l) = s.list() {
        l.fill.at(0.45);
    }
}

/// The screen tools have a window of their own; here they take over this one. See [`crate::root`].
fn overlay(s: &mut State, tool: stage::Tool) {
    let (w, h) = (1280u32, 800u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        let card = (180..760).contains(&x) && (120..560).contains(&y);
        let line = card && y % 28 < 9 && x > 210 && x < 700 - (y / 28 * 37 % 200);
        let px = if line {
            [60, 66, 80]
        } else if card {
            [240, 238, 232]
        } else {
            [(40 + x / 12) as u8, (70 + y / 10) as u8, 110]
        };
        rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
    }
    let frame = bloodshed_engine::Rect { x: 0, y: 0, w: w.into(), h: h.into() };
    let mut st = stage::Stage::new(stage::Shot { tool, frame, width: w, height: h, rgba, at: (522, 338) });
    if tool != stage::Tool::Loupe {
        (st.from, st.done) = (Some((210, 148)), true);
    }
    s.stage = Some(Box::new(st));
    s.stage_here = true;
}
