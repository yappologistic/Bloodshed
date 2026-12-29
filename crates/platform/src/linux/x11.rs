//! X11: windows through EWMH, monitors through RandR, the paste shortcut through XTEST.
//!
//! Each call opens its own connection, which takes well under a millisecond on a local socket and
//! leaves nothing behind that could wake the hidden app.

pub mod hotkey;

use super::limit::{Alarm, hang_up, reach};
use crate::shared::{Edges, beside_panels, hang, meet, outside};
use crate::{Bitmap, Display, Failure, Record, Rect, Result, flag};
use std::path::Path;
use std::time::{Duration, Instant};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::{self, Atom, AtomEnum, ConnectionExt, Window};
use x11rb::protocol::{randr, screensaver, xtest};
use x11rb::reexports::x11rb_protocol::parse_display::{ConnectAddress, parse_display};
use x11rb::reexports::x11rb_protocol::xauth::get_auth;
use x11rb::rust_connection::{DefaultStream, RustConnection};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW, _NET_CLIENT_LIST, _NET_CLIENT_LIST_STACKING, _NET_CLOSE_WINDOW, _NET_FRAME_EXTENTS,
        _NET_MOVERESIZE_WINDOW, _NET_SUPPORTED, _NET_WM_NAME, _NET_WM_PID, _NET_WM_STATE, _NET_WM_STATE_ABOVE,
        _NET_WM_STATE_FULLSCREEN, _NET_WM_STATE_HIDDEN, _NET_WM_STATE_MAXIMIZED_HORZ, _NET_WM_STATE_MAXIMIZED_VERT,
        _NET_WM_STATE_SKIP_TASKBAR, _NET_WM_STRUT, _NET_WM_STRUT_PARTIAL, _NET_WM_WINDOW_TYPE, _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DOCK, _NET_WM_WINDOW_TYPE_NOTIFICATION, _NET_WM_WINDOW_TYPE_SPLASH, _NET_WORKAREA, _GTK_FRAME_EXTENTS,
        _GTK_WORKAREAS_D0, _NET_CURRENT_DESKTOP, UTF8_STRING,
    }
}

fn broken(e: impl std::fmt::Display) -> Failure {
    Failure::Failed(format!("The X server did not answer: {e}"))
}
fn gone() -> Failure {
    Failure::Failed("That window has been closed.".into())
}

/// Whether there is an X server that lets us in.
pub fn answers() -> bool {
    X::open().is_ok()
}

struct X {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
    /// Off for a connection that is there to wait.
    _alarm: Option<Alarm>,
}

/// As `x11rb::connect` does it, but no server can keep us waiting.
fn dial() -> std::result::Result<(RustConnection, Window, Alarm), Box<dyn std::error::Error>> {
    let display = parse_display(None)?;
    let mut failed = None;
    for address in display.connect_instruction() {
        let reached = match &address {
            ConnectAddress::Socket(path) => {
                reach(Path::new(path)).and_then(|(stream, alarm)| Ok((DefaultStream::from_unix_stream(stream)?, alarm)))
            }
            // Here the network gives up by itself.
            _ => DefaultStream::connect(&address).and_then(|found| {
                let alarm = hang_up(&found.0)?;
                Ok((found, alarm))
            }),
        };
        match reached {
            Ok(((stream, (family, address)), alarm)) => {
                let (name, data) = get_auth(family, &address, display.display).ok().flatten().unwrap_or_default();
                let screen = display.screen.into();
                let conn = RustConnection::connect_to_stream_with_auth_info(stream, screen, name, data)?;
                let root = conn.setup().roots[screen].root;
                return Ok((conn, root, alarm));
            }
            // The first way is the usual one, so its reason is the useful one.
            Err(e) => _ = failed.get_or_insert(e),
        }
    }
    Err(failed.map_or("DISPLAY names no server".into(), Into::into))
}

impl X {
    fn open() -> Result<Self> {
        let (conn, root, alarm) = dial().map_err(|e| Failure::Failed(format!("Could not reach the X server: {e}")))?;
        let atoms = Atoms::new(&conn).map_err(broken)?.reply().map_err(broken)?;
        Ok(Self { conn, root, atoms, _alarm: Some(alarm) })
    }

