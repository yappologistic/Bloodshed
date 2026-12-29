//! Settings. Every change applies at once and is saved behind it.

use crate::api::{self, MotionChoice, QualityChoice, Settings};
use crate::desk::{News, Slot};
use crate::look::{self, Press, ink};
use crate::state::{Page, State, field, refill};
use crate::ui;
use bloodshed_forge::Skin;
use rune::{El, FileDialogOptions, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, spacer, text};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    General,
    Appearance,
    Commands,
    Clipboard,
    Files,
    Scripts,
    Backup,
}
const TABS: &[(Tab, &str, &str, &str)] = &[
    (Tab::General, "general", "General", "settings"),
    (Tab::Appearance, "appearance", "Appearance", "look"),
    (Tab::Commands, "hotkeys", "Hotkeys and aliases", "keyboard"),
    (Tab::Clipboard, "clipboard", "Clipboard", "clipboard"),
    (Tab::Files, "files", "Files", "folder"),
    (Tab::Scripts, "scripts", "Scripts", "script"),
    (Tab::Backup, "backup", "Import and export", "backup"),
];

#[derive(Default)]
pub struct SettingsPage {
    pub tab: Tab,
    /// The command whose hotkey is being recorded; empty for the main one.
    pub recording: Option<String>,
    pub trouble: Option<String>,
    pub filter: TextEdit,
    /// The skin being looked at, not yet kept.
    pub trying: Option<Skin>,
    pub exclude: TextEdit,
    /// The command whose alias is open, and the text in it.
    pub alias: Option<(String, TextEdit)>,
}

pub fn open(s: &mut State, arg: &str) -> Page {
    let tab = TABS.iter().find(|t| t.1 == arg).map_or(Tab::General, |t| t.0);
    s.call(Slot::Commands, api::name::COMMAND_LIST, json!({}));
    s.desk.deed(|os| Some(News::FrontHidden(os.active_window().err().map(|e| e.to_string()))));
    let mut page = SettingsPage::default();
    turn(&mut page, tab, &s.frame);
    Page::Settings(Box::new(page))
}

fn turn(p: &mut SettingsPage, tab: Tab, frame: &bloodshed_forge::Frame) {
    (p.tab, p.trouble, p.recording, p.alias) = (tab, None, None, None);
    if tab == Tab::Appearance {
        // Somebody is about to try the other skins.
        frame.browse();
    }
}

fn page(s: &mut State) -> Option<&mut SettingsPage> {
    if let Page::Settings(p) = s.page_mut() { Some(p) } else { None }
}

pub fn answer(s: &mut State, slot: Slot, value: Result<Value, String>, tx: &mut Tx) {
    let read = |v: Value| serde_json::from_value::<Settings>(v).map_err(|e| e.to_string());
    match (slot, value) {
        (Slot::Settings, value) => {
            match value.and_then(read) {
                Ok(settings) => {
                    let before = std::mem::replace(&mut s.settings, settings);
                    s.settings_changed(before, tx);
                }
                Err(why) => s.complain("Settings could not be read, so the usual ones are in use", why, tx),
            }
            s.read = true;
            s.dress(tx);
            s.forge_ahead();
            crate::welcome_if_new(s, tx);
        }
        (Slot::SettingsSaved, Err(why)) => s.complain("Settings were not saved", why, tx),
        (Slot::Exported, Ok(v)) => {
            let Some(text) = v.get("json").and_then(Value::as_str).map(str::to_owned) else {
                return s.complain("Nothing was exported", "The engine sent no file.", tx);
            };
            let options = FileDialogOptions {
                title: "Export settings".into(),
                file_name: Some("bloodshed-settings.json".into()),
                ..Default::default()
            };
            tx.save_file(options, move |s: &mut State, picked, tx| {
                if let Some(path) = s.picked(picked, tx) {
                    s.desk.deed(move |_| {
                        Some(match std::fs::write(&path, text) {
                            Ok(()) => News::Told { title: "Exported".into(), body: path.display().to_string() },
                            Err(e) => News::Failed { what: "export".into(), why: e.to_string() },
                        })
                    });
                }
            });
        }
        (Slot::Imported, Ok(v)) => {
            s.call(Slot::Settings, api::name::SETTINGS_GET, json!({}));
            // Notes left open under this page would be saved over the ones that came.
            if let Some(at) = s.stack.iter().position(|p| matches!(p, Page::Notes(_))) {
                s.stack[at] = Page::Notes(Box::new(super::notes::NotesPage::new(s)));
            }
            let n = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0) as usize;
            let mut said = format!(
                "{}, {} and {}",
                ui::count(n("snippets"), "snippet", "snippets"),
                ui::count(n("quicklinks"), "quicklink", "quicklinks"),
                ui::count(n("notes"), "note", "notes")
            );
            if let Some(skipped) = v.get("skipped").and_then(Value::as_array).filter(|all| !all.is_empty()) {
                let first = skipped[0].as_str().unwrap_or_default();
                said.push_str(&format!(". {} left out. {first}", ui::count(skipped.len(), "entry", "entries")));
            }
            s.tell("Imported", said, tx);
        }
        (Slot::Exported, Err(why)) => s.complain("Nothing was exported", why, tx),
        (Slot::Imported, Err(why)) => s.complain("Nothing was imported", why, tx),
        _ => {}
    }
}

