//! What the window knows. Drawing lives in `ui` and `views`; this file never builds an element.

use crate::api::{self, Settings};
use crate::desk::{Desk, EngineJob, News, Slot};
use crate::host::{Ask, Host};
use crate::views::{
    color::ColorPage, form::FormPage, hosts::HostsPage, list::ListPage, notes::NotesPage, qr::QrPage,
    rename::RenamePage, resize::ResizePage, settings::SettingsPage, text::TextPage, timers::Timers,
    welcome::WelcomePage, zones::ZonesPage,
};
use bloodshed_engine::{IngestKind, IngestMode, Record, Scope};
use bloodshed_forge::door::Knell;
use bloodshed_platform::flag;
use rune::Tx;
use serde_json::{Value, json};
use std::time::Instant;

pub enum Page {
    List(Box<ListPage>),
    Form(Box<FormPage>),
    Zones(Box<ZonesPage>),
    Text(Box<TextPage>),
    Qr(Box<QrPage>),
    Color(Box<ColorPage>),
    Rename(Box<RenamePage>),
    Resize(Box<ResizePage>),
    Hosts(Box<HostsPage>),
    Notes(Box<NotesPage>),
    Timers(Box<rune::TextEdit>),
    Settings(Box<SettingsPage>),
    Welcome(Box<WelcomePage>),
    About,
}

impl Page {
    /// Work that closing the window must not lose. Everything else starts over at the search field.
    pub fn unfinished(&self) -> bool {
        match self {
            Page::Form(_) | Page::Hosts(_) | Page::Zones(_) | Page::Welcome(_) => true,
            Page::Rename(p) => !p.files.is_empty(),
            Page::Resize(p) => !p.images.is_empty(),
            Page::Text(p) => !p.is_reading() && !p.input.text.is_empty(),
            _ => false,
        }
    }
    /// A page somebody works in stays when another app takes the focus. The rest get out of the way.
    pub fn stays(&self) -> bool {
        !matches!(self, Page::List(_) | Page::About | Page::Timers(_))
    }

    /// Whether this is the page [`State::open_view`] opens by that name.
    fn is(&self, view: &str) -> bool {
        view == match self {
            Page::List(l) => match l.scope {
                Scope::Root => return false,
                Scope::Files => "files",
                Scope::Clipboard => "clipboard",
                Scope::Emoji => "emoji",
                Scope::Snippets => "snippets",
                Scope::Quicklinks => "quicklinks",
                Scope::Windows => "windows",
                Scope::Processes => "processes",
                Scope::Commands => "commands",
            },
            Page::Text(p) if p.is_reading() => return false,
            // Each is about another entry.
            Page::Form(_) => return false,
            Page::Text(_) => "text",
            Page::Zones(_) => "zones",
            Page::Qr(_) => "qr",
            Page::Color(_) => "color",
            Page::Rename(_) => "rename",
            Page::Resize(_) => "resize",
            Page::Hosts(_) => "hosts",
            Page::Notes(_) => "notes",
            Page::Timers(_) => "timers",
            Page::Settings(_) => "settings",
            Page::Welcome(_) => "welcome",
            Page::About => "about",
        }
    }

    /// The field that has the keyboard when the page opens.
    pub fn first_focus(&self) -> &'static str {
        match self {
            Page::List(_) | Page::Timers(_) | Page::Color(_) => "query",
            Page::Form(_) => "form-0",
            Page::Text(_) => "text-in",
            Page::Qr(_) => "qr-in",
            Page::Rename(_) => "rename-find",
            Page::Resize(_) => "resize-width",
            Page::Hosts(_) => "hosts-list",
            Page::Notes(_) => "note-body",
            Page::Zones(_) => "zones-canvas",
            Page::Settings(_) => "settings-tabs",
            Page::Welcome(_) => "welcome-go",
            Page::About => "about-back",
        }
    }
}

