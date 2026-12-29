//! What everything is made of. The shapes are drawn once; a skin says which metal they are
//! forged from, what the panel is cut from, what runs through it and how the room is lit.
//!
//! One skin is worn at a time, by the whole program: [`wear`] it, and every part drawn from then
//! on is made of it. Nothing of the others is kept.

use rune::{Color, El, el};
use std::fmt::Write;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::ink::{self, Ink};
use crate::smithy::growth::Growth;
use crate::smithy::math::{V3, v3};
use crate::smithy::slab::CEILING;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Skin {
    /// Black iron, garnet, cracked black stone.
    #[default]
    Garnet,
    /// Old gold worn off its iron, ruby, oxblood lacquer.
    Reliquary,
    /// Violet chrome, amethyst, obsidian.
    Nightshade,
    /// Bone and dull silver, smoked quartz, tomb plaster.
    Ossuary,
    /// Copper gone green, sick glass, wet slate.
    Plague,
    /// Burnt iron with fire in its cracks, coal, charred wood.
    Ashen,
}

static WORN: AtomicU8 = AtomicU8::new(0);

/// Puts a skin on. Free when it is already worn. The metal follows a moment later: until it is
/// forged the old picture stays, see [`crate::Frame::ready`].
pub fn wear(skin: Skin) {
    WORN.store(skin as u8, Ordering::Relaxed);
}

/// The skin being worn.
pub fn worn() -> Skin {
    Skin::ALL[WORN.load(Ordering::Relaxed) as usize]
}

/// The colours of the skin being worn.
pub fn ink() -> &'static Ink {
    worn().ink()
}

impl Skin {
    /// In the order a list should show them.
    pub const ALL: [Skin; 6] =
        [Skin::Garnet, Skin::Reliquary, Skin::Nightshade, Skin::Ossuary, Skin::Plague, Skin::Ashen];

    /// For the settings file. Never changes.
    pub fn key(self) -> &'static str {
        self.matter().key
    }
    pub fn name(self) -> &'static str {
        self.matter().name
    }
    pub fn named(key: &str) -> Option<Skin> {
        Skin::ALL.into_iter().find(|s| s.key() == key)
    }
    pub fn ink(self) -> &'static Ink {
        &self.matter().ink
    }

    /// A small chip for a list: its panel in its metal, with a drop of what runs in it.
    pub fn swatch(self) -> El {
        let m = self.matter();
        let metal = |k: f32| tone(m.trim.bright * k);
        el().size(34.0, 22.0)
            .radius(4.0)
            .gradient(m.ink.iron, m.ink.void)
            .border_gradient(2.0, metal(0.62), metal(0.10))
            .items_center()
            .justify_center()
            .child(el().size(10.0, 10.0).radius(99.0).gradient(m.ink.garnet, m.ink.arterial).border_gradient(
                1.0,
                metal(0.35),
                metal(0.05),
            ))
    }

    /// Everything it is made of, for the smithy.
    pub fn matter(self) -> &'static Matter {
        match self {
            Skin::Garnet => &GARNET,
            Skin::Reliquary => &RELIQUARY,
            Skin::Nightshade => &NIGHTSHADE,
            Skin::Ossuary => &OSSUARY,
            Skin::Plague => &PLAGUE,
            Skin::Ashen => &ASHEN,
        }
    }
}

fn tone(c: V3) -> Color {
    Color { r: c.x, g: c.y, b: c.z, a: 1.0 }
}

/// The bars themselves: a hide of oxide or gilding, what shows where it is rubbed through, and
/// what settles where nobody rubs.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub hide: V3,
    pub bare: V3,
    pub crust: V3,
    pub hide_dust: V3,
    pub crust_dust: V3,
    /// What scatters where it is rubbed: nothing, for a metal.
    pub bare_dust: V3,
    /// Of hide, bare metal and crust.
    pub rough: [f32; 3],
    /// Where on the way from hollow to proud the hide goes.
    pub wear: (f32, f32),
    /// Where on the slow stain the crust begins and is whole, and how much of it there is.
    pub crusted: (f32, f32, f32),
    /// What rubbed crust shows, for a crust that hands do not remove: iron where leaf has flaked.
    pub under: Option<V3>,
    /// How deep the hammer and the file went.
    pub marks: (f32, f32),
}