/// Who already has this hotkey, if anyone but `me`.
fn taken(s: &State, chord: &str, me: &str, on: rune::KeyPlatform) -> Option<String> {
    let same = |held: &str| crate::keys::same(held, chord, on);
    if !me.is_empty() && same(&s.settings.hotkey) {
        return Some("showing Bloodshed".into());
    }
    s.settings.hotkeys.iter().find(|(key, held)| same(held) && key.as_str() != me).map(|(key, _)| {
        s.commands.iter().find(|c| &c.key == key).map_or_else(|| key.clone(), |c| format!("“{}”", c.title))
    })
}

/// The free hotkey this key press spells for the command `me`, or for the window when that is
/// empty. `Err` says why not.
pub fn heard(s: &State, ev: &KeyEvent, me: &str, tx: &Tx) -> Option<Result<String, String>> {
    let on = tx.key_platform();
    Some(match crate::keys::record(ev, tx.physical_key(), on)? {
        Ok(chord) => free(s, chord, me, on),
        Err(why) => Err(why.to_owned()),
    })
}

fn free(s: &State, chord: String, me: &str, on: rune::KeyPlatform) -> Result<String, String> {
    match taken(s, &chord, me, on) {
        Some(who) => Err(format!("{} is already used for {who}.", crate::keys::hotkey_caps(&chord).join(" + "))),
        None => Ok(chord),
    }
}

/// One of our own hotkeys went off. While another is being recorded that is an answer to the
/// recorder, which never hears the keys themselves: the system keeps them for the hotkey.
pub fn caught(s: &mut State, chord: &str, tx: &mut Tx) -> bool {
    let me = match s.page() {
        _ if !s.visible => return false,
        Page::Settings(p) => p.recording.clone(),
        Page::Welcome(p) => p.recording.then(String::new),
        _ => None,
    };
    let Some(me) = me else { return false };
    let answer = free(s, chord.to_owned(), &me, tx.key_platform());
    if matches!(s.page(), Page::Welcome(_)) {
        super::welcome::recorded(s, answer, tx);
    } else {
        recorded(s, me, answer, tx);
    }
    true
}

pub fn record(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(me) = page(s).and_then(|p| p.recording.clone()) else { return false };
    if ev.key == Key::Escape {
        if let Some(p) = page(s) {
            (p.recording, p.trouble) = (None, None);
        }
        return true;
    }
    let clear = matches!(ev.key, Key::Backspace | Key::Delete) && ev.mods == rune::Mods::default();
    let chord = if clear && !me.is_empty() {
        Ok(String::new())
    } else {
        match heard(s, ev, &me, tx) {
            None => return true,
            Some(heard) => heard,
        }
    };
    recorded(s, me, chord, tx);
    true
}

