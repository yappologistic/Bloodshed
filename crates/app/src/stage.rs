//! Tools that work on the whole screen: picking a colour, measuring, capturing a region and
//! finding the pointer. The screen is photographed first and the tool works on the photograph, so
//! nothing underneath moves or reacts.

use crate::desk::News;
use crate::look::{self, ink};
use crate::state::State;
use bloodshed_engine::Rect;
use bloodshed_forge::overlay;
use bloodshed_platform::{Access, Failure};
use rune::{
    ClipboardContent, ClipboardImage, Color, Cursor, Cx, El, FileDialogOptions, Key, KeyEvent, Phase, Pixels,
    SharedWindowSpec, SurfaceFit, Tx, WindowOptions, el, row, text,
};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Loupe,
    Ruler,
    Capture,
}

pub struct Shot {
    pub tool: Tool,
    pub frame: Rect,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub at: (i64, i64),
}

pub struct Stage {
    pub tool: Tool,
    pub width: u32,
    pub height: u32,
    pub rgba: Rc<Vec<u8>>,
    photo: Pixels,
    /// The pointer, in pixels of the photograph.
    pub at: (i32, i32),
    /// Where a drag began. The region runs from here to `at`.
    pub from: Option<(i32, i32)>,
    pub done: bool,
    /// Points per pixel, learned from the window.
    k: std::cell::Cell<f32>,
}

const WINDOW: &str = "stage";
const RINGS: &str = "rings";
const RINGS_SIZE: f32 = 240.0;
const LENS: usize = 13;
const ZOOM: usize = 12;

pub fn begin(s: &mut State, view: &str, tx: &mut Tx) {
    let tool = match view {
        "pick-color" => Tool::Loupe,
        "ruler" => Tool::Ruler,
        "capture" => Tool::Capture,
        _ => return find_pointer(s, tx),
    };
    let was = s.visible;
    if was {
        s.visible = false;
        s.host.ask(crate::host::Ask::Hide);
    }
    s.actions = None;
    s.desk.deed(move |os| {
        if !os.has_access(Access::Screen) {
            os.request_access(Access::Screen).ok();
            return Some(News::ScreenRefused("Bloodshed needs permission to see the screen for this. Allow it in the window that just opened, then try again.".into()));
        }
        // The panel has to be gone from the screen before the photograph.
        if was { std::thread::sleep(Duration::from_millis(140)); }
        let taken = (|| {
            let displays = os.displays()?;
            let at = match os.pointer() {
                // Not every desktop tells. The main display is the likeliest, and the pointer is
                // known as soon as it moves over the picture.
                Err(Failure::Unsupported(_)) => {
                    let main = displays.iter().find(|d| d.primary).or(displays.first()).map(|d| d.frame);
                    main.map_or((0, 0), |f| (f.x + f.w / 2, f.y + f.h / 2))
                }
                told => told?,
            };
            let holds = |r: &Rect| (r.x..r.x + r.w).contains(&at.0) && (r.y..r.y + r.h).contains(&at.1);
            let frame = displays.iter().find(|d| holds(&d.frame)).or(displays.first()).map(|d| d.frame).ok_or_else(|| Failure::Failed("No display was found.".into()))?;
            Ok::<_, Failure>((os.capture(Some(frame))?, frame, at))
        })();
        Some(match taken {
            Ok((b, frame, at)) => News::Shot(Box::new(Shot { tool, frame, width: b.width, height: b.height, rgba: b.rgba, at: (at.0 - frame.x, at.1 - frame.y) })),
            Err(e) => News::ScreenRefused(e.to_string()),
        })
    });
}

