//! The two threads behind the window: one owns the engine, one does OS and disk work. The window
//! hands over a [`Job`] and later finds the answer in [`Desk::news`]. It never waits.

use crate::clock::unix_ms;
use bloodshed_engine::{Effect, Engine, EngineError, Indexer, IngestKind, IngestMode, Record, Results, Scope};
use bloodshed_platform::{Display, Platform};
use rune::Waker;
use serde_json::Value;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

pub type Reply<T> = Result<T, String>;

/// Where an answer belongs. A page that has gone by the time it lands ignores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    Settings,
    SettingsSaved,
    Exported,
    Imported,
    Commands,
    Detail,
    Form,
    FormSaved,
    Notes,
    NoteSaved,
    PasteClip,
    CopyClip,
    TextTools,
    TextOutput,
    Qr,
    Formats,
    RenamePlan,
    HostsRead,
    HostsText,
    Problems,
    Quiet,
}

pub enum EngineJob {
    Query { seq: u64, scope: Scope, text: String, limit: u32 },
    Act { row: u64, action: u16, arg: String },
    Call { slot: Slot, seq: u64, name: &'static str, body: Value },
    Ingest { kind: IngestKind, mode: IngestMode, records: Vec<Record> },
}

/// Work for the other thread. `title` names it to the user if it fails.
pub type Deed = Box<dyn FnOnce(&dyn Platform) -> Option<News> + Send>;

pub enum News {
    Rows {
        seq: u64,
        rows: Reply<Results>,
    },
    /// `agreed` when this ran with an answer to a question.
    Effects {
        row: u64,
        action: u16,
        agreed: bool,
        effects: Reply<Vec<Effect>>,
    },
    Reply {
        slot: Slot,
        seq: u64,
        value: Reply<Value>,
    },
    /// Fresh records on their way to the engine; queries that show them run again.
    Ingested(IngestKind),
    Records {
        kind: IngestKind,
        records: Vec<Record>,
    },
    /// Part of a long list. Goes straight on to the engine.
    Batch {
        kind: IngestKind,
        mode: IngestMode,
        records: Vec<Record>,
    },
    Failed {
        what: String,
        why: String,
    },
    Told {
        title: String,
        body: String,
    },
    Displays(Vec<Display>),
    Shot(Box<crate::stage::Shot>),
    Files(crate::files::Outcome),
    Pointer {
        x: i64,
        y: i64,
    },
    /// A stored picture, to copy and perhaps paste.
    Picture {
        png: Vec<u8>,
        paste: bool,
    },
    /// Everything an action needed to know is known now.
    Act {
        row: u64,
        action: u16,
        arg: String,
    },
    /// The screen could not be read, and why.
    ScreenRefused(String),
    /// A settings file somebody chose.
    Import(String),
    /// Why the app in front is not known, or None if it is.
    FrontHidden(Option<String>),
    /// The colours picked before.
    Colors(Vec<String>),
    CopyText(String),
    ScriptSaid {
        title: String,
        body: String,
    },
    /// The apps on this machine changed; list them again.
    AppsChanged,
}

#[derive(Default)]
struct Line {
    jobs: Mutex<(VecDeque<EngineJob>, bool)>,
    bell: Condvar,
}

impl Line {
    /// A query replaces one that has not started: only the newest text matters.
    fn push(&self, job: EngineJob) {
        let mut held = self.jobs.lock().unwrap();
        if let EngineJob::Query { .. } = job {
            held.0.retain(|j| !matches!(j, EngineJob::Query { .. }));
        }
        held.0.push_back(job);
        drop(held);
        self.bell.notify_one();
    }

    /// What the user is waiting to see goes before housekeeping.
    fn pick(jobs: &mut VecDeque<EngineJob>) -> Option<EngineJob> {
        let at = jobs.iter().position(|j| !matches!(j, EngineJob::Ingest { .. })).unwrap_or(0);
        jobs.remove(at)
    }

    fn next(&self) -> Option<EngineJob> {
        let mut held = self.jobs.lock().unwrap();
        loop {
            if let Some(job) = Self::pick(&mut held.0) {
                return Some(job);
            }
            if held.1 {
                return None;
            }
            held = self.bell.wait(held).unwrap();
        }
    }

