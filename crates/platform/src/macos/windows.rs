//! Other apps' windows. The window server lists them front to back without asking anyone; reading
//! titles, focusing and moving goes through Accessibility, which the user has to allow.

use super::server::{Server, on_main};
use crate::shared::meet;
use crate::{Display, Failure, Record, Rect, Result, flag};
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication, NSScreen, NSWorkspace,
};
use objc2_application_services::{
    AXError, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElement, AXValue, AXValueType,
    kAXTrustedCheckOptionPrompt,
};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayMode, CGError, CGEvent,
    CGGetActiveDisplayList, CGMainDisplayID, CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::NSNumber;
use objc2_foundation::NSString;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

pub fn trusted() -> bool {
    // SAFETY: takes and returns plain values.
    unsafe { AXIsProcessTrusted() }
}

/// Shows the system's own explanation with a button to the right settings page.
pub fn ask_for_trust() {
    // SAFETY: a constant the framework defines, and the dictionary it documents for it.
    unsafe {
        let options = CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[CFBoolean::new(true)]);
        AXIsProcessTrustedWithOptions(Some(options.as_opaque()));
    }
}

pub fn need_trust() -> Result<()> {
    if trusted() {
        return Ok(());
    }
    Err(Failure::Permission("Allow Bloodshed under System Settings, Privacy & Security, Accessibility.".into()))
}

fn closed() -> Failure {
    Failure::Failed("That window has been closed.".into())
}

/// One line of the window server's list, which runs front to back.
#[derive(Clone, Debug)]
struct Line {
    id: u32,
    pid: i32,
    layer: i64,
    frame: Rect,
    owner: String,
}

fn window_server(_: Server, everywhere: bool) -> Vec<Line> {
    let mut options = CGWindowListOption::ExcludeDesktopElements;
    if !everywhere {
        options |= CGWindowListOption::OptionOnScreenOnly;
    }
    let Some(list) = CGWindowListCopyWindowInfo(options, 0) else { return vec![] };
    // SAFETY: documented to hold dictionaries with string keys.
    let list = unsafe { CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFType>>>(list) };
    list.iter()
        .filter_map(|entry| {
            let number = |d: &CFDictionary<CFString, CFType>, key: &'static str| {
                d.get(&CFString::from_static_str(key))?.downcast::<CFNumber>().ok()?.as_f64()
            };
            let n = |key| number(&entry, key).map(|v| v as i64);
            if number(&entry, "kCGWindowAlpha") == Some(0.0) {
                return None;
            }
            let bounds = entry.get(&CFString::from_static_str("kCGWindowBounds"))?.downcast::<CFDictionary>().ok()?;
            // SAFETY: documented to be string keys and numbers.
            let bounds = unsafe { CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(bounds) };
            let b = |key| number(&bounds, key).map(|v| v.round() as i64);
            let owner =
                entry.get(&CFString::from_static_str("kCGWindowOwnerName")).and_then(|v| v.downcast::<CFString>().ok());
            Some(Line {
                id: n("kCGWindowNumber")? as u32,
                pid: n("kCGWindowOwnerPID")? as i32,
                layer: n("kCGWindowLayer")?,
                frame: Rect { x: b("X")?, y: b("Y")?, w: b("Width")?, h: b("Height")? },
                owner: owner.map(|s| s.to_string()).unwrap_or_default(),
            })
        })
        .collect()
}

/// An element of another app's interface.
struct Element(CFRetained<AXUIElement>);

impl Element {
    fn app(pid: i32) -> Self {
        // SAFETY: any number is accepted; a wrong one fails on first use. The time limit keeps an
        // app that hangs from holding the whole list up.
        unsafe {
            let app = AXUIElement::new_application(pid);
            app.set_messaging_timeout(0.4);
            Self(app)
        }
    }

