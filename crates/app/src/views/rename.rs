//! Renames many files at once, showing every new name before anything happens.

use crate::api::{self, RenameRules, Renamed};
use crate::desk::{News, Slot};
use crate::files::{self, Outcome};
use crate::look::{self, ink};
use crate::state::{Page, State, refill};
use crate::ui;
use rune::{El, FileDialogOptions, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, text};
use serde_json::json;
use std::path::PathBuf;

#[derive(Default)]
pub struct RenamePage {
    pub files: Vec<PathBuf>,
    pub find: TextEdit,
    pub replace: TextEdit,
    pub prefix: TextEdit,
    pub suffix: TextEdit,
    pub regex: bool,
    pub number: bool,
    pub case: &'static str,
    pub plan: Vec<Renamed>,
    asked: u64,
    answered: u64,
    pub trouble: Option<String>,
    /// The last batch, turned round.
    undo: Vec<(PathBuf, PathBuf)>,
    busy: bool,
}

const CASES: &[(&str, &str)] = &[("", "As is"), ("lower", "lower"), ("upper", "UPPER"), ("title", "Title")];

impl RenamePage {
    fn changes(&self) -> usize {
        self.plan.iter().filter(|p| p.to != p.from).count()
    }
    fn problems(&self) -> usize {
        self.plan.iter().filter(|p| p.problem.is_some()).count()
    }
    pub fn status(&self) -> String {
        if self.files.is_empty() {
            return String::new();
        }
        if self.problems() > 0 {
            return format!("{} to sort out first", ui::count(self.problems(), "clash", "clashes"));
        }
        format!("{} of {} will change", self.changes(), ui::count(self.files.len(), "file", "files"))
    }
    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        let mut out = vec![];
        if !self.undo.is_empty() {
            out.push(("Undo", "ctrl+shift+z"));
        }
        out.push(("Choose files", "ctrl+o"));
        if self.changes() > 0 && self.problems() == 0 {
            out.push(("Rename", "ctrl+enter"));
        }
        out
    }
}

fn page(s: &mut State) -> Option<&mut RenamePage> {
    // Also with another page over it, or what comes in meanwhile is lost.
    s.stack.iter_mut().rev().find_map(|p| if let Page::Rename(p) = p { Some(&mut **p) } else { None })
}
fn name(p: &std::path::Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn ask(s: &mut State) {
    let Some(p) = page(s) else { return };
    let rules = RenameRules {
        find: p.find.text.clone(),
        replace: p.replace.text.clone(),
        regex: p.regex,
        case: p.case.into(),
        prefix: p.prefix.text.clone(),
        suffix: p.suffix.text.clone(),
        number: p.number,
    };
    // With their folders: two files of one name in different ones do not get in each other's way.
    let names: Vec<String> = p.files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
    let seq = s.call(Slot::RenamePlan, api::name::RENAME_PLAN, json!({ "names": names, "rules": rules }));
    if let Some(p) = page(s) {
        p.asked = seq;
    }
}

pub fn answer(s: &mut State, seq: u64, value: Result<Vec<Renamed>, String>) {
    let Some(p) = page(s).filter(|p| p.asked == seq) else { return };
    p.answered = seq;
    match value {
        Ok(mut plan) => {
            for (r, f) in plan.iter_mut().zip(&p.files) {
                let folder = f.to_string_lossy().len() - name(f).len();
                for path in [&mut r.from, &mut r.to] {
                    if let Some(name) = path.get(folder..) {
                        *path = name.to_owned();
                    }
                }
            }
            (p.plan, p.trouble) = (plan, None);
        }
        Err(why) => p.trouble = Some(why),
    }
}

pub fn add(s: &mut State, files: &[PathBuf], tx: &mut Tx) {
    let Some(p) = page(s) else { return };
    // The fields come with the first files, and the first of them takes the keyboard.
    if p.files.is_empty() {
        tx.focus_when_shown("rename-find", false);
    }
    for f in files {
        if !p.files.contains(f) {
            p.files.push(f.clone());
        }
    }
    p.files.sort();
    ask(s);
}

pub fn apply(s: &mut State) {
    let Some(p) = page(s) else { return };
    // Never act on a preview that is older than the rules on screen.
    if p.busy
        || p.asked != p.answered
        || p.trouble.is_some()
        || p.problems() > 0
        || p.changes() == 0
        || p.plan.len() != p.files.len()
    {
        return;
    }
    let pairs: Vec<_> = p
        .files
        .iter()
        .zip(&p.plan)
        .filter(|(_, r)| r.to != r.from)
        .map(|(f, r)| (f.clone(), f.with_file_name(&r.to)))
        .collect();
    p.busy = true;
    go(s, pairs, false);
}
fn go(s: &mut State, pairs: Vec<(PathBuf, PathBuf)>, undone: bool) {
    s.desk.deed(move |_| {
        let result = files::rename(&pairs).map_err(|e| e.to_string());
        Some(News::Files(Outcome::Renamed { pairs, undone, result }))
    });
}

pub fn done(s: &mut State, pairs: Vec<(PathBuf, PathBuf)>, undone: bool, result: Result<(), String>, tx: &mut Tx) {
    let n = pairs.len();
    if let Some(p) = page(s) {
        p.busy = false;
        if result.is_ok() {
            for f in &mut p.files {
                if let Some((_, to)) = pairs.iter().find(|(from, _)| from == f) {
                    *f = to.clone();
                }
            }
            p.undo = if undone { vec![] } else { pairs.into_iter().map(|(a, b)| (b, a)).collect() };
            for e in [&mut p.find, &mut p.replace, &mut p.prefix, &mut p.suffix] {
                refill(e, "");
            }
            (p.case, p.number) = ("", false);
        } else if undone {
            p.undo = pairs;
        }
    }
    match result {
        Ok(()) if undone => s.tell("Names put back", ui::count(n, "file", "files"), tx),
        Ok(()) => {
            s.tell(format!("{} renamed", ui::count(n, "file", "files")), "Ctrl Shift Z puts the old names back.", tx)
        }
        Err(why) => s.complain("Nothing was renamed", why, tx),
    }
    ask(s);
}

pub fn keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Command('o') => tx.open_files(
            FileDialogOptions { title: "Choose files to rename".into(), ..Default::default() },
            |s: &mut State, picked, tx| {
                if let Some(files) = s.picked(picked, tx) {
                    add(s, &files, tx);
                }
            },
        ),
        Key::Enter if ev.mods.cmd && !tx.key_repeat() => apply(s),
        Key::Command('z' | 'Z') if ev.mods.shift => {
            let Some(p) = page(s).filter(|p| !p.undo.is_empty() && !p.busy) else { return false };
            let pairs = std::mem::take(&mut p.undo);
            p.busy = true;
            go(s, pairs, true);
        }
        _ => return false,
    }
    true
}

