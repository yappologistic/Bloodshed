//! The panel keeps the keyboard while the window around it changes its skin.

use bloodshed_forge::omens::Now;
use bloodshed_forge::{Door, Frame, Heart, Knell, Look, Omens, Skin, worn};
use rune::{App, AppSpec, Env, Key, KeyEvent, el};
use std::time::{Duration, Instant};

const PANEL: (f32, f32) = (200.0, 140.0);

struct Window {
    door: Door,
    frame: Frame,
    heart: Heart,
    omens: Omens,
    typed: u32,
}

#[test]
fn every_key_arrives_while_things_around_the_panel_change() {
    let spec = AppSpec::new(
        "Focus",
        Frame::window(PANEL),
        || Window { door: Door::new(), frame: Frame::new(), heart: Heart::new(), omens: Omens::new(), typed: 0 },
        |w: &Window, _| {
            let picker = el().key("picker").size(80.0, 20.0).focusable(true).on_key(|w: &mut Window, _, _| {
                w.typed += 1;
                true
            });
            let framed = w.frame.wrap(Look::default(), PANEL, 1.0, &w.heart, picker);
            w.omens.around(Look::default(), PANEL, 1.0, framed)
        },
    );
    let mut rt = App::new(spec).headless_runtime(Frame::window(PANEL), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|_, tx| tx.focus("picker", true));
    rt.frame(0.0);
    rt.key(KeyEvent::from(Key::Down));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.typed, 1, "the panel has the keyboard to begin with");

    let (start, mut pressed) = (Instant::now(), 1);
    for skin in [Skin::Plague, Skin::Garnet] {
        rt.update(move |w, tx| {
            // The moon rises with one and sets with the other.
            let unix = if skin == Skin::Plague { 1_798_075_680 } else { 1_798_507_680 };
            w.omens.opened(&Now { unix, hour: 22, minute: 0, day: 24, weekday: 4 }, &w.heart);
            w.door.change(skin, Look::default(), &w.frame, tx);
        });
        let mut after = 0;
        while after < 5 {
            let t = start.elapsed().as_secs_f64();
            assert!(t < 60.0, "{} never came", skin.key());
            rt.update(move |w, tx| {
                let _: Knell = w.door.tick(t, &w.frame, &w.heart, None, tx);
            });
            rt.frame(1.0 / 60.0);
            rt.key(KeyEvent::from(Key::Down));
            rt.frame(1.0 / 60.0);
            pressed += 1;
            assert_eq!(rt.state.typed, pressed, "a key was lost on the way to {}", skin.key());
            after += u32::from(worn() == skin);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
