//! Other apps' windows: finding, measuring, moving and raising them.

use super::icons;
use super::process;
use super::util::{Com, Pixels, failed, text, wait};
use crate::shared::{Edges, arrange, front_first};
use crate::{Display, Failure, Record, Rect, Result, flag};
use ::windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HWND, LPARAM, RECT};
use ::windows::Win32::Graphics::Dwm::{
    DWM_CLOAKED_SHELL, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use ::windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW,
    MonitorFromWindow,
};
use ::windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use ::windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use ::windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use ::windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use ::windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_MOUSE, SendInput};
use ::windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use ::windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use ::windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumChildWindows, EnumWindows, GA_ROOTOWNER, GW_OWNER, GWL_EXSTYLE,
    GWL_STYLE, GetAncestor, GetClassNameW, GetForegroundWindow, GetLastActivePopup, GetWindow, GetWindowLongPtrW,
    GetWindowPlacement, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, HWND_NOTOPMOST, HWND_TOPMOST,
    IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed, MONITORINFOF_PRIMARY, SW_RESTORE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindow,
    ShowWindowAsync, WINDOWPLACEMENT, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_THICKFRAME,
};
use ::windows::core::{BOOL, GUID, IUnknown};
use std::path::Path;

// Most calls below take a window that may close at any moment. Windows answers a stale handle with
// an error, never with memory unsafety, so each `unsafe` block states only what goes beyond that.

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `list` is the vector `top_level` or `children` borrows for the length of the walk.
    unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

/// Every top-level window, front to back.
pub fn top_level() -> Vec<HWND> {
    let mut all: Vec<HWND> = Vec::with_capacity(256);
    // SAFETY: the callback runs only during this call and gets a pointer to a live vector.
    unsafe {
        _ = EnumWindows(Some(collect), LPARAM(&raw mut all as isize));
    }
    all
}

fn children(window: HWND) -> Vec<HWND> {
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: as in `top_level`.
    unsafe {
        _ = EnumChildWindows(Some(window), Some(collect), LPARAM(&raw mut all as isize));
    }
    all
}

pub fn pid(window: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: writes one integer.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut pid));
    }
    pid
}

fn style(window: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(window, GWL_STYLE) as u32 }
}
fn ex_style(window: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 }
}

fn title(window: HWND) -> String {
    let mut buffer = [0u16; 1024];
    // SAFETY: for another process this reads the stored caption and never waits for that process.
    let len = unsafe { GetWindowTextW(window, &mut buffer) };
    text(&buffer[..len.max(0) as usize])
}

fn class(window: HWND) -> String {
    let mut buffer = [0u16; 256];
    let len = unsafe { GetClassNameW(window, &mut buffer) };
    text(&buffer[..len.max(0) as usize])
}

fn cloak(window: HWND) -> u32 {
    let mut value = 0u32;
    // SAFETY: the attribute is a 32-bit integer.
    unsafe {
        _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut value).cast(), 4);
    }
    value
}

/// The shell hides suspended store apps and windows on other desktops the same way. Only the
/// latter are windows the user has open.
fn is_elsewhere(window: HWND, desktops: Option<&IVirtualDesktopManager>) -> bool {
    let Some(d) = desktops else { return false };
    // SAFETY: plain COM calls on a live interface.
    unsafe {
        d.IsWindowOnCurrentVirtualDesktop(window).is_ok_and(|here| !here.as_bool())
            && d.GetWindowDesktopId(window).is_ok_and(|id| id != GUID::zeroed())
    }
}

/// Whether the user would call this one of their windows.
fn is_app_window(window: HWND, desktops: Option<&IVirtualDesktopManager>) -> bool {
    if !unsafe { IsWindowVisible(window) }.as_bool() {
        return false;
    }
    let ex = ex_style(window);
    if ex & WS_EX_APPWINDOW.0 == 0 {
        if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
            return false;
        }
        let owner = unsafe { GetWindow(window, GW_OWNER) }.unwrap_or_default();
        if !owner.is_invalid() && unsafe { IsWindowVisible(owner) }.as_bool() {
            return false;
        }
    }
    let class = class(window);
    if matches!(
        class.as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow"
    ) {
        return false;
    }
    match cloak(window) {
        0 => {}
        DWM_CLOAKED_SHELL if is_elsewhere(window, desktops) => {}
        _ => return false,
    }
    !title(window).is_empty()
}

fn desktops() -> Option<IVirtualDesktopManager> {
    // SAFETY: COM is entered by the caller.
    unsafe { CoCreateInstance(&VirtualDesktopManager, None::<&IUnknown>, CLSCTX_INPROC_SERVER) }.ok()
}

