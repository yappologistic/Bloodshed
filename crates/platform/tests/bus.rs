//! What goes over D-Bus, checked against stand-ins on a bus of the test's own. Both the session
//! and the system address point there, so nothing here can lock, sleep or shut down the machine.
#![cfg(target_os = "linux")]

mod common;
use bloodshed_engine::Rect;
use bloodshed_platform::{Access, Failure, System, current};
use common::*;
use std::collections::HashMap;
use std::future::poll_fn;
use std::io::Read;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, mpsc};
use zbus::{Connection, Message, MessageStream, OwnedVariant, Variant, block_on, message::Type};

type Map = HashMap<String, OwnedVariant>;
type Id = (String, String, String, String);

#[derive(Default)]
struct Stage {
    calls: Vec<String>,
    picture: PathBuf,
    awake: Option<std::io::PipeReader>,
    decline: bool,
    can_suspend: &'static str,
}

/// Answers for every service below, writing down each call as `Interface.Method(body)`.
fn stand_in(stage: Arc<Mutex<Stage>>, names: &'static [&'static str]) {
    let (ready, up) = mpsc::channel();
    std::thread::spawn(move || {
        block_on(async {
            let bus = Connection::session().await.unwrap();
            let mut stream = MessageStream::from(&bus);
            for name in names {
                bus.request_name(*name).await.unwrap();
            }
            ready.send(()).unwrap();
            while let Some(Ok(message)) = poll_fn(|cx| futures_core::Stream::poll_next(Pin::new(&mut stream), cx)).await
            {
                if message.message_type() == Type::MethodCall {
                    answer(&bus, &message, &stage).await;
                }
            }
        })
    });
    up.recv().unwrap();
}

fn value<'a>(v: impl Into<Variant<'a>>) -> OwnedVariant {
    v.into().try_to_owned().unwrap()
}

async fn answer(bus: &Connection, message: &Message, stage: &Mutex<Stage>) {
    let header = message.header();
    let (interface, member) = (header.interface().unwrap().to_string(), header.member().unwrap().to_string());
    let name = interface.rsplit('.').next().unwrap();
    let note = |args: String| stage.lock().unwrap().calls.push(format!("{name}.{member}({args})"));
    let respond = async |options: &Map, code: u32, results: Map| {
        let token: String = options["handle_token"].downcast_ref().unwrap();
        let sender = header.sender().unwrap().as_str().trim_start_matches(':').replace('.', "_");
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        // The answer goes first on purpose: a slow caller must not miss it.
        bus.emit_signal(
            header.sender().cloned(),
            path.as_str(),
            "org.freedesktop.portal.Request",
            "Response",
            &(code, results),
        )
        .await
        .unwrap();
        bus.reply(&header, &(zbus::ObjectPath::try_from(path.as_str()).unwrap(),)).await.unwrap();
    };
    let body = message.body();
    match (name, member.as_str()) {
        ("Manager", "Inhibit") if interface.contains("login1") => {
            let (what, _, _, mode): (String, String, String, String) = body.deserialize().unwrap();
            note(format!("{what}, {mode}"));
            let (reader, writer) = std::io::pipe().unwrap();
            stage.lock().unwrap().awake = Some(reader);
            bus.reply(&header, &(zbus::Fd::from(OwnedFd::from(writer)),)).await.unwrap();
        }
        ("Manager", "CanSuspend") => {
            let can = stage.lock().unwrap().can_suspend;
            bus.reply(&header, &(can,)).await.unwrap();
        }
        ("ScreenSaver", "Inhibit") => {
            note(String::new());
            bus.reply(&header, &(77u32,)).await.unwrap();
        }
        ("ScreenSaver", "UnInhibit") => {
            note(body.deserialize::<u32>().unwrap().to_string());
            bus.reply(&header, &()).await.unwrap();
        }
        ("SessionManager", "Logout") => {
            note(body.deserialize::<u32>().unwrap().to_string());
            bus.reply(&header, &()).await.unwrap();
        }
        ("Manager", _) => {
            note(body.deserialize::<bool>().unwrap().to_string());
            bus.reply(&header, &()).await.unwrap();
        }
        ("FileManager1", "ShowItems") => {
            let (uris, _): (Vec<String>, String) = body.deserialize().unwrap();
            note(uris.join(" "));
            bus.reply(&header, &()).await.unwrap();
        }
        ("Screenshot", "Screenshot") => {
            let (_, options): (String, Map) = body.deserialize().unwrap();
            let interactive: bool = options["interactive"].downcast_ref().unwrap();
            note(format!("interactive {interactive}"));
            let uri = format!("file://{}", stage.lock().unwrap().picture.display());
            respond(&options, 0, Map::from([("uri".into(), value(uri.as_str()))])).await;
        }
        ("RemoteDesktop", "CreateSession") => {
            let options: Map = body.deserialize().unwrap();
            respond(
                &options,
                0,
                Map::from([("session_handle".into(), value("/org/freedesktop/portal/desktop/session/x/y"))]),
            )
            .await;
        }
        ("RemoteDesktop", "SelectDevices") => {
            let (_, options): (zbus::OwnedObjectPath, Map) = body.deserialize().unwrap();
            let number = |key: &str| options[key].downcast_ref::<u32>().unwrap();
            let restore = options.get("restore_token").map(|t| t.downcast_ref::<String>().unwrap()).unwrap_or_default();
            note(format!("types {}, persist {}, restore {restore:?}", number("types"), number("persist_mode")));
            respond(&options, 0, Map::new()).await;
        }
        ("RemoteDesktop", "Start") => {
            let (_, _, options): (zbus::OwnedObjectPath, String, Map) = body.deserialize().unwrap();
            let count = {
                let s = stage.lock().unwrap();
                s.calls.iter().filter(|c| c.contains("SelectDevices")).count()
            };
            let code = u32::from(stage.lock().unwrap().decline);
            respond(
                &options,
                code,
                Map::from([
                    ("devices".into(), value(1u32)),
                    ("restore_token".into(), value(format!("t{count}").as_str())),
                ]),
            )
            .await;
        }
        ("RemoteDesktop", "NotifyKeyboardKeysym") => {
            let (_, _, key, state): (zbus::OwnedObjectPath, Map, i32, u32) = body.deserialize().unwrap();
            note(format!("{key:x} {state}"));
            bus.reply(&header, &()).await.unwrap();
        }
        ("Windows", "List") => {
            let list = r#"[{"id":5,"wm_class":"org.gnome.Nautilus","title":"Home","pid":3,"focus":false,"window_type":0},
                {"id":6,"wm_class":"org.gnome.Ptyxis","title":"Terminal","pid":4,"focus":true,"window_type":0},{"id":7,"wm_class":"dock","title":"","window_type":2}]"#;
            bus.reply(&header, &(list,)).await.unwrap();
        }
        ("Windows", "MoveResize") => {
            note(format!("{:?}", body.deserialize::<(u32, i32, i32, u32, u32)>().unwrap()));
            bus.reply(&header, &()).await.unwrap();
        }
        ("Windows", _) => {
            note(body.deserialize::<u32>().unwrap().to_string());
            bus.reply(&header, &()).await.unwrap();
        }
        ("DisplayConfig", "GetCurrentState") => {
            let id: Id = ("DP-1".into(), "A".into(), "B".into(), "C".into());
            let mode = (
                "m".to_owned(),
                8i32,
                4i32,
                60.0f64,
                2.0f64,
                vec![2.0f64],
                Map::from([("is-current".into(), value(true))]),
            );
            let logical = (0i32, 0i32, 2.0f64, 0u32, true, vec![id.clone()], Map::new());
            bus.reply(&header, &(1u32, vec![(id, vec![mode], Map::new())], vec![logical], Map::new())).await.unwrap();
        }
        ("Session", "Close") => bus.reply(&header, &()).await.unwrap(),
        (_, "Lock" | "Reboot" | "Shutdown") => {
            note(String::new());
            bus.reply(&header, &()).await.unwrap();
        }
        _ => bus.reply_error(&header, "org.freedesktop.DBus.Error.UnknownMethod", &("not here",)).await.unwrap(),
    }
}

