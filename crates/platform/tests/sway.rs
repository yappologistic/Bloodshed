//! Drives sway on a virtual output: its own socket, and the protocols other compositors share.
#![cfg(target_os = "linux")]

mod common;
use bloodshed_engine::Rect;
use bloodshed_platform::{Failure, Platform, current, flag};
use common::*;
use std::process::{Command, Stdio};

#[test]
fn sway_windows_screen_and_keys() {
    if missing(&["sway", "foot", "grim"]) {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    environment(
        home.path(),
        &[("WLR_BACKENDS", "headless"), ("WLR_RENDERER", "pixman"), ("WLR_LIBINPUT_NO_DEVICES", "1")],
    );
    let config = home.path().join("config");
    std::fs::write(&config, "output HEADLESS-1 resolution 1280x720 position 0 0 scale 2 bg #123456 solid_color\noutput HEADLESS-2 resolution 800x600 position 640 0 bg #ff0000 solid_color\n\
        bar {\n position top\n status_command true\n height 24\n}\ndefault_border normal 2\nxwayland disable\n").unwrap();
    let mut sway = Command::new("sway");
    sway.args(["--unsupported-gpu", "-c", config.to_str().unwrap()])
        .env("WLR_HEADLESS_OUTPUTS", "2")
        .stdin(Stdio::null());
    if std::env::var_os("SWAY_LOG").is_none() {
        sway.stderr(Stdio::null());
    }
    let _sway = Running(sway.spawn().unwrap());
    let entry = |test: fn(&str) -> bool| {
        std::fs::read_dir(home.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            .find(|n| test(n))
    };
    let socket = wait("sway's socket", || entry(|n| n.starts_with("sway-ipc")));
    let display = wait("the display", || entry(|n| n.starts_with("wayland-") && !n.ends_with(".lock")));
    let socket = home.path().join(socket);
    // SAFETY: this file holds one test, and nothing it started runs on a thread of ours.
    unsafe {
        std::env::set_var("WAYLAND_DISPLAY", &display);
        std::env::set_var("SWAYSOCK", &socket);
    }
    let os = current();
    let displays = wait("two outputs", || os.displays().ok().filter(|d| d.len() == 2));
    let of = |id: &str| displays.iter().find(|d| d.id == id).unwrap();
    assert_eq!(
        (of("HEADLESS-1").frame, of("HEADLESS-1").scale, of("HEADLESS-1").primary),
        (Rect { x: 0, y: 0, w: 640, h: 360 }, 2.0, true)
    );
    assert_eq!(of("HEADLESS-2").frame, Rect { x: 640, y: 0, w: 800, h: 600 });
    let work = wait("the bar", || {
        Some(os.displays().unwrap().into_iter().find(|d| d.id == "HEADLESS-1")?.work_area).filter(|w| w.y > 0)
    });
    assert_eq!((work.y + work.h, work.w), (360, 640));

    let log = home.path().join("typed");
    let foot = |title: &str, command: &str| {
        run(
            "foot",
            &[
                "-T",
                title,
                "-o",
                "key-bindings.clipboard-paste=none",
                "-o",
                "text-bindings.pasted=Control+Shift+v",
                "sh",
                "-c",
                command,
            ],
        )
    };
    let _one = foot("One", &format!("stty raw -echo; head -c 12 > {}; sleep 60", log.display()));
    let find = |title: &str| os.windows().unwrap().into_iter().find(|w| w.title == title);
    let one = wait("the first window", || find("One"));
    let _two = foot("Two", "sleep 60");
    let two = wait("the second window", || find("Two"));
    assert_eq!((two.keywords.as_str(), two.flags & flag::ACTIVE), ("foot", flag::ACTIVE));

    os.focus_window(&one.key).unwrap();
    wait("focus", || os.active_window().unwrap().filter(|w| w.key == one.key));
    assert_eq!(os.windows().unwrap()[0].key, one.key, "the window just used comes first");

    let to = Rect { x: 700, y: 40, w: 400, h: 300 };
    os.move_window(&one.key, to).unwrap();
    wait("the move", || (os.window_frame(&one.key) == Ok(to)).then_some(()));
    assert!(matches!(os.set_always_on_top(&one.key, true), Err(Failure::Unsupported(_))));
    assert!(matches!(os.pointer(), Err(Failure::Unsupported(_))));

    os.paste(2).unwrap();
    wait("the paste", || std::fs::read_to_string(&log).ok().filter(|t| t == "pasted\x1b[D\x1b[D"));

    // The far corner of the second output shows its background.
    let red = os.capture(Some(Rect { x: 1400, y: 560, w: 10, h: 10 })).unwrap();
    assert_eq!((red.width, red.height, &red.rgba[..4]), (10, 10, &[255, 0, 0, 255][..]));
    // Both outputs together, at the density of the sharper one.
    let whole = os.capture(None).unwrap();
    assert_eq!((whole.width, whole.height), (2880, 1200));
    assert_eq!(whole.rgba[((1100 * 2880 + 2800) * 4) as usize..][..4], [255, 0, 0, 255]);

    turned(&*os);

    generic(&display);
    assert!(os.focus_window("sway:999999").is_err());
}

/// A display that stands on its side or hangs upside down, with a window on it.
fn turned(os: &dyn Platform) {
    for turn in ["90", "180", "270", "flipped", "flipped-90", "flipped-180", "flipped-270", "normal"] {
        let set = Command::new("swaymsg").args(["output", "HEADLESS-2", "transform", turn]).output().unwrap();
        assert!(set.status.success(), "{set:?}");
        let sideways = turn.ends_with("90") || turn.ends_with("270");
        let frame = wait("the turn", || {
            let frame = os.displays().ok()?.into_iter().find(|d| d.id == "HEADLESS-2")?.frame;
            ((frame.h > frame.w) == sideways).then_some(frame)
        });
        // The window may be drawn once more at its new size, so both look until they agree.
        let mut last = None;
        let began = std::time::Instant::now();
        let same = std::iter::repeat_with(|| {
            let ours = os.capture(Some(frame)).unwrap();
            let grim = Command::new("grim").args(["-o", "HEADLESS-2", "-t", "ppm", "-"]).output().unwrap().stdout;
            let ppm = format!("P6\n{} {}\n255\n", ours.width, ours.height).into_bytes();
            let ppm: Vec<u8> =
                ppm.into_iter().chain(ours.rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]])).collect();
            last = Some((ours.width, ours.height));
            ppm == grim
        })
        .take_while(|_| began.elapsed() < std::time::Duration::from_secs(4))
        .any(|same| same);
        assert!(same, "turned by {turn}, the picture of {last:?} is not what the display shows");
    }
}

/// The same compositor seen as one we know nothing about.
fn generic(display: &str) {
    // SAFETY: as above.
    unsafe {
        std::env::remove_var("SWAYSOCK");
        std::env::set_var("WAYLAND_DISPLAY", display);
    }
    let os = current();
    let all = os.windows().unwrap();
    assert_eq!(all.len(), 2, "{all:?}");
    for title in ["Two", "One"] {
        let window = all.iter().find(|w| w.title == title).unwrap();
        os.focus_window(&window.key).unwrap();
        wait("focus", || os.active_window().unwrap().filter(|w| w.title == title));
    }
    assert!(matches!(os.move_window(&all[0].key, Rect { x: 0, y: 0, w: 1, h: 1 }), Err(Failure::Unsupported(_))));
    let displays = os.displays().unwrap();
    let first = displays.iter().find(|d| d.id == "HEADLESS-1").unwrap();
    assert_eq!((first.frame, first.scale, first.primary), (Rect { x: 0, y: 0, w: 640, h: 360 }, 2.0, true));
}