fn recorded(s: &mut State, me: String, chord: Result<String, String>, tx: &mut Tx) {
    match chord {
        Err(why) => {
            tx.announce(why.clone(), rune::LiveRegion::Assertive);
            if let Some(p) = page(s) {
                p.trouble = Some(why);
            }
        }
        Ok(chord) => {
            if let Some(p) = page(s) {
                (p.recording, p.trouble) = (None, None);
            }
            s.change(tx, |set| {
                if me.is_empty() {
                    set.hotkey = chord
                } else if chord.is_empty() {
                    set.hotkeys.remove(&me);
                } else {
                    set.hotkeys.insert(me, chord);
                }
            });
        }
    }
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let naming = page(s).and_then(|p| Some(p.alias.as_ref()?.0.clone()));
    match ev.key {
        Key::Enter if let Some(command) = naming => {
            close_alias(s, tx);
            // The field is gone. The keyboard goes on from the button that takes its place.
            if page(s).is_some_and(|p| p.alias.is_none()) {
                tx.focus_when_shown(format!("alias-{command}"), true);
            }
        }
        Key::Enter if page(s).is_some_and(|p| p.trying.is_some()) => return keep_skin(s, tx),
        // Moved here and not by the focus, which only follows once the page is drawn again: a key
        // held down must not wait for that.
        Key::Left | Key::Right if ev.mods == rune::Mods::NONE && on_a_skin(tx) => {
            let kept = s.kept_skin();
            let Some(p) = page(s) else { return false };
            let now = p.trying.unwrap_or(kept);
            let (at, n) = (Skin::ALL.iter().position(|k| *k == now).unwrap_or(0), Skin::ALL.len());
            let next = Skin::ALL[(at + if ev.key == Key::Right { 1 } else { n - 1 }) % n];
            p.trying = Some(next);
            tx.focus(format!("skin-{}", next.key()), true);
        }
        Key::PageDown | Key::PageUp if ev.mods.cmd => {
            close_alias(s, tx);
            let Some(Page::Settings(p)) = s.stack.last_mut() else { return false };
            let (at, n) = (TABS.iter().position(|t| t.0 == p.tab).unwrap_or(0), TABS.len());
            turn(p, TABS[(at + if ev.key == Key::PageDown { 1 } else { n - 1 }) % n].0, &s.frame);
        }
        _ => return false,
    }
    true
}

fn on_a_skin(tx: &Tx) -> bool {
    tx.focused().is_some_and(|k| Skin::ALL.iter().any(|skin| k.ends_with(&format!("skin-{}", skin.key()))))
}

fn close_alias(s: &mut State, tx: &mut Tx) {
    let Some((key, edit)) = page(s).and_then(|p| p.alias.take()) else { return };
    let word = edit.text.trim().to_lowercase();
    if word.contains(char::is_whitespace) {
        if let Some(p) = page(s) {
            p.trouble = Some("An alias is one word.".into());
            p.alias = Some((key, edit));
        }
        return;
    }
    if let Some((other, _)) = s.settings.aliases.iter().find(|(k, w)| **w == word && **k != key && !word.is_empty()) {
        let who = s.commands.iter().find(|c| &c.key == other).map_or_else(|| other.clone(), |c| c.title.clone());
        if let Some(p) = page(s) {
            p.trouble = Some(format!("“{word}” already finds “{who}”."));
            p.alias = Some((key, edit));
        }
        return;
    }
    if let Some(p) = page(s) {
        p.trouble = None;
    }
    s.change(tx, |set| {
        if word.is_empty() {
            set.aliases.remove(&key);
        } else {
            set.aliases.insert(key, word);
        }
    });
}

/// The hotkey as caps, or what to do while recording. Press to record.
pub fn recorder(
    key: String,
    name: &str,
    chord: &str,
    recording: bool,
    start: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let mut face = look::sunk(row().h(34.0).min_w(96.0).px(10.0).gap(5.0).center());
    if recording {
        let edge = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).radius(5.0).border(1.0, ink().ember).inert();
        face = face.child(edge).child(text("Press the keys").font(look::NOTE).color(ink().bone).nowrap());
    } else if chord.is_empty() {
        face = face.child(text("Set hotkey").font(look::NOTE).color(ink().ash).nowrap());
    } else {
        for cap in crate::keys::hotkey_caps(chord) {
            face = face.child(look::cap(&cap));
        }
    }
    let says = if recording {
        format!("{name}: press the keys now")
    } else if chord.is_empty() {
        format!("{name}: no hotkey")
    } else {
        format!("{name}: {chord}")
    };
    face.key(key)
        .role("button")
        .label(says)
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut State, tx: &mut Tx| start(s, tx))
}

