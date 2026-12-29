//! Tells the engine what this machine has: apps, files, windows and processes.

use crate::desk::News;
use crate::state::State;
use bloodshed_engine::IngestKind;
use std::path::PathBuf;

pub fn everything(s: &mut State) {
    // The window waits for this one.
    s.desk.deed(|os| Some(News::Displays(os.displays().unwrap_or_default())));
    apps(s);
    windows(s);
    crate::scripts::index(s);
    files(s);
}

pub fn apps(s: &mut State) {
    s.desk.deed(|os| {
        Some(match os.apps() {
            Ok(records) => News::Records { kind: IngestKind::Apps, records },
            Err(e) => News::Failed { what: "list your apps".into(), why: e.to_string() },
        })
    });
}

/// A desktop that hides its windows is no reason to interrupt: the Windows page explains it.
pub fn windows(s: &mut State) {
    s.desk.deed(|os| Some(News::Records { kind: IngestKind::Windows, records: os.windows().unwrap_or_default() }));
}

pub fn processes(s: &mut State) {
    s.desk.deed(|os| {
        Some(match os.processes() {
            Ok(records) => News::Records { kind: IngestKind::Processes, records },
            Err(e) => News::Failed { what: "list processes".into(), why: e.to_string() },
        })
    });
}

pub fn files(s: &mut State) {
    s.files_seen = None;
    s.desk.index_files(s.settings.file_roots.iter().map(PathBuf::from).collect());
}
