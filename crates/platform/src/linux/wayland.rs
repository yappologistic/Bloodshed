//! Protocols that compositors built on wlroots, and several others, offer to every client: the
//! window list, screen copies and a virtual keyboard.

use super::env::Env;
use super::limit::{Alarm, reach};
use super::x11::{PASTED, is_terminal};
use crate::shared::{bounds, join, meet, outside};
use crate::{Bitmap, Display, Failure, Record, Rect, Result, flag};
use rustix::fs::MemfdFlags;
use std::os::fd::{AsFd, OwnedFd};
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer::WlBuffer,
    wl_output::{self, WlOutput},
    wl_registry::WlRegistry,
    wl_seat::{self, WlSeat},
    wl_shm::{self, WlShm},
    wl_shm_pool::WlShmPool,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1,
    zxdg_output_v1::{self, ZxdgOutputV1},
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1, zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self as toplevel, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1},
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self as frame, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};

fn broken(e: impl std::fmt::Display) -> Failure {
    Failure::Failed(format!("The compositor did not answer: {e}"))
}

struct Output {
    output: WlOutput,
    name: String,
    position: (i32, i32),
    size: (i32, i32),
    mode: (i32, i32),
    scale: i32,
    turn: wl_output::Transform,
}
struct Window {
    handle: ZwlrForeignToplevelHandleV1,
    title: String,
    app: String,
    state: Vec<u32>,
    closed: bool,
}
#[derive(Default)]
struct Copy {
    format: Option<(wl_shm::Format, u32, u32, u32)>,
    flipped: bool,
    done: Option<bool>,
}

#[derive(Default)]
struct State {
    outputs: Vec<Output>,
    windows: Vec<Window>,
    copy: Copy,
    has_keyboard: bool,
}

struct Session {
    globals: GlobalList,
    queue: EventQueue<State>,
    state: State,
    _alarm: Alarm,
}

impl Session {
    fn open() -> Result<Self> {
        let env = Env::read();
        let (stream, alarm) = reach(&env.runtime.unwrap_or_default().join(env.wayland.unwrap_or_default()))
            .map_err(|e| Failure::Failed(format!("Could not reach the Wayland compositor: {e}")))?;
        let connection = Connection::from_socket(stream).map_err(broken)?;
        let (globals, queue) = registry_queue_init::<State>(&connection).map_err(broken)?;
        Ok(Self { globals, queue, state: State::default(), _alarm: alarm })
    }
    fn round_trip(&mut self) -> Result<()> {
        self.queue.roundtrip(&mut self.state).map(drop).map_err(broken)
    }

    fn with_outputs(&mut self) -> Result<()> {
        let handle = self.queue.handle();
        let found: Vec<(u32, u32)> = self.globals.contents().with_list(|all| {
            all.iter().filter(|g| g.interface == WlOutput::interface().name).map(|g| (g.name, g.version)).collect()
        });
        let logical = self.globals.bind::<ZxdgOutputManagerV1, _, _>(&handle, 1..=3, ()).ok();
        for (name, version) in found {
            let index = self.state.outputs.len();
            let output: WlOutput = self.globals.registry().bind(name, version.min(4), &handle, index);
            if let Some(logical) = &logical {
                logical.get_xdg_output(&output, &handle, index);
            }
            self.state.outputs.push(Output {
                output,
                name: format!("output-{index}"),
                position: (0, 0),
                size: (0, 0),
                mode: (0, 0),
                scale: 1,
                turn: wl_output::Transform::Normal,
            });
        }
        self.round_trip()?;
        self.round_trip()?;
        for o in &mut self.state.outputs {
            // Without the logical size, the mode and the whole-number scale have to do.
            if o.size == (0, 0) {
                o.size = (o.mode.0 / o.scale.max(1), o.mode.1 / o.scale.max(1));
            }
        }
        self.state.outputs.retain(|o| o.size.0 > 0 && o.size.1 > 0);
        Ok(())
    }

