//! Row icons, decoded away from the UI thread. Until one arrives, and when there is none, the row
//! shows a drawn glyph for its kind.

use bloodshed_engine::RowKind;
use rune::{Image, ImageCache, Waker};
use std::cell::RefCell;
use std::collections::HashMap;

/// Enough for several screens of rows. Past it the cache starts over.
const MOST: usize = 600;

#[derive(Default)]
pub struct Icons {
    cache: Option<ImageCache>,
    held: RefCell<HashMap<String, Image>>,
}

pub enum Look {
    Image(Image),
    Glyph(&'static str),
}

impl Icons {
    pub fn start(&mut self, waker: Waker) {
        self.cache.get_or_insert_with(|| ImageCache::new(waker));
    }

    /// `size` in points at `scale`. Never blocks and never touches the disk here.
    pub fn look(&self, icon: &str, kind: RowKind, size: f32, scale: f32) -> Look {
        if let Some(name) = icon.strip_prefix("glyph:") {
            return Look::Glyph(glyph(name).unwrap_or(of_kind(kind)));
        }
        if icon.is_empty() {
            return Look::Glyph(of_kind(kind));
        }
        match self.fetch(icon, size, scale) {
            Some(image) if image.size().is_some() => Look::Image(image),
            _ => Look::Glyph(of_kind(kind)),
        }
    }

    pub fn picture(&self, path: &str, size: f32, scale: f32) -> Option<Image> {
        self.fetch(path, size, scale).filter(|i| i.size().is_some())
    }

    fn fetch(&self, icon: &str, size: f32, scale: f32) -> Option<Image> {
        let cache = self.cache.as_ref()?;
        let mut held = self.held.borrow_mut();
        let key = format!("{size}@{scale}:{icon}");
        if let Some(image) = held.get(&key) {
            return Some(image.clone());
        }
        if held.len() >= MOST {
            held.clear();
        }
        let is_path = icon.starts_with('/') || icon.as_bytes().get(1) == Some(&b':') || icon.starts_with("\\\\");
        let picture =
            [".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp"].iter().any(|e| icon.to_ascii_lowercase().ends_with(e));
        let image = match (is_path, picture) {
            (true, true) => cache.file(icon, size, scale),
            (true, false) => cache.app_icon_scaled(icon, size, scale),
            (false, _) => cache.themed_icon(&[icon], None, size, scale),
        };
        held.insert(key, image.clone());
        Some(image)
    }

    pub fn forget(&self) {
        self.held.borrow_mut().clear();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn settle(&self) {
        for image in self.held.borrow().values() {
            image.wait().ok();
        }
    }
}

/// The name as the drawn set has it, if it does.
fn glyph(name: &str) -> Option<&'static str> {
    bloodshed_forge::glyph::named(name).map(|g| g.name)
}

pub fn of_kind(kind: RowKind) -> &'static str {
    match kind {
        RowKind::App => "app",
        RowKind::File => "file",
        RowKind::Command => "command",
        RowKind::Answer => "answer",
        RowKind::Clip => "clipboard",
        RowKind::Snippet => "snippet",
        RowKind::Quicklink => "link",
        RowKind::Emoji => "emoji",
        RowKind::Window => "window",
        RowKind::Process => "process",
        RowKind::Script => "script",
        RowKind::Fallback => "search",
    }
}
