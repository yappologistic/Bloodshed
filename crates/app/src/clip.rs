//! Clipboard history: hearing a copy, leaving out what should be left out, and pasting it back.

use crate::api::{self, Clip};
use crate::desk::{EngineJob, News, Slot};
use crate::state::State;
use bloodshed_engine::{Effect, IngestKind, IngestMode, Record};
use bloodshed_platform::secret;
use rune::{ClipboardContent, ClipboardImage, Tx};
use serde_json::json;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

/// Past this, a copy is a document in transit rather than something to look up later.
const LONGEST_TEXT: usize = 1 << 20;
const LARGEST_IMAGE: usize = 32 << 20;

/// The clipboard changed. Formats first: a password must be recognised before it is read.
pub fn changed(s: &mut State, tx: &mut Tx) {
    if !s.settings.clip_enabled {
        return;
    }
    tx.clipboard_formats(|_: &mut State, formats, tx| {
        // Hints that need reading are believed only after they are read.
        if secret::is_secret(&formats, |_| Some(vec![1])) {
            return;
        }
        match formats.iter().find(|f| secret::hints().any(|h| h.eq_ignore_ascii_case(f))).cloned() {
            None => read(tx),
            Some(hint) => {
                let name = hint.clone();
                tx.read_clipboard_format(hint, move |_: &mut State, bytes, tx| {
                    if !secret::is_secret(&[name.as_str()], |_| bytes.clone()) {
                        read(tx);
                    }
                });
            }
        }
    });
}

fn read(tx: &mut Tx) {
    tx.read_clipboard(|s: &mut State, content: &ClipboardContent, _| keep(s, content));
}

/// Whether the engine cannot run that action before it knows what is on the clipboard.
pub fn asked_for(effects: &[Effect]) -> bool {
    matches!(effects, [Effect::System(verb)] if verb == "read-clipboard")
}

/// Runs an action again with the text that is on the clipboard now, whether or not the history has it.
pub fn live(row: u64, action: u16, tx: &mut Tx) {
    tx.read_clipboard(move |s: &mut State, content: &ClipboardContent, tx| {
        let text = if content.files().is_empty() { content.text().to_owned() } else { paths(content) };
        if text.is_empty() {
            return s.complain("There is no text on the clipboard", "Copy some, then try again.", tx);
        }
        s.live = Some((row, action));
        s.desk.ask(EngineJob::Act { row, action, arg: format!("\u{1f}clipboard\u{1f}{text}") });
    });
}

/// What came of such an action is copied to be pasted, and is not to enter the history that way.
pub fn answered(s: &mut State, from: (u64, u16), effects: &[Effect]) {
    if s.live.take_if(|live| *live == from).is_some() {
        s.unkept = effects.iter().find_map(|e| match e {
            Effect::PasteText { text, .. } | Effect::CopyText(text) => Some(same(text)),
            _ => None,
        });
    }
}

/// A text by which it is known again, whatever the system does to its line ends.
fn same(text: &str) -> String {
    hash(text.replace('\r', "").as_bytes())
}

fn paths(content: &ClipboardContent) -> String {
    content.files().iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n")
}

/// Hands a copy to the engine unless it came from an app the user excluded.
pub fn keep(s: &mut State, content: &ClipboardContent) {
    let files = paths(content);
    let image = content.image().filter(|i| i.png().len() <= LARGEST_IMAGE).cloned();
    let text = content.text();
    if s.unkept.as_ref().is_some_and(|unkept| *unkept == same(text)) {
        return;
    }
    let (kind, title) = if !files.is_empty() {
        ("files", files)
    } else if text.trim().is_empty() && image.is_some() {
        ("image", String::new())
    } else if !text.trim().is_empty() && text.len() <= LONGEST_TEXT {
        ("text", text.to_owned())
    } else {
        return;
    };
    let excluded: Vec<String> = s.settings.clip_excluded.iter().map(|e| e.to_lowercase()).collect();
    let stamp = crate::clock::unix_ms();
    s.desk.deed(move |os| {
        let from = os.active_window().ok().flatten().map(|w| w.subtitle).unwrap_or_default();
        // Where the desktop does not tell which app is in front, it could be one on the list.
        if excluded.iter().any(|e| from.is_empty() || from.to_lowercase().contains(e)) {
            return None;
        }
        let mut record = Record { title, subtitle: from, keywords: kind.into(), stamp, ..Record::default() };
        if let (true, Some(image)) = (kind == "image", image) {
            record.key = hash(image.png());
            let (w, h) = image.size();
            record.flags = w.min(0x7fff) << 16 | h.min(0xffff);
            let folder = os.paths().data.join("clips");
            let path = folder.join(format!("{}.png", record.key));
            if let Err(e) = std::fs::create_dir_all(&folder).and_then(|()| store(&path, image.png())) {
                return Some(News::Failed { what: "keep the copied image".into(), why: e.to_string() });
            }
            record.icon = path.display().to_string();
        } else {
            record.key = hash(format!("{kind}\0{}", record.title).as_bytes());
        }
        Some(News::Batch { kind: IngestKind::Clip, mode: IngestMode::Append, records: vec![record] })
    });
}

/// The picture appears whole or not at all, whatever the disk does. One cut short earlier is replaced.
fn store(path: &Path, png: &[u8]) -> std::io::Result<()> {
    if path.metadata().is_ok_and(|m| m.len() == png.len() as u64) {
        return Ok(());
    }
    let draft = path.with_extension("part");
    std::fs::write(&draft, png).and_then(|()| std::fs::rename(&draft, path)).inspect_err(|_| {
        std::fs::remove_file(&draft).ok();
    })
}

pub fn hash(bytes: &[u8]) -> String {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    format!("{:016x}{:x}", h.finish(), bytes.len())
}

/// Pastes a kept copy as it was: image, files or text. The engine answers with its contents first.
/// Fetches a stored clip to copy it, and to paste it too if `paste`.
pub fn fetch(s: &mut State, key: &str, paste: bool) {
    let slot = if paste { Slot::PasteClip } else { Slot::CopyClip };
    s.call(slot, api::name::CLIP_GET, json!({ "key": key }));
}

pub fn fetched(s: &mut State, clip: Clip, paste: bool, tx: &mut Tx) {
    match clip.kind.as_str() {
        "image" => {
            // Read on the other thread, copied on this one, then pasted.
            let path = PathBuf::from(clip.path);
            s.desk.deed(move |_| {
                Some(match std::fs::read(&path) {
                    Ok(png) => News::Picture { png, paste },
                    Err(e) => News::Failed { what: "read that image".into(), why: e.to_string() },
                })
            });
            return;
        }
        "files" => {
            tx.copy_rich(ClipboardContent::new(clip.text.clone()).with_files(clip.text.lines().map(PathBuf::from)))
        }
        _ => tx.copy(clip.text),
    }
    done(s, paste, tx);
}

pub fn picture(s: &mut State, png: Vec<u8>, paste: bool, tx: &mut Tx) {
    let Some(image) = ClipboardImage::from_png(png) else {
        return s.complain("Could not paste that image", "The saved copy is damaged.", tx);
    };
    tx.copy_rich(ClipboardContent::new("").with_image(image));
    done(s, paste, tx);
}

fn done(s: &mut State, paste: bool, tx: &mut Tx) {
    if paste {
        crate::effects::paste(s, 0);
    } else {
        s.tell("Copied", "", tx);
    }
}