    fn numbers(&self, window: Window, property: Atom) -> Vec<u32> {
        let reply = self
            .conn
            .get_property(false, window, property, AtomEnum::ANY, 0, 1 << 16)
            .ok()
            .and_then(|c| c.reply().ok());
        reply.and_then(|r| r.value32().map(Iterator::collect)).unwrap_or_default()
    }

    /// A window manager that follows the specification is running and knows this message.
    fn supports(&self, atom: Atom) -> Result<()> {
        if self.numbers(self.root, self.atoms._NET_SUPPORTED).contains(&atom) {
            return Ok(());
        }
        Err(Failure::Unsupported("Your window manager does not let other apps control windows.".into()))
    }

    fn tell(&self, window: Window, message: Atom, data: [u32; 5]) -> Result<()> {
        let event = xproto::ClientMessageEvent::new(32, window, message, data);
        let mask = xproto::EventMask::SUBSTRUCTURE_REDIRECT | xproto::EventMask::SUBSTRUCTURE_NOTIFY;
        self.conn.send_event(false, self.root, mask, event).map_err(broken)?.check().map_err(broken)
    }

    /// 1 adds and 0 removes; two states can go in one message. Source 2 speaks for the user.
    fn set_state(&self, window: Window, on: bool, one: Atom, two: Atom) -> Result<()> {
        self.tell(window, self.atoms._NET_WM_STATE, [on.into(), one, two, 2, 0])
    }

    fn describe(&self, windows: &[Window]) -> Vec<Seen> {
        let a = &self.atoms;
        // Ask for everything at once, then read the answers: one round trip for the whole list.
        let ask = |w: Window, p: Atom| self.conn.get_property(false, w, p, AtomEnum::ANY, 0, 1024);
        let questions: Vec<_> = windows
            .iter()
            .map(|&w| {
                [
                    a._NET_WM_NAME,
                    AtomEnum::WM_NAME.into(),
                    AtomEnum::WM_CLASS.into(),
                    a._NET_WM_STATE,
                    a._NET_WM_WINDOW_TYPE,
                    a._NET_WM_PID,
                ]
                .map(|p| ask(w, p))
            })
            .collect();
        windows
            .iter()
            .zip(questions)
            .filter_map(|(&window, question)| {
                // A window that closed in the meantime answers with an error and drops out here.
                let [name, old_name, class, state, kind, pid] = question.map(|q| q.ok()?.reply().ok());
                let atoms = |r: Option<xproto::GetPropertyReply>| {
                    r.and_then(|r| r.value32().map(Iterator::collect::<Vec<_>>)).unwrap_or_default()
                };
                let class = class?;
                let mut class = class.value.split(|b| *b == 0).map(|b| String::from_utf8_lossy(b).into_owned());
                let title =
                    [name, old_name].into_iter().flatten().map(text).find(|t| !t.is_empty()).unwrap_or_default();
                Some(Seen {
                    window,
                    title,
                    instance: class.next().unwrap_or_default(),
                    class: class.next().unwrap_or_default(),
                    state: atoms(state),
                    kind: atoms(kind),
                    pid: atoms(pid).first().copied(),
                })
            })
            .collect()
    }

    fn active(&self) -> Option<Window> {
        self.numbers(self.root, self.atoms._NET_ACTIVE_WINDOW).first().copied().filter(|w| *w != 0)
    }

    fn stack(&self) -> Vec<Window> {
        let stack = self.numbers(self.root, self.atoms._NET_CLIENT_LIST_STACKING);
        if stack.is_empty() { self.numbers(self.root, self.atoms._NET_CLIENT_LIST) } else { stack }
    }