/// The fine metal let into the bars, or its pins.
#[derive(Clone, Copy, Debug)]
pub struct Trim {
    pub bright: V3,
    pub dirty: V3,
    pub dust: V3,
    pub rough: [f32; 2],
}

/// The surface of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slab {
    Stone,
    Lacquer,
    Obsidian,
    Plaster,
    Slate,
    Char,
}

/// Everything a skin decides. Colours are linear.
#[derive(Clone, Copy, Debug)]
pub struct Matter {
    pub key: &'static str,
    pub name: &'static str,
    pub ink: Ink,
    /// The window, and the bed of coals below.
    pub window: V3,
    pub coals: V3,
    pub bounce: V3,
    pub body: Body,
    pub trim: Trim,
    pub pins: Trim,
    /// What red becomes: blood, enamel, sinew and stone are all worked out in red and dyed.
    pub dye: Option<V3>,
    /// The same for the large stone, for the fire inside it, and for its light on the metal.
    pub gem: Option<V3>,
    pub fire: Option<V3>,
    pub glow: V3,
    /// What the setting of the large stone is plated with.
    pub setting: V3,
    pub slab: Slab,
    pub growth: Growth,
    /// Light from cracks in the bars that go down to a fire.
    pub heat: Option<V3>,
    /// The selection's crust, 0 for a liquid.
    pub molten: f32,
    /// How much light gathers in the shoulder of the selection, for a panel it would sink into.
    pub shoulder: f32,
}

/// Turns the red in `c` into `to`, and leaves what is grey in it alone.
pub(crate) fn dye(c: V3, to: Option<V3>) -> V3 {
    let Some(to) = to else { return c };
    let grey = c.y.min(c.z).min(c.x);
    v3(grey, grey, grey) + to * (c.x - grey)
}

impl Matter {
    /// The painted twins' version of [`dye`].
    pub(crate) fn dyed(&self, c: Color) -> Color {
        let d = dye(v3(c.r, c.g, c.b), self.dye);
        Color { r: d.x, g: d.y, b: d.z, a: c.a }
    }
    /// Tints a grey as this skin's metal. Worn bone is all but black, and the edge of a switch in it
    /// could not be seen, so none is darker than half of garnet's iron.
    pub(crate) fn plated(&self, c: Color) -> Color {
        let k = ratio(self.body.bare, GARNET.body.bare);
        let k = k * (0.5 / k.max_part()).max(1.0);
        Color { r: c.r * k.x, g: c.g * k.y, b: c.b * k.z, a: c.a }
    }