pub fn draw(s: &State, p: &SettingsPage) -> El {
    let mut tabs = col()
        .key("settings-tabs")
        .role("tablist")
        .label("Settings")
        .w(214.0)
        .h_full()
        .padding(8.0)
        .gap(2.0)
        .focus_group()
        .focus_follows();
    for &(tab, id, name, icon) in TABS {
        let on = tab == p.tab;
        tabs = tabs.child(
            look::cell(
                row()
                    .w_full()
                    .h(36.0)
                    .px(12.0)
                    .gap(10.0)
                    .items_center()
                    .child(look::glyph(icon, 18.0, look::faint(on)))
                    .child(text(name).font(look::BODY).color(ink().bone).truncate()),
                on,
            )
            .key(format!("tab-{id}"))
            .role("tab")
            .a11y_selected(on)
            .label(name)
            .focusable(true)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                close_alias(s, tx);
                if let Some(Page::Settings(p)) = s.stack.last_mut() {
                    turn(p, tab, &s.frame);
                }
            }),
        );
    }
    let body = match p.tab {
        Tab::General => general(s, p),
        Tab::Appearance => appearance(s),
        Tab::Commands => return look::split(tabs, commands(s, p)),
        Tab::Clipboard => clipboard(s, p),
        Tab::Files => folders(s),
        Tab::Scripts => scripts(s),
        Tab::Backup => backup(),
    };
    look::split(tabs, body)
}

fn panel(key: &'static str) -> El {
    ui::sheet(key).gap(0.0).role("tabpanel")
}
fn trouble(p: &SettingsPage) -> El {
    p.trouble.as_ref().map_or_else(el, |why| text(why.clone()).font(look::NOTE).color(ink().ember).wrap().role("alert"))
}

fn general(s: &State, p: &SettingsPage) -> El {
    let on = p.recording.as_deref() == Some("");
    let mut out = panel("general")
        .child(ui::setting(
            "Hotkey",
            "Shows and hides Bloodshed from anywhere.",
            recorder("hotkey-main".into(), "Hotkey", &s.settings.hotkey, on, |s, _| {
                if let Some(p) = page(s) {
                    (p.recording, p.trouble) = (Some(String::new()), None);
                }
            }),
        ))
        .child(trouble(p));
    if let Some(help) = desktop_key(s) {
        out = out.child(help);
    }
    out = out.child(look::rule()).child(ui::setting(
        "Start at login",
        "Ready before you need it, and out of sight until then.",
        ui::switch("at-login", "Start at login", s.settings.launch_at_login, |s, tx| {
            s.change(tx, |set| set.launch_at_login = !set.launch_at_login)
        }),
    ));
    if !s.problems.is_empty() {
        out = out.child(look::rule()).child(problems(&s.problems));
    }
    out
}

/// What went wrong when the engine started, until the next start.
fn problems(all: &[String]) -> El {
    let mut out = col().w_full().py(10.0).gap(4.0).key("problems").role("note");
    out = out.child(text("Needs a look").font(look::BODY).color(ink().bone));
    for what in all {
        out = out.child(text(what.clone()).font(look::NOTE).color(ink().ash).wrap());
    }
    out
}

/// The hotkey on a desktop that keeps global hotkeys to itself. GNOME takes ours if it is asked to.
pub fn desktop_key(s: &State) -> Option<El> {
    let Some(gnome) = &s.gnome else { return s.hotkey_trouble.as_deref().map(by_hand) };
    let caps = crate::keys::hotkey_caps(&s.settings.hotkey).join(" + ");
    let set = gnome.key.is_some() && s.hotkey_trouble.is_none();
    let (what, how, press) = if set {
        let how = "GNOME starts this key itself. It works while Bloodshed is running.";
        (format!("{caps} is set in GNOME."), how, "Take it out of GNOME".into())
    } else {
        let what = "The hotkey is not set. This desktop does not let apps set global hotkeys.";
        let how = "GNOME can do it instead, as one of your own shortcuts in its keyboard settings. \
                   It works while Bloodshed is running.";
        (what.into(), how, format!("Set {caps} in GNOME"))
    };
    let mut out = look::sunk(col().w_full().padding(14.0).gap(8.0))
        .key("in-gnome")
        .role("note")
        .mt(4.0)
        .mb(12.0)
        .child(text(what).font(look::BODY).color(ink().bone).wrap())
        .child(text(how).font(look::NOTE).color(ink().ash).wrap());
    if let Some(why) = &gnome.refused {
        out = out.child(text(why.clone()).key("refused").font(look::NOTE).color(ink().ember).wrap().role("alert"));
    }
    Some(out.child(row().key("gnome-row").w_full().child(ui::button(
        "gnome-key",
        &press,
        Press::Normal,
        move |s, _| {
            s.host.ask(crate::host::Ask::InGnome(!set));
        },
    ))))
}

