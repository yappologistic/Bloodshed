//! Drives real windows on a virtual X server with a real window manager.
#![cfg(target_os = "linux")]

mod common;
use bloodshed_engine::{Record, Rect};
use bloodshed_platform::{current, flag};
use common::*;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::{Event, randr, xproto::*};
use x11rb::wrapper::ConnectionExt as _;

#[test]
fn windows_monitors_pixels_and_keys_on_a_real_server() {
    if missing(&["Xvfb", "openbox", "xterm", "xclock", "wmctrl"]) {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    // A number of our own: any fixed one may belong to another server on this machine.
    let display = format!(":{}", 1000 + std::process::id() % 50_000);
    environment(home.path(), &[("DISPLAY", &display)]);
    let _server = run("Xvfb", &[&display, "-screen", "0", "1280x800x24", "-nolisten", "tcp"]);
    let (conn, screen) = wait("the X server", || x11rb::connect(None).ok());
    let os = current();
    assert!(os.windows().is_err(), "without a window manager there is nothing to ask");
    let _manager = run("openbox", &[]);
    wait("the window manager", || os.windows().ok());

    let log = home.path().join("typed");
    let keys = "*VT100.translations: #override Ctrl Shift <Key>V: string(\"pasted\") string(0x0d)";
    let _terminal =
        run("xterm", &["-T", "Ünïcode ✓ shell", "-xrm", keys, "-e", "sh", "-c", &format!("cat > {}", log.display())]);
    let find = |title: &str| os.windows().unwrap().into_iter().find(|w| w.title == title);
    let terminal = wait("the terminal", || find("Ünïcode ✓ shell"));
    let _clock = run("xclock", &["-title", "Clock", "-geometry", "200x200+50+60"]);
    let clock = wait("the clock", || find("Clock"));
    assert_eq!((clock.keywords.as_str(), terminal.subtitle.as_str()), ("XClock xclock", "XTerm"));

    // Listing puts the front window first, and focus moves it there.
    let front = || os.windows().unwrap()[0].clone();
    let active = || os.active_window().unwrap();
    let _second = run("xterm", &["-T", "Second"]);
    let second = wait("the second terminal", || find("Second"));
    for window in [&terminal, &second, &terminal] {
        os.focus_window(&window.key).unwrap();
        wait("focus", || active().filter(|w| w.key == window.key));
        wait("the front", || (front().key == window.key && front().flags & flag::ACTIVE != 0).then_some(()));
    }
    // A clock takes no typing, so it only comes forward.
    os.focus_window(&clock.key).unwrap();
    wait("the front", || (front().key == clock.key).then_some(()));

    // A move means the visible frame, title bar included, also from a maximised start.
    let to = Rect { x: 100, y: 120, w: 500, h: 400 };
    os.move_window(&clock.key, to).unwrap();
    assert_eq!(os.window_frame(&clock.key), Ok(to));
    for state in ["maximized_vert,maximized_horz", "fullscreen"] {
        run("wmctrl", &["-r", "Clock", "-b", &format!("add,{state}")]).0.wait().unwrap();
        wait(state, || (os.window_frame(&clock.key).unwrap().w >= 1278).then_some(()));
        let half = Rect { x: 0, y: 0, w: 640, h: 800 };
        os.move_window(&clock.key, half).unwrap();
        assert_eq!(os.window_frame(&clock.key), Ok(half), "after {state}");
    }
    // A terminal rounds to whole characters, but its corner is exact.
    os.move_window(&terminal.key, Rect { x: 640, y: 0, w: 640, h: 400 }).unwrap();
    let got = os.window_frame(&terminal.key).unwrap();
    assert_eq!((got.x, got.y), (640, 0));
    assert!((600..=640).contains(&got.w) && (370..=400).contains(&got.h), "{got:?}");

    let on_top = || wait("the clock", || find("Clock")).flags & flag::ON_TOP != 0;
    os.set_always_on_top(&clock.key, true).unwrap();
    wait("on top", || on_top().then_some(()));
    os.set_always_on_top(&clock.key, false).unwrap();
    wait("not on top", || (!on_top()).then_some(()));

    monitors(&conn, screen);
    pixels(&conn, screen);

    // Pasting: a terminal gets Shift as well, other apps do not, and held keys do not interfere.
    os.focus_window(&terminal.key).unwrap();
    wait("focus", || active().filter(|w| w.key == terminal.key));
    os.paste().unwrap();
    wait("the paste", || std::fs::read_to_string(&log).ok().filter(|t| t == "pasted\n"));
    editor(&conn, screen);

    drop(_clock);
    wait("the clock to close", || find("Clock").is_none().then_some(()));
    for result in [os.focus_window(&clock.key), os.move_window(&clock.key, to), os.window_frame(&clock.key).map(drop)] {
        assert_eq!(result.unwrap_err().to_string(), "That window has been closed.");
    }
}

fn monitors(conn: &impl Connection, screen: usize) {
    let os = current();
    let root = conn.setup().roots[screen].root;
    let whole = Rect { x: 0, y: 0, w: 1280, h: 800 };
    let all = os.displays().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].frame, all[0].work_area, all[0].scale, all[0].primary), (whole, whole, 1.0, true));

    // Two monitors, and a panel along the bottom of the left one.
    let name = |n: &str| conn.intern_atom(false, n.as_bytes()).unwrap().reply().unwrap().atom;
    for (id, x, primary) in [("LEFT", 0, false), ("RIGHT", 800, true)] {
        let info = randr::MonitorInfo {
            name: name(id),
            primary,
            automatic: false,
            x,
            y: 0,
            width: if x == 0 { 800 } else { 480 },
            height: 800,
            width_in_millimeters: 200,
            height_in_millimeters: 200,
            outputs: vec![],
        };
        randr::set_monitor(conn, root, info).unwrap().check().unwrap();
    }
    let panel = window(conn, screen, "Panel", (0, 760, 800, 40));
    let list = |property: &str, kind: AtomEnum, values: &[u32]| {
        conn.change_property32(PropMode::REPLACE, panel, name(property), kind, values).unwrap()
    };
    list("_NET_WM_WINDOW_TYPE", AtomEnum::ATOM, &[name("_NET_WM_WINDOW_TYPE_DOCK")]);
    list("_NET_WM_STRUT_PARTIAL", AtomEnum::CARDINAL, &[0, 0, 0, 40, 0, 0, 0, 0, 0, 0, 0, 799]);
    conn.map_window(panel).unwrap();
    conn.flush().unwrap();
    let all = wait("the panel's space", || os.displays().ok().filter(|d| d.iter().any(|d| d.work_area != d.frame)));
    let of = |id: &str| all.iter().find(|d| d.id == id).unwrap();
    assert_eq!((of("LEFT").work_area, of("LEFT").primary), (Rect { x: 0, y: 0, w: 800, h: 760 }, false));
    assert_eq!((of("RIGHT").work_area, of("RIGHT").primary), (Rect { x: 800, y: 0, w: 480, h: 800 }, true));
    assert!(!os.windows().unwrap().iter().any(|w| w.title == "Panel"), "a panel is not a window to switch to");
    conn.destroy_window(panel).unwrap();
    conn.flush().unwrap();

    conn.warp_pointer(x11rb::NONE, root, 0, 0, 0, 0, 321, 234).unwrap();
    conn.flush().unwrap();
    wait("the pointer", || (os.pointer() == Ok((321, 234))).then_some(()));
}

