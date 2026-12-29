//! The window side: showing, hiding, hotkeys and login, asked for by the state and done here.
//! Without a running app (tests, scenes) requests are only written down.

use crate::state::State;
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
    LoginItem(bool),
}

#[derive(Default)]
pub struct Host {
    pub handle: Option<AppHandle<State>>,
    held: Arc<Mutex<Vec<ShortcutId>>>,
    queue: Vec<Ask>,
    /// Counts the times the window came and went, so that a late thought can tell it is stale.
    turn: u64,
    #[cfg(any(test, debug_assertions))]
    pub log: Vec<Ask>,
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
        match ask {
            Ask::Show(token) => {
                s.host.turn += 1;
                me.place(
                    DisplayTarget::UnderPointer,
                    OverlayPlacement::Edge { edge: ScreenEdge::Top, margin: 120.0, align: Align::Center, inset: 0.0 },
                );
                match token {
                    Some(token) => me.activate(token),
                    None => me.open(),
                }
            }
            Ask::Focus => me.focus(),
            Ask::Hide => {
                s.host.turn += 1;
                me.hide();
                rest(me.clone(), s.host.turn);
            }
            Ask::Quit => me.quit(),
            Ask::Hotkeys => hotkeys(s, me.clone()),
            Ask::LoginItem(on) => login(on, me.clone()),
        }
    }
}

/// How long a hidden window stays ready to come back within a frame or two.
fn linger() -> Duration {
    Duration::from_secs(20)
}

/// Out of sight, the app gives back what it holds: freed memory soon, and after a while the window
/// with its graphics device, which take a moment longer to make again.
fn rest(me: AppHandle<State>, turn: u64) {
    let run = move || {
        std::thread::sleep(Duration::from_secs(3));
        crate::thrift::trim();
        std::thread::sleep(linger());
        let mine = me.clone();
        me.update(move |s, _| {
            if s.host.turn == turn && !s.visible {
                mine.close();
                std::thread::Builder::new()
                    .name("trim".into())
                    .stack_size(64 << 10)
                    .spawn(|| {
                        std::thread::sleep(Duration::from_secs(1));
                        crate::thrift::trim();
                    })
                    .ok();
            }
        });
    };
    std::thread::Builder::new().name("rest".into()).stack_size(64 << 10).spawn(run).ok();
}

/// Registers every global hotkey afresh, off the UI thread: some desktops ask the user first.
fn hotkeys(s: &State, me: AppHandle<State>) {
    let held = s.host.held.clone();
    let main = s.settings.hotkey.clone();
    let rest: Vec<(String, String, String)> = s
        .settings
        .hotkeys
        .iter()
        .filter(|(_, chord)| !chord.is_empty())
        .map(|(key, chord)| (key.clone(), chord.clone(), title_of(s, key)))
        .collect();
    std::thread::spawn(move || {
        let mut held = held.lock().unwrap();
        for id in held.drain(..) {
            me.unregister_shortcut(id).ok();
        }
        let mut trouble = None;
        match register(&me, &main, "toggle", "Show or hide Bloodshed", toggle) {
            Ok(id) => held.push(id),
            Err(why) => trouble = Some(format!("{}: {why}", crate::keys::hotkey_caps(&main).join(" + "))),
        }
        for (key, chord, title) in rest {
            let run = key.clone();
            match register(&me, &chord, &key, &title, move |s, tx| {
                crate::effects::run_command(s, &run, tx);
            }) {
                Ok(id) => held.push(id),
                Err(why) if trouble.is_none() => trouble = Some(format!("{title}: {why}")),
                Err(_) => {}
            }
        }
        me.update(move |s, _| s.hotkey_trouble = trouble);
    });
}

fn title_of(s: &State, key: &str) -> String {
    s.commands.iter().find(|c| c.key == key).map_or_else(|| key.to_owned(), |c| c.title.clone())
}

fn register(
    me: &AppHandle<State>,
    chord: &str,
    id: &str,
    what: &str,
    run: impl Fn(&mut State, &mut rune::Tx) + Send + Sync + 'static,
) -> Result<ShortcutId, String> {
    use rune::ShortcutError as E;
    let shortcut: Shortcut = chord.parse().map_err(|_| "that is not a hotkey this system knows".to_owned())?;
    me.register_shortcut_named(shortcut, id, what, move |s, tx| {
        run(s, tx);
        settle(s);
    })
    .map_err(|e| match e {
        E::Conflict => "another app already uses it".into(),
        E::Unsupported => "this desktop does not let apps set global hotkeys".into(),
        E::PermissionDenied => "the desktop did not allow it".into(),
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

fn login(on: bool, me: AppHandle<State>) {
    std::thread::spawn(move || {
        if let Err(e) = rune::login_item::set_enabled(on) {
            me.update(move |s, tx| {
                s.settings.launch_at_login = !on;
                s.complain("Could not change what starts at login", e.to_string(), tx);
            });
        }
    });
}