/// What to do on a desktop that has to be told by hand.
fn by_hand(why: &str) -> El {
    look::sunk(col().w_full().padding(14.0).gap(8.0))
        .key("by-hand")
        .role("note")
        .mt(4.0)
        .mb(12.0)
        .child(text(format!("The hotkey is not set. {why}")).font(look::BODY).color(ink().bone).wrap())
        .child(
            text("Your desktop can still do it: in its keyboard settings, add a shortcut that runs this command. It works while Bloodshed is running.")
                .font(look::NOTE)
                .color(ink().ash)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(text("bloodshed ctl toggle").font(look::MONO).color(ink().bone).grow(1.0).selectable(true))
                .child(ui::button("copy-command", "Copy", Press::Normal, |s, tx| {
                    tx.copy("bloodshed ctl toggle");
                    s.tell("Copied", "", tx);
                })),
        )
}

/// A row of skins. Going over one shows it on everything; Enter keeps it.
fn skins(s: &State) -> El {
    let kept = s.kept_skin();
    let trying = if let Page::Settings(p) = s.page() { p.trying } else { None };
    let now = trying.unwrap_or(kept);
    let mut row_of =
        row().key("skins").role("radiogroup").label("Skin").gap(8.0).items_center().focus_group().no_focus_follows();
    if trying.is_some_and(|t| t != kept) {
        row_of = row_of.child(ui::button("keep-skin", "Keep", Press::Normal, |s, tx| {
            keep_skin(s, tx);
        }));
    }
    for skin in Skin::ALL {
        row_of = row_of.child(
            el().key(format!("skin-{}", skin.key()))
                .role("radio")
                .checked(skin == now)
                .label(skin.name())
                .focusable(true)
                .padding(5.0)
                .child(if skin == now { look::slab(false, 3.0) } else { el() })
                .child(skin.swatch())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    // Pressing the one on show keeps it.
                    if page(s).is_some_and(|p| p.trying == Some(skin)) {
                        keep_skin(s, tx);
                    } else if let Some(p) = page(s) {
                        p.trying = Some(skin);
                    }
                }),
        );
    }
    let note =
        if now == kept { now.name().to_owned() } else { format!("{}. Enter keeps it, Escape goes back.", now.name()) };
    ui::setting("Skin", &note, row_of)
}

/// Keeps the skin being looked at. False when there is none.
fn keep_skin(s: &mut State, tx: &mut Tx) -> bool {
    let Some(skin) = page(s).and_then(|p| p.trying.take()) else { return false };
    if skin != s.kept_skin() {
        s.change(tx, |set| set.skin = skin.key().into());
        s.tell(format!("{} it is", skin.name()), "", tx);
    }
    true
}

/// Escape puts the kept skin back on before it does anything else.
pub fn escape(s: &mut State) -> bool {
    let kept = s.kept_skin();
    page(s).is_some_and(|p| p.trying.take().is_some_and(|t| t != kept))
}

