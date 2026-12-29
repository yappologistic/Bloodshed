//! sway, over its IPC socket.

use super::env::Env;
use crate::{Display, Failure, Record, Rect, Result, flag};
use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

const RUN: u32 = 0;
const OUTPUTS: u32 = 3;
const TREE: u32 = 4;

pub struct Sway(UnixStream);

fn broken(e: impl std::fmt::Display) -> Failure {
    Failure::Failed(format!("sway did not answer: {e}"))
}

/// `{"x":…,"y":…,"width":…,"height":…}`, which several desktops use.
pub fn rect(v: &Value) -> Option<Rect> {
    let n = |key: &str| v.get(key).and_then(|n| n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64)));
    Some(Rect { x: n("x")?, y: n("y")?, w: n("width")?, h: n("height")? })
}

fn string<'a>(v: &'a Value, path: &str) -> &'a str {
    v.pointer(path).and_then(Value::as_str).unwrap_or_default()
}

impl Sway {
    pub fn connect(env: &Env) -> Result<Self> {
        let path = env
            .sway
            .as_ref()
            .ok_or_else(|| Failure::Unsupported("SWAYSOCK is not set, so sway cannot be reached.".into()))?;
        let stream = UnixStream::connect(path).map_err(broken)?;
        stream.set_read_timeout(Some(Duration::from_secs(3))).map_err(broken)?;
        Ok(Self(stream))
    }

    fn ask(&mut self, kind: u32, payload: &str) -> Result<Value> {
        let mut message = b"i3-ipc".to_vec();
        message.extend((payload.len() as u32).to_ne_bytes());
        message.extend(kind.to_ne_bytes());
        message.extend(payload.as_bytes());
        self.0.write_all(&message).map_err(broken)?;
        let mut head = [0; 14];
        self.0.read_exact(&mut head).map_err(broken)?;
        let length = u32::from_ne_bytes([head[6], head[7], head[8], head[9]]);
        let mut body = Vec::new();
        (&mut self.0).take(length.into()).read_to_end(&mut body).map_err(broken)?;
        serde_json::from_slice(&body).map_err(broken)
    }

    fn run(&mut self, command: &str) -> Result<()> {
        let reply = self.ask(RUN, command)?;
        match reply.as_array().into_iter().flatten().find(|r| r["success"] != true) {
            Some(bad) if string(bad, "/error").contains("No matching node") => {
                Err(Failure::Failed("That window has been closed.".into()))
            }
            Some(bad) => Err(Failure::Failed(format!("sway refused: {}", string(bad, "/error")))),
            None => Ok(()),
        }
    }

    pub fn exit(&mut self) -> Result<()> {
        self.run("exit")
    }

    pub fn windows(&mut self) -> Result<Vec<Record>> {
        let me = std::process::id();
        let tree = self.ask(TREE, "")?;
        let all = leaves(&tree);
        let count = all.len() as u64;
        Ok(all
            .into_iter()
            .filter(|w| w.pid != Some(me))
            .enumerate()
            .map(|(i, w)| record(&w, count - i as u64))
            .collect())
    }

    /// The focused window, and whether it is one of ours.
    pub fn active(&mut self) -> Result<Option<(Record, bool)>> {
        let tree = self.ask(TREE, "")?;
        let found = leaves(&tree).into_iter().find(|w| w.node["focused"] == true);
        Ok(found.map(|w| (record(&w, 1), w.pid == Some(std::process::id()))))
    }

    pub fn frame(&mut self, key: &str) -> Result<Rect> {
        let id = parse(key)?;
        let tree = self.ask(TREE, "")?;
        leaves(&tree)
            .iter()
            .find(|w| w.node["id"] == id)
            .and_then(|w| outer(w.node))
            .ok_or_else(|| Failure::Failed("That window has been closed.".into()))
    }

    pub fn focus(&mut self, key: &str) -> Result<()> {
        let id = parse(key)?;
        self.run(&format!("[con_id={id}] focus"))
    }

    /// Tiled windows have no place of their own, so moving one takes it out of the tiling.
    pub fn place(&mut self, key: &str, to: Rect) -> Result<()> {
        let id = parse(key)?;
        self.run(&format!("[con_id={id}] fullscreen disable, floating enable"))?;
        // A window that was tiled first answers with the size it likes, which undoes ours if it
        // comes late. So look, and ask again.
        for _ in 0..3 {
            self.run(&format!(
                "[con_id={id}] resize set width {} px height {} px, move absolute position {} px {} px",
                to.w.max(1),
                to.h.max(1),
                to.x,
                to.y,
            ))?;
            std::thread::sleep(Duration::from_millis(60));
            if self.frame(key)? == to {
                break;
            }
        }
        Ok(())
    }

    pub fn displays(&mut self) -> Result<Vec<Display>> {
        let outputs = self.ask(OUTPUTS, "")?;
        let tree = self.ask(TREE, "")?;
        Ok(displays(&outputs, &tree))
    }
}

