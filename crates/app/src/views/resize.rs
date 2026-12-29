//! Makes smaller copies of images. The originals are never touched.

use crate::desk::News;
use crate::files::{self, Outcome, Picture, SaveAs};
use crate::look::{self, ink};
use crate::state::{Page, State};
use crate::ui;
use rune::{El, FileDialogOptions, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, spacer, text};
use std::path::PathBuf;

#[derive(Default)]
pub struct ResizePage {
    pub images: Vec<Picture>,
    pub width: TextEdit,
    pub height: TextEdit,
    pub save: SaveAs,
    pub busy: bool,
    skipped: usize,
}

impl ResizePage {
    /// The width and height asked for; 0 is "whatever keeps the shape". `None` if there is neither.
    pub fn wanted(&self) -> Option<(u32, u32)> {
        let read = |e: &TextEdit| {
            let t = e.text.trim();
            if t.is_empty() { Some(0) } else { t.parse::<u32>().ok().filter(|n| (1..=30_000).contains(n)) }
        };
        let (w, h) = (read(&self.width)?, read(&self.height)?);
        (w > 0 || h > 0).then_some((w, h))
    }
    pub fn status(&self) -> String {
        if self.busy {
            return "Resizing".into();
        }
        match (self.images.len(), self.skipped) {
            (0, _) => String::new(),
            (n, 0) => ui::count(n, "image", "images"),
            (n, k) => format!("{}, {} skipped because they are not images", ui::count(n, "image", "images"), k),
        }
    }
}

fn page(s: &mut State) -> Option<&mut ResizePage> {
    // Also with another page over it, or what comes in meanwhile is lost.
    s.stack.iter_mut().rev().find_map(|p| if let Page::Resize(p) = p { Some(&mut **p) } else { None })
}

pub fn add(s: &mut State, paths: Vec<PathBuf>) {
    s.desk.long(move |_, tell| {
        let n = paths.len();
        let found: Vec<_> = paths.iter().filter_map(|p| files::picture(p)).collect();
        let skipped = n - found.len();
        tell(News::Files(Outcome::Images(found, skipped)));
    });
}
pub fn images(s: &mut State, found: Vec<Picture>, skipped: usize, tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    // The fields come with the first pictures, and the first of them takes the keyboard.
    if p.images.is_empty() && !found.is_empty() {
        tx.focus_when_shown("resize-width", false);
    }
    for f in found {
        if !p.images.iter().any(|i| i.path == f.path) {
            p.images.push(f);
        }
    }
    p.skipped = skipped;
}

pub fn apply(s: &mut State, tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    if p.busy || p.images.is_empty() {
        return;
    }
    let Some((w, h)) = p.wanted() else {
        tx.focus("resize-width", true);
        return s.complain("Give a width or a height first", "Any whole number up to 30000.", tx);
    };
    p.busy = true;
    let (images, save) = (p.images.clone(), p.save);
    s.desk.long(move |_, tell| {
        let (mut done, mut failed) = (0, vec![]);
        for i in &images {
            match files::resize(i, w, h, save) {
                Ok(_) => done += 1,
                Err(why) => failed.push(why),
            }
        }
        let folder = images[0].path.parent().map(PathBuf::from).unwrap_or_default();
        tell(News::Files(Outcome::Resized { done, folder, failed }));
    });
}

pub fn done(s: &mut State, done: usize, folder: PathBuf, failed: Vec<String>, tx: &mut Tx) {
    if let Some(p) = page(s) {
        p.busy = false;
    }
    match failed.first() {
        None => s.tell(
            format!("{} saved", ui::count(done, "copy", "copies")),
            format!("Next to the originals in {}", folder.display()),
            tx,
        ),
        Some(why) => s.complain(format!("{} of {} did not work", failed.len(), failed.len() + done), why.clone(), tx),
    }
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Command('o') => {
            let filters = vec![(
                "Images".into(),
                ["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"].map(str::to_owned).to_vec(),
            )];
            tx.open_files(
                FileDialogOptions { title: "Choose images".into(), filters, ..Default::default() },
                |s: &mut State, picked, tx| {
                    if let Some(files) = s.picked(picked, tx) {
                        add(s, files);
                    }
                },
            );
        }
        Key::Enter if ev.mods.cmd && !tx.key_repeat() => apply(s, tx),
        _ => return false,
    }
    true
}

pub fn draw(p: &ResizePage) -> El {
    let page_el =
        el().key("resize").w_full().h_full().on_drop_files(|s: &mut State, files, _: &mut Tx| add(s, files.to_vec()));
    if p.images.is_empty() {
        return page_el.child(ui::notice(
            "resize",
            "Drop images here",
            "Or press Ctrl O to choose them. Copies are saved next to the originals, which stay as they are.",
        ));
    }
    let left = col()
        .w(292.0)
        .h_full()
        .padding(18.0)
        .gap(14.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .child(col().grow(1.0).min_w(0.0).child(ui::field(
                    "resize-width",
                    "Width",
                    "1200",
                    &p.width,
                    |s| page(s).map(|p| &mut p.width),
                    |_, _| {},
                )))
                .child(col().grow(1.0).min_w(0.0).child(ui::field(
                    "resize-height",
                    "Height",
                    "Any",
                    &p.height,
                    |s| page(s).map(|p| &mut p.height),
                    |_, _| {},
                ))),
        )
        .child(
            text("Give one side and the other follows. Give both and each image fits inside.")
                .font(look::NOTE)
                .color(ink().ash)
                .wrap(),
        )
        .child(text("Save as").font(look::NOTE).color(ink().ash))
        .child(ui::choices(
            "resize-as",
            "Save as",
            p.save,
            &[(SaveAs::Same, "Same"), (SaveAs::Png, "PNG"), (SaveAs::Jpeg, "JPEG"), (SaveAs::Webp, "WebP")],
            |s, v, _| {
                if let Some(p) = page(s) {
                    p.save = v;
                }
            },
        ));
    let mut list =
        col().key("images").role("list").label("Images").w_full().h_full().py(8.0).scroll(ScrollSpec::default());
    let wanted = p.wanted();
    for (i, image) in p.images.iter().enumerate() {
        let size = match wanted {
            Some((w, h)) => {
                let (w, h) = files::fit((image.width, image.height), w, h);
                format!("{} × {}  →  {w} × {h}", image.width, image.height)
            }
            None => format!("{} × {}", image.width, image.height),
        };
        list = list.child(
            row()
                .key(format!("image-{i}"))
                .role("listitem")
                .w_full()
                .h(38.0)
                .pl(18.0)
                .pr(10.0)
                .gap(12.0)
                .items_center()
                .child(
                    text(image.path.file_name().unwrap_or_default().to_string_lossy().into_owned())
                        .font(look::BODY)
                        .color(ink().bone)
                        .shrink()
                        .truncate_middle(),
                )
                .child(spacer())
                .child(text(size).font(look::NOTE).color(ink().ash).nowrap())
                .child(
                    el().key(format!("drop-{i}"))
                        .role("button")
                        .label("Leave this one out")
                        .focusable(true)
                        .size(24.0, 24.0)
                        .radius(6.0)
                        .center()
                        .hover(ink().iron)
                        .child(look::glyph("close", 14.0, ink().ash))
                        .on_press(move |s: &mut State, _: &mut Tx| {
                            if let Some(p) = page(s)
                                && i < p.images.len()
                            {
                                p.images.remove(i);
                            }
                        }),
                ),
        );
    }
    page_el.child(look::split(left, list))
}