/// Our entry among GNOME's own shortcuts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gnome {
    /// The hotkey it has there, once the user has asked for it.
    pub key: Option<String>,
    /// Why it was refused.
    pub refused: Option<String>,
}

/// The list of what a row can do.
#[derive(Default)]
pub struct Actions {
    pub row: u64,
    pub query: rune::TextEdit,
    pub sel: usize,
}

/// A destructive action waiting for the user to mean it.
#[derive(Clone, Debug, PartialEq)]
pub struct Hold {
    pub row: u64,
    pub action: u16,
    pub token: String,
    pub prompt: String,
    pub stage: HoldStage,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HoldStage {
    /// Enter has not been pressed since the question appeared.
    Asked,
    /// Enter is down; the row fills until this moment on the app clock.
    Filling { until: f64 },
}
pub const HOLD_SECONDS: f64 = bloodshed_forge::Fill::HOLD as f64;

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub title: String,
    pub body: String,
    pub bad: bool,
    /// How long it stays, in seconds.
    long: f64,
    pub until: f64,
}

/// How old the list of files may be, in seconds, when the window is shown.
pub const FILES_AGE: f64 = 30.0;
/// The most rows a list asks for.
pub const ROWS: usize = 200;
const DRY: rune::WakeKey = rune::WakeKey::new(0x6472_795f_626c_6f6f);

pub struct State {
    pub desk: Desk,
    pub host: Host,
    /// Never empty: the first page is root search.
    pub stack: Vec<Page>,
    pub actions: Option<Actions>,
    pub hold: Option<Hold>,
    pub toast: Option<Toast>,
    pub settings: Settings,
    pub commands: Vec<Command>,
    pub unsaved: crate::views::notes::Unsaved,
    pub timers: Timers,
    pub icons: crate::icons::Icons,
    pub visible: bool,
    /// Only a software renderer is there, so the light profile is on unless the user says otherwise.
    pub software: bool,
    /// The first show has all it needs: the settings, the screen and the metal of the frame.
    pub staged: bool,
    /// When the wait for that began.
    since: Option<f64>,
    looked: bool,
    /// Whether there is a card to draw with. Automatic quality follows it.
    pub card: bool,
    pub system_reduced_motion: bool,
    pub screen_reader: bool,
    /// Numbers questions to the engine; answers carry the number back.
    pub seq: u64,
    pub stage: Option<Box<crate::stage::Stage>>,
    pub displays: Vec<bloodshed_platform::Display>,
    /// The saved settings have been read.
    pub read: bool,
    pub keep_awake: bool,
    pub hotkey_trouble: Option<String>,
    /// Set where GNOME can take the hotkey for us.
    pub gnome: Option<Gnome>,
    pub frame: bloodshed_forge::Frame,
    /// Beats while the engine works.
    pub heart: bloodshed_forge::Heart,
    pub vein: bloodshed_forge::Vein,
    /// What the last frame learned about the system. Read back on the next turn.
    pub seen: std::cell::Cell<Seen>,
    /// Draw the screen tool in this window, for scenes.
    pub stage_here: bool,
    /// A `ctl query` waiting for the answer to this question.
    pub reply: Option<(u64, String)>,
    pub cache: std::path::PathBuf,
    /// How the window comes and goes, and what shows itself on rare days.
    pub door: bloodshed_forge::Door,
    pub omens: bloodshed_forge::Omens,
    pub knock: bloodshed_forge::motion::Knock,
    /// On its way out: not yet hidden, but no longer listening.
    leaving: bool,
    /// The window the launcher was last opened over, if the desktop tells.
    pub under: Option<Record>,
    /// When the action under way was chosen, and over which window.
    pub aim: Option<(Instant, Option<Record>)>,
    /// The row and action the engine was given the text on the clipboard for.
    pub live: Option<(u64, u16)>,
    /// The hash of a copy that is not the user's own, and stays out of the history.
    pub unkept: Option<String>,
    /// Why this desktop does not tell which app is in front, if it does not.
    pub front_hidden: Option<String>,
    /// The last key, on the app clock.
    pub touched: f64,
    /// When the list of files was last brought up to date. None while that goes on, or after it failed.
    pub files_seen: Option<f64>,
    /// The last page change went back.
    pub back_out: bool,
    /// What everything is drawn in at the moment.
    pub dressed: bloodshed_forge::Skin,
    /// What it was drawn in when the last change was heard.
    worn: bloodshed_forge::Skin,
    /// What the window was last sized to.
    sized: (f32, f32),
    /// What the engine could not do when it started, in words.
    pub problems: Vec<String>,
    /// The saved settings have arrived.
    pub ready: bool,
    pub watch: std::sync::Arc<std::sync::Mutex<Option<bloodshed_platform::Watch>>>,
    pub rings_until: Option<f64>,
    /// Colours picked before, newest first.
    pub colors: Vec<String>,
}

