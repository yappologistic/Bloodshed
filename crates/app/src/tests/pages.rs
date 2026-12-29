//! Pages one over the other, answers that come late, and two things done quickly one after the other.

use super::{Play, event};
use crate::desk::{Desk, EngineJob, News, Slot};
use crate::files::Outcome;
use crate::scenes;
use crate::state::{Page, State};
use crate::views;
use bloodshed_engine::{Blood, Effect, Engine, Scope};
use rune::{App, Env, Key, KeyEvent, Runtime};
use serde_json::json;

impl Play {
    fn click(&mut self, key: &str) -> &mut Self {
        let (x, y) = self.rt.find(key).unwrap_or_else(|| panic!("no {key} on screen"));
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.run(0.05);
        self
    }
    /// What the engine answers when the hotkey of a page goes off.
    fn hotkey(&mut self, view: &'static str) -> &mut Self {
        let page = Effect::PushView { view: view.into(), arg: String::new() };
        self.rt.update(|s, tx| crate::effects::perform(s, vec![page], None, false, tx));
        self.run(0.1)
    }
    fn calls(&self, name: &str) -> usize {
        let name = format!("call {name} ");
        self.diary.take().iter().filter(|l| l.starts_with(&name)).count()
    }
}

#[test]
fn notes_opened_twice_do_not_bring_old_text_back() {
    let mut p = Play::new();
    p.open("notes").type_in("new ");
    let text = p.see(|s| if let Page::Notes(n) = s.page() { n.body.text.clone() } else { String::new() });
    assert!(text.contains("new "));
    p.run(1.0);
    // Its hotkey, with the page open already and with another over it.
    p.hotkey("notes").open("settings").hotkey("notes");
    let pages = p.see(|s| s.stack.iter().filter(|p| matches!(p, Page::Notes(_))).count());
    assert_eq!(pages, 1, "an older one would hold older text, and save it");
}

#[test]
fn a_page_whose_hotkey_is_pressed_again_is_not_stacked_on_itself() {
    let mut p = Play::new();
    for _ in 0..3 {
        p.hotkey("emoji");
    }
    assert_eq!(p.see(|s| s.stack.len()), 2, "one Escape leaves it");
}

#[test]
fn a_click_on_another_entry_does_not_put_the_edit_there() {
    let mut p = Play::new();
    p.open("hosts");
    p.rt.update(|s, _| views::hosts::loaded(s, Ok(scenes::machine::HOSTS.into())));
    p.run(0.1);
    let names = |p: &mut Play| {
        p.see(|s| {
            if let Page::Hosts(h) = s.page() {
                h.rows.iter().map(|r| r.names.clone()).collect::<Vec<_>>()
            } else {
                vec![]
            }
        })
    };
    let before = names(&mut p);
    p.press("enter");
    p.click("host-3").press("enter").run(0.1);
    p.press("enter");
    assert_eq!(names(&mut p), before);
}

#[test]
fn a_new_entry_left_out_is_gone() {
    let mut p = Play::new();
    p.open("hosts");
    p.rt.update(|s, _| views::hosts::loaded(s, Ok(scenes::machine::HOSTS.into())));
    p.run(0.1);
    p.press("ctrl+n").press("escape");
    assert!(!p.see(views::status).starts_with("Not saved"), "nothing is left to save");
    assert!(
        matches!(p.rt.state.page(), Page::Hosts(h) if h.rows.iter().all(|r| r.raw.is_some() || !r.names.is_empty())),
        "a line without a name cannot be saved, and stops the others"
    );
}

#[test]
fn what_is_changed_while_the_hosts_file_is_saved_is_not_taken_for_saved() {
    // Nothing here is ever answered but by hand, so the real file is safe.
    let (desk, _engine) = Desk::slow();
    let app = crate::window(App::new(crate::spec()).init(move || scenes::over(desk)));
    let mut rt = app.headless_runtime(crate::ui::Fit::WHOLE.window(), Env::new(true, 1.0));
    rt.frame(0.1);
    rt.update(|s, tx| {
        s.open_view("hosts", "", tx);
        let rows = json!([{ "on": true, "ip": "127.0.0.1", "names": "a" }, { "on": true, "ip": "::1", "names": "b" }]);
        views::hosts::answer(s, Slot::HostsRead, Ok(rows), tx);
    });
    let press = |rt: &mut Runtime<State>, chord| {
        rt.key(event(chord));
        rt.key_up(event(chord));
        rt.frame(0.1);
    };
    for chord in ["space", "ctrl+s", "down", "space"] {
        press(&mut rt, chord);
    }
    rt.update(|s, tx| views::hosts::saved(s, Ok("the backup".into()), tx));
    assert!(views::status(&rt.state).starts_with("Not saved"), "the second one is not in the file");
    press(&mut rt, "ctrl+s");
    rt.update(|s, tx| views::hosts::saved(s, Ok("the backup".into()), tx));
    assert!(!views::status(&rt.state).starts_with("Not saved"), "now it is");
}