    /// The same, for the shaders: constants put before their source. Those of garnet are ones,
    /// and its dye does nothing.
    pub(crate) fn prelude(&self) -> String {
        let mut s = String::new();
        let (b, g) = (&self.body, &GARNET.body);
        // The broad face of a plate has text on it: it takes the metal's colour, not its shine.
        let held = |c: V3, most: f32| c * (most / c.max_part()).min(1.0);
        let face = held(ratio(b.hide, g.hide), 1.5);
        let dust = held(ratio(b.hide_dust, g.hide_dust), 1.2);
        let tints = [
            ("WINDOW", self.window),
            // The shaders' coals burn a little yellower than the smithy's.
            ("COALS", ratio(self.coals, GARNET.coals)),
            ("BOUNCE", ratio(self.bounce, GARNET.bounce)),
            ("HIDE", ratio(b.hide, g.hide)),
            ("FACE", face),
            ("BARE", ratio(b.bare, g.bare)),
            ("CRUST", ratio(b.crust_dust, g.crust_dust)),
            ("DUST", dust),
            ("PINS", ratio(self.pins.bright, GARNET.pins.bright)),
            ("INLAY", ratio(self.trim.bright, GARNET.trim.bright)),
            ("BED", ratio(self.bed(), GARNET.bed())),
            ("GLOW", self.glow),
        ];
        for (name, c) in tints {
            let _ = writeln!(s, "const {name}: vec3<f32> = vec3<f32>({:?}, {:?}, {:?});", c.x, c.y, c.z);
        }
        for (name, most) in
            [("BLOOD_MOST", ink::BLOOD), ("ROW_MOST", ink::ROW), ("LABEL_MOST", ink::LABEL), ("SLAB_MOST", CEILING)]
        {
            let _ = writeln!(s, "const {name}: f32 = {most:?};");
        }
        let _ = writeln!(s, "const MOLTEN: f32 = {:?};\nconst SHOULDER: f32 = {:?};", self.molten, self.shoulder);
        s.push_str("fn dye(c: vec3<f32>) -> vec3<f32> { ");
        match self.dye {
            None => s.push_str("return c;"),
            Some(d) => {
                let _ = write!(
                    s,
                    "let k = min(min(c.g, c.b), c.r); return vec3<f32>(k) + vec3<f32>({:?}, {:?}, {:?}) * (c.r - k);",
                    d.x, d.y, d.z
                );
            }
        }
        s.push_str(" }\n");
        s
    }
    fn bed(&self) -> V3 {
        v3(self.ink.void.r, self.ink.void.g, self.ink.void.b)
    }
}

fn ratio(a: V3, b: V3) -> V3 {
    v3(a.x / b.x, a.y / b.y, a.z / b.z)
}

static GARNET: Matter = Matter {
    key: "garnet",
    name: "Garnet",
    ink: ink::GARNET_INK,
    window: v3(0.86, 0.95, 1.10),
    coals: v3(0.95, 0.170, 0.050),
    bounce: v3(0.050, 0.016, 0.012),
    body: Body {
        // Black oxide, rubbed through to steel on every proud edge, rust where water sits.
        hide: v3(0.042, 0.040, 0.042),
        bare: v3(0.50, 0.485, 0.48),
        crust: v3(0.035, 0.020, 0.014),
        hide_dust: v3(0.0085, 0.0075, 0.0080),
        crust_dust: v3(0.050, 0.0135, 0.0060),
        bare_dust: v3(0.0, 0.0, 0.0),
        rough: [0.38, 0.17, 0.78],
        wear: (0.12, 0.72),
        crusted: (0.62, 0.86, 0.8),
        under: None,
        marks: (3.0, 0.85),
    },
    // Silver, with sulphide in the hollows.
    trim: Trim {
        bright: v3(0.86, 0.84, 0.80),
        dirty: v3(0.10, 0.082, 0.070),
        dust: v3(0.006, 0.005, 0.005),
        rough: [0.17, 0.50],
    },
    pins: Trim {
        bright: v3(0.80, 0.50, 0.20),
        dirty: v3(0.13, 0.060, 0.022),
        dust: v3(0.012, 0.006, 0.002),
        rough: [0.22, 0.50],
    },
    dye: None,
    gem: None,
    fire: None,
    glow: v3(1.0, 0.035, 0.050),
    setting: v3(1.0, 1.0, 1.0),
    slab: Slab::Stone,
    growth: Growth::None,
    heat: None,
    molten: 0.0,
    shoulder: 1.0,
};