/// App windows that are not ours, front to back.
fn others() -> Vec<HWND> {
    let (own, desktops) = (std::process::id(), desktops());
    top_level().into_iter().filter(|w| pid(*w) != own && is_app_window(*w, desktops.as_ref())).collect()
}

/// Store apps draw inside a frame that belongs to a host process; the app is in a child window.
fn real_pid(window: HWND) -> u32 {
    let host = pid(window);
    if class(window) != "ApplicationFrameWindow" {
        return host;
    }
    children(window).into_iter().map(pid).find(|p| *p != host).unwrap_or(host)
}

fn app_id(window: HWND) -> Option<String> {
    // SAFETY: the variant is freed by its own drop.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(window).ok()?;
        let id = store.GetValue(&PKEY_AppUserModel_ID).ok()?.to_string();
        (id.contains('!')).then_some(id)
    }
}

fn record(window: HWND, front: HWND, place: u64, cache: &Path) -> Record {
    let path = process::path_of(real_pid(window));
    let icon = match app_id(window) {
        Some(id) => icons::icon(cache, &format!(r"shell:AppsFolder\{id}"), 0),
        None if path.is_empty() => String::new(),
        None => icons::icon(cache, &path, super::util::modified(Path::new(&path))),
    };
    let bit = |on: bool, bit: u32| if on { bit } else { 0 };
    Record {
        key: key_of(window),
        title: title(window),
        subtitle: process::describe(&path),
        keywords: Path::new(&path).file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned(),
        icon,
        stamp: place,
        flags: bit(window == front, flag::ACTIVE)
            | bit(unsafe { IsIconic(window) }.as_bool(), flag::MINIMIZED)
            | bit(ex_style(window) & WS_EX_TOPMOST.0 != 0, flag::ON_TOP),
    }
}

fn key_of(window: HWND) -> String {
    format!("{:x}", window.0 as usize)
}

fn find(key: &str) -> Result<HWND> {
    let closed = || Failure::Failed("That window has closed.".into());
    let window = HWND(usize::from_str_radix(key, 16).map_err(|_| closed())? as *mut _);
    if window.is_invalid() || !unsafe { IsWindow(Some(window)) }.as_bool() {
        return Err(closed());
    }
    Ok(window)
}

/// Puts our opening window in front as soon as it is there. The toolkit does it only with the first
/// picture, and until then what is typed goes to the app behind. From here on it waits for us.
pub fn welcome() {
    let me = std::process::id();
    wait(500, || {
        // A refused request would keep our window behind the others, so ask first.
        if pid(unsafe { GetForegroundWindow() }) != me
            && let Some(ours) =
                top_level().into_iter().find(|w| pid(*w) == me && unsafe { IsWindowVisible(*w) }.as_bool())
            && unsafe { AllowSetForegroundWindow(me) }.is_ok()
        {
            _ = unsafe { SetForegroundWindow(ours) };
        }
        pid(unsafe { GetForegroundWindow() }) == me
    });
}

/// Checks everything that would make a change to this window silently do nothing.
fn changeable(window: HWND) -> Result<()> {
    if process::is_above_us(pid(window)) {
        return Err(above(window));
    }
    if unsafe { IsHungAppWindow(window) }.as_bool() {
        return Err(Failure::Failed(format!("{} is not responding.", title(window))));
    }
    Ok(())
}

fn above(window: HWND) -> Failure {
    Failure::Permission(format!(
        "{} runs as administrator. Windows lets Bloodshed control it only if Bloodshed does too.",
        title(window),
    ))
}

/// The window the user was in: the foreground one, or the one behind Bloodshed when it is open.
pub fn active_handle() -> Option<HWND> {
    let _com = Com::enter();
    let front = unsafe { GetForegroundWindow() };
    if !front.is_invalid() && pid(front) != std::process::id() {
        let root = unsafe { GetAncestor(front, GA_ROOTOWNER) };
        let root = if root.is_invalid() { front } else { root };
        if is_app_window(root, desktops().as_ref()) {
            return Some(root);
        }
    }
    others().into_iter().find(|w| !unsafe { IsIconic(*w) }.as_bool())
}

pub fn list(cache: &Path) -> Result<Vec<Record>> {
    let _com = Com::enter();
    let front = active_handle().unwrap_or_default();
    Ok(front_first(others().into_iter().map(|w| record(w, front, 0, cache)).collect()))
}

pub fn active(cache: &Path) -> Result<Option<Record>> {
    let _com = Com::enter();
    Ok(active_handle().map(|w| record(w, w, others().len() as u64, cache)))
}

