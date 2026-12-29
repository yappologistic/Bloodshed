//! The window side: showing, hiding, hotkeys and login, asked for by the state and done here.
//! Without a running app (tests, scenes) requests are only written down.

use crate::state::{Gnome, State};
use rune::{Align, AppHandle, DisplayTarget, OverlayPlacement, ScreenEdge, Shortcut, ShortcutId};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// With the activation token of the key press or launch behind it, where the desktop has them.
    Show(Option<String>),
    Focus,
    Hide,
    Quit,
    Hotkeys,
    /// Put the hotkey among GNOME's own shortcuts, or take it out. Only ever on the user's word.
    InGnome(bool),
    LoginItem(bool),
}

#[derive(Default)]
pub struct Host {
    pub handle: Option<AppHandle<State>>,
    held: Arc<Mutex<Vec<Held>>>,
    queue: Vec<Ask>,
    #[cfg(any(test, debug_assertions))]
    pub log: Vec<Ask>,
}

/// A hotkey that is ours until this goes.
enum Held {
    Rune(ShortcutId),
    /// Dropping it gives the key back.
    #[cfg(target_os = "linux")]
    X11 {
        _key: bloodshed_platform::Hotkey,
    },
}

impl Host {
    pub fn quitting(&self) -> bool {
        self.queue.contains(&Ask::Quit)
    }
    pub fn ask(&mut self, ask: Ask) {
        #[cfg(any(test, debug_assertions))]
        self.log.push(ask.clone());
        self.queue.push(ask);
    }
}

/// Carries out what was asked. Runs after every turn of the window.
pub fn settle(s: &mut State) {
    if s.host.queue.is_empty() {
        return;
    }
    // Asked before the window is there, they wait for it.
    let Some(me) = s.host.handle.clone() else { return };
    let asks = std::mem::take(&mut s.host.queue);
    for ask in asks {
        if !s.staged && matches!(ask, Ask::Show(_) | Ask::Focus | Ask::Hide) {
            s.host.queue.push(ask);
            continue;
        }
        match ask {
            Ask::Show(token) => {
                let top = crate::ui::fit(s).top;
                // Outside macOS the margin counts from the edge of the screen, and `top` from below
                // whatever the desktop keeps there.
                let panel = s.displays.first().filter(|_| !cfg!(target_os = "macos"));
                let panel = panel.map_or(0.0, |d| (d.work_area.y - d.frame.y) as f32 / d.unit as f32);
                // Some X11 window managers put a window anywhere and give it no keyboard until it asks,
                // and what is typed until then must not go elsewhere. The first frame may keep this
                // thread busy, so another one sees to it.
                #[cfg(target_os = "linux")]
                aside("keyboard", move || bloodshed_platform::welcome(top.into()));
                me.place(
                    DisplayTarget::UnderPointer,
                    OverlayPlacement::Edge {
                        edge: ScreenEdge::Top,
                        margin: top + panel,
                        align: Align::Center,
                        inset: 0.0,
                    },
                );
                // It needs the window, which is not there yet when the app begins.
                static UNDRAWN: std::sync::Once = std::sync::Once::new();
                UNDRAWN.call_once(|| {
                    if bloodshed_platform::show_nothing_undrawn().is_err() {
                        crate::trace::mark("our.box");
                    }
                });
                crate::trace::mark("our.show");
                match token {
                    Some(token) => me.activate(token),
                    None => me.open(),
                }
            }
            Ask::Focus => {
                me.focus();
                #[cfg(target_os = "linux")]
                aside("keyboard", bloodshed_platform::claim_keyboard);
            }
            Ask::Hide => {
                me.hide();
                rest();
            }
            Ask::Quit => me.quit(),
            Ask::Hotkeys => hotkeys(s, me.clone(), None),
            Ask::InGnome(on) => hotkeys(s, me.clone(), Some(on)),
            Ask::LoginItem(on) => login(on, me.clone()),
        }
    }
}

/// Out of sight, the app soon gives back the memory it has freed.
fn rest() {
    aside("rest", || {
        std::thread::sleep(Duration::from_secs(3));
        crate::thrift::trim();
    });
}

pub fn aside(name: &str, run: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().name(name.into()).stack_size(128 << 10).spawn(run).ok();
}

/// Commands that open somewhere to type.
pub const TYPED: [&str; 12] = [
    "files",
    "clipboard",
    "emoji",
    "snippets",
    "quicklinks",
    "windows",
    "processes",
    "timers",
    "notes",
    "text",
    "qr",
    "color",
];

