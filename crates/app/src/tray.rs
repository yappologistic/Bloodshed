//! The small icon by the clock, for people who look for one.

use crate::cli::{self, Order};
use crate::state::State;
use rune::{AppHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx};

/// A Mac ends a program that asks for one before it is connected to the window server. Only the
/// running event loop gives out a [`Tx`], so holding one shows that it is.
pub fn start(me: AppHandle<State>, _: &Tx) {
    let item = |id: &str, label: &str| TrayItem::Action { id: id.into(), label: label.into(), enabled: true };
    let menu = vec![
        item("show", "Show Bloodshed"),
        item("clipboard", "Clipboard history"),
        item("settings", "Settings"),
        TrayItem::Separator,
        item("quit", "Quit"),
    ];
    let (side, rgba) = drop_icon();
    let spec =
        TraySpec::new("bloodshed", "Bloodshed", TrayIcon::rgba(side, side, rgba)).tooltip("Bloodshed").menu(menu);
    let tray = Tray::new(spec, move |event| {
        let (order, token) = match event {
            TrayEvent::Activate { token } => (Order::Toggle, token),
            TrayEvent::Menu(id) => (
                match id.as_str() {
                    "show" => Order::Show,
                    "quit" => Order::Quit,
                    other => Order::Run(other.into()),
                },
                None,
            ),
            _ => return,
        };
        me.update(move |s, tx| cli::obey(s, order, token, None, tx));
    });
    // It lives as long as the app does.
    std::mem::forget(tray);
}

/// A drop of blood, 44 pixels square, drawn as the union of a circle and the cone above it.
fn drop_icon() -> (u32, Vec<u8>) {
    const SIDE: u32 = 44;
    let mut out = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for i in 0..SIDE * SIDE {
        let mut hit = 0;
        for sub in 0..16 {
            let (x, y) = (
                (i % SIDE) as f32 + (sub % 4) as f32 / 4.0 + 0.125 - 22.0,
                (i / SIDE) as f32 + (sub / 4) as f32 / 4.0 + 0.125,
            );
            let t = (y - 3.0) / 25.0;
            let round = x * x + (y - 28.0) * (y - 28.0) <= 169.0;
            let neck = (0.0..=1.0).contains(&t) && x.abs() <= 12.6 * t * (0.45 + 0.55 * t);
            hit += u32::from(round || neck);
        }
        out.extend_from_slice(&[196, 18, 43, (hit * 255 / 16) as u8]);
    }
    (SIDE, out)
}
