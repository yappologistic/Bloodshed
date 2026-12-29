//! The palette, as linear colours. Every skin has its own [`Ink`]; the constants are garnet's,
//! from sRGB hex, with their contrast against [`VOID`] in brackets.

use rune::Color;

const fn hex(r: f32, g: f32, b: f32) -> Color {
    rgb(r, g, b)
}
pub(crate) const fn rgb(r: f32, g: f32, b: f32) -> Color {
    Color { r, g, b, a: 1.0 }
}

/// The colours of a skin, by the names they have in garnet. See the constants for what each is
/// for; read the ones being worn with [`crate::ink()`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub void: Color,
    pub iron: Color,
    pub ash: Color,
    pub bone: Color,
    pub garnet: Color,
    pub arterial: Color,
    pub ember: Color,
    pub silver: Color,
    pub matched: Color,
    pub ash_on_blood: Color,
    pub seam: Color,
}

pub(crate) const GARNET_INK: Ink = Ink {
    void: VOID,
    iron: IRON,
    ash: ASH,
    bone: BONE,
    garnet: GARNET,
    arterial: ARTERIAL,
    ember: EMBER,
    silver: SILVER,
    matched: MATCH,
    ash_on_blood: ASH_ON_BLOOD,
    seam: SEAM,
};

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

/// The most a surface with text on it may shine, in linear luminance. The shaders are held to
/// these on their last line, so they are true of every pixel at every moment.
///
/// Blood that runs under any row while it moves.
pub(crate) const BLOOD: f32 = 0.0285;
/// Blood that lies or rises in the selected row, with only that row's text on it. The outermost
/// 0.06 of a row's height, above and below, is free to shine: rows keep their text out of it.
pub(crate) const ROW: f32 = 0.060;
/// A button, field, card or key under its label.
pub(crate) const LABEL: f32 = 0.10;

#[cfg(test)]
pub(crate) fn luminance(c: Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::{grey, red};
    use crate::smithy::{slab, still};

    /// Every ink on everything it can lie on, in every skin. Ember is for the panel only, and in
    /// `Low` blood never passes under another row. This is the whole domain: each
    /// surface is held to its ceiling, and contrast only falls as the surface gets brighter.
    #[test]
    fn text_keeps_its_contrast() {
        // A colour is rounded to a byte on its way out: half a step more, at worst.
        let shown = |most: f32| {
            let srgb = crate::smithy::light::to_srgb(most) + 0.5 / 255.0;
            ((srgb + 0.055) / 1.055).powf(2.4)
        };
        for skin in crate::Skin::ALL {
            let (i, key) = (skin.ink(), skin.key());
            let any = [("ash", i.ash), ("bone", i.bone), ("match", i.matched), ("ember", i.ember)];
            let row = [("bone", i.bone), ("match", i.matched), ("ash on blood", i.ash_on_blood)];
            let label = [("bone", i.bone)];
            let m = skin.matter();
            let surfaces = [
                ("void", luminance(i.void), &any[..]),
                ("slab", slab::CEILING, &any),
                ("blood", BLOOD, &any[..3]),
                ("baked blood", still::CEILING, &row),
                ("painted fill", luminance(m.dyed(crate::blood::SHALLOW)), &row),
                ("painted iron", luminance(m.plated(grey(0.034))), &label),
                ("painted enamel", luminance(m.dyed(red(0.17))), &label),
                ("blood in its row", ROW, &row),
                ("label", LABEL, &label),
            ];
            for (on, most, inks) in surfaces {
                for (name, c) in inks {
                    let ratio = (luminance(*c) + 0.05) / (shown(most) + 0.05);
                    assert!(ratio >= 4.5, "{key}: {name} on {on} is {ratio}");
                }
            }
            assert!(luminance(i.bone) > luminance(i.ash) * 2.0, "{key}: labels must lead");
        }
    }
}
