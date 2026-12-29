//! The real engine: Blood code behind the C interface in `docs/ABI.md`.

use crate::{
    Action, Effect, Engine, EngineError, IngestKind, IngestMode, Record, Rect, Result, Results, Row, RowKind, Scope,
};
use std::ffi::{CStr, c_char};
use std::path::{Path, PathBuf};
use std::sync::Arc;

// Windows gets a DLL, and `raw-dylib` lets rustc write the imports itself: there is no import
// library to make, find or keep in step. Elsewhere build.rs links the static library.
#[cfg_attr(windows, link(name = "bloodshed_engine", kind = "raw-dylib"))]
unsafe extern "C" {
    fn bs_abi_version() -> u32;
    fn bs_open(dir: *const u8, dir_len: usize, flags: u32) -> u64;
    fn bs_close(h: u64);
    fn bs_ingest(h: u64, kind: u32, mode: u32, bytes: *const u8, len: usize) -> i64;
    fn bs_query(
        h: u64,
        scope: u32,
        now_ms: u64,
        limit: u32,
        q: *const u8,
        q_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> i64;
    fn bs_act(
        h: u64,
        id: u64,
        action: u32,
        now_ms: u64,
        arg: *const u8,
        arg_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> i64;
    fn bs_call(
        h: u64,
        now_ms: u64,
        name: *const u8,
        name_len: usize,
        json: *const u8,
        json_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> i64;
    fn bs_rt_thread_enter() -> i32;
    fn bs_rt_thread_leave();
    fn bs_rt_last_trap_code() -> i32;
    fn bs_rt_last_trap_msg() -> *const c_char;
}

/// The contract version compiled into the linked engine.
pub fn abi_version() -> u32 {
    // SAFETY: takes nothing, returns a plain integer.
    unsafe { bs_abi_version() }
}

/// Room for a full page of rows, so growing is rare.
const ROOM: usize = 64 << 10;
/// A reply larger than this is a mistake, not an answer.
const MOST: usize = 256 << 20;

/// Tells the Blood runtime about this thread, and when the thread ends.
struct Guest;
impl Guest {
    fn enter() -> Self {
        // SAFETY: may be called on any thread; `Drop` makes the matching call on the same one.
        unsafe { bs_rt_thread_enter() };
        Self
    }
}
impl Drop for Guest {
    // SAFETY: this thread entered in `enter`, and thread locals drop on their own thread.
    fn drop(&mut self) {
        unsafe { bs_rt_thread_leave() }
    }
}
thread_local! { static GUEST: Guest = Guest::enter(); }

/// Makes one call and turns a trap inside it into an error. A trap ends only that call.
fn guarded<T>(call: impl FnOnce() -> T) -> Result<T> {
    // Without this the runtime would not free what this thread allocates. It fails only while the
    // thread is ending, when nothing is left to free it for.
    GUEST.try_with(|_| {}).ok();
    let value = call();
    // SAFETY: reads this thread's own record of the call just made.
    let code = unsafe { bs_rt_last_trap_code() };
    if code == 0 {
        return Ok(value);
    }
    // SAFETY: null or a C string that lives until this thread's next call.
    let message = unsafe { bs_rt_last_trap_msg().as_ref().map(|m| CStr::from_ptr(m).to_string_lossy().into_owned()) };
    Err(EngineError { code, message: message.unwrap_or_else(|| "The engine stopped half way.".into()) })
}

fn refused(code: i64) -> EngineError {
    let message = match code {
        -1 => "The engine is closed.",
        -2 => "The engine could not read what it was sent.",
        -3 => "The engine does not know that kind of request.",
        _ => "The engine refused.",
    };
    EngineError { code: code as i32, message: message.into() }
}

struct Handle(u64);
impl Drop for Handle {
    // SAFETY: closing takes any number, and a closed or unknown one does nothing.
    fn drop(&mut self) {
        guarded(|| unsafe { bs_close(self.0) }).ok();
    }
}

pub struct Blood {
    handle: Arc<Handle>,
    out: Vec<u8>,
}

impl Blood {
    /// Opens the engine on `data_dir`, making the folder if need be. Damaged files there are set
    /// aside or rebuilt; only a path that is not text fails.
    pub fn open(data_dir: &Path) -> Result<Self> {
        Self::open_with(data_dir, 0)
    }

    fn open_with(data_dir: &Path, flags: u32) -> Result<Self> {
        let refuse = |why: &str| EngineError { code: -2, message: format!("{why}: {}", data_dir.display()) };
        let dir = data_dir.to_str().ok_or_else(|| refuse("The data folder's name is not text"))?;
        #[cfg(unix)]
        close_to_others(data_dir);
        // SAFETY: `dir` outlives the call.
        match guarded(|| unsafe { bs_open(dir.as_ptr(), dir.len(), flags) })? {
            0 => Err(refuse("The engine could not open")),
            h => Ok(Self { handle: Arc::new(Handle(h)), out: vec![0; ROOM] }),
        }
    }

    /// Looks for files on a thread of its own, while this one keeps answering.
    pub fn indexer(&self) -> Indexer {
        Indexer { handle: self.handle.clone() }
    }

    /// Runs a call that fills a buffer, growing it as often as it takes.
    fn fill(&mut self, call: impl Fn(u64, *mut u8, usize) -> i64) -> Result<&[u8]> {
        fill(self.handle.0, &mut self.out, call)
    }
}

/// Takes from everybody else the right to look into a folder an older version made. What fails here
/// failed already when the folder was made, so it is no news.
#[cfg(unix)]
fn close_to_others(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let allow = |path: &Path, mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    _ = allow(dir, 0o700);
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // Not a link's target, which may be anything.
        if entry.file_type().is_ok_and(|t| t.is_file()) {
            _ = allow(&entry.path(), 0o600);
        }
    }
}

fn fill(h: u64, out: &mut Vec<u8>, call: impl Fn(u64, *mut u8, usize) -> i64) -> Result<&[u8]> {
    loop {
        let size = guarded(|| call(h, out.as_mut_ptr(), out.len()))?;
        let need = usize::try_from(size).map_err(|_| refused(size))?;
        if need <= out.len() {
            return Ok(&out[..need]);
        }
        if need > MOST {
            return Err(EngineError { code: -4, message: "The engine's answer is too large.".into() });
        }
        out.resize(need + need / 4, 0);
    }
}

impl Engine for Blood {
    fn ingest(&mut self, kind: IngestKind, mode: IngestMode, records: &[Record]) -> Result<()> {
        let bytes = encode(records);
        // SAFETY: `bytes` outlives the call.
        let code =
            guarded(|| unsafe { bs_ingest(self.handle.0, kind as u32, mode as u32, bytes.as_ptr(), bytes.len()) })?;
        if code < 0 { Err(refused(code)) } else { Ok(()) }
    }

    fn query(&mut self, scope: Scope, text: &str, limit: u32, now_ms: u64) -> Result<Results> {
        // SAFETY: `text` outlives the call, and `fill` passes a buffer of the length it says.
        let bytes = self.fill(|h, out, len| unsafe {
            bs_query(h, scope as u32, now_ms, limit, text.as_ptr(), text.len(), out, len)
        })?;
        results(bytes).ok_or_else(garbled)
    }

    fn act(&mut self, row: u64, action: u16, arg: &str, now_ms: u64) -> Result<Vec<Effect>> {
        // SAFETY: as in `query`.
        let bytes = self
            .fill(|h, out, len| unsafe { bs_act(h, row, action.into(), now_ms, arg.as_ptr(), arg.len(), out, len) })?;
        effects(bytes).ok_or_else(garbled)
    }

    fn call(&mut self, name: &str, json: &str, now_ms: u64) -> Result<String> {
        // SAFETY: as in `query`.
        let bytes = self.fill(|h, out, len| unsafe {
            bs_call(h, now_ms, name.as_ptr(), name.len(), json.as_ptr(), json.len(), out, len)
        })?;
        String::from_utf8(bytes.to_vec()).map_err(|_| garbled())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indexed {
    pub files: u64,
    /// Memory the list takes.
    pub bytes: u64,
    /// Whether it is on disk for the next start. If not, the next start has to look again.
    pub saved: bool,
}

/// Keeps the engine's list of files. Give it to a thread that may block.
pub struct Indexer {
    handle: Arc<Handle>,
}
impl Indexer {
    /// Reads what changed under `roots` since the last time, then swaps the new list in and saves
    /// it for the next start. Queries go on meanwhile, with the list they had.
    pub fn refresh(&self, roots: &[PathBuf], now_ms: u64) -> Result<Indexed> {
        let roots: Vec<_> = roots.iter().filter_map(|r| r.to_str()).collect();
        let json = serde_json::json!({ "roots": roots }).to_string();
        let (name, mut out) = ("files.refresh", vec![0; 256]);
        // SAFETY: as in `query`.
        let reply = fill(self.handle.0, &mut out, |h, out, len| unsafe {
            bs_call(h, now_ms, name.as_ptr(), name.len(), json.as_ptr(), json.len(), out, len)
        })?;
        let reply: serde_json::Value = serde_json::from_slice(reply).map_err(|_| garbled())?;
        let done = &reply["ok"];
        match (done["files"].as_u64(), done["bytes"].as_u64(), done["saved"].as_bool()) {
            (Some(files), Some(bytes), Some(saved)) => Ok(Indexed { files, bytes, saved }),
            _ => Err(EngineError { code: -2, message: reply.to_string() }),
        }
    }
}

// ---- The wire ----

fn garbled() -> EngineError {
    EngineError { code: -5, message: "The engine sent something unreadable.".into() }
}

fn encode(records: &[Record]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + records.len() * 96);
    out.extend((records.len() as u32).to_le_bytes());
    for r in records {
        for s in [&r.key, &r.title, &r.subtitle, &r.keywords, &r.icon] {
            out.extend((s.len() as u32).to_le_bytes());
            out.extend(s.as_bytes());
        }
        out.extend(r.stamp.to_le_bytes());
        out.extend(r.flags.to_le_bytes());
    }
    out
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    fn u8(&mut self) -> Option<u8> {
        self.bytes().map(u8::from_le_bytes)
    }
    fn u16(&mut self) -> Option<u16> {
        self.bytes().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Option<u64> {
        self.bytes().map(u64::from_le_bytes)
    }
    fn i64(&mut self) -> Option<i64> {
        self.bytes().map(i64::from_le_bytes)
    }
    fn text(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        std::str::from_utf8(head).ok().map(str::to_owned)
    }
}

const MAGIC: u32 = u32::from_le_bytes(*b"BSQ1");

fn kind(n: u8) -> Option<RowKind> {
    use RowKind::*;
    [App, File, Command, Answer, Clip, Snippet, Quicklink, Emoji, Window, Process, Script, Fallback]
        .into_iter()
        .find(|k| *k as u8 == n)
}

fn results(bytes: &[u8]) -> Option<Results> {
    let mut r = Reader(bytes);
    if r.u32()? != MAGIC {
        return None;
    }
    let (count, _flags, elapsed_us) = (r.u32()?, r.u32()?, r.u32()?);
    let mut rows = Vec::with_capacity(count.min(1000) as usize);
    for _ in 0..count {
        let (id, kind, section, flags, score) = (r.u64()?, kind(r.u8()?)?, r.u8()?, r.u16()?, r.u32()?.cast_signed());
        let (title, subtitle, icon, accessory) = (r.text()?, r.text()?, r.text()?, r.text()?);
        let matches = (0..r.u16()?).map(|_| Some((r.u16()?, r.u16()?))).collect::<Option<Vec<_>>>()?;
        let actions = (0..r.u8()?)
            .map(|_| Some(Action { id: r.u16()?, label: r.text()?, shortcut: r.text()? }))
            .collect::<Option<Vec<_>>>()?;
        rows.push(Row { id, kind, section, flags, score, title, subtitle, icon, accessory, matches, actions });
    }
    r.0.is_empty().then_some(Results { rows, elapsed_us })
}

fn effects(bytes: &[u8]) -> Option<Vec<Effect>> {
    let mut r = Reader(bytes);
    let count = r.u32()?;
    let mut all = Vec::with_capacity(count.min(64) as usize);
    for _ in 0..count {
        let (kind, a, b) = (r.u16()?, r.text()?, r.text()?);
        let n = [r.i64()?, r.i64()?, r.i64()?, r.i64()?];
        all.push(match kind {
            1 => Effect::OpenPath(a),
            2 => Effect::OpenUrl(a),
            3 => Effect::LaunchApp(a),
            4 => Effect::CopyText(a),
            5 => Effect::PasteText { text: a, back: n[0].try_into().unwrap_or(0) },
            6 => Effect::PasteClip(a),
            7 => Effect::FocusWindow(a),
            8 => Effect::MoveWindow(a, Rect { x: n[0], y: n[1], w: n[2], h: n[3] }),
            9 => Effect::KillProcess { pid: n[0], force: n[1] != 0 },
            10 => Effect::System(a),
            11 => Effect::RunScript { path: a, args: b },
            12 => Effect::PushView { view: a, arg: b },
            13 => Effect::Toast { title: a, body: b },
            14 => Effect::Reveal(a),
            15 => Effect::Hide,
            16 => Effect::Confirm { prompt: a, token: b },
            17 => Effect::CopyClip(a),
            _ => return None,
        });
    }
    r.0.is_empty().then_some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    /// A folder that goes away with the test.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new(what: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("bloodshed-rs-{what}-{}", std::process::id()));
            std::fs::remove_dir_all(&dir).ok();
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    fn app(key: &str, title: &str) -> Record {
        Record { key: key.into(), title: title.into(), ..Record::default() }
    }

    #[test]
    fn a_search_and_a_choice_cross_the_boundary_whole() {
        let dir = Scratch::new("whole");
        let mut e = Blood::open(&dir.0).unwrap();
        e.ingest(
            IngestKind::Apps,
            IngestMode::Replace,
            &[app("a.desktop", "Éditeur de texte"), app("b.desktop", "Terminal")],
        )
        .unwrap();
        let found = e.query(Scope::Root, "edit", 20, NOW).unwrap();
        let top = &found.rows[0];
        assert_eq!((top.kind, top.section, top.title.as_str()), (RowKind::App, 1, "Éditeur de texte"));
        // `É` is two bytes, and the mark covers all of it.
        assert_eq!(top.matches, [(0, 5)]);
        assert_eq!(top.actions[0].label, "Open");
        assert_eq!(e.act(top.id, 1, "", NOW).unwrap(), [Effect::LaunchApp("a.desktop".into())]);
        assert!(e.call("command.list", "{}", NOW).unwrap().starts_with(r#"{"ok":[{"key":"files""#));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_others_could_read_is_closed_to_them() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let (dir, away) = (Scratch::new("closed-to-others"), Scratch::new("away"));
        let set = |p: &Path, mode| std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
        let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
        let (old, elsewhere, tool) = (dir.0.join("picks.log"), away.0.join("mine"), dir.0.join("bin/tool"));
        std::fs::create_dir(dir.0.join("bin")).unwrap();
        for file in [&old, &elsewhere, &tool] {
            std::fs::write(file, "").unwrap();
            set(file, 0o755);
        }
        symlink(&elsewhere, dir.0.join("link")).unwrap();
        set(&dir.0, 0o755);
        let _e = Blood::open(&dir.0).unwrap();
        assert_eq!((mode(&dir.0), mode(&old)), (0o700, 0o600));
        assert_eq!((mode(&elsewhere), mode(&tool)), (0o755, 0o755), "only its own files");
    }

    #[test]
    fn a_trap_is_an_error_and_the_engine_goes_on() {
        let dir = Scratch::new("trap");
        let mut e = Blood::open_with(&dir.0, 1).unwrap();
        e.ingest(IngestKind::Apps, IngestMode::Replace, &[app("a.desktop", "Files"), app("b.desktop", "Firefox")])
            .unwrap();
        let fox = e.query(Scope::Root, "f", 20, NOW).unwrap().rows.iter().find(|r| r.title == "Firefox").unwrap().id;
        e.act(fox, 1, "", NOW).unwrap();
        for _ in 0..20 {
            let trap = e.call("drill.trap", "{}", NOW).unwrap_err();
            assert!(trap.code > 0 && !trap.message.is_empty(), "{trap:?}");
            // The error belongs to that call alone, and what was learned and told is all there.
            assert_eq!(e.query(Scope::Root, "f", 20, NOW).unwrap().rows[0].id, fox);
        }
    }

    #[test]
    fn a_reply_larger_than_the_buffer_arrives_whole() {
        let dir = Scratch::new("large");
        let mut e = Blood::open(&dir.0).unwrap();
        let long = "x".repeat(900);
        let apps: Vec<_> = (0..400).map(|i| app(&format!("{i}"), &format!("{long} {i}"))).collect();
        e.ingest(IngestKind::Processes, IngestMode::Replace, &apps).unwrap();
        assert_eq!(e.query(Scope::Processes, "", 1000, NOW).unwrap().rows.len(), 400);
        assert!(e.out.len() > ROOM);
    }

    #[test]
    fn files_are_indexed_beside_running_queries() {
        let dir = Scratch::new("beside");
        let disk = Scratch::new("beside-disk");
        // A quote in a name would break JSON put together carelessly.
        let root = disk.0.join(if cfg!(windows) { "a b" } else { "a \"b\"" });
        std::fs::create_dir_all(&root).unwrap();
        for i in 0..300 {
            std::fs::write(root.join(format!("holiday {i}.jpg")), "x").unwrap();
        }
        let mut e = Blood::open(&dir.0).unwrap();
        let indexer = e.indexer();
        let work = std::thread::spawn(move || {
            for _ in 0..20 {
                let found = indexer.refresh(std::slice::from_ref(&root), NOW).unwrap();
                assert_eq!((found.files, found.saved), (300, true));
            }
        });
        while !work.is_finished() {
            e.query(Scope::Root, "holiday 29", 20, NOW).unwrap();
        }
        work.join().unwrap();
        assert_eq!(e.query(Scope::Files, "holiday 299", 20, NOW).unwrap().rows[0].title, "holiday 299.jpg");
        drop(e);
        // The next start has them without looking.
        let mut again = Blood::open(&dir.0).unwrap();
        assert_eq!(again.query(Scope::Files, "holiday 299", 20, NOW).unwrap().rows[0].title, "holiday 299.jpg");
    }

    #[test]
    fn a_closed_engine_says_so_through_what_is_left_of_it() {
        let dir = Scratch::new("closed");
        let e = Blood::open(&dir.0).unwrap();
        // SAFETY: closing twice is allowed; the handle's own drop is the second.
        unsafe { bs_close(e.handle.0) };
        assert_eq!(e.indexer().refresh(&[], NOW).unwrap_err().code, -1);
    }

    #[test]
    fn a_garbled_reply_is_refused_at_every_length() {
        let dir = Scratch::new("garbled");
        let mut e = Blood::open(&dir.0).unwrap();
        e.ingest(IngestKind::Apps, IngestMode::Replace, &[app("a", "Files")]).unwrap();
        // SAFETY: as in `query`.
        let whole =
            e.fill(|h, out, len| unsafe { bs_query(h, 0, NOW, 3, "files".as_ptr(), 5, out, len) }).unwrap().to_vec();
        assert!(results(&whole).is_some());
        for cut in 0..whole.len() {
            assert!(results(&whole[..cut]).is_none());
        }
    }

    #[test]
    fn copying_a_clip_is_its_own_effect() {
        let mut reply = vec![];
        reply.extend(1u32.to_le_bytes());
        reply.extend(17u16.to_le_bytes());
        for text in ["clip-7", ""] {
            reply.extend((text.len() as u32).to_le_bytes());
            reply.extend(text.as_bytes());
        }
        reply.extend([0; 32]);
        assert_eq!(effects(&reply).unwrap(), [Effect::CopyClip("clip-7".into())]);
    }
}