static RELIQUARY: Matter = Matter {
    key: "reliquary",
    name: "Reliquary",
    ink: Ink {
        void: ink::rgb(0.00300, 0.00130, 0.00125),
        iron: ink::rgb(0.01500, 0.00800, 0.00500),
        ash: ink::rgb(0.38500, 0.29500, 0.21500),
        bone: ink::rgb(0.89600, 0.79000, 0.63000),
        garnet: ink::rgb(0.26000, 0.00300, 0.01700),
        arterial: ink::rgb(0.60000, 0.00700, 0.04200),
        ember: ink::rgb(0.87000, 0.21000, 0.03600),
        silver: ink::rgb(0.76000, 0.55000, 0.27000),
        matched: ink::rgb(0.89000, 0.56000, 0.20000),
        ash_on_blood: ink::rgb(0.56000, 0.43500, 0.33000),
        seam: Color { r: 0.76, g: 0.55, b: 0.27, a: 0.10 },
    },
    // Candles, a great many of them.
    window: v3(1.12, 0.94, 0.70),
    coals: v3(0.95, 0.240, 0.045),
    bounce: v3(0.052, 0.020, 0.008),
    body: Body {
        // Leaf over iron: dull and brown where it lies untouched, bright where hands kept it
        // so, gone to black in patches.
        hide: v3(0.29, 0.160, 0.058),
        bare: v3(0.94, 0.64, 0.27),
        crust: v3(0.046, 0.041, 0.040),
        hide_dust: v3(0.0170, 0.0080, 0.0022),
        crust_dust: v3(0.0110, 0.0060, 0.0040),
        bare_dust: v3(0.0, 0.0, 0.0),
        rough: [0.46, 0.20, 0.52],
        wear: (0.06, 0.70),
        crusted: (0.475, 0.512, 1.0),
        under: Some(v3(0.30, 0.285, 0.275)),
        marks: (1.7, 0.60),
    },
    trim: Trim {
        bright: v3(0.98, 0.74, 0.36),
        dirty: v3(0.17, 0.080, 0.026),
        dust: v3(0.012, 0.006, 0.002),
        rough: [0.13, 0.46],
    },
    // Garnets of the smallest kind would be lost here, so the pins are silver.
    pins: Trim {
        bright: v3(0.86, 0.84, 0.80),
        dirty: v3(0.10, 0.082, 0.070),
        dust: v3(0.006, 0.005, 0.005),
        rough: [0.17, 0.50],
    },
    dye: Some(v3(0.86, 0.0, 0.075)),
    gem: Some(v3(1.22, 0.0, 0.055)),
    fire: Some(v3(1.30, 0.045, 0.080)),
    glow: v3(1.0, 0.060, 0.050),
    setting: v3(1.14, 0.80, 0.40),
    slab: Slab::Lacquer,
    growth: Growth::None,
    heat: None,
    molten: 0.0,
    shoulder: 2.1,
};

