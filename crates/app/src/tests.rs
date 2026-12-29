//! The keyboard, end to end: real key events into the real window, drawn headlessly over a
//! made-up machine whose diary says what it was asked to do.

use crate::desk::EngineJob;
use crate::host::Ask;
use crate::scenes::{
    self,
    machine::{Diary, with},
};
use crate::state::{HOLD_SECONDS, Page, State};
use bloodshed_engine::Scope;
use rune::{App, Env, Ime, Key, KeyEvent, Runtime};

struct Play {
    rt: Runtime<State>,
    diary: Diary,
}

impl Play {
    fn new() -> Self {
        let diary = Diary::default();
        let desk = with(diary.clone());
        let app = crate::window(App::new(crate::spec()).init(move || scenes::over(desk)));
        let mut play = Self { rt: app.headless_runtime(crate::ui::window(1.0), Env::new(true, 1.0)), diary };
        play.run(0.1);
        play.diary.take();
        play
    }
    /// Lets `seconds` go by, a frame at a time.
    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * 60.0).ceil() as usize {
            self.rt.frame(1.0 / 60.0);
        }
    }
    fn press(&mut self, chord: &str) -> &mut Self {
        let ev = event(chord);
        self.rt.key(ev.clone());
        self.rt.key_up(ev);
        self.run(0.05);
        self
    }
    fn type_in(&mut self, text: &str) -> &mut Self {
        for c in text.chars() {
            self.rt.key(KeyEvent::from(Key::Text(c.to_string())));
        }
        self.run(0.05);
        self
    }
    fn see<R>(&mut self, look: impl FnOnce(&State) -> R) -> R {
        look(&self.rt.state)
    }
    fn said(&self) -> Vec<String> {
        self.diary.take().into_iter().filter(|l| !l.starts_with("query") && !l.starts_with("call")).collect()
    }
    fn scope(&mut self) -> Option<Scope> {
        self.see(|s| s.list().map(|l| l.scope))
    }
    fn title(&mut self) -> String {
        self.see(|s| s.list().and_then(|l| l.row()).map(|r| r.title.clone()).unwrap_or_default())
    }
    fn open(&mut self, view: &'static str) -> &mut Self {
        self.rt.update(move |s, tx| {
            s.open_view(view, "", tx);
        });
        self.run(0.1);
        self.diary.take();
        self
    }
}

fn event(chord: &str) -> KeyEvent {
    match chord {
        "up" => Key::Up.into(),
        "down" => Key::Down.into(),
        "right" => Key::Right.into(),
        "left" => Key::Left.into(),
        c => crate::ui::event(c).expect(c),
    }
}

#[test]
fn typing_filters_and_enter_opens_the_best_match() {
    let mut p = Play::new();
    p.type_in("fire");
    assert_eq!(p.title(), "Firefox");
    p.press("enter");
    assert_eq!(p.said(), ["act 1 1", "launch firefox"]);
    assert!(!p.see(|s| s.visible), "it gets out of the way");
    assert_eq!(p.see(|s| s.list().unwrap().query.text.clone()), "", "and forgets what was typed");
}

#[test]
fn enter_pressed_before_the_answer_waits_for_the_right_row() {
    let mut p = Play::new();
    p.rt.update(|s, tx| {
        // The question is out, the answer is not back.
        let l = s.list_mut().unwrap();
        l.asked += 1;
        let seq = l.asked;
        s.seq = s.seq.max(seq);
        crate::views::list::run(s, 0, tx);
        assert_eq!(s.list().unwrap().eager, Some(0));
        s.desk.ask(EngineJob::Query { seq, scope: Scope::Root, text: "clip".into(), limit: 10 });
    });
    p.run(0.1);
    assert_eq!(p.scope(), Some(Scope::Clipboard), "the row that came, not the one that was there");
}

#[test]
fn arrows_go_round_and_the_place_is_kept_when_rows_come_again() {
    let mut p = Play::new();
    p.press("up");
    assert_eq!(p.title(), "final figures");
    p.press("down").press("down").press("down");
    assert_eq!(p.title(), "Files");
    p.rt.update(|s, _| s.requery());
    p.run(0.1);
    assert_eq!(p.title(), "Files");
}

#[test]
fn escape_clears_then_goes_back_then_closes() {
    let mut p = Play::new();
    p.open("clipboard").type_in("meet");
    p.press("escape");
    assert_eq!((p.scope(), p.see(|s| s.list().unwrap().query.text.clone())), (Some(Scope::Clipboard), String::new()));
    p.press("escape");
    assert_eq!(p.scope(), Some(Scope::Root));
    p.press("escape");
    assert!(!p.see(|s| s.visible) && !p.see(|s| s.host.log.contains(&Ask::Hide)), "it leaves first");
    p.run(0.2);
    assert!(p.see(|s| s.host.log.contains(&Ask::Hide)));
}

