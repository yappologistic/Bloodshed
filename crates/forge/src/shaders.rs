//! One shader source, in the colours of each skin.

use rune::ShaderSpec;
use std::sync::OnceLock;

use crate::skins::{Skin, worn};

/// The parts of a shader, and what came of them in each skin so far.
pub(crate) struct Dressed {
    parts: &'static [&'static str],
    specs: [OnceLock<ShaderSpec>; Skin::ALL.len()],
}

impl Dressed {
    pub const fn new(parts: &'static [&'static str]) -> Dressed {
        Dressed { parts, specs: [const { OnceLock::new() }; Skin::ALL.len()] }
    }

    /// In the skin being worn.
    pub fn worn(&'static self) -> &'static ShaderSpec {
        self.of(worn())
    }

    pub fn of(&'static self, skin: Skin) -> &'static ShaderSpec {
        self.specs[skin as usize].get_or_init(|| ShaderSpec::new(skin.matter().prelude() + &self.parts.concat()))
    }
}