fn appearance(s: &State) -> El {
    use QualityChoice::{Auto, Full};
    let light = match s.settings.quality {
        Full if !s.card && s.full_waits() => {
            "Starts the next time you open Bloodshed. Slow here, as there is no graphics card to draw it."
        }
        Auto | Full if s.full_waits() => "Full starts the next time you open Bloodshed.",
        Full if !s.card => "Slow on this computer: it has no graphics card to draw it.",
        Auto if s.software || !s.card => "This computer draws without a graphics card, so Low power is on.",
        _ => "Low power looks plainer and asks very little of the computer.",
    };
    panel("appearance")
        .child(skins(s))
        .child(look::rule())
        .child(ui::setting(
            "Quality",
            light,
            ui::choices(
                "quality",
                "Quality",
                s.settings.quality,
                &[(QualityChoice::Auto, "Automatic"), (QualityChoice::Full, "Full"), (QualityChoice::Low, "Low power")],
                |s, v, tx| s.change(tx, |set| set.quality = v),
            ),
        ))
        .child(look::rule())
        .child(ui::setting(
            "Reduce motion",
            "Things change in place instead of moving.",
            ui::choices(
                "motion",
                "Reduce motion",
                s.settings.reduced_motion,
                &[(MotionChoice::System, "As the system"), (MotionChoice::On, "On"), (MotionChoice::Off, "Off")],
                |s, v, tx| s.change(tx, |set| set.reduced_motion = v),
            ),
        ))
        .child(look::rule())
        .child(ui::setting(
            "Size",
            "Everything in the window, text included.",
            ui::choices(
                "size",
                "Size",
                (s.settings.text_scale * 100.0).round() as u32,
                &[(90, "90%"), (100, "100%"), (115, "115%"), (130, "130%"), (150, "150%")],
                |s, v, tx| s.change(tx, |set| set.text_scale = v as f32 / 100.0),
            ),
        ))
        .child(look::rule())
        .child(ui::setting(
            "Sounds",
            "Short, quiet and made here.",
            ui::switch("sounds", "Sounds", s.settings.sounds, |s, tx| s.change(tx, |set| set.sounds = !set.sounds)),
        ))
        .child(look::rule())
        .child(ui::setting(
            "Skin tone",
            "For the emoji that have one.",
            ui::choices(
                "skin-tone",
                "Skin tone",
                s.settings.skin_tone,
                &[(0, "✋"), (1, "✋🏻"), (2, "✋🏼"), (3, "✋🏽"), (4, "✋🏾"), (5, "✋🏿")],
                |s, v, tx| s.change(tx, |set| set.skin_tone = v),
            ),
        ))
}

fn commands(s: &State, p: &SettingsPage) -> El {
    let typed = p.filter.text.trim().to_lowercase();
    let mut list =
        col().key("command-list").w_full().grow(1.0).min_h(0.0).px(18.0).pb(12.0).scroll(ScrollSpec::default());
    let mut none = true;
    for c in s.commands.iter().filter(|c| c.title.to_lowercase().contains(&typed)) {
        none = false;
        let (key, open) = (c.key.clone(), c.key.clone());
        let chord = s.settings.hotkeys.get(&c.key).map_or("", String::as_str);
        let alias = match &p.alias {
            Some((k, edit)) if *k == c.key => look::field(ui::input(
                "alias-edit",
                "Alias",
                "word",
                edit,
                |s| page(s).and_then(|p| p.alias.as_mut()).map(|a| &mut a.1),
                |_, _| {},
            ))
            .w(110.0),
            _ => {
                let word = s.settings.aliases.get(&c.key).cloned();
                look::field(
                    row().child(
                        text(word.clone().unwrap_or("Add alias".into()))
                            .font(look::NOTE)
                            .color(if word.is_some() { ink().bone } else { ink().ash })
                            .truncate(),
                    ),
                )
                .w(110.0)
                .key(format!("alias-{}", c.key))
                .role("button")
                .label(format!("Alias for {}: {}", c.title, word.clone().unwrap_or("none".into())))
                .focusable(true)
                .press_on_return()
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    close_alias(s, tx);
                    let word = s.settings.aliases.get(&open).cloned().unwrap_or_default();
                    if let Some(p) = page(s).filter(|p| p.alias.is_none()) {
                        p.alias = Some((open.clone(), field(&word)));
                        tx.focus_when_shown("alias-edit", false);
                    }
                })
            }
        };
        list = list.child(
            row()
                .key(format!("command-{}", c.key))
                .w_full()
                .h(48.0)
                .gap(10.0)
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(c.title.clone()).font(look::BODY).color(ink().bone).truncate()),
                )
                .child(alias)
                .child(recorder(
                    format!("hotkey-{}", c.key),
                    &c.title,
                    chord,
                    p.recording.as_deref() == Some(&c.key),
                    move |s, _| {
                        if let Some(p) = page(s) {
                            (p.recording, p.trouble) = (Some(key.clone()), None);
                        }
                    },
                )),
        );
    }
    if none {
        list = list.child(
            text(if s.commands.is_empty() { "Reading the commands" } else { "No command has that name" })
                .font(look::BODY)
                .color(ink().ash)
                .py(12.0),
        );
    }
    let about = if p.recording.is_some() {
        "Press the keys you want. Backspace takes the hotkey away, Esc leaves it."
    } else {
        "An alias is a word that finds a command at once. A hotkey runs it from anywhere."
    };
    col()
        .w_full()
        .h_full()
        .pt(10.0)
        .gap(10.0)
        .child(
            col()
                .w_full()
                .px(18.0)
                .gap(8.0)
                .child(
                    look::field(ui::input(
                        "command-filter",
                        "Find a command",
                        "Find a command",
                        &p.filter,
                        |s| page(s).map(|p| &mut p.filter),
                        |_, _| {},
                    ))
                    .w_full(),
                )
                .child(text(about).font(look::NOTE).color(ink().ash).wrap())
                .child(trouble(p)),
        )
        .child(list)
}