static NIGHTSHADE: Matter = Matter {
    key: "nightshade",
    name: "Nightshade",
    ink: Ink {
        void: ink::rgb(0.00165, 0.00140, 0.00290),
        iron: ink::rgb(0.00900, 0.00750, 0.01500),
        ash: ink::rgb(0.31500, 0.29500, 0.42000),
        bone: ink::rgb(0.80000, 0.79000, 0.90000),
        garnet: ink::rgb(0.08200, 0.01200, 0.24000),
        arterial: ink::rgb(0.29000, 0.05000, 0.78000),
        ember: ink::rgb(0.86000, 0.18000, 0.42000),
        silver: ink::rgb(0.56000, 0.57000, 0.74000),
        matched: ink::rgb(0.62000, 0.45000, 0.96000),
        ash_on_blood: ink::rgb(0.47000, 0.43500, 0.60000),
        seam: Color { r: 0.56, g: 0.57, b: 0.74, a: 0.09 },
    },
    // A moon, and something below that is not fire.
    window: v3(0.84, 0.92, 1.24),
    coals: v3(0.20, 0.050, 0.44),
    bounce: v3(0.020, 0.012, 0.046),
    body: Body {
        // Chrome: it is all mirror, it does not rust, and it hardly keeps a mark.
        hide: v3(0.235, 0.232, 0.320),
        bare: v3(0.68, 0.67, 0.79),
        crust: v3(0.060, 0.050, 0.095),
        hide_dust: v3(0.0016, 0.0013, 0.0030),
        crust_dust: v3(0.0050, 0.0036, 0.0110),
        bare_dust: v3(0.0, 0.0, 0.0),
        rough: [0.10, 0.045, 0.34],
        wear: (0.10, 0.80),
        crusted: (0.70, 0.95, 0.7),
        under: None,
        marks: (0.75, 0.10),
    },
    trim: Trim {
        bright: v3(0.80, 0.82, 0.95),
        dirty: v3(0.11, 0.095, 0.17),
        dust: v3(0.003, 0.003, 0.006),
        rough: [0.07, 0.34],
    },
    pins: Trim {
        bright: v3(0.78, 0.60, 0.92),
        dirty: v3(0.15, 0.080, 0.24),
        dust: v3(0.004, 0.002, 0.008),
        rough: [0.12, 0.40],
    },
    dye: Some(v3(0.36, 0.045, 1.02)),
    gem: Some(v3(0.62, 0.070, 1.45)),
    fire: Some(v3(0.62, 0.120, 1.60)),
    glow: v3(0.36, 0.085, 0.80),
    setting: v3(0.90, 0.92, 1.16),
    slab: Slab::Obsidian,
    growth: Growth::None,
    heat: None,
    molten: 0.0,
    shoulder: 1.0,
};

static OSSUARY: Matter = Matter {
    key: "ossuary",
    name: "Ossuary",
    ink: Ink {
        void: ink::rgb(0.00360, 0.00310, 0.00250),
        iron: ink::rgb(0.01700, 0.01450, 0.01150),
        ash: ink::rgb(0.35500, 0.31500, 0.25000),
        bone: ink::rgb(0.86000, 0.80000, 0.68000),
        garnet: ink::rgb(0.16000, 0.01100, 0.00600),
        arterial: ink::rgb(0.42000, 0.02400, 0.01300),
        ember: ink::rgb(0.80000, 0.22000, 0.07500),
        silver: ink::rgb(0.52000, 0.50000, 0.45000),
        matched: ink::rgb(0.84000, 0.50000, 0.34000),
        ash_on_blood: ink::rgb(0.53000, 0.46000, 0.37000),
        seam: Color { r: 0.52, g: 0.50, b: 0.45, a: 0.10 },
    },
    // Daylight that came down a long shaft.
    window: v3(0.80, 0.82, 0.80),
    coals: v3(0.30, 0.115, 0.045),
    bounce: v3(0.034, 0.024, 0.016),
    body: Body {
        // Bone: it scatters, it hardly shines. Ivory where it was handled, brown in every pore.
        hide: v3(0.030, 0.028, 0.025),
        bare: v3(0.046, 0.043, 0.038),
        crust: v3(0.020, 0.016, 0.012),
        hide_dust: v3(0.0560, 0.0425, 0.0260),
        crust_dust: v3(0.0125, 0.0070, 0.0034),
        bare_dust: v3(0.1180, 0.0980, 0.0680),
        rough: [0.72, 0.42, 0.90],
        wear: (0.05, 0.85),
        crusted: (0.42, 0.64, 0.95),
        under: Some(v3(0.030, 0.026, 0.020)),
        marks: (1.5, 1.25),
    },
    trim: Trim {
        bright: v3(0.46, 0.45, 0.42),
        dirty: v3(0.060, 0.052, 0.044),
        dust: v3(0.008, 0.007, 0.006),
        rough: [0.34, 0.62],
    },
    pins: Trim {
        bright: v3(0.50, 0.48, 0.44),
        dirty: v3(0.070, 0.058, 0.046),
        dust: v3(0.008, 0.007, 0.005),
        rough: [0.30, 0.58],
    },
    dye: Some(v3(0.62, 0.050, 0.026)),
    gem: Some(v3(0.52, 0.400, 0.300)),
    fire: Some(v3(1.25, 0.045, 0.030)),
    glow: v3(0.80, 0.060, 0.030),
    setting: v3(0.56, 0.54, 0.50),
    slab: Slab::Plaster,
    growth: Growth::Bone,
    heat: None,
    molten: 0.0,
    shoulder: 1.5,
};

