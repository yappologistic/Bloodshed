//! Reading the screen and pressing keys.

use super::icons::header;
use super::process;
use super::util::{Pixels, failed, wait};
use super::window;
use crate::{Bitmap, Failure, Rect, Result};
use ::windows::Win32::Foundation::POINT;
use ::windows::Win32::Graphics::Gdi::{
    BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC,
    ReleaseDC, SRCCOPY, SelectObject,
};
use ::windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_LCONTROL, VK_LEFT, VK_LMENU,
    VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_V,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

/// Every display in one rectangle. Its corner is negative when a display sits left of or above the
/// primary one.
fn desktop() -> Rect {
    // SAFETY: plain integers.
    let m = |i| i64::from(unsafe { GetSystemMetrics(i) });
    Rect { x: m(SM_XVIRTUALSCREEN), y: m(SM_YVIRTUALSCREEN), w: m(SM_CXVIRTUALSCREEN), h: m(SM_CYVIRTUALSCREEN) }
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.w > 0 && a.h > 0 && a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The result is always the size asked for. Parts that no display shows are black.
pub fn capture(area: Option<Rect>) -> Result<Bitmap> {
    let _px = Pixels::enter();
    let desktop = desktop();
    let area = area.unwrap_or(desktop);
    if !overlaps(area, desktop) || area.w > 32_767 || area.h > 32_767 {
        return Err(Failure::Failed("That area is not on any display.".into()));
    }
    let (w, h) = (area.w as i32, area.h as i32);
    let mut rgba = Vec::new();
    // SAFETY: the section holds `w * h` four-byte pixels and stays alive until they are copied out;
    // every object made here is released on every path.
    let done = unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let done =
            CreateDIBSection(Some(memory), &header(w, h), DIB_RGB_COLORS, &mut bits, None, 0).and_then(|section| {
                let old = SelectObject(memory, section.into());
                // CAPTUREBLT includes layered windows such as tooltips and translucent panels.
                let copied =
                    BitBlt(memory, 0, 0, w, h, Some(screen), area.x as i32, area.y as i32, SRCCOPY | CAPTUREBLT);
                _ = GdiFlush();
                if copied.is_ok() {
                    rgba = std::slice::from_raw_parts(bits.cast::<u8>(), (area.w * area.h * 4) as usize).to_vec();
                }
                SelectObject(memory, old);
                _ = DeleteObject(section.into());
                copied
            });
        _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        done
    };
    done.map_err(|e| failed("The screen could not be read. It may be locked", &e))?;
    for p in rgba.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        p[3] = 255;
    }
    Ok(Bitmap { width: area.w as u32, height: area.h as u32, rgba })
}

pub fn pointer() -> Result<(i64, i64)> {
    let _px = Pixels::enter();
    let mut p = POINT::default();
    // SAFETY: writes one point.
    unsafe { GetCursorPos(&mut p) }.map_err(|e| failed("The pointer could not be found", &e))?;
    Ok((p.x.into(), p.y.into()))
}

/// A key code no keyboard has. Pressing it between a modifier's down and up keeps Windows from
/// opening the Start menu or an app's menu bar when that modifier is let go.
const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

const MODIFIERS: [VIRTUAL_KEY; 8] =
    [VK_LWIN, VK_RWIN, VK_LMENU, VK_RMENU, VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL];

fn key(code: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if [VK_LWIN, VK_RWIN, VK_RMENU, VK_RCONTROL, VK_LEFT].contains(&code) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    // Some apps read the hardware code instead of the virtual one.
    // SAFETY: plain integers.
    let scan = unsafe { MapVirtualKeyW(u32::from(code.0), MAPVK_VK_TO_VSC) } as u16;
    let ki = KEYBDINPUT { wVk: code, wScan: scan, dwFlags: flags, ..Default::default() };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

/// Lets go of what the user still holds from the hotkey, then presses Control and V, and Left
/// `back` times.
fn paste_keys(held: &[VIRTUAL_KEY], back: u32) -> Vec<(VIRTUAL_KEY, bool)> {
    let mut keys = Vec::new();
    if !held.is_empty() {
        keys.extend([(NOTHING, false), (NOTHING, true)]);
    }
    keys.extend(held.iter().map(|k| (*k, true)));
    keys.extend([(VK_LCONTROL, false), (VK_V, false), (VK_V, true), (VK_LCONTROL, true)]);
    keys.extend((0..back).flat_map(|_| [(VK_LEFT, false), (VK_LEFT, true)]));
    keys
}

pub fn paste(back: u32) -> Result<()> {
    let own = std::process::id();
    let ours = || window::pid(unsafe { GetForegroundWindow() }) == own;
    // Hiding our window hands the keyboard back, but not at once.
    if !wait(150, || !ours()) {
        let Some(target) = window::active_handle() else {
            return Err(Failure::Failed("There is no window to paste into.".into()));
        };
        window::raise(target)?;
    }
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() {
        return Err(Failure::Failed("There is no window to paste into.".into()));
    }
    // Windows would swallow the keys without a word.
    if process::is_above_us(window::pid(front)) {
        return Err(Failure::Permission(
            "That window runs as administrator, so Windows blocks the paste. The text is on the clipboard.".into(),
        ));
    }
    // SAFETY: plain integers; the inputs are a live slice of the size announced.
    let sent = unsafe {
        let held: Vec<_> = MODIFIERS.into_iter().filter(|k| GetAsyncKeyState(k.0.into()) < 0).collect();
        let keys: Vec<INPUT> = paste_keys(&held, back).into_iter().map(|(code, up)| key(code, up)).collect();
        SendInput(&keys, size_of::<INPUT>() as i32) as usize == keys.len()
    };
    if sent { Ok(()) } else { Err(Failure::Failed("Windows blocked the paste. The text is on the clipboard.".into())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_modifiers_are_let_go_before_the_shortcut() {
        let keys = paste_keys(&[VK_LWIN, VK_LSHIFT], 1);
        assert_eq!(
            keys,
            [
                (NOTHING, false),
                (NOTHING, true),
                (VK_LWIN, true),
                (VK_LSHIFT, true),
                (VK_LCONTROL, false),
                (VK_V, false),
                (VK_V, true),
                (VK_LCONTROL, true),
                (VK_LEFT, false),
                (VK_LEFT, true),
            ]
        );
        assert_eq!(paste_keys(&[], 0).len(), 4);
    }

    #[test]
    fn areas_left_of_the_primary_display_count() {
        let desktop = Rect { x: -1920, y: -200, w: 3840, h: 1280 };
        assert!(overlaps(Rect { x: -1900, y: -100, w: 10, h: 10 }, desktop));
        assert!(!overlaps(Rect { x: -1931, y: 0, w: 10, h: 10 }, desktop));
        assert!(!overlaps(Rect { x: 0, y: 0, w: 0, h: 10 }, desktop));
    }

    #[test]
    fn a_capture_is_opaque_and_the_size_asked_for() {
        let d = super::desktop();
        // Hangs over the corner of the desktop, so its origin is negative on every machine.
        let shot = capture(Some(Rect { x: d.x - 5, y: d.y - 3, w: 40, h: 30 })).unwrap();
        assert_eq!((shot.width, shot.height, shot.rgba.len()), (40, 30, 4800));
        assert!(shot.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        assert!(capture(Some(Rect { x: d.x + d.w, y: 0, w: 5, h: 5 })).is_err());
        let all = capture(None).unwrap();
        assert_eq!((i64::from(all.width), i64::from(all.height)), (d.w, d.h));
    }
}