    fn with_windows(&mut self) -> Result<()> {
        self.globals.bind::<ZwlrForeignToplevelManagerV1, _, _>(&self.queue.handle(), 1..=3, ()).map_err(|_| {
            Failure::Unsupported("This Wayland desktop does not let apps see or control other windows.".into())
        })?;
        self.round_trip()?;
        self.round_trip()?;
        self.state.windows.retain(|w| !w.closed);
        Ok(())
    }
}

impl Output {
    fn frame(&self) -> Rect {
        Rect { x: self.position.0.into(), y: self.position.1.into(), w: self.size.0.into(), h: self.size.1.into() }
    }
    fn scale(&self) -> f64 {
        let (longest, logical) = (self.mode.0.max(self.mode.1), self.size.0.max(self.size.1));
        if longest > 0 && logical > 0 {
            (f64::from(longest) / f64::from(logical) * 120.0).round() / 120.0
        } else {
            f64::from(self.scale)
        }
    }
}

pub fn displays() -> Result<Vec<Display>> {
    let mut s = Session::open()?;
    s.with_outputs()?;
    // No protocol tells an ordinary client about panels, so the work area is the whole output.
    Ok(s.state
        .outputs
        .iter()
        .map(|o| Display {
            id: o.name.clone(),
            frame: o.frame(),
            work_area: o.frame(),
            scale: o.scale(),
            unit: 1.0,
            primary: false,
        })
        .collect())
}

/// The protocol gives windows no lasting name, so a key is the app, how many earlier windows look
/// the same, and the title.
fn key(windows: &[Window], index: usize) -> String {
    let w = &windows[index];
    let twins = windows[..index].iter().filter(|o| o.app == w.app && o.title == w.title).count();
    format!("wl:{twins}:{}:{}", w.app, w.title)
}

fn has(w: &Window, state: toplevel::State) -> bool {
    w.state.contains(&(state as u32))
}

fn record(windows: &[Window], index: usize) -> Record {
    let w = &windows[index];
    let mut flags = 0;
    if has(w, toplevel::State::Activated) {
        flags |= flag::ACTIVE;
    }
    if has(w, toplevel::State::Minimized) {
        flags |= flag::MINIMIZED;
    }
    Record {
        key: key(windows, index),
        title: if w.title.is_empty() { &w.app } else { &w.title }.clone(),
        subtitle: w.app.clone(),
        keywords: w.app.clone(),
        icon: w.app.clone(),
        stamp: index as u64 + 1,
        flags,
    }
}

pub fn windows() -> Result<Vec<Record>> {
    let mut s = Session::open()?;
    s.with_windows()?;
    let all = &s.state.windows;
    Ok((0..all.len()).rev().filter(|i| !ours(&all[*i])).map(|i| record(all, i)).collect())
}

fn ours(w: &Window) -> bool {
    w.app == super::portal::APP_ID || w.app.eq_ignore_ascii_case("bloodshed")
}

pub fn active() -> Result<Option<(Record, bool)>> {
    let mut s = Session::open()?;
    s.with_windows()?;
    let all = &s.state.windows;
    Ok(all.iter().position(|w| has(w, toplevel::State::Activated)).map(|i| (record(all, i), ours(&all[i]))))
}

pub fn focus(wanted: &str) -> Result<()> {
    let mut s = Session::open()?;
    s.with_windows()?;
    let seat: WlSeat = s.globals.bind(&s.queue.handle(), 1..=1, ()).map_err(broken)?;
    let all = &s.state.windows;
    let found = (0..all.len())
        .find(|i| key(all, *i) == wanted)
        .ok_or_else(|| Failure::Failed("That window has been closed or renamed.".into()))?;
    if has(&all[found], toplevel::State::Minimized) {
        all[found].handle.unset_minimized();
    }
    all[found].handle.activate(&seat);
    s.round_trip()
}

