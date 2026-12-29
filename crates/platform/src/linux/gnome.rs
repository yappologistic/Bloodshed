//! GNOME on Wayland. Monitors come from Mutter. Other apps' windows are closed to everyone except
//! Shell extensions; if the user has "Window Calls" installed, it does the work.

use super::dbus::{Bus, Method, call};
use super::env::Env;
use super::sway::rect;
use crate::{Display, Failure, Record, Rect, Result, flag};
use serde::ser::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use zbus::{DynamicType, OwnedVariant};

fn extension<B: Serialize + DynamicType>(method: &str, body: &B) -> Result<zbus::Message> {
    let method =
        Method("org.gnome.Shell", "/org/gnome/Shell/Extensions/Windows", "org.gnome.Shell.Extensions.Windows", method);
    call(Bus::Session, method, body).map_err(|e| match e {
        Failure::Unsupported(_) => Failure::Unsupported(
            "GNOME on Wayland does not let apps see or move other windows. Installing the GNOME extension \"Window Calls\" allows it.".into(),
        ),
        e => e,
    })
}

fn json<B: Serialize + DynamicType>(method: &str, body: &B) -> Result<Value> {
    let text: String = extension(method, body)?.body().deserialize().map_err(|e| Failure::Failed(e.to_string()))?;
    serde_json::from_str(&text).map_err(|e| Failure::Failed(format!("GNOME answered with something unexpected: {e}")))
}

fn id(key: &str) -> Result<u32> {
    key.strip_prefix("gnome:")
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| Failure::Failed("That window has been closed.".into()))
}

fn all() -> Result<Vec<Value>> {
    Ok(json("List", &())?.as_array().cloned().unwrap_or_default())
}

fn is_me(w: &Value) -> bool {
    w["pid"].as_u64() == Some(std::process::id().into())
}

fn record(w: &Value, stamp: u64) -> Record {
    let text = |key: &str| w[key].as_str().unwrap_or_default().to_owned();
    let class = text("wm_class");
    let title = text("title");
    Record {
        key: format!("gnome:{}", w["id"]),
        title: if title.is_empty() { class.clone() } else { title },
        keywords: format!("{class} {}", text("wm_class_instance")),
        icon: class.clone(),
        subtitle: class,
        stamp,
        flags: if w["focus"] == true { flag::ACTIVE } else { 0 },
    }
}

/// The extension lists windows in stacking order, back to front. Type 0 is an ordinary window.
pub fn windows() -> Result<Vec<Record>> {
    Ok(all()?
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, w)| !is_me(w) && w["window_type"].as_i64().unwrap_or(0) == 0)
        .map(|(i, w)| record(w, i as u64 + 1))
        .collect())
}

pub fn active() -> Result<Option<(Record, bool)>> {
    Ok(all()?.iter().find(|w| w["focus"] == true).map(|w| (record(w, 1), is_me(w))))
}

pub fn frame(key: &str) -> Result<Rect> {
    rect(&json("Details", &(id(key)?,))?).ok_or_else(|| Failure::Failed("That window has been closed.".into()))
}

pub fn focus(key: &str) -> Result<()> {
    extension("Activate", &(id(key)?,)).map(drop)
}

pub fn place(key: &str, to: Rect) -> Result<()> {
    let id = id(key)?;
    extension("Unmaximize", &(id,))?;
    extension("MoveResize", &(id, to.x as i32, to.y as i32, to.w.max(1) as u32, to.h.max(1) as u32)).map(drop)
}

pub fn set_always_on_top(key: &str, on: bool) -> Result<()> {
    extension(if on { "MakeAbove" } else { "UnmakeAbove" }, &(id(key)?,)).map(drop)
}

type Id = (String, String, String, String);
type Properties = HashMap<String, OwnedVariant>;
type Mode = (String, i32, i32, f64, f64, Vec<f64>, Properties);
type Monitor = (Id, Vec<Mode>, Properties);
type Logical = (i32, i32, f64, u32, bool, Vec<Id>, Properties);
type State = (u32, Vec<Monitor>, Vec<Logical>, Properties);

