//! The keyboard, end to end: real key events into the real window, drawn headlessly over a
//! made-up machine whose diary says what it was asked to do.

use crate::host::Ask;
use crate::scenes::{
    self,
    machine::{Diary, with},
};
use crate::state::{HOLD_SECONDS, Page, State};
use bloodshed_engine::{Effect, Scope};
use rune::{App, Env, Ime, Key, KeyEvent, Mods, Runtime};

mod late;
mod notes;
mod pages;

/// The skin worn is one for the whole program: tests that change it take turns.
fn dressing_room() -> std::sync::MutexGuard<'static, ()> {
    static ROOM: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ROOM.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Play {
    rt: Runtime<State>,
    diary: Diary,
}

impl Play {
    fn new() -> Self {
        let diary = Diary::default();
        let desk = with(diary.clone());
        let app = crate::window(App::new(crate::spec()).init(move || scenes::over(desk)));
        let mut play = Self { rt: app.headless_runtime(crate::ui::Fit::WHOLE.window(), Env::new(true, 1.0)), diary };
        play.run(0.1);
        play.diary.take();
        play
    }
    /// Lets `seconds` go by, a frame at a time.
    fn run(&mut self, seconds: f64) -> &mut Self {
        for _ in 0..(seconds * 60.0).ceil() as usize {
            self.rt.frame(1.0 / 60.0);
        }
        self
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
    crate::ui::event(chord).expect(chord)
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
        s.list_mut().unwrap().query = crate::state::field("clip");
        s.requery();
        crate::views::list::run(s, 0, tx);
        assert!(s.list().unwrap().eager.is_some());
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
fn files_are_looked_through_again_when_it_is_shown_a_while_later() {
    let mut p = Play::new();
    p.rt.update(|s, _| s.files_seen = Some(0.0));
    let mut show_after = |seconds: f64| {
        p.rt.update(|s, _| s.hide());
        p.rt.frame(seconds);
        p.rt.update(|s, tx| s.show(None, tx));
        p.see(|s| s.files_seen.is_none())
    };
    assert!(!show_after(5.0), "not on every show");
    assert!(show_after(crate::state::FILES_AGE), "new files are found without a restart");
}

#[test]
fn a_list_cut_short_does_not_pass_for_the_whole() {
    let mut p = Play::new();
    let mut said = |n: usize| {
        p.rt.update(move |s, tx| {
            let row = s.list().unwrap().rows[0].clone();
            s.open_view("files", "", tx);
            s.list_mut().unwrap().rows = vec![row; n].into();
        });
        let said = p.see(|s| s.list().unwrap().status());
        p.run(0.1);
        said
    };
    assert_eq!([said(1), said(199), said(200)], ["1 file", "199 files", "First 200 files"]);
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
fn what_the_engine_saved_itself_is_not_written_over() {
    let mut p = Play::new();
    scenes::machine::SAVED_TONE.set(4);
    p.rt.update(|s, tx| {
        s.show(None, tx);
        crate::effects::perform(s, vec![Effect::System("settings-changed".into())], None, false, tx);
    });
    p.run(0.2);
    assert_eq!(p.see(|s| (s.settings.skin_tone, s.visible)), (4, true));
    p.rt.update(|s, tx| s.change(tx, |set| set.sounds = false));
    p.run(0.1);
    let saved = p.diary.take().into_iter().rfind(|l| l.starts_with("call settings.set")).unwrap();
    assert_eq!(saved, r#"call settings.set {"sounds":false}"#, "what did not change is not sent");
    scenes::machine::SAVED_TONE.set(0);
}

#[test]
fn a_skin_is_tried_before_it_is_kept() {
    let _turn = dressing_room();
    use bloodshed_forge::Skin;
    let mut p = Play::new();
    p.rt.update(|s, tx| {
        s.open_view("settings", "appearance", tx);
        tx.focus("skin-garnet", true);
    });
    p.run(0.1);
    p.press("right");
    assert_eq!(p.see(|s| (s.dressed, s.settings.skin.clone())), (Skin::Reliquary, "garnet".into()));
    p.press("escape");
    assert_eq!(p.see(|s| (s.dressed, s.stack.len())), (Skin::Garnet, 2), "back to the old one, still on the page");
    p.rt.update(|_, tx| tx.focus("skin-garnet", true));
    p.run(0.05);
    p.press("right").press("right").press("enter");
    assert_eq!(p.see(|s| (s.dressed, s.settings.skin.clone())), (Skin::Nightshade, "nightshade".into()));
    p.press("escape");
    assert_eq!(p.see(|s| (s.dressed, s.stack.len())), (Skin::Nightshade, 1));
}

/// Any arrows, Enter and Escape on the skins end where the same keys end when pressed slowly,
/// which is where a plain reading of the rules says: the look follows the latest choice.
#[test]
fn skins_follow_the_keys_at_any_speed() {
    let _turn = dressing_room();
    use bloodshed_forge::Skin;
    const KEYS: [&str; 4] = ["right", "left", "enter", "escape"];
    let mut p = Play::new();
    // Where the keys lead: the skin that shows, and the one that is kept. `None`: off the page.
    let rules = |keys: &[&str]| {
        let (mut tried, mut kept) = (None::<usize>, 0);
        for &key in keys {
            match key {
                "right" => tried = Some((tried.unwrap_or(kept) + 1) % 6),
                "left" => tried = Some((tried.unwrap_or(kept) + 5) % 6),
                "enter" => kept = tried.take().unwrap_or(kept),
                _ if tried.take().is_none_or(|t| t == kept) => return None,
                _ => {}
            }
        }
        Some((Skin::ALL[tried.unwrap_or(kept)], Skin::ALL[kept].key().to_owned()))
    };
    let mut check = |keys: &[&str], gap: f64, quality: crate::api::QualityChoice, worn: bool| {
        let Some(want) = rules(keys) else { return };
        p.rt.update(move |s, tx| {
            s.start_over();
            s.settings = crate::api::Settings { first_run_done: true, quality, ..Default::default() };
            s.show(None, tx);
            s.open_view("settings", "appearance", tx);
            tx.focus("skin-garnet", true);
        });
        p.run(0.05);
        for key in keys {
            p.rt.key(event(key));
            p.rt.key_up(event(key));
            p.run(gap);
        }
        p.run(0.05);
        let now = p.see(|s| (s.dressed, s.settings.skin.clone()));
        assert_eq!(now, want, "{keys:?}, {gap} s apart, {quality:?}");
        // The metal is forged on a thread of its own, in real time.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while worn && bloodshed_forge::worn() != want.0 {
            assert!(std::time::Instant::now() < until, "{keys:?}: chosen, and never put on");
            std::thread::sleep(std::time::Duration::from_millis(10));
            p.run(0.05);
        }
    };
    use crate::api::QualityChoice::{Full, Low};
    // Shortest first, so the first failure is the simplest one.
    for n in 1..=3u32 {
        for code in 0..4usize.pow(n) {
            let keys: Vec<&str> = (0..n).map(|i| KEYS[code / 4usize.pow(i) % 4]).collect();
            check(&keys, 0.0, Low, false);
            check(&keys, 0.05, Low, false);
        }
    }
    let some: [&[&str]; 4] =
        [&["right"; 3], &["right", "right", "enter", "left"], &["left", "right"], &["left", "escape"]];
    for keys in some {
        for gap in [0.0, 0.05, 0.4] {
            check(keys, gap, Full, true);
        }
    }
}

#[test]
fn a_skin_only_looked_at_is_gone_when_the_page_is() {
    let _turn = dressing_room();
    use bloodshed_forge::Skin;
    let mut p = Play::new();
    p.rt.update(|s, tx| {
        s.show(None, tx);
        s.open_view("settings", "appearance", tx);
        tx.focus("skin-garnet", true);
    });
    p.run(0.1);
    p.press("right");
    assert_eq!(p.see(|s| s.dressed), Skin::Reliquary);
    p.rt.update(|s, _| s.hide());
    p.run(0.1);
    assert_eq!(p.see(|s| s.dressed), Skin::Garnet);
}

#[test]
fn every_skin_draws_and_an_unknown_one_is_garnet() {
    let _turn = dressing_room();
    use bloodshed_forge::Skin;
    let mut p = Play::new();
    let names = Skin::ALL.map(|s| (s.key(), s));
    for (name, skin) in names.into_iter().chain([("velvet", Skin::Garnet)]) {
        p.rt.update(move |s, tx| s.change(tx, |set| set.skin = name.into()));
        p.run(0.1);
        assert_eq!(p.see(|s| s.dressed), skin);
        assert_eq!(p.title(), "Firefox");
    }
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
fn blood_rises_while_the_key_is_held_and_falls_when_it_is_let_go() {
    use crate::api::QualityChoice::{Full, Low};
    let _turn = dressing_room();
    for quality in [Low, Full] {
        let mut p = Play::new();
        p.rt.update(move |s, _| s.settings.quality = quality);
        p.open("processes").press("ctrl+shift+f").run(0.5);
        let row = p.see(|s| crate::views::list::row_key(s.list().unwrap().row().unwrap()));
        // How much of the row is redder than it is anything else.
        let red = |p: &mut Play| {
            let drawn = p.rt.capture_subtree_pixels(&row).unwrap();
            let dots = drawn.rgba();
            dots.as_chunks::<4>().0.iter().map(|c| u64::from(c[0].saturating_sub(c[1].max(c[2])))).sum::<u64>()
        };
        let asked = red(&mut p);
        p.rt.key(event("enter"));
        p.run(HOLD_SECONDS * 0.25);
        let early = red(&mut p);
        p.run(HOLD_SECONDS * 0.5);
        let late = red(&mut p);
        p.rt.key_up(event("enter"));
        p.run(1.5);
        let gone = red(&mut p);
        assert!(asked < early && early < late && gone < early, "{quality:?}: {asked} {early} {late} {gone}");
    }
}

#[test]
fn gnome_takes_the_hotkey_only_when_its_button_is_pressed() {
    let caps = crate::keys::hotkey_caps("ctrl+space").join(" + ");
    let set = format!("Set {caps} in GNOME");
    for (key, button, wish) in [(None, set.as_str(), true), (Some("ctrl+space"), "Take it out of GNOME", false)] {
        for place in ["settings", "welcome"] {
            let mut p = Play::new();
            p.rt.update(move |s, _| {
                s.settings.hotkey = "ctrl+space".into();
                scenes::gnome(s, key, None);
            });
            p.open(place);
            if place == "welcome" {
                p.press("enter");
            }
            let asked = |p: &mut Play| p.see(|s| s.host.log.iter().filter(|a| matches!(a, Ask::InGnome(_))).count());
            assert_eq!(asked(&mut p), 0, "{place}: only on their word");
            p.rt.focus_by_role("button", button);
            p.press("enter");
            assert!(p.see(|s| s.host.log.contains(&Ask::InGnome(wish))), "{place}: {button}");
            assert_eq!(asked(&mut p), 1);
            // Refused, the button keeps the keyboard for another try. Once it is done, Enter goes on.
            let answered = |p: &mut Play, key: Option<&'static str>, refused: Option<&'static str>| {
                p.rt.update(move |s, tx| {
                    scenes::gnome(s, key, refused);
                    crate::views::welcome::gnome_done(s, tx);
                });
                p.run(0.1).press("enter");
            };
            answered(&mut p, key, Some("GNOME already uses this key."));
            assert_eq!(asked(&mut p), 2, "{place}: pressed again");
            if place == "welcome" {
                answered(&mut p, wish.then_some("ctrl+space"), None);
                assert_eq!(asked(&mut p), 2, "{button} is not taken back");
                assert!(p.see(|s| matches!(s.page(), Page::Welcome(w) if w.step == 2)));
            }
        }
    }
}

/// Runs a command by its key while the window is hidden, as its hotkey does.
fn by_hotkey(key: &'static str) -> Play {
    let mut p = Play::new();
    p.rt.update(|s, _| s.hide());
    p.run(0.1);
    p.rt.update(move |s, tx| assert!(crate::effects::run_command(s, key, tx)));
    p.run(0.2);
    p
}

#[test]
fn a_command_run_by_its_hotkey_shows_its_page() {
    let mut p = by_hotkey("clipboard");
    assert_eq!((p.see(|s| s.visible), p.scope()), (true, Some(Scope::Clipboard)));
}

#[test]
fn a_command_run_by_its_hotkey_asks_where_the_question_can_be_seen() {
    let mut p = by_hotkey("empty-trash");
    assert!(p.see(|s| s.visible));
    assert_eq!(p.title(), "Empty the trash");
    assert_eq!(p.see(|s| s.hold.as_ref().map(|h| h.row)), Some(115));
    p.said();
    p.rt.key(event("enter"));
    p.run(HOLD_SECONDS + 0.1);
    assert_eq!(p.said(), ["act 115 1 sure"]);
}

#[test]
fn a_script_with_the_name_of_a_command_is_not_run_in_its_place() {
    scenes::machine::TWIN.set(true);
    let mut p = by_hotkey("empty-trash");
    assert_eq!(p.see(|s| s.hold.as_ref().map(|h| h.row)), Some(115));
    assert!(!p.said().iter().any(|l| l.starts_with("act 900")));
    scenes::machine::TWIN.set(false);
}

#[test]
fn a_setting_changed_before_the_saved_ones_are_here_costs_none_of_them() {
    let mut p = Play::new();
    scenes::machine::SAVED_TONE.set(4);
    p.rt.update(|s, tx| {
        s.settings = crate::api::Settings::default();
        s.read = false;
        s.change(tx, |set| set.sounds = false);
    });
    p.run(0.2);
    let calls = p.diary.take();
    let at = |what: &str| calls.iter().position(|l| l.starts_with(what));
    assert!(calls.contains(&r#"call settings.set {"sounds":false}"#.to_owned()), "{calls:?}");
    assert!(at("call settings.set") < at("call settings.get"), "read once more, with the change in it: {calls:?}");
    assert_eq!(p.see(|s| s.settings.skin_tone), 4);
    scenes::machine::SAVED_TONE.set(0);
}

#[test]
fn a_new_zone_has_a_name_of_its_own_and_a_small_one_can_be_resized() {
    let mut p = Play::new();
    p.rt.update(|s, _| {
        let zone = |name: &str, x, w| crate::api::Zone { name: name.into(), x, y: x, w, h: w };
        s.settings.zones = vec![zone("Zone 1", 950, 50), zone("Zone 3", 0, 500)];
    });
    p.open("zones");
    let small = |p: &mut Play| p.see(|s| (s.settings.zones[0].x, s.settings.zones[0].w));
    for (key, shift, want) in [
        (Key::Left, true, (950, 50)),
        (Key::Right, true, (950, 50)),
        (Key::Left, false, (925, 50)),
        (Key::Right, true, (925, 75)),
    ] {
        let mut ev = KeyEvent::from(key);
        ev.mods.shift = shift;
        p.rt.key(ev);
        p.run(0.05);
        assert_eq!(small(&mut p), want);
    }
    p.press("ctrl+n").press("ctrl+n");
    let names = p.see(|s| s.settings.zones.iter().map(|z| z.name.clone()).collect::<Vec<_>>());
    assert_eq!(names, ["Zone 1", "Zone 3", "Zone 2", "Zone 4"]);
}

#[test]
fn the_button_that_clears_the_history_asks_first() {
    let mut p = Play::new();
    p.rt.update(|s, tx| {
        s.open_view("settings", "clipboard", tx);
    });
    p.run(0.1);
    p.said();
    p.rt.update(|_, tx| tx.focus("clip-clear", true));
    p.run(0.1);
    p.press("enter").run(0.2);
    assert_eq!(p.said(), ["act 117 1", "act 117 1"], "it is looked up, then it asks");
    assert_eq!((p.title().as_str(), p.see(|s| s.hold.is_some())), ("Clear clipboard history", true));
    p.press("escape").press("escape").press("escape");
    assert!(matches!(p.rt.state.page(), Page::Settings(_)), "back where the button is");
}

#[test]
fn a_search_from_outside_leaves_unfinished_work_one_step_back() {
    let mut p = Play::new();
    p.open("snippet").type_in("Dear").rt.update(|s, tx| {
        crate::cli::obey(s, crate::cli::Order::Query("fi".into()), None, None, tx);
    });
    p.run(0.1);
    assert_eq!(p.see(|s| s.list().map(|l| l.query.text.clone())).as_deref(), Some("fi"));
    p.press("escape").press("escape");
    assert!(matches!(p.rt.state.page(), Page::Form(f) if f.name.text == "Dear"));
}

#[test]
fn moving_on_lets_a_question_go() {
    let mut p = Play::new();
    p.open("processes").press("ctrl+shift+f").press("down");
    assert!(p.see(|s| s.hold.is_none()));
    assert_eq!(p.title(), "files");
}

#[test]
fn a_paste_is_told_how_far_the_cursor_goes_back() {
    let mut p = Play::new();
    p.type_in("129.50 * 1.2").press("ctrl+shift+v");
    p.run(0.1);
    assert_eq!(p.said(), ["act 1 9", "paste 2"]);
}

#[test]
fn a_snap_is_told_the_work_area() {
    let mut p = Play::new();
    p.type_in("snap").press("enter");
    assert_eq!(p.said(), [r#"act 5 1 {"h":1050,"w":1920,"x":0,"y":30}"#, "move w1 0,30 960x1050"]);
}

/// Our own window stays in front for a moment after it was told to go.
#[test]
fn window_commands_wait_for_the_window_underneath() {
    use crate::scenes::machine::{BESIDE, FRONT, LINGERS, front};
    for (beside, zone) in [(false, "move w1 0,30 960x1050"), (true, "move w1 1920,100 500x800")] {
        let mut p = Play::new();
        BESIDE.set(beside);
        p.open("zones");
        LINGERS.set(4);
        p.press("enter");
        assert_eq!(p.said(), [zone]);
        assert!(!p.see(|s| s.visible));
        LINGERS.set(4);
        p.rt.update(|s, tx| {
            s.show(None, tx);
            crate::effects::perform(s, vec![Effect::System("always-on-top".into())], None, false, tx);
        });
        p.run(0.1);
        assert_eq!(p.said(), ["top w1 true"]);
    }

    // What was in front when ours opened helps only where nobody tells what is in front now.
    let refused = bloodshed_platform::Failure::Unsupported("Nobody tells.".into());
    for (now, moved) in [(Ok(Some(front())), "w1"), (Err(refused), "before"), (Ok(None), "before")] {
        let mut p = Play::new();
        p.open("zones");
        p.rt.update(|s, _| s.under = Some(bloodshed_engine::Record { key: "before".into(), ..front() }));
        FRONT.set(now);
        p.press("enter");
        assert_eq!(p.said(), [format!("move {moved} 0,30 960x1050")]);
    }
}

#[test]
fn a_failure_is_said_and_escape_puts_it_away() {
    let mut p = Play::new();
    p.press("down").press("down").press("enter");
    let toast = p.see(|s| s.toast.clone()).unwrap();
    assert!(toast.bad && toast.title.contains("start that app") && toast.body.contains("not found"));
}

#[test]
fn a_failure_nobody_saw_is_still_there_when_the_window_is() {
    let mut p = Play::new();
    p.press("down").press("down").press("enter");
    assert!(!p.see(|s| s.visible));
    p.run(20.0);
    p.rt.update(|s, tx| s.show(None, tx));
    p.run(0.1);
    assert!(p.see(|s| s.toast.as_ref().is_some_and(|t| t.bad)), "it waited to be read");
    p.run(10.0);
    assert!(p.see(|s| s.toast.is_none()), "and goes away once it had its time");
}

#[test]
fn a_file_window_that_does_not_open_says_so() {
    let mut p = Play::new();
    p.rt.update(|s, tx| {
        s.host.log.clear();
        assert_eq!(s.picked(Ok(Some(1)), tx), Some(1));
        assert_eq!(s.picked::<u8>(Ok(None), tx), None);
        assert_eq!(s.host.log, [Ask::Focus, Ask::Focus], "its keyboard comes back, chosen or not");
        assert!(s.toast.is_none(), "closing it is not a failure");
        assert_eq!(s.picked::<u8>(Err(rune::FileDialogError("no desktop portal".into())), tx), None);
        assert!(s.toast.as_ref().is_some_and(|t| t.bad && t.body == "no desktop portal"));
    });
}

#[test]
fn files_that_come_in_can_be_worked_on_at_once() {
    let mut p = Play::new();
    p.open("rename").rt.update(|s, tx| crate::views::rename::add(s, &scenes::machine::photos(), tx));
    p.run(0.1);
    p.type_in("IMG");
    assert!(matches!(p.rt.state.page(), Page::Rename(r) if r.find.text == "IMG"));
    let mut p = Play::new();
    p.open("resize").rt.update(|s, tx| crate::views::resize::images(s, scenes::machine::pictures(), 0, tx));
    p.run(0.1);
    p.type_in("800");
    assert!(matches!(p.rt.state.page(), Page::Resize(r) if r.width.text == "800"));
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

/// On every system, and however the one already there is spelled.
#[test]
fn a_hotkey_in_use_is_refused_with_a_reason() {
    use rune::KeyPlatform::{Linux, Mac, Windows};
    let trouble = |p: &mut Play| p.see(|s| if let Page::Settings(q) = s.page() { q.trouble.clone() } else { None });
    for (on, there) in [
        (Linux, "ctrl+shift+e"),
        (Linux, "Shift+Control+E"),
        (Windows, "mod+shift+e"),
        (Mac, "ctrl+shift+e"),
        (Mac, "shift+control+KeyE"),
    ] {
        let press = |key: char, ctrl| {
            let ctrl_is_primary = on != Mac;
            let mods = Mods { ctrl, shift: true, logo: !ctrl, cmd: ctrl == ctrl_is_primary, ..Mods::NONE };
            KeyEvent { key: Key::Command(key), mods }
        };
        let mut p = Play::new();
        p.rt.set_key_platform(on);
        p.rt.update(|s, tx| {
            s.settings.hotkeys.insert("emoji".into(), there.into());
            s.open_view("settings", "", tx);
        });
        p.run(0.1);
        p.rt.update(|s, _| {
            if let Page::Settings(q) = s.page_mut() {
                q.recording = Some(String::new());
            }
        });
        p.rt.key(press('e', true));
        p.run(0.1);
        let why = trouble(&mut p).unwrap();
        assert!(why.contains("already used for “Emoji”"), "{why}");
        // Super is another key, on a Mac as well.
        p.rt.key(press('e', false));
        p.run(0.1);
        assert_eq!(p.see(|s| s.settings.hotkey.clone()), "shift+super+e", "{on:?}");
        assert!(p.see(|s| s.host.log.contains(&Ask::Hotkeys)), "in use at once");
    }
}

/// The system gives our own hotkeys to us as hotkeys, never as keys the recorder could hear.
#[test]
fn a_hotkey_of_ours_pressed_while_recording_is_an_answer_and_does_not_go_off() {
    let mut p = Play::new();
    p.open("settings").rt.update(|s, tx| {
        s.settings.hotkeys.insert("emoji".into(), "ctrl+alt+e".into());
        assert!(!crate::views::settings::caught(s, "ctrl+alt+e", tx), "nothing is being recorded");
        let Page::Settings(q) = s.page_mut() else { unreachable!() };
        q.recording = Some("notes".into());
        assert!(crate::views::settings::caught(s, "ctrl+alt+e", tx));
        let Page::Settings(q) = s.page_mut() else { unreachable!() };
        assert!(q.trouble.as_ref().unwrap().contains("already used for “Emoji”"));
        q.recording = Some("emoji".into());
        assert!(crate::views::settings::caught(s, "ctrl+alt+e", tx));
        let Page::Settings(q) = s.page_mut() else { unreachable!() };
        assert_eq!((&q.recording, &q.trouble), (&None, &None), "its own hotkey again is no trouble");
        q.recording = Some("notes".into());
        s.hide();
        assert!(!crate::views::settings::caught(s, "ctrl+alt+e", tx), "nobody can see the recorder");
    });
}

#[test]
fn the_keyboard_goes_on_from_a_new_alias() {
    let mut p = Play::new();
    p.rt.update(|s, tx| {
        s.open_view("settings", "hotkeys", tx);
    });
    p.run(0.1);
    p.rt.update(|s, tx| {
        let Page::Settings(q) = s.page_mut() else { unreachable!() };
        q.alias = Some(("notes".into(), crate::state::field("nn")));
        tx.focus_when_shown("alias-edit", false);
    });
    p.run(0.1);
    p.press("enter").run(0.1);
    p.rt.update(|_, tx| assert!(tx.focused().is_some_and(|k| k.ends_with("alias-notes")), "{:?}", tx.focused()));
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
fn a_long_text_scrolls_in_its_field_and_stays_off_the_footer() {
    for (view, field) in [("notes", "note-body"), ("text", "text-in"), ("qr", "qr-in"), ("snippet", "form-2")] {
        let mut p = Play::new();
        p.open(view).rt.update(move |_, tx| tx.focus(field, true));
        p.run(0.1);
        for _ in 0..60 {
            p.rt.key(event("x"));
            p.rt.key(event("enter"));
        }
        p.run(1.0);
        let room = p.rt.find(&format!("{field}-room")).unwrap();
        let text = p.rt.find(field).unwrap();
        assert!(
            room.1 < crate::ui::Fit::WHOLE.window().1 * 0.7,
            "{view}: the field ends inside the page, not at {room:?}"
        );
        assert!(text.1 < room.1 - 100.0, "{view}: the line being typed is in sight: {text:?} in {room:?}");
    }
}

#[test]
fn every_scene_draws_with_names_for_a_screen_reader() {
    let _turn = dressing_room();
    // One window for all of them: the frame is forged once, not once for every scene.
    let mut rt = App::new(scenes::spec()).headless_runtime(crate::ui::Fit::WHOLE.window(), Env::new(true, 1.0));
    for &(name, play) in scenes::SCENES {
        rt.update(move |s, _| {
            bloodshed_forge::wear(bloodshed_forge::Skin::Garnet);
            let forged = std::mem::take(&mut s.frame);
            *s = scenes::state();
            s.frame = forged;
            play(s);
        });
        for _ in 0..6 {
            rt.frame(0.1);
        }
        let json = rt.accessibility_json().to_string();
        assert!(!json.contains("\"button\",\"name\":\"\""), "{name} has a button without a name");
        assert!(rt.elements().len() > 3, "{name} drew nothing");
    }
}

#[test]
fn a_software_adapter_means_low_unless_full_was_asked_for() {
    use crate::api::QualityChoice::{Auto, Full, Low};
    use bloodshed_forge::Quality;
    let mut p = Play::new();
    for (card, choice, wanted) in [
        (true, Auto, Quality::Full),
        (true, Low, Quality::Low),
        (false, Auto, Quality::Low),
        (false, Low, Quality::Low),
        (false, Full, Quality::Full),
    ] {
        p.rt.update(move |s, _| (s.software, s.card, s.settings.quality) = (false, card, choice));
        assert_eq!(p.see(|s| s.quality()), wanted, "card: {card}, chosen: {choice:?}");
    }
}

#[test]
fn the_first_show_waits_for_its_looks_but_not_for_long() {
    let mut p = Play::new();
    let mut again = |read, looked| {
        p.rt.update(move |s, _| s.unstage(read, looked));
        p.run(0.1);
        let soon = p.see(|s| s.staged);
        p.run(2.0);
        (soon, p.see(|s| s.staged))
    };
    assert_eq!(again(true, true), (true, true));
    assert_eq!(again(false, true), (false, true), "the settings say which skin");
    assert_eq!(again(true, false), (false, true), "the screen says how sharp");
}

#[test]
fn the_first_picture_has_its_frame() {
    let _turn = dressing_room();
    let mut p = Play::new();
    p.rt.update(|s, tx| {
        // A window that never opened, about to, with the last thing it waited for just in.
        s.unstage(true, true);
        (s.visible, s.card, s.frame) = (false, false, bloodshed_forge::Frame::new());
        bloodshed_forge::picture::rest();
        s.show(None, tx);
        s.forge_ahead();
    });
    let s = &p.rt.state;
    let scale = s.displays[0].scale as f32;
    let bare = s.frame.wrap(crate::look::of(s), crate::ui::PANEL, scale, &s.heart, rune::el());
    let drawn = p.rt.capture_el_pixels(bare, crate::ui::Fit::WHOLE.window(), 1.0).unwrap();
    // Above the panel there is nothing but metal.
    let (wide, dots) = (drawn.size().0 as usize, drawn.rgba());
    let above = dots.as_chunks::<4>().0.iter().take(wide * 40);
    assert!(above.filter(|p| p[3] > 0).count() > 1000, "a panel without its frame");
}

#[test]
fn the_window_fits_every_screen_at_every_text_size() {
    use bloodshed_engine::Rect;
    use bloodshed_platform::Display;
    let mut s = scenes::state();
    for (w, h) in [(800, 480), (1024, 600), (1280, 720), (1366, 768), (1440, 900), (1920, 1080), (3840, 2160)] {
        // On a Mac or a Wayland desktop the scale is in the numbers already.
        for (scale, unit) in [(1.0, 1.0), (1.25, 1.25), (1.5, 1.5), (2.0, 2.0), (2.0, 1.0)] {
            let area = |x| Rect { x, y: 30, w, h: h - 70 };
            let one = |id: &str, x, scale, unit| Display {
                id: id.into(),
                frame: area(x),
                work_area: area(x),
                scale,
                unit,
                primary: x == 0,
            };
            // A second, larger screen changes nothing for the small one.
            s.displays = vec![one("a", 0, scale, unit), one("b", w, 1.0, 1.0)];
            for text in [0.8, 1.0, 1.15, 1.3, 1.6] {
                s.settings.text_scale = text;
                let fit = crate::ui::fit(&s);
                let (wide, high) = fit.window();
                let (room, tall) = (w as f32 / unit as f32, (h - 70) as f32 / unit as f32);
                let what = format!("{w}x{h} at {scale}, unit {unit}, text {text}: {fit:?}");
                assert!(fit.scale <= text, "{what}");
                if room >= 440.0 && tall >= 270.0 {
                    assert!(wide <= room + 1.0 && high + fit.top <= tall + 1.0, "{what}");
                }
                let whole = crate::ui::Fit { scale: text, ..crate::ui::Fit::WHOLE };
                if room >= whole.window().0 && tall >= whole.window().1 + whole.top {
                    assert_eq!((fit.scale, fit.panel), (whole.scale, whole.panel), "nothing gives way: {what}");
                }
                // The list gives way first, the text only when the list cannot any more.
                assert!(fit.scale == text || fit.panel.1 < 345.0 || wide >= room - 2.0, "{what}");
            }
        }
    }
    s.displays.clear();
    s.settings.text_scale = 1.0;
    assert_eq!(crate::ui::fit(&s), crate::ui::Fit::WHOLE, "nothing known about the screen: as designed");
}

/// The forms of the welcome page: its three steps, and the second where the desktop keeps hotkeys.
const WELCOMES: [&str; 7] = [
    "welcome",
    "welcome-hotkey",
    "welcome-by-hand",
    "welcome-gnome",
    "welcome-gnome-set",
    "welcome-gnome-refused",
    "welcome-ready",
];

#[test]
fn nothing_on_the_welcome_page_overlaps_on_any_screen_at_any_text_size() {
    use bloodshed_engine::Rect;
    // The five sizes the settings offer, and the two ends of what a settings file may say.
    let sizes = [0.8, 0.9, 1.0, 1.15, 1.3, 1.5, 1.6];
    for form in WELCOMES {
        let mut p = Play::new();
        p.rt.update(move |s, tx| scenes::stage(form, s, tx));
        p.run(1.0);
        let mut whole = std::collections::HashMap::new();
        for high in (480..=900).rev().step_by(20) {
            for size in sizes {
                p.rt.update(move |s, _| {
                    let area = Rect { x: 0, y: 0, w: 1366, h: high };
                    s.displays = vec![bloodshed_platform::Display {
                        id: "one".into(),
                        frame: area,
                        work_area: area,
                        scale: 1.0,
                        unit: 1.0,
                        primary: true,
                    }];
                    s.settings.text_scale = size;
                });
                p.run(0.1);
                let what = format!("{form}, {high} high, text {size}");
                let all: Vec<_> = p.rt.elements().into_iter().collect();
                let of = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect);
                let must = |key: &str| of(key).unwrap_or_else(|| panic!("{what}: no {key}"));
                let room = all.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("welcome-room")));
                let [_, top, _, tall] = room.unwrap_or_else(|| panic!("{what}: no page")).rect;
                let parts: Vec<_> = (0..20).filter_map(|i| Some((i, of(&format!("welcome-part-{i}"))?))).collect();
                assert!(parts.len() >= 3, "{what}: {} parts", parts.len());
                for pair in parts.windows(2) {
                    let ([_, a, _, h], [_, b, ..]) = (pair[0].1, pair[1].1);
                    assert!(a + h <= b + 0.6, "{what}: part {} ends at {}, the next begins at {b}", pair[0].0, a + h);
                }
                // From the top of the page to the foot of the window, all of it in sight or in reach.
                let ([_, first, ..], [_, last, _, h]) = (parts[0].1, parts[parts.len() - 1].1);
                assert!(first >= top - 0.6, "{what}: the first part begins {} above the page", top - first);
                let (dots, go, foot) = (must("welcome-dots"), must("welcome-go"), must("footer"));
                let over = last + h - (top + tall);
                assert!(top + tall + 13.0 <= dots[1] + 0.6, "{what}: the dots touch the page");
                assert!(dots[1] + dots[3] <= go[1] && go[1] + go[3] <= foot[1], "{what}: {dots:?} {go:?} {foot:?}");
                if over > 0.6 {
                    let key = room.unwrap().key.clone().unwrap().to_string();
                    p.rt.update(move |_, tx| tx.scroll_to(key, 0.0, 9999.0));
                    p.run(0.6);
                    let key = format!("welcome-part-{}", parts[parts.len() - 1].0);
                    let end = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&*key)).unwrap().rect;
                    assert!(end[1] + end[3] <= top + tall + 0.6, "{what}: the end is {over} out of reach");
                    let key = room.unwrap().key.clone().unwrap();
                    p.rt.update(move |_, tx| tx.scroll_to(key, 0.0, 0.0));
                    p.run(0.6);
                }
                // Text keeps its height; only the heart, the air and the lines of keys give way, and never all.
                for (i, r) in &parts {
                    let key = format!("welcome-part-{i}");
                    let words = all.iter().any(|e| e.key.as_deref() == Some(&*key) && e.text.is_some());
                    let full = *whole.entry((*i, parts.len())).or_insert(r[3]);
                    let least = if words { full - 0.6 } else { 3.4 };
                    assert!(r[3] >= least, "{what}: part {i} is {} high, and {full} with all the room", r[3]);
                }
            }
        }
    }
}

#[test]
fn the_keyboard_waits_only_for_a_window_to_type_into() {
    for key in crate::host::TYPED {
        let mut p = Play::new();
        p.rt.update(|s, tx| {
            s.hide();
            s.open_view(key, "", tx);
            s.show(None, tx);
        });
        p.run(0.2);
        assert!(p.see(|s| s.visible && s.stack.len() == 2), "{key} opens a page");
        let typed = p.type_in("ab").rt.accessibility_json().to_string();
        assert!(typed.contains("ab"), "{key}: what is typed arrives in a field");
    }
}

#[test]
fn a_list_of_apps_never_to_keep_from_holds_where_the_app_in_front_is_unknown() {
    use crate::scenes::machine::{FRONT, front};
    let of = |app: &str| Ok(Some(bloodshed_engine::Record { subtitle: app.into(), ..front() }));
    let hidden = || Err(bloodshed_platform::Failure::Unsupported("GNOME does not tell.".into()));
    // What is in front, what is on the list, and whether a copy may be kept.
    for (front, list, kept) in [
        (of("Editor"), &[][..], true),
        (of("Editor"), &["vault"], true),
        (of("My Vault"), &["vault"], false),
        (of(""), &[], true),
        (of(""), &["vault"], false),
        (Ok(None), &[], true),
        (Ok(None), &["vault"], false),
        (hidden(), &[], true),
        (hidden(), &["vault"], false),
    ] {
        let mut p = Play::new();
        let case = format!("{front:?} {list:?}");
        FRONT.set(front);
        p.rt.update(move |s, _| {
            s.settings.clip_excluded = list.iter().map(|a| a.to_string()).collect();
            crate::clip::keep(s, &rune::ClipboardContent::new("hunter2"));
        });
        p.run(0.1);
        assert_eq!(p.said().contains(&"clip hunter2".to_owned()), kept, "{case}");
    }
}

#[test]
fn settings_say_when_nothing_is_kept_because_of_the_list() {
    let mut p = Play::new();
    p.rt.update(|s, tx| {
        s.open_view("settings", "clipboard", tx);
    });
    p.run(0.1);
    assert_eq!(p.see(|s| s.front_hidden.clone()), None);
    p.press("escape");
    crate::scenes::machine::FRONT.set(Err(bloodshed_platform::Failure::Unsupported("GNOME does not tell.".into())));
    p.rt.update(|s, tx| {
        s.open_view("settings", "clipboard", tx);
    });
    p.run(0.1);
    assert_eq!(p.see(|s| s.front_hidden.clone()).as_deref(), Some("GNOME does not tell."));
}

/// A window as a desktop lists it: its key, its app, and whether it is in front.
fn listed(key: &str, app: &str, active: bool) -> bloodshed_engine::Record {
    let flags = if active { bloodshed_platform::flag::ACTIVE } else { 0 };
    bloodshed_engine::Record { key: key.into(), subtitle: app.into(), flags, ..Default::default() }
}

#[test]
fn a_paste_goes_only_into_the_window_the_launcher_was_opened_over() {
    use crate::scenes::machine::OPEN;
    let (a, b) = (|on| listed("a", "Editor", on), |on| listed("b", "Chat", on));
    let twin = |on| listed("c", "Editor", on);
    // What was in front when it opened, what is in front at the paste, and whether it pastes.
    for (then, now, pastes) in [
        (vec![a(true), b(false)], vec![a(true), b(false)], true),
        (vec![a(true), b(false)], vec![b(true), a(false)], false),
        (vec![a(true), twin(false)], vec![twin(true), a(false)], false),
        // It was closed meanwhile.
        (vec![a(true), b(false)], vec![b(true)], false),
        // It has another title now, and with it another key.
        (vec![a(true), b(false)], vec![twin(true), b(false)], true),
        // The desktop does not tell, then or now.
        (vec![], vec![b(true)], true),
        (vec![a(true)], vec![], true),
        (vec![a(true), b(false)], vec![a(false), b(false)], true),
    ] {
        let case = format!("{then:?} {now:?}");
        let mut p = Play::new();
        p.rt.update(|s, _| s.hide());
        OPEN.set(then);
        p.rt.update(|s, tx| s.show(None, tx));
        p.run(0.1);
        OPEN.set(now);
        p.said();
        p.rt.update(|s, _| crate::effects::act(s, 1, 9, 0));
        p.run(0.2);
        assert_eq!(p.said().contains(&"paste 2".to_owned()), pastes, "{case}");
        assert_eq!(p.see(|s| s.toast.is_none()), pastes, "it says so: {case}");
    }
}

#[test]
fn a_paste_that_comes_too_late_is_left_out() {
    let (none, most) = (std::time::Duration::ZERO, crate::effects::PASTE_WITHIN);
    for (late, pastes) in [(none, true), (most / 2, true), (most, false), (most * 2, false)] {
        let mut p = Play::new();
        p.rt.update(move |s, _| {
            crate::effects::act(s, 1, 9, 0);
            // The engine was busy that long.
            let (chosen, _) = s.aim.as_mut().unwrap();
            *chosen -= late;
        });
        p.run(0.2);
        assert_eq!(p.said().contains(&"paste 2".to_owned()), pastes, "{late:?}");
        assert_eq!(p.see(|s| s.toast.is_none()), pastes, "it says so: {late:?}");
    }
}

#[test]
fn the_screen_tools_work_where_the_pointer_is_unknown() {
    use bloodshed_platform::Failure;
    let mut p = Play::new();
    crate::scenes::machine::LOST.set(Some(Failure::Unsupported("Not here.".into())));
    p.rt.update(|s, tx| {
        s.open_view("ruler", "", tx);
    });
    p.run(0.1);
    let at = p.see(|s| s.stage.as_ref().map(|st| st.at));
    assert!(matches!(at, Some((2, 1..=2))), "the middle of a picture of 4 by 4: {at:?}");
    let mut p = Play::new();
    crate::scenes::machine::LOST.set(Some(Failure::Failed("The desktop is gone.".into())));
    p.rt.update(|s, tx| {
        s.open_view("ruler", "", tx);
    });
    p.run(0.1);
    assert!(p.see(|s| s.stage.is_none()), "a real failure is still told");
}

#[test]
fn a_copied_picture_is_kept_whole_or_not_at_all() {
    let png = |shade: u8| {
        rune::Pixels::from_rgba(16, 16, (0..=255).flat_map(|i: u8| [i, shade, i ^ shade, 255]).collect())
            .to_png()
            .unwrap()
    };
    let keep = |png: &[u8]| {
        let mut p = Play::new();
        let content = rune::ClipboardContent::new("").with_image(rune::ClipboardImage::from_png(png.to_vec()).unwrap());
        p.rt.update(move |s, _| crate::clip::keep(s, &content));
        p.run(0.1);
        (p.said().iter().any(|l| l.starts_with("clip")), p.see(|s| s.toast.is_some()))
    };
    let folder = std::env::temp_dir().join(format!("bloodshed-demo-{}/data/clips", std::process::id()));
    let place = |png: &[u8], end: &str| {
        folder.join(format!("{}.{end}", crate::clip::hash(rune::ClipboardImage::from_png(png.to_vec()).unwrap().png())))
    };
    std::fs::create_dir_all(&folder).unwrap();
    // An earlier start left it cut short.
    let one = png(1);
    std::fs::write(place(&one, "png"), &one[..40]).unwrap();
    assert_eq!(keep(&one), (true, false));
    assert_eq!(std::fs::read(place(&one, "png")).unwrap(), one);
    // The disk is full.
    #[cfg(target_os = "linux")]
    {
        let two = png(2);
        std::os::unix::fs::symlink("/dev/full", place(&two, "part")).unwrap();
        assert_eq!(keep(&two), (false, true), "it says so");
        assert!(!place(&two, "png").exists());
        assert_eq!(keep(&two), (true, false), "and once there is room again, it is kept");
        assert_eq!(std::fs::read(place(&two, "png")).unwrap(), two);
    }
}

/// Answers what the window asked of the clipboard, and says how often it asked.
fn clipboard_holds(p: &mut Play, content: &rune::ClipboardContent) -> usize {
    let asked = p.rt.take_clipboard_read_requests();
    for ask in &asked {
        p.rt.complete_clipboard_read(ask.id, content.clone());
    }
    p.run(0.2);
    asked.len()
}

#[test]
fn a_snippet_gets_what_is_on_the_clipboard_now() {
    let mut p = Play::new();
    p.rt.update(|s, _| crate::effects::act(s, 1, 9, 0));
    p.run(0.2);
    assert_eq!(p.rt.take_clipboard_read_requests().len(), 0, "nothing is read for a snippet that does not ask");
    for (content, text) in [
        (rune::ClipboardContent::new("live"), "live"),
        (rune::ClipboardContent::new("").with_files([std::path::PathBuf::from("/a/b.txt")]), "/a/b.txt"),
    ] {
        let mut p = Play::new();
        p.rt.update(|s, _| crate::effects::act(s, 1, 8, 0));
        p.run(0.1);
        assert!(!p.said().contains(&"paste 0".to_owned()), "it waits for the text");
        assert_eq!(clipboard_holds(&mut p, &content), 1);
        assert_eq!(p.said(), [format!("act 1 8 \u{1f}clipboard\u{1f}{text}"), "paste 0".to_owned()]);
        // The copy made for the paste is no copy of the user's: it stays out of the history.
        for (copy, kept) in [(format!("<{text}>"), false), (format!("<{text}>\r"), false), ("another".to_owned(), true)]
        {
            p.rt.update(move |s, _| crate::clip::keep(s, &rune::ClipboardContent::new(copy)));
            p.run(0.1);
            assert_eq!(p.said().iter().any(|l| l.starts_with("clip ")), kept);
        }
    }
}

#[test]
fn a_snippet_says_so_when_the_clipboard_has_no_text() {
    let mut p = Play::new();
    p.rt.update(|s, _| crate::effects::act(s, 1, 8, 0));
    p.run(0.1);
    p.said();
    assert_eq!(clipboard_holds(&mut p, &rune::ClipboardContent::default()), 1);
    assert_eq!(p.said(), [""; 0], "nothing is pasted");
    assert!(p.see(|s| s.visible && s.toast.as_ref().is_some_and(|t| t.title.contains("clipboard"))));
}