pub fn from_rect(r: RECT) -> Rect {
    Rect {
        x: r.left.into(),
        y: r.top.into(),
        w: i64::from(r.right) - i64::from(r.left),
        h: i64::from(r.bottom) - i64::from(r.top),
    }
}

fn outer(window: HWND) -> Result<Rect> {
    let mut r = RECT::default();
    // SAFETY: writes one rectangle.
    unsafe { GetWindowRect(window, &mut r) }.map_err(|e| failed("The window could not be measured", &e))?;
    Ok(from_rect(r))
}

/// What the eye sees. Windows adds an invisible border around it for resizing.
fn seen(window: HWND) -> Result<Rect> {
    let mut r = RECT::default();
    // SAFETY: the attribute is a rectangle of this size.
    let got = unsafe {
        DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32)
    };
    match got {
        Ok(()) if r.right > r.left && r.bottom > r.top => Ok(from_rect(r)),
        _ => outer(window),
    }
}

/// Where `SetWindowPos` must put a window so that its visible edge lands on `to`.
fn with_border(to: Rect, outer: Rect, seen: Rect) -> Rect {
    let border = Edges::between(outer, seen);
    // A border is a few pixels. Anything else is a measurement taken in the middle of an animation.
    if [border.left, border.top, border.right, border.bottom].iter().any(|b| !(-2..=64).contains(b)) {
        return to;
    }
    border.around(to)
}

pub fn frame(key: &str) -> Result<Rect> {
    let _px = Pixels::enter();
    let window = find(key)?;
    if !unsafe { IsIconic(window) }.as_bool() {
        return seen(window);
    }
    // A minimised window sits far off screen. Report where it will come back.
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: the structure announces its own size.
    unsafe { GetWindowPlacement(window, &mut p) }.map_err(|e| failed("The window could not be measured", &e))?;
    let mut r = from_rect(p.rcNormalPosition);
    // That rectangle is relative to the work area, everything else here to the screen.
    if let Some(m) = monitor(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) }) {
        r.x += m.work_area.x - m.frame.x;
        r.y += m.work_area.y - m.frame.y;
    }
    Ok(r)
}

pub fn place(key: &str, to: Rect) -> Result<()> {
    let _px = Pixels::enter();
    let window = find(key)?;
    let small = |v: i64| (-32_768..=32_767).contains(&v);
    if to.w < 1 || to.h < 1 || ![to.x, to.y, to.w, to.h].into_iter().all(small) {
        return Err(Failure::Failed("That is not a place on the screen.".into()));
    }
    changeable(window)?;
    if unsafe { IsZoomed(window).as_bool() || IsIconic(window).as_bool() } {
        // SAFETY: the owner is responding, so this returns once it has restored the window.
        unsafe {
            _ = ShowWindow(window, SW_RESTORE);
        }
        wait(400, || !unsafe { IsZoomed(window).as_bool() || IsIconic(window).as_bool() });
    }
    // A dialog that cannot be resized is centred in the space instead of being torn open.
    let to = if style(window) & WS_THICKFRAME.0 != 0 { to } else { centred(seen(window)?, to) };
    let mut last = None;
    // Entering a monitor with another scale resizes the window and its border, so measure again.
    for _ in 0..5 {
        let r = with_border(to, outer(window)?, seen(window)?);
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        // SAFETY: plain integers; the owner is responding.
        unsafe { SetWindowPos(window, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, flags) }.map_err(|e| {
            if e.code() == ERROR_ACCESS_DENIED.to_hresult() {
                above(window)
            } else {
                failed("The window did not move", &e)
            }
        })?;
        let now = seen(window)?;
        // Apps may enforce a minimum size, in which case asking again changes nothing.
        if now == to || last == Some(now) {
            break;
        }
        last = Some(now);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let now = seen(window)?;
    if (now.x - to.x).abs() > to.w || (now.y - to.y).abs() > to.h {
        return Err(Failure::Failed(format!("{} did not move.", title(window))));
    }
    Ok(())
}

fn centred(from: Rect, to: Rect) -> Rect {
    Rect { x: to.x + (to.w - from.w).max(0) / 2, y: to.y + (to.h - from.h).max(0) / 2, w: from.w, h: from.h }
}

pub fn set_on_top(key: &str, on: bool) -> Result<()> {
    let window = find(key)?;
    changeable(window)?;
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: plain integers.
    unsafe { SetWindowPos(window, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }
        .map_err(|e| failed("The window did not change", &e))?;
    if wait(200, || (ex_style(window) & WS_EX_TOPMOST.0 != 0) == on) {
        return Ok(());
    }
    Err(Failure::Failed(format!("{} put itself back.", title(window))))
}

pub fn focus(key: &str) -> Result<()> {
    raise(find(key)?)
}

fn in_front(window: HWND) -> bool {
    // SAFETY: handles only.
    unsafe {
        let front = GetForegroundWindow();
        !front.is_invalid()
            && (front == window || GetAncestor(front, GA_ROOTOWNER) == GetAncestor(window, GA_ROOTOWNER))
    }
}

pub fn raise(window: HWND) -> Result<()> {
    // SAFETY: handles and plain integers; the attached thread is always detached again.
    unsafe {
        if IsIconic(window).as_bool() {
            _ = ShowWindowAsync(window, SW_RESTORE);
            wait(400, || !IsIconic(window).as_bool());
        }
        if in_front(window) {
            return Ok(());
        }
        // A dialog of the window takes the keyboard in its place.
        let popup = GetLastActivePopup(window);
        let target = if !popup.is_invalid() && IsWindowVisible(popup).as_bool() { popup } else { window };
        if SetForegroundWindow(target).as_bool() && wait(120, || in_front(window)) {
            return Ok(());
        }
        // Windows gives the foreground only to the process that had the last input. An empty mouse
        // event, which moves nothing and presses nothing, makes that this one.
        let nudge = INPUT { r#type: INPUT_MOUSE, ..Default::default() };
        SendInput(&[nudge], size_of::<INPUT>() as i32);
        if SetForegroundWindow(target).as_bool() && wait(120, || in_front(window)) {
            return Ok(());
        }
        // Last resort: borrow the foreground thread's input state for a moment.
        let front = GetForegroundWindow();
        let (ours, theirs) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, None));
        if theirs != 0
            && theirs != ours
            && !IsHungAppWindow(front).as_bool()
            && AttachThreadInput(ours, theirs, true).as_bool()
        {
            _ = BringWindowToTop(target);
            _ = SetForegroundWindow(target);
            _ = AttachThreadInput(ours, theirs, false);
        }
    }
    if wait(250, || in_front(window)) {
        return Ok(());
    }
    if process::is_above_us(pid(window)) {
        return Err(above(window));
    }
    Err(Failure::Failed(format!("Windows kept {} in the background.", title(window))))
}

unsafe extern "system" fn collect_monitor(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    // SAFETY: `list` is the vector `displays` borrows for the length of the walk.
    unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(m) };
    true.into()
}

