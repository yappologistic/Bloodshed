//! The palette, as linear colours from sRGB hex. Contrast against [`VOID`] is in brackets.

use rune::Color;

const fn hex(r: f32, g: f32, b: f32) -> Color {
    Color { r, g, b, a: 1.0 }
}

/// `#080506`, what the window is hollowed out of.
pub const VOID: Color = hex(0.00243, 0.00152, 0.00182);
/// `#1A1416`, plain worked iron.
pub const IRON: Color = hex(0.01033, 0.00700, 0.00802);
/// `#A19598` (7:1), secondary text; still 4.5:1 while blood passes under it.
pub const ASH: Color = hex(0.35640, 0.29950, 0.31140);
/// `#EFE6DD` (16:1), body text.
pub const BONE: Color = hex(0.86316, 0.79130, 0.72306);
/// `#7A0A18`, the stone.
pub const GARNET: Color = hex(0.19462, 0.00304, 0.00913);
/// `#C4122B`, fresh blood. Never for text.
pub const ARTERIAL: Color = hex(0.55201, 0.00605, 0.02416);
/// `#E8703A` (6.6:1), warnings and the light from below.
pub const EMBER: Color = hex(0.80695, 0.16203, 0.04231);
/// `#C9CDD2` (12:1), hairlines and marks.
pub const SILVER: Color = hex(0.58408, 0.61050, 0.64448);
/// `#E4B7AE` (11:1), matched letters in a result: bone that has been near blood.
pub const MATCH: Color = hex(0.77582, 0.47353, 0.42327);
/// `#BFB0B1`, secondary text where it lies on blood at rest (4.8:1 against its brightest rim).
pub const ASH_ON_BLOOD: Color = hex(0.52100, 0.43400, 0.43900);
/// A hairline between sections.
pub const SEAM: Color = Color { r: 0.58408, g: 0.61050, b: 0.64448, a: 0.08 };

#[cfg(test)]
mod tests {
    use super::*;

    fn over(a: Color, l: f32) -> f32 {
        (0.2126 * a.r + 0.7152 * a.g + 0.0722 * a.b + 0.05) / (l + 0.05)
    }

    /// The brightest the blood gets, in linear luminance, as `pool.wgsl` limits it: while it
    /// moves, and at its rim at rest (measured from renders).
    const MOVING: f32 = 0.026;
    const RIM: f32 = 0.053;

    #[test]
    fn text_keeps_its_contrast() {
        let shader = include_str!("wgsl/pool.wgsl");
        assert!(shader.contains(&format!("mix({MOVING:.3}, 1.0")), "the shader's ceiling moved: measure again");
        let void = 0.2126 * VOID.r + 0.7152 * VOID.g + 0.0722 * VOID.b;
        for (name, c) in [("ash", ASH), ("bone", BONE), ("match", MATCH), ("ember", EMBER)] {
            assert!(over(c, void) >= 4.5, "{name} on void: {}", over(c, void));
        }
        assert!(over(ASH, MOVING) >= 4.5);
        assert!(over(ASH_ON_BLOOD, RIM) >= 4.5);
        assert!(over(BONE, MOVING) >= 7.0 && over(MATCH, MOVING) >= 4.5);
        assert!(over(BONE, void) > over(ASH, void) * 2.0, "labels must still lead");
    }
}