#[test]
fn requests_reach_the_right_services() {
    if missing(&["dbus-daemon"]) {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    environment(
        home.path(),
        &[("XDG_CURRENT_DESKTOP", "GNOME"), ("WAYLAND_DISPLAY", "nothing-here"), ("PATH", "/usr/bin:/bin")],
    );
    let (_bus, address) = bus(home.path());
    // SAFETY: no other thread of this process runs yet.
    unsafe {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &address);
        std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", &address);
    }
    let stage =
        Arc::new(Mutex::new(Stage { can_suspend: "yes", picture: home.path().join("shot.png"), ..Stage::default() }));
    let calls = || std::mem::take(&mut stage.lock().unwrap().calls);
    let os = current();

    // Nothing answers yet: every request fails with a reason instead of claiming success.
    for what in [System::Sleep, System::Restart, System::ShutDown, System::LogOut] {
        assert!(matches!(os.system(what), Err(Failure::Unsupported(_))), "{what:?}: {:?}", os.system(what));
    }
    assert!(os.keep_awake(true).is_err());
    assert!(matches!(os.windows(), Err(Failure::Unsupported(why)) if why.contains("Window Calls")));

    // logind alone, as under a plain window manager.
    stand_in(stage.clone(), &["org.freedesktop.login1"]);
    for (what, sent) in [
        (System::Sleep, "Manager.Suspend(true)"),
        (System::Restart, "Manager.Reboot(true)"),
        (System::ShutDown, "Manager.PowerOff(true)"),
    ] {
        os.system(what).unwrap();
        assert_eq!(calls(), [sent]);
    }
    stage.lock().unwrap().can_suspend = "na";
    assert_eq!(os.system(System::Sleep), Err(Failure::Unsupported("This computer cannot sleep.".into())));
    assert!(calls().is_empty(), "sleep was not even asked for");

    // A desktop is there too, and it goes first.
    stand_in(
        stage.clone(),
        &[
            "org.gnome.SessionManager",
            "org.gnome.ScreenSaver",
            "org.freedesktop.ScreenSaver",
            "org.freedesktop.FileManager1",
            "org.freedesktop.portal.Desktop",
            "org.gnome.Shell",
            "org.gnome.Mutter.DisplayConfig",
        ],
    );
    for (what, sent) in [
        (System::Lock, "ScreenSaver.Lock()"),
        (System::LogOut, "SessionManager.Logout(1)"),
        (System::Restart, "SessionManager.Reboot()"),
        (System::ShutDown, "SessionManager.Shutdown()"),
    ] {
        os.system(what).unwrap();
        assert_eq!(calls(), [sent]);
    }

    // Keeping awake holds a file open with logind; letting go closes it.
    os.keep_awake(true).unwrap();
    os.keep_awake(true).unwrap();
    assert_eq!(calls(), ["Manager.Inhibit(idle:sleep, block)", "ScreenSaver.Inhibit()"], "asking twice is asking once");
    let mut held = stage.lock().unwrap().awake.take().unwrap();
    drop(os);
    assert_eq!(calls(), ["ScreenSaver.UnInhibit(77)"]);
    assert_eq!(held.read(&mut [0]).unwrap(), 0, "logind sees that we let go");
    let os = current();

    let file = home.path().join("a b.txt");
    std::fs::write(&file, "x").unwrap();
    os.reveal(file.to_str().unwrap()).unwrap();
    assert_eq!(calls(), [format!("FileManager1.ShowItems(file://{}/a%20b.txt)", home.path().display())]);

    windows(&*os, &calls);
    portals(&*os, &stage, home.path());
}