fn clipboard(s: &State, p: &SettingsPage) -> El {
    let set = &s.settings;
    let mut out = panel("clipboard-settings")
        .child(ui::setting(
            "Keep a clipboard history",
            "What password managers mark as secret is never kept.",
            ui::switch("clip-on", "Keep a clipboard history", set.clip_enabled, |s, tx| {
                s.change(tx, |set| set.clip_enabled = !set.clip_enabled)
            }),
        ))
        .child(look::rule())
        .child(ui::setting(
            "Keep at most",
            "Pinned items do not count.",
            ui::choices(
                "clip-limit",
                "Keep at most",
                set.clip_limit,
                &[(100, "100"), (500, "500"), (2000, "2000")],
                |s, v, tx| s.change(tx, |set| set.clip_limit = v),
            ),
        ))
        .child(look::rule())
        .child(ui::setting(
            "Forget after",
            "",
            ui::choices(
                "clip-days",
                "Forget after",
                set.clip_days,
                &[(1, "A day"), (7, "A week"), (30, "A month"), (0, "Never")],
                |s, v, tx| s.change(tx, |set| set.clip_days = v),
            ),
        ))
        .child(look::rule())
        .child(text("Never keep what is copied in").font(look::TITLE).color(ink().bone).pt(12.0).pb(6.0));
    for (i, app) in set.clip_excluded.iter().enumerate() {
        out = out.child(removable(format!("excluded-{i}"), app, move |s, tx| {
            s.change(tx, |set| {
                if i < set.clip_excluded.len() {
                    set.clip_excluded.remove(i);
                }
            })
        }));
    }
    if let Some(why) = &s.front_hidden {
        let effect = "Without that, Bloodshed cannot see which app a copy comes from, and keeps none while an app is on this list.";
        out = out.child(text(format!("{why} {effect}")).font(look::NOTE).color(ink().ash).wrap().w_full().pb(6.0));
    }
    out.child(
        row()
            .w_full()
            .gap(10.0)
            .pt(4.0)
            .child(
                look::field(
                    ui::input(
                        "exclude",
                        "App name",
                        "App name, such as Banking",
                        &p.exclude,
                        |s| page(s).map(|p| &mut p.exclude),
                        |_, _| {},
                    )
                    .on_submit(|s: &mut State, tx: &mut Tx| exclude(s, tx)),
                )
                .grow(1.0),
            )
            .child(ui::button("exclude-add", "Add", Press::Normal, exclude)),
    )
    .child(row().pt(18.0).child(ui::button("clip-clear", "Clear the history", Press::Danger, |s, tx| {
        // The command asks first, and has the key held down.
        crate::effects::run_command(s, "clear-clipboard", tx);
    })))
}
fn exclude(s: &mut State, tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    let app = p.exclude.text.trim().to_owned();
    if app.is_empty() {
        return;
    }
    refill(&mut p.exclude, "");
    s.change(tx, |set| {
        if !set.clip_excluded.iter().any(|e| e.eq_ignore_ascii_case(&app)) {
            set.clip_excluded.push(app);
        }
    });
}

fn removable(key: String, name: &str, gone: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    row()
        .w_full()
        .h(34.0)
        .gap(10.0)
        .items_center()
        .child(text(name.to_owned()).font(look::BODY).color(ink().bone).shrink().truncate_middle())
        .child(spacer())
        .child(ui::button(key, "Remove", Press::Normal, gone).h(28.0).label(format!("Remove {name}")))
}