    fn close(&self) {
        self.jobs.lock().unwrap().1 = true;
        self.bell.notify_one();
    }
}

type Bell = Arc<Mutex<Option<Waker>>>;

fn ring(bell: &Bell) {
    let wake = bell.lock().unwrap().clone();
    if let Some(wake) = wake {
        wake();
    }
}

enum Hands {
    Threads {
        line: Arc<Line>,
        deeds: Sender<Deed>,
        platform: Arc<dyn Platform>,
    },
    /// Everything at once on the caller's thread, for tests and scenes.
    Inline {
        engine: Box<Mutex<Box<dyn Engine>>>,
        platform: Arc<dyn Platform>,
    },
    /// A test is the engine, and answers when it likes.
    #[cfg(test)]
    Slow(Arc<Line>),
}

/// The test's end of [`Desk::slow`].
#[cfg(test)]
pub struct Slow(Arc<Line>, Sender<News>);
#[cfg(test)]
impl Slow {
    /// The next thing the engine's thread would take up.
    pub fn next(&self) -> Option<EngineJob> {
        Line::pick(&mut self.0.jobs.lock().unwrap().0)
    }
    pub fn say(&self, news: News) {
        self.1.send(news).unwrap();
    }
}

pub struct Desk {
    hands: Hands,
    news_in: Sender<News>,
    news: Receiver<News>,
    bell: Bell,
    indexer: Arc<OnceLock<Indexer>>,
}

/// The engine, and what looks for files on its behalf.
pub type Opened = (Box<dyn Engine>, Option<Indexer>);

impl Desk {
    /// Starts both threads. `open` runs on the engine's thread, so a slow disk delays nothing.
    pub fn threads(open: impl FnOnce() -> Opened + Send + 'static, platform: Arc<dyn Platform>) -> Self {
        let (news_in, news) = channel();
        let (deeds, todo) = channel::<Deed>();
        let bell: Bell = Bell::default();
        let line = Arc::new(Line::default());
        let (l, tell, wake) = (line.clone(), news_in.clone(), bell.clone());
        let indexer = Arc::new(OnceLock::new());
        let slot = indexer.clone();
        spawn("engine", move || {
            let (mut engine, found) = open();
            if let Some(found) = found {
                slot.set(found).ok();
            }
            while let Some(job) = l.next() {
                if tell.send(answer(engine.as_mut(), job)).is_err() {
                    return;
                }
                ring(&wake);
            }
        });
        let (tell, wake, os) = (news_in.clone(), bell.clone(), platform.clone());
        spawn("system", move || {
            for deed in todo {
                let Some(news) = deed(os.as_ref()) else { continue };
                if tell.send(news).is_err() {
                    return;
                }
                ring(&wake);
            }
        });
        Self { hands: Hands::Threads { line, deeds, platform }, news_in, news, bell, indexer }
    }

    pub fn inline(engine: Box<dyn Engine>, platform: Arc<dyn Platform>) -> Self {
        let (news_in, news) = channel();
        Self {
            hands: Hands::Inline { engine: Box::new(Mutex::new(engine)), platform },
            news_in,
            news,
            bell: Bell::default(),
            indexer: Arc::default(),
        }
    }

    #[cfg(test)]
    pub fn slow() -> (Self, Slow) {
        let ((news_in, news), line) = (channel(), Arc::<Line>::default());
        let slow = Slow(line.clone(), news_in.clone());
        let hands = Hands::Slow(line);
        (Self { hands, news_in, news, bell: Bell::default(), indexer: Arc::default() }, slow)
    }

    pub fn wake_with(&self, waker: Waker) {
        *self.bell.lock().unwrap() = Some(waker);
    }

    pub fn ask(&self, job: EngineJob) {
        match &self.hands {
            Hands::Threads { line, .. } => line.push(job),
            #[cfg(test)]
            Hands::Slow(line) => line.push(job),
            Hands::Inline { engine, .. } => {
                self.news_in.send(answer(engine.lock().unwrap().as_mut(), job)).ok();
            }
        }
    }

    /// `what` finishes the sentence "Could not ...".
    pub fn os<T>(&self, what: &str, run: impl FnOnce(&dyn Platform) -> bloodshed_platform::Result<T> + Send + 'static) {
        let what = what.to_owned();
        self.deed(move |p| run(p).err().map(|e| News::Failed { what, why: e.to_string() }));
    }

    pub fn deed(&self, run: impl FnOnce(&dyn Platform) -> Option<News> + Send + 'static) {
        match &self.hands {
            Hands::Threads { deeds, .. } => {
                deeds.send(Box::new(run)).ok();
            }
            Hands::Inline { platform, .. } => {
                if let Some(news) = run(platform.as_ref()) {
                    self.news_in.send(news).ok();
                }
            }
            #[cfg(test)]
            Hands::Slow(_) => {}
        }
    }