/// Something with a key that a hotkey, an alias or `ctl run` can name.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Command {
    pub key: String,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub flags: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    pub software: bool,
    /// The adapter in use turned out to be a program that draws on the processor.
    pub hollow: bool,
    pub reduced: bool,
    pub reader: bool,
}

impl State {
    pub fn new(desk: Desk, host: Host) -> Self {
        Self {
            desk,
            host,
            stack: vec![Page::List(Box::new(ListPage::new(Scope::Root)))],
            actions: None,
            hold: None,
            toast: None,
            settings: Settings::default(),
            commands: vec![],
            unsaved: Default::default(),
            timers: Timers::default(),
            icons: crate::icons::Icons::default(),
            visible: false,
            software: crate::thrift::driverless(),
            card: true,
            staged: true,
            since: None,
            looked: false,
            system_reduced_motion: false,
            screen_reader: false,
            seq: 0,
            stage: None,
            displays: vec![],
            read: false,
            keep_awake: false,
            hotkey_trouble: None,
            gnome: None,
            frame: bloodshed_forge::Frame::new(),
            heart: bloodshed_forge::Heart::new(),
            vein: bloodshed_forge::Vein::new(),
            colors: vec![],
            seen: Default::default(),
            ready: false,
            watch: Default::default(),
            rings_until: None,
            stage_here: false,
            reply: None,
            cache: std::env::temp_dir(),
            problems: vec![],
            door: Default::default(),
            omens: Default::default(),
            knock: Default::default(),
            leaving: false,
            under: None,
            aim: None,
            live: None,
            unkept: None,
            front_hidden: None,
            touched: 0.0,
            files_seen: None,
            back_out: false,
            dressed: bloodshed_forge::Skin::Garnet,
            worn: bloodshed_forge::Skin::Garnet,
            sized: crate::ui::Fit::WHOLE.window(),
        }
    }

    pub fn page(&self) -> &Page {
        self.stack.last().expect("root")
    }
    pub fn page_mut(&mut self) -> &mut Page {
        self.stack.last_mut().expect("root")
    }
    pub fn list(&self) -> Option<&ListPage> {
        if let Page::List(p) = self.page() { Some(p) } else { None }
    }
    pub fn list_mut(&mut self) -> Option<&mut ListPage> {
        if let Page::List(p) = self.page_mut() { Some(p) } else { None }
    }

