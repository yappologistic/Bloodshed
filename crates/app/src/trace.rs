//! Where the time of a start goes. With BLOODSHED_TRACE set, the steps up to the first window are
//! printed with the milliseconds since the process began. Rune notes most of them by itself.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(false);

/// Call first in `main`.
pub fn begin() {
    if std::env::var_os("BLOODSHED_TRACE").is_none() {
        return;
    }
    ON.store(true, Ordering::Relaxed);
    rune::marks::record_spans();
    let Some(born) = rune::process_age().and_then(|age| Instant::now().checked_sub(age)) else { return };
    mark("our.main");
    std::thread::spawn(move || {
        // What comes right after the first picture is of interest too.
        let shown = || rune::marks::marks().iter().any(|(name, _)| *name == "frame.first.presented");
        let end = Instant::now() + Duration::from_secs(40);
        while !shown() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_secs(3));
        let mut marks = rune::marks::marks();
        marks.sort_by_key(|(_, at)| *at);
        let mut before = 0;
        for (name, at) in marks {
            let ms = at.saturating_duration_since(born).as_millis();
            eprintln!("trace {ms:>6} ms {:>+6} {name}", ms.saturating_sub(before));
            before = ms;
        }
        for (name, value) in rune::marks::metrics() {
            eprintln!("trace total {name} {value}");
        }
        for (name, value) in rune::marks::notes() {
            eprintln!("trace note {name} {value}");
        }
    });
}

pub fn mark(step: &'static str) {
    if ON.load(Ordering::Relaxed) {
        rune::marks::mark(step);
    }
}