/// Four keys, numbered as on any PC keyboard, so the meaning does not depend on the user's layout.
const KEYMAP: &str = r#"xkb_keymap {
xkb_keycodes "paste" { minimum = 8; maximum = 255; <CTRL> = 37; <SHFT> = 50; <PAST> = 55; <LEFT> = 113; };
xkb_types "paste" { include "complete" };
xkb_compatibility "paste" { include "complete" };
xkb_symbols "paste" {
key <CTRL> { [ Control_L ] }; key <SHFT> { [ Shift_L ] }; key <PAST> { [ v, V ] }; key <LEFT> { [ Left ] };
modifier_map Control { <CTRL> }; modifier_map Shift { <SHFT> };
};
};"#;

pub fn paste(class: Option<&str>, back: u32) -> Result<()> {
    let mut s = Session::open()?;
    let handle = s.queue.handle();
    let keyboards: ZwpVirtualKeyboardManagerV1 = s.globals.bind(&handle, 1..=1, ()).map_err(|_| {
        Failure::Unsupported(
            "This Wayland desktop does not let apps send key presses, so press Ctrl+V yourself.".into(),
        )
    })?;
    let seat: WlSeat = s.globals.bind(&handle, 1..=1, ()).map_err(broken)?;
    s.round_trip()?;
    let first_keyboard = !s.state.has_keyboard;
    let keyboard = keyboards.create_virtual_keyboard(&seat, &handle, ());
    let mut text = KEYMAP.as_bytes().to_vec();
    text.push(0);
    let file = memory("keymap", text.len())?;
    rustix::io::write(&file, &text).map_err(broken)?;
    keyboard.keymap(1, file.as_fd(), text.len() as u32);
    s.round_trip()?;
    // A tablet without a keyboard: apps only start listening to one once ours has appeared.
    if first_keyboard {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    let shift = class.is_some_and(is_terminal);
    let (control, shifted) = (4, if shift { 1 } else { 0 });
    let mut held = vec![29];
    if shift {
        held.push(42);
    }
    held.push(47);
    let mut step = 0;
    for key in &held {
        keyboard.key(step, *key, 1);
        step += 1;
        match key {
            29 => keyboard.modifiers(control, 0, 0, 0),
            42 => keyboard.modifiers(control | shifted, 0, 0, 0),
            _ => {}
        }
    }
    s.round_trip()?;
    for key in held.iter().rev() {
        keyboard.key(step, *key, 0);
        step += 1;
    }
    keyboard.modifiers(0, 0, 0, 0);
    s.round_trip()?;
    if back > 0 {
        std::thread::sleep(PASTED);
    }
    for i in 0..back {
        for down in [1, 0] {
            keyboard.key(step, 105, down);
            step += 1;
        }
        // Now and then, so that the connection never fills up.
        if i % 100 == 99 {
            s.round_trip()?;
        }
    }
    s.round_trip()?;
    // Let the focused app read the keys before its keymap goes back to the real one.
    std::thread::sleep(std::time::Duration::from_millis(20));
    keyboard.destroy();
    s.round_trip()
}

fn memory(name: &str, size: usize) -> Result<OwnedFd> {
    let fd = rustix::fs::memfd_create(name, MemfdFlags::CLOEXEC).map_err(broken)?;
    rustix::fs::ftruncate(&fd, size as u64).map_err(broken)?;
    Ok(fd)
}

/// `None` when the compositor has no such protocol and another way is needed.
pub fn capture(area: Option<Rect>) -> Result<Option<Bitmap>> {
    let mut s = Session::open()?;
    let handle = s.queue.handle();
    let Ok(screens) = s.globals.bind::<ZwlrScreencopyManagerV1, _, _>(&handle, 1..=1, ()) else { return Ok(None) };
    let shm: WlShm = s.globals.bind(&handle, 1..=1, ()).map_err(broken)?;
    s.with_outputs()?;
    let area = area.unwrap_or_else(|| bounds(s.state.outputs.iter().map(Output::frame)));
    let mut parts = Vec::new();
    for i in 0..s.state.outputs.len() {
        let (output, whole) = (s.state.outputs[i].output.clone(), s.state.outputs[i].frame());
        let Some(cut) = meet(area, whole) else { continue };
        s.state.copy = Copy::default();
        let copy = screens.capture_output_region(
            0,
            &output,
            (cut.x - whole.x) as i32,
            (cut.y - whole.y) as i32,
            cut.w as i32,
            cut.h as i32,
            &handle,
            (),
        );
        s.round_trip()?;
        let (format, width, height, stride) =
            s.state.copy.format.ok_or_else(|| Failure::Failed("The compositor offered no picture format.".into()))?;
        let file = memory("capture", (stride * height) as usize)?;
        let pool = shm.create_pool(file.as_fd(), (stride * height) as i32, &handle, ());
        let buffer = pool.create_buffer(0, width as i32, height as i32, stride as i32, format, &handle, ());
        copy.copy(&buffer);
        while s.state.copy.done.is_none() {
            s.queue.blocking_dispatch(&mut s.state).map_err(broken)?;
        }
        if s.state.copy.done == Some(false) {
            return Err(Failure::Failed("The compositor could not copy the screen.".into()));
        }
        let mut raw = vec![0; (stride * height) as usize];
        let mut read = 0;
        while read < raw.len() {
            match rustix::io::pread(&file, &mut raw[read..], read as u64).map_err(broken)? {
                0 => break,
                n => read += n,
            }
        }
        let picture = convert(&raw, format, width, height, stride, s.state.copy.flipped)?;
        parts.push((cut, upright(picture, s.state.outputs[i].turn)));
        buffer.destroy();
        pool.destroy();
        copy.destroy();
    }
    match parts.len() {
        0 => Err(outside()),
        1 => Ok(parts.pop().map(|(_, picture)| picture)),
        _ => Ok(Some(join(area, &parts))),
    }
}

fn convert(raw: &[u8], format: wl_shm::Format, width: u32, height: u32, stride: u32, flipped: bool) -> Result<Bitmap> {
    use wl_shm::Format as F;
    // Where red, green and blue start inside a little-endian pixel, and how wide they are.
    let (r, g, b, bits) = match format {
        F::Xrgb8888 | F::Argb8888 => (16, 8, 0, 8),
        F::Xbgr8888 | F::Abgr8888 => (0, 8, 16, 8),
        F::Rgbx8888 | F::Rgba8888 => (24, 16, 8, 8),
        F::Bgrx8888 | F::Bgra8888 => (8, 16, 24, 8),
        F::Xrgb2101010 | F::Argb2101010 => (20, 10, 0, 10),
        F::Xbgr2101010 | F::Abgr2101010 => (0, 10, 20, 10),
        other => return Err(Failure::Unsupported(format!("This screen's pixel format ({other:?}) cannot be read."))),
    };
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let row = if flipped { height - 1 - y } else { y } as usize * stride as usize;
        for pixel in raw[row..row + width as usize * 4].as_chunks::<4>().0 {
            let pixel = u32::from_le_bytes(*pixel);
            let channel = |shift: u32| (pixel >> (shift + bits - 8)) as u8;
            rgba.extend([channel(r), channel(g), channel(b), 255]);
        }
    }
    Ok(Bitmap { width, height, rgba })
}

