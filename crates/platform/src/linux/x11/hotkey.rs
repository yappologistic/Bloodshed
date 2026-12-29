//! A hotkey that loses nothing typed after it. The server stops the keyboard at the very press and
//! keeps what follows. Once our window has the focus it hands all of it over, even a key that went
//! down before the hotkey came up.

use super::{X, broken, hang_up};
use crate::{Failure, Result};
use std::sync::Arc;
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{ConnectionExt as _, GrabMode22, GrabOwner, GrabType, KeyEventFlags};
use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, ModMask};

/// The keys by their place on the keyboard, whatever the layout prints on them: each row holds
/// neighbours, and begins with the number the kernel gives its first key.
const PLACES: [(u32, &str); 10] = [
    (1, "escape 1 2 3 4 5 6 7 8 9 0 minus equal backspace tab"),
    (16, "q w e r t y u i o p bracketleft bracketright enter"),
    (30, "a s d f g h j k l semicolon quote backquote"),
    (43, "backslash z x c v b n m comma period slash"),
    (57, "space"),
    (59, "f1 f2 f3 f4 f5 f6 f7 f8 f9 f10"),
    (87, "f11 f12"),
    (99, "printscreen"),
    (102, "home up pageup left right end down pagedown insert delete"),
    (183, "f13 f14 f15 f16 f17 f18 f19 f20 f21 f22 f23 f24"),
];
const NUM_LOCK: u32 = 0xff7f;
/// The server's core keyboard, which has always had this number. A grab on "all keyboards" would
/// stop the mouse and let the keys run.
const KEYBOARD: u16 = 3;

#[cfg(test)]
pub fn keys() -> Vec<&'static str> {
    PLACES.into_iter().flat_map(|(_, row)| row.split(' ')).collect()
}

/// The modifiers and the key of a chord such as `ctrl+shift+space`, as X counts them.
fn read(chord: &str) -> Option<(u32, u32)> {
    let mut mods = 0;
    let (held, key) = chord.rsplit_once('+').unwrap_or(("", chord));
    for name in held.split('+').filter(|name| !name.is_empty()) {
        mods |= u32::from(match name {
            "ctrl" => ModMask::CONTROL,
            "alt" => ModMask::M1,
            "shift" => ModMask::SHIFT,
            "super" => ModMask::M4,
            _ => return None,
        });
    }
    let place = |(first, row): (u32, &str)| row.split(' ').position(|name| name == key).map(|at| first + at as u32);
    // X counts from eight on.
    Some((mods, PLACES.into_iter().find_map(place)? + 8))
}

/// Dropping it gives the key back to everyone at once.
pub struct Hotkey {
    x: Arc<X>,
    key: u32,
    mods: Vec<u32>,
}