    /// Full was chosen, but the app started without the driver, and it is only loaded then.
    pub fn full_waits(&self) -> bool {
        use api::QualityChoice::{Auto, Full};
        let will = match self.settings.quality {
            Full => true,
            Auto => self.card,
            _ => false,
        };
        self.software && crate::thrift::driverless() && will
    }
    /// The skin in the settings. A name nobody knows means the first one.
    pub fn kept_skin(&self) -> bloodshed_forge::Skin {
        bloodshed_forge::Skin::named(&self.settings.skin).unwrap_or(bloodshed_forge::Skin::Garnet)
    }
    /// Puts on the skin being looked at, or else the kept one. True when that changed something.
    pub fn dress(&mut self, tx: &mut Tx) -> bool {
        let trying = if let Page::Settings(p) = self.page() { p.trying } else { None };
        let skin = trying.unwrap_or_else(|| self.kept_skin());
        if skin == self.dressed {
            return false;
        }
        self.dressed = skin;
        if self.visible && self.staged {
            // Everything in one go, once the metal is ready. The door says when.
            self.door.change(skin, crate::look::of(self), &self.frame, tx);
        } else {
            bloodshed_forge::wear(skin);
            tx.prewarm_shaders(bloodshed_forge::shaders());
        }
        true
    }
    #[cfg(test)]
    pub fn unstage(&mut self, read: bool, looked: bool) {
        (self.staged, self.since, self.read, self.looked) = (false, None, read, looked);
    }
    /// Has the metal forged before anybody asks for the window, and put away until then.
    pub fn forge_ahead(&mut self) {
        let Some(screen) = self.displays.iter().find(|d| d.primary).or(self.displays.first()) else { return };
        if self.read && !(self.visible && self.staged) {
            let fit = crate::ui::fit(self);
            self.frame.prepare(crate::look::of(self), fit.panel, screen.scale as f32 * fit.scale);
            // With a show waiting for it, it is needed now.
            if !self.visible {
                bloodshed_forge::picture::rest();
                self.desk.trim();
            }
        }
    }
    pub fn quality(&self) -> bloodshed_forge::Quality {
        use api::QualityChoice::{Auto, Low};
        use bloodshed_forge::Quality;
        // Drawn by us, on the processor, there are no shaders to ask for, whatever was chosen.
        let low = match self.settings.quality {
            Low => true,
            Auto => !self.card,
            _ => false,
        };
        if self.software || low { Quality::Low } else { Quality::Full }
    }
    pub fn reduced_motion(&self) -> bool {
        match self.settings.reduced_motion {
            api::MotionChoice::System => self.system_reduced_motion,
            api::MotionChoice::On => true,
            api::MotionChoice::Off => false,
        }
    }

    pub fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// Asks the engine something cold. The answer goes to `slot`, stamped with the returned number.
    pub fn call(&mut self, slot: Slot, name: &'static str, body: Value) -> u64 {
        let seq = self.next_seq();
        self.desk.ask(EngineJob::Call { slot, seq, name, body });
        seq
    }

    /// Runs the current list's question again.
    pub fn requery(&mut self) {
        let seq = self.next_seq();
        let Some(list) = self.list_mut() else { return };
        list.ask(seq);
        // An empty question is answered from memory; blood runs for the ones being typed.
        let typed = !list.query.text.is_empty();
        let (scope, text) = (list.scope, list.query.text.clone());
        self.desk.ask(EngineJob::Query {
            seq,
            scope,
            text,
            limit: if scope == Scope::Emoji { 2000 } else { ROWS as _ },
        });
        // On a processor every frame of these is a frame the next key waits behind.
        if typed && self.quality() == bloodshed_forge::Quality::Full {
            self.heart.work();
            self.vein.run();
        }
    }

    /// Changes settings here at once and on disk behind it.
    pub fn change(&mut self, tx: &mut Tx, edit: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        edit(&mut self.settings);
        // Only what changed: the rest may not have been read yet, or hold something refused.
        let whole = |of: &Settings| serde_json::to_value(of).expect("settings are plain data");
        let (old, mut value) = (whole(&before), whole(&self.settings));
        value.as_object_mut().expect("settings are an object").retain(|key, now| old.get(key) != Some(now));
        self.settings_changed(before, tx);
        self.call(Slot::SettingsSaved, api::name::SETTINGS_SET, value);
        if !self.read {
            // The answer on its way does not know of this change.
            self.call(Slot::Settings, api::name::SETTINGS_GET, serde_json::json!({}));
        }
    }

