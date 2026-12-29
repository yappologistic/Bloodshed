//! Every piece, in every state worth looking at. `gallery --list-scenes`, then
//! `gallery --scene pool --snap pool.png --scale 2`.

use bloodshed_forge::omens::Now;
use bloodshed_forge::{
    Crest, Door, Fill, Frame, Heart, Knell, Look, Omens, Pool, Quality, Skin, Vein, glyph, ink,
    motion::{Knock, Move},
    overlay, script, skin,
    skin::{Button, Channel, Check, Slider, Switch},
    wear,
};
use rune::{AppSpec, Color, Cx, El, Tx, col, el, row, text};

struct S {
    scene: &'static str,
    look: Look,
    pool: Pool,
    fills: [Fill; 5],
    veins: [Vein; 3],
    sel: usize,
    frame: Frame,
    heart: Heart,
    switches: [Switch; 2],
    checks: [Check; 2],
    slider: Slider,
    knock: Knock,
    omens: Omens,
    door: Door,
    page: usize,
    crest: Crest,
    channels: [Channel; 2],
}

fn init() -> S {
    S {
        scene: "pool",
        look: Look::default(),
        pool: Pool::new(),
        fills: Default::default(),
        veins: Default::default(),
        sel: 1,
        frame: Frame::new(),
        heart: Heart::new(),
        switches: [Switch::new(false), Switch::new(true)],
        checks: [Check::new(false), Check::new(true)],
        slider: Slider::new(0.6),
        knock: Knock::new(),
        omens: Omens::new(),
        door: Door::new(),
        page: 0,
        crest: Crest::new(),
        channels: [Channel::new(0.34), Channel::new(1.0)],
    }
}

/// A plain desktop, so the transparent parts can be seen to be transparent.
const DESK: Color = Color { r: 0.030, g: 0.028, b: 0.038, a: 1.0 };

const ROWS: [(&str, &str, f32); 8] = [
    ("Firefox", "Application", 42.0),
    ("Terminal", "Application", 42.0),
    ("quarterly-report.pdf", "~/Documents/2026", 42.0),
    ("Move to Left Half", "Window", 42.0),
    ("A clip with two lines of text\nand its second line", "Clipboard, 2 minutes ago", 60.0),
    ("Empty Trash", "System, hold to confirm", 42.0),
    ("Settings", "Bloodshed", 42.0),
    ("Lock Screen", "System", 42.0),
];

fn top(i: usize) -> f32 {
    ROWS[..i].iter().map(|r| r.2).sum()
}

fn list(s: &S, w: f32) -> El {
    let mut c = el().size(w, top(8)).child(s.pool.el(s.look, w, top(8)).absolute(0.0, 0.0));
    // The blood alone, to measure what text has to be read against.
    let rows = if s.scene == "pool-bare" { &[][..] } else { &ROWS[..] };
    for (i, r) in rows.iter().enumerate() {
        let note = if i == s.sel { ink().ash_on_blood } else { ink().ash };
        c = c.child(
            row()
                .absolute(0.0, top(i))
                .size(w, r.2)
                .px(20.0)
                .gap(14.0)
                .items_center()
                .child(el().size(26.0, 26.0).radius(6.0).fill(ink().iron))
                .child(col().grow(1.0).child(text(r.0).font(script::ROW).color(ink().bone)))
                .child(text(r.1).font(script::NOTE).color(note)),
        );
    }
    c
}

const PANEL: (f32, f32) = (780.0, 520.0);

fn window(s: &S, cx: &mut Cx<S>) -> El {
    let body = col()
        .size(PANEL.0, PANEL.1)
        .child(row().h(64.0).px(30.0).items_center().child(text("term").font(script::QUERY).color(ink().bone)))
        .child(s.veins[0].el(s.look, PANEL.0 - 40.0).self_center())
        .child(
            col().w_full().grow(1.0).child(
                el().key(format!("page-{}", if s.scene == "door" || s.scene == "change" { 0 } else { s.page }))
                    .px(16.0)
                    .pt(8.0)
                    .child(if s.page == 0 || matches!(s.scene, "door" | "change") {
                        list(s, PANEL.0 - 32.0)
                    } else {
                        controls(s)
                    })
                    .transition(Move::Push.transition(s.look.reduced)),
            ),
        );
    let k = cx.env().scale;
    let whole = s.omens.around(s.look, PANEL, k, s.frame.wrap(s.look, PANEL, k, &s.heart, body));
    s.door.hang(Frame::window(PANEL), whole)
}