impl Hotkey {
    pub fn new(chord: &str, run: impl Fn() + Send + 'static) -> Result<Self> {
        let unknown = || Failure::Unsupported(format!("“{chord}” is not a hotkey this system knows."));
        let (held, key) = read(chord).ok_or_else(unknown)?;
        let x = X::open()?;
        x.conn.xinput_xi_query_version(2, 2).map_err(broken)?.reply().map_err(broken)?;
        // Num Lock and Caps Lock make no difference.
        let (caps, num) = (u32::from(ModMask::LOCK), x.modifier(NUM_LOCK)?);
        let mut mods = vec![held, held | caps, held | num, held | caps | num];
        mods.sort_unstable();
        mods.dedup();
        // This grab is only for others to run into: the server lets one of each kind have the same
        // key. The one after it hears the key, because the server asks the newest first.
        for held in &mods {
            let (conn, held, code) = (&x.conn, ModMask::from(*held as u16), key as u8);
            conn.grab_key(false, x.root, held, code, GrabMode::ASYNC, GrabMode::ASYNC)
                .map_err(broken)?
                .check()
                .map_err(|_| taken())?;
        }
        let refused = x
            .conn
            .xinput_xi_passive_grab_device(
                x11rb::CURRENT_TIME,
                x.root,
                x11rb::NONE,
                key,
                KEYBOARD,
                GrabType::KEYCODE,
                GrabMode22::SYNC,
                GrabMode::ASYNC,
                GrabOwner::NO_OWNER,
                // The press alone.
                &[1 << 2],
                &mods,
            )
            .map_err(broken)?
            .reply()
            .map_err(broken)?;
        // Closing the connection gives back whatever was granted.
        if !refused.modifiers.is_empty() {
            return Err(taken());
        }
        // It may be weeks until the next press.
        let x = Arc::new(X { _alarm: None, ..x });
        let heard = x.clone();
        std::thread::Builder::new()
            .name("hotkey".into())
            .stack_size(128 << 10)
            .spawn(move || listen(&heard, &run))
            .map_err(|e| Failure::Failed(e.to_string()))?;
        Ok(Self { x, key, mods })
    }
}
fn taken() -> Failure {
    Failure::Failed("another app already uses it".into())
}
impl Drop for Hotkey {
    fn drop(&mut self) {
        let conn = &self.x.conn;
        let _alarm = hang_up(conn.stream());
        _ = conn
            .xinput_xi_passive_ungrab_device(self.x.root, self.key, KEYBOARD, GrabType::KEYCODE, &self.mods)
            .map(|sent| sent.check());
        for held in &self.mods {
            let (key, held) = (self.key as u8, ModMask::from(*held as u16));
            _ = conn.ungrab_key(key, self.x.root, held).map(|sent| sent.check());
        }
        // This ends the thread that listens.
        _ = rustix::net::shutdown(conn.stream(), rustix::net::Shutdown::Both);
    }
}

fn listen(x: &X, run: &impl Fn()) {
    let mine = |windows: &[_]| x.describe(windows).iter().any(|w| w.pid == Some(std::process::id()));
    let ours = || x.focus().is_ok_and(|window| mine(&[window]));
    while let Ok(event) = x.conn.wait_for_event() {
        let Event::XinputKeyPress(press) = event else { continue };
        // Held down, it comes again and again, and means nothing new.
        if u32::from(press.flags) & u32::from(KeyEventFlags::KEY_REPEAT) == 0 {
            let closing = ours();
            if !closing {
                let mut shown = mine(&x.stack());
                run();
                // Until our window has the focus, or has gone because the key was to hide it. A
                // first picture without a graphics card takes a second or so, and longer than this
                // the desktop cannot be asked to wait.
                x.until(Duration::from_secs(2), || {
                    let before = std::mem::replace(&mut shown, mine(&x.stack()));
                    ours() || before && !shown
                });
            }
            x.let_go(press.deviceid);
            if closing {
                run();
            }
        } else {
            x.let_go(press.deviceid);
        }
    }
}

impl X {
    fn let_go(&self, keyboard: u16) {
        _ = self.conn.xinput_xi_ungrab_device(x11rb::CURRENT_TIME, keyboard).map(|sent| sent.check());
    }

    /// Which modifier the key with this symbol works as, if any.
    fn modifier(&self, symbol: u32) -> Result<u32> {
        let (first, last) = (self.conn.setup().min_keycode, self.conn.setup().max_keycode);
        let map = self.conn.get_keyboard_mapping(first, last - first + 1).map_err(broken)?.reply().map_err(broken)?;
        let of = self.conn.get_modifier_mapping().map_err(broken)?.reply().map_err(broken)?;
        let per = usize::from(map.keysyms_per_keycode).max(1);
        let has = |code: u8| {
            code >= first && map.keysyms.chunks(per).nth(usize::from(code - first)).is_some_and(|k| k.contains(&symbol))
        };
        let each = usize::from(of.keycodes_per_modifier()).max(1);
        Ok(of.keycodes.chunks(each).position(|codes| codes.iter().any(|c| has(*c))).map_or(0, |bit| 1 << bit))
    }
}
