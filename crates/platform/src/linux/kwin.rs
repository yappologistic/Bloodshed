//! KWin on Wayland. Its D-Bus interface has no window calls, but it runs scripts for anyone in the
//! session, and a script can call back with what it found.

use super::dbus::{Bus, Method, connect, next_within, on};
use super::env::Env;
use super::sway::rect;
use crate::{Display, Failure, Record, Rect, Result, flag};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use zbus::{MessageStream, block_on, message::Type};

const SCRIPT: &str = include_str!("kwin.js");
const SERVICE: &str = "org.kde.KWin";
const SCRIPTING: &str = "org.kde.kwin.Scripting";

fn ask(env: &Env, mut question: Value) -> Result<Value> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = format!("bloodshed-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let folder = env.runtime.as_ref().filter(|d| d.is_dir()).unwrap_or(&env.cache);
    let path = folder.join(format!("{name}.js"));
    block_on(async {
        let bus = connect(Bus::Session, Duration::from_secs(3)).await?;
        question["to"] = bus.unique_name().map(|n| n.as_str()).unwrap_or_default().into();
        std::fs::write(&path, SCRIPT.replacen("ASK", &question.to_string(), 1))
            .map_err(|e| Failure::Failed(format!("Could not write to {}: {e}", folder.display())))?;
        let mut calls = MessageStream::from(&bus);
        let result = async {
            let scripting = |method| Method(SERVICE, "/Scripting", SCRIPTING, method);
            let loaded = on(&bus, scripting("loadScript"), &(path.to_string_lossy().as_ref(), name.as_str())).await?;
            let id: i32 = loaded.body().deserialize().map_err(|e| Failure::Failed(e.to_string()))?;
            // Plasma 6 and Plasma 5 put the script at different places.
            let run = |path: String| {
                let bus = bus.clone();
                async move { on(&bus, Method(SERVICE, &path, "org.kde.kwin.Script", "run"), &()).await }
            };
            if run(format!("/Scripting/Script{id}")).await.is_err() {
                run(format!("/{id}")).await?;
            }
            while let Some(message) = next_within(&mut calls, Duration::from_secs(3)).await {
                if message.message_type() != Type::MethodCall
                    || message.header().member().map(|m| m.as_str()) != Some("Answer")
                {
                    continue;
                }
                _ = bus.reply(&message.header(), &()).await;
                let text: String = message.body().deserialize().map_err(|e| Failure::Failed(e.to_string()))?;
                return serde_json::from_str::<Value>(&text).map_err(|e| Failure::Failed(e.to_string()));
            }
            Err(Failure::Failed("KWin did not answer.".into()))
        }
        .await;
        _ = std::fs::remove_file(&path);
        _ = on(&bus, Method(SERVICE, "/Scripting", SCRIPTING, "unloadScript"), &(name.as_str(),)).await;
        result
    })
    .and_then(|answer| match answer["error"].as_str() {
        Some("gone") => Err(Failure::Failed("That window has been closed.".into())),
        Some(e) => Err(Failure::Failed(format!("KWin refused: {e}"))),
        None => Ok(answer),
    })
}

fn id(key: &str) -> Result<&str> {
    key.strip_prefix("kwin:").ok_or_else(|| Failure::Failed("That window has been closed.".into()))
}

fn record(w: &Value) -> Record {
    let text = |key: &str| w[key].as_str().unwrap_or_default().to_owned();
    let app = text("app");
    let mut flags = 0;
    for (key, bit) in [("active", flag::ACTIVE), ("minimized", flag::MINIMIZED), ("above", flag::ON_TOP)] {
        if w[key] == true {
            flags |= bit;
        }
    }
    let title = text("title");
    Record {
        key: format!("kwin:{}", text("id")),
        title: if title.is_empty() { app.clone() } else { title },
        keywords: format!("{app} {}", text("name")),
        icon: app.clone(),
        subtitle: app,
        stamp: w["place"].as_u64().unwrap_or(0),
        flags,
    }
}

fn is_me(w: &Value) -> bool {
    w["pid"].as_u64() == Some(std::process::id().into())
}

fn all(env: &Env) -> Result<Vec<Value>> {
    Ok(ask(env, json!({"what": "windows"}))?.as_array().cloned().unwrap_or_default())
}

/// Plasma 5 tells scripts no stacking order, only which window is active. That one goes first.
pub fn windows(env: &Env) -> Result<Vec<Record>> {
    let mut out: Vec<Record> = all(env)?.iter().rev().filter(|w| !is_me(w)).map(record).collect();
    out.sort_by_key(|w| w.flags & flag::ACTIVE == 0);
    Ok(out)
}

pub fn active(env: &Env) -> Result<Option<(Record, bool)>> {
    Ok(all(env)?.iter().find(|w| w["active"] == true).map(|w| (record(w), is_me(w))))
}

pub fn frame(env: &Env, key: &str) -> Result<Rect> {
    let id = id(key)?;
    all(env)?
        .iter()
        .find(|w| w["id"] == id)
        .and_then(|w| rect(&w["frame"]))
        .ok_or_else(|| Failure::Failed("That window has been closed.".into()))
}

pub fn focus(env: &Env, key: &str) -> Result<()> {
    ask(env, json!({"what": "focus", "window": id(key)?})).map(drop)
}

pub fn set_always_on_top(env: &Env, key: &str, on: bool) -> Result<()> {
    ask(env, json!({"what": "above", "window": id(key)?, "on": on})).map(drop)
}

pub fn place(env: &Env, key: &str, to: Rect) -> Result<()> {
    ask(env, json!({"what": "place", "window": id(key)?, "x": to.x, "y": to.y, "w": to.w.max(1), "h": to.h.max(1)}))
        .map(drop)
}

pub fn pointer(env: &Env) -> Result<(i64, i64)> {
    let at = ask(env, json!({"what": "pointer"}))?;
    let n = |key: &str| at[key].as_f64().map(|v| v.round() as i64);
    n("x").zip(n("y")).ok_or_else(|| Failure::Failed("KWin did not say where the pointer is.".into()))
}

pub fn displays(env: &Env) -> Result<Vec<Display>> {
    let mut out: Vec<Display> = ask(env, json!({"what": "displays"}))?
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let frame = rect(&d["frame"])?;
            Some(Display {
                id: d["id"].as_str()?.into(),
                frame,
                work_area: rect(&d["work"]).unwrap_or(frame),
                scale: d["scale"].as_f64().unwrap_or(1.0),
                primary: false,
            })
        })
        .collect();
    if let Some(first) = out.first_mut() {
        first.primary = true;
    }
    Ok(out)
}