/// A copy comes the way the panel is mounted. This turns it the way the person sees it.
fn upright(from: Bitmap, turn: wl_output::Transform) -> Bitmap {
    use wl_output::Transform as T;
    let (w, h) = (from.width, from.height);
    let sideways = matches!(turn, T::_90 | T::_270 | T::Flipped90 | T::Flipped270);
    let (width, height) = if sideways { (h, w) } else { (w, h) };
    let mut rgba = Vec::with_capacity(from.rgba.len());
    for y in 0..height {
        for x in 0..width {
            let (x, y) = match turn {
                T::_90 => (y, h - 1 - x),
                T::_180 => (w - 1 - x, h - 1 - y),
                T::_270 => (w - 1 - y, x),
                T::Flipped => (w - 1 - x, y),
                T::Flipped90 => (y, x),
                T::Flipped180 => (x, h - 1 - y),
                T::Flipped270 => (w - 1 - y, h - 1 - x),
                _ => return from,
            };
            let at = (y as usize * w as usize + x as usize) * 4;
            rgba.extend_from_slice(&from.rgba[at..at + 4]);
        }
    }
    Bitmap { width, height, rgba }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlOutput, usize> for State {
    fn event(
        state: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(o) = state.outputs.get_mut(*index) else { return };
        match event {
            wl_output::Event::Mode { flags: WEnum::Value(flags), width, height, .. }
                if flags.contains(wl_output::Mode::Current) =>
            {
                o.mode = (width, height)
            }
            wl_output::Event::Geometry { x, y, transform, .. } => {
                if o.size == (0, 0) {
                    o.position = (x, y);
                }
                o.turn = transform.into_result().unwrap_or(wl_output::Transform::Normal);
            }
            wl_output::Event::Scale { factor } => o.scale = factor,
            wl_output::Event::Name { name } => o.name = name,
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(state: &mut Self, _: &WlSeat, event: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(all) } = event {
            state.has_keyboard = all.contains(wl_seat::Capability::Keyboard);
        }
    }
}

impl Dispatch<ZxdgOutputV1, usize> for State {
    fn event(
        state: &mut Self,
        _: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(o) = state.outputs.get_mut(*index) else { return };
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => o.position = (x, y),
            zxdg_output_v1::Event::LogicalSize { width, height } => o.size = (width, height),
            zxdg_output_v1::Event::Name { name } => o.name = name,
            _ => {}
        }
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let manager::Event::Toplevel { toplevel } = event {
            state.windows.push(Window {
                handle: toplevel,
                title: String::new(),
                app: String::new(),
                state: vec![],
                closed: false,
            });
        }
    }
    event_created_child!(State, ZwlrForeignToplevelManagerV1, [manager::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ())]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        handle: &ZwlrForeignToplevelHandleV1,
        event: toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(w) = state.windows.iter_mut().find(|w| w.handle == *handle) else { return };
        match event {
            toplevel::Event::Title { title } => w.title = title,
            toplevel::Event::AppId { app_id } => w.app = app_id,
            toplevel::Event::State { state } => {
                w.state = state.as_chunks::<4>().0.iter().map(|b| u32::from_ne_bytes(*b)).collect()
            }
            toplevel::Event::Closed => w.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrScreencopyFrameV1,
        event: frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            frame::Event::Buffer { format: WEnum::Value(format), width, height, stride } => {
                state.copy.format = Some((format, width, height, stride))
            }
            frame::Event::Flags { flags: WEnum::Value(flags) } => {
                state.copy.flipped = flags.contains(frame::Flags::YInvert)
            }
            frame::Event::Ready { .. } => state.copy.done = Some(true),
            frame::Event::Failed => state.copy.done = Some(false),
            _ => {}
        }
    }
}

delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlShmPool);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore ZxdgOutputManagerV1);
delegate_noop!(State: ignore ZwlrScreencopyManagerV1);
delegate_noop!(State: ignore ZwpVirtualKeyboardManagerV1);
delegate_noop!(State: ignore ZwpVirtualKeyboardV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_formats_are_told_apart() {
        let red = |format, pixel: u32| convert(&pixel.to_le_bytes(), format, 1, 1, 4, false).unwrap().rgba;
        assert_eq!(red(wl_shm::Format::Xrgb8888, 0x00ff_0000), [255, 0, 0, 255]);
        assert_eq!(red(wl_shm::Format::Xbgr8888, 0x0000_00ff), [255, 0, 0, 255]);
        assert_eq!(red(wl_shm::Format::Xrgb2101010, 0x3ff0_0000), [255, 0, 0, 255]);
        let two = convert(&[1, 0, 0, 0, 2, 0, 0, 0], wl_shm::Format::Xrgb8888, 1, 2, 4, true).unwrap();
        assert_eq!((two.rgba[2], two.rgba[6]), (2, 1), "an upside-down copy is turned");
    }
}
