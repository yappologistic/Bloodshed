//! Bloodshed's window, and everything it does with the machine.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod api;
mod cli;
mod clip;
mod clock;
mod desk;
mod effects;
mod files;
mod host;
mod icons;
mod index;
mod input;
mod keys;
mod look;
#[cfg(any(test, debug_assertions))]
mod scenes;
mod scripts;
mod stage;
mod state;
#[cfg(test)]
mod tests;
mod thrift;
mod trace;
mod tray;
mod ui;
mod views;

use bloodshed_platform::Platform;
use desk::{Desk, Slot};
use rune::{App, AppSpec, CpuFirst, QuitResponse, RendererKind, Tx, WindowOptions};
use serde_json::json;
use state::State;
use std::sync::Arc;

const ID: &str = "io.github.yappologistic.Bloodshed";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Drawing scenes to files needs neither the engine nor the desktop.
    #[cfg(debug_assertions)]
    if scenes::wanted(&args) {
        return scenes::run();
    }
    let order = match cli::read(&args) {
        Ok(order) => order,
        Err((words, code)) => {
            if code == 0 {
                print!("{words}")
            } else {
                eprint!("{words}")
            }
            std::process::exit(code)
        }
    };
    let control = args.first().is_some_and(|a| a == "ctl");
    if !control {
        // SAFETY: nothing has started a thread yet.
        unsafe { bloodshed_platform::choose_window() };
        trace::begin();
        thrift::begin();
    }
    // One name for the desktop entry, the login item and the taskbar.
    rune::set_app_id(ID);
    let platform: Arc<dyn Platform> = Arc::from(bloodshed_platform::current());
    if control && cli::token(&args).is_none() {
        std::process::exit(cli::control(&args, &platform.paths().cache));
    }
    if control && cli::handed_on() {
        return;
    }
    if control {
        std::process::exit(cli::hand_over(ID, &platform.paths().cache));
    }
    let turn = cli::turn(&platform.paths().cache);
    // Another copy is running: it has the arguments now and does the rest. What a copy that quits
    // starts in its place waits for that one instead, which Rune does.
    #[cfg(unix)]
    if !cli::replaces() && cli::offer(ID, cli::PATIENCE) == cli::Offer::Taken {
        return;
    }
    // A Mac would leave this to its own ways of opening apps, which never deliver a `ctl`.
    if !rune::single_instance_with(ID, rune::SingleInstanceOptions::new().macos_bundled(true)) {
        return;
    }
    if let Some(why) = cli::unreachable(ID, true) {
        eprintln!("No start of Bloodshed can reach another, and neither can `bloodshed ctl`: {why}");
    }
    drop(turn);
    trace::mark("our.alone");
    // Windows shows no notification of a program it does not know by name.
    if let Err(e) = rune_notify::register(&rune_notify::Identity::new(ID, "Bloodshed").icon_name(ID)) {
        eprintln!("Notifications will not show: {e}");
    }
    let data = desk::data_dir(platform.as_ref());
    let cache = platform.paths().cache;
    bloodshed_forge::keep_in(cache.join("skins"));
    let desk = Desk::threads(
        move || {
            trace::mark("our.engine.begin");
            let engine = open_engine(&data);
            trace::mark("our.engine.end");
            engine
        },
        platform,
    );
    let app = App::new(spec()).init(move || {
        let mut s = State::new(desk, host::Host::default());
        s.cache = cache;
        trace::mark("our.card.begin");
        s.card = thrift::has_card();
        trace::mark("our.card.end");
        s.staged = false;
        s
    });
    // Queued now, this runs as soon as the event loop does. Rune's `on_ready` would wait for the
    // window's first frame: Windows draws none for a hidden window, so that takes a second, and on
    // Wayland a window that nobody has opened yet does not even exist, so it never comes.
    let handle = app.handle();
    app.handle().update(move |s, tx| {
        trace::mark("our.ready");
        tray::start(handle.clone(), tx);
        trace::mark("our.tray");
        s.host.handle = Some(handle);
        start(s, tx);
        trace::mark("our.started");
        cli::obey(s, order, std::env::var("XDG_ACTIVATION_TOKEN").ok(), None, tx);
    });
    window(app).app_id(ID).run();
}

/// The engine itself, or something that says why there is none.
fn open_engine(data: &std::path::Path) -> desk::Opened {
    match bloodshed_engine::Blood::open(data) {
        Ok(engine) => {
            let indexer = engine.indexer();
            (Box::new(engine), Some(indexer))
        }
        Err(why) => (Box::new(desk::Shut(why)), None),
    }
}

pub fn spec() -> AppSpec<State> {
    AppSpec {
        fonts: bloodshed_forge::script::FONTS,
        families: bloodshed_forge::script::FAMILIES,
        setup: Some(|s: &mut State, waker| {
            s.desk.wake_with(waker.clone());
            s.icons.start(waker);
        }),
        poll: Some(state::poll),
        ..AppSpec::new("Bloodshed", ui::Fit::WHOLE.window(), || unreachable!("the state is given"), root)
    }
}