impl Stage {
    pub fn new(shot: Shot) -> Self {
        let photo = Pixels::from_rgba(shot.width, shot.height, shot.rgba.clone());
        let part = shot.width as f64 / shot.frame.w.max(1) as f64;
        let at = ((shot.at.0 as f64 * part) as i32, (shot.at.1 as f64 * part) as i32);
        Self {
            tool: shot.tool,
            width: shot.width,
            height: shot.height,
            rgba: Rc::new(shot.rgba),
            photo,
            at,
            from: None,
            done: false,
            k: std::cell::Cell::new(1.0),
        }
    }
    pub fn color(&self, x: i32, y: i32) -> Option<[u8; 3]> {
        let inside = (0..self.width as i32).contains(&x) && (0..self.height as i32).contains(&y);
        let at = (y as usize * self.width as usize + x as usize) * 4;
        if inside { self.rgba.get(at..at + 3).map(|p| [p[0], p[1], p[2]]) } else { None }
    }
    pub fn hex(&self) -> String {
        self.color(self.at.0, self.at.1).map_or("#000000".into(), |[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}"))
    }
    /// The dragged region: left, top, width, height.
    pub fn region(&self) -> Option<(i32, i32, i32, i32)> {
        let from = self.from?;
        let (l, t) = (from.0.min(self.at.0), from.1.min(self.at.1));
        Some((l, t, (from.0 - self.at.0).abs(), (from.1 - self.at.1).abs()))
    }
    fn go(&mut self, x: i32, y: i32) {
        self.at = (x.clamp(0, self.width as i32 - 1), y.clamp(0, self.height as i32 - 1));
    }
    fn crop(&self, (l, t, w, h): (i32, i32, i32, i32)) -> Pixels {
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in t..t + h {
            let at = (y as usize * self.width as usize + l as usize) * 4;
            out.extend_from_slice(&self.rgba[at..at + w as usize * 4]);
        }
        Pixels::from_rgba(w as u32, h as u32, out)
    }
    /// The pixels round the pointer, each as a hard square.
    fn lens(&self) -> Pixels {
        let side = LENS * ZOOM;
        let mut out = vec![0; side * side * 4];
        let half = LENS as i32 / 2;
        for (i, px) in out.chunks_mut(4).enumerate() {
            let (x, y) = ((i % side / ZOOM) as i32 - half, (i / side / ZOOM) as i32 - half);
            let [r, g, b] = self.color(self.at.0 + x, self.at.1 + y).unwrap_or([0; 3]);
            px.copy_from_slice(&[r, g, b, 255]);
        }
        Pixels::from_rgba(side as u32, side as u32, out)
    }
}

pub fn shot(s: &mut State, shot: Shot, tx: &mut Tx) {
    if shot.width == 0 || shot.height == 0 || shot.rgba.len() != shot.width as usize * shot.height as usize * 4 {
        return refused(s, "The picture of the screen came back empty.".into(), tx);
    }
    let (frame, w, h) = (shot.frame, shot.width, shot.height);
    s.stage = Some(Box::new(Stage::new(shot)));
    let options = WindowOptions::default()
        .borderless(true)
        .always_on_top(true)
        .resizable(false)
        .min_size((0.0, 0.0))
        .position((frame.x as i32, frame.y as i32))
        .physical_size((w, h))
        .linux(|l| l.skip_taskbar(true))
        .windows(|o| o.skip_taskbar(true));
    // Some X11 window managers give it no keyboard until it asks, and Escape goes to the app behind.
    #[cfg(target_os = "linux")]
    crate::host::aside("keyboard", bloodshed_platform::claim_keyboard);
    #[cfg(target_os = "linux")]
    crate::host::aside("overlay", move || {
        bloodshed_platform::place_next(bloodshed_engine::Rect { w: w.into(), h: h.into(), ..frame });
    });
    tx.open_shared_window(
        SharedWindowSpec::new(WINDOW, "Bloodshed", (frame.w as f32, frame.h as f32), view).options(options).on_key(key),
    );
}

pub fn refused(s: &mut State, why: String, tx: &mut Tx) {
    s.show(None, tx);
    s.complain("The screen could not be read.", why, tx);
}

fn close(s: &mut State, tx: &mut Tx) {
    s.stage = None;
    overlay::forget();
    tx.close_window();
}

fn key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(st) = &mut s.stage else { return false };
    let far = if ev.mods.shift { 10 } else { 1 };
    let (x, y) = st.at;
    match ev.key {
        Key::Escape => {
            if st.from.take().is_none() || st.tool == Tool::Loupe {
                close(s, tx);
            } else {
                st.done = false;
            }
        }
        Key::Left => st.go(x - far, y),
        Key::Right => st.go(x + far, y),
        Key::Up => st.go(x, y - far),
        Key::Down => st.go(x, y + far),
        // The keyboard draws a region too: Space marks a corner, arrows move the other.
        Key::Text(ref t) if t == " " => (st.from, st.done) = (Some(st.at), false),
        Key::Command('a') if st.tool == Tool::Capture => {
            st.from = Some((0, 0));
            st.at = (st.width as i32, st.height as i32);
            st.done = true;
        }
        Key::Command('s') if st.tool == Tool::Capture => save(s, tx),
        Key::Enter => finish(s, tx),
        _ => return false,
    }
    crate::host::settle(s);
    true
}