#[test]
fn names_that_could_not_be_put_back_can_be_tried_again() {
    let mut p = Play::new();
    p.open("rename").rt.update(|s, tx| views::rename::add(s, &["/x/b".into()], tx));
    p.rt.update(|s, tx| {
        views::rename::done(s, vec![("/x/a".into(), "/x/b".into())], false, Ok(()), tx);
    });
    p.run(0.1);
    let undo = |p: &mut Play| p.see(|s| views::hints(s).iter().any(|h| h.0 == "Undo"));
    assert!(undo(&mut p));
    // There is no such folder, so this fails.
    p.press("ctrl+shift+z").run(0.2);
    assert!(p.see(|s| s.toast.as_ref().is_some_and(|t| t.bad)));
    assert!(undo(&mut p), "the way back is still there");
}

#[test]
fn a_page_hears_its_answer_with_another_over_it() {
    let mut p = Play::new();
    p.open("resize").rt.update(|s, tx| {
        views::resize::images(s, scenes::machine::pictures(), 0, tx);
        if let Page::Resize(r) = s.page_mut() {
            r.busy = true;
        }
    });
    p.run(0.1);
    p.press("ctrl+,");
    p.rt.update(|s, tx| views::files(s, Outcome::Resized { done: 4, folder: "/x".into(), failed: vec![] }, tx));
    p.press("escape");
    assert!(matches!(p.rt.state.page(), Page::Resize(r) if !r.busy), "or it could never be used again");
}

#[test]
fn the_chosen_timer_stays_in_sight() {
    let mut p = Play::new();
    p.open("timers");
    for i in 0..12 {
        p.type_in(&format!("{} min", i + 10)).press("enter");
    }
    p.run(1.0);
    let sight = |p: &mut Play, key: &str| {
        let at = p.rt.find(key).unwrap_or_else(|| panic!("no {key}")).1;
        assert!((60.0..crate::ui::Fit::WHOLE.window().1 - 60.0).contains(&at), "{key} at {at}");
    };
    sight(&mut p, "timer-11");
    p.press("down").run(1.0);
    sight(&mut p, "timer-0");
    p.press("up").run(1.0);
    sight(&mut p, "timer-11");
}

#[test]
fn enter_on_a_button_of_the_zones_presses_it() {
    let mut p = Play::new();
    p.open("zones");
    p.rt.update(|_, tx| tx.focus("preset-1", true));
    p.run(0.1);
    p.press("enter").run(0.2);
    assert_eq!(p.said(), Vec::<String>::new(), "no window moves");
    assert_eq!(p.see(|s| s.settings.zones.len()), 3);
}

#[test]
fn a_snippet_saved_twice_in_a_hurry_is_one_snippet() {
    let mut p = Play::new();
    p.open("snippets").press("ctrl+n").type_in("Hello").press("tab").press("tab").type_in("Dear all");
    p.diary.take();
    p.rt.key(event("ctrl+enter"));
    p.rt.key(event("ctrl+s"));
    p.run(0.2);
    assert_eq!(p.calls("snippet.save"), 1);
    assert_eq!(p.scope(), Some(Scope::Snippets));
}

#[test]
fn a_snippet_shows_its_new_text_after_an_edit() {
    let mut p = Play::new();
    p.open("snippets");
    p.rt.update(|s, tx| _ = s.open_view("snippet", "1", tx));
    p.run(0.1);
    p.press("tab").press("tab").type_in("Dear all");
    p.diary.take();
    p.press("ctrl+enter").run(0.2);
    assert_eq!(p.calls("snippet.get"), 1, "the page beside the list is read again");
}

