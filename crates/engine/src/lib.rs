//! What the shell knows about the engine: rows in, effects out.
//!
//! [`Engine`] is the only way in. [`Blood`] is the real one; [`Fixture`] implements it with fixed data so views, scenes and
//! tests run without an index.

mod blood;
mod fixture;
pub use blood::{Blood, Indexed, Indexer, abi_version};
pub use fixture::Fixture;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[repr(u32)]
pub enum Scope {
    #[default]
    Root,
    Files,
    Clipboard,
    Emoji,
    Snippets,
    Quicklinks,
    Windows,
    Processes,
    Commands,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum IngestKind {
    Apps = 1,
    Files,
    Windows,
    Processes,
    Clip,
    Scripts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum IngestMode {
    Replace,
    Append,
    Remove,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub keywords: String,
    pub icon: String,
    pub stamp: u64,
    pub flags: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum RowKind {
    App = 1,
    File,
    Command,
    Answer,
    Clip,
    Snippet,
    Quicklink,
    Emoji,
    Window,
    Process,
    Script,
    Fallback,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub id: u16,
    pub label: String,
    pub shortcut: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: u64,
    pub kind: RowKind,
    pub section: u8,
    pub flags: u16,
    pub score: i32,
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub accessory: String,
    /// Byte ranges of the title that matched, on character boundaries.
    pub matches: Vec<(u16, u16)>,
    /// The first action runs on Return.
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Results {
    pub rows: Vec<Row>,
    pub elapsed_us: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

/// Something the engine decided and the platform must do.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    OpenPath(String),
    OpenUrl(String),
    LaunchApp(String),
    CopyText(String),
    PasteText(String),
    PasteClip(String),
    /// Puts a stored clip, picture included, on the clipboard and pastes nothing.
    CopyClip(String),
    FocusWindow(String),
    MoveWindow(String, Rect),
    KillProcess {
        pid: i64,
        force: bool,
    },
    System(String),
    RunScript {
        path: String,
        args: String,
    },
    PushView {
        view: String,
        arg: String,
    },
    Toast {
        title: String,
        body: String,
    },
    Reveal(String),
    Hide,
    Confirm {
        prompt: String,
        token: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct EngineError {
    pub code: i32,
    pub message: String,
}
impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}
impl std::error::Error for EngineError {}
pub type Result<T> = std::result::Result<T, EngineError>;

/// The engine as the shell sees it. Call it from the engine thread, never from the UI thread.
pub trait Engine: Send {
    fn ingest(&mut self, kind: IngestKind, mode: IngestMode, records: &[Record]) -> Result<()>;
    fn query(&mut self, scope: Scope, text: &str, limit: u32, now_ms: u64) -> Result<Results>;
    fn act(&mut self, row: u64, action: u16, arg: &str, now_ms: u64) -> Result<Vec<Effect>>;
    /// Settings, editing and text tools. JSON in, JSON out.
    fn call(&mut self, name: &str, json: &str, now_ms: u64) -> Result<String>;
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_linked_engine_speaks_this_contract() {
        assert_eq!(super::abi_version(), 1);
    }
}