pub fn displays(env: &Env) -> Result<Vec<Display>> {
    let method = Method(
        "org.gnome.Mutter.DisplayConfig",
        "/org/gnome/Mutter/DisplayConfig",
        "org.gnome.Mutter.DisplayConfig",
        "GetCurrentState",
    );
    let state: State =
        call(Bus::Session, method, &())?.body().deserialize().map_err(|e| Failure::Failed(e.to_string()))?;
    let mut out = displays_of(&state);
    // Work areas are private to the shell too, but it tells X11 apps. That helps where both count alike,
    // which the same frame shows.
    if std::env::var_os("DISPLAY").is_some() && !env.desktops.is_empty() {
        for known in super::x11::displays().unwrap_or_default() {
            if let Some(d) = out.iter_mut().find(|d| d.frame == known.frame) {
                d.work_area = known.work_area;
            }
        }
    }
    Ok(out)
}

fn displays_of((_, monitors, logical, properties): &State) -> Vec<Display> {
    // Mode 2 lays monitors out in physical pixels instead of scaled ones.
    let physical = properties.get("layout-mode").and_then(|v| v.downcast_ref::<u32>().ok()) == Some(2);
    logical
        .iter()
        .filter_map(|(x, y, scale, transform, primary, parts, _)| {
            let first = parts.first()?;
            let current = |m: &&Mode| m.6.get("is-current").and_then(|v| v.downcast_ref::<bool>().ok()) == Some(true);
            let mode = monitors.iter().find(|m| m.0 == *first)?.1.iter().find(current)?;
            let factor = if physical { 1.0 } else { *scale };
            let size = |v: i32| (f64::from(v) / factor).round() as i64;
            let (mut w, mut h) = (size(mode.1), size(mode.2));
            if transform % 2 == 1 {
                std::mem::swap(&mut w, &mut h);
            }
            let frame = Rect { x: (*x).into(), y: (*y).into(), w, h };
            Some(Display {
                id: first.0.clone(),
                frame,
                work_area: frame,
                scale: *scale,
                unit: if physical { *scale } else { 1.0 },
                primary: *primary,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::Variant;

    #[test]
    fn mutters_monitors_become_displays() {
        let yes =
            |key: &str| Properties::from([(key.to_owned(), OwnedVariant::try_from(Variant::from(true)).unwrap())]);
        let id = |c: &str| (c.to_owned(), "ACM".to_owned(), "Slate".to_owned(), "0".to_owned());
        let mut state: State = (
            1,
            vec![
                (
                    id("eDP-1"),
                    vec![
                        ("a".into(), 1024, 768, 60.0, 1.0, vec![], Properties::new()),
                        ("b".into(), 2880, 1800, 60.0, 2.0, vec![], yes("is-current")),
                    ],
                    Properties::new(),
                ),
                (id("DP-2"), vec![("c".into(), 1920, 1080, 60.0, 1.0, vec![], yes("is-current"))], Properties::new()),
            ],
            vec![
                (0, 0, 2.0, 0, true, vec![id("eDP-1")], Properties::new()),
                (1440, 0, 1.0, 1, false, vec![id("DP-2")], Properties::new()),
            ],
            Properties::new(),
        );
        let all = displays_of(&state);
        assert_eq!((all[0].frame, all[0].scale, all[0].primary), (Rect { x: 0, y: 0, w: 1440, h: 900 }, 2.0, true));
        assert_eq!((all[1].id.as_str(), all[1].frame), ("DP-2", Rect { x: 1440, y: 0, w: 1080, h: 1920 }));
        assert_eq!((all[0].unit, all[1].unit), (1.0, 1.0));

        // Without fractional scaling the same screen counts every pixel, and our window covers more.
        let mode = OwnedVariant::try_from(Variant::from(2u32)).unwrap();
        state.3.insert("layout-mode".into(), mode);
        let all = displays_of(&state);
        assert_eq!((all[0].frame, all[0].scale, all[0].unit), (Rect { x: 0, y: 0, w: 2880, h: 1800 }, 2.0, 2.0));
    }
}