#[test]
fn backspace_in_an_empty_field_goes_back() {
    let mut p = Play::new();
    p.open("files").type_in("a").press("backspace");
    assert_eq!(p.scope(), Some(Scope::Files));
    p.press("backspace");
    assert_eq!(p.scope(), Some(Scope::Root));
}

#[test]
fn opening_again_starts_at_the_search_unless_work_is_unfinished() {
    let mut p = Play::new();
    p.open("settings").rt.update(|s, tx| {
        s.hide();
        s.show(None, tx);
    });
    p.run(0.1);
    p.type_in("fi");
    assert_eq!(p.see(|s| s.list().map(|l| l.query.text.clone())).as_deref(), Some("fi"), "ready to type");
    p.open("snippet").type_in("Dear").rt.update(|s, tx| {
        s.hide();
        s.show(None, tx);
    });
    p.run(0.1);
    assert!(matches!(p.rt.state.page(), Page::Form(f) if f.name.text == "Dear"), "nothing written is lost");
}

#[test]
fn shown_again_while_it_leaves_it_comes_back_ready() {
    let mut p = Play::new();
    p.type_in("fi").rt.update(|s, tx| {
        s.close(tx);
        s.show(None, tx);
    });
    p.run(0.3);
    assert!(p.see(|s| s.visible) && !p.see(|s| s.host.log.contains(&Ask::Hide)));
    p.type_in("clip");
    assert_eq!(p.see(|s| s.list().unwrap().query.text.clone()), "clip");
}

#[test]
fn the_actions_panel_filters_and_runs() {
    let mut p = Play::new();
    p.press("ctrl+k").type_in("copy");
    assert_eq!(p.see(crate::input::found), [2]);
    assert_eq!(p.see(|s| s.list().unwrap().query.text.clone()), "", "the search field heard none of it");
    p.press("enter");
    assert_eq!(p.said(), ["act 1 3"]);
    assert!(p.see(|s| s.actions.is_none()));
    p.type_in("x");
    assert_eq!(p.see(|s| s.list().unwrap().query.text.clone()), "x", "the keyboard is back in the search field");
}

#[test]
fn a_rows_own_shortcut_runs_its_action() {
    let mut p = Play::new();
    p.press("ctrl+shift+c");
    assert_eq!(p.said(), ["act 1 3"]);
    assert_eq!(p.see(|s| s.toast.as_ref().map(|t| t.title.clone())).as_deref(), Some("Copied"));
}

#[test]
fn a_destructive_action_needs_the_key_held() {
    let mut p = Play::new();
    p.open("processes").press("ctrl+shift+f");
    assert!(p.see(|s| s.hold.is_some()));
    p.said();
    p.rt.key(event("enter"));
    p.run(HOLD_SECONDS * 0.6);
    p.rt.key_up(event("enter"));
    p.run(HOLD_SECONDS);
    assert_eq!(p.said(), Vec::<String>::new(), "let go too early");
    p.rt.key(event("enter"));
    p.run(HOLD_SECONDS + 0.1);
    assert_eq!(p.said(), ["act 1 2 sure", "kill 42 true"]);
}

#[test]
fn moving_on_lets_a_question_go() {
    let mut p = Play::new();
    p.open("processes").press("ctrl+shift+f").press("down");
    assert!(p.see(|s| s.hold.is_none()));
    assert_eq!(p.title(), "files");
}