    /// Puts what differs from `before` into effect.
    pub fn settings_changed(&mut self, before: Settings, tx: &mut Tx) {
        let now = &self.settings;
        if now.hotkey != before.hotkey || now.hotkeys != before.hotkeys {
            self.host.ask(Ask::Hotkeys);
        }
        if now.launch_at_login != before.launch_at_login {
            self.host.ask(Ask::LoginItem(now.launch_at_login));
        }
        if now.file_roots != before.file_roots {
            crate::index::files(self);
        }
        let _ = tx;
    }

    pub fn push(&mut self, page: Page, tx: &mut Tx) {
        // What was pressed on the page below and still waits is not wanted any more.
        if let Some(list) = self.list_mut() {
            list.eager = None;
        }
        tx.focus(page.first_focus(), false);
        self.actions = None;
        self.hold = None;
        self.stack.push(page);
        self.back_out = false;
        self.entered(tx);
    }

    /// Asks for whatever the page on top needs to show.
    pub fn entered(&mut self, tx: &mut Tx) {
        let scope = self.list().map(|l| l.scope);
        match scope {
            Some(Scope::Windows) => crate::index::windows(self),
            Some(Scope::Processes) => {
                crate::index::processes(self);
                tx.wake_after(std::time::Duration::from_secs(2));
            }
            _ => {}
        }
        if scope.is_some() {
            self.requery();
        }
    }

    /// One step back; false when there is nowhere to go.
    pub fn back(&mut self, tx: &mut Tx) -> bool {
        if self.stack.len() < 2 {
            return false;
        }
        crate::views::leaving(self, tx);
        self.stack.pop();
        self.back_out = true;
        self.actions = None;
        self.hold = None;
        tx.focus(self.page().first_focus(), false);
        if let Some(list) = self.list_mut() {
            // It may have been changed on the page that closed.
            list.detail = None;
        }
        self.requery();
        true
    }

    /// Opens a page by the name the engine uses for it. False if there is none.
    pub fn open_view(&mut self, view: &str, arg: &str, tx: &mut Tx) -> bool {
        // One page per kind: opening settings from settings changes nothing.
        if arg.is_empty() && self.page().is(view) {
            return true;
        }
        let list = |scope| {
            let mut p = ListPage::new(scope);
            if !arg.is_empty() {
                p.query = field(arg);
            }
            Page::List(Box::new(p))
        };
        let page = match view {
            "files" => list(Scope::Files),
            "clipboard" => list(Scope::Clipboard),
            "emoji" => list(Scope::Emoji),
            "snippets" => list(Scope::Snippets),
            "quicklinks" => list(Scope::Quicklinks),
            "windows" => list(Scope::Windows),
            "processes" => list(Scope::Processes),
            "commands" => list(Scope::Commands),
            "scripts" => {
                let page = crate::views::settings::open(self, "scripts");
                self.push(page, tx);
                return true;
            }
            "snippet" => Page::Form(Box::new(FormPage::snippet(self, arg))),
            "quicklink" => Page::Form(Box::new(FormPage::quicklink(self, arg))),
            "zones" => Page::Zones(Box::new(ZonesPage::new(self))),
            "text" => Page::Text(Box::new(TextPage::new(self, arg))),
            "qr" => Page::Qr(Box::new(QrPage::new(self, arg))),
            "color" => Page::Color(Box::new(ColorPage::new(self, arg))),
            "rename" => Page::Rename(Box::default()),
            "resize" => Page::Resize(Box::default()),
            "hosts" => Page::Hosts(Box::new(HostsPage::new(self))),
            "notes" => {
                // One further down would come back with older text, and save it.
                self.stack.retain(|p| !matches!(p, Page::Notes(_)));
                Page::Notes(Box::new(NotesPage::new(self)))
            }
            "timers" => Page::Timers(Box::new(field(""))),
            "settings" => crate::views::settings::open(self, arg),
            "welcome" => Page::Welcome(Box::default()),
            "about" => Page::About,
            "pick-color" | "ruler" | "capture" | "find-pointer" => {
                crate::stage::begin(self, view, tx);
                return true;
            }
            _ => return false,
        };
        self.push(page, tx);
        true
    }