fn controls(s: &S) -> El {
    let label = |t: &str| text(t).font(script::BODY).color(ink().bone);
    let line = || row().gap(14.0).items_center();
    let l = s.look;
    let menu = col()
        .w(250.0)
        .child(skin::head("Actions"))
        .child(row().h(32.0).px(14.0).items_center().child(label("Open").grow(1.0)).child(skin::key("Enter")))
        .child(row().h(32.0).px(14.0).items_center().child(label("Copy path").grow(1.0)).child(skin::key("C")))
        .child(skin::divider())
        .child(row().h(32.0).px(14.0).items_center().child(label("Move to trash").grow(1.0)).child(skin::key("Del")));
    col()
        .gap(22.0)
        .child(
            line()
                .child(skin::button(l, Button::Primary, label("Save changes")))
                .child(skin::button(l, Button::Plain, label("Cancel")))
                .child(skin::button(l, Button::Danger, label("Delete everything"))),
        )
        .child(
            line()
                .child(skin::field(text("~/Documents").font(script::BODY).color(ink().bone)).w(240.0))
                .child(s.switches[0].el(l))
                .child(s.switches[1].el(l))
                .child(
                    skin::tabs()
                        .child(skin::tab(false, label("General")))
                        .child(skin::tab(true, label("Keys")))
                        .child(skin::tab(false, label("Looks"))),
                ),
        )
        .child(
            line()
                .child(s.checks[0].el())
                .child(label("Paste as plain text"))
                .child(s.checks[1].el())
                .child(label("Close after running"))
                .child(s.slider.el(0.6, 220.0)),
        )
        .child(
            line().child(s.channels[0].el(l, 300.0)).child(s.channels[1].el(l, 120.0)).child(s.fills[1].chain(200.0)),
        )
        .child(
            line().items_start().child(skin::card(menu)).child(
                col()
                    .gap(14.0)
                    .child(skin::toast(false, label("Copied to the clipboard")))
                    .child(skin::toast(true, label("Could not reach the host"))),
            ),
        )
}

/// The screen tools over something like a desktop, light and dark.
fn tools(cx: &mut Cx<S>) -> El {
    let k = cx.env().scale;
    let pale = Color { r: 0.55, g: 0.52, b: 0.47, a: 1.0 };
    let lens = overlay::loupe(k, 132.0);
    el().w_full()
        .h_full()
        .fill(DESK)
        .child(el().absolute(380.0, 0.0).size(380.0, 480.0).fill(pale))
        .child(el().absolute(40.0, 40.0).size(132.0, 132.0).radius(66.0).fill(ink().garnet))
        .child(lens.absolute(20.0, 20.0))
        .child(overlay::wreath(k, 150.0).absolute(200.0, 10.0))
        .child(overlay::wreath(k, 60.0).absolute(245.0, 55.0))
        .child(overlay::capture(k, 220.0, 130.0).absolute(270.0, 220.0))
        .child(overlay::ruler(160.0, 90.0, 5.0).absolute(560.0, 60.0))
        .child(overlay::snap(k, 200.0, 180.0).absolute(530.0, 250.0))
        .child(overlay::snap(k, 180.0, 180.0).absolute(40.0, 260.0))
}