/// One file: its name now, its name then, and room for what is wrong with that.
const LINE: f32 = 42.0;

pub fn draw(p: &RenamePage) -> El {
    let page_el =
        el().key("rename").w_full().h_full().on_drop_files(|s: &mut State, files, tx: &mut Tx| add(s, files, tx));
    if p.files.is_empty() {
        return page_el.child(ui::notice(
            "rename",
            "Drop files here",
            "Or press Ctrl O to choose them. You see every new name before anything changes.",
        ));
    }
    let edit = |key: &'static str, name: &str, hint: &str, e: &TextEdit, lens: fn(&mut RenamePage) -> &mut TextEdit| {
        ui::field(key, name, hint, e, move |s| page(s).map(lens), |s, _| ask(s))
    };
    let left = col()
        .key("rules")
        .w(300.0)
        .h_full()
        .padding(18.0)
        .gap(12.0)
        .scroll(ScrollSpec::default())
        .child(edit("rename-find", "Find", "IMG_", &p.find, |p| &mut p.find))
        .child(edit("rename-replace", "Replace with", "Holiday ", &p.replace, |p| &mut p.replace))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(edit("rename-prefix", "Add before", "", &p.prefix, |p| &mut p.prefix)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(edit("rename-suffix", "Add after", "", &p.suffix, |p| &mut p.suffix)),
                ),
        )
        .child(ui::choices("rename-case", "Letters", p.case, CASES, |s, case, _| {
            if let Some(p) = page(s) {
                p.case = case;
            }
            ask(s);
        }))
        .child(small_switch("rename-number", "Number them", p.number, |p| &mut p.number))
        .child(small_switch("rename-regex", "Find is a pattern", p.regex, |p| &mut p.regex));
    let (plan, keys, n) = (p.plan.clone(), p.files.clone(), p.plan.len());
    let list = match &p.trouble {
        Some(why) => ui::notice("warning", "That pattern does not work", why),
        None => col()
            .key("plan")
            .role("list")
            .label("New names")
            .w_full()
            .h_full()
            .py(8.0)
            .scroll(ScrollSpec::default())
            .child(col().w_full().key("plan-rows").virtual_rows(
                n,
                LINE,
                move |_: &State, i| keys.get(i).map_or(String::new(), |f| f.display().to_string()).into(),
                move |_: &State, i| {
                    let Some(r) = plan.get(i) else { return el() };
                    let same = r.from == r.to;
                    let tint = match &r.problem {
                        Some(_) => ink().ember,
                        None if same => ink().ash,
                        None => ink().bone,
                    };
                    let after = if same { "Stays the same".to_owned() } else { r.to.clone() };
                    let mut to = col()
                        .grow(1.0)
                        .flex_basis(0.0)
                        .min_w(0.0)
                        .child(text(after).font(look::BODY).color(tint).truncate_middle());
                    if let Some(why) = &r.problem {
                        to = to.child(text(why.clone()).font(look::NOTE).color(ink().ember).truncate());
                    }
                    row()
                        .w_full()
                        .h(LINE)
                        .px(18.0)
                        .gap(14.0)
                        .items_center()
                        .role("listitem")
                        .label(format!("{} becomes {}. {}", r.from, r.to, r.problem.as_deref().unwrap_or("")))
                        .child(
                            text(r.from.clone())
                                .font(look::BODY)
                                .color(ink().ash)
                                .truncate_middle()
                                .grow(1.0)
                                .flex_basis(0.0)
                                .min_w(0.0),
                        )
                        .child(to)
                },
            )),
    };
    page_el.child(look::split(left, list))
}

fn small_switch(key: &'static str, name: &'static str, on: bool, lens: fn(&mut RenamePage) -> &mut bool) -> El {
    row().w_full().items_center().child(text(name).font(look::BODY).color(ink().bone).grow(1.0)).child(ui::switch(
        key,
        name,
        on,
        move |s, _| {
            if let Some(p) = page(s) {
                let on = lens(p);
                *on = !*on;
            }
            ask(s);
        },
    ))
}
