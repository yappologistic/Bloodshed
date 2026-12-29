//! Draws the app icon: a cut garnet heart in a forged setting.
//!
//! `cargo run -p bloodshed-forge --example icon -- thorns|ribs|nail <out.pam> <pixels>`

use bloodshed_forge::smithy::crest::{SIDES, Sheet, assemble, canes, metal, seat, sheet, spike};
use bloodshed_forge::smithy::math::{V2, mix, step, v2};
use bloodshed_forge::smithy::stroke::{Arc4, Metal, Section, Stroke, boss, thorn, through};
use std::io::Write;

use Metal::{Gold, Iron};

/// Two great horns that make the outline, and ribs that close over the stone from them.
fn ribs(s: &Sheet) -> Vec<Stroke> {
    let mut out = Vec::new();
    seat(s, &mut out, 4.6, 0);
    for side in SIDES {
        let girth = |q: f32| 1.0 + 12.0 * step(0.0, 0.35, q) * (1.0 - step(0.45, 1.0, q)).powf(0.8);
        out.push(Stroke::new(Section::Blade, Iron).lift(1.0).weld(2.0).along(
            &s.run(0.02, 1.0, |q| 9.0 + 5.0 * (q * 3.1).sin(), side),
            girth,
            |q| 5.0 + 4.0 * q,
        ));
        // A second, slimmer horn rides on the shoulder and leaves it as a barb.
        let up = s.run(0.62, 0.16, |q| 12.0 + 26.0 * q * q, side);
        out.push(Stroke::new(Section::Blade, Iron).lift(1.0).weld(2.0).along(
            &up,
            |q| 0.4 + 7.0 * (1.0 - q).powf(0.8) * step(0.0, 0.25, q),
            |q| 4.0 + 4.0 * q,
        ));
        // Ribs.
        for (t, reach, g) in [(0.22, 62.0, 7.2), (0.43, 68.0, 7.4), (0.63, 50.0, 6.4), (0.80, 32.0, 5.0)] {
            let (root, away, along) = (s.rim(t, 10.0, side), s.away(t, side), s.along(t, side));
            let c = Arc4(
                root - along * 8.0,
                root - away * (reach * 0.15) - along * 20.0,
                root - away * (reach * 0.72) - along * 12.0,
                root - away * reach + along * 12.0,
            );
            out.push(Stroke::new(Section::Blade, Iron).lift(1.05).weld(1.5).along(
                &c.path(160),
                move |q| g * (0.6 + 0.4 * (q * 3.0).min(1.0)) * (1.0 - q.powf(2.2)) + 0.3,
                |q| 6.0 + 9.0 * step(0.0, 0.6, q),
            ));
            out.push(boss(root - along * 5.0, 3.1, 17.0, 0.9, Gold));
        }
        for (t, long, lean) in
            [(0.17, 40.0, -0.5), (0.33, 44.0, -0.2), (0.49, 40.0, 0.25), (0.64, 34.0, 0.5), (0.78, 27.0, 0.7)]
        {
            out.push(thorn(
                s.rim(t, 9.0, side),
                s.away(t, side) + s.along(t, side) * lean,
                long,
                8.0,
                -0.25 * side,
                5.0,
                Iron,
            ));
        }
    }
    spike(s, &mut out);
    out
}

/// A plain worn setting, and one long thorn driven through.
fn nail(s: &Sheet) -> (Vec<Stroke>, Vec<Stroke>) {
    let mut front = Vec::new();
    seat(s, &mut front, 8.5, 34);
    let cane = |p: &[V2], a: f32, b: f32, z: f32| {
        Stroke::new(Section::Blade, Iron).lift(1.0).along(
            &through(p, 70),
            move |q| mix(a, b, q.powf(1.3)) * step(-0.02, 0.34, q),
            move |_| z,
        )
    };
    let m = s.mid;
    front.push(cane(
        &[m + v2(140.0, -140.0), m + v2(108.0, -100.0), m + v2(62.0, -56.0), m + v2(24.0, -12.0)],
        13.0,
        9.0,
        12.0,
    ));
    front.push(thorn(m + v2(112.0, -104.0), v2(-0.5, -1.0), 34.0, 8.0, 0.25, 12.0, Iron));
    front.push(thorn(m + v2(90.0, -84.0), v2(1.0, 0.35), 36.0, 8.0, -0.25, 12.0, Iron));
    for i in 0..3 {
        let c = m + v2(74.0 - i as f32 * 4.6, -68.0 + i as f32 * 5.0);
        let path: Vec<V2> = (0..=40).map(|k| k as f32 / 20.0 - 1.0).map(|q| c + v2(0.74, 0.67) * (q * 13.0)).collect();
        front.push(Stroke::new(Section::Round, Gold).along(
            &path,
            |_| 2.6,
            |q| 12.0 + 13.0 * (1.0 - (2.0 * q - 1.0).powi(2)).max(0.0).sqrt(),
        ));
    }
    let back = vec![cane(
        &[m + v2(-30.0, 40.0), m + v2(-68.0, 82.0), m + v2(-104.0, 112.0), m + v2(-138.0, 134.0)],
        12.0,
        0.3,
        2.0,
    )];
    (back, front)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [kind, out, size] = &args[..] else { panic!("icon thorns|ribs|nail <out.pam> <pixels>") };
    let size: usize = size.parse().expect("pixels");
    let (sheet, back, front) = match kind.as_str() {
        "thorns" => {
            let s = sheet();
            let mut all = Vec::new();
            seat(&s, &mut all, 6.0, 40);
            all.extend(canes(&s));
            spike(&s, &mut all);
            (s, Vec::new(), all)
        }
        "ribs" => {
            let s = Sheet::new(v2(150.0, 146.0), 106.0);
            (Sheet::new(s.mid, s.k), Vec::new(), ribs(&s))
        }
        _ => {
            let s = Sheet::new(v2(150.0, 150.0), 112.0);
            let (b, f) = nail(&s);
            (s, b, f)
        }
    };
    let (back, front) = (metal(&sheet, &back, size), metal(&sheet, &front, size));
    let mut f = std::io::BufWriter::new(std::fs::File::create(out).expect("write the icon"));
    write!(f, "P7\nWIDTH {size}\nHEIGHT {size}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").unwrap();
    f.write_all(&assemble(&sheet, Some(&back), true, &front)).unwrap();
}