fn root(s: &State, cx: &mut rune::Cx<State>) -> rune::El {
    s.seen.set(state::Seen {
        software: cx.renderer_kind() == RendererKind::Cpu,
        hollow: cx.gpu_adapter_info().is_some_and(thrift::hollow),
        reduced: cx.system_reduced_motion(),
        reader: cx.system_screen_reader(),
    });
    if s.stage_here {
        return stage::view(s, cx);
    }
    let view = ui::view(s, cx);
    if solid() {
        // What the frame leaves open shows the darkest the skin has.
        return rune::el().w_full().h_full().fill(bloodshed_forge::ink().void).child(view);
    }
    view
}

fn window(app: App<State>) -> App<State> {
    // Everything here is done by keyboard. A Mac would let Tab pass over the buttons otherwise.
    let mut app = app.keep_running().tab_visits_controls(true);
    // Drawn on the processor, the hidden window costs a picture's worth of memory and is there at
    // once. A card's driver costs far more, so it goes. Windows' own stand-in for a card is slow to
    // make again, and stays.
    if !thrift::driverless() && !(cfg!(windows) && !thrift::has_card()) {
        app = app.release_gpu_when_closed();
    }
    // Low asks for none of these, and compiling them takes a machine without a card seconds.
    if thrift::starts_full() {
        app = app.prewarm_shaders(bloodshed_forge::shaders());
    }
    if solid() {
        app = app.cpu_first(CpuFirst::Only);
    }
    app.accessory()
        .window_options(
            WindowOptions::launcher_panel()
                .transparent(!solid())
                .always_on_top(true)
                // A window manager keeps a window of fixed size at the size it began with, whatever
                // text size is chosen later. Equal limits, which move along, hold it as firmly.
                .resizable(cfg!(target_os = "linux"))
                .min_size(ui::Fit::WHOLE.window())
                .max_size(ui::Fit::WHOLE.window())
                .linux(|l| l.skip_taskbar(true))
                .windows(|w| w.skip_taskbar(true)),
        )
        .on_key_capture(input::down)
        .on_key_up_capture(input::up)
        .on_focus(|s: &mut State, focused, tx| {
            // Another app took over. A list gets out of the way; work in progress stays.
            if !focused {
                s.under = None;
            }
            if !focused && s.visible && !s.page().stays() && s.stage.is_none() {
                s.close(tx);
                host::settle(s);
            }
        })
        // Asked by the system, not in the app.
        .on_quit_request_with_reason(|s: &mut State, why, tx| {
            if why.is_session_end() || !s.unsaved.any() {
                return QuitResponse::Quit;
            }
            views::notes::quit(s, tx.clock());
            host::settle(s);
            QuitResponse::Defer
        })
        .on_quit(|s: &mut State, _| views::notes::last_words(s, std::time::Duration::from_secs(2)))
        .on_clipboard_change(clip::changed)
        .on_open_args(|s: &mut State, given, tx| {
            let args: Vec<String> = given
                .args
                .into_iter()
                .map(|a| a.to_string_lossy().into_owned())
                .skip_while(|a| !a.starts_with('-') && a != "ctl")
                .collect();
            if let Ok(order) = cli::read(&args) {
                let activation = tx.activation_token().map(str::to_owned);
                cli::obey(s, order, activation, cli::token(&args), tx);
            }
        })
        .on_reopen(|s: &mut State, _, tx| {
            s.show(None, tx);
            host::settle(s);
            true
        })
}

/// Whether the window is a plain rectangle. On Windows the processor draws only such windows; one that
/// shows what is behind it always takes a card, or the slow stand-in for one.
fn solid() -> bool {
    cfg!(windows) && thrift::driverless()
}

/// Once, when the window and its state are there.
fn start(s: &mut State, tx: &mut Tx) {
    s.call(Slot::Settings, api::name::SETTINGS_GET, json!({}));
    s.call(Slot::Commands, api::name::COMMAND_LIST, json!({}));
    s.call(Slot::Problems, api::name::TOOLS_PROBLEMS, json!({}));
    s.requery();
    views::color::load(s);
    index::everything(s);
    let tell = s.desk.reporter();
    let watched = s.watch.clone();
    s.desk.deed(move |os| {
        *watched.lock().unwrap() = os.watch_apps(Box::new(move || tell(desk::News::AppsChanged))).ok();
        None
    });
    host::settle(s);
    let _ = tx;
}

/// The first run shows itself, unless it was started quietly.
pub fn welcome_if_new(s: &mut State, tx: &mut Tx) {
    if !s.ready {
        s.ready = true;
        s.host.ask(host::Ask::Hotkeys);
    }
    if !s.settings.first_run_done && s.visible && s.stack.len() == 1 {
        s.open_view("welcome", "", tx);
    }
}