fn folders(s: &State) -> El {
    let mut out = panel("folders").child(text("Search files in").font(look::TITLE).color(ink().bone).pt(8.0));
    out = out.child(
        text(if s.settings.file_roots.is_empty() {
            "Your usual folders: Desktop, Documents, Downloads, Music, Pictures and Videos."
        } else {
            "Only these folders and what is inside them."
        })
        .font(look::NOTE)
        .color(ink().ash)
        .wrap()
        .pb(8.0),
    );
    for (i, folder) in s.settings.file_roots.iter().enumerate() {
        out = out.child(removable(format!("folder-{i}"), folder, move |s, tx| {
            s.change(tx, |set| {
                if i < set.file_roots.len() {
                    set.file_roots.remove(i);
                }
            })
        }));
    }
    out.child(
        row()
            .pt(10.0)
            .gap(10.0)
            .child(ui::button("folder-add", "Add a folder", Press::Normal, |_, tx| {
                tx.open_folder(
                    FileDialogOptions { title: "Choose a folder".into(), ..Default::default() },
                    |s: &mut State, picked, tx| {
                        if let Some(path) = s.picked(picked, tx) {
                            let path = path.display().to_string();
                            s.change(tx, |set| {
                                if !set.file_roots.contains(&path) {
                                    set.file_roots.push(path);
                                }
                            });
                        }
                    },
                )
            }))
            .child(ui::button("look-again", "Look again now", Press::Normal, |s, tx| {
                crate::index::files(s);
                s.tell("Looking through your folders", "", tx);
            })),
    )
}

fn scripts(_: &State) -> El {
    let example = "#!/bin/sh\n# title: Restart the printer\n# about: Turns it off and on again\n# output: show";
    panel("scripts").gap(12.0)
        .child(text("Any script in the scripts folder becomes a command. Give it a title in its first lines:").font(look::BODY).color(ink().bone).wrap())
        .child(look::well(col().w_full().padding(14.0).child(text(example).font(look::MONO).color(ink().bone).selectable(true).wrap())))
        .child(text("Output can be “show” to read it here, or “copy” to put it on the clipboard. Leave it out to run quietly.").font(look::NOTE).color(ink().ash).wrap())
        .child(row().gap(10.0)
            .child(ui::button("scripts-open", "Open the folder", Press::Normal, |s, _| s.desk.os("open the scripts folder", |os| {
                let folder = crate::scripts::folder(os);
                std::fs::create_dir_all(&folder).map_err(|e| bloodshed_platform::Failure::Failed(e.to_string()))?;
                os.open_path(&folder.display().to_string())
            })))
            .child(ui::button("scripts-again", "Look again now", Press::Normal, |s, tx| { crate::scripts::index(s); s.tell("Scripts read again", "", tx); })))
}

fn backup() -> El {
    panel("backup")
        .child(ui::setting(
            "Export",
            "Settings, snippets, quicklinks and notes in one file. Clipboard history stays out of it.",
            ui::button("export", "Export", Press::Normal, |s, _| {
                s.call(Slot::Exported, api::name::SETTINGS_EXPORT, json!({}));
            }),
        ))
        .child(look::rule())
        .child(ui::setting(
            "Import",
            "Reads a file you exported before, here or on another computer.",
            ui::button("import", "Choose a file", Press::Normal, |_, tx| {
                let options = FileDialogOptions {
                    title: "Import settings".into(),
                    filters: vec![("Settings".into(), vec!["json".into()])],
                    ..Default::default()
                };
                tx.open_file(options, |s: &mut State, picked, tx| {
                    if let Some(path) = s.picked(picked, tx) {
                        s.desk.deed(move |_| {
                            Some(match std::fs::read_to_string(&path) {
                                Ok(text) => News::Import(text),
                                Err(e) => News::Failed { what: "read that file".into(), why: e.to_string() },
                            })
                        });
                    }
                });
            }),
        ))
        .child(look::rule())
        .child(ui::setting(
            "Quit",
            "Stops Bloodshed. The hotkey does nothing until it runs again.",
            ui::button("quit", "Quit Bloodshed", Press::Normal, |s, tx| super::notes::quit(s, tx.clock())),
        ))
}
