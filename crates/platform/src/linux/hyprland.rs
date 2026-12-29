//! Hyprland, over its request socket. Releases from 0.55 on may take their commands as Lua, older
//! ones as words, so each command is offered in both forms.

use super::env::{Env, Session};
use crate::{Display, Failure, Record, Rect, Result, flag};
use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

fn broken(e: impl std::fmt::Display) -> Failure {
    Failure::Failed(format!("Hyprland did not answer: {e}"))
}

/// One request per connection: that is the protocol.
fn ask(env: &Env, request: &str) -> Result<String> {
    let signature = env
        .hyprland
        .as_ref()
        .filter(|_| env.session == Session::Hyprland)
        .ok_or_else(|| Failure::Unsupported("Hyprland is not running.".into()))?;
    let runtime = env.runtime.clone().unwrap_or_else(|| "/tmp".into());
    let sockets = [runtime, PathBuf::from("/tmp")].map(|dir| dir.join("hypr").join(signature).join(".socket.sock"));
    let mut stream =
        sockets.iter().find_map(|path| UnixStream::connect(path).ok()).ok_or_else(|| broken("its socket is gone"))?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).map_err(broken)?;
    stream.write_all(request.as_bytes()).map_err(broken)?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply).map_err(broken)?;
    Ok(reply)
}

fn read(env: &Env, what: &str) -> Result<Value> {
    serde_json::from_str(&ask(env, &format!("j/{what}"))?).map_err(broken)
}

fn act(env: &Env, lua: &str, words: &str) -> Result<()> {
    let modern = ask(env, &format!("/dispatch {lua}"))?;
    if modern.trim().starts_with("ok") {
        return Ok(());
    }
    let classic = ask(env, &format!("/dispatch {words}"))?;
    if classic.trim() == "ok" {
        return Ok(());
    }
    // The answer to the form this release knows is the useful one.
    let reply = if classic.contains("Lua") || classic.contains("lua") { modern } else { classic };
    Err(Failure::Failed(format!("Hyprland refused: {}", reply.lines().next().unwrap_or_default())))
}

pub fn exit(env: &Env) -> Result<()> {
    act(env, "hl.dsp.exit()", "exit")
}