fn finish(s: &mut State, tx: &mut Tx) {
    let Some(st) = &s.stage else { return };
    match st.tool {
        Tool::Loupe => {
            let hex = st.hex();
            tx.copy(hex.clone());
            crate::views::color::keep(s, &hex);
            close(s, tx);
            if let crate::state::Page::Color(_) = s.page() {
                crate::views::color::ask(s);
                s.show(None, tx);
            }
            s.tell("Copied", hex, tx);
        }
        Tool::Ruler => {
            let Some((_, _, w, h)) = st.region() else { return };
            tx.copy(format!("{w} × {h}"));
            close(s, tx);
        }
        Tool::Capture => {
            let Some(r) = st.region().filter(|r| r.2 > 0 && r.3 > 0) else { return };
            if let Some(image) = st.crop(r).to_png().ok().and_then(ClipboardImage::from_png) {
                tx.copy_rich(ClipboardContent::new("").with_image(image));
            }
            close(s, tx);
        }
    }
}

fn save(s: &mut State, tx: &mut Tx) {
    let Some(st) = &s.stage else { return };
    let Some(r) = st.region().filter(|r| r.2 > 0 && r.3 > 0) else { return };
    let Ok(png) = st.crop(r).to_png() else { return };
    let options = FileDialogOptions {
        title: "Save the picture".into(),
        file_name: Some("capture.png".into()),
        filters: vec![("Image".into(), vec!["png".into()])],
        ..Default::default()
    };
    tx.save_file(options, move |s: &mut State, picked, tx| {
        if let Some(path) = s.picked(picked, tx) {
            close(s, tx);
            s.desk.deed(move |_| {
                std::fs::write(&path, png)
                    .err()
                    .map(|e| News::Failed { what: "save the picture".into(), why: e.to_string() })
            });
        }
    });
}

