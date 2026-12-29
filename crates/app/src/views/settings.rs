//! Settings. Every change applies at once and is saved behind it.

use crate::api::{self, MotionChoice, QualityChoice, Settings};
use crate::desk::{News, Slot};
use crate::host::Ask;
use crate::look::{self, Press, ink};
use crate::state::{Page, State, field};
use crate::ui;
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
    pub exclude: TextEdit,
    /// The command whose alias is open, and the text in it.
    pub alias: Option<(String, TextEdit)>,
}

pub fn open(s: &mut State, arg: &str) -> Page {
    let tab = TABS.iter().find(|t| t.1 == arg).map_or(Tab::General, |t| t.0);
    s.call(Slot::Commands, api::name::COMMAND_LIST, json!({}));
    Page::Settings(Box::new(SettingsPage { tab, ..SettingsPage::default() }))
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
            tx.save_file(options, move |s: &mut State, picked, _| {
                if let Ok(Some(path)) = picked {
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
            let n = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0) as usize;
            let skipped = v.get("skipped").and_then(Value::as_array).map_or(0, Vec::len);
            let mut said = format!(
                "{}, {} and {}",
                ui::count(n("snippets"), "snippet", "snippets"),
                ui::count(n("quicklinks"), "quicklink", "quicklinks"),
                ui::count(n("notes"), "note", "notes")
            );
            if skipped > 0 {
                said.push_str(&format!(
                    ". {} could not be read and was left out",
                    ui::count(skipped, "entry", "entries")
                ));
            }
            s.tell("Imported", said, tx);
        }
        (Slot::Exported, Err(why)) => s.complain("Nothing was exported", why, tx),
        (Slot::Imported, Err(why)) => s.complain("Nothing was imported", why, tx),
        _ => {}
    }
}

