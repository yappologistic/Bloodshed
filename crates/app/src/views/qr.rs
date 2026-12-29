//! Turns text into a QR code to scan, copy or save.

use crate::api::{self, QrCode};
use crate::desk::{News, Slot};
use crate::look::{self, ink};
use crate::state::{Page, State, field};
use crate::ui;
use rune::{
    ClipboardContent, ClipboardImage, El, FileDialogOptions, Key, KeyEvent, Pixels, SurfaceFit, TextEdit, Tx, col, el,
    text,
};
use serde_json::json;

pub struct QrPage {
    pub input: TextEdit,
    asked: u64,
    pub code: Option<Pixels>,
    png: Vec<u8>,
    pub trouble: Option<String>,
}

impl QrPage {
    pub fn new(s: &mut State, arg: &str) -> Self {
        let mut page = Self { input: field(arg), asked: 0, code: None, png: vec![], trouble: None };
        if !arg.is_empty() {
            page.asked = s.call(Slot::Qr, api::name::QR, json!({ "text": arg }));
        }
        page
    }
}

fn page(s: &mut State) -> Option<&mut QrPage> {
    if let Page::Qr(p) = s.page_mut() { Some(p) } else { None }
}

fn ask(s: &mut State) {
    let Some(p) = page(s) else { return };
    p.trouble = None;
    let words = p.input.text.clone();
    if words.is_empty() {
        (p.code, p.asked) = (None, 0);
        return;
    }
    let seq = s.call(Slot::Qr, api::name::QR, json!({ "text": words }));
    if let Some(p) = page(s) {
        p.asked = seq;
    }
}

pub fn answer(s: &mut State, seq: u64, value: Result<QrCode, String>) {
    let Some(p) = page(s).filter(|p| p.asked == seq) else { return };
    match value {
        Ok(code) => {
            let (side, rgba) = paint(&code);
            let pixels = Pixels::from_rgba(side, side, rgba);
            p.png = pixels.to_png().unwrap_or_default();
            p.code = Some(pixels);
        }
        Err(why) => {
            p.code = None;
            p.trouble = Some(why);
        }
    }
}

/// Black on white with the four-module margin scanners need, at least 512 pixels wide.
pub fn paint(code: &QrCode) -> (u32, Vec<u8>) {
    let modules = code.size + 8;
    let k = 512_usize.div_ceil(modules);
    let side = modules * k;
    let mut out = vec![255; side * side * 4];
    for (y, line) in code.rows.iter().enumerate() {
        for (x, _) in line.bytes().enumerate().filter(|(_, c)| matches!(c, b'1' | b'#')) {
            for py in (y + 4) * k..(y + 5) * k {
                let at = (py * side + (x + 4) * k) * 4;
                if let Some(run) = out.get_mut(at..at + k * 4) {
                    for px in run.chunks_mut(4) {
                        px[..3].fill(0);
                    }
                }
            }
        }
    }
    (side as u32, out)
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = page(s) else { return false };
    match ev.key {
        Key::Enter if ev.mods.cmd && !tx.key_repeat() => {
            if let Some(image) = ClipboardImage::from_png(p.png.clone()) {
                tx.copy_rich(ClipboardContent::new("").with_image(image));
                s.tell("Code copied", "", tx);
            }
        }
        Key::Command('s') => {
            if p.code.is_none() {
                return true;
            }
            let png = p.png.clone();
            let options = FileDialogOptions {
                title: "Save the code".into(),
                file_name: Some("qr-code.png".into()),
                filters: vec![("Image".into(), vec!["png".into()])],
                ..Default::default()
            };
            tx.save_file(options, move |s: &mut State, picked, tx| {
                if let Some(path) = s.picked(picked, tx) {
                    s.desk.deed(move |_| {
                        Some(match std::fs::write(&path, png) {
                            Ok(()) => News::Told { title: "Saved".into(), body: path.display().to_string() },
                            Err(e) => News::Failed { what: "save the code".into(), why: e.to_string() },
                        })
                    });
                }
            });
        }
        _ => return false,
    }
    true
}

pub fn draw(p: &QrPage) -> El {
    let left = col().w(420.0).h_full().padding(18.0).child(ui::area(
        "qr-in",
        "Text or link",
        "Type or paste a link, a Wi-Fi password or any text",
        &p.input,
        |s| page(s).map(|p| &mut p.input),
        |s, _| ask(s),
    ));
    let right = el().w_full().h_full().center().child(match (&p.code, &p.trouble) {
        (_, Some(why)) => text(why.clone())
            .font(look::BODY)
            .color(ink().ember)
            .align(rune::Align::Center)
            .wrap()
            .max_w(280.0)
            .role("alert"),
        (Some(code), _) => el()
            .key("qr-code")
            .size(290.0, 290.0)
            .radius(8.0)
            .pixels_fit(code, SurfaceFit::Fit)
            .role("image")
            .label("QR code"),
        _ => col()
            .center()
            .gap(10.0)
            .child(look::glyph("qr", 44.0, ink().ash))
            .child(text("The code appears as you type").font(look::BODY).color(ink().ash)),
    });
    look::split(left, right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenes::machine::LINK;
    use bloodshed_engine::{Blood, Engine};

    /// Reads a painted code back, as a phone would.
    fn read(side: u32, rgba: &[u8]) -> String {
        let side = side as usize;
        let mut seen = rqrr::PreparedImage::prepare_from_greyscale(side, side, |x, y| rgba[(y * side + x) * 4]);
        let found = seen.detect_grids();
        assert_eq!(found.len(), 1);
        found[0].decode().unwrap().1
    }

    #[test]
    fn a_painted_code_reads_back_as_what_was_typed() {
        let dir = std::env::temp_dir().join(format!("bloodshed-qr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut engine = Blood::open(&dir).unwrap();
        let mut draw = |said: &str| -> QrCode {
            let answer = engine.call("qr", &json!({ "text": said }).to_string(), 0).unwrap();
            serde_json::from_value(api::unwrap(&answer).unwrap()).unwrap()
        };
        for said in [LINK, "Дякую! Побачимося у четвер.", "a"] {
            let (side, rgba) = paint(&draw(said));
            assert_eq!(read(side, &rgba), said);
        }
        assert_eq!(draw(LINK).rows.join("\n"), include_str!("../scenes/qr.txt").trim_end(), "the scene's code is real");
        drop(engine);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_code_keeps_its_margin_and_its_modules() {
        let (side, px) = paint(&QrCode { size: 21, rows: vec!["1".repeat(21); 21] });
        assert!(side >= 512 && side % 29 == 0);
        let k = side / 29;
        let at = |x: u32, y: u32| px[((y * side + x) * 4) as usize];
        assert_eq!(
            (at(0, 0), at(4 * k - 1, 4 * k), at(4 * k, 4 * k), at(25 * k - 1, 25 * k - 1), at(25 * k, 25 * k)),
            (255, 255, 0, 0, 255)
        );
    }
}