    /// Work that may take minutes gets its own thread, so it holds nothing else up.
    pub fn long(&self, run: impl FnOnce(&dyn Platform, &dyn Fn(News)) + Send + 'static) {
        let tell = self.reporter();
        match &self.hands {
            Hands::Threads { platform, .. } => {
                let os = platform.clone();
                spawn("long", move || run(os.as_ref(), &tell));
            }
            Hands::Inline { platform, .. } => run(platform.as_ref(), &tell),
            #[cfg(test)]
            Hands::Slow(_) => {}
        }
    }

    /// Hands freed memory back once the hidden window has let go of its own.
    pub fn trim(&self) {
        if let Hands::Threads { .. } = self.hands {
            spawn("trim", || {
                std::thread::sleep(std::time::Duration::from_secs(3));
                crate::thrift::trim();
            });
        }
    }

    /// Brings the engine's list of files up to date, on a thread of its own. None chosen means the
    /// usual folders.
    pub fn index_files(&self, chosen: Vec<PathBuf>) {
        let (Hands::Threads { .. }, slot) = (&self.hands, self.indexer.clone()) else { return };
        self.long(move |os, tell| {
            let roots = if chosen.is_empty() { os.file_roots() } else { chosen };
            // The engine opens on its own thread, and may still be at it.
            tell(match slot.wait().refresh(&roots, unix_ms()) {
                Ok(_) => News::Ingested(IngestKind::Files),
                Err(e) => News::Failed { what: "look through your files".into(), why: e.message },
            });
        });
    }

    /// Lets another thread, such as a folder watch, report in.
    pub fn reporter(&self) -> impl Fn(News) + Send + 'static {
        let (tell, bell) = (self.news_in.clone(), self.bell.clone());
        move |news| {
            if tell.send(news).is_ok() {
                ring(&bell);
            }
        }
    }

    pub fn news(&self) -> Option<News> {
        self.news.try_recv().ok()
    }
    /// Holds everything up for the next news. Only for the very end.
    pub fn wait(&self, until: std::time::Instant) -> Option<News> {
        self.news.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).ok()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        if let Hands::Threads { line, .. } = &self.hands {
            line.close();
        }
    }
}

fn spawn(name: &str, run: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().name(name.into()).spawn(run).expect("a thread");
}

fn answer(engine: &mut dyn Engine, job: EngineJob) -> News {
    let now = crate::clock::unix_ms();
    match job {
        EngineJob::Query { seq, scope, text, limit } => {
            News::Rows { seq, rows: engine.query(scope, &text, limit, now).map_err(|e| e.message) }
        }
        EngineJob::Act { row, action, arg } => News::Effects {
            row,
            action,
            agreed: !arg.is_empty(),
            effects: engine.act(row, action, &arg, now).map_err(|e| e.message),
        },
        EngineJob::Call { slot, seq, name, body } => {
            let value =
                engine.call(name, &body.to_string(), now).map_err(|e| e.message).and_then(|r| crate::api::unwrap(&r));
            News::Reply { slot, seq, value }
        }
        EngineJob::Ingest { kind, mode, records } => match engine.ingest(kind, mode, &records) {
            Ok(()) => News::Ingested(kind),
            Err(e) => News::Failed { what: "read this machine's list of things to open".into(), why: e.message },
        },
    }
}

/// Where the engine keeps its files.
pub fn data_dir(platform: &dyn Platform) -> PathBuf {
    platform.paths().data
}

/// Stands in for an engine that did not open, and says why to every question.
pub struct Shut(pub EngineError);
impl Engine for Shut {
    fn ingest(&mut self, _: IngestKind, _: IngestMode, _: &[Record]) -> bloodshed_engine::Result<()> {
        Err(self.0.clone())
    }
    fn query(&mut self, _: Scope, _: &str, _: u32, _: u64) -> bloodshed_engine::Result<Results> {
        Err(self.0.clone())
    }
    fn act(&mut self, _: u64, _: u16, _: &str, _: u64) -> bloodshed_engine::Result<Vec<Effect>> {
        Err(self.0.clone())
    }
    fn call(&mut self, _: &str, _: &str, _: u64) -> bloodshed_engine::Result<String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_fast_asks_once_and_queries_overtake_indexing() {
        let line = Line::default();
        line.push(EngineJob::Ingest { kind: IngestKind::Files, mode: IngestMode::Replace, records: vec![] });
        for (seq, text) in ["f", "fi", "fir"].into_iter().enumerate() {
            line.push(EngineJob::Query { seq: seq as u64, scope: Scope::Root, text: text.into(), limit: 50 });
        }
        assert!(matches!(line.next(), Some(EngineJob::Query { seq: 2, .. })));
        assert!(matches!(line.next(), Some(EngineJob::Ingest { .. })));
        line.close();
        assert!(line.next().is_none());
    }
}