#[test]
fn files_of_one_name_in_two_folders_do_not_clash() {
    let dir = std::env::temp_dir().join(format!("bloodshed-twins-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut real = Blood::open(&dir).unwrap();
    let (desk, engine) = Desk::slow();
    let app = crate::window(App::new(crate::spec()).init(move || scenes::over(desk)));
    let mut rt = app.headless_runtime(crate::ui::Fit::WHOLE.window(), Env::new(true, 1.0));
    rt.frame(0.1);
    rt.update(|s, tx| {
        s.open_view("rename", "", tx);
        views::rename::add(s, &["/x/a/cover.jpg".into(), "/x/b/cover.jpg".into()], tx);
    });
    rt.frame(0.1);
    rt.key(KeyEvent::from(Key::Text("cover".into())));
    rt.frame(0.1);
    rt.key(event("tab"));
    rt.frame(0.1);
    rt.key(KeyEvent::from(Key::Text("front".into())));
    rt.frame(0.1);
    while let Some(job) = engine.next() {
        if let EngineJob::Call { slot, seq, name: name @ "rename.plan", body } = job {
            let value = crate::api::unwrap(&real.call(name, &body.to_string(), 0).unwrap());
            engine.say(News::Reply { slot, seq, value });
        }
    }
    rt.frame(0.1);
    let Page::Rename(p) = rt.state.page() else { panic!() };
    let plan: Vec<_> = p.plan.iter().map(|r| (r.from.as_str(), r.to.as_str(), r.problem.as_deref())).collect();
    assert_eq!(plan, [("cover.jpg", "front.jpg", None); 2]);
    drop(real);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn enter_on_a_colour_picked_before_chooses_it() {
    let mut p = Play::new();
    p.rt.update(|s, _| s.colors = vec!["#112233".into(), "#445566".into()]);
    p.open("color");
    p.rt.update(|_, tx| tx.focus("kept-#445566", true));
    p.run(0.1);
    p.press("enter").run(0.1);
    assert_eq!(p.see(|s| if let Page::Color(c) = s.page() { c.hex.clone() } else { String::new() }), "#445566");
}

/// A field that is filled anew, by an answer, an action or Escape, goes on taking what is typed.
#[test]
fn the_keyboard_stays_in_a_field_that_is_filled_anew() {
    let mut lost = vec![];
    let mut try_it = |what: &str, begin: &dyn Fn(&mut Play), text: &dyn Fn(&State) -> String| {
        let mut p = Play::new();
        begin(&mut p);
        p.type_in("zq");
        if !text(&p.rt.state).contains("zq") {
            lost.push(what.to_owned());
        }
    };
    let query = |s: &State| match s.page() {
        Page::List(p) => p.query.text.clone(),
        Page::Timers(q) => q.text.clone(),
        Page::Color(p) => p.query.text.clone(),
        _ => String::new(),
    };
    let note = |s: &State| if let Page::Notes(p) = s.page() { p.body.text.clone() } else { String::new() };
    let form = |s: &State| if let Page::Form(p) = s.page() { p.name.text.clone() } else { String::new() };
    try_it("a search cleared", &|p| _ = p.type_in("ab").press("escape"), &query);
    try_it("a timer started", &|p| _ = p.open("timers").type_in("5 min").press("enter"), &query);
    try_it("a time cleared", &|p| _ = p.open("timers").type_in("5 min").press("escape"), &query);
    try_it("a colour cleared", &|p| _ = p.open("color").type_in("#1").press("escape"), &query);
    try_it("notes opened", &|p| _ = p.open("notes"), &note);
    try_it("a note deleted", &|p| _ = p.open("notes").press("ctrl+d"), &note);
    try_it("a note brought back", &|p| _ = p.open("notes").press("ctrl+d").press("ctrl+shift+z"), &note);
    try_it("a new note", &|p| _ = p.open("notes").press("ctrl+n"), &note);
    let edit = |p: &mut Play| {
        p.rt.update(|s, tx| _ = s.open_view("snippet", "1", tx));
        p.run(0.1);
    };
    try_it("a snippet opened", &edit, &form);
    let renamed = |p: &mut Play| {
        p.open("rename").rt.update(|s, tx| views::rename::add(s, &["/x/a".into()], tx));
        p.run(0.1);
        p.type_in("a");
        p.rt.update(|s, tx| views::rename::done(s, vec![("/x/a".into(), "/x/b".into())], false, Ok(()), tx));
        p.run(0.1);
    };
    let find = |s: &State| if let Page::Rename(p) = s.page() { p.find.text.clone() } else { String::new() };
    try_it("files renamed", &renamed, &find);
    let excluded = |p: &mut Play| {
        p.rt.update(|s, tx| {
            s.open_view("settings", "clipboard", tx);
            tx.focus_when_shown("exclude", false);
        });
        p.run(0.1);
        p.type_in("Bank").press("enter");
        assert_eq!(p.see(|s| s.settings.clip_excluded.clone()), ["Bank"]);
    };
    let exclude = |s: &State| if let Page::Settings(p) = s.page() { p.exclude.text.clone() } else { String::new() };
    try_it("an app left out", &excluded, &exclude);
    let zone = |p: &mut Play| {
        p.open("zones").rt.update(|_, tx| tx.focus("zone-name", false));
        p.run(0.1);
        p.press("ctrl+n");
    };
    let name = |s: &State| if let Page::Zones(p) = s.page() { p.name.text.clone() } else { String::new() };
    try_it("a zone added", &zone, &name);
    assert_eq!(lost, Vec::<String>::new(), "typed into nothing after these");
}

#[test]
fn the_colours_from_before_stay_on_their_side() {
    let mut p = Play::new();
    p.rt.update(|s, _| s.colors = (10..34).map(|i| format!("#1122{i}")).collect());
    p.open("color");
    let left = p.rt.find("format-0").unwrap().0;
    let last = p.rt.find("kept-#112233").unwrap();
    assert!(last.0 < left && last.1 < crate::ui::Fit::WHOLE.window().1 - 60.0, "the last is at {last:?}");
}

/// The engine itself says what "Edit" opens and what is in it.
#[test]
fn a_snippet_and_a_quicklink_open_with_what_is_in_them() {
    let dir = std::env::temp_dir().join(format!("bloodshed-edit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut real = Blood::open(&dir).unwrap();
    let (desk, engine) = Desk::slow();
    let app = crate::window(App::new(crate::spec()).init(move || scenes::over(desk)));
    let mut rt = app.headless_runtime(crate::ui::Fit::WHOLE.window(), Env::new(true, 1.0));
    rt.frame(0.1);
    for (scope, save, entry) in [
        (Scope::Snippets, "snippet.save", json!({ "name": "Greeting", "text": "Dear all" })),
        (Scope::Quicklinks, "quicklink.save", json!({ "name": "Wiki", "url": "https://example.org/" })),
    ] {
        crate::api::unwrap(&real.call(save, &entry.to_string(), 0).unwrap()).unwrap();
        let row = real.query(scope, "", 9, 0).unwrap().rows.remove(0);
        let edit = row.actions.iter().find(|a| a.label == "Edit").unwrap().id;
        let effects = real.act(row.id, edit, "", 0).unwrap();
        rt.update(move |s, tx| crate::effects::perform(s, effects, Some((row.id, edit)), false, tx));
        while let Some(job) = engine.next() {
            if let EngineJob::Call { slot: slot @ Slot::Form, seq, name, body } = job {
                let value = crate::api::unwrap(&real.call(name, &body.to_string(), 0).unwrap());
                engine.say(News::Reply { slot, seq, value });
            }
        }
        rt.frame(0.1);
        let Page::Form(form) = rt.state.page() else { panic!() };
        assert_eq!((form.name.text.as_str(), &form.trouble), (entry["name"].as_str().unwrap(), &None));
        assert!(!form.key.is_empty(), "or saving it would make another");
    }
    drop(real);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_alias_typed_before_going_to_another_tab_is_kept() {
    for by_hand in [true, false] {
        let mut p = Play::new();
        p.rt.update(|s, tx| _ = s.open_view("settings", "hotkeys", tx));
        p.run(0.1);
        let command = p.see(|s| s.commands[0].key.clone());
        p.click(&format!("alias-{command}"));
        p.type_in("zq");
        if by_hand {
            p.click("tab-clipboard");
        } else {
            let mut next = event("ctrl+a");
            next.key = Key::PageDown;
            p.rt.key(next);
            p.run(0.05);
        }
        assert_eq!(p.see(|s| s.settings.aliases.get(&command).cloned()).as_deref(), Some("zq"), "{by_hand}");
    }
}

#[test]
fn the_notes_are_read_again_after_an_import() {
    let mut p = Play::new();
    p.open("notes");
    // The import brings a newer text for this one, and one more.
    p.rt.update(|s, _| {
        let Page::Notes(p) = s.page_mut() else { panic!() };
        p.notes.pop();
        (p.notes[0].text, p.body.text) = ("old".into(), "old".into());
    });
    p.rt.update(|s, tx| _ = s.open_view("settings", "backup", tx));
    p.run(0.1);
    p.rt.update(|s, tx| views::answer(s, Slot::Imported, 0, Ok(json!({ "notes": 2 })), tx));
    p.run(0.1);
    p.press("escape").type_in("zq");
    let (n, text) =
        p.see(|s| if let Page::Notes(p) = s.page() { (p.notes.len(), p.body.text.clone()) } else { panic!() });
    assert!(n == 3 && text.contains("candles") && text.contains("zq"), "{n} notes, and in this one: {text}");
}
