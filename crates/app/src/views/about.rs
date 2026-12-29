//! What this is, its version, and whose work it stands on.

use crate::look::{self, Press, ink};
use crate::ui;
use rune::{El, row, text};

pub const SITE: &str = env!("CARGO_PKG_REPOSITORY");

pub fn draw() -> El {
    let line = |t: String| text(t).font(look::BODY).color(ink().ash);
    ui::sheet("about")
        .center()
        .gap(8.0)
        .child(look::wordmark())
        .child(line(format!("Version {}", env!("CARGO_PKG_VERSION"))))
        .child(
            text("A launcher and desktop toolkit. The engine is written in Blood, the window in Rune.")
                .font(look::BODY)
                .color(ink().bone)
                .align(rune::Align::Center)
                .wrap()
                .max_w(420.0)
                .mt(12.0),
        )
        .child(
            text("Everything you search, copy and write stays on this computer.")
                .font(look::BODY)
                .color(ink().ash)
                .align(rune::Align::Center)
                .wrap()
                .max_w(420.0),
        )
        .child(
            row()
                .mt(18.0)
                .gap(10.0)
                .child(ui::button("about-site", "Source code", Press::Normal, |s, _| {
                    s.hide();
                    s.desk.os("open that link", |os| os.open_url(SITE));
                }))
                .child(ui::button("about-back", "Back", Press::Main, |s, tx| {
                    s.back(tx);
                })),
        )
}