fn monitor(m: HMONITOR) -> Option<Display> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let (mut dpi, mut same) = (96, 96);
    // SAFETY: the size announces the longer structure, which starts with the shorter one.
    unsafe {
        if !GetMonitorInfoW(m, (&raw mut info).cast::<MONITORINFO>()).as_bool() {
            return None;
        }
        _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    Some(Display {
        id: text(&info.szDevice),
        frame: from_rect(info.monitorInfo.rcMonitor),
        work_area: from_rect(info.monitorInfo.rcWork),
        scale: f64::from(dpi) / 96.0,
        unit: f64::from(dpi) / 96.0,
        primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}

pub fn displays() -> Result<Vec<Display>> {
    let _px = Pixels::enter();
    let mut all: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback runs only during this call and gets a pointer to a live vector.
    unsafe {
        _ = EnumDisplayMonitors(None, None, Some(collect_monitor), LPARAM(&raw mut all as isize));
    }
    arrange(all.into_iter().filter_map(monitor).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    const fn r(x: i64, y: i64, w: i64, h: i64) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn the_invisible_border_is_added_around_the_target() {
        // Seven pixels left, right and below; none on top. The usual shape at 100 %.
        let (outer, seen) = (r(93, 100, 814, 607), r(100, 100, 800, 600));
        assert_eq!(with_border(r(-1920, 0, 960, 1040), outer, seen), r(-1927, 0, 974, 1047));
    }

    #[test]
    fn a_wild_measurement_is_ignored() {
        assert_eq!(with_border(r(0, 0, 10, 10), r(0, 0, 900, 900), r(0, 0, 100, 100)), r(0, 0, 10, 10));
    }

    #[test]
    fn a_fixed_dialog_is_centred_and_a_large_one_keeps_its_corner() {
        assert_eq!(centred(r(5, 5, 200, 100), r(1000, 0, 400, 300)), r(1100, 100, 200, 100));
        assert_eq!(centred(r(5, 5, 900, 100), r(1000, 0, 400, 300)), r(1000, 100, 900, 100));
    }

    #[test]
    fn stale_and_silly_keys_are_closed_windows() {
        for key in ["", "0", "zz", "-1", "ffffffffffffffffff", "7ffffffe"] {
            assert_eq!(find(key), Err(Failure::Failed("That window has closed.".into())), "{key}");
        }
    }
}
