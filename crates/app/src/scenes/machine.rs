//! A made-up computer and engine for scenes and tests. Never part of a release build.

use crate::desk::Desk;
use crate::files::Picture;
use crate::state::State;
use crate::views::timers::Timer;
use bloodshed_engine::*;
use bloodshed_platform::{Access, Bitmap, Display, Failure, Paths, Platform, System};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

type Done<T> = bloodshed_platform::Result<T>;

/// What the machine was asked to do, in order.
#[derive(Clone, Default)]
pub struct Diary(pub Arc<Mutex<Vec<String>>>);
impl Diary {
    fn note(&self, what: impl Into<String>) {
        self.0.lock().unwrap().push(what.into());
    }
    #[cfg(test)]
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

/// What the code in the scene says. The engine drew it once, into `qr.txt`.
pub const LINK: &str = "https://example.org/a/longer/link?with=words";

thread_local! {
    /// The skin tone that the engine saved by itself.
    pub static SAVED_TONE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static BARE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A script has the same name as each command that asks first, and is listed above it.
    pub static TWIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The window in front, or why the desktop does not tell.
    pub static FRONT: std::cell::RefCell<Done<Option<Record>>> = std::cell::RefCell::new(Ok(Some(front())));
    /// How many more times our own window is still the one in front.
    pub static LINGERS: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    /// The window in front is on a second display, right of the first.
    pub static BESIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub static OPEN: std::cell::RefCell<Vec<Record>> = const { std::cell::RefCell::new(vec![]) };
    /// Why the desktop does not tell where the pointer is.
    pub static LOST: std::cell::RefCell<Option<Failure>> = const { std::cell::RefCell::new(None) };
}

pub fn front() -> Record {
    Record { key: "w1".into(), title: "Notes".into(), subtitle: "Private notes".into(), ..Record::default() }
}

/// From here on the engine has nothing to show.
pub fn empty() {
    BARE.set(true);
}

pub fn desk() -> Desk {
    with(Diary::default())
}
pub fn with(diary: Diary) -> Desk {
    BARE.set(false);
    FRONT.set(Ok(Some(front())));
    LINGERS.set(0);
    BESIDE.set(false);
    OPEN.take();
    LOST.take();
    Desk::inline(Box::new(Demo { diary: diary.clone(), notes: 3 }), Arc::new(Machine(diary)))
}

pub struct Machine(Diary);
impl Platform for Machine {
    fn paths(&self) -> Paths {
        let base = std::env::temp_dir().join(format!("bloodshed-demo-{}", std::process::id()));
        Paths { config: base.join("config"), data: base.join("data"), cache: base.join("cache") }
    }
    fn apps(&self) -> Done<Vec<Record>> {
        Ok(vec![])
    }
    fn file_roots(&self) -> Vec<PathBuf> {
        vec![]
    }
    fn launch_app(&self, key: &str) -> Done<()> {
        self.0.note(format!("launch {key}"));
        if key == "gone" { Err(Failure::Failed("The program was not found.".into())) } else { Ok(()) }
    }
    fn open_path(&self, path: &str) -> Done<()> {
        self.0.note(format!("open {path}"));
        Ok(())
    }
    fn open_url(&self, url: &str) -> Done<()> {
        self.0.note(format!("url {url}"));
        Ok(())
    }
    fn reveal(&self, path: &str) -> Done<()> {
        self.0.note(format!("reveal {path}"));
        Ok(())
    }
    fn windows(&self) -> Done<Vec<Record>> {
        Ok(OPEN.with_borrow(Clone::clone))
    }
    fn active_window(&self) -> Done<Option<Record>> {
        if LINGERS.get() > 0 {
            LINGERS.set(LINGERS.get() - 1);
            return Ok(Some(Record { key: "ours".into(), title: "Bloodshed".into(), ..Record::default() }));
        }
        FRONT.with_borrow(Clone::clone)
    }
    fn window_frame(&self, _: &str) -> Done<Rect> {
        Ok(Rect { x: if BESIDE.get() { 2000 } else { 0 }, y: 0, w: 800, h: 600 })
    }
    fn focus_window(&self, key: &str) -> Done<()> {
        self.0.note(format!("focus {key}"));
        Ok(())
    }
    fn move_window(&self, key: &str, to: Rect) -> Done<()> {
        self.0.note(format!("move {key} {},{} {}x{}", to.x, to.y, to.w, to.h));
        Ok(())
    }
    fn set_always_on_top(&self, key: &str, on: bool) -> Done<()> {
        self.0.note(format!("top {key} {on}"));
        Ok(())
    }
    fn displays(&self) -> Done<Vec<Display>> {
        let mut all = displays();
        if BESIDE.get() {
            let frame = Rect { x: 1920, y: 100, w: 1000, h: 800 };
            all.push(Display { id: "2".into(), frame, work_area: frame, primary: false, ..all[0].clone() });
        }
        Ok(all)
    }
    fn processes(&self) -> Done<Vec<Record>> {
        Ok(vec![])
    }
    fn kill(&self, pid: i64, force: bool) -> Done<()> {
        self.0.note(format!("kill {pid} {force}"));
        Ok(())
    }
    fn system(&self, what: System) -> Done<()> {
        self.0.note(format!("system {what:?}"));
        Ok(())
    }
    fn paste(&self, back: u32) -> Done<()> {
        self.0.note(format!("paste {back}"));
        Ok(())
    }
    fn keep_awake(&self, on: bool) -> Done<()> {
        self.0.note(format!("awake {on}"));
        Ok(())
    }
    fn capture(&self, _: Option<Rect>) -> Done<Bitmap> {
        Ok(Bitmap { width: 4, height: 4, rgba: vec![200; 64] })
    }
    fn pointer(&self) -> Done<(i64, i64)> {
        LOST.with_borrow(|why| why.clone().map_or(Ok((2, 2)), Err))
    }
    fn has_access(&self, _: Access) -> bool {
        true
    }
}

pub fn displays() -> Vec<Display> {
    vec![Display {
        id: "1".into(),
        frame: Rect { x: 0, y: 0, w: 1920, h: 1080 },
        work_area: Rect { x: 0, y: 30, w: 1920, h: 1050 },
        scale: 1.0,
        unit: 1.0,
        primary: true,
    }]
}
pub const HOSTS: &str = "127.0.0.1 localhost\n127.0.0.1 shop.test api.shop.test # Local shop\n#0.0.0.0 ads.example.com # Blocked\n192.168.1.20 printer\n::1 ip6-localhost ip6-loopback\n10.0.40.7 a-rather-long-machine-name.internal.example.org another-name.internal.example.org # Build machine in the other office\n";
pub fn photos() -> Vec<PathBuf> {
    (1..=14)
        .map(|i| format!("/home/mira/Pictures/IMG_{:04}.jpg", 1180 + i * 7).into())
        .chain(["/home/mira/Pictures/захід сонця над Тежу.jpg".into()])
        .collect()
}
pub fn pictures() -> Vec<Picture> {
    [
        ("IMG_1187.jpg", 4032, 3024),
        ("panorama of the whole bay at dusk, stitched from nine frames.png", 12000, 2800),
        ("портрет.webp", 1800, 2400),
        ("icon.png", 512, 512),
    ]
    .map(|(n, width, height)| Picture { path: format!("/home/mira/Pictures/{n}").into(), width, height })
    .to_vec()
}
pub fn timers(s: &mut State) {
    let now = crate::clock::unix_ms();
    s.timers.list = vec![
        Timer { label: "Tea".into(), total: 240_000, ends: Some(now + 95_000), left: 0 },
        Timer { label: "Focus".into(), total: 1_500_000, ends: None, left: 1_210_000 },
        Timer { label: String::new(), total: 5_400_000, ends: Some(now + 5_000_000), left: 0 },
    ];
    (s.timers.had, s.timers.laps) = (83_400, vec![64_200, 31_900]);
}

/// Section, kind, title, subtitle, accessory, icon.
type Line = (u8, RowKind, &'static str, &'static str, &'static str, &'static str);
const ROOT: &[Line] = &[
    (10, RowKind::App, "Firefox", "Web browser", "App", "firefox"),
    (10, RowKind::Command, "Clipboard history", "Find what you copied", "Command", "glyph:clipboard"),
    (10, RowKind::App, "Files", "Browse the file system", "App", "system-file-manager"),
    (10, RowKind::File, "invoice-december.pdf", "~/Documents/Accounts", "File", ""),
    (3, RowKind::Command, "Snap window left", "Fill the left half of the screen", "Command", "glyph:snap"),
    (3, RowKind::Command, "Pick a colour", "Copy a colour from the screen", "Command", "glyph:loupe"),
    (3, RowKind::Command, "Emoji", "Search emoji and symbols", "Command", "glyph:emoji"),
    (3, RowKind::Command, "Timers", "Timers and a stopwatch", "Command", "glyph:timer"),
    (3, RowKind::Command, "Rename files", "Rename many files at once", "Command", "glyph:rename"),
    (3, RowKind::Command, "Settings", "Hotkeys, appearance, privacy", "Command", "glyph:settings"),
    (5, RowKind::File, "nocturne.flac", "~/Music/Chopin", "File", ""),
    (5, RowKind::File, "final figures", "~/Documents/Accounts/2026", "Folder", "glyph:folder"),
];
const LONG: &[Line] = &[
    (
        1,
        RowKind::File,
        "long minutes of the annual general meeting, second draft with comments from everybody (final) (2).docx",
        "~/Documents/Association/Minutes/2026/Annual general meeting/Drafts",
        "File",
        "",
    ),
    (
        4,
        RowKind::Window,
        "long 東京都庁舎の展望台からの眺め、夜景、そして富士山の写真を整理する方法について",
        "ブラウザ",
        "Workspace 2",
        "",
    ),
    (4, RowKind::Window, "long الدليل الكامل للمبتدئين في التصوير الليلي", "متصفح", "Workspace 1", ""),
    (
        5,
        RowKind::File,
        "long звіт про використання електроенергії за четвертий квартал.ods",
        "~/Документи/Рахунки",
        "File",
        "",
    ),
    (5, RowKind::File, "long 👩‍👩‍👧‍👦 family list.txt", "~/Desktop", "File", ""),
];
const CLIPS: &[Line] = &[
    (12, RowKind::Clip, "Meet at the north entrance at 18:40, bring the tickets.", "", "2 min", "glyph:text"),
    (12, RowKind::Clip, "Image, 1280 × 800", "", "9 min", "glyph:image"),
    (12, RowKind::Clip, "#1E6F5C", "", "14 min", "glyph:color"),
    (12, RowKind::Clip, "https://example.org/articles/2026/the-long-way-round?ref=home", "", "1 hour", "glyph:link"),
    (
        13,
        RowKind::Clip,
        "SELECT name, count(*) FROM visits GROUP BY name ORDER BY 2 DESC LIMIT 20;",
        "",
        "Yesterday",
        "glyph:text",
    ),
    (13, RowKind::Clip, "Дякую! Побачимось у четвер.", "", "Yesterday", "glyph:text"),
];
const WINDOWS: &[Line] = &[
    (0, RowKind::Window, "Inbox (3)", "Mail", "Workspace 1", ""),
    (0, RowKind::Window, "budget-2027.ods", "Spreadsheet", "Workspace 1", ""),
    (0, RowKind::Window, "mira@desk: ~/Projects", "Terminal", "Workspace 2", ""),
];
const PROCESSES: &[Line] = &[
    (0, RowKind::Process, "firefox", "1.8 GB", "12% CPU", ""),
    (0, RowKind::Process, "files", "212 MB", "1% CPU", ""),
    (0, RowKind::Process, "cargo", "640 MB", "0% CPU", ""),
];
const SNIPPETS: &[Line] = &[
    (0, RowKind::Snippet, "Work address", "addr", "", "glyph:snippet"),
    (0, RowKind::Snippet, "Sign-off", "best", "", "glyph:snippet"),
    (0, RowKind::Snippet, "Meeting notes", "meet", "", "glyph:snippet"),
];
const LINKS: &[Line] = &[
    (0, RowKind::Quicklink, "Search the wiki", "wiki.example.org", "wiki", "glyph:link"),
    (0, RowKind::Quicklink, "Issue tracker", "bugs.example.org", "bug", "glyph:link"),
];
/// Key, title, glyph. `snap-left` needs to know the screen it works on.
const COMMANDS: &[(&str, &str, &str)] = &[
    ("clipboard", "Clipboard history", "clipboard"),
    ("emoji", "Emoji", "emoji"),
    ("windows", "Switch window", "window"),
    ("snap-left", "Snap window left", "snap"),
    ("zones", "Edit window zones", "zones"),
    ("processes", "Processes", "process"),
    ("pick-color", "Pick a colour", "loupe"),
    ("ruler", "Measure the screen", "ruler"),
    ("capture", "Capture a region", "capture"),
    ("find-pointer", "Find the pointer", "pointer"),
    ("rename", "Rename files", "rename"),
    ("resize", "Resize images", "resize"),
    ("hosts", "Edit the hosts file", "hosts"),
    ("notes", "Notes", "notes"),
    ("timers", "Timers", "timer"),
    ("empty-trash", "Empty the trash", "trash"),
    ("settings", "Settings", "settings"),
    ("clear-clipboard", "Clear clipboard history", "trash"),
];
const EMOJI: &str = "😀 grinning face|😂 tears of joy|🥲 smiling with a tear|😍 heart eyes|😎 sunglasses|🤔 thinking|😴 sleeping|🥳 party|😭 crying|😡 angry|👍 thumbs up|👎 thumbs down|👏 clapping|🙏 folded hands|💪 strong arm|👀 eyes|❤️ red heart|🖤 black heart|💔 broken heart|🩸 drop of blood|🔥 fire|✨ sparkles|🎉 confetti|☕ hot drink|🍕 pizza|🍎 apple|🌍 earth|🌙 moon|⭐ star|⚡ lightning|☔ rain|❄️ snow|🐈 cat|🐕 dog|🦇 bat|🌹 rose|🕯️ candle|🗝️ old key|⚔️ crossed swords|🏰 castle|→ arrow right|← arrow left|✓ check mark|× multiplication sign|€ euro sign|° degree sign|— long dash|… ellipsis";

struct Demo {
    diary: Diary,
    notes: u32,
}

fn no(message: &str) -> EngineError {
    EngineError { code: 4, message: message.into() }
}

impl Demo {
    fn rows(scope: Scope, text: &str) -> Vec<Row> {
        let q = text.trim().to_lowercase();
        if BARE.get() {
            return vec![];
        }
        if scope == Scope::Root && q.starts_with(|c: char| c.is_ascii_digit()) {
            return vec![
                row(1, (6, RowKind::Answer, "155.40", "129.50 × 1.2", "Sum", "glyph:answer"), vec![]),
                row(2, (14, RowKind::Fallback, "Search the web", "129.50 * 1.2", "", "glyph:search"), vec![]),
            ];
        }
        if let Some(i) = COMMANDS.iter().position(|c| c.2 == "trash" && c.1.to_lowercase() == q) {
            let line = |kind| (1, kind, COMMANDS[i].1, "", "", "glyph:trash");
            let twin = TWIN.get().then(|| row(900, line(RowKind::Script), vec![]));
            return twin.into_iter().chain([row(100 + i as u64, line(RowKind::Command), vec![])]).collect();
        }
        let lines: Vec<Line> = match scope {
            Scope::Root if q.starts_with("long") => LONG.to_vec(),
            Scope::Root => ROOT.to_vec(),
            Scope::Files => vec![
                (0, RowKind::File, "quarterly-report.pdf", "~/Documents/2026", "Today", ""),
                (0, RowKind::File, "report-template.odt", "~/Documents/Templates", "3 days", ""),
                (0, RowKind::File, "reports", "~/Projects/shop", "Folder", "glyph:folder"),
            ],
            Scope::Clipboard => CLIPS.to_vec(),
            Scope::Windows => WINDOWS.to_vec(),
            Scope::Processes => PROCESSES.to_vec(),
            Scope::Snippets => SNIPPETS.to_vec(),
            Scope::Quicklinks => LINKS.to_vec(),
            Scope::Commands => COMMANDS.iter().map(|c| (0, RowKind::Command, c.1, "", "", "glyph:command")).collect(),
            Scope::Emoji => {
                return EMOJI
                    .split('|')
                    .enumerate()
                    .filter_map(|(i, e)| {
                        let (face, name) = e.split_once(' ')?;
                        let mut r = row(i as u64 + 1, (0, RowKind::Emoji, name, "", "", face), vec![]);
                        r.actions = vec![act(1, "Paste", ""), act(2, "Copy", "ctrl+shift+c")];
                        name.contains(&q).then_some(r)
                    })
                    .collect();
            }
        };
        lines
            .into_iter()
            .enumerate()
            .filter_map(|(i, mut line)| {
                let matches = if q.is_empty() {
                    vec![]
                } else {
                    let at = line.2.to_lowercase().find(&q)?;
                    vec![(at as u16, q.len() as u16)]
                };
                if !q.is_empty() && scope == Scope::Root && i == 0 {
                    line.0 = 1;
                }
                Some(row(i as u64 + 1, line, matches))
            })
            .collect()
    }
}

fn act(id: u16, label: &str, shortcut: &str) -> Action {
    Action { id, label: label.into(), shortcut: shortcut.into() }
}
fn row(id: u64, (section, kind, title, subtitle, accessory, icon): Line, matches: Vec<(u16, u16)>) -> Row {
    let actions = match kind {
        RowKind::App => {
            vec![act(1, "Open", ""), act(2, "Show in folder", "ctrl+shift+enter"), act(3, "Copy name", "ctrl+shift+c")]
        }
        RowKind::File => {
            vec![act(1, "Open", ""), act(2, "Show in folder", "ctrl+shift+enter"), act(3, "Copy path", "ctrl+shift+c")]
        }
        RowKind::Clip => vec![
            act(1, "Paste", ""),
            act(3, "Copy", "ctrl+shift+c"),
            act(4, "Pin", "ctrl+shift+p"),
            act(2, "Delete", "ctrl+shift+d"),
        ],
        RowKind::Process => vec![act(1, "Stop", ""), act(2, "Force to stop", "ctrl+shift+f")],
        RowKind::Window => vec![act(1, "Switch to it", ""), act(2, "Close", "ctrl+shift+w")],
        RowKind::Snippet | RowKind::Quicklink => vec![
            act(1, if kind == RowKind::Snippet { "Paste" } else { "Open" }, ""),
            act(4, "Edit", "ctrl+e"),
            act(2, "Delete", "ctrl+shift+d"),
        ],
        RowKind::Answer => vec![act(1, "Copy", ""), act(9, "Paste", "ctrl+shift+v")],
        _ => vec![act(1, "Open", "")],
    };
    Row {
        id,
        kind,
        section,
        flags: u16::from(title == "Snap window left"),
        score: 0,
        title: title.into(),
        subtitle: subtitle.into(),
        icon: icon.into(),
        accessory: accessory.into(),
        matches,
        actions,
    }
}

impl Engine for Demo {
    fn ingest(&mut self, kind: IngestKind, _: IngestMode, records: &[Record]) -> Result<()> {
        if kind == IngestKind::Clip {
            self.diary.note(format!("clip {}", records[0].title));
        }
        Ok(())
    }
    fn query(&mut self, scope: Scope, text: &str, limit: u32, _: u64) -> Result<Results> {
        self.diary.note(format!("query {text}"));
        if text.starts_with('!') {
            return Err(no("The index file is damaged. It is rebuilt the next time Bloodshed starts."));
        }
        let mut rows = Self::rows(scope, text);
        rows.truncate(limit as usize);
        Ok(Results { rows, elapsed_us: 0 })
    }
    fn act(&mut self, row: u64, action: u16, arg: &str, _: u64) -> Result<Vec<Effect>> {
        self.diary.note(format!("act {row} {action} {arg}").trim_end().to_owned());
        Ok(match (row, action, arg) {
            (1, 1, _) => vec![Effect::LaunchApp("firefox".into())],
            (2, 1, _) => vec![Effect::PushView { view: "clipboard".into(), arg: String::new() }],
            (_, 2, "") => vec![Effect::Confirm { prompt: "Stop files?".into(), token: "sure".into() }],
            (_, 2, "sure") => vec![Effect::KillProcess { pid: 42, force: true }],
            (3, 1, _) => vec![Effect::LaunchApp("gone".into())],
            (100, 1, _) => vec![Effect::PushView { view: "clipboard".into(), arg: String::new() }],
            (115 | 117, 1, "") => vec![Effect::Confirm { prompt: "Is that all right?".into(), token: "sure".into() }],
            (5 | 103, 1, area) => {
                let v: Value = serde_json::from_str(area).map_err(|_| no("The screen is not known."))?;
                vec![Effect::MoveWindow(
                    String::new(),
                    Rect {
                        x: v["x"].as_i64().unwrap(),
                        y: v["y"].as_i64().unwrap(),
                        w: v["w"].as_i64().unwrap() / 2,
                        h: v["h"].as_i64().unwrap(),
                    },
                )]
            }
            (_, 3, _) => vec![Effect::CopyText("copied".into())],
            (_, 8, "") => vec![Effect::System("read-clipboard".into())],
            (_, 8, live) => vec![Effect::PasteText {
                text: format!("<{}>", live.rsplit('\u{1f}').next().unwrap_or_default()),
                back: 0,
            }],
            (_, 9, _) => vec![Effect::PasteText { text: "pasted".into(), back: 2 }],
            _ => vec![Effect::Hide],
        })
    }
    fn call(&mut self, name: &str, body: &str, _: u64) -> Result<String> {
        let v: Value = serde_json::from_str(body).map_err(|e| no(&e.to_string()))?;
        if !matches!(name, "command.list" | "text.list") {
            self.diary.note(format!("call {name} {body}"));
        }
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        let now = crate::clock::unix_ms();
        let out = match name {
            "command.list" => Value::Array(COMMANDS.iter().enumerate().map(|(i, c)| json!({ "key": c.0, "id": (100 + i).to_string(), "title": c.1, "subtitle": "", "flags": u8::from(c.0 == "snap-left") })).collect()),
            "clip.get" => match text("id").parse::<usize>().or_else(|_| text("key").parse()).unwrap_or(1) {
                2 => json!({ "kind": "image", "path": "", "width": 1280, "height": 800, "source": "Screenshot", "stamp": now - 540_000 }),
                3 => json!({ "kind": "color", "text": "#1E6F5C", "source": "Drawing", "stamp": now - 840_000 }),
                5 => json!({ "kind": "text", "text": "SELECT name, count(*)\nFROM visits\nWHERE stamp > now() - interval '30 days'\nGROUP BY name\nORDER BY 2 DESC\nLIMIT 20;", "source": "Editor", "stamp": now - 90_000_000 }),
                n => json!({ "kind": "text", "text": CLIPS.get(n.wrapping_sub(1)).map_or("", |c| c.2), "source": "Messages", "stamp": now - 130_000 }),
            },
            "snippet.get" => json!({ "key": "s1", "name": "Work address", "keyword": "addr", "kind": "text", "text": "Mira Vance\n14 Harbour Street\nLisbon {date}" }),
            "quicklink.get" => json!({ "key": "q1", "name": "Search the wiki", "keyword": "wiki", "url": "https://wiki.example.org/search?q={query}" }),
            "snippet.save" | "quicklink.save" => json!({ "key": "s9" }),
            "note.list" if BARE.get() => json!([]),
            "note.list" => json!([
                { "key": "n1", "text": "Shopping\nbread, garlic, candles, red thread", "stamp": now - 400_000 },
                { "key": "n2", "text": "Ідеї для подорожі\nЛісабон у березні", "stamp": now - 90_000_000 },
                { "key": "n3", "text": "A note whose first line is far too long to fit in the narrow column on the left side", "stamp": now - 400_000_000 }]),
            "note.save" => { if text("key").is_empty() { self.notes += 1; json!({ "key": format!("n{}", self.notes) }) } else { json!({ "key": text("key") }) } }
            "text.list" => json!([
                { "id": "upper", "label": "Upper case", "hint": "Text to change" }, { "id": "lower", "label": "Lower case", "hint": "" }, { "id": "title", "label": "Title case", "hint": "" },
                { "id": "sort", "label": "Sort lines", "hint": "" }, { "id": "count", "label": "Count words", "hint": "" }, { "id": "json", "label": "Format JSON", "hint": "Paste some JSON" },
                { "id": "base64", "label": "Encode Base64", "hint": "" }, { "id": "sha256", "label": "SHA-256", "hint": "" }, { "id": "uuid", "label": "New UUID", "hint": "How many", "live": false }]),
            "text.run" => match text("id").as_str() {
                "json" => json!({ "output": "", "error": "Line 1, column 9: a value is missing after the comma." }),
                "uuid" => json!({ "output": "3f1c9a52-6d0e-4b7a-9f63-0a5be1c7d284" }), "lower" => json!({ "output": text("input").to_lowercase() }),
                _ => json!({ "output": text("input").to_uppercase() }),
            },
            "qr" => {
                let rows: Vec<&str> = include_str!("qr.txt").lines().collect();
                json!({ "size": rows.len(), "rows": rows })
            }
            "color.formats" => {
                let hex = text("hex");
                if !hex.starts_with('#') || hex.len() != 7 { return Err(no("That is not a colour.")); }
                json!([{ "label": "HEX", "value": hex }, { "label": "RGB", "value": "rgb(196 18 43)" }, { "label": "HSL", "value": "hsl(352 83% 42%)" }, { "label": "OKLCH", "value": "oklch(0.527 0.206 22.6)" }])
            }
            "rename.plan" => {
                let (find, replace) = (v["rules"]["find"].as_str().unwrap_or_default(), v["rules"]["replace"].as_str().unwrap_or_default());
                let upper = v["rules"]["case"] == "upper";
                Value::Array(v["names"].as_array().unwrap().iter().enumerate().map(|(i, n)| {
                    let from = n.as_str().unwrap();
                    let to = if find.is_empty() { from.to_owned() } else { from.replace(find, replace) };
                    let to = if upper { to.to_uppercase() } else { to };
                    if find == "clash" && i == 1 { json!({ "from": from, "to": "same.jpg", "problem": "Two files would have this name" }) } else { json!({ "from": from, "to": to }) }
                }).collect())
            }
            "hosts.parse" => Value::Array(text("text").lines().filter(|l| !l.trim().is_empty()).map(|l| {
                let bare = l.trim_start_matches('#');
                let (entry, comment) = bare.split_once('#').unwrap_or((bare, ""));
                let (ip, names) = entry.trim().split_once(char::is_whitespace).unwrap_or((entry, ""));
                if ip.parse::<std::net::IpAddr>().is_err() { return json!({ "raw": l }); }
                json!({ "on": !l.starts_with('#'), "ip": ip, "names": names.trim(), "comment": comment.trim() })
            }).collect()),
            "hosts.write" => json!({ "text": "127.0.0.1 localhost\n" }),
            "settings.get" => serde_json::to_value(crate::api::Settings { first_run_done: true, skin_tone: SAVED_TONE.get(), ..Default::default() }).unwrap(),
            "settings.import" => json!({ "settings": 4, "snippets": 3, "quicklinks": 1, "notes": 2, "skipped": [] }),
            "tools.problems" => json!([]),
            "settings.set" | "note.delete" => json!({}),
            "settings.export" => json!({ "json": "{}" }),
            other => return Err(no(&format!("There is no `{other}`."))),
        };
        Ok(json!({ "ok": out }).to_string())
    }
}