fn view(s: &S, cx: &mut Cx<S>) -> El {
    // Nothing but the desktop: what a frame of any kind costs, to measure the others against.
    if s.scene == "bare" {
        return el().w_full().h_full().fill(DESK);
    }
    if s.scene.starts_with("crest") {
        let mark = s.crest.el(s.look, 150.0, cx.env().scale);
        return col().w_full().h_full().fill(ink().void).items_center().justify_center().child(mark);
    }
    if s.scene == "tools" {
        return tools(cx);
    }
    if matches!(s.scene, "window" | "moon" | "friday" | "nosferatu" | "dried" | "door" | "push" | "change") {
        return el().w_full().h_full().fill(DESK).center().child(window(s, cx));
    }
    let page = col().w_full().h_full().fill(ink().void).padding(30.0).gap(20.0);
    match s.scene {
        "glyphs" => {
            let mut p = page.gap(14.0);
            for some in glyph::ALL.chunks(9) {
                let mut r = row().gap(12.0);
                for g in some {
                    let g: &'static rune::Icon = g;
                    r = r.child(
                        col()
                            .w(66.0)
                            .gap(6.0)
                            .items_center()
                            .child(rune::icon(g, 20.0).color(ink().bone))
                            .child(rune::icon(g, 40.0).color(ink().silver))
                            .child(text(g.name).font(script::SMALL).color(ink().ash)),
                    );
                }
                p = p.child(r);
            }
            p
        }
        "skin" => page.child(controls(s)),
        "error" => {
            let said = text("Could not reach the host").font(script::BODY).color(ink().bone);
            page.child(row().child(skin::toast(true, said).live_offset(s.knock.offset())))
        }
        "pool" | "pool-bare" => page.child(list(s, 700.0)),
        "fill" => {
            let mut p = page;
            for f in &s.fills {
                p = p.child(
                    el().size(700.0, 48.0).child(f.el(s.look, 700.0, 48.0, 11.0).absolute(0.0, 0.0)).child(
                        row()
                            .absolute(0.0, 0.0)
                            .size(700.0, 48.0)
                            .px(20.0)
                            .items_center()
                            .child(text("Hold to empty the trash").font(script::ROW).color(ink().bone)),
                    ),
                );
            }
            p
        }
        "vein" => {
            let mut p = page;
            for v in &s.veins {
                p = p.child(text("calculator").font(script::QUERY).color(ink().bone)).child(v.el(s.look, 700.0));
            }
            p
        }
        _ => page
            .child(text("Bloodshed").font(script::WORDMARK).color(ink().bone))
            .child(text("Clipboard history").font(script::TITLE).color(ink().bone))
            .child(text("Applications").font(script::HEAD).color(ink().ash))
            .child(text("Firefox Web Browser").font(script::ROW).color(ink().bone))
            .child(text("~/Documents/quarterly-report_v2.pdf").font(script::NOTE).color(ink().ash))
            .child(text("1,024.50 € = 1,187.33 $").font(script::ANSWER).color(ink().bone))
            .child(text("e3b0c44298fc1c149afbf4c8996fb924").font(script::MONO).color(ink().bone))
            .child(
                text("The quick brown fox jumps over the lazy dog, 0123456789. Il1 O0.")
                    .font(script::BODY)
                    .color(ink().bone),
            ),
    }
}

/// Selection path for the moving scene: (seconds, row).
const PATH: [(f64, usize); 11] = [
    (0.0, 1),
    (0.60, 2),
    (0.95, 4),
    (1.30, 3),
    (1.33, 2),
    (1.36, 1),
    (1.39, 0),
    (2.00, 5),
    (2.60, 7),
    (3.20, 0),
    (3.80, 1),
];