fn windows(os: &dyn bloodshed_platform::Platform, calls: &dyn Fn() -> Vec<String>) {
    let all = os.windows().unwrap();
    assert_eq!(all.iter().map(|w| w.key.as_str()).collect::<Vec<_>>(), ["gnome:6", "gnome:5"]);
    os.focus_window("gnome:5").unwrap();
    os.move_window("gnome:5", Rect { x: -10, y: 20, w: 300, h: 400 }).unwrap();
    os.set_always_on_top("gnome:5", true).unwrap();
    assert_eq!(
        calls(),
        [
            "Windows.Activate(5)",
            "Windows.Unmaximize(5)",
            "Windows.MoveResize((5, -10, 20, 300, 400))",
            "Windows.MakeAbove(5)"
        ]
    );
    assert_eq!(os.displays().unwrap()[0].frame, Rect { x: 0, y: 0, w: 4, h: 2 });
}

fn portals(os: &dyn bloodshed_platform::Platform, stage: &Mutex<Stage>, home: &std::path::Path) {
    let calls = || std::mem::take(&mut stage.lock().unwrap().calls);
    let picture = stage.lock().unwrap().picture.clone();
    let draw = || {
        let file = std::fs::File::create(&picture).unwrap();
        let mut encoder = png::Encoder::new(file, 8, 4);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&(0..32u8).flat_map(|i| [i, 0, 0, 255]).collect::<Vec<_>>())
            .unwrap();
    };
    draw();
    let whole = os.capture(None).unwrap();
    assert_eq!(
        (whole.width, whole.height, calls()),
        (8, 4, vec!["Screenshot.Screenshot(interactive false)".to_owned()])
    );
    assert!(!picture.exists(), "the portal's file is not left in the user's folders");
    draw();
    // The right half of a 4 by 2 display, pictured at twice its size.
    let half = os.capture(Some(Rect { x: 2, y: 1, w: 2, h: 1 })).unwrap();
    assert_eq!((half.width, half.height, half.rgba[0]), (4, 2, 20));
    calls();

    assert!(!os.has_access(Access::Control));
    os.request_access(Access::Control).unwrap();
    assert!(os.has_access(Access::Control));
    assert_eq!(calls(), ["RemoteDesktop.SelectDevices(types 1, persist 2, restore \"\")"], "asking presses nothing");
    let saved = home.join(".local/share/bloodshed/remote-desktop");
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        (std::fs::read_to_string(&saved).unwrap().as_str(), saved.metadata().unwrap().permissions().mode() & 0o777),
        ("t1", 0o600)
    );

    // The focused window is a terminal, so Shift is held too.
    os.paste(2).unwrap();
    let sent: Vec<String> = calls().into_iter().map(|c| c.replace("RemoteDesktop.NotifyKeyboardKeysym", "")).collect();
    assert_eq!(
        sent,
        [
            "RemoteDesktop.SelectDevices(types 1, persist 2, restore \"t1\")",
            "(ffe3 1)",
            "(ffe1 1)",
            "(76 1)",
            "(76 0)",
            "(ffe1 0)",
            "(ffe3 0)",
            "(ff51 1)",
            "(ff51 0)",
            "(ff51 1)",
            "(ff51 0)"
        ]
    );

    stage.lock().unwrap().decline = true;
    assert!(matches!(os.paste(2), Err(Failure::Permission(_))));
    assert!(!os.has_access(Access::Control), "a refusal is remembered as one");
}