    /// Back to an empty root search, wherever the user was.
    pub fn start_over(&mut self) {
        self.stack.truncate(1);
        self.stack[0] = Page::List(Box::new(ListPage::new(Scope::Root)));
        (self.actions, self.hold) = (None, None);
    }

    /// The root search with `text` typed in. The page the user was on stays, one step back.
    pub fn search(&mut self, text: &str, tx: &mut Tx) {
        if self.list().is_none_or(|l| l.scope != Scope::Root) {
            self.push(Page::List(Box::new(ListPage::new(Scope::Root))), tx);
        }
        if let Some(list) = self.list_mut() {
            list.query = field(text);
            list.query.focused = true;
        }
        self.requery();
    }

    /// Clears everything a closed launcher has no business remembering.
    pub fn forget(&mut self) {
        self.actions = None;
        self.hold = None;
        crate::views::notes::save(self);
        let failed = self.unsaved.trouble.is_some() && self.stack.iter().any(|p| matches!(p, Page::Notes(_)));
        if !failed && !self.stack.iter().any(Page::unfinished) {
            self.start_over();
            self.requery();
        }
    }

    pub fn show(&mut self, token: Option<String>, tx: &mut Tx) {
        if !self.visible {
            if std::mem::take(&mut self.leaving) {
                self.forget();
            }
            self.visible = true;
            self.host.ask(Ask::Show(token));
            self.door.open(crate::look::of(self), tx);
            self.omens.opened(&crate::clock::tonight(), &self.heart);
            self.touch(tx);
        } else {
            self.host.ask(Ask::Focus);
        }
        tx.focus(self.page().first_focus(), false);
        if let Some(toast) = self.toast.as_mut().filter(|t| t.until == f64::INFINITY) {
            toast.until = tx.clock() + toast.long;
            tx.wake_at(toast.until);
        }
        self.under = None;
        crate::index::windows(self);
        // Nobody tells us what changes on disk. Asking again costs little, but not on every show.
        if self.files_seen.is_some_and(|then| tx.clock() - then >= FILES_AGE) {
            crate::index::files(self);
        }
    }
    /// Out of the way at once: something else on the screen is next.
    pub fn hide(&mut self) {
        if self.visible || self.leaving {
            crate::look::sound(self, crate::look::Sound::Close);
            self.gone();
        }
        self.forget();
    }
    /// The user is done with it. It leaves the way it came.
    pub fn close(&mut self, tx: &mut Tx) {
        if self.visible {
            (self.visible, self.leaving) = (false, true);
            self.door.close(crate::look::of(self), tx);
            crate::look::sound(self, crate::look::Sound::Close);
        }
    }
    fn gone(&mut self) {
        (self.visible, self.leaving) = (false, false);
        self.under = None;
        self.host.ask(Ask::Hide);
        // Pictures and switches are cheap to make again and not worth keeping out of sight.
        self.icons.forget();
        crate::look::rest();
        bloodshed_forge::picture::rest();
    }
    /// A key was pressed: blood left alone too long is dry, and a touch wets it.
    pub fn touch(&mut self, tx: &mut Tx) {
        self.touched = tx.clock();
        tx.wake_at_key(DRY, self.touched + bloodshed_forge::Omens::DRIES_AFTER);
        self.dry(false);
    }
    fn dry(&self, dry: bool) {
        if let Some(list) = self.list() {
            self.omens.untouched(dry, &list.pool);
        }
    }

