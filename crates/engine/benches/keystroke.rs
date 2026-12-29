//! What a keystroke costs: from the text to decoded rows, through the C interface, with apps,
//! windows, commands and habits in place as well as the files. Run with
//! `cargo bench -p bloodshed-engine`, or `-- 100000 /usr` for other sizes and a real folder.

use bloodshed_engine::{Blood, Engine, IngestKind, IngestMode, Record, Scope};
use std::path::PathBuf;
use std::time::Instant;

const NOW: u64 = 1_800_000_000_000;
const WORDS: &[&str] = &[
    "report",
    "invoice",
    "holiday",
    "budget",
    "project",
    "meeting",
    "notes",
    "draft",
    "final",
    "photo",
    "scan",
    "letter",
    "contract",
    "readme",
    "config",
    "main",
    "index",
    "test",
    "server",
    "client",
    "music",
    "album",
    "video",
    "backup",
    "archive",
    "summer",
    "winter",
    "garden",
    "kitchen",
    "tax",
    "school",
    "recipe",
    "travel",
    "ticket",
    "poster",
    "logo",
    "font",
    "screenshot",
    "wallpaper",
    "manual",
    "guide",
    "plan",
    "design",
    "sketch",
    "journal",
    "library",
    "module",
    "parser",
    "engine",
];
const ENDS: &[&str] =
    &["pdf", "txt", "jpg", "png", "md", "rs", "js", "py", "docx", "xlsx", "html", "css", "mp3", "mp4", "zip", "json"];
/// Typed one letter at a time: apps, files, two words, initials, a slip, nonsense, and scattered
/// letters that fit half of everything, which is the hardest case.
const TYPED: &[&str] = &[
    "firefox",
    "invoice 2024",
    "terminal",
    "vsc",
    "screenshot",
    "main.rs",
    "rep fin",
    "holidya",
    "settings",
    "scrshot",
    "tesseract",
    "budget",
    "photo 17",
    "zzqx",
    "sum pho",
    "12*7+3",
    "lock",
    "readme",
    "wallpaper",
    "nte",
];

/// The same numbers every run.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n
    }
}

fn files(n: usize) -> Vec<Record> {
    let mut dice = Dice(7);
    let mut all = Vec::with_capacity(n);
    let mut folder = String::new();
    for i in 0..n {
        // Eleven to a folder is what /usr has.
        if i % 11 == 0 {
            folder = format!("/home/me/{}/{} {}", WORDS[dice.roll(WORDS.len())], WORDS[dice.roll(WORDS.len())], i / 11);
            all.push(Record { key: folder.clone(), flags: 1, ..Record::default() });
            continue;
        }
        let (a, b, end) = (WORDS[dice.roll(WORDS.len())], WORDS[dice.roll(WORDS.len())], ENDS[dice.roll(ENDS.len())]);
        let name = match dice.roll(4) {
            0 => format!("{a}_{b}.{end}"),
            1 => format!("{a} {b} {}.{end}", 2000 + dice.roll(27)),
            2 => format!("IMG_{:04}.{end}", dice.roll(10_000)),
            _ => format!("{a}-{}.{end}", dice.roll(1000)),
        };
        all.push(Record { key: format!("{folder}/{name}"), ..Record::default() });
    }
    all
}

fn lists(engine: &mut Blood) {
    let named = |i: usize, name: String| Record {
        key: format!("k{i}"),
        title: name,
        keywords: "utility application".into(),
        stamp: i as u64,
        ..Record::default()
    };
    let mut dice = Dice(3);
    let known = [
        "Firefox",
        "Visual Studio Code",
        "Terminal",
        "Files",
        "Text Editor",
        "System Settings",
        "Calculator",
        "Calendar",
    ];
    let apps: Vec<_> = (0..200)
        .map(|i| {
            named(
                i,
                known.get(i).map_or_else(
                    || format!("{} {}", WORDS[dice.roll(WORDS.len())], WORDS[dice.roll(WORDS.len())]),
                    |n| (*n).into(),
                ),
            )
        })
        .collect();
    engine.ingest(IngestKind::Apps, IngestMode::Replace, &apps).unwrap();
    let windows: Vec<_> =
        (0..30).map(|i| named(i, format!("{} - {}", WORDS[dice.roll(WORDS.len())], known[i % 8]))).collect();
    engine.ingest(IngestKind::Windows, IngestMode::Replace, &windows).unwrap();
}

fn resident_mb() -> usize {
    let pages =
        std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split(' ').nth(1)?.parse::<usize>().ok());
    pages.unwrap_or(0) * 4096 / 1_000_000
}