fn poll(s: &mut S, t: f64, tx: &mut Tx) -> bool {
    let i = PATH.iter().rposition(|p| p.0 <= t).unwrap_or(0);
    if t == 0.0 {
        s.pool.place(top(PATH[0].1), ROWS[PATH[0].1].2);
        for (f, l) in s.fills.iter().zip([0.08, 0.35, 0.6, 0.85, 1.0]) {
            f.at(l);
        }
        s.veins[0].progress(0.35);
        s.veins[1].progress(1.0);
    }
    if !matches!(s.scene, "door" | "push") {
        s.heart.work();
    }
    if t == 0.0 {
        let day = Now { unix: 1_767_600_000, hour: 12, minute: 0, day: 5, weekday: 1 };
        match s.scene {
            "error" => s.knock.strike(s.look.reduced),
            "moon" => drop(s.omens.opened(&Now { unix: 1_798_075_680, ..day }, &s.heart)),
            "friday" => drop(s.omens.opened(&Now { day: 13, weekday: 5, ..day }, &s.heart)),
            "dried" => s.omens.untouched(true, &s.pool),
            _ => {}
        }
    }
    if s.scene == "dried" {
        return false;
    }
    // Opens at 0.2, leaves at 0.6.
    if s.scene == "door" {
        for (at, open) in [(0.2, true), (0.6, false)] {
            if t < at {
                tx.wake_at(at);
            } else if s.page < 1 + usize::from(!open) {
                s.page += 1;
                if open { s.door.open(s.look, tx) } else { s.door.close(s.look, tx) }
            }
        }
        s.door.tick(t, &s.frame, &s.heart, Some(&s.pool), tx);
        return false;
    }
    if s.scene == "crest" {
        if t == 0.0 {
            s.crest.arrive(s.look, tx);
        }
        s.crest.tick(t, tx);
        return false;
    }
    // Asks at 0.2 for the skin in `TO`.
    if s.scene == "change" {
        if t < 0.2 {
            tx.wake_at(0.2);
        } else if std::mem::replace(&mut s.page, 1) == 0 {
            let to = std::env::var("TO").ok().and_then(|key| Skin::named(&key)).unwrap_or(Skin::Reliquary);
            s.door.change(to, s.look, &s.frame, tx);
            return true;
        }
        return s.door.tick(t, &s.frame, &s.heart, Some(&s.pool), tx) == Knell::Changed;
    }
    if s.scene == "push" {
        tx.wake_at(0.2);
        let flips = t >= 0.2 && std::mem::replace(&mut s.page, 1) == 0;
        if flips {
            // No key caused this, so the motion has to be asked for.
            tx.animated();
        }
        return flips;
    }
    if matches!(s.scene, "friday" | "nosferatu") {
        tx.wake_at(0.1);
        if t >= 0.1 {
            s.omens.typed(if s.scene == "friday" { "a" } else { "nosferatu" }, &s.heart);
            return false;
        }
    }
    s.heart.tick(t, tx);
    if let Some(next) = PATH.get(i + 1) {
        tx.wake_at(next.0);
    }
    let sel = PATH[i].1;
    s.pool.select(s.look, top(sel), ROWS[sel].2);
    std::mem::replace(&mut s.sel, sel) != sel || t == 0.0
}

macro_rules! scenes {
    ($($n:literal),+) => {
        &[
            $(($n, |s| s.scene = $n)),+,
            ("pool-low", |s| { s.scene = "pool"; s.look.quality = Quality::Low }),
            ("window-low", |s| { s.scene = "window"; s.look.quality = Quality::Low }),
            ("crest-low", |s| { s.scene = "crest"; s.look.quality = Quality::Low }),
            ("pool-reduced", |s| { s.scene = "pool"; s.look.reduced = true }),
        ]
    };
}

fn main() {
    // `SKIN=reliquary gallery --scene window ...`
    if let Some(skin) = std::env::var("SKIN").ok().and_then(|key| Skin::named(&key)) {
        wear(skin);
    }
    if let Some(dir) = std::env::var_os("CACHE") {
        bloodshed_forge::keep_in(dir);
    }
    rune::run(AppSpec::<S> {
        scenes: scenes![
            "window",
            "glyphs",
            "skin",
            "tools",
            "error",
            "moon",
            "friday",
            "nosferatu",
            "dried",
            "door",
            "push",
            "change",
            "crest",
            "crest-still",
            "pool",
            "pool-bare",
            "fill",
            "vein",
            "type",
            "bare"
        ],
        fonts: script::FONTS,
        families: script::FAMILIES,
        poll: Some(poll),
        ..AppSpec::new("Forge", (760.0, 480.0), init, view)
    });
}