/// Registers every global hotkey afresh, off the UI thread: some desktops ask the user first.
fn hotkeys(s: &State, me: AppHandle<State>, wish: Option<bool>) {
    let known = s.gnome.clone();
    let held = s.host.held.clone();
    let main = s.settings.hotkey.clone();
    let caps = crate::keys::hotkey_caps(&main).join(" + ");
    let rest: Vec<(String, String, String)> = s
        .settings
        .hotkeys
        .iter()
        .filter(|(_, chord)| !chord.is_empty())
        .map(|(key, chord)| (key.clone(), chord.clone(), title_of(s, key)))
        .collect();
    std::thread::spawn(move || {
        let mut held = held.lock().unwrap();
        for one in held.drain(..) {
            match one {
                Held::Rune(id) => _ = me.unregister_shortcut(id),
                #[cfg(target_os = "linux")]
                Held::X11 { .. } => {}
            }
        }
        let mut trouble = None;
        match register(&me, &main, "toggle", "Show or hide Bloodshed", true, toggle) {
            Ok(id) => held.push(id),
            Err(why) => trouble = Some(format!("{caps}: {why}")),
        }
        let gnome = trouble.is_some().then(|| in_gnome(&main, known.as_ref(), wish)).flatten();
        // GNOME opens the window for us.
        if gnome.as_ref().is_some_and(|g| g.key.is_some() && g.key == plain(&main)) {
            trouble = None;
        }
        for (key, chord, title) in rest {
            let run = key.clone();
            match register(&me, &chord, &key, &title, TYPED.contains(&key.as_str()), move |s, tx| {
                crate::effects::run_command(s, &run, tx);
            }) {
                Ok(id) => held.push(id),
                Err(why) if trouble.is_none() => trouble = Some(format!("{title}: {why}")),
                Err(_) => {}
            }
        }
        me.update(move |s, tx| {
            (s.hotkey_trouble, s.gnome) = (trouble, gnome);
            if wish.is_some() {
                crate::views::welcome::gnome_done(s, tx);
            }
        });
    });
}

/// A hotkey as the system part of the program writes it.
#[cfg(target_os = "linux")]
fn plain(chord: &str) -> Option<String> {
    chord.parse::<Shortcut>().ok().map(|s| s.to_string())
}
#[cfg(not(target_os = "linux"))]
fn plain(_: &str) -> Option<String> {
    None
}

/// What to do about the entry GNOME has for us: what the user asked for, and once there is one it
/// follows the hotkey they choose later. Never anything at the start, when nothing is known yet.
#[cfg(target_os = "linux")]
fn errand(main: &str, known: Option<&Gnome>, wish: Option<bool>) -> Option<bool> {
    wish.or_else(|| known?.key.as_ref().is_some_and(|key| Some(key) != plain(main).as_ref()).then_some(true))
}

#[cfg(target_os = "linux")]
fn in_gnome(main: &str, known: Option<&Gnome>, wish: Option<bool>) -> Option<Gnome> {
    use bloodshed_platform::gnome_key as entry;
    if bloodshed_platform::hears_hotkeys().is_ok() {
        return None;
    }
    // Not GNOME, or no way to ask it.
    entry::current().ok()?;
    let done = match errand(main, known, wish) {
        Some(true) => entry::set(&plain(main)?),
        Some(false) => entry::unset(),
        None => Ok(()),
    };
    Some(Gnome { key: entry::current().ok()?, refused: done.err().map(|why| why.to_string()) })
}
#[cfg(not(target_os = "linux"))]
fn in_gnome(_: &str, _: Option<&Gnome>, _: Option<bool>) -> Option<Gnome> {
    None
}

fn title_of(s: &State, key: &str) -> String {
    s.commands.iter().find(|c| c.key == key).map_or_else(|| key.to_owned(), |c| c.title.clone())
}

fn register(
    me: &AppHandle<State>,
    chord: &str,
    id: &str,
    what: &str,
    typed: bool,
    run: impl Fn(&mut State, &mut rune::Tx) + Send + Sync + 'static,
) -> Result<Held, String> {
    use rune::ShortcutError as E;
    bloodshed_platform::hears_hotkeys().map_err(|why| why.to_string())?;
    let shortcut: Shortcut = chord.parse().map_err(|_| "that is not a hotkey this system knows".to_owned())?;
    let chord = chord.to_owned();
    let run = Arc::new(move |s: &mut State, tx: &mut rune::Tx| {
        if !crate::views::settings::caught(s, &chord, tx) {
            run(s, tx);
        }
        settle(s);
    });
    // On X11 what is typed right after the hotkey waits for our window. The whole desktop waits with
    // it, so only where a window comes that is typed into.
    #[cfg(not(target_os = "linux"))]
    let _ = typed;
    #[cfg(target_os = "linux")]
    if typed {
        use bloodshed_platform::Failure;
        let (me, run) = (me.clone(), run.clone());
        let pressed = move || {
            let run = run.clone();
            me.update(move |s, tx| run(s, tx));
        };
        match bloodshed_platform::hotkey(&shortcut.to_string(), pressed) {
            Ok(key) => return Ok(Held::X11 { _key: key }),
            Err(Failure::Unsupported(_)) => {}
            Err(why) => return Err(why.to_string()),
        }
    }
    me.register_shortcut_named(shortcut, id, what, move |s, tx| run(s, tx)).map(Held::Rune).map_err(|e| match e {
        E::Conflict => "another app already uses it".into(),
        E::Unsupported => "this desktop does not let apps set global hotkeys".into(),
        E::PermissionDenied => "the desktop did not allow it".into(),
        E::Backend(why) if why.starts_with("portal") => "the desktop did not take it".into(),
        other => other.to_string(),
    })
}