fn pointer(s: &mut State, x: f32, y: f32) {
    let Some(st) = &mut s.stage else { return };
    let k = st.k.get();
    st.go((x / k) as i32, (y / k) as i32);
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let Some(st) = &s.stage else { return el() };
    cx.foreground(ink().bone);
    let (w, h) = cx.window_size();
    let (k, scale) = (w / st.width as f32, cx.env().scale);
    st.k.set(k);
    let (px, py) = (st.at.0 as f32 * k, st.at.1 as f32 * k);
    let mut out = el()
        .key("stage")
        .w_full()
        .h_full()
        .pixels_fit(&st.photo, SurfaceFit::Stretch)
        .cursor(if st.tool == Tool::Loupe { Cursor::Hidden } else { Cursor::Crosshair })
        .role("application")
        .label(match st.tool {
            Tool::Loupe => "Pick a colour",
            Tool::Ruler => "Measure",
            Tool::Capture => "Capture a region",
        })
        .on_pointer_move_local(|s: &mut State, e, _: &mut Tx| {
            if s.stage.as_ref().is_some_and(|st| st.from.is_none() || st.tool == Tool::Loupe) {
                pointer(s, e.x, e.y);
            }
        })
        .on_drag(|s: &mut State, d, tx| {
            pointer(s, d.x, d.y);
            let Some(st) = &mut s.stage else { return };
            match d.phase {
                Phase::Down => {
                    if st.tool != Tool::Loupe {
                        (st.from, st.done) = (Some(st.at), false);
                    }
                }
                Phase::Up if st.tool == Tool::Loupe => finish(s, tx),
                // A click without a drag marks nothing.
                Phase::Up => {
                    st.done = st.region().is_some_and(|r| r.2 > 2 || r.3 > 2);
                    if !st.done {
                        st.from = None;
                    }
                }
                Phase::Move => {}
            }
            crate::host::settle(s);
        });
    match st.tool {
        Tool::Loupe => {
            let side = (LENS * ZOOM) as f32;
            // Keep the lens on the screen and off the pixel being read.
            let left = if px + side + 40.0 > w { px - side - 24.0 } else { px + 24.0 };
            let top = if py + side + 70.0 > h { py - side - 60.0 } else { py + 24.0 };
            let mid = (LENS / 2 * ZOOM) as f32;
            let [r, g, b] = st.color(st.at.0, st.at.1).unwrap_or([0; 3]);
            out = out
                .child(cross(px, py))
                .child(
                    el().absolute(left, top)
                        .size(side, side)
                        .radius(side / 2.0)
                        .clip_rounded(side / 2.0)
                        .pixels_fit(&st.lens(), SurfaceFit::Stretch)
                        .inert()
                        .child(el().absolute(mid - 1.0, mid - 1.0).size(ZOOM as f32 + 2.0, ZOOM as f32 + 2.0).border(
                            1.5,
                            if u32::from(r) + u32::from(g) + u32::from(b) > 380 { ink().void } else { ink().bone },
                        )),
                )
                .child(
                    overlay::loupe(scale, side).absolute(left - overlay::LOUPE_RIM, top - overlay::LOUPE_RIM).inert(),
                )
                .child(tag(
                    left + side / 2.0 - 60.0,
                    top + side + overlay::LOUPE_RIM + 4.0,
                    row()
                        .gap(8.0)
                        .items_center()
                        .child(
                            el().size(14.0, 14.0)
                                .radius(4.0)
                                .fill(Color::srgb(u32::from_be_bytes([0, r, g, b])))
                                .border(1.0, ink().silver.alpha(0.4)),
                        )
                        .child(text(st.hex()).font(look::MONO).color(ink().bone)),
                ));
        }
        Tool::Ruler | Tool::Capture => {
            let region = st.region();
            let shade = ink().void.alpha(0.55);
            match region {
                None => {
                    out = out
                        .child(el().absolute(0.0, py).size(w, 1.0).fill(ink().silver.alpha(0.7)).inert())
                        .child(el().absolute(px, 0.0).size(1.0, h).fill(ink().silver.alpha(0.7)).inert())
                        .child(tag(
                            (px + 14.0).min(w - 130.0),
                            (py + 14.0).min(h - 50.0),
                            text(format!("{}, {}", st.at.0, st.at.1)).font(look::MONO).color(ink().bone),
                        ));
                }
                Some((l, t, rw, rh)) => {
                    let (l, t, r, b) = (l as f32 * k, t as f32 * k, (l + rw) as f32 * k, (t + rh) as f32 * k);
                    if st.tool == Tool::Capture {
                        for (x, y, w, h) in
                            [(0.0, 0.0, w, t), (0.0, b, w, h - b), (0.0, t, l, b - t), (r, t, w - r, b - t)]
                        {
                            if w > 0.0 && h > 0.0 {
                                out = out.child(el().absolute(x, y).size(w, h).fill(shade).inert());
                            }
                        }
                    }
                    let y = if b + 58.0 > h { t - 50.0 } else { b + 10.0 };
                    out = out
                        .child(
                            if st.tool == Tool::Ruler {
                                overlay::ruler((r - l).max(1.0), (b - t).max(1.0), 10.0 * k)
                            } else {
                                overlay::capture(scale, (r - l).max(1.0), (b - t).max(1.0))
                            }
                            .absolute(l, t)
                            .inert(),
                        )
                        .child(tag(
                            l.min(w - 160.0),
                            y.max(8.0),
                            text(format!("{rw} × {rh}")).font(look::MONO).color(ink().bone),
                        ));
                }
            }
        }
    }
    let help: &[(&str, &str)] = match (st.tool, st.done) {
        (Tool::Loupe, _) => &[("Click", "Copy the colour"), ("Arrows", "One pixel"), ("Esc", "Close")],
        (Tool::Ruler, false) => &[("Drag", "Measure"), ("Esc", "Close")],
        (Tool::Ruler, true) => &[("Enter", "Copy the size"), ("Arrows", "Adjust"), ("Esc", "Start over")],
        (Tool::Capture, false) => &[("Drag", "Choose a region"), ("Esc", "Close")],
        (Tool::Capture, true) => &[("Enter", "Copy the picture"), ("Ctrl S", "Save it"), ("Esc", "Start over")],
    };
    let mut bar = row().h(26.0).px(10.0).gap(24.0).items_center();
    for (key, what) in help {
        bar = bar.child(
            row()
                .gap(8.0)
                .items_center()
                .child(look::cap(key))
                .child(text(*what).font(look::NOTE).color(ink().bone).nowrap()),
        );
    }
    // Out of the way of whatever is at the top.
    let up = py > h * 0.8;
    out.child(row().absolute(0.0, if up { 24.0 } else { h - 68.0 }).w(w).center().inert().child(look::card(bar)))
}