/// Time this thread has had a core, in microseconds. On a busy machine the clock on the wall also
/// counts waiting for one, which says nothing about the engine.
#[cfg(target_os = "linux")]
fn on_core_us() -> f64 {
    #[repr(C)]
    struct Time {
        sec: i64,
        nsec: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: i32, out: *mut Time) -> i32;
    }
    let mut t = Time { sec: 0, nsec: 0 };
    // SAFETY: `t` has the layout of a 64-bit `timespec`; 3 is this thread's CPU clock.
    unsafe { clock_gettime(3, &raw mut t) };
    t.sec as f64 * 1e6 + t.nsec as f64 / 1e3
}
#[cfg(not(target_os = "linux"))]
fn on_core_us() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1e6
}

fn measure(engine: &mut Blood, what: &str) {
    let (mut took, mut worked) = (vec![], vec![]);
    let mut best = std::collections::BTreeMap::<&str, f64>::new();
    for round in 0..25 {
        for text in TYPED {
            for end in (1..=text.len()).chain((1..text.len()).rev()) {
                let (since, core) = (Instant::now(), on_core_us());
                let found = engine.query(Scope::Root, &text[..end], 30, NOW).unwrap();
                let (us, core) = (since.elapsed().as_secs_f64() * 1e6, on_core_us() - core);
                std::hint::black_box(found);
                if round == 0 {
                    continue;
                }
                took.push(us);
                worked.push(core);
                let least = best.entry(&text[..end]).or_insert(f64::MAX);
                *least = least.min(core);
            }
        }
    }
    for (clock, times) in [("wall", &mut took), ("core", &mut worked)] {
        times.sort_by(f64::total_cmp);
        let at = |p: f64| times[((times.len() - 1) as f64 * p) as usize] / 1000.0;
        println!(
            "{what:>16} {clock}  p50 {:.3}  p95 {:.3}  p99 {:.3}  max {:.3} ms",
            at(0.5),
            at(0.95),
            at(0.99),
            at(1.0)
        );
    }
    let mut hard: Vec<_> = best.into_iter().collect();
    hard.sort_by(|a, b| b.1.total_cmp(&a.1));
    let hard: Vec<_> = hard.iter().take(6).map(|(q, us)| format!("{q:?} {:.2}", us / 1000.0)).collect();
    println!("{:>16} hardest at their best: {} ms. {} MB resident", "", hard.join(", "), resident_mb());
}

fn main() {
    let dir = std::env::temp_dir().join(format!("bloodshed-bench-{}", std::process::id()));
    let asked: Vec<_> = std::env::args().skip(1).filter(|a| !a.starts_with('-')).collect();
    let folder = asked.iter().find(|a| a.parse::<usize>().is_err());
    let mut sizes: Vec<usize> = asked.iter().filter_map(|a| a.parse().ok()).collect();
    if asked.is_empty() {
        sizes = vec![1_000, 10_000, 100_000, 1_000_000];
    }
    for n in sizes {
        std::fs::remove_dir_all(&dir).ok();
        let mut engine = Blood::open(&dir).unwrap();
        lists(&mut engine);
        engine.ingest(IngestKind::Files, IngestMode::Replace, &files(n)).unwrap();
        // Some habits, as after a few weeks.
        for text in ["firefox", "budget", "readme", "photo 17", "lock"] {
            for end in 1..=text.len() {
                if let Some(row) = engine.query(Scope::Root, &text[..end], 30, NOW).unwrap().rows.first() {
                    engine.act(row.id, 1, "", NOW).unwrap();
                }
            }
        }
        measure(&mut engine, &format!("{n} files"));
    }
    if let Some(folder) = folder {
        std::fs::remove_dir_all(&dir).ok();
        let roots = [PathBuf::from(folder)];
        let engine = Blood::open(&dir).unwrap();
        for what in ["first walk", "nothing changed"] {
            let since = Instant::now();
            let found = engine.indexer().refresh(&roots, NOW).unwrap();
            println!(
                "{folder}, {what}: {} files in {:.0} ms, {} MB indexed",
                found.files,
                since.elapsed().as_secs_f64() * 1e3,
                found.bytes / 1_000_000
            );
        }
        drop(engine);
        let since = Instant::now();
        let mut engine = Blood::open(&dir).unwrap();
        println!("start with that index: {:.0} ms", since.elapsed().as_secs_f64() * 1e3);
        let since = Instant::now();
        engine.query(Scope::Root, "f", 30, NOW).unwrap();
        println!("first keystroke: {:.2} ms", since.elapsed().as_secs_f64() * 1e3);
        lists(&mut engine);
        measure(&mut engine, folder);
    }
    std::fs::remove_dir_all(&dir).ok();
}
