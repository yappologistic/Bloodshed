//! Bloodshed's materials, ornament, motion and sound. The app asks for a material by name and
//! never writes a shader, a spring or a colour of its own.

use rune::Color;

/// Linear colours of the palette, from sRGB hex.
pub mod ink {
    use super::Color;
    /// `#080506`
    pub const VOID: Color = Color { r: 0.00243, g: 0.00152, b: 0.00182, a: 1.0 };
    /// `#1A1416`
    pub const IRON: Color = Color { r: 0.01033, g: 0.00700, b: 0.00802, a: 1.0 };
    /// `#8E8285`
    pub const ASH: Color = Color { r: 0.27050, g: 0.22323, b: 0.23455, a: 1.0 };
    /// `#EFE6DD`
    pub const BONE: Color = Color { r: 0.86316, g: 0.79130, b: 0.72306, a: 1.0 };
    /// `#7A0A18`
    pub const GARNET: Color = Color { r: 0.19462, g: 0.00304, b: 0.00913, a: 1.0 };
    /// `#C4122B`
    pub const ARTERIAL: Color = Color { r: 0.55201, g: 0.00605, b: 0.02416, a: 1.0 };
    /// `#E8703A`
    pub const EMBER: Color = Color { r: 0.80695, g: 0.16203, b: 0.04231, a: 1.0 };
    /// `#C9CDD2`
    pub const SILVER: Color = Color { r: 0.58408, g: 0.61050, b: 0.64448, a: 1.0 };
}

/// How much the materials may cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Everything lit and alive.
    #[default]
    Full,
    /// For weak machines: still textures, no running shaders, short springs.
    Potato,
}