fn tag(x: f32, y: f32, content: El) -> El {
    look::card(row().h(22.0).px(8.0).items_center().child(content)).absolute(x, y).inert()
}
fn cross(x: f32, y: f32) -> El {
    el().absolute(x - 9.0, y - 9.0)
        .size(18.0, 18.0)
        .inert()
        .child(el().absolute(8.5, 0.0).size(1.0, 6.0).fill(ink().bone))
        .child(el().absolute(8.5, 12.0).size(1.0, 6.0).fill(ink().bone))
        .child(el().absolute(0.0, 8.5).size(6.0, 1.0).fill(ink().bone))
        .child(el().absolute(12.0, 8.5).size(6.0, 1.0).fill(ink().bone))
}

fn find_pointer(s: &mut State, tx: &mut Tx) {
    // Without a card, a window that shows what is behind it takes Windows seconds: too late to help.
    if cfg!(windows) && !crate::thrift::has_card() {
        s.show(None, tx);
        return s.tell("Not on this computer", "The rings round the pointer need a graphics card.", tx);
    }
    s.hide();
    s.desk.deed(|os| {
        Some(match os.pointer() {
            Ok((x, y)) => News::Pointer { x, y },
            Err(e) => News::ScreenRefused(e.to_string()),
        })
    });
}

/// Rings that close in on the pointer, in a small window nothing can click.
pub fn rings(s: &mut State, x: i64, y: i64, tx: &mut Tx) {
    let holds = |r: &Rect| (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y);
    let unit = s.displays.iter().find(|d| holds(&d.frame)).map_or(1.0, |d| d.unit);
    let half = (f64::from(RINGS_SIZE) * unit / 2.0) as i64;
    s.rings_until = Some(tx.clock() + 1.3);
    let options = WindowOptions::default()
        .borderless(true)
        .transparent(true)
        .click_through(true)
        .always_on_top(true)
        .resizable(false)
        .min_size((0.0, 0.0))
        .position(((x - half) as i32, (y - half) as i32))
        .linux(|l| l.skip_taskbar(true))
        .windows(|o| o.skip_taskbar(true).no_activate(true));
    tx.open_shared_window(
        SharedWindowSpec::new(RINGS, "Pointer", (RINGS_SIZE, RINGS_SIZE), rings_view).options(options).poll(rings_poll),
    );
}

fn rings_poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    match s.rings_until {
        Some(t) if tx.clock() < t => {
            tx.wake_at(t);
            false
        }
        _ => {
            s.rings_until = None;
            overlay::forget();
            tx.close_window();
            true
        }
    }
}

pub fn rings_view(_: &State, cx: &mut Cx<State>) -> El {
    let rim = overlay::WREATH_RIM;
    el().key("rings")
        .w_full()
        .h_full()
        .role("image")
        .label("The pointer is here")
        .child(overlay::wreath(cx.env().scale, RINGS_SIZE - 2.0 * rim).absolute(0.0, 0.0).inert())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage(tool: Tool) -> Stage {
        let (w, h) = (20u32, 10u32);
        let rgba = (0..w * h).flat_map(|i| [(i % w * 10) as u8, (i / w * 20) as u8, 7, 255]).collect();
        Stage::new(Shot { tool, frame: Rect { x: 100, y: 0, w: 10, h: 5 }, width: w, height: h, rgba, at: (2, 1) })
    }

    #[test]
    fn the_pixel_under_the_pointer_is_the_one_read() {
        let mut st = stage(Tool::Loupe);
        assert_eq!(st.at, (4, 2), "a display at twice the scale has two pixels to a point");
        assert_eq!(st.hex(), "#282807");
        st.go(500, -3);
        assert_eq!(st.at, (19, 0));
    }

    #[test]
    fn a_region_dragged_backwards_is_the_same_region() {
        let mut st = stage(Tool::Capture);
        st.from = Some((10, 8));
        assert_eq!(st.region(), Some((4, 2, 6, 6)));
        let mut size = (0, 0);
        st.crop(st.region().unwrap()).with_rgba(|w, h, px| {
            size = (w, h);
            assert_eq!(&px[..3], &[40, 40, 7]);
        });
        assert_eq!(size, (6, 6));
    }
}