    fn get(&self, name: &'static str) -> Option<CFRetained<CFType>> {
        let mut value: *const CFType = std::ptr::null();
        // SAFETY: `value` is written only on success, and then owned by us.
        unsafe {
            let error = self.0.copy_attribute_value(&CFString::from_static_str(name), NonNull::from(&mut value));
            if error != AXError::Success {
                return None;
            }
            NonNull::new(value.cast_mut()).map(|v| CFRetained::from_raw(v))
        }
    }
    fn text(&self, name: &'static str) -> String {
        self.get(name).and_then(|v| v.downcast::<CFString>().ok()).map(|s| s.to_string()).unwrap_or_default()
    }
    fn yes(&self, name: &'static str) -> bool {
        self.get(name).and_then(|v| v.downcast::<CFBoolean>().ok()).is_some_and(|b| b.as_bool())
    }
    fn element(&self, name: &'static str) -> Option<Element> {
        self.get(name)?.downcast::<AXUIElement>().ok().map(Self)
    }

    fn set(&self, name: &'static str, value: &CFType) -> std::result::Result<(), AXError> {
        // SAFETY: both arguments are valid for the call.
        match unsafe { self.0.set_attribute_value(&CFString::from_static_str(name), value) } {
            AXError::Success => Ok(()),
            e => Err(e),
        }
    }

    fn windows(&self) -> Vec<Element> {
        let Some(list) = self.get("AXWindows").and_then(|v| v.downcast::<CFArray>().ok()) else { return vec![] };
        // SAFETY: an array of objects, each checked before use.
        let list = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(list) };
        list.iter().filter_map(|w| w.downcast::<AXUIElement>().ok()).map(Self).collect()
    }

    fn pid(&self) -> i32 {
        let mut pid = 0;
        // SAFETY: writes one number.
        unsafe { self.0.pid(NonNull::from(&mut pid)) };
        pid
    }

    fn frame(&self) -> Option<Rect> {
        let mut at = CGPoint { x: 0.0, y: 0.0 };
        let mut size = CGSize { width: 0.0, height: 0.0 };
        let (position, extent) =
            (self.get("AXPosition")?.downcast::<AXValue>().ok()?, self.get("AXSize")?.downcast::<AXValue>().ok()?);
        // SAFETY: each pointer is to the type named beside it, and a mismatch returns false.
        let read = unsafe {
            position.value(AXValueType::CGPoint, NonNull::from(&mut at).cast())
                && extent.value(AXValueType::CGSize, NonNull::from(&mut size).cast())
        };
        read.then(|| Rect {
            x: at.x.round() as i64,
            y: at.y.round() as i64,
            w: size.width.round() as i64,
            h: size.height.round() as i64,
        })
    }

    fn set_position(&self, to: Rect) {
        let mut at = CGPoint { x: to.x as f64, y: to.y as f64 };
        // SAFETY: the pointer is to the type named beside it and is copied.
        if let Some(value) = unsafe { AXValue::new(AXValueType::CGPoint, NonNull::from(&mut at).cast()) } {
            _ = self.set("AXPosition", &value);
        }
    }
    fn set_size(&self, to: Rect) {
        let mut size = CGSize { width: to.w.max(1) as f64, height: to.h.max(1) as f64 };
        // SAFETY: as above.
        if let Some(value) = unsafe { AXValue::new(AXValueType::CGSize, NonNull::from(&mut size).cast()) } {
            _ = self.set("AXSize", &value);
        }
    }

    /// The window server's number for this window. The function is not in any header, so it is looked
    /// up by name, and matching by place is the way out should it ever go.
    fn id(&self, server: &[Line]) -> Option<u32> {
        type GetWindow = unsafe extern "C" fn(*const AXUIElement, *mut u32) -> i32;
        static FOUND: std::sync::OnceLock<Option<GetWindow>> = std::sync::OnceLock::new();
        // SAFETY: the signature has been the same since it first appeared; null means absent.
        let get = FOUND.get_or_init(|| unsafe {
            let address = libc::dlsym(libc::RTLD_DEFAULT, c"_AXUIElementGetWindow".as_ptr());
            (!address.is_null()).then(|| std::mem::transmute::<*mut libc::c_void, GetWindow>(address))
        });
        let mut id = 0;
        // SAFETY: a live element and one number to write.
        if let Some(get) = get
            && unsafe { get(&*self.0, &mut id) } == 0
            && id != 0
        {
            return Some(id);
        }
        let (pid, frame) = (self.pid(), self.frame()?);
        server.iter().find(|l| l.pid == pid && l.frame == frame).map(|l| l.id)
    }

    fn record(&self, id: u32, app: &str, icon: &str, place: usize, active: bool) -> Record {
        let title = self.text("AXTitle");
        let mut flags = 0;
        if active {
            flags |= flag::ACTIVE;
        }
        if self.yes("AXMinimized") {
            flags |= flag::MINIMIZED;
        }
        Record {
            key: format!("mac:{}:{id}", self.pid()),
            title: if title.is_empty() { app.into() } else { title },
            subtitle: app.into(),
            keywords: app.into(),
            icon: icon.into(),
            stamp: place as u64,
            flags,
        }
    }
}