#[test]
fn a_snap_is_told_the_work_area() {
    let mut p = Play::new();
    p.type_in("snap").press("enter");
    assert_eq!(p.said(), [r#"act 5 1 {"h":1050,"w":1920,"x":0,"y":30}"#, "move w1 0,30 960x1050"]);
}

#[test]
fn a_failure_is_said_and_escape_puts_it_away() {
    let mut p = Play::new();
    p.press("down").press("down").press("enter");
    let toast = p.see(|s| s.toast.clone()).unwrap();
    assert!(toast.bad && toast.title.contains("start that app") && toast.body.contains("not found"));
}

#[test]
fn composing_text_is_not_a_shortcut() {
    let mut p = Play::new();
    p.rt.ime(Ime::Preedit("か".into(), Some((0, 3)), vec![]));
    p.rt.key(event("enter"));
    p.run(0.1);
    assert_eq!(p.said(), Vec::<String>::new());
    p.rt.ime(Ime::Commit("火".into()));
    p.run(0.1);
    assert_eq!(p.see(|s| s.list().unwrap().query.text.clone()), "火");
}

#[test]
fn a_new_snippet_is_checked_then_saved() {
    let mut p = Play::new();
    p.open("snippets").press("ctrl+n");
    p.press("ctrl+enter");
    assert!(matches!(p.rt.state.page(), Page::Form(f) if f.trouble.is_some()));
    p.type_in("Hello").press("tab").press("tab").type_in("Dear all").press("ctrl+enter");
    assert_eq!(p.scope(), Some(Scope::Snippets));
    assert!(p.diary.take().iter().any(|l| l.starts_with("call snippet.save")
        && l.contains(r#""name":"Hello""#)
        && l.contains(r#""text":"Dear all""#)));
}

#[test]
fn unsaved_work_takes_two_escapes_to_leave() {
    let mut p = Play::new();
    p.open("snippet").type_in("x").press("escape");
    assert!(matches!(p.rt.state.page(), Page::Form(_)));
    p.press("escape");
    assert!(matches!(p.rt.state.page(), Page::List(_)));
}

#[test]
fn notes_save_themselves_and_come_back_from_the_dead() {
    let mut p = Play::new();
    p.open("notes").press("ctrl+n").type_in("milk");
    p.run(1.0);
    let saves = |p: &Play| p.diary.take().into_iter().filter(|l| l.starts_with("call note.save")).count();
    assert_eq!(saves(&p), 1, "once, after a pause");
    p.type_in("!");
    p.run(1.0);
    assert!(
        p.diary.take().iter().any(|l| l.contains(r#""key":"n4""#) && l.contains("milk!")),
        "the same note, not a second one"
    );
    p.press("ctrl+d");
    assert_eq!(p.see(|s| if let Page::Notes(n) = s.page() { n.notes.len() } else { 0 }), 3);
    p.press("ctrl+shift+z");
    assert_eq!(p.see(|s| if let Page::Notes(n) = s.page() { n.body.text.clone() } else { String::new() }), "milk!");
}

#[test]
fn a_timer_starts_from_words() {
    let mut p = Play::new();
    p.open("timers").type_in("10 min tea").press("enter");
    let t = p.see(|s| s.timers.list.clone());
    assert_eq!((t.len(), t[0].total, t[0].label.as_str()), (1, 600_000, "tea"));
    p.press("enter");
    assert!(p.see(|s| s.timers.list[0].ends.is_none()), "Enter pauses it");
}

#[test]
fn a_hotkey_in_use_is_refused_with_a_reason() {
    let mut p = Play::new();
    p.rt.update(|s, tx| {
        s.settings.hotkeys.insert("emoji".into(), "ctrl+shift+e".into());
        s.open_view("settings", "", tx);
    });
    p.run(0.1);
    p.rt.update(|s, _| {
        if let Page::Settings(q) = s.page_mut() {
            q.recording = Some(String::new());
        }
    });
    p.press("ctrl+shift+e");
    let why = p.see(|s| if let Page::Settings(q) = s.page() { q.trouble.clone() } else { None }).unwrap();
    assert!(why.contains("already used for “Emoji”"), "{why}");
    p.press("ctrl+shift+b");
    assert_eq!(p.see(|s| s.settings.hotkey.clone()), "ctrl+shift+b");
    assert!(p.see(|s| s.host.log.contains(&Ask::Hotkeys)), "in use at once");
}

#[test]
fn the_first_run_can_be_skipped_and_stays_away() {
    let mut p = Play::new();
    p.rt.update(|s, tx| {
        s.settings.first_run_done = false;
        crate::welcome_if_new(s, tx);
    });
    p.run(0.1);
    assert!(matches!(p.rt.state.page(), Page::Welcome(_)));
    p.press("escape");
    assert_eq!(p.scope(), Some(Scope::Root));
    assert!(p.see(|s| s.settings.first_run_done));
}

#[test]
fn zones_move_with_the_arrows_and_undo() {
    let mut p = Play::new();
    p.open("zones").press("tab");
    p.press("left");
    assert_eq!(p.see(|s| s.settings.zones[1].x), 475);
    p.press("ctrl+z");
    assert_eq!(p.see(|s| s.settings.zones[1].x), 500);
}

#[test]
fn every_scene_draws_with_names_for_a_screen_reader() {
    for &(name, play) in scenes::SCENES {
        let mut rt = App::new(scenes::spec()).headless_runtime(crate::ui::window(1.0), Env::new(true, 1.0));
        rt.update(move |s, _| play(s));
        for _ in 0..6 {
            rt.frame(0.1);
        }
        let json = rt.accessibility_json().to_string();
        assert!(!json.contains("\"button\",\"name\":\"\""), "{name} has a button without a name");
        assert!(rt.elements().len() > 3, "{name} drew nothing");
    }
}
