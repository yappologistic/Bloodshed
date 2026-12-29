//! The faces. Four subset files, about 260 KB together, all under the SIL Open Font License
//! (texts in `assets/fonts`).

use rune::{Family, TextStyle};

/// Hand to `AppSpec::fonts`.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../../../assets/fonts/HankenGrotesk-Bloodshed.ttf"),
    include_bytes!("../../../assets/fonts/Commissioner-Bloodshed.ttf"),
    include_bytes!("../../../assets/fonts/GrenzeGotisch-Bloodshed.ttf"),
    include_bytes!("../../../assets/fonts/SplineSansMono-Bloodshed.ttf"),
];
/// Hand to `AppSpec::families`: everything defaults to the text face. Commissioner brings the
/// Cyrillic and Greek the others lack, at the same height and weight.
pub const FAMILIES: (&str, &str) = ("Hanken Grotesk, Commissioner", "Spline Sans Mono, Commissioner");
/// The broken-letter serif, for the wordmark and section heads only.
pub const DISPLAY: Family = Family::Named("Grenze Gotisch");

const fn plain(size: f32, weight: f32, line: f32) -> TextStyle {
    let mut t = TextStyle::new(size, weight);
    t.line_height = line;
    t
}
const fn display(size: f32, line: f32) -> TextStyle {
    let mut t = TextStyle::new(size, 400.0);
    t.family = DISPLAY;
    t.line_height = line;
    t
}

/// What is being typed.
pub const QUERY: TextStyle = plain(21.0, 450.0, 28.0);
/// A row's name.
pub const ROW: TextStyle = plain(15.0, 520.0, 20.0);
/// What a row is, or where it lives.
pub const NOTE: TextStyle = plain(12.5, 450.0, 16.0);
/// Keys, counts, badges.
pub const SMALL: TextStyle = plain(11.0, 560.0, 14.0);
/// Running text.
pub const BODY: TextStyle = plain(14.0, 430.0, 21.0);
/// A big answer.
pub const ANSWER: TextStyle = plain(34.0, 480.0, 42.0);
/// Section heads.
pub const HEAD: TextStyle = display(16.0, 20.0);
/// The title of a pushed view.
pub const TITLE: TextStyle = display(24.0, 30.0);
/// The wordmark.
pub const WORDMARK: TextStyle = display(44.0, 52.0);
/// Hashes, JSON, code.
pub const MONO: TextStyle = {
    let mut t = TextStyle::new(13.0, 400.0).mono();
    t.line_height = 19.0;
    t
};