/// The number behind a key, checked so that nothing else can end up inside a command.
fn address(key: &str) -> Result<String> {
    key.strip_prefix("hypr:0x")
        .filter(|hex| !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(|hex| format!("address:0x{hex}"))
        .ok_or_else(|| Failure::Failed("That window has been closed.".into()))
}

fn clients(env: &Env) -> Result<Vec<Value>> {
    let mut all = match read(env, "clients")? {
        Value::Array(all) => all,
        _ => vec![],
    };
    all.retain(|c| c["mapped"] != false);
    all.sort_by_key(|c| c["focusHistoryID"].as_i64().filter(|i| *i >= 0).unwrap_or(i64::MAX));
    Ok(all)
}

fn is_me(client: &Value) -> bool {
    client["pid"].as_u64() == Some(std::process::id().into())
}

fn record(client: &Value, stamp: u64, active: bool) -> Record {
    let text = |key: &str| client[key].as_str().unwrap_or_default().to_owned();
    let class = text("class");
    let mut flags = 0;
    if active {
        flags |= flag::ACTIVE;
    }
    if client["hidden"] == true || client["workspace"]["name"].as_str().is_some_and(|n| n.starts_with("special")) {
        flags |= flag::MINIMIZED;
    }
    if client["pinned"] == true {
        flags |= flag::ON_TOP;
    }
    let title = text("title");
    Record {
        key: format!("hypr:{}", text("address")),
        title: if title.is_empty() { class.clone() } else { title },
        keywords: format!("{class} {}", text("initialClass")),
        icon: class.clone(),
        subtitle: class,
        stamp,
        flags,
    }
}

pub fn windows(env: &Env) -> Result<Vec<Record>> {
    let all = clients(env)?;
    let count = all.len() as u64;
    Ok(all
        .iter()
        .enumerate()
        .filter(|(_, c)| !is_me(c))
        .map(|(i, c)| record(c, count - i as u64, c["focusHistoryID"] == 0))
        .collect())
}

pub fn active(env: &Env) -> Result<Option<(Record, bool)>> {
    let client = read(env, "activewindow")?;
    Ok(client["address"].is_string().then(|| (record(&client, 1, true), is_me(&client))))
}

fn client(env: &Env, key: &str) -> Result<Value> {
    let address = address(key)?;
    clients(env)?
        .into_iter()
        .find(|c| c["address"].as_str() == address.strip_prefix("address:"))
        .ok_or_else(|| Failure::Failed("That window has been closed.".into()))
}

fn frame_of(client: &Value) -> Option<Rect> {
    let n = |key: &str, i: usize| client[key][i].as_i64();
    Some(Rect { x: n("at", 0)?, y: n("at", 1)?, w: n("size", 0)?, h: n("size", 1)? })
}

pub fn frame(env: &Env, key: &str) -> Result<Rect> {
    frame_of(&client(env, key)?).ok_or_else(|| broken("no size"))
}

pub fn focus(env: &Env, key: &str) -> Result<()> {
    let window = address(key)?;
    act(env, &format!(r#"hl.dsp.focus({{ window = "{window}" }})"#), &format!("focuswindow {window}"))
}

/// Tiled windows have no place of their own, so moving one takes it out of the tiling.
pub fn place(env: &Env, key: &str, to: Rect) -> Result<()> {
    let now = client(env, key)?;
    let window = address(key)?;
    let (w, h) = (to.w.max(1), to.h.max(1));
    if now["fullscreen"] != 0 && now["fullscreen"] != false {
        act(
            env,
            &format!(r#"hl.dsp.window.fullscreen_state({{ internal = 0, client = 0, window = "{window}" }})"#),
            &format!("fullscreenstate 0 0,{window}"),
        )?;
    }
    if now["floating"] != true {
        act(
            env,
            &format!(r#"hl.dsp.window.float({{ action = "on", window = "{window}" }})"#),
            &format!("setfloating {window}"),
        )?;
    }
    act(
        env,
        &format!(r#"hl.dsp.window.resize({{ x = {w}, y = {h}, window = "{window}" }})"#),
        &format!("resizewindowpixel exact {w} {h},{window}"),
    )?;
    act(
        env,
        &format!(r#"hl.dsp.window.move({{ x = {}, y = {}, window = "{window}" }})"#, to.x, to.y),
        &format!("movewindowpixel exact {} {},{window}", to.x, to.y),
    )
}

/// Pinning keeps a floating window above the rest, on every workspace of its monitor.
pub fn set_always_on_top(env: &Env, key: &str, on: bool) -> Result<()> {
    let now = client(env, key)?;
    let window = address(key)?;
    if (now["pinned"] == true) == on {
        return Ok(());
    }
    if on && now["floating"] != true {
        act(
            env,
            &format!(r#"hl.dsp.window.float({{ action = "on", window = "{window}" }})"#),
            &format!("setfloating {window}"),
        )?;
    }
    act(
        env,
        &format!(r#"hl.dsp.window.pin({{ action = "{}", window = "{window}" }})"#, if on { "on" } else { "off" }),
        &format!("pin {window}"),
    )
}

pub fn pointer(env: &Env) -> Result<(i64, i64)> {
    let at = read(env, "cursorpos")?;
    at["x"].as_i64().zip(at["y"].as_i64()).ok_or_else(|| broken("no pointer"))
}

pub fn displays(env: &Env) -> Result<Vec<Display>> {
    Ok(displays_of(&read(env, "monitors")?))
}

fn displays_of(monitors: &Value) -> Vec<Display> {
    let mut out: Vec<Display> = monitors
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["disabled"] != true)
        .filter_map(|m| {
            let n = |v: &Value| v.as_f64();
            let scale = n(&m["scale"]).filter(|s| *s > 0.0).unwrap_or(1.0);
            let size = |v: &Value| Some((n(v)? / scale).round() as i64);
            let (mut w, mut h) = (size(&m["width"])?, size(&m["height"])?);
            // Odd transforms are quarter turns.
            if m["transform"].as_i64().unwrap_or(0) % 2 == 1 {
                std::mem::swap(&mut w, &mut h);
            }
            let frame = Rect { x: m["x"].as_i64()?, y: m["y"].as_i64()?, w, h };
            let edge = |i: usize| m["reserved"][i].as_i64().unwrap_or(0);
            let work_area =
                Rect { x: frame.x + edge(0), y: frame.y + edge(1), w: w - edge(0) - edge(2), h: h - edge(1) - edge(3) };
            Some(Display { id: m["name"].as_str()?.into(), frame, work_area, scale, primary: false })
        })
        .collect();
    if let Some(first) = out.iter_mut().min_by_key(|d| (d.frame.x.abs() + d.frame.y.abs(), d.frame.x)) {
        first.primary = true;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};

    /// A stand-in compositor that answers like the real one and keeps what it was asked.
    fn compositor(lua: bool) -> (tempfile::TempDir, Env, Arc<Mutex<Vec<String>>>) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("hypr/sig")).unwrap();
        let listener = UnixListener::bind(dir.path().join("hypr/sig/.socket.sock")).unwrap();
        let asked = Arc::new(Mutex::new(vec![]));
        let log = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut buffer = [0; 1024];
                let n = stream.read(&mut buffer).unwrap();
                let request = String::from_utf8_lossy(&buffer[..n]).into_owned();
                let me = std::process::id();
                let reply = match request.as_str() {
                "j/clients" => json!([
                    {"address": "0xaa1", "mapped": true, "hidden": false, "at": [10, 20], "size": [300, 200], "workspace": {"name": "1"}, "floating": false,
                     "class": "kitty", "initialClass": "kitty", "title": "~", "pid": 7, "pinned": false, "fullscreen": 1, "focusHistoryID": 2},
                    {"address": "0xaa2", "mapped": true, "hidden": false, "at": [0, 0], "size": [5, 5], "workspace": {"name": "special:magic"}, "floating": true,
                     "class": "firefox", "initialClass": "firefox", "title": "News", "pid": 8, "pinned": true, "fullscreen": 0, "focusHistoryID": 1},
                    {"address": "0xaa3", "mapped": true, "class": "bloodshed", "title": "Bloodshed", "pid": me, "focusHistoryID": 0},
                ]).to_string(),
                "j/cursorpos" => r#"{"x": 640, "y": 360}"#.into(),
                r if r.starts_with("/dispatch") => {
                    log.lock().unwrap().push(request.trim_start_matches("/dispatch ").into());
                    if r.contains("hl.dsp") == lua { "ok".into() } else { "Invalid dispatcher".into() }
                }
                _ => "unknown request".into(),
            };
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        let runtime = dir.path().as_os_str().to_owned();
        let env = Env::from(|name| match name {
            "XDG_RUNTIME_DIR" => Some(runtime.clone()),
            "HYPRLAND_INSTANCE_SIGNATURE" => Some("sig".into()),
            "WAYLAND_DISPLAY" => Some("wayland-1".into()),
            _ => None,
        });
        (dir, env, asked)
    }

    #[test]
    fn windows_come_most_recent_first_without_ours() {
        let (_dir, env, _) = compositor(true);
        let all = windows(&env).unwrap();
        assert_eq!(
            all.iter().map(|w| (w.key.as_str(), w.flags)).collect::<Vec<_>>(),
            [("hypr:0xaa2", flag::MINIMIZED | flag::ON_TOP), ("hypr:0xaa1", 0)]
        );
        assert_eq!(frame(&env, "hypr:0xaa1"), Ok(Rect { x: 10, y: 20, w: 300, h: 200 }));
        assert_eq!(pointer(&env), Ok((640, 360)));
        assert!(frame(&env, "hypr:0xdead").is_err());
        for bad in ["hypr:0x", "hypr:0x1\" })", "x11:12"] {
            assert!(focus(&env, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn moving_leaves_full_screen_and_tiling_first() {
        let to = Rect { x: -5, y: 40, w: 800, h: 600 };
        let (_dir, env, asked) = compositor(true);
        place(&env, "hypr:0xaa1", to).unwrap();
        assert_eq!(
            *asked.lock().unwrap(),
            [
                r#"hl.dsp.window.fullscreen_state({ internal = 0, client = 0, window = "address:0xaa1" })"#,
                r#"hl.dsp.window.float({ action = "on", window = "address:0xaa1" })"#,
                r#"hl.dsp.window.resize({ x = 800, y = 600, window = "address:0xaa1" })"#,
                r#"hl.dsp.window.move({ x = -5, y = 40, window = "address:0xaa1" })"#,
            ]
        );
        let (_dir, env, asked) = compositor(false);
        place(&env, "hypr:0xaa2", to).unwrap();
        let old: Vec<String> = asked.lock().unwrap().iter().filter(|r| !r.contains("hl.")).cloned().collect();
        assert_eq!(old, ["resizewindowpixel exact 800 600,address:0xaa2", "movewindowpixel exact -5 40,address:0xaa2"]);
    }

    #[test]
    fn pinning_does_not_toggle_by_accident() {
        let (_dir, env, asked) = compositor(true);
        set_always_on_top(&env, "hypr:0xaa2", true).unwrap();
        assert!(asked.lock().unwrap().is_empty());
        set_always_on_top(&env, "hypr:0xaa2", false).unwrap();
        assert_eq!(asked.lock().unwrap().len(), 1);
    }

    #[test]
    fn monitors_become_logical() {
        let all = displays_of(&json!([
            {"name": "DP-1", "width": 3840, "height": 2160, "x": 1080, "y": 0, "scale": 1.5, "transform": 0, "reserved": [0, 30, 0, 10]},
            {"name": "HDMI-A-1", "width": 1920, "height": 1080, "x": 0, "y": 0, "scale": 1.0, "transform": 1, "reserved": [0, 0, 0, 0]},
        ]));
        assert_eq!(
            (all[0].frame, all[0].work_area, all[0].primary),
            (Rect { x: 1080, y: 0, w: 2560, h: 1440 }, Rect { x: 1080, y: 30, w: 2560, h: 1400 }, false)
        );
        assert_eq!((all[1].frame, all[1].primary), (Rect { x: 0, y: 0, w: 1080, h: 1920 }, true));
    }
}