/// Who already has this hotkey, if anyone but `me`.
pub fn taken(s: &State, chord: &str, me: &str) -> Option<String> {
    if !me.is_empty() && s.settings.hotkey == chord {
        return Some("showing Bloodshed".into());
    }
    s.settings.hotkeys.iter().find(|(key, held)| held.as_str() == chord && key.as_str() != me).map(|(key, _)| {
        s.commands.iter().find(|c| &c.key == key).map_or_else(|| key.clone(), |c| format!("“{}”", c.title))
    })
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
        match crate::keys::record(ev) {
            None => return true,
            Some(Ok(chord)) => match taken(s, &chord, &me) {
                Some(who) => {
                    Err(format!("{} is already used for {who}.", crate::keys::hotkey_caps(&chord).join(" + ")))
                }
                None => Ok(chord),
            },
            Some(Err(why)) => Err(why.to_owned()),
        }
    };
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
    true
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let naming = page(s).is_some_and(|p| p.alias.is_some());
    match ev.key {
        Key::Enter if naming => close_alias(s, tx),
        Key::PageDown | Key::PageUp if ev.mods.cmd => {
            let Some(p) = page(s) else { return false };
            let (at, n) = (TABS.iter().position(|t| t.0 == p.tab).unwrap_or(0), TABS.len());
            p.tab = TABS[(at + if ev.key == Key::PageDown { 1 } else { n - 1 }) % n].0;
        }
        _ => return false,
    }
    true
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
        face = face.border(1.0, ink::EMBER).child(text("Press the keys").font(look::NOTE).color(ink::BONE).nowrap());
    } else if chord.is_empty() {
        face = face.child(text("Set hotkey").font(look::NOTE).color(ink::ASH).nowrap());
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
                    .child(text(name).font(look::BODY).color(ink::BONE).truncate()),
                on,
            )
            .key(format!("tab-{id}"))
            .role("tab")
            .a11y_selected(on)
            .label(name)
            .focusable(true)
            .on_press(move |s: &mut State, _: &mut Tx| {
                if let Some(p) = page(s) {
                    (p.tab, p.trouble, p.recording, p.alias) = (tab, None, None, None);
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
    p.trouble.as_ref().map_or_else(el, |why| text(why.clone()).font(look::NOTE).color(ink::EMBER).wrap().role("alert"))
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
    if let Some(why) = &s.hotkey_trouble {
        out = out.child(by_hand(why));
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
    out = out.child(text("Needs a look").font(look::BODY).color(ink::BONE));
    for what in all {
        out = out.child(text(what.clone()).font(look::NOTE).color(ink::ASH).wrap());
    }
    out
}

/// What to do on a desktop that keeps global hotkeys to itself.
pub fn by_hand(why: &str) -> El {
    look::sunk(col().w_full().padding(14.0).gap(8.0))
        .key("by-hand")
        .role("note")
        .mt(4.0)
        .mb(12.0)
        .child(text(format!("The hotkey is not set. {why}")).font(look::BODY).color(ink::BONE).wrap())
        .child(
            text("Your desktop can still do it: in its keyboard settings, add a shortcut that runs this command.")
                .font(look::NOTE)
                .color(ink::ASH)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(text("bloodshed ctl toggle").font(look::MONO).color(ink::BONE).grow(1.0).selectable(true))
                .child(ui::button("copy-command", "Copy", Press::Normal, |s, tx| {
                    tx.copy("bloodshed ctl toggle");
                    s.tell("Copied", "", tx);
                })),
        )
}

fn appearance(s: &State) -> El {
    let light = if s.software && s.settings.quality == QualityChoice::Auto {
        "This computer draws without a graphics card, so Potato is on."
    } else {
        "Potato looks plainer and asks very little of the computer."
    };
    panel("appearance")
        .child(ui::setting(
            "Quality",
            light,
            ui::choices(
                "quality",
                "Quality",
                s.settings.quality,
                &[(QualityChoice::Auto, "Automatic"), (QualityChoice::Full, "Full"), (QualityChoice::Potato, "Potato")],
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
                            .color(if word.is_some() { ink::BONE } else { ink::ASH })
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
                        .child(text(c.title.clone()).font(look::BODY).color(ink::BONE).truncate()),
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
                .color(ink::ASH)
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
                .child(text(about).font(look::NOTE).color(ink::ASH).wrap())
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
        .child(text("Never keep what is copied in").font(look::TITLE).color(ink::BONE).pt(12.0).pb(6.0));
    for (i, app) in set.clip_excluded.iter().enumerate() {
        out = out.child(removable(format!("excluded-{i}"), app, move |s, tx| {
            s.change(tx, |set| {
                if i < set.clip_excluded.len() {
                    set.clip_excluded.remove(i);
                }
            })
        }));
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
        s.call(Slot::Quiet, api::name::CLIP_CLEAR, json!({}));
        s.tell("History cleared", "Pinned items stay.", tx);
    })))
}
fn exclude(s: &mut State, tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    let app = p.exclude.text.trim().to_owned();
    if app.is_empty() {
        return;
    }
    p.exclude = field("");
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
        .child(text(name.to_owned()).font(look::BODY).color(ink::BONE).shrink().truncate_middle())
        .child(spacer())
        .child(ui::button(key, "Remove", Press::Normal, gone).h(28.0).label(format!("Remove {name}")))
}

fn folders(s: &State) -> El {
    let mut out = panel("folders").child(text("Search files in").font(look::TITLE).color(ink::BONE).pt(8.0));
    out = out.child(
        text(if s.settings.file_roots.is_empty() {
            "Your usual folders: Desktop, Documents, Downloads, Music, Pictures and Videos."
        } else {
            "Only these folders and what is inside them."
        })
        .font(look::NOTE)
        .color(ink::ASH)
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
                        if let Ok(Some(path)) = picked {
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
        .child(text("Any script in the scripts folder becomes a command. Give it a title in its first lines:").font(look::BODY).color(ink::BONE).wrap())
        .child(look::well(col().w_full().padding(14.0).child(text(example).font(look::MONO).color(ink::BONE).selectable(true).wrap())))
        .child(text("Output can be “show” to read it here, or “copy” to put it on the clipboard. Leave it out to run quietly.").font(look::NOTE).color(ink::ASH).wrap())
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
                tx.open_file(options, |s: &mut State, picked, _| {
                    if let Ok(Some(path)) = picked {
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
            ui::button("quit", "Quit Bloodshed", Press::Normal, |s, _| s.host.ask(Ask::Quit)),
        ))
}