fn name_and_icon(pid: i32) -> (String, String) {
    let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else {
        return Default::default();
    };
    let icon = app.bundleURL().and_then(|u| u.path()).map(|p| p.to_string()).unwrap_or_default();
    (app.localizedName().map(|n| n.to_string()).unwrap_or_default(), icon)
}

/// The app that has the keyboard. Accessibility knows at once; the workspace only learns of a change
/// when the main thread next handles events.
pub fn front_pid(server: Server) -> Option<i32> {
    // SAFETY: plain creation.
    let system = Element(unsafe { AXUIElement::new_system_wide() });
    system
        .element("AXFocusedApplication")
        .map(|a| a.pid())
        .or_else(|| NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier()))
        .filter(|p| *p > 0)
        .or_else(|| window_server(server, false).iter().find(|l| l.layer == 0).map(|l| l.pid))
}

fn focused(server: Server) -> Option<Element> {
    let app = Element::app(front_pid(server)?);
    app.element("AXFocusedWindow").or_else(|| app.element("AXMainWindow"))
}

/// Front window first, then those that are minimised or on another space.
pub fn list(server: Server) -> Result<Vec<Record>> {
    need_trust()?;
    let me = std::process::id() as i32;
    let (front, everywhere) = (window_server(server, false), window_server(server, true));
    let mut pids: Vec<i32> = Vec::new();
    for line in front.iter().filter(|l| l.layer == 0) {
        if !pids.contains(&line.pid) {
            pids.push(line.pid);
        }
    }
    for app in NSWorkspace::sharedWorkspace().runningApplications().iter() {
        let pid = app.processIdentifier();
        if app.activationPolicy() == NSApplicationActivationPolicy::Regular && !pids.contains(&pid) {
            pids.push(pid);
        }
    }
    let active = focused(server).and_then(|w| w.id(&everywhere));
    let mut out: Vec<(usize, Record)> = Vec::new();
    for pid in pids.into_iter().filter(|p| *p != me && *p > 0) {
        let (name, icon) = name_and_icon(pid);
        for window in Element::app(pid).windows() {
            // Palettes, sheets and the like are not something to switch to.
            if !matches!(window.text("AXSubrole").as_str(), "" | "AXStandardWindow" | "AXDialog" | "AXFullScreenWindow")
            {
                continue;
            }
            let Some(id) = window.id(&everywhere) else { continue };
            let place = front.iter().position(|l| l.id == id).unwrap_or(usize::MAX);
            let owner = front.iter().find(|l| l.pid == pid).map(|l| l.owner.clone()).unwrap_or_default();
            let app = if name.is_empty() { &owner } else { &name };
            out.push((place, window.record(id, app, &icon, 0, active == Some(id))));
        }
    }
    out.sort_by_key(|(place, _)| *place);
    let count = out.len() as u64;
    Ok(out
        .into_iter()
        .enumerate()
        .map(|(i, (_, mut r))| {
            r.stamp = count - i as u64;
            r
        })
        .collect())
}

pub fn active(server: Server) -> Result<Option<Record>> {
    need_trust()?;
    let Some(window) = focused(server) else { return Ok(None) };
    let (name, icon) = name_and_icon(window.pid());
    Ok(window.id(&window_server(server, true)).map(|id| window.record(id, &name, &icon, 1, true)))
}