    pub fn tell(&mut self, title: impl Into<String>, body: impl Into<String>, tx: &mut Tx) {
        self.toast(title.into(), body.into(), false, tx);
    }
    pub fn complain(&mut self, title: impl Into<String>, body: impl Into<String>, tx: &mut Tx) {
        self.toast(title.into(), body.into(), true, tx);
    }
    fn toast(&mut self, title: String, body: String, bad: bool, tx: &mut Tx) {
        if bad {
            crate::look::sound(self, crate::look::Sound::Refuse);
            self.knock.strike(self.reduced_motion());
        }
        let words = title.len() + body.len();
        let long = 2.4 + (words as f64 * 0.045).min(5.0);
        // A failure waits until the window is shown again, and is told outside of it meanwhile.
        let unseen = bad && !self.visible;
        let until = if unseen { f64::INFINITY } else { tx.clock() + long };
        tx.announce(
            format!("{title}. {body}"),
            if bad { rune::LiveRegion::Assertive } else { rune::LiveRegion::Polite },
        );
        if unseen {
            crate::host::notify("bloodshed.failure", &title, &body, false);
        } else {
            tx.wake_at(until);
        }
        self.toast = Some(Toast { title, body, bad, long, until });
    }
    /// What was chosen in a window of the system's. None when nothing was; that the window did not
    /// open at all is said. That window had the keyboard, which not every desktop hands back.
    pub fn picked<T>(&mut self, answer: Result<Option<T>, rune::FileDialogError>, tx: &mut Tx) -> Option<T> {
        if self.visible {
            self.host.ask(Ask::Focus);
        }
        answer.unwrap_or_else(|e| {
            self.complain("The file window did not open", e.to_string(), tx);
            None
        })
    }
}

/// A one-line field holding `text`, caret at the end.
pub fn field(text: &str) -> rune::TextEdit {
    rune::TextEdit::new(text)
}
/// Fills a field anew. If the keyboard was in it, it stays there.
pub fn refill(edit: &mut rune::TextEdit, text: &str) {
    let focused = edit.focused;
    *edit = field(text);
    edit.focused = focused;
}

/// Runs at the start of every frame and on every wake.
pub fn poll(s: &mut State, _seconds: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Some(news) = s.desk.news() {
        hear(s, news, tx);
        changed = true;
    }
    let seen = s.seen.get();
    if (s.software, s.system_reduced_motion, s.screen_reader) != (seen.software, seen.reduced, seen.reader) {
        (s.software, s.system_reduced_motion, s.screen_reader) = (seen.software, seen.reduced, seen.reader);
        changed = true;
    }
    if s.card && seen.hollow {
        s.card = false;
        changed = true;
    }
    let now = tx.clock();
    if s.toast.as_ref().is_some_and(|t| t.until <= now) {
        s.toast = None;
        changed = true;
    }
    if let Some(Hold { stage: HoldStage::Filling { until }, .. }) = &s.hold
        && *until <= now
    {
        let Hold { row, action, token, .. } = s.hold.take().unwrap();
        s.desk.ask(EngineJob::Act { row, action, arg: token });
        changed = true;
    }
    match s.door.tick(now, &s.frame, &s.heart, s.list().map(|l| &l.pool), tx) {
        Knell::Changed => {
            if bloodshed_forge::worn() == s.dressed && s.worn != s.dressed {
                s.worn = s.dressed;
                crate::look::sound(s, crate::look::Sound::Beat);
            }
            changed = true;
        }
        Knell::Landed => crate::look::sound(s, crate::look::Sound::Open),
        Knell::Gone if s.leaving => {
            s.gone();
            s.forget();
        }
        _ => {}
    }
    if s.visible && now - s.touched >= bloodshed_forge::Omens::DRIES_AFTER {
        s.dry(true);
    }
    let window = crate::ui::fit(s).window();
    if s.sized != window {
        s.sized = window;
        tx.set_window_size_limits(Some(window), Some(window));
        tx.resize_window(window);
        changed = true;
    }
    changed |= s.dress(tx);
    changed |= s.heart.tick(now, tx);
    changed |= crate::views::tick(s, now, tx);
    stage(s, now, tx);
    crate::host::settle(s);
    changed
}

