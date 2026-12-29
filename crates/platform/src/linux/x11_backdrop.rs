//! What an X11 window shows between appearing and its first picture.

use super::limit::reach;
use crate::{Failure, Result};
use std::path::Path;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _};
use x11rb::reexports::x11rb_protocol::parse_display::{ConnectAddress, parse_display};
use x11rb::reexports::x11rb_protocol::xauth::get_auth;
use x11rb::rust_connection::{DefaultStream, RustConnection};
use x11rb::wrapper::ConnectionExt as _;

/// Takes the background from every window of ours that has not been shown yet. The server paints it
/// when a window appears; without one, what was on the screen stays until the first picture.
pub fn clear() -> Result<()> {
    try_clear().map_err(|e| Failure::Failed(format!("Could not reach the X server: {e}")))
}

fn try_clear() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let display = parse_display(None)?;
    // A server elsewhere is too slow to ask while a window waits to be shown.
    let local = display.connect_instruction().find_map(|address| match address {
        ConnectAddress::Socket(path) => reach(Path::new(&path)).ok(),
        _ => None,
    });
    let (stream, _alarm) = local.ok_or("no server on this computer took the call")?;
    let (stream, (family, address)) = DefaultStream::from_unix_stream(stream)?;
    // Without a password file, the server may still let us in.
    let (name, data) = get_auth(family, &address, display.display).ok().flatten().unwrap_or_default();
    let conn = RustConnection::connect_to_stream_with_auth_info(stream, display.screen.into(), name, data)?;

    let pid = conn.intern_atom(false, b"_NET_WM_PID")?.reply()?.atom;
    let none = ChangeWindowAttributesAux::new().background_pixmap(x11rb::NONE);
    let mut found = false;
    // The window manager lists only windows that were shown. The others are right below the root.
    for root in conn.setup().roots.iter().map(|screen| screen.root) {
        let windows = conn.query_tree(root)?.reply()?.children;
        let owners = windows.iter().map(|&w| conn.get_property(false, w, pid, AtomEnum::CARDINAL, 0, 1));
        for (window, owner) in windows.iter().zip(owners.collect::<Vec<_>>()) {
            // One that is gone by now has no owner.
            let owner = owner?.reply().ok().and_then(|found| found.value32()?.next());
            if owner == Some(std::process::id()) {
                conn.change_window_attributes(*window, &none)?;
                found = true;
            }
        }
    }
    conn.sync()?;
    if found { Ok(()) } else { Err("no window of ours is there yet".into()) }
}
