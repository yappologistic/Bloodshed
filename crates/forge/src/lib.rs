//! Bloodshed's materials, ornament, motion and sound. The app asks for a material by name and
//! never writes a shader, a spring or a colour of its own.
//!
//! The window is a reliquary: worked iron and silver around something still alive. Metal is
//! forged on the CPU at the exact device scale ([`smithy`]) and shown as a picture; blood and
//! stone are shaders that move only when a [`rune::Live`] value does. At rest nothing runs.

pub mod blood;
mod cache;
pub mod crest;
pub mod door;
pub mod frame;
pub mod glyph;
pub mod heart;
pub mod ink;
pub mod motion;
pub mod omens;
pub mod overlay;
pub mod picture;
pub mod script;
mod shaders;
pub mod skin;
pub mod skins;
pub mod smithy;
pub mod sound;

pub use blood::{Fill, Pool, Vein};
pub use cache::keep_in;
pub use crest::Crest;
pub use door::{Door, Knell};
pub use frame::Frame;
pub use heart::Heart;
pub use omens::Omens;
pub use picture::{rest, wake};
pub use skins::{Skin, ink, wear, worn};
pub use sound::Sound;

/// How much the materials may cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Everything lit and alive.
    #[default]
    Full,
    /// For weak machines: still pictures, no shaders, and things are at once where they go.
    Low,
}

/// How this window is being shown. Cheap to copy; pass it to everything that draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub quality: Quality,
    /// The reader asked for less motion: nothing travels, things seep in place.
    pub reduced: bool,
}

impl Look {
    /// Whether things should be where they go at once: every frame drawn without a graphics
    /// card makes the next key wait.
    pub(crate) fn calm(self) -> bool {
        self.reduced || !self.shaded()
    }
    pub(crate) fn shaded(self) -> bool {
        self.quality == Quality::Full
    }
}

/// Every shader, for `App::prewarm_shaders`.
pub fn shaders() -> Vec<rune::ShaderSpec> {
    let mut all =
        vec![blood::pool_wgsl().worn().clone(), blood::fill_wgsl().worn().clone(), blood::vein_wgsl().worn().clone()];
    all.push(heart::heart_wgsl().clone());
    all.push(skin::plate_wgsl().worn().clone());
    all.extend(frame::shaders());
    all.extend(omens::shaders());
    all
}