    fn record(&self, seen: Seen, place: usize, active: Option<Window>) -> Record {
        let a = &self.atoms;
        let mut flags = 0;
        for (on, bit) in [
            (active == Some(seen.window), flag::ACTIVE),
            (seen.state.contains(&a._NET_WM_STATE_HIDDEN), flag::MINIMIZED),
            (seen.state.contains(&a._NET_WM_STATE_ABOVE), flag::ON_TOP),
        ] {
            if on {
                flags |= bit;
            }
        }
        Record {
            key: format!("x11:{:x}", seen.window),
            title: if seen.title.is_empty() { seen.class.clone() } else { seen.title },
            keywords: format!("{} {}", seen.class, seen.instance),
            icon: seen.instance,
            subtitle: seen.class,
            stamp: place as u64 + 1,
            flags,
        }
    }

    fn client(&self, window: Window) -> Result<Rect> {
        let size = self.conn.get_geometry(window).map_err(broken)?.reply().map_err(|_| gone())?;
        let at =
            self.conn.translate_coordinates(window, self.root, 0, 0).map_err(broken)?.reply().map_err(|_| gone())?;
        Ok(Rect { x: at.dst_x.into(), y: at.dst_y.into(), w: size.width.into(), h: size.height.into() })
    }

    /// What the frame adds outside the client area, and what an invisible shadow takes up inside it.
    fn edges(&self, window: Window) -> (Edges, Edges) {
        let of = |atom| match self.numbers(window, atom)[..] {
            [left, right, top, bottom] => {
                Edges { left: left.into(), right: right.into(), top: top.into(), bottom: bottom.into() }
            }
            _ => Edges::default(),
        };
        (of(self.atoms._NET_FRAME_EXTENTS), of(self.atoms._GTK_FRAME_EXTENTS))
    }

    fn frame(&self, window: Window) -> Result<Rect> {
        let (frame, shadow) = self.edges(window);
        Ok(shadow.within(frame.around(self.client(window)?)))
    }

    /// Asks once for the visible frame to be `to`.
    fn put(&self, window: Window, to: Rect) -> Result<()> {
        let (frame, shadow) = self.edges(window);
        let (corner, client) = (shadow.around(to), frame.within(shadow.around(to)));
        let size = |v: i64| v.clamp(1, 32_767) as u32;
        // Gravity 1 places the frame's top left corner; then x, y, width and height are given.
        let what = 1 | 0xf << 8 | 2 << 12;
        let data = [what, corner.x as i32 as u32, corner.y as i32 as u32, size(client.w), size(client.h)];
        self.tell(window, self.atoms._NET_MOVERESIZE_WINDOW, data)
    }

    fn focus(&self) -> Result<Window> {
        Ok(self.conn.get_input_focus().map_err(broken)?.reply().map_err(broken)?.focus)
    }

    fn hold_keyboard(&self) -> Result<xproto::GrabStatus> {
        let (others, keys) = (xproto::GrabMode::ASYNC, xproto::GrabMode::SYNC);
        let asked = self.conn.grab_keyboard(false, self.root, x11rb::CURRENT_TIME, others, keys).map_err(broken)?;
        Ok(asked.reply().map_err(broken)?.status)
    }

