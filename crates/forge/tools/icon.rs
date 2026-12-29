//! Draws the app icon: a cut garnet heart in a forged setting.
//!
//! `cargo run -p bloodshed-forge --example icon -- <out.pam> <pixels>`

use bloodshed_forge::smithy::crest::{assemble, canes, metal, seat, sheet, spike};
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, size] = &args[..] else { panic!("icon <out.pam> <pixels>") };
    let size: usize = size.parse().expect("pixels");
    let sheet = sheet();
    let mut strokes = Vec::new();
    seat(&sheet, &mut strokes);
    strokes.extend(canes(&sheet));
    spike(&sheet, &mut strokes);
    let mut f = std::io::BufWriter::new(std::fs::File::create(out).expect("write the icon"));
    write!(f, "P7\nWIDTH {size}\nHEIGHT {size}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").unwrap();
    f.write_all(&assemble(&sheet, true, &metal(&sheet, &strokes, size))).unwrap();
}