fn window(conn: &impl Connection, screen: usize, title: &str, (x, y, w, h): (i16, i16, u16, u16)) -> Window {
    let id = conn.generate_id().unwrap();
    let screen = &conn.setup().roots[screen];
    let look =
        CreateWindowAux::new().background_pixel(0x0012_3456).event_mask(EventMask::KEY_PRESS | EventMask::KEY_RELEASE);
    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        id,
        screen.root,
        x,
        y,
        w,
        h,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &look,
    )
    .unwrap();
    conn.change_property8(PropMode::REPLACE, id, AtomEnum::WM_NAME, AtomEnum::STRING, title.as_bytes()).unwrap();
    conn.change_property8(
        PropMode::REPLACE,
        id,
        AtomEnum::WM_CLASS,
        AtomEnum::STRING,
        format!("{0}\0{0}\0", title.to_lowercase()).as_bytes(),
    )
    .unwrap();
    id
}

fn pixels(conn: &impl Connection, screen: usize) {
    let os = current();
    let marker = window(conn, screen, "Marker", (300, 500, 60, 50));
    conn.change_window_attributes(marker, &ChangeWindowAttributesAux::new().override_redirect(1)).unwrap();
    conn.map_window(marker).unwrap();
    conn.flush().unwrap();
    let area = Rect { x: 290, y: 510, w: 20, h: 4 };
    let picture = wait("the marker", || {
        os.capture(Some(area)).ok().filter(|p| p.rgba[19 * 4..20 * 4] == [0x12, 0x34, 0x56, 255])
    });
    assert_eq!((picture.width, picture.height, picture.rgba.len()), (20, 4, 320));
    assert_ne!(picture.rgba[..4], [0x12, 0x34, 0x56, 255], "outside the marker");
    assert_eq!(picture.rgba[10 * 4..10 * 4 + 4], [0x12, 0x34, 0x56, 255], "its first column");
    let began = std::time::Instant::now();
    let whole = os.capture(None).unwrap();
    eprintln!("whole screen in {:?}", began.elapsed());
    assert_eq!((whole.width, whole.height), (1280, 800));
    // An area that hangs over the edge is cut, one beyond it is refused.
    assert_eq!(os.capture(Some(Rect { x: 1270, y: 790, w: 50, h: 50 })).unwrap().width, 10);
    assert!(os.capture(Some(Rect { x: 5000, y: 0, w: 5, h: 5 })).is_err());
    conn.destroy_window(marker).unwrap();
    conn.flush().unwrap();
}