fn parse(key: &str) -> Result<i64> {
    key.strip_prefix("sway:")
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| Failure::Failed("That window has been closed.".into()))
}

struct Leaf<'a> {
    node: &'a Value,
    pid: Option<u32>,
    hidden: bool,
    floating: bool,
}

fn outer(node: &Value) -> Option<Rect> {
    let mut r = rect(&node["rect"])?;
    if let Some(bar) = rect(&node["deco_rect"]).filter(|b| b.h > 0) {
        r.y -= bar.h;
        r.h += bar.h;
    }
    Some(r)
}

/// Every window, most recently used first as far as the tree tells: each container lists its
/// children in focus order.
fn leaves(tree: &Value) -> Vec<Leaf<'_>> {
    fn walk<'a>(node: &'a Value, hidden: bool, floating: bool, out: &mut Vec<Leaf<'a>>) {
        let children = || {
            ["nodes", "floating_nodes"]
                .into_iter()
                .flat_map(|k| node[k].as_array().into_iter().flatten().map(move |n| (n, k == "floating_nodes")))
        };
        if node["pid"].is_u64() && children().next().is_none() {
            out.push(Leaf { node, pid: node["pid"].as_u64().map(|p| p as u32), hidden, floating });
            return;
        }
        let hidden = hidden || string(node, "/name") == "__i3_scratch";
        let order: Vec<i64> = node["focus"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
        let mut sorted: Vec<_> = children().collect();
        sorted.sort_by_key(|(n, _)| order.iter().position(|id| n["id"] == *id).unwrap_or(usize::MAX));
        for (child, above) in sorted {
            walk(child, hidden, floating || above, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, false, false, &mut out);
    out
}

fn record(leaf: &Leaf<'_>, stamp: u64) -> Record {
    let node = leaf.node;
    let app = [string(node, "/app_id"), string(node, "/window_properties/class")]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let title = string(node, "/name");
    let mut flags = 0;
    if node["focused"] == true {
        flags |= flag::ACTIVE;
    }
    if leaf.hidden {
        flags |= flag::MINIMIZED;
    }
    if leaf.floating {
        flags |= flag::ON_TOP;
    }
    Record {
        key: format!("sway:{}", node["id"]),
        title: if title.is_empty() { app } else { title }.into(),
        subtitle: app.into(),
        keywords: app.into(),
        icon: app.into(),
        stamp,
        flags,
    }
}

fn displays(outputs: &Value, tree: &Value) -> Vec<Display> {
    let mut out: Vec<Display> = outputs
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["active"] == true)
        .filter_map(|o| {
            let (id, frame) = (string(o, "/name").to_owned(), rect(&o["rect"])?);
            // A workspace covers what the bars leave free, minus the gaps around it.
            let shown = tree["nodes"]
                .as_array()?
                .iter()
                .find(|n| n["name"] == *id)
                .and_then(|n| n["nodes"].as_array()?.iter().find(|w| w["name"] == o["current_workspace"]))
                .and_then(|w| rect(&w["rect"]))
                .filter(|r| r.w > 0 && r.h > 0);
            Some(Display {
                id,
                frame,
                work_area: shown.unwrap_or(frame),
                scale: o["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0),
                primary: o["primary"] == true,
            })
        })
        .collect();
    // sway has no primary output. The one at the origin comes closest.
    if !out.iter().any(|d| d.primary)
        && let Some(first) = out.iter_mut().min_by_key(|d| (d.frame.x.abs() + d.frame.y.abs(), d.frame.x))
    {
        first.primary = true;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_tree_is_read_in_focus_order() {
        let window = |id: i64, app: &str, focused: bool| {
            json!({"id": id, "name": format!("{app} title"), "app_id": app, "pid": 900 + id, "focused": focused,
            "rect": {"x": 10, "y": 30, "width": 200, "height": 100}, "deco_rect": {"x": 0, "y": 0, "width": 200, "height": 20}, "nodes": [], "floating_nodes": []})
        };
        let tree = json!({"id": 1, "focus": [3, 2], "nodes": [
            {"id": 2, "name": "__i3", "focus": [], "nodes": [{"id": 9, "name": "__i3_scratch", "focus": [], "nodes": [], "floating_nodes": [window(5, "notes", false)]}]},
            {"id": 3, "name": "DP-1", "focus": [4], "nodes": [{"id": 4, "name": "1", "focus": [7, 6], "nodes": [window(6, "foot", false)], "floating_nodes": [window(7, "calc", true)]}]},
        ]});
        let all = leaves(&tree);
        let seen: Vec<_> = all
            .iter()
            .map(|w| {
                let r = record(w, 0);
                (r.key, r.flags)
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("sway:7".into(), flag::ACTIVE | flag::ON_TOP),
                ("sway:6".into(), 0),
                ("sway:5".into(), flag::MINIMIZED | flag::ON_TOP)
            ]
        );
        assert_eq!(outer(all[1].node), Some(Rect { x: 10, y: 10, w: 200, h: 120 }));
    }
}