fn parse(key: &str) -> Option<(i32, u32)> {
    let (pid, id) = key.strip_prefix("mac:")?.split_once(':')?;
    Some((pid.parse().ok().filter(|p| *p > 0)?, id.parse().ok()?))
}

fn find(server: Server, key: &str) -> Result<Element> {
    need_trust()?;
    let (pid, id) = parse(key).ok_or_else(closed)?;
    let lines = window_server(server, true);
    Element::app(pid).windows().into_iter().find(|w| w.id(&lines) == Some(id)).ok_or_else(closed)
}

pub fn frame(server: Server, key: &str) -> Result<Rect> {
    find(server, key)?.frame().ok_or_else(closed)
}

pub fn focus(server: Server, key: &str) -> Result<()> {
    let window = find(server, key)?;
    let pid = window.pid();
    let yes = CFBoolean::new(true);
    if window.yes("AXMinimized") {
        _ = window.set("AXMinimized", CFBoolean::new(false));
    }
    _ = window.set("AXMain", yes);
    // SAFETY: a live element and a constant name.
    unsafe { window.0.perform_action(&CFString::from_static_str("AXRaise")) };
    // Asking the app itself works even when the system would not let us activate it.
    let asked = Element::app(pid).set("AXFrontmost", yes);
    let activated = NSRunningApplication::runningApplicationWithProcessIdentifier(pid).is_some_and(|app| {
        if app.isHidden() {
            app.unhide();
        }
        app.activateWithOptions(NSApplicationActivationOptions::empty())
    });
    if asked.is_ok() || activated {
        Ok(())
    } else {
        Err(Failure::Failed("That app does not come forward when asked.".into()))
    }
}