/// A window of our own that writes down the keys it gets. It has no process id, like many old apps.
fn editor(conn: &impl Connection, screen: usize) {
    let os = current();
    let editor = window(conn, screen, "Editor", (200, 200, 200, 100));
    conn.map_window(editor).unwrap();
    conn.flush().unwrap();
    let record: Record = wait("the editor", || os.windows().unwrap().into_iter().find(|w| w.title == "Editor"));
    os.focus_window(&record.key).unwrap();
    wait("focus", || os.active_window().unwrap().filter(|w| w.key == record.key));
    std::thread::sleep(Duration::from_millis(100));
    while conn.poll_for_event().unwrap().is_some() {}

    // The user still holds Super from the hotkey that opened the launcher.
    let held = 133;
    x11rb::protocol::xtest::fake_input(conn, KEY_PRESS_EVENT, held, 0, x11rb::NONE, 0, 0, 0).unwrap().check().unwrap();
    os.paste().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let mut seen = Vec::new();
    while let Some(event) = conn.poll_for_event().unwrap() {
        match event {
            Event::KeyPress(e) => seen.push((true, e.detail, u16::from(e.state))),
            Event::KeyRelease(e) => seen.push((false, e.detail, u16::from(e.state))),
            _ => {}
        }
    }
    let v = seen.iter().find(|(down, code, _)| *down && *code == 55).unwrap_or_else(|| panic!("no V in {seen:?}"));
    assert_eq!(v.2, 4, "Control alone is held while V is pressed: {seen:?}");
    let last: Vec<_> = seen.iter().rev().take(2).map(|e| (e.0, e.1)).collect();
    assert_eq!(last, [(false, 37), (false, 55)], "everything is let go: {seen:?}");
    conn.destroy_window(editor).unwrap();
    conn.flush().unwrap();
}
