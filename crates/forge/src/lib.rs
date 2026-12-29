//! Bloodshed's materials, ornament, motion and sound. The app asks for a material by name and
//! never writes a shader, a spring or a colour of its own.
//!
//! The window is a reliquary: worked iron and silver around something still alive. Metal is
//! forged on the CPU at the exact device scale ([`smithy`]) and shown as a picture; blood and
//! stone are shaders that move only when a [`rune::Live`] value does. At rest nothing runs.

pub mod blood;
pub mod door;
pub mod frame;
pub mod glyph;
pub mod heart;
pub mod ink;
pub mod motion;
pub mod omens;
pub mod overlay;
pub mod script;
pub mod skin;
pub mod smithy;
pub mod sound;

pub use blood::{Fill, Pool, Vein};
pub use door::{Door, Knell};
pub use frame::Frame;
pub use heart::Heart;
pub use omens::Omens;
pub use sound::Sound;

/// How much the materials may cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Everything lit and alive.
    #[default]
    Full,
    /// For weak machines: still pictures, no shaders, short springs.
    Potato,
}

/// How this window is being shown. Cheap to copy; pass it to everything that draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub quality: Quality,
    /// The reader asked for less motion: nothing travels, things seep in place.
    pub reduced: bool,
}

impl Look {
    pub(crate) fn shaded(self) -> bool {
        self.quality == Quality::Full
    }
}

/// Every shader, for `App::prewarm_shaders`.
pub fn shaders() -> Vec<rune::ShaderSpec> {
    let mut all = vec![blood::pool_wgsl().clone(), blood::fill_wgsl().clone(), blood::vein_wgsl().clone()];
    all.push(heart::heart_wgsl().clone());
    all.push(skin::plate_wgsl().clone());
    all.extend(frame::shaders());
    all.extend(omens::shaders());
    all
}