pub fn toggle(s: &mut State, tx: &mut rune::Tx) {
    let token = tx.activation_token().map(str::to_owned);
    if s.visible {
        s.close(tx);
    } else {
        s.show(token, tx);
    }
}

/// Says something outside of the window, in the way of the system. Linux drops what is posted
/// before its notification service was found, and asking for permission waits for that.
pub fn notify(id: &str, title: &str, body: &str, sound: bool) {
    let n = rune_notify::Notification::new(id, title).body(body).sound(sound);
    if !cfg!(test) {
        std::thread::spawn(move || rune_notify::permission(move |_| _ = rune_notify::post(&n)));
    }
}

/// How the system starts us at login: ready, and out of sight. A Mac takes no arguments here.
fn at_login() -> rune::login_item::LoginItemOptions {
    rune::login_item::LoginItemOptions::new().display_name("Bloodshed").arg("--background")
}

fn login(on: bool, me: AppHandle<State>) {
    std::thread::spawn(move || {
        let done = rune::login_item::set_enabled_with(on, &at_login()).map_err(|e| e.to_string());
        #[cfg(target_os = "linux")]
        let done = done.and_then(|_| {
            let config = bloodshed_platform::current().paths().config;
            let entry = config.with_file_name("autostart").join(format!("{}.desktop", crate::ID));
            name_the_new_file(&entry).map_err(|e| e.to_string())
        });
        if let Err(e) = done {
            me.update(move |s, tx| {
                s.settings.launch_at_login = !on;
                s.complain("Could not change what starts at login", e, tx);
            });
        }
    });
}

/// Once an update has replaced the file of the running copy, the system calls the old one deleted,
/// and that word ends up in what starts at login. The new file has the name without it.
#[cfg(target_os = "linux")]
fn name_the_new_file(entry: &std::path::Path) -> std::io::Result<()> {
    let text = match std::fs::read_to_string(entry) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        text => text?,
    };
    let right = text.replace(" (deleted)\" --background", "\" --background");
    if right == text { Ok(()) } else { std::fs::write(entry, right) }
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(target_os = "linux")]
    fn gnome_is_only_written_to_on_the_users_word() {
        use super::{Gnome, errand};
        let has = |key: Option<&str>| Gnome { key: key.map(str::to_owned), refused: None };
        assert_eq!(errand("ctrl+space", None, None), None, "at the start");
        assert_eq!(errand("ctrl+space", Some(&has(None)), None), None, "never asked for");
        assert_eq!(errand("ctrl+space", Some(&has(Some("ctrl+space"))), None), None, "there already");
        assert_eq!(errand("alt+space", Some(&has(Some("ctrl+space"))), None), Some(true), "it follows");
        assert_eq!(errand("alt+space", Some(&has(None)), Some(true)), Some(true), "the button");
        assert_eq!(errand("alt+space", Some(&has(Some("ctrl+space"))), Some(false)), Some(false), "taken out");
    }

    /// The words Rune writes for a copy whose file an update has replaced.
    #[test]
    #[cfg(target_os = "linux")]
    fn a_start_at_login_names_the_file_of_the_update() {
        let entry = tempfile::NamedTempFile::new().unwrap();
        let text = |exec: &str| format!("[Desktop Entry]\nName=Bloodshed\nExec={exec} --background\nX-Rune-AppId=x\n");
        for (written, right) in [
            (r#""/home/a b/.local/bin/bloodshed (deleted)""#, r#""/home/a b/.local/bin/bloodshed""#),
            ("/usr/bin/bloodshed", "/usr/bin/bloodshed"),
        ] {
            std::fs::write(&entry, text(written)).unwrap();
            super::name_the_new_file(entry.path()).unwrap();
            assert_eq!(std::fs::read_to_string(&entry).unwrap(), text(right));
        }
        super::name_the_new_file(std::path::Path::new("/no/such/entry")).unwrap();
    }

    #[test]
    fn a_start_at_login_stays_out_of_sight() {
        assert_eq!(crate::cli::read(super::at_login().launch_args()), Ok(crate::cli::Order::Background));
    }
}