static PLAGUE: Matter = Matter {
    key: "plague",
    name: "Plague",
    ink: Ink {
        void: ink::rgb(0.00150, 0.00230, 0.00200),
        iron: ink::rgb(0.00800, 0.01350, 0.01150),
        ash: ink::rgb(0.27000, 0.34500, 0.28500),
        bone: ink::rgb(0.76000, 0.84000, 0.70000),
        garnet: ink::rgb(0.03200, 0.15500, 0.02000),
        arterial: ink::rgb(0.13000, 0.48000, 0.06000),
        ember: ink::rgb(0.82000, 0.36000, 0.06000),
        silver: ink::rgb(0.38000, 0.56000, 0.47000),
        matched: ink::rgb(0.46000, 0.82000, 0.28000),
        ash_on_blood: ink::rgb(0.42000, 0.50000, 0.39000),
        seam: Color { r: 0.38, g: 0.56, b: 0.47, a: 0.09 },
    },
    // Through marsh water.
    window: v3(0.78, 1.00, 0.88),
    coals: v3(0.150, 0.280, 0.030),
    bounce: v3(0.012, 0.026, 0.012),
    body: Body {
        // Copper: bright only where it was rubbed last week. The rest is verdigris, and salts
        // bloom pale where the wet stands.
        hide: v3(0.060, 0.058, 0.046),
        bare: v3(0.82, 0.43, 0.27),
        crust: v3(0.030, 0.036, 0.034),
        hide_dust: v3(0.0085, 0.0230, 0.0170),
        crust_dust: v3(0.0420, 0.0900, 0.0660),
        bare_dust: v3(0.0, 0.0, 0.0),
        rough: [0.46, 0.24, 0.95],
        wear: (0.24, 0.66),
        crusted: (0.47, 0.66, 0.90),
        under: None,
        marks: (3.6, 1.7),
    },
    trim: Trim {
        bright: v3(0.80, 0.46, 0.30),
        dirty: v3(0.036, 0.060, 0.050),
        dust: v3(0.012, 0.046, 0.034),
        rough: [0.26, 0.70],
    },
    pins: Trim {
        bright: v3(0.70, 0.62, 0.34),
        dirty: v3(0.060, 0.070, 0.036),
        dust: v3(0.010, 0.022, 0.012),
        rough: [0.24, 0.60],
    },
    dye: Some(v3(0.085, 0.520, 0.060)),
    gem: Some(v3(0.200, 0.640, 0.120)),
    fire: Some(v3(0.280, 0.960, 0.100)),
    glow: v3(0.15, 0.56, 0.060),
    setting: v3(0.44, 0.62, 0.52),
    slab: Slab::Slate,
    growth: Growth::Rot,
    heat: None,
    molten: 0.0,
    shoulder: 2.4,
};