/// The first show waits for what it is to look like, though never for long. Garnet comes with a
/// frame that is there at once; another skin may still have to be forged.
fn stage(s: &mut State, now: f64, tx: &mut Tx) {
    const PATIENCE: f64 = 1.5;
    if s.staged {
        return;
    }
    for (there, step) in [(s.read, "our.settings"), (s.looked, "our.screen"), (s.frame.ready(), "our.forged")] {
        if there {
            crate::trace::mark(step);
        }
    }
    let late = now - *s.since.get_or_insert(now) >= PATIENCE;
    let metal = s.dressed == bloodshed_forge::Skin::Garnet || s.displays.is_empty() || s.frame.ready();
    s.staged = late || (s.read && s.looked && metal);
    if s.staged {
        crate::trace::mark(if late { "our.staged.late" } else { "our.staged" });
    } else {
        tx.wake_at(now + 0.01);
    }
}

fn hear(s: &mut State, news: News, tx: &mut Tx) {
    match news {
        News::Rows { seq, rows } => crate::views::list::land(s, seq, rows, tx),
        News::Effects { row, action, agreed, effects } => match effects {
            Ok(effects) if crate::clip::asked_for(&effects) => crate::clip::live(row, action, tx),
            Ok(effects) => {
                crate::clip::answered(s, (row, action), &effects);
                crate::effects::perform(s, effects, Some((row, action)), agreed, tx);
            }
            Err(why) => s.complain("That did not work", why, tx),
        },
        News::Reply { slot, seq, value } => crate::views::answer(s, slot, seq, value, tx),
        News::Records { kind, records } => {
            if kind == IngestKind::Apps {
                crate::trace::mark("our.apps");
            }
            if kind == IngestKind::Windows
                && let Some(front) = records.iter().find(|w| w.flags & flag::ACTIVE != 0)
            {
                s.under = Some(front.clone());
            }
            s.desk.ask(EngineJob::Ingest { kind, mode: IngestMode::Replace, records })
        }
        News::Batch { kind, mode, records } => s.desk.ask(EngineJob::Ingest { kind, mode, records }),
        News::Ingested(kind) => {
            if kind == IngestKind::Files {
                s.files_seen = Some(tx.clock());
            }
            let shows = s.list().is_some_and(|l| match kind {
                IngestKind::Apps | IngestKind::Scripts => l.scope == Scope::Root || l.scope == Scope::Commands,
                IngestKind::Files => matches!(l.scope, Scope::Root | Scope::Files),
                IngestKind::Windows => matches!(l.scope, Scope::Root | Scope::Windows),
                IngestKind::Processes => l.scope == Scope::Processes,
                IngestKind::Clip => matches!(l.scope, Scope::Root | Scope::Clipboard),
            });
            if shows {
                s.requery();
            }
        }
        News::Failed { what, why } => s.complain(format!("Could not {what}"), why, tx),
        News::Told { title, body } => s.tell(title, body, tx),
        News::Displays(displays) => {
            s.displays = displays;
            s.looked = true;
            s.forge_ahead();
        }
        News::Shot(shot) => crate::stage::shot(s, *shot, tx),
        News::Files(outcome) => crate::views::files(s, outcome, tx),
        News::Pointer { x, y } => crate::stage::rings(s, x, y, tx),
        News::ScreenRefused(why) => crate::stage::refused(s, why, tx),
        News::Import(text) => {
            s.call(Slot::Imported, api::name::SETTINGS_IMPORT, json!({ "json": text }));
        }
        News::Picture { png, paste } => crate::clip::picture(s, png, paste, tx),
        News::Act { row, action, arg } => s.desk.ask(EngineJob::Act { row, action, arg }),
        News::FrontHidden(why) => s.front_hidden = why,
        News::Colors(colors) => s.colors = colors,
        News::CopyText(text) => {
            tx.copy(text);
            s.tell("Copied", "", tx);
        }
        News::ScriptSaid { title, body } => {
            let page = crate::views::text::TextPage::reading(title, &body);
            s.push(Page::Text(Box::new(page)), tx);
            s.show(None, tx);
        }
        News::AppsChanged => crate::index::apps(s),
    }
}