fn until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let began = Instant::now();
    loop {
        if done() {
            return true;
        }
        if began.elapsed() > limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

pub fn place(server: Server, key: &str, to: Rect) -> Result<()> {
    let window = find(server, key)?;
    let no = CFBoolean::new(false);
    if window.yes("AXFullScreen") {
        _ = window.set("AXFullScreen", no);
        // The way out of full screen is animated, and moves are ignored until it ends.
        until(Duration::from_secs(2), || !window.yes("AXFullScreen"));
        std::thread::sleep(Duration::from_millis(400));
    }
    // Some apps animate moves while this is on and end up in the wrong place.
    let app = Element::app(window.pid());
    let animated = app.yes("AXEnhancedUserInterface");
    if animated {
        _ = app.set("AXEnhancedUserInterface", no);
    }
    // The size is limited by the display the window is on, so it is set again after the move.
    window.set_size(to);
    window.set_position(to);
    window.set_size(to);
    let moved = until(Duration::from_millis(250), || window.frame().is_some_and(|f| (f.x, f.y) == (to.x, to.y)));
    if animated {
        _ = app.set("AXEnhancedUserInterface", CFBoolean::new(true));
    }
    if moved {
        return Ok(());
    }
    let now = window.frame().ok_or_else(closed)?;
    // Under the menu bar is where macOS never lets a window go; that is as good as it gets.
    if now.x == to.x && now.y > to.y && now.y - to.y < 60 {
        return Ok(());
    }
    Err(Failure::Failed("That window does not let itself be moved.".into()))
}

/// AppKit measures up from the bottom of the primary display, everything else here measures down
/// from its top.
fn flipped(primary_height: f64, x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { x: x.round() as i64, y: (primary_height - y - h).round() as i64, w: w.round() as i64, h: h.round() as i64 }
}

/// The whole points inside what is free. The Dock can end between two points, and a window asked to
/// reach under it is made smaller.
fn free_part(primary_height: f64, f: CGRect) -> Rect {
    let (x, y) = (f.origin.x.ceil(), f.origin.y.ceil());
    let (right, top) = ((f.origin.x + f.size.width).floor(), (f.origin.y + f.size.height).floor());
    flipped(primary_height, x, y, right - x, top - y)
}

/// What the menu bar and the Dock leave free. Only AppKit knows, and only on the main thread.
fn visible(_: Server, mtm: MainThreadMarker) -> Vec<(CGDirectDisplayID, Rect)> {
    let height = CGDisplayBounds(CGMainDisplayID()).size.height;
    NSScreen::screens(mtm)
        .iter()
        .filter_map(|screen| {
            let id = screen
                .deviceDescription()
                .objectForKey(&NSString::from_str("NSScreenNumber"))?
                .downcast::<NSNumber>()
                .ok()?
                .unsignedIntValue();
            Some((id, free_part(height, screen.visibleFrame())))
        })
        .collect()
}

pub fn displays(server: Server) -> Result<Vec<Display>> {
    let mut ids = [0; 32];
    let mut count = 0;
    // SAFETY: room for as many as is said.
    if unsafe { CGGetActiveDisplayList(32, ids.as_mut_ptr(), &mut count) } != CGError::Success {
        return Err(Failure::Failed("The displays could not be read.".into()));
    }
    let free = on_main(Duration::from_millis(700), move |main| visible(server, main)).unwrap_or_default();
    let main = CGMainDisplayID();
    let mut out: Vec<Display> = ids[..count as usize]
        .iter()
        .map(|&id| {
            let b = CGDisplayBounds(id);
            let frame = Rect {
                x: b.origin.x.round() as i64,
                y: b.origin.y.round() as i64,
                w: b.size.width.round() as i64,
                h: b.size.height.round() as i64,
            };
            let work_area =
                free.iter().find(|(other, _)| *other == id).and_then(|(_, r)| meet(*r, frame)).unwrap_or(frame);
            Display { id: id.to_string(), frame, work_area, scale: scale(server, id), primary: id == main }
        })
        .collect();
    out.sort_by_key(|d| !d.primary);
    if out.is_empty() {
        return Err(Failure::Failed("No display is connected.".into()));
    }
    Ok(out)
}

pub fn pointer(_: Server) -> Result<(i64, i64)> {
    let event = CGEvent::new(None).ok_or_else(|| Failure::Failed("macOS did not say where the pointer is.".into()))?;
    let at = CGEvent::location(Some(&event));
    Ok((at.x.floor() as i64, at.y.floor() as i64))
}

pub fn scale(_: Server, id: CGDirectDisplayID) -> f64 {
    let mode = CGDisplayCopyDisplayMode(id);
    let (points, pixels) = (CGDisplayMode::width(mode.as_deref()), CGDisplayMode::pixel_width(mode.as_deref()));
    if points > 0 && pixels > 0 { pixels as f64 / points as f64 } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dock_between_two_points_takes_both() {
        let free = CGRect::new(CGPoint::new(0.0, 59.5), CGSize::new(1024.0, 683.5));
        assert_eq!(free_part(768.0, free), Rect { x: 0, y: 25, w: 1024, h: 683 });
    }

    #[test]
    fn appkits_rectangles_are_turned_over() {
        // A 1440×900 primary with a 24 point menu bar and an 80 point Dock.
        assert_eq!(flipped(900.0, 0.0, 80.0, 1440.0, 796.0), Rect { x: 0, y: 24, w: 1440, h: 796 });
        // A taller display to the right, its bottom 300 points below the primary's.
        assert_eq!(flipped(900.0, 1440.0, -300.0, 1920.0, 1080.0), Rect { x: 1440, y: 120, w: 1920, h: 1080 });
    }

    #[test]
    fn keys_name_a_window_or_nothing() {
        assert_eq!(parse("mac:42:7"), Some((42, 7)));
        for bad in ["", "mac:42", "mac:-1:7", "mac:0:7", "x11:1"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn displays_have_a_primary_at_the_origin() {
        let all = displays(Server::for_a_test()).unwrap();
        assert!(all[0].primary && (all[0].frame.x, all[0].frame.y) == (0, 0) && all[0].scale >= 1.0, "{all:?}");
        assert_eq!(all.iter().filter(|d| d.primary).count(), 1);
    }

    #[test]
    fn the_window_server_answers_without_permission() {
        for line in window_server(Server::for_a_test(), true) {
            assert!(line.pid > 0 && line.id > 0, "{line:?}");
        }
    }
}
