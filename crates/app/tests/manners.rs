//! What the program owes the desktop it runs on, asked of a real X server by another client.
#![cfg(target_os = "linux")]

use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::damage::{ConnectionExt as _, ReportLevel};
use x11rb::protocol::{Event, xproto::*, xtest::fake_input};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE};

const CONTROL: u32 = 0xffe3;
const SPACE: u32 = 0x20;
const KEYPAD_PLUS: u32 = 0xffab;
const DOWN: u8 = KEY_PRESS_EVENT;
const UP: u8 = KEY_RELEASE_EVENT;

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

fn wait<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let began = Instant::now();
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(began.elapsed() < Duration::from_secs(60), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Another program on the same desktop.
struct Other {
    conn: RustConnection,
    root: Window,
    window: Window,
}
impl Other {
    fn atom(&self, name: &str) -> Atom {
        self.conn.intern_atom(false, name.as_bytes()).unwrap().reply().unwrap().atom
    }
    fn code(&self, symbol: u32) -> u8 {
        let (low, high) = (self.conn.setup().min_keycode, self.conn.setup().max_keycode);
        let map = self.conn.get_keyboard_mapping(low, high - low + 1).unwrap().reply().unwrap();
        let per = usize::from(map.keysyms_per_keycode);
        low + map.keysyms.chunks(per).position(|keys| keys.contains(&symbol)).unwrap() as u8
    }
    fn send(&self, keys: &[(u8, u32)]) {
        for (kind, symbol) in keys {
            fake_input(&self.conn, *kind, self.code(*symbol), CURRENT_TIME, NONE, 0, 0, 0).unwrap();
        }
        self.conn.sync().unwrap();
    }
    fn press(&self, symbol: u32) {
        self.send(&[(DOWN, symbol), (UP, symbol)]);
    }
    /// Whether our own window has the keyboard.
    fn has_keyboard(&self) -> bool {
        self.conn.get_input_focus().unwrap().reply().unwrap().focus == self.window
    }
    /// Whether nobody holds this hotkey, by taking it for a moment.
    fn is_free(&self, held: ModMask, symbol: u32) -> bool {
        let code = self.code(symbol);
        let took = self.conn.grab_key(false, self.root, held, code, GrabMode::ASYNC, GrabMode::ASYNC);
        let free = took.unwrap().check().is_ok();
        self.conn.ungrab_key(code, self.root, held).unwrap().check().unwrap();
        free
    }
    /// Whether nobody holds the keyboard or the pointer, asked the same way.
    fn hands_free(&self) -> bool {
        let mode = GrabMode::ASYNC;
        let keys = self.conn.grab_keyboard(false, self.root, CURRENT_TIME, mode, mode).unwrap().reply().unwrap();
        let mask = EventMask::BUTTON_PRESS;
        let mouse = self.conn.grab_pointer(false, self.root, mask, mode, mode, NONE, NONE, CURRENT_TIME).unwrap();
        let mouse = mouse.reply().unwrap();
        self.conn.ungrab_keyboard(CURRENT_TIME).unwrap();
        self.conn.ungrab_pointer(CURRENT_TIME).unwrap();
        self.conn.sync().unwrap();
        (keys.status, mouse.status) == (GrabStatus::SUCCESS, GrabStatus::SUCCESS)
    }
    fn give_clipboard(&self, to: Window) {
        self.conn.set_selection_owner(to, self.atom("CLIPBOARD"), CURRENT_TIME).unwrap();
        self.conn.sync().unwrap();
    }
    fn owner(&self) -> Window {
        self.conn.get_selection_owner(self.atom("CLIPBOARD")).unwrap().reply().unwrap().owner
    }
    /// Pastes, as any program does.
    fn paste(&self) -> Option<String> {
        let [clipboard, text, place] = ["CLIPBOARD", "UTF8_STRING", "PASTED"].map(|name| self.atom(name));
        self.conn.convert_selection(self.window, clipboard, text, place, CURRENT_TIME).unwrap();
        self.conn.flush().unwrap();
        let notice = wait("an answer to a paste", || match self.conn.poll_for_event().unwrap()? {
            Event::SelectionNotify(notice) => Some(notice),
            _ => None,
        });
        if notice.property == NONE {
            return None;
        }
        let got = self.conn.get_property(true, self.window, place, AtomEnum::ANY, 0, 1 << 16).unwrap().reply().unwrap();
        Some(String::from_utf8(got.value).unwrap())
    }
}

/// Without a card every point painted again makes the next key wait. A letter changes the rows, however
/// many there were and are, and never the frame around them.
fn a_letter_paints_only_the_list(other: &Other) {
    const BACKSPACE: u32 = 0xff08;
    let conn = &other.conn;
    conn.damage_query_version(1, 1).unwrap().reply().unwrap();
    let watch = conn.generate_id().unwrap();
    conn.damage_create(watch, other.root, ReportLevel::RAW_RECTANGLES).unwrap().check().unwrap();
    let typed = "about".chars().map(u32::from).chain([BACKSPACE; 5]);
    for symbol in typed {
        while conn.poll_for_event().unwrap().is_some() {}
        other.press(symbol);
        std::thread::sleep(Duration::from_millis(700));
        let mut painted = vec![];
        while let Some(event) = conn.poll_for_event().unwrap() {
            if let Event::DamageNotify(e) = event {
                painted.push((e.area.width, e.area.height));
            }
        }
        assert!(!painted.is_empty(), "key {symbol:#x} shows nothing");
        let all = painted.iter().find(|(w, h)| *w > 800 && *h > 500);
        assert_eq!(all, None, "key {symbol:#x} paints the whole window");
    }
    conn.damage_destroy(watch).unwrap().check().unwrap();
}

/// Without a graphics driver the hidden window is kept.
#[test]
fn the_desktop_keeps_its_keys_and_gets_its_copies() {
    manners(None);
}

/// With one it is made anew each time it is shown. This one draws on the processor.
#[test]
fn it_is_the_same_with_a_graphics_driver() {
    let driver = ["lvp_icd.json", "lvp_icd.x86_64.json", "lvp_icd.aarch64.json"]
        .map(|name| Path::new("/usr/share/vulkan/icd.d").join(name))
        .into_iter()
        .find(|path| path.exists());
    match driver {
        Some(driver) => manners(Some(&driver)),
        None => eprintln!("SKIPPED: this machine has no Vulkan driver for the processor"),
    }
}

fn manners(driver: Option<&Path>) {
    let has =
        |program: &str| std::env::split_paths(&std::env::var_os("PATH").unwrap()).any(|d| d.join(program).is_file());
    if !has("Xvfb") || !has("openbox") {
        return eprintln!("SKIPPED: this machine has no Xvfb or openbox");
    }
    let home = tempfile::tempdir().unwrap();
    // A number of our own: any fixed one may belong to another server on this machine.
    let display = format!(":{}", 50_000 + std::process::id() % 4_000 * 2 + u32::from(driver.is_some()));
    let command = |program: &str, args: &[&str]| {
        let mut command = Command::new(program);
        command.args(args).env("DISPLAY", &display).env("HOME", home.path()).env("XDG_RUNTIME_DIR", home.path());
        // Keys are pressed here. Whatever they hit, it cannot lock or stop the machine.
        command.env("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nonexistent").env("PATH", "/usr/bin:/bin");
        let session = ["WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS"];
        if let Some(driver) = driver {
            command.env("VK_DRIVER_FILES", driver);
        }
        for name in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"].into_iter().chain(session) {
            command.env_remove(name);
        }
        command.stdin(Stdio::null());
        command
    };
    let start = |program: &str, args: &[&str]| {
        Running(command(program, args).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap())
    };
    let _server = start("Xvfb", &[&display, "-screen", "0", "1280x800x24", "-nolisten", "tcp"]);
    let (conn, screen) = wait("the X server", || x11rb::connect(Some(&display)).ok());
    let _manager = start("openbox", &[]);
    let (root, window) = (conn.setup().roots[screen].root, conn.generate_id().unwrap());
    let managed = conn.intern_atom(false, b"_NET_SUPPORTING_WM_CHECK").unwrap().reply().unwrap().atom;
    wait("the window manager", || {
        let named = conn.get_property(false, root, managed, AtomEnum::ANY, 0, 1).unwrap().reply().unwrap();
        (named.value_len > 0).then_some(())
    });
    let (kind, look) = (WindowClass::INPUT_OUTPUT, CreateWindowAux::new().event_mask(EventMask::KEY_PRESS));
    conn.create_window(COPY_DEPTH_FROM_PARENT, window, root, 0, 0, 200, 200, 0, kind, 0, &look).unwrap();
    let other = Other { conn, root, window };
    wait("the other window", || {
        // It overlooks what comes while it starts.
        other.conn.map_window(window).unwrap();
        other.conn.set_input_focus(InputFocus::PARENT, window, CURRENT_TIME).unwrap();
        other.has_keyboard().then_some(())
    });
    let (hotkey, enter) = (ModMask::CONTROL, 0xff0d);
    assert!(other.is_free(hotkey, SPACE));

    let data = home.path().join(".local/share/bloodshed");
    std::fs::create_dir_all(&data).unwrap();
    let quality = if driver.is_some() { "full" } else { "low" };
    std::fs::write(data.join("settings.json"), format!(r#"{{"quality":"{quality}","first_run_done":true}}"#)).unwrap();
    let program = env!("CARGO_BIN_EXE_bloodshed");
    let mut app = start(program, &["--background"]);
    let ctl = |args: &[&str]| -> Output { command(program, &[&["ctl"], args].concat()).output().unwrap() };
    let order = |args: &[&str]| {
        let answer = ctl(args);
        assert!(answer.status.success(), "ctl {args:?} says {}", String::from_utf8_lossy(&answer.stderr));
    };
    wait("an answer", || ctl(&["hide"]).status.success().then_some(()));
    wait("the hotkey", || {
        // Looking takes it for a moment, which must not be the moment the program asks for it.
        std::thread::sleep(Duration::from_secs(1));
        (!other.is_free(hotkey, SPACE)).then_some(())
    });

    // Shown and hidden, over and over: it never leaves with the keyboard or the pointer.
    for _ in 0..5 {
        // The first picture may take a driver on the processor longer than `ctl` waits.
        for ask in ["show", "hide"] {
            wait(ask, || ctl(&[ask]).status.success().then_some(()));
        }
        wait("the keyboard to come back", || other.has_keyboard().then_some(()));
        wait("free hands", || other.hands_free().then_some(()));
    }

    // However it was opened, what is typed next lands in it, and after a hide in the window behind.
    let all = ["hotkey", "show", "hide"];
    for case in 0..27 {
        let steps = [case / 9, case / 3 % 3, case % 3].map(|i| all[i]);
        other.give_clipboard(NONE);
        let sum = 1000 + case as u32;
        // Half the time the first digit goes down before the hotkey has come up, as fast fingers do it.
        let rolled = steps[2] == "hotkey" && case / 3 % 2 == 1;
        let mut open = false;
        for (nth, step) in steps.into_iter().enumerate() {
            if nth == 2 && rolled && !open {
                let one = '1'.into();
                other.send(&[(DOWN, CONTROL), (DOWN, SPACE), (UP, CONTROL), (DOWN, one), (UP, SPACE), (UP, one)]);
            } else if step == "hotkey" {
                other.send(&[(DOWN, CONTROL), (DOWN, SPACE), (UP, SPACE), (UP, CONTROL)]);
            } else {
                order(&[step]);
            }
            open = step == "show" || step == "hotkey" && !open;
            // Seen, then the next step a moment later. But typing starts right away.
            if nth < 2 || !open {
                wait("the keyboard to change hands", || (other.has_keyboard() != open).then_some(()));
                std::thread::sleep(Duration::from_millis(400));
                assert_eq!(other.has_keyboard(), !open, "the keyboard in {steps:?}");
            }
        }
        if open {
            // `ctl` is typed by hand, and the hand takes a moment to come back. After the hotkey
            // there is none.
            if steps[2] != "hotkey" {
                std::thread::sleep(Duration::from_millis(100));
            }
            for digit in format!("{sum}+0").chars().skip(rolled.into()) {
                other.press(if digit == '+' { KEYPAD_PLUS } else { digit.into() });
            }
            std::thread::sleep(Duration::from_millis(400));
            other.press(enter);
            let copied = Instant::now();
            while other.owner() == NONE {
                assert!(copied.elapsed() < Duration::from_secs(5), "what was typed after {steps:?} did not arrive");
                std::thread::sleep(Duration::from_millis(20));
            }
            order(&["hide"]);
            wait("the keyboard to come back", || other.has_keyboard().then_some(()));
            // The copy outlives the window it was made in, for as many pastes as anyone likes.
            for _ in 0..3 {
                assert_eq!(other.paste().map(|text| text.replace([',', ' '], "")), Some(sum.to_string()), "{steps:?}");
            }
        }
    }
    if driver.is_none() {
        order(&["show"]);
        wait("the keyboard", || (!other.has_keyboard()).then_some(()));
        std::thread::sleep(Duration::from_secs(1));
        a_letter_paints_only_the_list(&other);
        order(&["hide"]);
    }

    // Replaced, it answers no more and does not take the clipboard back.
    other.give_clipboard(other.window);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(other.owner(), other.window);

    order(&["quit"]);
    assert!(wait("the end", || app.0.try_wait().unwrap()).success());
    assert!(other.is_free(hotkey, SPACE), "the hotkey is given back");
    assert!(other.hands_free());
}
