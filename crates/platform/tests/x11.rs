//! Drives real windows on a virtual X server with a real window manager.
#![cfg(target_os = "linux")]

mod common;
use bloodshed_engine::{Record, Rect};
use bloodshed_platform::{current, flag};
use common::*;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::{Event, randr, xproto::*};
use x11rb::wrapper::ConnectionExt as _;

#[test]
fn windows_monitors_pixels_and_keys_on_a_real_server() {
    if std::env::var_os("BLOODSHED_WELCOME").is_some() {
        return bloodshed_platform::welcome(50.0);
    }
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
    // A clock takes no typing, so it only comes forward, to right behind the active window.
    os.focus_window(&clock.key).unwrap();
    wait("the front", || {
        let all = os.windows().unwrap();
        (all[0].key == terminal.key && all[1].key == clock.key).then_some(())
    });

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
    os.paste(0).unwrap();
    wait("the paste", || std::fs::read_to_string(&log).ok().filter(|t| t == "pasted\n"));
    cursor(&conn, home.path());
    editor(&conn, screen);
    keyboard(&conn, screen);
    undrawn(&conn, screen);
    overlay(&conn, screen);
    hotkeys(&conn, screen);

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

/// Our own window gets its place and the keyboard whenever it comes, with all that was typed before.
/// Whatever goes wrong with it, the keyboard is soon free again and nothing typed is lost.
fn keyboard(conn: &impl Connection, screen: usize) {
    let root = conn.setup().roots[screen].root;
    let name = |n: &str| conn.intern_atom(false, n.as_bytes()).unwrap().reply().unwrap().atom;
    let has = |window: Window| conn.get_input_focus().unwrap().reply().unwrap().focus == window;
    let key = |kind: u8, code: u8| {
        x11rb::protocol::xtest::fake_input(conn, kind, code, 0, x11rb::NONE, 0, 0, 0).unwrap();
        conn.sync().unwrap();
    };
    let press = |codes: &[u8]| {
        for code in codes {
            key(KEY_PRESS_EVENT, *code);
            key(KEY_RELEASE_EVENT, *code);
        }
    };
    let arrive = |codes: &[u8], at: Window, what: &str| {
        let (began, mut got) = (Instant::now(), vec![]);
        while got.len() < codes.len() && began.elapsed() < Duration::from_secs(2) {
            while let Some(event) = conn.poll_for_event().unwrap() {
                if let Event::KeyPress(key) = event {
                    got.push((key.event, key.detail));
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(got, codes.iter().map(|code| (at, *code)).collect::<Vec<_>>(), "{what}");
        began.elapsed()
    };
    let open = || {
        let ours = window(conn, screen, "Ours", (300, 300, 101, 100));
        let pid = [std::process::id()];
        conn.change_property32(PropMode::REPLACE, ours, name("_NET_WM_PID"), AtomEnum::CARDINAL, &pid).unwrap();
        // Time 0 asks the window manager not to focus it by itself.
        conn.change_property32(PropMode::REPLACE, ours, name("_NET_WM_USER_TIME"), AtomEnum::CARDINAL, &[0]).unwrap();
        conn.map_window(ours).unwrap();
        conn.sync().unwrap();
        ours
    };
    let close = |window: Window| {
        conn.destroy_window(window).unwrap();
        conn.sync().unwrap();
    };
    let other = window(conn, screen, "Other", (10, 10, 100, 100));
    conn.map_window(other).unwrap();
    conn.flush().unwrap();
    let record = wait("the other", || current().windows().unwrap().into_iter().find(|w| w.title == "Other"));
    let turn = || {
        current().focus_window(&record.key).unwrap();
        wait("the other's turn", || has(other).then_some(()));
        while conn.poll_for_event().unwrap().is_some() {}
    };
    let area = current().displays().unwrap().into_iter().find(|d| d.id == "LEFT").unwrap().work_area;
    conn.warp_pointer(x11rb::NONE, root, 0, 0, 0, 0, 20, 30).unwrap();
    let welcome = || {
        let thread = std::thread::spawn(|| bloodshed_platform::welcome(50.0));
        // It holds the keyboard by then.
        std::thread::sleep(Duration::from_millis(30));
        thread
    };
    let (early, late) = ([24, 25, 26], [27, 28]);

    for delay in [0, 5, 40, 150] {
        turn();
        let welcome = welcome();
        press(&early);
        std::thread::sleep(Duration::from_millis(delay));
        let ours = open();
        press(&late);
        welcome.join().unwrap();
        assert!(has(ours), "after {delay} ms");
        arrive(&[24, 25, 26, 27, 28], ours, &format!("a window after {delay} ms"));
        let at = current().window_frame(&format!("x11:{ours:x}")).unwrap();
        assert!(((at.x - area.x) * 2 + at.w - area.w).abs() <= 1 && at.y == area.y + 50, "{at:?} in {area:?}");
        close(ours);
    }

    // The window never comes.
    turn();
    let thread = welcome();
    press(&early);
    let took = arrive(&early, other, "no window");
    assert!(took < Duration::from_millis(700), "the keyboard stood still for {took:?}");
    thread.join().unwrap();

    // Open already, it gets the keyboard back where it stands.
    let ours = open();
    let name = format!("x11:{ours:x}");
    current().move_window(&name, Rect { x: 40, y: 60, w: 200, h: 150 }).unwrap();
    let place = current().window_frame(&name).unwrap();
    turn();
    bloodshed_platform::claim_keyboard();
    assert!(has(ours), "the keyboard comes back");
    assert_eq!(current().window_frame(&name).unwrap(), place);
    close(ours);

    // It is hidden again at once.
    turn();
    let thread = welcome();
    press(&early);
    let ours = open();
    std::thread::sleep(Duration::from_millis(2));
    close(ours);
    thread.join().unwrap();
    wait("the other again", || has(other).then_some(()));
    press(&late);
    wait("the last key", || {
        let mut last = None;
        while let Some(event) = conn.poll_for_event().unwrap() {
            if let Event::KeyPress(key) = event {
                last = Some((key.event, key.detail));
            }
        }
        (last == Some((other, 28))).then_some(())
    });

    // We are killed while it stands still.
    turn();
    let me = std::env::current_exe().unwrap();
    let mut victim = Running(std::process::Command::new(me).env("BLOODSHED_WELCOME", "1").spawn().unwrap());
    std::thread::sleep(Duration::from_millis(150));
    press(&early);
    victim.0.kill().unwrap();
    let took = arrive(&early, other, "killed");
    assert!(took < Duration::from_millis(200), "the keyboard stood still for {took:?}");

    // The hotkey stays down. Whoever heard it holds the keyboard until it comes up.
    turn();
    let (mode, hotkey) = (GrabMode::ASYNC, 65);
    conn.grab_key(false, root, ModMask::from(0u16), hotkey, mode, mode).unwrap().check().unwrap();
    key(KEY_PRESS_EVENT, hotkey);
    let thread = welcome();
    let ours = open();
    std::thread::sleep(Duration::from_millis(200));
    key(KEY_RELEASE_EVENT, hotkey);
    conn.ungrab_key(hotkey, root, ModMask::from(0u16)).unwrap().check().unwrap();
    thread.join().unwrap();
    assert!(has(ours), "a hotkey held down");
    while conn.poll_for_event().unwrap().is_some() {}
    press(&late);
    arrive(&late, ours, "after a hotkey held down");
    assert_eq!(conn.query_keymap().unwrap().reply().unwrap().keys, [0; 32], "no key is stuck");
    close(ours);
    close(other);
}

/// The next window of ours goes where it should, wherever the window manager put it, and one that is
/// there already is left alone.
fn overlay(conn: &impl Connection, screen: usize) {
    let atom = |name: &str| conn.intern_atom(false, name.as_bytes()).unwrap().reply().unwrap().atom;
    let ours = window(conn, screen, "Overlay", (730, 410, 300, 200));
    conn.change_property32(PropMode::REPLACE, ours, atom("_NET_WM_PID"), AtomEnum::CARDINAL, &[std::process::id()])
        .unwrap();
    // Without a border, as the real one.
    let motif = atom("_MOTIF_WM_HINTS");
    conn.change_property32(PropMode::REPLACE, ours, motif, motif, &[2, 0, 0, 0, 0]).unwrap();
    conn.map_window(ours).unwrap();
    conn.sync().unwrap();
    let key = format!("x11:{ours:x}");
    let place = || current().window_frame(&key).ok();
    let first = wait("the window", || place().filter(|now| (now.w, now.h) == (300, 200)));
    let to = Rect { x: 730, y: 410, w: 300, h: 200 };
    assert_ne!(first, to, "the window manager chose another place");
    bloodshed_platform::place_next(to);
    wait("the window at its place", || place().filter(|now| *now == to));
    bloodshed_platform::place_next(to);
    assert_eq!(place(), Some(to));
    conn.destroy_window(ours).unwrap();
    conn.sync().unwrap();
}

/// A window of ours that has drawn nothing yet shows what was there before it.
fn undrawn(conn: &impl Connection, screen: usize) {
    let area = Rect { x: 610, y: 410, w: 4, h: 4 };
    let seen = || current().capture(Some(area)).unwrap().rgba;
    let pid = conn.intern_atom(false, b"_NET_WM_PID").unwrap().reply().unwrap().atom;
    let before = seen();
    for ours in [true, false] {
        let fresh = window(conn, screen, "Fresh", (600, 400, 60, 50));
        let owner = std::process::id() + u32::from(!ours);
        conn.change_property32(PropMode::REPLACE, fresh, pid, AtomEnum::CARDINAL, &[owner]).unwrap();
        conn.change_window_attributes(fresh, &ChangeWindowAttributesAux::new().override_redirect(1)).unwrap();
        conn.sync().unwrap();
        assert_eq!(bloodshed_platform::show_nothing_undrawn().is_ok(), ours, "it says when there is no window of ours");
        conn.map_window(fresh).unwrap();
        conn.sync().unwrap();
        assert_eq!(seen() == before, ours, "only our own window loses its background");
        conn.destroy_window(fresh).unwrap();
        conn.sync().unwrap();
        wait("the old picture", || (seen() == before).then_some(()));
    }
}

/// A hotkey of ours loses no key pressed after it, however it is pressed, and is really given back.
fn hotkeys(conn: &impl Connection, screen: usize) {
    use bloodshed_platform::hotkey;
    use std::sync::atomic::{AtomicU32, Ordering};
    const CONTROL: u8 = 37;
    const SPACE: u8 = 65;
    const NUM_LOCK: u8 = 77;
    let root = conn.setup().roots[screen].root;
    let name = |n: &str| conn.intern_atom(false, n.as_bytes()).unwrap().reply().unwrap().atom;
    let has = |window: Window| conn.get_input_focus().unwrap().reply().unwrap().focus == window;
    let send = |keys: &[(u8, u8)]| {
        for (kind, code) in keys {
            x11rb::protocol::xtest::fake_input(conn, *kind, *code, 0, x11rb::NONE, 0, 0, 0).unwrap();
        }
        conn.sync().unwrap();
    };
    let (down, up) = (|code| (KEY_PRESS_EVENT, code), |code| (KEY_RELEASE_EVENT, code));
    let got = || {
        let mut got = vec![];
        while let Some(event) = conn.poll_for_event().unwrap() {
            if let Event::KeyPress(key) = event {
                got.push((key.event, key.detail));
            }
        }
        got
    };
    let free = || {
        let took = conn.grab_key(false, root, ModMask::CONTROL, SPACE, GrabMode::ASYNC, GrabMode::ASYNC);
        let free = took.unwrap().check().is_ok();
        conn.ungrab_key(SPACE, root, ModMask::CONTROL).unwrap().check().unwrap();
        free
    };
    let make = |title: &str, pid: u32| {
        let window = window(conn, screen, title, (300, 300, 100, 100));
        conn.change_property32(PropMode::REPLACE, window, name("_NET_WM_PID"), AtomEnum::CARDINAL, &[pid]).unwrap();
        window
    };
    let (other, ours) = (make("Other", 1), make("Ours", std::process::id()));
    conn.map_window(other).unwrap();
    conn.sync().unwrap();
    let record = wait("the other", || current().windows().unwrap().into_iter().find(|w| w.title == "Other"));
    let turn = || {
        conn.unmap_window(ours).unwrap();
        conn.sync().unwrap();
        _ = current().focus_window(&record.key);
        wait("the other's turn", || has(other).then_some(()));
        std::thread::sleep(Duration::from_millis(50));
        got();
    };

    assert!(free());
    let (tell, called) = std::sync::mpsc::channel();
    let count = std::sync::Arc::new(AtomicU32::new(0));
    let counted = count.clone();
    let held = hotkey("ctrl+space", move || {
        counted.fetch_add(1, Ordering::Relaxed);
        tell.send(()).unwrap();
    })
    .unwrap();
    assert!(!free(), "it is ours");
    let twice = hotkey("ctrl+space", || ()).err().expect("taken");
    assert!(twice.to_string().contains("already"), "{twice}");
    for nonsense in ["ctrl+foo", "hyper+a", ""] {
        assert!(matches!(hotkey(nonsense, || ()), Err(bloodshed_platform::Failure::Unsupported(_))), "{nonsense}");
    }

    let chord = [down(CONTROL), down(SPACE), up(SPACE), up(CONTROL)];
    let letters = [down(24), up(24), down(25), up(25), down(26), up(26)];
    let rollover =
        [down(CONTROL), down(SPACE), up(CONTROL), down(24), up(SPACE), up(24), down(25), up(25), down(26), up(26)];
    let locked = [&[down(NUM_LOCK), up(NUM_LOCK)][..], &chord, &letters].concat();
    let unlocked = [&[down(NUM_LOCK), up(NUM_LOCK)][..], &chord, &letters].concat();
    for (what, keys) in [
        ("typed at once", [&chord[..], &letters].concat()),
        ("rolled over", rollover.to_vec()),
        ("with Num Lock", locked),
        ("without it again", unlocked),
    ] {
        // However slow we are to open, up to the limit.
        for delay in [0, 30, 200, 1200] {
            turn();
            let before = count.load(Ordering::Relaxed);
            send(&keys);
            called.recv_timeout(Duration::from_secs(5)).expect(what);
            std::thread::sleep(Duration::from_millis(delay));
            let welcome = std::thread::spawn(|| bloodshed_platform::welcome(50.0));
            conn.map_window(ours).unwrap();
            conn.sync().unwrap();
            welcome.join().unwrap();
            let (began, mut all) = (Instant::now(), vec![]);
            while !all.iter().any(|(_, code)| *code == 26) && began.elapsed() < Duration::from_secs(3) {
                all.extend(got());
                std::thread::sleep(Duration::from_millis(5));
            }
            all.retain(|(_, code)| (24..=26).contains(code));
            assert_eq!(all, [(ours, 24), (ours, 25), (ours, 26)], "{what}, after {delay} ms");
            assert_eq!(count.load(Ordering::Relaxed), before + 1, "{what}: once");
        }
    }

    // Our window has the focus: the same key closes it, and nothing stands still.
    let began = Instant::now();
    send(&chord);
    called.recv_timeout(Duration::from_secs(5)).unwrap();
    send(&letters);
    wait("the letters", || got().contains(&(ours, 26)).then_some(()));
    assert!(began.elapsed() < Duration::from_millis(300), "{:?}", began.elapsed());

    // Nothing opens: it is all handed to the window that has the focus.
    turn();
    let began = Instant::now();
    send(&[&chord[..], &letters].concat());
    wait("the letters", || got().contains(&(other, 26)).then_some(()));
    assert!(began.elapsed() < Duration::from_millis(2400), "{:?}", began.elapsed());
    called.recv_timeout(Duration::from_secs(5)).unwrap();

    // It is there without the focus, and the key hides it: nobody waits for it to come.
    conn.map_window(ours).unwrap();
    conn.sync().unwrap();
    let seen = || conn.get_window_attributes(ours).unwrap().reply().unwrap().map_state == MapState::VIEWABLE;
    wait("ours", || seen().then_some(()));
    _ = current().focus_window(&record.key);
    wait("the other", || has(other).then_some(()));
    got();
    let began = Instant::now();
    send(&[&chord[..], &letters].concat());
    called.recv_timeout(Duration::from_secs(5)).unwrap();
    conn.unmap_window(ours).unwrap();
    conn.sync().unwrap();
    wait("the letters", || got().contains(&(other, 26)).then_some(()));
    assert!(began.elapsed() < Duration::from_millis(700), "{:?}", began.elapsed());

    // Held down it is still one press, though the server repeats it.
    turn();
    let before = count.load(Ordering::Relaxed);
    send(&[down(CONTROL), down(SPACE)]);
    std::thread::sleep(Duration::from_millis(1500));
    send(&[up(SPACE), up(CONTROL)]);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(count.load(Ordering::Relaxed), before + 1, "held down");
    assert!(got().iter().all(|(_, code)| *code != SPACE), "no spaces are typed");
    called.recv_timeout(Duration::from_secs(5)).unwrap();
    // And the next one counts again.
    send(&chord);
    called.recv_timeout(Duration::from_secs(5)).unwrap();

    drop(held);
    assert!(free(), "given back at once");
    assert_eq!(conn.query_keymap().unwrap().reply().unwrap().keys, [0; 32], "no key is stuck");
    for window in [ours, other] {
        conn.destroy_window(window).unwrap();
    }
    conn.sync().unwrap();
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

/// Pastes into a real line editor, then types where the cursor was left.
fn cursor(conn: &impl Connection, home: &std::path::Path) {
    let os = current();
    let line = home.join("line");
    let keys = "*VT100.translations: #override Ctrl Shift <Key>V: string(\"Dear ,bye\")";
    let script = format!("read -e line; echo \"$line\" > {}; sleep 60", line.display());
    let _terminal = run("xterm", &["-T", "Line", "-xrm", keys, "-e", "bash", "-c", &script]);
    let window = wait("the line editor", || os.windows().unwrap().into_iter().find(|w| w.title == "Line"));
    os.focus_window(&window.key).unwrap();
    wait("focus", || os.active_window().unwrap().filter(|w| w.key == window.key));
    // Bash needs a moment to take over the line.
    std::thread::sleep(Duration::from_millis(500));
    os.paste(4).unwrap();
    // "x", then Return.
    for code in [53, 36] {
        for kind in [KEY_PRESS_EVENT, KEY_RELEASE_EVENT] {
            x11rb::protocol::xtest::fake_input(conn, kind, code, 0, x11rb::NONE, 0, 0, 0).unwrap().check().unwrap();
        }
    }
    let typed = wait("the line", || std::fs::read_to_string(&line).ok().filter(|t| t.ends_with('\n')));
    assert_eq!(typed, "Dear x,bye\n");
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
    os.paste(3).unwrap();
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
    let last: Vec<_> = seen.iter().rev().take(8).rev().copied().collect();
    let left = [(true, 113, 0), (false, 113, 0)];
    let let_go = [(false, 55, 4), (false, 37, 4)];
    assert_eq!(last, [let_go, left, left, left].concat(), "everything is let go before the cursor moves: {seen:?}");

    // Toolkits pass the keyboard on to a window inside the first, and the cursor still moves.
    let inner = window(conn, screen, "Inner", (0, 0, 10, 10));
    conn.reparent_window(inner, editor, 0, 0).unwrap();
    conn.map_window(inner).unwrap().check().unwrap();
    let pressed = |code: u8| {
        wait("a key", || match conn.poll_for_event().unwrap()? {
            Event::KeyPress(e) if e.detail == code => Some(e.event),
            _ => None,
        })
    };
    let paste = std::thread::spawn(|| current().paste(1));
    assert_eq!(pressed(55), editor);
    conn.set_input_focus(InputFocus::PARENT, inner, x11rb::CURRENT_TIME).unwrap().check().unwrap();
    assert_eq!(pressed(113), inner);
    paste.join().unwrap().unwrap();
    conn.destroy_window(editor).unwrap();
    conn.flush().unwrap();
}