    fn until(&self, limit: Duration, mut done: impl FnMut() -> bool) -> bool {
        let began = Instant::now();
        loop {
            if done() {
                return true;
            }
            if began.elapsed() > limit {
                return false;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}

struct Seen {
    window: Window,
    title: String,
    instance: String,
    class: String,
    state: Vec<Atom>,
    kind: Vec<Atom>,
    pid: Option<u32>,
}

fn text(reply: xproto::GetPropertyReply) -> String {
    let bytes = reply.value.split(|b| *b == 0).next().unwrap_or_default();
    // The old property is Latin-1 unless it says otherwise.
    if reply.type_ == u32::from(AtomEnum::STRING) && std::str::from_utf8(bytes).is_err() {
        return bytes.iter().map(|b| *b as char).collect();
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn parse(key: &str) -> Result<Window> {
    key.strip_prefix("x11:").and_then(|id| Window::from_str_radix(id, 16).ok()).ok_or_else(gone)
}

/// Front window first. Leaves out panels, desktops and our own windows.
pub fn windows() -> Result<Vec<Record>> {
    let x = X::open()?;
    x.supports(x.atoms._NET_CLIENT_LIST)?;
    let (a, active) = (&x.atoms, x.active());
    let skipped = [
        a._NET_WM_WINDOW_TYPE_DESKTOP,
        a._NET_WM_WINDOW_TYPE_DOCK,
        a._NET_WM_WINDOW_TYPE_NOTIFICATION,
        a._NET_WM_WINDOW_TYPE_SPLASH,
    ];
    let mut out: Vec<Record> = x
        .describe(&x.stack())
        .into_iter()
        .enumerate()
        .filter(|(_, seen)| {
            seen.pid != Some(std::process::id())
                && !seen.state.contains(&a._NET_WM_STATE_SKIP_TASKBAR)
                && !seen.kind.iter().any(|k| skipped.contains(k))
        })
        .map(|(place, seen)| x.record(seen, place, active))
        .collect();
    out.reverse();
    Ok(out)
}

pub fn active_window() -> Result<Option<Record>> {
    let x = X::open()?;
    x.supports(x.atoms._NET_ACTIVE_WINDOW)?;
    let Some(window) = x.active() else { return Ok(None) };
    let place = x.stack().iter().position(|w| *w == window).unwrap_or(0);
    Ok(x.describe(&[window]).pop().map(|seen| x.record(seen, place, Some(window))))
}

pub fn window_frame(key: &str) -> Result<Rect> {
    X::open()?.frame(parse(key)?)
}

pub fn focus(key: &str) -> Result<()> {
    let (x, window) = (X::open()?, parse(key)?);
    x.supports(x.atoms._NET_ACTIVE_WINDOW)?;
    x.client(window)?;
    x.tell(window, x.atoms._NET_ACTIVE_WINDOW, [2, x11rb::CURRENT_TIME, 0, 0, 0])
}

/// Puts the window we are opening where it belongs and gives it the keyboard. A window manager
/// places a new window as it likes and does not focus one that does not ask, and it listens only
/// once the window is mapped.
///
/// Until then the server keeps what is typed, and hands it to whoever has the focus at the end.
pub fn welcome(top: Option<f64>) -> Result<()> {
    let (x, me) = (X::open()?, std::process::id());
    let ours = || x.describe(&x.stack()).into_iter().rev().find(|seen| seen.pid == Some(me)).map(|seen| seen.window);
    let focused = |window| x.active() == Some(window) && x.focus().is_ok_and(|focus| focus == window);
    let (began, mut held, mut window, mut place) = (Instant::now(), false, None, None::<Display>);
    x.until(Duration::from_secs(2), || {
        if window.is_some_and(focused) {
            return true;
        }
        // It stands still for the whole desktop, so not for long, even if no window ever comes.
        if began.elapsed() > Duration::from_millis(500) {
            if std::mem::take(&mut held) {
                _ = x.conn.ungrab_keyboard(x11rb::CURRENT_TIME).map(|sent| sent.check());
            }
        } else if !held {
            // The key that called us keeps the keyboard until it is let go.
            held = x.hold_keyboard().is_ok_and(|status| status == xproto::GrabStatus::SUCCESS);
        }
        let now = ours();
        if window.is_some() && now != window {
            return true; // Hidden again: nothing is left to do.
        }
        let Some(found) = now else {
            place = place.take().or_else(|| at_pointer().ok());
            return false;
        };
        if window.replace(found).is_none()
            && let Some(top) = top
            && let (Some(display), Ok(size)) = (place.take().or_else(|| at_pointer().ok()), x.frame(found))
        {
            _ = x.put(found, hang(display.work_area, size, (top * display.scale).round() as i64));
        }
        x.tell(found, x.atoms._NET_ACTIVE_WINDOW, [2, x11rb::CURRENT_TIME, 0, 0, 0]).is_err()
    });
    // Closing the connection lets the keyboard go, whatever happened.
    Ok(())
}

/// Moves the window of ours that opens next, `to` in size, to `to`, unless it is there already.
pub fn place_next(to: Rect) -> Result<()> {
    let (x, me) = (X::open()?, std::process::id());
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(3) {
        let ours = x.describe(&x.stack()).into_iter().filter(|seen| seen.pid == Some(me)).map(|seen| seen.window);
        for window in ours {
            // It may be gone by now, and then it is not the one.
            match x.frame(window) {
                Ok(now) if now == to => return Ok(()),
                Ok(now) if (now.w, now.h) == (to.w, to.h) => return x.put(window, to),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    Ok(())
}

/// The display the pointer is on.
fn at_pointer() -> Result<Display> {
    let ((x, y), all) = (pointer()?, crate::shared::arrange(displays()?)?);
    let on = |d: &&Display| meet(d.frame, Rect { x, y, w: 1, h: 1 }).is_some();
    Ok(all.iter().find(on).unwrap_or(&all[0]).clone())
}

pub fn set_always_on_top(key: &str, on: bool) -> Result<()> {
    let (x, window) = (X::open()?, parse(key)?);
    x.supports(x.atoms._NET_WM_STATE_ABOVE)?;
    x.client(window)?;
    x.set_state(window, on, x.atoms._NET_WM_STATE_ABOVE, 0)
}

/// Makes the visible frame `to`, whatever decorations the window has.
pub fn move_window(key: &str, to: Rect) -> Result<()> {
    let (x, window) = (X::open()?, parse(key)?);
    let a = &x.atoms;
    x.supports(a._NET_MOVERESIZE_WINDOW)?;
    x.client(window)?;

    let full = [a._NET_WM_STATE_MAXIMIZED_HORZ, a._NET_WM_STATE_MAXIMIZED_VERT, a._NET_WM_STATE_FULLSCREEN];
    let is_full = || x.numbers(window, a._NET_WM_STATE).iter().any(|s| full.contains(s));
    if is_full() {
        x.set_state(window, false, full[0], full[1])?;
        x.set_state(window, false, full[2], 0)?;
        // A maximised window ignores a move, and its frame changes once it is not.
        x.until(Duration::from_millis(400), || !is_full());
        std::thread::sleep(Duration::from_millis(30));
    }

    let mut ask = to;
    for attempt in 0..2 {
        x.put(window, ask)?;
        if x.until(Duration::from_millis(250), || x.frame(window).is_ok_and(|now| now == to)) {
            return Ok(());
        }
        let now = x.frame(window)?;
        // Terminals round their size to whole characters, which is fine. A window manager that
        // reads gravity differently leaves the corner off by the frame: aim again, once.
        if attempt > 0 || (now.x, now.y) == (to.x, to.y) {
            break;
        }
        (ask.x, ask.y) = (to.x + to.x - now.x, to.y + to.y - now.y);
    }
    Ok(())
}

pub fn displays() -> Result<Vec<Display>> {
    let x = X::open()?;
    let scale = scale(&x);
    let whole = x.client(x.root)?;
    let old =
        || vec![Display { id: "screen".into(), frame: whole, work_area: whole, scale, unit: scale, primary: true }];
    // The version is negotiated first, as servers before 1.5 do not know about monitors.
    let version = x
        .conn
        .extension_information(randr::X11_EXTENSION_NAME)
        .ok()
        .flatten()
        .and_then(|_| randr::query_version(&x.conn, 1, 5).ok()?.reply().ok());
    let mut out = match version.filter(|v| (v.major_version, v.minor_version) >= (1, 5)) {
        None => old(),
        Some(_) => {
            let monitors =
                randr::get_monitors(&x.conn, x.root, true).map_err(broken)?.reply().map_err(broken)?.monitors;
            monitors
                .iter()
                .map(|m| {
                    let name = x
                        .conn
                        .get_atom_name(m.name)
                        .ok()
                        .and_then(|c| c.reply().ok())
                        .map(|r| String::from_utf8_lossy(&r.name).into_owned());
                    let frame = Rect { x: m.x.into(), y: m.y.into(), w: m.width.into(), h: m.height.into() };
                    Display {
                        id: name.unwrap_or_default(),
                        frame,
                        work_area: frame,
                        scale,
                        unit: scale,
                        primary: m.primary,
                    }
                })
                .collect()
        }
    };
    if out.is_empty() {
        out = old();
    }

    // GNOME says it outright, per monitor.
    let current = x.numbers(x.root, x.atoms._NET_CURRENT_DESKTOP).first().copied().unwrap_or(0) as usize;
    let rects = |atom| {
        x.numbers(x.root, atom)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| Rect { x: c[0] as i32 as i64, y: c[1] as i32 as i64, w: c[2].into(), h: c[3].into() })
            .collect::<Vec<_>>()
    };
    let gtk = rects(x.atoms._GTK_WORKAREAS_D0);
    let struts: Vec<[i64; 12]> =
        if gtk.is_empty() { x.stack().into_iter().filter_map(|w| strut(&x, w, whole)).collect() } else { vec![] };
    let areas = rects(x.atoms._NET_WORKAREA);
    let single = out.len() == 1;
    for display in &mut out {
        if let Some(area) = gtk.iter().find_map(|r| meet(*r, display.frame)) {
            display.work_area = area;
            continue;
        }
        display.work_area = beside_panels(display.frame, whole, &struts);
        // One rectangle for all monitors together is only exact when there is one.
        if let (true, Some(area)) = (single, areas.get(current).or(areas.first())) {
            display.work_area = meet(*area, display.work_area).unwrap_or(display.work_area);
        }
    }
    Ok(out)
}

fn strut(x: &X, window: Window, whole: Rect) -> Option<[i64; 12]> {
    let partial = x.numbers(window, x.atoms._NET_WM_STRUT_PARTIAL);
    if let Ok(all) = <[u32; 12]>::try_from(partial) {
        return Some(all.map(i64::from));
    }
    let [l, r, t, b] = <[u32; 4]>::try_from(x.numbers(window, x.atoms._NET_WM_STRUT)).ok()?.map(i64::from);
    Some([l, r, t, b, 0, whole.h - 1, 0, whole.h - 1, 0, whole.w - 1, 0, whole.w - 1])
}

/// Desktops publish the scale people chose as a font density: 192 means twice the size.
fn scale(x: &X) -> f64 {
    let reply = x
        .conn
        .get_property(false, x.root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 1 << 16)
        .ok()
        .and_then(|c| c.reply().ok());
    let all = reply.map(|r| String::from_utf8_lossy(&r.value).into_owned()).unwrap_or_default();
    all.lines()
        .find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse::<f64>().ok())
        .map_or(1.0, |dpi| (dpi / 96.0).clamp(0.5, 8.0))
}

pub fn pointer() -> Result<(i64, i64)> {
    let x = X::open()?;
    let at = x.conn.query_pointer(x.root).map_err(broken)?.reply().map_err(broken)?;
    Ok((at.root_x.into(), at.root_y.into()))
}

pub fn capture(area: Option<Rect>) -> Result<Bitmap> {
    let x = X::open()?;
    let whole = x.client(x.root)?;
    let area = meet(area.unwrap_or(whole), whole).ok_or_else(outside)?;
    let (w, h) = (area.w as u16, area.h as u16);
    let image = x
        .conn
        .get_image(xproto::ImageFormat::Z_PIXMAP, x.root, area.x as i16, area.y as i16, w, h, !0)
        .map_err(broken)?
        .reply()
        .map_err(|e| Failure::Failed(format!("The screen could not be read: {e}")))?;
    let setup = x.conn.setup();
    let visual = setup
        .roots
        .iter()
        .flat_map(|s| &s.allowed_depths)
        .flat_map(|d| &d.visuals)
        .find(|v| v.visual_id == image.visual);
    let format = setup.pixmap_formats.iter().find(|f| f.depth == image.depth);
    let (Some(visual), Some(32)) = (visual, format.map(|f| f.bits_per_pixel)) else {
        return Err(Failure::Unsupported(format!("Screens with {} bit colour cannot be captured.", image.depth)));
    };
    let little = setup.image_byte_order == xproto::ImageOrder::LSB_FIRST;
    let channel = |pixel: u32, mask: u32| {
        // Ten bit screens lose their two lowest bits.
        let value = (pixel & mask) >> mask.trailing_zeros();
        (match mask.count_ones() {
            bits @ 9.. => value >> (bits - 8),
            8 => value,
            bits => value * 255 / ((1 << bits) - 1).max(1),
        }) as u8
    };
    let mut rgba = Vec::with_capacity(image.data.len());
    for pixel in image.data.as_chunks::<4>().0 {
        let pixel = if little { u32::from_le_bytes(*pixel) } else { u32::from_be_bytes(*pixel) };
        rgba.extend([
            channel(pixel, visual.red_mask),
            channel(pixel, visual.green_mask),
            channel(pixel, visual.blue_mask),
            255,
        ]);
    }
    Ok(Bitmap { width: w.into(), height: h.into(), rgba })
}

/// Windows that paste with Shift held as well, because Ctrl+V means something else in a terminal.
/// Takes a window class, or several names of one window with spaces between.
pub fn is_terminal(names: &str) -> bool {
    names.split(' ').any(one_is_terminal)
}

fn one_is_terminal(class: &str) -> bool {
    const KNOWN: &[&str] = &[
        "alacritty",
        "kitty",
        "foot",
        "footclient",
        "konsole",
        "ghostty",
        "wezterm",
        "ptyxis",
        "kgx",
        "terminator",
        "tilix",
        "guake",
        "yakuake",
        "xterm",
        "urxvt",
        "st",
        "terminology",
        "cool-retro-term",
        "rio",
        "contour",
        "blackbox",
        "warp",
    ];
    let class = class.to_ascii_lowercase();
    // `org.kde.konsole`, `com.mitchellh.ghostty`, `org.wezfurlong.wezterm`, `st-256color`, `gnome-terminal-server`.
    let last = class.rsplit('.').next().unwrap_or(&class);
    class.contains("terminal") || KNOWN.contains(&last) || last.starts_with("st-")
}

pub const SHIFT: u32 = 0xffe1;
pub const CONTROL: u32 = 0xffe3;
pub const LETTER_V: u32 = 0x76;
pub const LEFT: u32 = 0xff51;
/// Many apps ask for the clipboard and take more keys before it has come, so a Left sent at once
/// would move the cursor first and put the text in the wrong place.
pub const PASTED: Duration = Duration::from_millis(150);

pub fn paste(back: u32) -> Result<()> {
    let x = X::open()?;
    if x.conn.extension_information(xtest::X11_EXTENSION_NAME).map_err(broken)?.is_none() {
        return Err(Failure::Unsupported(
            "This X server does not let apps send key presses, so press Ctrl+V yourself.".into(),
        ));
    }
    // Our own window is closing. Wait until the keyboard is back where the user was.
    let me = std::process::id();
    let target = || x.active().and_then(|w| x.describe(&[w]).pop());
    let left = x.until(Duration::from_millis(600), || target().is_none_or(|seen| seen.pid != Some(me)));
    if !left {
        return Err(Failure::Failed("No other window has the keyboard, so there is nowhere to paste.".into()));
    }

    let (first, last) = (x.conn.setup().min_keycode, x.conn.setup().max_keycode);
    let map = x.conn.get_keyboard_mapping(first, last - first + 1).map_err(broken)?.reply().map_err(broken)?;
    let per = usize::from(map.keysyms_per_keycode).max(1);
    let code = |symbol: u32| map.keysyms.chunks(per).position(|keys| keys.contains(&symbol)).map(|i| first + i as u8);
    // On a layout without Latin letters, toolkits read shortcuts by position: 55 is where V is.
    let v = code(LETTER_V).unwrap_or(55);
    let control = code(CONTROL).unwrap_or(37);
    let shift = code(SHIFT).unwrap_or(50);

    // Keys still held from opening the app or confirming would turn this into another shortcut.
    let held = x.conn.query_keymap().map_err(broken)?.reply().map_err(broken)?.keys;
    let modifiers = x.conn.get_modifier_mapping().map_err(broken)?.reply().map_err(broken)?.keycodes;
    let key = |down: bool, code: u8| {
        let kind = if down { xproto::KEY_PRESS_EVENT } else { xproto::KEY_RELEASE_EVENT };
        xtest::fake_input(&x.conn, kind, code, 0, x11rb::NONE, 0, 0, 0).map(drop).map_err(broken)
    };
    for &code in modifiers.iter().filter(|c| **c != 0) {
        if held[usize::from(code / 8)] & (1 << (code % 8)) != 0 {
            key(false, code)?;
        }
    }
    let with_shift = target().is_some_and(|seen| is_terminal(&seen.class));
    key(true, control)?;
    if with_shift {
        key(true, shift)?;
    }
    key(true, v)?;
    key(false, v)?;
    if with_shift {
        key(false, shift)?;
    }
    key(false, control)?;
    // A round trip, so everything has arrived before the connection closes.
    x.focus()?;
    // An app that gets the keyboard often hands it on to a window inside its own a moment later, so
    // the focus says little about where the user is.
    let place = || x.active().map_or_else(|| x.focus(), Ok);
    let before = place()?;
    if back > 0 {
        std::thread::sleep(PASTED);
        // Whoever went elsewhere meanwhile does not want the cursor moved there.
        if place()? == before {
            let left = code(LEFT).unwrap_or(113);
            for _ in 0..back {
                key(true, left)?;
                key(false, left)?;
            }
            x.focus()?;
        }
    }
    Ok(())
}

/// Keeps a bare X server from blanking. It lasts as long as this connection.
pub struct NoBlanking {
    _x: X,
}
impl NoBlanking {
    pub fn start() -> Result<Self> {
        let x = X::open()?;
        x.conn
            .extension_information(screensaver::X11_EXTENSION_NAME)
            .map_err(broken)?
            .ok_or_else(|| Failure::Unsupported("This X server has no screen saver control.".into()))?;
        screensaver::suspend(&x.conn, 1).map_err(broken)?.check().map_err(broken)?;
        Ok(Self { _x: X { _alarm: None, ..x } })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn r(x: i64, y: i64, w: i64, h: i64) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn panels_shrink_only_their_own_monitor() {
        // Two monitors side by side, the right one shorter; a bar at the bottom of the left one
        // and a dock on the far right.
        let (left, right, whole) = (r(0, 0, 1920, 1080), r(1920, 0, 1280, 1024), r(0, 0, 3200, 1080));
        let bar = [0, 0, 0, 40, 0, 0, 0, 0, 0, 0, 0, 1919];
        let dock = [0, 64, 0, 0, 0, 0, 0, 1023, 0, 0, 0, 0];
        assert_eq!(beside_panels(left, whole, &[bar]), r(0, 0, 1920, 1040));
        assert_eq!(beside_panels(right, whole, &[bar]), right);
        assert_eq!(beside_panels(right, whole, &[dock]), r(1920, 0, 1216, 1024));
        assert_eq!(beside_panels(left, whole, &[dock]), left);
        // A bar under the shorter monitor is measured from the bottom of the whole screen.
        let low = [0, 0, 0, 56 + 30, 0, 0, 0, 0, 0, 0, 1920, 3199];
        assert_eq!(beside_panels(right, whole, &[low]), r(1920, 0, 1280, 994));
    }

    #[test]
    fn terminals_are_recognised() {
        for t in [
            "kitty",
            "Alacritty",
            "org.kde.konsole",
            "gnome-terminal-server",
            "com.mitchellh.ghostty",
            "XTerm",
            "st-256color",
            "kitty scratchpad",
        ] {
            assert!(is_terminal(t), "{t}");
        }
        for t in ["firefox", "Code", "org.gnome.TextEditor", "steam", "foot.example.app"] {
            assert!(!is_terminal(t), "{t}");
        }
    }

    #[test]
    fn keys_name_a_window_or_nothing() {
        assert_eq!(parse("x11:1a00007"), Ok(0x1a0_0007));
        for bad in ["", "x11:", "x11:zz", "sway:12"] {
            assert!(parse(bad).is_err());
        }
    }
}