static ASHEN: Matter = Matter {
    key: "ashen",
    name: "Ashen",
    ink: Ink {
        void: ink::rgb(0.00260, 0.00210, 0.00200),
        iron: ink::rgb(0.01200, 0.01050, 0.01000),
        ash: ink::rgb(0.34000, 0.31500, 0.30000),
        bone: ink::rgb(0.84000, 0.78000, 0.73000),
        garnet: ink::rgb(0.24000, 0.04200, 0.00400),
        arterial: ink::rgb(0.80000, 0.17000, 0.01500),
        ember: ink::rgb(0.94000, 0.33000, 0.05000),
        silver: ink::rgb(0.45000, 0.42500, 0.41000),
        matched: ink::rgb(0.95000, 0.47000, 0.14000),
        ash_on_blood: ink::rgb(0.52000, 0.46000, 0.42000),
        seam: Color { r: 0.45, g: 0.425, b: 0.41, a: 0.10 },
    },
    // Hardly a window: smoke. The fire below does the work.
    window: v3(0.44, 0.45, 0.48),
    coals: v3(1.05, 0.230, 0.030),
    bounce: v3(0.070, 0.020, 0.008),
    body: Body {
        hide: v3(0.026, 0.024, 0.024),
        bare: v3(0.26, 0.245, 0.24),
        crust: v3(0.022, 0.021, 0.021),
        hide_dust: v3(0.0070, 0.0062, 0.0060),
        // White ash, where nothing has shaken it off.
        crust_dust: v3(0.0640, 0.0600, 0.0580),
        bare_dust: v3(0.0, 0.0, 0.0),
        rough: [0.62, 0.36, 0.98],
        wear: (0.40, 0.95),
        crusted: (0.56, 0.72, 0.75),
        under: None,
        marks: (4.2, 1.6),
    },
    trim: Trim {
        bright: v3(0.36, 0.34, 0.33),
        dirty: v3(0.040, 0.036, 0.036),
        dust: v3(0.010, 0.009, 0.009),
        rough: [0.36, 0.75],
    },
    pins: Trim {
        bright: v3(0.62, 0.36, 0.20),
        dirty: v3(0.060, 0.036, 0.024),
        dust: v3(0.010, 0.006, 0.004),
        rough: [0.32, 0.66],
    },
    dye: Some(v3(0.900, 0.170, 0.012)),
    gem: Some(v3(0.300, 0.105, 0.060)),
    fire: Some(v3(1.550, 0.360, 0.035)),
    glow: v3(1.0, 0.215, 0.018),
    setting: v3(0.34, 0.32, 0.31),
    slab: Slab::Char,
    growth: Growth::Burnt,
    heat: Some(v3(1.0, 0.200, 0.016)),
    molten: 1.0,
    shoulder: 1.0,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_lead_back() {
        for (i, s) in Skin::ALL.into_iter().enumerate() {
            assert_eq!(s as usize, i, "the worn skin is looked up by its number");
            assert_eq!(Skin::named(s.key()), Some(s));
            assert!(!s.name().is_empty());
        }
        assert_eq!(Skin::named("nothing"), None);
        assert_eq!(Skin::default().key(), "garnet");
    }

    #[test]
    fn dye_moves_red_and_leaves_grey() {
        let to = Some(v3(0.2, 0.1, 1.0));
        let grey = v3(0.4, 0.4, 0.4);
        assert_eq!(dye(grey, to), grey);
        assert_eq!(dye(v3(1.0, 0.0, 0.0), to), v3(0.2, 0.1, 1.0));
        assert_eq!(dye(v3(0.3, 0.1, 0.2), None), v3(0.3, 0.1, 0.2));
    }

    #[test]
    fn a_painted_edge_is_seen_in_every_skin() {
        for skin in Skin::ALL {
            let edge = skin.matter().plated(Color { r: 0.16, g: 0.16, b: 0.16, a: 1.0 });
            let light = 0.2126 * edge.r + 0.7152 * edge.g + 0.0722 * edge.b;
            assert!(light > 0.07, "{}: {light}", skin.name());
        }
    }

    #[test]
    fn garnet_changes_nothing_in_the_shaders() {
        let p = GARNET.prelude();
        assert!(p.contains("fn dye(c: vec3<f32>) -> vec3<f32> { return c; }"));
        for name in ["COALS", "BOUNCE", "HIDE", "FACE", "BARE", "CRUST", "DUST", "PINS", "INLAY", "BED"] {
            assert!(p.contains(&format!("const {name}: vec3<f32> = vec3<f32>(1.0, 1.0, 1.0);")), "{name}");
        }
    }
}
