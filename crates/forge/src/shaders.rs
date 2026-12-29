//! Every shader, and one shader source in the colours of each skin.

use rune::ShaderSpec;
use std::sync::{LazyLock, OnceLock};

use crate::skins::{Skin, worn};

macro_rules! dressed {
    ($($name:ident $($part:literal)+;)+) => {
        $(pub(crate) static $name: Dressed = Dressed::new(&[$(include_str!(concat!("wgsl/", $part, ".wgsl"))),+]);)+
        /// Everything that has to be compiled again for a skin.
        pub(crate) static DRESSED: &[&Dressed] = &[$(&$name),+];
    };
}
dressed! {
    POOL "light" "blood" "pool";
    FILL "light" "blood" "fill";
    VEIN "light" "blood" "vein";
    PLATE "light" "plate";
    GLOW "glow";
}

macro_rules! plain {
    ($($name:ident $file:literal;)+) => {
        $(pub(crate) static $name: LazyLock<ShaderSpec> =
            LazyLock::new(|| ShaderSpec::new(include_str!(concat!("wgsl/", $file, ".wgsl"))));)+
    };
}
plain! {
    HEART "heart";
    FLOOD "flood";
    BATS "bats";
    CREST "crest";
}

/// All but the crest's, for `App::prewarm_shaders`: that is seen once in a life.
pub fn shaders() -> Vec<ShaderSpec> {
    let plain = [&HEART, &FLOOD, &BATS];
    DRESSED.iter().map(|d| d.worn().clone()).chain(plain.map(|s| ShaderSpec::clone(s))).collect()
}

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
